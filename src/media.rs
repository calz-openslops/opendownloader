//! Media download engine powered by `yt-dlp` (+ optional `ffmpeg` for muxing & MP3).
//!
//! Handles YouTube, Vimeo, TikTok, X/Twitter, HLS (`.m3u8`), DASH (`.mpd`), and
//! 1,000+ other sites while reporting live progress, title, and output path back
//! into `DownloadSnapshot` so media items render in the same cards as direct files.

use crate::engine::{
    now_unix, set_status, update, CookieSource, Inner, MediaFormat, Status, CONTROL_CANCEL,
    CONTROL_PAUSE,
};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

/// Snapshot of local `yt-dlp`, `ffmpeg`, and JS runtime (`deno`/`node`/`bun`) availability.
#[derive(Debug, Clone)]
pub struct MediaToolsStatus {
    pub ytdlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub js_runtime: Option<(&'static str, PathBuf)>,
}

/// Directory where OpenDownloader stores managed helper binaries (`yt-dlp`, etc.).
pub fn managed_bin_dir() -> PathBuf {
    dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("opendownloader")
        .join("bin")
}

fn ytdlp_bin_name() -> &'static str {
    if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" }
}

fn ffmpeg_bin_name() -> &'static str {
    if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }
}

/// Candidate directories for baked-in helper binaries shipped alongside the executable.
///
/// Covers all packaging layouts:
/// - `<exe_dir>/bin` (Windows installer, Windows portable zip, Linux portable tar.gz)
/// - `<exe_dir>/../lib/opendownloader/bin` (Linux `.deb`, `.rpm`, and `.AppImage`)
/// - `<exe_dir>` (direct sibling fallback)
pub fn bundled_bin_dirs() -> Vec<PathBuf> {
    let Ok(exe) = std::env::current_exe() else {
        return Vec::new();
    };
    bundled_bin_dirs_for_exe(&exe)
}

fn bundled_bin_dirs_for_exe(exe: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(exe_dir) = exe.parent() {
        dirs.push(exe_dir.join("bin"));
        if let Some(prefix) = exe_dir.parent() {
            dirs.push(prefix.join("lib").join("opendownloader").join("bin"));
        }
        dirs.push(exe_dir.to_path_buf());
    }
    dirs
}

