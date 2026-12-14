//! BitTorrent (`magnet:` and `.torrent`) download engine powered by `librqbit`.
//!
//! Runs a shared lazy BitTorrent `Session` (DHT + trackers + peer exchange) and
//! streams live progress, peer count, speed, torrent name, and output path back
//! into `DownloadSnapshot` so torrents appear in the exact same UI cards as HTTP
//! and video/audio downloads.

use crate::engine::{
    now_unix, set_status, update, Inner, Status, CONTROL_CANCEL, CONTROL_PAUSE,
};
use librqbit::api::TorrentIdOrHash;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, Session, SessionOptions, TorrentStatsState,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::OnceCell;

static SHARED_SESSION: OnceCell<Arc<Session>> = OnceCell::const_new();

/// Returns `true` if `raw` is a `magnet:` URI, a `.torrent` HTTP(S) URL, or a local `.torrent` file path.
pub fn is_torrent_source(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("magnet:") {
        return true;
    }
    if let Ok(u) = reqwest::Url::parse(s) {
        let path_lower = u.path().to_ascii_lowercase();
        if path_lower.ends_with(".torrent") {
            return true;
        }
    }
    lower.ends_with(".torrent") && Path::new(s).is_file()
}

/// Extract a friendly display name from a `magnet:?...&dn=...` URI or `.torrent` path/URL.
pub fn display_name_from_source(raw: &str) -> Option<String> {
    let s = raw.trim();
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("magnet:") {
        if let Ok(u) = reqwest::Url::parse(s) {
            for (k, v) in u.query_pairs() {
                if k.eq_ignore_ascii_case("dn") {
                    let clean = v.trim();
                    if !clean.is_empty() {
                        return Some(clean.to_string());
                    }
                }
            }
        }
        return Some("Magnet torrent".to_string());
    }
    if lower.ends_with(".torrent") {
        let p = Path::new(s);
        if let Some(stem) = p.file_stem().and_then(|x| x.to_str()) {
            if !stem.is_empty() {
                return Some(stem.to_string());
            }
        }
    }
    None
}

async fn get_session(default_dir: PathBuf) -> Result<Arc<Session>, String> {
    SHARED_SESSION
        .get_or_try_init(|| async move {
            std::fs::create_dir_all(&default_dir)
                .map_err(|e| format!("cannot create download folder: {e}"))?;
            let opts = SessionOptions {
                persistence: None,
                fastresume: false,
                client_name_and_version: Some(format!(
                    "OpenDownloader {}",
                    env!("CARGO_PKG_VERSION")
                )),
                ..Default::default()
            };
            Session::new_with_opts(default_dir, opts)
                .await
                .map_err(|e| format!("failed to start BitTorrent session: {e}"))
        })
        .await
        .cloned()
}

