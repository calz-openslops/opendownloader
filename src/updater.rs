//! Self-update checker and installer backed by GitHub Releases
//! (`calz-openslops/opendownloader`).

use serde_json::Value;
use std::path::PathBuf;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_API_LATEST: &str =
    "https://api.github.com/repos/calz-openslops/opendownloader/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/calz-openslops/opendownloader/releases";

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
    Downloading(String),
    ReadyToRestart(String),
    InstallerLaunched(String),
    OpenedBrowser(String),
    Error(String),
}

/// Spawn a fresh instance of OpenDownloader with `--restarting` so it waits for
/// this process to release its single-instance bridge port before taking over.
pub fn spawn_restart_self() -> Result<(), String> {
    let exe = {
        #[cfg(not(target_os = "windows"))]
        {
            std::env::var_os("APPIMAGE")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| std::env::current_exe().ok())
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
pub fn pick_asset(assets: &[(String, String)], is_windows: bool, is_appimage: bool) -> Option<(String, String)> {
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
        .await
        .map_err(|e| format!("Network error while checking updates: {e}"))?;

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        // Repo has no published GitHub Release tag yet.
        return Ok(None);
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
pub async fn apply_update(client: &reqwest::Client, info: &UpdateInfo) -> Result<UpdateState, String> {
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
        let bytes = download_asset(client, asset_url).await?;
        let dest = std::env::temp_dir().join(asset_name);
        crate::state::write_atomic(&dest, &bytes)
            .map_err(|e| format!("Failed to save installer: {e}"))?;
        std::process::Command::new(&dest)
            .spawn()
            .map_err(|e| format!("Failed to launch installer: {e}"))?;
        return Ok(UpdateState::InstallerLaunched(format!(
            "Launched v{} installer. Closing OpenDownloader so setup can update files…",
            info.latest_version
        )));
    }

    #[cfg(not(target_os = "windows"))]
    {
        // Case 1: Running inside an AppImage
        if let Some(appimage_env) = std::env::var_os("APPIMAGE") {
            let target = PathBuf::from(appimage_env);
            if is_writable_target(&target) && asset_name.ends_with(".AppImage") {
                let bytes = download_asset(client, asset_url).await?;
                replace_executable(&target, &bytes)?;
                return Ok(UpdateState::ReadyToRestart(format!(
                    "Updated AppImage to v{}. Restarting OpenDownloader…",
                    info.latest_version
                )));
            }
        }

        // Case 2: User-writable binary (e.g. ~/.local/bin/opendownloader) + tar.gz release
        if let Ok(exe) = std::env::current_exe() {
            if is_writable_target(&exe) && asset_name.ends_with(".tar.gz") {
                let bytes = download_asset(client, asset_url).await?;
                let tmp_dir = std::env::temp_dir()
                    .join(format!("od-update-{}", std::process::id()));
                let _ = std::fs::remove_dir_all(&tmp_dir);
                std::fs::create_dir_all(&tmp_dir)
                    .map_err(|e| format!("Failed to create temp dir: {e}"))?;
                let archive = tmp_dir.join(asset_name);
                std::fs::write(&archive, &bytes)
                    .map_err(|e| format!("Failed to write archive: {e}"))?;

                let status = std::process::Command::new("tar")
                    .args(["-xzf"])
                    .arg(&archive)
                    .arg("-C")
                    .arg(&tmp_dir)
                    .status()
                    .map_err(|e| format!("Failed to run tar: {e}"))?;
                if !status.success() {
                    let _ = std::fs::remove_dir_all(&tmp_dir);
                    return Err("Failed to extract release archive".into());
                }

                let extracted = find_extracted_binary(&tmp_dir, "opendownloader")
                    .ok_or_else(|| "Extracted archive did not contain opendownloader binary".to_string())?;
                let bin_bytes = std::fs::read(&extracted)
                    .map_err(|e| format!("Failed to read extracted binary: {e}"))?;

                // Also update bundled media tools (`bin/*`) beside the executable if present in the archive.
                if let (Some(src_root), Some(dst_root)) = (extracted.parent(), exe.parent()) {
                    let src_bin = src_root.join("bin");
                    if src_bin.is_dir() {
                        let dst_bin = dst_root.join("bin");
                        if std::fs::create_dir_all(&dst_bin).is_ok() {
                            if let Ok(entries) = std::fs::read_dir(&src_bin) {
                                for entry in entries.flatten() {
                                    let p = entry.path();
                                    if p.is_file() {
                                        if let (Some(name), Ok(tool_bytes)) =
                                            (p.file_name(), std::fs::read(&p))
                                        {
                                            let _ = replace_executable(&dst_bin.join(name), &tool_bytes);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let _ = std::fs::remove_dir_all(&tmp_dir);

                replace_executable(&exe, &bin_bytes)?;
                return Ok(UpdateState::ReadyToRestart(format!(
                    "Updated to v{}. Restarting OpenDownloader…",
                    info.latest_version
                )));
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

async fn download_asset(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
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
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading update bytes: {e}"))?;
    Ok(bytes.to_vec())
}

#[cfg(not(target_os = "windows"))]
fn is_writable_target(path: &std::path::Path) -> bool {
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

#[cfg(not(target_os = "windows"))]
fn replace_executable(target: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let parent = target
        .parent()
        .ok_or_else(|| "Cannot determine executable parent directory".to_string())?;
    let staging = parent.join(format!(".opendownloader-update-{}", std::process::id()));
    std::fs::write(&staging, bytes)
        .map_err(|e| format!("Failed to stage updated binary: {e}"))?;
    std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("Failed to mark binary executable: {e}"))?;
    std::fs::rename(&staging, target).map_err(|e| {
        let _ = std::fs::remove_file(&staging);
        format!("Failed to replace executable: {e}")
    })?;
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn find_extracted_binary(dir: &std::path::Path, name: &str) -> Option<PathBuf> {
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

fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(url).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::{is_newer, parse_semver, pick_asset};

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
            ("opendownloader_1.1.0_amd64.deb".into(), "https://example/deb".into()),
            ("opendownloader-1.1.0-linux-x86_64.tar.gz".into(), "https://example/tgz".into()),
            ("OpenDownloader-1.1.0-x86_64.AppImage".into(), "https://example/appimage".into()),
            ("OpenDownloader-1.1.0-windows-x64-setup.exe".into(), "https://example/exe".into()),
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
}