fn find_in_dirs(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Locate `yt-dlp` (user-updated managed dir first, then bundled bin dirs, then `PATH`).
pub fn find_ytdlp() -> Option<PathBuf> {
    let name = ytdlp_bin_name();
    let managed = managed_bin_dir().join(name);
    if managed.is_file() {
        return Some(managed);
    }
    if let Some(bundled) = find_in_dirs(&bundled_bin_dirs(), name) {
        return Some(bundled);
    }
    find_in_path(name)
}

/// Locate `ffmpeg` (managed dir first, then bundled bin dirs, then `PATH`).
pub fn find_ffmpeg() -> Option<PathBuf> {
    let name = ffmpeg_bin_name();
    let managed = managed_bin_dir().join(name);
    if managed.is_file() {
        return Some(managed);
    }
    if let Some(bundled) = find_in_dirs(&bundled_bin_dirs(), name) {
        return Some(bundled);
    }
    find_in_path(name)
}

pub fn tools_status() -> MediaToolsStatus {
    MediaToolsStatus {
        ytdlp: find_ytdlp(),
        ffmpeg: find_ffmpeg(),
        js_runtime: find_js_runtime(),
    }
}

/// Locate a supported JavaScript runtime (`deno`, `bun`, `node >= 22`, or `quickjs`)
/// for `yt-dlp`'s `--js-runtimes` flag (required by YouTube when cookies are enabled).
/// Checks managed bin dir, `PATH`, and common user version-manager dirs (`~/.nvm`, `~/.deno`, etc.)
/// that GUI desktop launchers often omit from `PATH`, skipping older `node` binaries (< 22)
/// that `yt-dlp` rejects.
pub fn find_js_runtime() -> Option<(&'static str, PathBuf)> {
    let exe = |base: &str| -> String {
        if cfg!(windows) {
            format!("{base}.exe")
        } else {
            base.to_string()
        }
    };

    let mut candidates: Vec<(&'static str, PathBuf)> = Vec::new();

    // 1. Managed bin dir (user-installed/updated overrides)
    let managed = managed_bin_dir();
    for &(kind, bin) in &[("deno", "deno"), ("bun", "bun"), ("node", "node"), ("quickjs", "qjs")] {
        let p = managed.join(exe(bin));
        if p.is_file() {
            candidates.push((kind, p));
        }
    }

    // 2. Bundled bin dirs shipped with OpenDownloader (deno baked in)
    for dir in bundled_bin_dirs() {
        for &(kind, bin) in &[("deno", "deno"), ("bun", "bun"), ("node", "node"), ("quickjs", "qjs")] {
            let p = dir.join(exe(bin));
            if p.is_file() {
                candidates.push((kind, p));
            }
        }
    }

    // 3. User home installs (deno, bun, nvm, fnm) — checked alongside PATH
    if let Some(home) = dirs::home_dir() {
        let deno_home = home.join(".deno").join("bin").join(exe("deno"));
        if deno_home.is_file() {
            candidates.push(("deno", deno_home));
        }
        let bun_home = home.join(".bun").join("bin").join(exe("bun"));
        if bun_home.is_file() {
            candidates.push(("bun", bun_home));
        }
        // ~/.nvm/versions/node/<version>/bin/node sorted newest-first by semver
        let nvm_dir = home.join(".nvm").join("versions").join("node");
        if let Ok(rd) = std::fs::read_dir(&nvm_dir) {
            let mut versions: Vec<(u32, PathBuf)> = rd
                .flatten()
                .filter_map(|e| {
                    let major = parse_major_version(&e.file_name().to_string_lossy()).unwrap_or(0);
                    let bin = e.path().join("bin").join(exe("node"));
                    bin.is_file().then_some((major, bin))
                })
                .collect();
            versions.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, p) in versions {
                candidates.push(("node", p));
            }
        }
        // ~/.fnm/node-versions/<version>/installation/bin/node
        let fnm_dir = home.join(".fnm").join("node-versions");
        if let Ok(rd) = std::fs::read_dir(&fnm_dir) {
            let mut versions: Vec<(u32, PathBuf)> = rd
                .flatten()
                .filter_map(|e| {
                    let major = parse_major_version(&e.file_name().to_string_lossy()).unwrap_or(0);
                    let bin = e.path().join("installation").join("bin").join(exe("node"));
                    bin.is_file().then_some((major, bin))
                })
                .collect();
            versions.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, p) in versions {
                candidates.push(("node", p));
            }
        }
    }

    // 3. PATH entries
    for &(kind, bin) in &[("deno", "deno"), ("bun", "bun"), ("node", "node"), ("quickjs", "qjs")] {
        if let Some(p) = find_in_path(&exe(bin)) {
            candidates.push((kind, p));
        }
    }

    #[cfg(windows)]
    {
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            let node = PathBuf::from(pf).join("nodejs").join("node.exe");
            if node.is_file() {
                candidates.push(("node", node));
            }
        }
    }

    // Pick the first compatible candidate (Node requires >= 22 for yt-dlp EJS).
    for (kind, path) in candidates {
        if kind == "node" && !node_meets_min_version(&path, 22) {
            continue;
        }
        return Some((kind, path));
    }

    None
}

fn parse_major_version(s: &str) -> Option<u32> {
    let trimmed = s.trim().trim_start_matches('v').trim_start_matches('V');
    trimmed.split('.').next()?.parse::<u32>().ok()
}

fn node_meets_min_version(path: &Path, min_major: u32) -> bool {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Option<u32>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(&cached) = cache.lock().unwrap().get(path) {
        return cached.map(|m| m >= min_major).unwrap_or(false);
    }

    let mut cmd = std::process::Command::new(path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let major = cmd.arg("--version").output().ok().and_then(|out| {
        if out.status.success() {
            parse_major_version(&String::from_utf8_lossy(&out.stdout))
        } else {
            None
        }
    });
    cache.lock().unwrap().insert(path.to_path_buf(), major);
    major.map(|m| m >= min_major).unwrap_or(false)
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Download or update the official standalone `yt-dlp` binary into `managed_bin_dir()`.
pub async fn install_or_update_ytdlp(client: &reqwest::Client) -> Result<PathBuf, String> {
    let url = if cfg!(windows) {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
    } else if cfg!(target_arch = "aarch64") {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux_aarch64"
    } else {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux"
    };

    let dir = managed_bin_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let dest = dir.join(ytdlp_bin_name());

    let resp = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "OpenDownloader/0.1")
        .send()
        .await
        .map_err(|e| format!("failed to download yt-dlp: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {} while fetching yt-dlp", resp.status()));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("failed to read yt-dlp binary: {e}"))?;
    if bytes.len() < 100_000 {
        return Err("downloaded yt-dlp binary looks truncated".into());
    }

    crate::state::write_atomic(&dest, &bytes)
        .map_err(|e| format!("failed to write {}: {e}", dest.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&dest, perms)
            .map_err(|e| format!("failed to mark yt-dlp executable: {e}"))?;
    }

    Ok(dest)
}