/// Execute a BitTorrent download (`magnet:` URI, HTTP `.torrent` URL, or local `.torrent` file).
pub(crate) async fn execute(inner: Arc<Inner>, id: u64) {
    let _permit = match inner.permits.clone().acquire_owned().await {
        Ok(p) => p,
        Err(_) => return,
    };

    let Some(snap) = inner.snapshot(id) else {
        return;
    };
    let Some(control) = inner.control_for(id) else {
        return;
    };

    set_status(&inner, id, Status::Probing);

    if let Err(e) = std::fs::create_dir_all(&snap.dest_dir) {
        update(&inner, id, |d| {
            d.status = Status::Failed;
            d.error = Some(format!("cannot create folder: {e}"));
        });
        return;
    }

    let session = match get_session(snap.dest_dir.clone()).await {
        Ok(s) => s,
        Err(msg) => {
            update(&inner, id, |d| {
                d.status = Status::Failed;
                d.error = Some(msg);
            });
            return;
        }
    };

    if control.load(Ordering::SeqCst) == CONTROL_CANCEL {
        set_status(&inner, id, Status::Canceled);
        return;
    }

    // Load local `.torrent` bytes or pass `magnet:` / `http(s)` URL directly.
    let src_str = snap.url.trim().to_string();
    let add_torrent = if !src_str.to_ascii_lowercase().starts_with("magnet:")
        && !src_str.to_ascii_lowercase().starts_with("http://")
        && !src_str.to_ascii_lowercase().starts_with("https://")
    {
        match std::fs::read(&src_str) {
            Ok(bytes) => AddTorrent::from_bytes(bytes),
            Err(e) => {
                update(&inner, id, |d| {
                    d.status = Status::Failed;
                    d.error = Some(format!("cannot read .torrent file: {e}"));
                });
                return;
            }
        }
    } else {
        AddTorrent::from_url(&src_str)
    };

    let opts = AddTorrentOptions {
        overwrite: true,
        output_folder: Some(snap.dest_dir.to_string_lossy().to_string()),
        ..Default::default()
    };

    let resp = match session.add_torrent(add_torrent, Some(opts)).await {
        Ok(r) => r,
        Err(e) => {
            update(&inner, id, |d| {
                d.status = Status::Failed;
                d.error = Some(format!("torrent add failed: {e}"));
            });
            return;
        }
    };

    let (tid, handle) = match resp {
        AddTorrentResponse::Added(tid, h) | AddTorrentResponse::AlreadyManaged(tid, h) => {
            // If it was paused previously in this session, unpause it now.
            if h.is_paused() {
                let _ = session.unpause(&h).await;
            }
            (tid, h)
        }
        AddTorrentResponse::ListOnly(_) => {
            update(&inner, id, |d| {
                d.status = Status::Failed;
                d.error = Some("unexpected list-only torrent response".into());
            });
            return;
        }
    };

    let mut tick = tokio::time::interval(Duration::from_millis(350));

    loop {
        tick.tick().await;

        let c = control.load(Ordering::SeqCst);
        if c == CONTROL_PAUSE {
            let _ = session.pause(&handle).await;
            update(&inner, id, |d| {
                d.status = Status::Paused;
                d.speed_bps = 0.0;
            });
            return;
        } else if c == CONTROL_CANCEL {
            let _ = session.delete(TorrentIdOrHash::Id(tid), true).await;
            update(&inner, id, |d| {
                d.status = Status::Canceled;
                d.speed_bps = 0.0;
            });
            return;
        }

        let stats = handle.stats();
        let live_speed = stats
            .live
            .as_ref()
            .map(|l| l.download_speed.as_bytes() as f64)
            .unwrap_or(0.0);
        let live_peers = stats
            .live
            .as_ref()
            .map(|l| l.snapshot.peer_stats.live as usize)
            .unwrap_or(0);
        let torrent_name = handle.name();
        let output_path = compute_dest_path(&snap.dest_dir, torrent_name.as_deref());

        update(&inner, id, |d| {
            if let Some(ref name) = torrent_name {
                if !name.is_empty() {
                    d.filename = name.clone();
                }
            }
            d.dest_path = output_path.to_string_lossy().to_string();
            d.downloaded = stats.progress_bytes;
            if stats.total_bytes > 0 {
                d.total_size = Some(stats.total_bytes);
            }
            d.speed_bps = live_speed;
            d.connections = live_peers;
            d.status = match stats.state {
                TorrentStatsState::Initializing { .. } => Status::Probing,
                TorrentStatsState::Live => Status::Downloading,
                TorrentStatsState::Paused => Status::Paused,
                TorrentStatsState::Error => Status::Failed,
            };
            if let Some(ref err) = stats.error {
                d.error = Some(err.clone());
            }
        });

        if matches!(stats.state, TorrentStatsState::Error) {
            let _ = session.delete(TorrentIdOrHash::Id(tid), false).await;
            return;
        }

        if stats.finished {
            // Remove from active seeding session while keeping downloaded files on disk.
            let _ = session.delete(TorrentIdOrHash::Id(tid), false).await;
            let final_path = compute_dest_path(&snap.dest_dir, torrent_name.as_deref());
            update(&inner, id, |d| {
                if let Some(ref name) = torrent_name {
                    if !name.is_empty() {
                        d.filename = name.clone();
                    }
                }
                d.dest_path = final_path.to_string_lossy().to_string();
                if stats.total_bytes > 0 {
                    d.total_size = Some(stats.total_bytes);
                    d.downloaded = stats.total_bytes;
                }
                d.speed_bps = 0.0;
                d.status = Status::Completed;
                d.finished_unix = Some(now_unix());
                d.error = None;
            });
            return;
        }
    }
}

fn compute_dest_path(dest_dir: &Path, torrent_name: Option<&str>) -> PathBuf {
    if let Some(name) = torrent_name {
        let candidate = dest_dir.join(name);
        if candidate.exists() {
            return candidate;
        }
    }
    dest_dir.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::{display_name_from_source, is_torrent_source};

    #[test]
    fn detects_magnet_and_torrent_urls() {
        assert!(is_torrent_source(
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Ubuntu+24.04"
        ));
        assert!(is_torrent_source(
            "https://releases.ubuntu.com/24.04/ubuntu-24.04-desktop-amd64.iso.torrent?download=1"
        ));
        assert!(!is_torrent_source("https://releases.ubuntu.com/24.04/ubuntu.iso"));
    }

    #[test]
    fn extracts_display_name_from_magnet() {
        assert_eq!(
            display_name_from_source(
                "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Ubuntu%2024.04%20LTS"
            ),
            Some("Ubuntu 24.04 LTS".to_string())
        );
        assert_eq!(
            display_name_from_source("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567"),
            Some("Magnet torrent".to_string())
        );
    }
}
