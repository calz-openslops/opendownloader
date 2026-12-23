//! Self-update checker and installer backed by GitHub Releases
//! (`calz-openslops/opendownloader`).

use futures::StreamExt;
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_API_LATEST: &str =
    "https://api.github.com/repos/calz-openslops/opendownloader/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/calz-openslops/opendownloader/releases";
pub const RELEASES_LATEST_URL: &str =
    "https://github.com/calz-openslops/opendownloader/releases/latest";
pub const RELEASES_DOWNLOAD_BASE: &str =
    "https://github.com/calz-openslops/opendownloader/releases/download";

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub latest_version: String,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading {
        version: String,
        progress: Option<u8>,
    },
    ReadyToRestart {
        message: String,
        restart_path: Option<PathBuf>,
    },
    InstallerLaunched(String),
    OpenedBrowser(String),
    Error(String),
}

/// Build a dedicated reqwest client for update checks and large (100+ MiB) release downloads.
pub fn build_updater_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("OpenDownloader/{CURRENT_VERSION}"))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(120))
        .tcp_keepalive(Some(Duration::from_secs(30)))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .map_err(|e| format!("Failed to initialize updater HTTP client: {e}"))
}

/// Resolve the current executable path, stripping Linux's `" (deleted)"` suffix that
/// `/proc/self/exe` appends after an in-place binary replacement.
pub fn current_exe_clean() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(strip_deleted_suffix(exe))
}

fn strip_deleted_suffix(path: PathBuf) -> PathBuf {
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(s) = path.to_str() {
            if let Some(clean) = s.strip_suffix(" (deleted)") {
                return PathBuf::from(clean);
            }
        }
    }
    path
}

/// Spawn a fresh instance of OpenDownloader with `--restarting` so it waits for
/// this process to release its single-instance bridge port before taking over.
pub fn spawn_restart_self(override_exe: Option<&Path>) -> Result<(), String> {
    let exe = if let Some(p) = override_exe {
        strip_deleted_suffix(p.to_path_buf())
    } else {
        #[cfg(not(target_os = "windows"))]
        {
            std::env::var_os("APPIMAGE")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(current_exe_clean)
                .ok_or_else(|| "Cannot determine executable path to restart".to_string())?
        }
        #[cfg(target_os = "windows")]
        {
            std::env::current_exe()
                .map_err(|e| format!("Cannot determine executable path to restart: {e}"))?
        }
    };

    std::process::Command::new(&exe)
        .arg("--restarting")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to restart {}: {e}", exe.display()))?;
    Ok(())
}