/// Heuristic: returns `true` for streaming manifests (`.m3u8`, `.mpd`) and
/// popular video/audio platforms where `yt-dlp` should be offered by default.
pub fn looks_like_media_url(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw.trim()) else {
        return false;
    };
    let path_lower = url.path().to_ascii_lowercase();
    if path_lower.ends_with(".m3u8") || path_lower.ends_with(".mpd") {
        return true;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    const MEDIA_HOSTS: &[&str] = &[
        "youtube.com",
        "youtu.be",
        "music.youtube.com",
        "vimeo.com",
        "twitch.tv",
        "clips.twitch.tv",
        "tiktok.com",
        "twitter.com",
        "x.com",
        "instagram.com",
        "facebook.com",
        "fb.watch",
        "reddit.com",
        "v.redd.it",
        "dailymotion.com",
        "dai.ly",
        "bilibili.com",
        "soundcloud.com",
        "rumble.com",
        "kick.com",
        "odysee.com",
        "streamable.com",
    ];
    MEDIA_HOSTS
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

/// Parse a `yt-dlp` progress line emitted by our `--progress-template`:
/// `ODLPROG|<downloaded>|<total>|<total_est>|<speed>`
pub fn parse_progress_line(line: &str) -> Option<(u64, Option<u64>, f64)> {
    let rest = line.strip_prefix("ODLPROG|")?;
    let mut parts = rest.split('|');
    let dl = parse_opt_u64(parts.next()?).unwrap_or(0);
    let total_raw = parts.next()?;
    let est_raw = parts.next()?;
    let speed_raw = parts.next().unwrap_or("");
    let total = parse_opt_u64(total_raw).or_else(|| parse_opt_u64(est_raw));
    let speed = parse_opt_f64(speed_raw).unwrap_or(0.0);
    Some((dl, total, speed))
}

fn parse_opt_u64(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.is_empty() || s == "NA" || s == "None" {
        return None;
    }
    s.parse::<u64>()
        .ok()
        .or_else(|| s.parse::<f64>().ok().map(|v| v.max(0.0) as u64))
}

fn parse_opt_f64(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || s == "NA" || s == "None" {
        return None;
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)
}

/// Build a `yt-dlp -o` output template from a user-provided filename.
/// Strips a trailing media extension (if any) and appends `.%(ext)s` so muxing
/// and audio conversion (`--merge-output-format` / `-x --audio-format`) work reliably.
pub fn output_template(forced: &str) -> String {
    const MEDIA_EXTS: &[&str] = &[
        "mp4", "mkv", "webm", "mov", "m4v", "flv", "avi", "mp3", "m4a", "aac", "ogg", "opus",
        "flac", "wav",
    ];
    let p = Path::new(forced);
    if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
        if MEDIA_EXTS.contains(&ext.to_ascii_lowercase().as_str()) {
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                if !stem.is_empty() {
                    return format!("{stem}.%(ext)s");
                }
            }
        }
    }
    format!("{forced}.%(ext)s")
}

/// Build the `yt-dlp` CLI arguments for a given `MediaFormat` and ffmpeg presence.
fn format_args(format: MediaFormat, has_ffmpeg: bool) -> Result<Vec<String>, String> {
    let args: Vec<&str> = match (format, has_ffmpeg) {
        (MediaFormat::VideoBest, true) => vec![
            "-f",
            "bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]/bv*+ba/b",
            "--merge-output-format",
            "mp4",
        ],
        (MediaFormat::VideoBest, false) => vec!["-f", "b[ext=mp4]/b"],
        (MediaFormat::Video1080, true) => vec![
            "-f",
            "bv*[height<=1080][ext=mp4]+ba[ext=m4a]/b[height<=1080][ext=mp4]/bv*[height<=1080]+ba/b[height<=1080]/b",
            "--merge-output-format",
            "mp4",
        ],
        (MediaFormat::Video1080, false) => vec!["-f", "b[height<=1080][ext=mp4]/b[height<=1080]/b"],
        (MediaFormat::Video720, true) => vec![
            "-f",
            "bv*[height<=720][ext=mp4]+ba[ext=m4a]/b[height<=720][ext=mp4]/bv*[height<=720]+ba/b[height<=720]/b",
            "--merge-output-format",
            "mp4",
        ],
        (MediaFormat::Video720, false) => vec!["-f", "b[height<=720][ext=mp4]/b[height<=720]/b"],
        (MediaFormat::Video480, true) => vec![
            "-f",
            "bv*[height<=480][ext=mp4]+ba[ext=m4a]/b[height<=480][ext=mp4]/bv*[height<=480]+ba/b[height<=480]/b",
            "--merge-output-format",
            "mp4",
        ],
        (MediaFormat::Video480, false) => vec!["-f", "b[height<=480][ext=mp4]/b[height<=480]/b"],
        (MediaFormat::AudioMp3, true) => vec![
            "-f",
            "ba/b/bv*+ba",
            "-x",
            "--audio-format",
            "mp3",
            "--audio-quality",
            "0",
        ],
        (MediaFormat::AudioMp3, false) => {
            return Err(if cfg!(windows) {
                "MP3 conversion requires ffmpeg (install via: winget install Gyan.FFmpeg), or choose M4A instead.".into()
            } else {
                "MP3 conversion requires ffmpeg (install via: sudo apt install ffmpeg), or choose M4A instead.".into()
            });
        }
        (MediaFormat::AudioM4a, true) => vec![
            "-f",
            "ba[ext=m4a]/ba/b/bv*+ba",
            "-x",
            "--audio-format",
            "m4a",
            "--audio-quality",
            "0",
        ],
        (MediaFormat::AudioM4a, false) => vec!["-f", "ba[ext=m4a]/ba/b"],
        (MediaFormat::Direct | MediaFormat::Torrent, _) => vec![],
    };
    Ok(args.into_iter().map(String::from).collect())
}