/// Parse `"v1.2.3"` or `"1.2.3-beta"` into `(1, 2, 3)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .split('-')
        .next()?
        .split('+')
        .next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` if `latest` is strictly newer than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Pick the best release asset for the current platform/install layout.
pub fn pick_asset(
    assets: &[(String, String)],
    is_windows: bool,
    is_appimage: bool,
) -> Option<(String, String)> {
    if is_windows {
        return assets
            .iter()
            .find(|(name, _)| name.ends_with("-setup.exe") || name.ends_with(".exe"))
            .cloned();
    }
    if is_appimage {
        if let Some(a) = assets.iter().find(|(name, _)| name.ends_with(".AppImage")) {
            return Some(a.clone());
        }
    }
    assets
        .iter()
        .find(|(name, _)| name.contains("linux") && name.ends_with(".tar.gz"))
        .or_else(|| assets.iter().find(|(name, _)| name.ends_with(".AppImage")))
        .cloned()
}

/// Construct the expected release asset name + URL for a known tag when the GitHub API
/// is rate-limited (HTTP 403) and we resolved the latest tag via redirect.
fn fallback_asset_for_tag(tag: &str, is_windows: bool, is_appimage: bool) -> (String, String) {
    let ver = tag.trim_start_matches(['v', 'V']);
    let name = if is_windows {
        format!("OpenDownloader-{ver}-windows-x64-setup.exe")
    } else if is_appimage {
        format!("OpenDownloader-{ver}-x86_64.AppImage")
    } else {
        format!("opendownloader-{ver}-linux-x86_64.tar.gz")
    };
    let url = format!("{RELEASES_DOWNLOAD_BASE}/{tag}/{name}");
    (name, url)
}

/// Fallback version check via `GET /releases/latest` HTML redirect (no 60 req/hr API limit).
async fn check_via_redirect(client: &reqwest::Client) -> Result<Option<UpdateInfo>, String> {
    let resp = client
        .get(RELEASES_LATEST_URL)
        .header(
            reqwest::header::USER_AGENT,
            format!("OpenDownloader/{CURRENT_VERSION}"),
        )
        .send()
        .await
        .map_err(|e| format!("Network error while checking updates: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {}", resp.status()));
    }
    let final_url = resp.url().clone();
    let tag = final_url
        .path_segments()
        .and_then(|mut segs| segs.next_back())
        .map(|s| s.to_string())
        .filter(|s| parse_semver(s).is_some())
        .ok_or_else(|| "Could not determine latest version from GitHub Releases".to_string())?;

    if !is_newer(&tag, CURRENT_VERSION) {
        return Ok(None);
    }

    let is_appimage = std::env::var_os("APPIMAGE").is_some();
    let (asset_name, asset_url) = fallback_asset_for_tag(&tag, cfg!(windows), is_appimage);

    Ok(Some(UpdateInfo {
        latest_version: tag.trim_start_matches(['v', 'V']).to_string(),
        release_url: final_url.to_string(),
        asset_name: Some(asset_name),
        asset_url: Some(asset_url),
    }))
}

/// Query GitHub Releases for the latest version of OpenDownloader.
pub async fn check_for_updates(client: &reqwest::Client) -> Result<Option<UpdateInfo>, String> {
    let resp = client
        .get(REPO_API_LATEST)
        .header(
            reqwest::header::USER_AGENT,
            format!("OpenDownloader/{CURRENT_VERSION}"),
        )
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await;

    let resp = match resp {
        Ok(r) => r,
        Err(api_err) => {
            // Retry via releases/latest redirect in case api.github.com had a transient hiccup.
            if let Ok(fallback) = check_via_redirect(client).await {
                return Ok(fallback);
            }
            return Err(format!("Network error while checking updates: {api_err}"));
        }
    };

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        // Repo has no published GitHub Release tag yet.
        return Ok(None);
    }
    if resp.status() == reqwest::StatusCode::FORBIDDEN
        || resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS
    {
        // Unauthenticated GitHub API rate limit (60 req/hr): use web redirect fallback.
        return check_via_redirect(client).await;
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub API returned HTTP {}", resp.status()));
    }

    let json: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid GitHub release response: {e}"))?;

    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing tag_name in release response".to_string())?;
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(RELEASES_PAGE)
        .to_string();

    if !is_newer(tag, CURRENT_VERSION) {
        return Ok(None);
    }

    let assets: Vec<(String, String)> = json
        .get("assets")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let name = a.get("name")?.as_str()?.to_string();
                    let url = a.get("browser_download_url")?.as_str()?.to_string();
                    Some((name, url))
                })
                .collect()
        })
        .unwrap_or_default();

    let is_appimage = std::env::var_os("APPIMAGE").is_some();
    let picked = pick_asset(&assets, cfg!(windows), is_appimage);

    Ok(Some(UpdateInfo {
        latest_version: tag.trim_start_matches(['v', 'V']).to_string(),
        release_url,
        asset_name: picked.as_ref().map(|(n, _)| n.clone()),
        asset_url: picked.map(|(_, u)| u),
    }))
}

/// Download and apply an available update (or open the release page when system-managed).
pub async fn apply_update(
    client: &reqwest::Client,
    info: &UpdateInfo,
    state: Option<Arc<Mutex<UpdateState>>>,
) -> Result<UpdateState, String> {
    let Some(ref asset_url) = info.asset_url else {
        open_url(&info.release_url);
        return Ok(UpdateState::OpenedBrowser(format!(
            "Opened v{} release page in your browser.",
            info.latest_version
        )));
    };
    let asset_name = info.asset_name.as_deref().unwrap_or("update");

    #[cfg(target_os = "windows")]
    {
        let update_dir = std::env::temp_dir()
            .join("OpenDownloader-update")
            .join(format!("pid-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&update_dir);
        let dest = update_dir.join(asset_name);

        download_asset_to_file(client, asset_url, &dest, &info.latest_version, &state).await?;
        launch_installer_windows(&dest)?;
        return Ok(UpdateState::InstallerLaunched(format!(
            "Launched v{} installer. Closing OpenDownloader so setup can update files…",
            info.latest_version
        )));
    }

    #[cfg(not(target_os = "windows"))]
    {
        // Case 1: Running inside an AppImage
        if let Some(appimage_env) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
            let target = PathBuf::from(appimage_env);
            if is_writable_target(&target) && asset_name.ends_with(".AppImage") {
                let tmp_dl = target
                    .parent()
                    .unwrap_or_else(|| Path::new("/tmp"))
                    .join(format!(".opendownloader-dl-{}.AppImage", std::process::id()));
                let dl_res =
                    download_asset_to_file(client, asset_url, &tmp_dl, &info.latest_version, &state)
                        .await;
                if let Err(e) = dl_res {
                    let _ = std::fs::remove_file(&tmp_dl);
                    return Err(e);
                }
                let target_clone = target.clone();
                let replace_res = tokio::task::spawn_blocking(move || {
                    replace_executable_from_file(&tmp_dl, &target_clone)
                })
                .await
                .map_err(|e| format!("Update install task failed: {e}"))?;
                replace_res?;
                return Ok(UpdateState::ReadyToRestart {
                    message: format!(
                        "Updated AppImage to v{}. Restarting OpenDownloader…",
                        info.latest_version
                    ),
                    restart_path: Some(target),
                });
            }
        }

        // Case 2: User-writable binary (e.g. ~/.local/bin/opendownloader) + tar.gz release
        if let Some(exe) = current_exe_clean() {
            if is_writable_target(&exe) && asset_name.ends_with(".tar.gz") {
                let tmp_dir = std::env::temp_dir()
                    .join(format!("od-update-{}", std::process::id()));
                let _ = std::fs::remove_dir_all(&tmp_dir);
                std::fs::create_dir_all(&tmp_dir)
                    .map_err(|e| format!("Failed to create temp dir: {e}"))?;
                let archive = tmp_dir.join(asset_name);

                if let Err(e) = download_asset_to_file(
                    client,
                    asset_url,
                    &archive,
                    &info.latest_version,
                    &state,
                )
                .await
                {
                    let _ = std::fs::remove_dir_all(&tmp_dir);
                    return Err(e);
                }

                let exe_target = exe.clone();
                let tmp_dir_bg = tmp_dir.clone();
                let archive_bg = archive.clone();
                let install_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
                    let status = std::process::Command::new("tar")
                        .args(["-xzf"])
                        .arg(&archive_bg)
                        .arg("-C")
                        .arg(&tmp_dir_bg)
                        .status()
                        .map_err(|e| format!("Failed to run tar: {e}"))?;
                    if !status.success() {
                        let _ = std::fs::remove_dir_all(&tmp_dir_bg);
                        return Err("Failed to extract release archive".into());
                    }

                    let extracted = find_extracted_binary(&tmp_dir_bg, "opendownloader")
                        .ok_or_else(|| {
                            let _ = std::fs::remove_dir_all(&tmp_dir_bg);
                            "Extracted archive did not contain opendownloader binary".to_string()
                        })?;

                    // Also update bundled media tools (`bin/*`) beside the executable if present in the archive.
                    if let (Some(src_root), Some(dst_root)) = (extracted.parent(), exe_target.parent()) {
                        let src_bin = src_root.join("bin");
                        if src_bin.is_dir() {
                            let dst_bin = dst_root.join("bin");
                            if std::fs::create_dir_all(&dst_bin).is_ok() {
                                if let Ok(entries) = std::fs::read_dir(&src_bin) {
                                    for entry in entries.flatten() {
                                        let p = entry.path();
                                        if p.is_file() {
                                            if let Some(name) = p.file_name() {
                                                let _ = replace_executable_from_file(&p, &dst_bin.join(name));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    let res = replace_executable_from_file(&extracted, &exe_target);
                    let _ = std::fs::remove_dir_all(&tmp_dir_bg);
                    res
                })
                .await
                .map_err(|e| format!("Update extraction task failed: {e}"))?;

                install_res?;
                return Ok(UpdateState::ReadyToRestart {
                    message: format!(
                        "Updated to v{}. Restarting OpenDownloader…",
                        info.latest_version
                    ),
                    restart_path: Some(exe),
                });
            }
        }

        // Case 3: System package (/usr/bin/opendownloader via .deb/.rpm) — open release page
        open_url(&info.release_url);
        Ok(UpdateState::OpenedBrowser(format!(
            "Opened v{} download page (system install requires .deb/.rpm package upgrade).",
            info.latest_version
        )))
    }
}

/// Stream a release asset to `dest` with up to 3 retry attempts and live progress updates.
async fn download_asset_to_file(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    version: &str,
    state: &Option<Arc<Mutex<UpdateState>>>,
) -> Result<(), String> {
    let mut last_err = String::new();

    for attempt in 1..=3u32 {
        if attempt > 1 {
            tokio::time::sleep(Duration::from_secs(u64::from(attempt))).await;
        }
        match stream_asset_once(client, url, dest, version, state).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                let _ = std::fs::remove_file(dest);
                last_err = e;
            }
        }
    }

    Err(last_err)
}

async fn stream_asset_once(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    version: &str,
    state: &Option<Arc<Mutex<UpdateState>>>,
) -> Result<(), String> {
    let resp = client
        .get(url)
        .header(
            reqwest::header::USER_AGENT,
            format!("OpenDownloader/{CURRENT_VERSION}"),
        )
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Asset download returned HTTP {}", resp.status()));
    }

    let total = resp.content_length();
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to prepare update folder: {e}"))?;
    }

    let dest_owned = dest.to_path_buf();
    let file = Arc::new(Mutex::new(
        tokio::task::spawn_blocking(move || std::fs::File::create(&dest_owned))
            .await
            .map_err(|e| format!("Failed creating update file: {e}"))?
            .map_err(|e| format!("Failed creating update file: {e}"))?,
    ));

    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;
    let mut last_pct: Option<u8> = None;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Failed reading update bytes: {e}"))?;
        if bytes.is_empty() {
            continue;
        }
        downloaded += bytes.len() as u64;
        let f_clone = file.clone();
        tokio::task::spawn_blocking(move || {
            let mut f = f_clone.lock().unwrap();
            f.write_all(&bytes)
        })
        .await
        .map_err(|e| format!("Failed writing update file: {e}"))?
        .map_err(|e| format!("Failed writing update file: {e}"))?;

        if let Some(tot) = total.filter(|&t| t > 0) {
            let pct = ((downloaded.saturating_mul(100)) / tot).min(100) as u8;
            if last_pct != Some(pct) {
                last_pct = Some(pct);
                if let Some(st) = state {
                    *st.lock().unwrap() = UpdateState::Downloading {
                        version: version.to_string(),
                        progress: Some(pct),
                    };
                    crate::tray::wake_ui();
                }
            }
        }
    }

    if let Some(tot) = total {
        if downloaded != tot {
            return Err(format!(
                "Incomplete update download ({downloaded} of {tot} bytes)"
            ));
        }
    }
    if downloaded < 1024 {
        return Err("Downloaded update asset looks empty or truncated".into());
    }

    let f_clone = file.clone();
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        let mut f = f_clone.lock().unwrap();
        f.flush()?;
        f.sync_all()
    })
    .await
    .map_err(|e| format!("Failed syncing update file: {e}"))?
    .map_err(|e| format!("Failed syncing update file: {e}"))?;

    Ok(())
}

/// Launch a Windows installer via `ShellExecuteW` so UAC elevation (`highestAvailable`)
/// works properly instead of failing with `OS error 740: requires elevation`.
#[cfg(target_os = "windows")]
fn launch_installer_windows(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    const SW_SHOWNORMAL: i32 = 1;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }

    let op: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let dir: Option<Vec<u16>> = path
        .parent()
        .map(|p| p.as_os_str().encode_wide().chain(Some(0)).collect());

    let rc = unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
            SW_SHOWNORMAL,
        )
    };

    if rc > 32 {
        Ok(())
    } else if rc == 5 {
        Err("Installer elevation was canceled or denied by Windows UAC.".into())
    } else {
        Err(format!("Failed to launch Windows installer (ShellExecute code {rc})."))
    }
}

#[cfg(not(target_os = "windows"))]
fn is_writable_target(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let probe = parent.join(format!(".od-write-test-{}", std::process::id()));
    if std::fs::File::create(&probe).is_ok() {
        let _ = std::fs::remove_file(&probe);
        true
    } else {
        false
    }
}

/// Atomically replace `target` with `src_file`, staging inside `target.parent()` so
/// rename never fails with `EXDEV` across filesystems (e.g. `/tmp` tmpfs -> `/home`).
#[cfg(not(target_os = "windows"))]
fn replace_executable_from_file(src_file: &Path, target: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let parent = target
        .parent()
        .ok_or_else(|| "Cannot determine executable parent directory".to_string())?;
    let staging = parent.join(format!(".opendownloader-update-{}", std::process::id()));

    // Fast path: if `src_file` is already in the same directory, just chmod + rename.
    let same_dir = src_file.parent().map(|p| p == parent).unwrap_or(false);
    let staged_path = if same_dir {
        src_file.to_path_buf()
    } else {
        if let Err(e) = std::fs::copy(src_file, &staging) {
            let _ = std::fs::remove_file(&staging);
            return Err(format!("Failed to stage updated binary: {e}"));
        }
        staging
    };

    if let Err(e) = std::fs::set_permissions(&staged_path, std::fs::Permissions::from_mode(0o755)) {
        let _ = std::fs::remove_file(&staged_path);
        return Err(format!("Failed to mark binary executable: {e}"));
    }
    if let Ok(f) = std::fs::File::open(&staged_path) {
        let _ = f.sync_all();
    }
    std::fs::rename(&staged_path, target).map_err(|e| {
        let _ = std::fs::remove_file(&staged_path);
        format!("Failed to replace executable: {e}")
    })?;
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn find_extracted_binary(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let cand = p.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// Open a URL or local path in the user's default browser / file manager.
pub fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        const SW_SHOWNORMAL: i32 = 1;

        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }

        let op: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
        let target: Vec<u16> = std::ffi::OsStr::new(url)
            .encode_wide()
            .chain(Some(0))
            .collect();
        let rc = unsafe {
            ShellExecuteW(
                0,
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if rc <= 32 {
            let _ = std::process::Command::new("explorer").arg(url).spawn();
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if std::process::Command::new("xdg-open")
            .arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_err()
        {
            let _ = std::process::Command::new("gio")
                .args(["open", url])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fallback_asset_for_tag, is_newer, parse_semver, pick_asset, strip_deleted_suffix};
    use std::path::PathBuf;

    #[test]
    fn compares_semvers_properly() {
        assert_eq!(parse_semver("v1.0.0"), Some((1, 0, 0)));
        assert_eq!(parse_semver("1.2.3-rc1"), Some((1, 2, 3)));
        assert!(is_newer("v1.0.1", "1.0.0"));
        assert!(is_newer("v2.0.0", "1.9.9"));
        assert!(!is_newer("v1.0.0", "1.0.0"));
        assert!(!is_newer("v0.9.9", "1.0.0"));
    }

    #[test]
    fn picks_expected_platform_assets() {
        let assets = vec![
            (
                "opendownloader_1.1.0_amd64.deb".into(),
                "https://example/deb".into(),
            ),
            (
                "opendownloader-1.1.0-linux-x86_64.tar.gz".into(),
                "https://example/tgz".into(),
            ),
            (
                "OpenDownloader-1.1.0-x86_64.AppImage".into(),
                "https://example/appimage".into(),
            ),
            (
                "OpenDownloader-1.1.0-windows-x64-setup.exe".into(),
                "https://example/exe".into(),
            ),
        ];
        assert_eq!(
            pick_asset(&assets, true, false).unwrap().0,
            "OpenDownloader-1.1.0-windows-x64-setup.exe"
        );
        assert_eq!(
            pick_asset(&assets, false, true).unwrap().0,
            "OpenDownloader-1.1.0-x86_64.AppImage"
        );
        assert_eq!(
            pick_asset(&assets, false, false).unwrap().0,
            "opendownloader-1.1.0-linux-x86_64.tar.gz"
        );
    }

    #[test]
    fn strips_linux_deleted_suffix() {
        #[cfg(not(target_os = "windows"))]
        assert_eq!(
            strip_deleted_suffix(PathBuf::from("/home/u/.local/bin/opendownloader (deleted)")),
            PathBuf::from("/home/u/.local/bin/opendownloader")
        );
        assert_eq!(
            strip_deleted_suffix(PathBuf::from("/home/u/.local/bin/opendownloader")),
            PathBuf::from("/home/u/.local/bin/opendownloader")
        );
    }

    #[test]
    fn constructs_fallback_asset_urls() {
        let (win_name, win_url) = fallback_asset_for_tag("v1.0.5", true, false);
        assert_eq!(win_name, "OpenDownloader-1.0.5-windows-x64-setup.exe");
        assert!(win_url.ends_with("/v1.0.5/OpenDownloader-1.0.5-windows-x64-setup.exe"));

        let (app_name, _) = fallback_asset_for_tag("v1.0.5", false, true);
        assert_eq!(app_name, "OpenDownloader-1.0.5-x86_64.AppImage");

        let (tgz_name, _) = fallback_asset_for_tag("v1.0.5", false, false);
        assert_eq!(tgz_name, "opendownloader-1.0.5-linux-x86_64.tar.gz");
    }
}