/// Execute a media download using `yt-dlp` (+ `ffmpeg` when available).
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

    // Ensure yt-dlp is available (auto-install into managed bin dir on first use).
    let ytdlp = match find_ytdlp() {
        Some(p) => p,
        None => {
            update(&inner, id, |d| {
                d.error = Some("Downloading yt-dlp media engine (first-time setup)…".into());
            });
            match install_or_update_ytdlp(&inner.client).await {
                Ok(p) => {
                    update(&inner, id, |d| d.error = None);
                    p
                }
                Err(msg) => {
                    update(&inner, id, |d| {
                        d.status = Status::Failed;
                        d.error = Some(msg);
                    });
                    return;
                }
            }
        }
    };

    if control.load(Ordering::SeqCst) == CONTROL_CANCEL {
        set_status(&inner, id, Status::Canceled);
        return;
    }

    let ffmpeg = find_ffmpeg();
    let fmt_args = match format_args(snap.format, ffmpeg.is_some()) {
        Ok(a) => a,
        Err(msg) => {
            update(&inner, id, |d| {
                d.status = Status::Failed;
                d.error = Some(msg);
            });
            return;
        }
    };

    if let Err(e) = std::fs::create_dir_all(&snap.dest_dir) {
        update(&inner, id, |d| {
            d.status = Status::Failed;
            d.error = Some(format!("cannot create folder: {e}"));
        });
        return;
    }

    let mut cmd = Command::new(&ytdlp);
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    cmd.arg("--newline")
        .arg("--no-playlist")
        .arg("--continue")
        .arg("--no-warnings")
        .arg("--progress")
        .arg("--progress-template")
        .arg("download:ODLPROG|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s")
        .arg("--print")
        .arg("before_dl:ODLTITLE|%(title)s")
        .arg("--print")
        .arg("after_move:ODLFILE|%(filepath)s")
        .arg("-P")
        .arg(&snap.dest_dir);

    if let Some(ref ff) = ffmpeg {
        if let Some(dir) = ff.parent() {
            cmd.arg("--ffmpeg-location").arg(dir);
        }
    }

    let js_runtime = find_js_runtime();
    if let Some((kind, ref path)) = js_runtime {
        cmd.arg("--js-runtimes")
            .arg(format!("{kind}:{}", path.display()));
    }

    if let Some(ref forced) = snap.forced_name {
        cmd.arg("-o").arg(output_template(forced));
    } else {
        cmd.arg("-o").arg("%(title).180B.%(ext)s");
    }

    // Parallel fragment downloads for HLS/DASH streams.
    let frags = snap.connections.clamp(1, 16);
    cmd.arg("--concurrent-fragments").arg(frags.to_string());

    for a in &fmt_args {
        cmd.arg(a);
    }

    if let Some(ref r) = snap.referrer {
        cmd.arg("--referer").arg(r);
    }

    let cookie_source = inner.settings.lock().unwrap().cookie_source;
    let cookies_file = inner.config_dir.join("cookies.txt");
    match cookie_source {
        CookieSource::CookiesTxt => {
            if cookies_file.is_file() {
                cmd.arg("--cookies").arg(&cookies_file);
            } else if let Some(ref c) = snap.cookies {
                cmd.arg("--add-header").arg(format!("Cookie:{c}"));
            }
        }
        other => {
            if let Some(browser) = other.browser_arg() {
                cmd.arg("--cookies-from-browser").arg(browser);
            } else if let Some(ref c) = snap.cookies {
                cmd.arg("--add-header").arg(format!("Cookie:{c}"));
            }
        }
    }

    for (k, v) in &snap.headers {
        cmd.arg("--add-header").arg(format!("{k}:{v}"));
    }

    cmd.arg("--").arg(&snap.url);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            update(&inner, id, |d| {
                d.status = Status::Failed;
                d.error = Some(format!("failed to start yt-dlp: {e}"));
            });
            return;
        }
    };

    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();

    // Drain stderr in background so the pipe can never fill up and deadlock.
    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut last_err = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                last_err = trimmed.to_string();
            }
        }
        last_err
    });

    let mut out_lines = BufReader::new(stdout).lines();
    let mut final_path: Option<String> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(150));

    loop {
        tokio::select! {
            line = out_lines.next_line() => {
                match line {
                    Ok(Some(line)) => {
                        if let Some(title) = line.strip_prefix("ODLTITLE|") {
                            let clean = title.trim();
                            if !clean.is_empty() && clean != "NA" {
                                update(&inner, id, |d| {
                                    if d.forced_name.is_none() {
                                        d.filename = clean.to_string();
                                    }
                                    d.status = Status::Downloading;
                                });
                            }
                        } else if let Some((dl, total, speed)) = parse_progress_line(&line) {
                            update(&inner, id, |d| {
                                d.status = Status::Downloading;
                                d.downloaded = dl;
                                if let Some(t) = total {
                                    d.total_size = Some(t);
                                }
                                d.speed_bps = speed;
                            });
                        } else if let Some(path) = line.strip_prefix("ODLFILE|") {
                            let p = path.trim();
                            if !p.is_empty() && p != "NA" {
                                final_path = Some(p.to_string());
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
            _ = tick.tick() => {
                let c = control.load(Ordering::SeqCst);
                if c == CONTROL_PAUSE {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    set_status(&inner, id, Status::Paused);
                    return;
                } else if c == CONTROL_CANCEL {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    set_status(&inner, id, Status::Canceled);
                    return;
                }
            }
        }
    }

    let status = child.wait().await;
    let last_err = stderr_task.await.unwrap_or_default();

    // Re-check control in case pause/cancel arrived right as the process ended.
    match control.load(Ordering::SeqCst) {
        CONTROL_PAUSE => {
            set_status(&inner, id, Status::Paused);
            return;
        }
        CONTROL_CANCEL => {
            set_status(&inner, id, Status::Canceled);
            return;
        }
        _ => {}
    }

    match status {
        Ok(s) if s.success() => {
            let size = final_path
                .as_deref()
                .and_then(|p| std::fs::metadata(p).ok())
                .map(|m| m.len());
            update(&inner, id, |d| {
                if let Some(ref p) = final_path {
                    d.dest_path = p.clone();
                    if let Some(name) = Path::new(p).file_name().and_then(|n| n.to_str()) {
                        d.filename = name.to_string();
                    }
                }
                if let Some(sz) = size {
                    d.total_size = Some(sz);
                    d.downloaded = sz;
                } else if let Some(t) = d.total_size {
                    d.downloaded = t;
                }
                d.speed_bps = 0.0;
                d.status = Status::Completed;
                d.finished_unix = Some(now_unix());
                d.error = None;
            });
        }
        Ok(s) => {
            let mut msg = if !last_err.is_empty() {
                last_err
            } else {
                format!("yt-dlp exited with code {}", s.code().unwrap_or(-1))
            };
            let lower = msg.to_ascii_lowercase();
            if cookie_source == CookieSource::None
                && (lower.contains("sign in")
                    || lower.contains("cookie")
                    || lower.contains("login required")
                    || lower.contains("confirm you're not a bot")
                    || lower.contains("confirm you\u{2019}re not a bot"))
            {
                msg.push_str("  (Tip: configure Cookies in Settings → MEDIA ENGINE)");
            } else if js_runtime.is_none() && lower.contains("requested format is not available") {
                msg.push_str("  (Tip: install Deno or Node.js 22+ so yt-dlp can solve YouTube JS challenges)");
            }
            update(&inner, id, |d| {
                d.status = Status::Failed;
                d.error = Some(msg);
            });
        }
        Err(e) => {
            update(&inner, id, |d| {
                d.status = Status::Failed;
                d.error = Some(format!("yt-dlp wait failed: {e}"));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        bundled_bin_dirs_for_exe, find_in_dirs, looks_like_media_url, output_template,
        parse_major_version, parse_progress_line,
    };
    use std::path::PathBuf;

    #[test]
    fn bundled_dirs_cover_fhs_and_portable_layouts() {
        let linux_deb = PathBuf::from("/usr/bin/opendownloader");
        let dirs = bundled_bin_dirs_for_exe(&linux_deb);
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/usr/bin/bin"),
                PathBuf::from("/usr/lib/opendownloader/bin"),
                PathBuf::from("/usr/bin"),
            ]
        );

        let portable = PathBuf::from("/opt/opendownloader/opendownloader");
        let dirs = bundled_bin_dirs_for_exe(&portable);
        assert_eq!(
            dirs[0],
            PathBuf::from("/opt/opendownloader/bin")
        );
        assert_eq!(
            dirs[2],
            PathBuf::from("/opt/opendownloader")
        );
    }

    #[test]
    fn find_in_dirs_respects_priority_order() {
        let tmp = std::env::temp_dir().join(format!("od-media-test-{}", std::process::id()));
        let first = tmp.join("first");
        let second = tmp.join("second");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let f2 = second.join("tool");
        std::fs::write(&f2, b"two").unwrap();
        assert_eq!(find_in_dirs(&[first.clone(), second.clone()], "tool"), Some(f2.clone()));

        let f1 = first.join("tool");
        std::fs::write(&f1, b"one").unwrap();
        assert_eq!(find_in_dirs(&[first.clone(), second.clone()], "tool"), Some(f1));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_node_major_versions() {
        assert_eq!(parse_major_version("v22.23.5\n"), Some(22));
        assert_eq!(parse_major_version("v20.20.2"), Some(20));
        assert_eq!(parse_major_version("24.0.0"), Some(24));
        assert_eq!(parse_major_version("invalid"), None);
    }

    #[test]
    fn output_template_handles_extensions_and_dots() {
        assert_eq!(output_template("My Video"), "My Video.%(ext)s");
        assert_eq!(output_template("My Video.mp4"), "My Video.%(ext)s");
        assert_eq!(output_template("My Song.MP3"), "My Song.%(ext)s");
        assert_eq!(output_template("Ep.01 - Intro"), "Ep.01 - Intro.%(ext)s");
    }

    #[test]
    fn detects_media_sites_and_manifests() {
        assert!(looks_like_media_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(looks_like_media_url("https://youtu.be/dQw4w9WgXcQ"));
        assert!(looks_like_media_url("https://cdn.example.com/hls/master.m3u8?token=abc"));
        assert!(looks_like_media_url("https://cdn.example.com/dash/stream.mpd"));
        assert!(!looks_like_media_url("https://releases.ubuntu.com/24.04/ubuntu.iso"));
    }

    #[test]
    fn parses_ytdlp_progress_template() {
        assert_eq!(
            parse_progress_line("ODLPROG|1048576|4194304|NA|524288.5"),
            Some((1048576, Some(4194304), 524288.5))
        );
        assert_eq!(
            parse_progress_line("ODLPROG|512|NA|2048|NA"),
            Some((512, Some(2048), 0.0))
        );
        assert_eq!(parse_progress_line("something else"), None);
    }
}
