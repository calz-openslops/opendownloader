use crate::retry::RetryPolicy;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

pub const CONTROL_RUN: u8 = 0;
pub const CONTROL_PAUSE: u8 = 1;
pub const CONTROL_CANCEL: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Queued,
    Probing,
    Downloading,
    Paused,
    Completed,
    Failed,
    Canceled,
}

impl Status {
    pub fn as_str(&self) -> &'static str {
        match self {
            Status::Queued => "queued",
            Status::Probing => "probing",
            Status::Downloading => "downloading",
            Status::Paused => "paused",
            Status::Completed => "completed",
            Status::Failed => "failed",
            Status::Canceled => "canceled",
        }
    }
    pub fn is_active(&self) -> bool {
        matches!(self, Status::Queued | Status::Probing | Status::Downloading)
    }
}

/// Output format mode for a download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MediaFormat {
    /// Standard fast multithreaded HTTP file downloader.
    #[default]
    Direct,
    /// BitTorrent (`magnet:` link or `.torrent` file/URL).
    Torrent,
    /// Best available video + audio merged into MP4 (via yt-dlp).
    VideoBest,
    /// Up to 1080p MP4 (via yt-dlp).
    Video1080,
    /// Up to 720p MP4 (via yt-dlp).
    Video720,
    /// Up to 480p MP4 (via yt-dlp).
    Video480,
    /// Audio only converted to MP3 (via yt-dlp + ffmpeg).
    AudioMp3,
    /// Audio only as M4A (via yt-dlp).
    AudioM4a,
}

impl MediaFormat {
    pub const ALL: [MediaFormat; 8] = [
        MediaFormat::Direct,
        MediaFormat::Torrent,
        MediaFormat::VideoBest,
        MediaFormat::Video1080,
        MediaFormat::Video720,
        MediaFormat::Video480,
        MediaFormat::AudioMp3,
        MediaFormat::AudioM4a,
    ];

    pub fn is_torrent(self) -> bool {
        matches!(self, MediaFormat::Torrent)
    }

    pub fn is_media(self) -> bool {
        !matches!(self, MediaFormat::Direct | MediaFormat::Torrent)
    }

    pub fn label(self) -> &'static str {
        match self {
            MediaFormat::Direct => "Direct file",
            MediaFormat::Torrent => "Torrent (BitTorrent)",
            MediaFormat::VideoBest => "Video (Best MP4)",
            MediaFormat::Video1080 => "Video (1080p MP4)",
            MediaFormat::Video720 => "Video (720p MP4)",
            MediaFormat::Video480 => "Video (480p MP4)",
            MediaFormat::AudioMp3 => "Audio (MP3)",
            MediaFormat::AudioM4a => "Audio (M4A)",
        }
    }

    pub fn short_tag(self) -> Option<&'static str> {
        match self {
            MediaFormat::Direct => None,
            MediaFormat::Torrent => Some("TORRENT"),
            MediaFormat::VideoBest => Some("MP4"),
            MediaFormat::Video1080 => Some("1080P"),
            MediaFormat::Video720 => Some("720P"),
            MediaFormat::Video480 => Some("480P"),
            MediaFormat::AudioMp3 => Some("MP3"),
            MediaFormat::AudioM4a => Some("M4A"),
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "direct" | "file" => Some(Self::Direct),
            "torrent" | "magnet" | "bittorrent" => Some(Self::Torrent),
            "video_best" | "video" | "mp4" | "best" => Some(Self::VideoBest),
            "video_1080" | "1080p" | "1080" => Some(Self::Video1080),
            "video_720" | "720p" | "720" => Some(Self::Video720),
            "video_480" | "480p" | "480" => Some(Self::Video480),
            "audio_mp3" | "mp3" => Some(Self::AudioMp3),
            "audio_m4a" | "m4a" | "audio" => Some(Self::AudioM4a),
            _ => None,
        }
    }
}

/// User-visible state of one download. Cloned out for UI / API consumers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadSnapshot {
    pub id: u64,
    pub url: String,
    pub final_url: Option<String>,
    pub filename: String,
    pub forced_name: Option<String>,
    pub dest_dir: PathBuf,
    pub dest_path: String,
    pub total_size: Option<u64>,
    pub downloaded: u64,
    pub speed_bps: f64,
    pub status: Status,
    pub error: Option<String>,
    pub connections: usize,
    pub retries_total: u64,
    pub added_unix: u64,
    pub finished_unix: Option<u64>,
    pub referrer: Option<String>,
    pub cookies: Option<String>,
    pub headers: Vec<(String, String)>,
    pub sha256: Option<String>,
    #[serde(default)]
    pub format: MediaFormat,
}

/// Options for adding a download.
#[derive(Debug, Clone, Default)]
pub struct AddOptions {
    pub url: String,
    pub filename: Option<String>,
    pub dest_dir: Option<PathBuf>,
    pub connections: Option<usize>,
    pub referrer: Option<String>,
    pub cookies: Option<String>,
    pub headers: Vec<(String, String)>,
    pub sha256: Option<String>,
    pub format: Option<MediaFormat>,
}

/// UI color theme mode (V2 Neon2 — Night or Light).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    #[serde(alias = "night")]
    Dark,
    Light,
}

/// Cookie source for `yt-dlp` media downloads (YouTube, TikTok, Instagram, X, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CookieSource {
    #[default]
    None,
    /// Saved Netscape `cookies.txt` inside OpenDownloader's config directory.
    CookiesTxt,
    Firefox,
    Chrome,
    Brave,
    Edge,
    Chromium,
    Vivaldi,
    Opera,
}

impl CookieSource {
    pub const ALL: [CookieSource; 9] = [
        CookieSource::None,
        CookieSource::CookiesTxt,
        CookieSource::Firefox,
        CookieSource::Chrome,
        CookieSource::Brave,
        CookieSource::Edge,
        CookieSource::Chromium,
        CookieSource::Vivaldi,
        CookieSource::Opera,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CookieSource::None => "None (extension header only)",
            CookieSource::CookiesTxt => "Pasted cookies.txt",
            CookieSource::Firefox => "Browser: Firefox",
            CookieSource::Chrome => "Browser: Chrome",
            CookieSource::Brave => "Browser: Brave",
            CookieSource::Edge => "Browser: Edge",
            CookieSource::Chromium => "Browser: Chromium",
            CookieSource::Vivaldi => "Browser: Vivaldi",
            CookieSource::Opera => "Browser: Opera",
        }
    }

    pub fn browser_arg(self) -> Option<&'static str> {
        match self {
            CookieSource::Firefox => Some("firefox"),
            CookieSource::Chrome => Some("chrome"),
            CookieSource::Brave => Some("brave"),
            CookieSource::Edge => Some("edge"),
            CookieSource::Chromium => Some("chromium"),
            CookieSource::Vivaldi => Some("vivaldi"),
            CookieSource::Opera => Some("opera"),
            CookieSource::None | CookieSource::CookiesTxt => None,
        }
    }
}

/// Persisted application settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub download_dir: PathBuf,
    pub connections: usize,
    pub max_concurrent: usize,
    pub retry_max_attempts: u32,
    pub retry_base_ms: u64,
    pub retry_max_ms: u64,
    /// Start on login (XDG autostart).
    #[serde(default)]
    pub auto_start: bool,
    /// Keep running in background; closing window hides it, downloads + bridge stay active.
    #[serde(default)]
    pub run_background: bool,
    /// Preferred UI theme (`dark` or `light`).
    #[serde(default)]
    pub theme: ThemeMode,
    /// Cookie source for media downloads (`yt-dlp`).
    #[serde(default)]
    pub cookie_source: CookieSource,
    /// Normalized hostnames/domains that OpenDownloader should ignore.
    #[serde(default)]
    pub ignored_sites: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let download_dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("OpenDownloader");
        Settings {
            download_dir,
            connections: 8,
            max_concurrent: 4,
            retry_max_attempts: 5,
            retry_base_ms: 500,
            retry_max_ms: 30_000,
            auto_start: false,
            // Tray apps stay available so browser handoff works without a
            // visible window. Users can still turn this off in Settings.
            run_background: true,
            theme: ThemeMode::Dark,
            cookie_source: CookieSource::None,
            ignored_sites: Vec::new(),
        }
    }
}

pub(crate) struct Inner {
    pub handle: tokio::runtime::Handle,
    pub client: reqwest::Client,
    pub downloads: Mutex<Vec<DownloadSnapshot>>,
    pub controls: Mutex<HashMap<u64, Arc<AtomicU8>>>,
    pub tasks: Mutex<HashMap<u64, tokio::task::JoinHandle<()>>>,
    pub next_id: AtomicU64,
    pub settings: Mutex<Settings>,
    pub permits: Arc<Semaphore>,
    pub pending: Mutex<Vec<AddOptions>>,
    pub show_request: AtomicBool,
    pub quit_request: AtomicBool,
    pub config_dir: PathBuf,
    pub last_downloads_save: AtomicU64,
    pub downloads_save_lock: Mutex<()>,
}

impl Inner {
    pub fn control_for(&self, id: u64) -> Option<Arc<AtomicU8>> {
        self.controls.lock().unwrap().get(&id).cloned()
    }
    pub fn snapshot(&self, id: u64) -> Option<DownloadSnapshot> {
        self.downloads.lock().unwrap().iter().find(|d| d.id == id).cloned()
    }
    pub fn retry_policy(&self) -> RetryPolicy {
        let s = self.settings.lock().unwrap();
        RetryPolicy {
            max_attempts: s.retry_max_attempts,
            base_ms: s.retry_base_ms,
            max_ms: s.retry_max_ms,
            jitter: true,
        }
    }
    fn settings_path(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }
    fn downloads_path(&self) -> PathBuf {
        self.config_dir.join("downloads.json")
    }
    pub fn save_settings(&self) {
        let s = self.settings.lock().unwrap().clone();
        if let Ok(data) = serde_json::to_vec_pretty(&s) {
            let _ = crate::state::write_atomic(&self.settings_path(), &data);
        }
    }
    pub fn save_downloads(&self) {
        let list = self.downloads.lock().unwrap().clone();
        self.write_downloads_list(&list);
        self.last_downloads_save.store(now_unix(), Ordering::Relaxed);
    }
    pub fn save_downloads_throttled(&self) {
        let now = now_unix();
        let prev = self.last_downloads_save.load(Ordering::Relaxed);
        if now.saturating_sub(prev) >= 3
            && self
                .last_downloads_save
                .compare_exchange(prev, now, Ordering::SeqCst, Ordering::Relaxed)
                .is_ok()
        {
            let list = self.downloads.lock().unwrap().clone();
            self.write_downloads_list(&list);
        }
    }
    fn write_downloads_list(&self, list: &[DownloadSnapshot]) {
        let _guard = self.downloads_save_lock.lock().unwrap();
        let path = self.downloads_path();
        if let Ok(data) = serde_json::to_vec_pretty(list) {
            if crate::state::write_atomic(&path, &data).is_ok() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
                }
            }
        }
    }
}

/// Public handle to the download engine.
#[derive(Clone)]
pub struct Engine {
    pub(crate) inner: Arc<Inner>,
}

impl Engine {
    pub fn new(handle: tokio::runtime::Handle, config_dir: PathBuf) -> Engine {
        std::fs::create_dir_all(&config_dir).ok();
        let client = crate::http::build_client().expect("failed to build HTTP client");
        let settings = load_settings(&config_dir).unwrap_or_default();
        let max_concurrent = settings.max_concurrent.max(1);

        let (restored, resume_ids, max_id) = load_and_reconcile_downloads(&config_dir, &settings);
        let mut controls = HashMap::with_capacity(restored.len());
        for d in &restored {
            let init = if d.status == Status::Paused {
                CONTROL_PAUSE
            } else {
                CONTROL_RUN
            };
            controls.insert(d.id, Arc::new(AtomicU8::new(init)));
        }

        let inner = Arc::new(Inner {
            handle,
            client,
            downloads: Mutex::new(restored),
            controls: Mutex::new(controls),
            tasks: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(max_id.saturating_add(1).max(1)),
            settings: Mutex::new(settings),
            permits: Arc::new(Semaphore::new(max_concurrent)),
            pending: Mutex::new(Vec::new()),
            show_request: AtomicBool::new(false),
            quit_request: AtomicBool::new(false),
            config_dir,
            last_downloads_save: AtomicU64::new(0),
            downloads_save_lock: Mutex::new(()),
        });
        let engine = Engine { inner };

        if !resume_ids.is_empty() {
            engine.inner.save_downloads();
            // Auto-resume downloads that were actively running when the app/machine shut down.
            // Wait briefly so the GUI and system network interfaces finish settling on boot.
            let eng = engine.clone();
            engine.inner.handle.spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                for id in resume_ids {
                    let should_start = eng
                        .inner
                        .snapshot(id)
                        .map(|d| d.status == Status::Queued)
                        .unwrap_or(false)
                        && eng
                            .inner
                            .control_for(id)
                            .map(|c| c.load(Ordering::SeqCst) == CONTROL_RUN)
                            .unwrap_or(false);
                    if should_start {
                        eng.spawn(id);
                    }
                }
            });
        }

        engine
    }

    pub fn list(&self) -> Vec<DownloadSnapshot> {
        self.inner.downloads.lock().unwrap().clone()
    }

    pub fn settings(&self) -> Settings {
        self.inner.settings.lock().unwrap().clone()
    }

    pub fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.inner.handle.clone()
    }

    /// Add a download and start it. Returns the assigned id.
    pub fn add(&self, opts: AddOptions) -> u64 {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let settings = self.inner.settings.lock().unwrap().clone();

        let url = opts.url.trim().to_string();
        let format = opts.format.unwrap_or_else(|| {
            if crate::torrent::is_torrent_source(&url) {
                MediaFormat::Torrent
            } else {
                MediaFormat::Direct
            }
        });
        let forced_name = opts.filename.clone().filter(|s| !s.trim().is_empty()).map(|s| crate::filename::sanitize(&s));
        let display_name = forced_name
            .clone()
            .or_else(|| {
                if format.is_torrent() {
                    crate::torrent::display_name_from_source(&url)
                } else {
                    None
                }
            })
            .or_else(|| reqwest::Url::parse(&url).ok().and_then(|u| crate::filename::filename_from_url(&u)))
            .unwrap_or_else(|| "download".to_string());

        let dest_dir = opts.dest_dir.clone().unwrap_or_else(|| settings.download_dir.clone());
        let connections = if format.is_torrent() {
            0
        } else {
            opts.connections.unwrap_or(settings.connections).clamp(1, 64)
        };

        let snap = DownloadSnapshot {
            id,
            url,
            final_url: None,
            filename: display_name,
            forced_name,
            dest_dir,
            dest_path: String::new(),
            total_size: None,
            downloaded: 0,
            speed_bps: 0.0,
            status: Status::Queued,
            error: None,
            connections,
            retries_total: 0,
            added_unix: now_unix(),
            finished_unix: None,
            referrer: opts.referrer,
            cookies: opts.cookies,
            headers: opts.headers,
            sha256: opts.sha256,
            format,
        };

        self.inner.downloads.lock().unwrap().push(snap);
        self.inner.controls.lock().unwrap().insert(id, Arc::new(AtomicU8::new(CONTROL_RUN)));
        self.inner.save_downloads();
        self.spawn(id);
        id
    }

    fn spawn(&self, id: u64) {
        let inner = self.inner.clone();
        let fmt = inner
            .snapshot(id)
            .map(|d| d.format)
            .unwrap_or(MediaFormat::Direct);
        let task = if fmt.is_torrent() {
            self.inner.handle.spawn(crate::torrent::execute(inner, id))
        } else if fmt.is_media() {
            self.inner.handle.spawn(crate::media::execute(inner, id))
        } else {
            self.inner.handle.spawn(crate::download::execute(inner, id))
        };
        self.inner.tasks.lock().unwrap().insert(id, task);
    }

    /// Trigger a background install/update of `yt-dlp` into OpenDownloader's managed bin folder.
    pub fn spawn_install_ytdlp(&self, status: Arc<Mutex<Option<String>>>) {
        let client = self.inner.client.clone();
        self.inner.handle.spawn(async move {
            *status.lock().unwrap() = Some("Downloading yt-dlp…".into());
            match crate::media::install_or_update_ytdlp(&client).await {
                Ok(path) => {
                    *status.lock().unwrap() = Some(format!("yt-dlp ready ({})", path.display()));
                }
                Err(e) => {
                    *status.lock().unwrap() = Some(format!("Failed: {e}"));
                }
            }
        });
    }

    /// Check GitHub Releases for a newer OpenDownloader version.
    pub fn spawn_check_update(&self, state: Arc<Mutex<crate::updater::UpdateState>>) {
        self.inner.handle.spawn(async move {
            *state.lock().unwrap() = crate::updater::UpdateState::Checking;
            crate::tray::wake_ui();
            let next = match crate::updater::build_updater_client() {
                Ok(client) => match crate::updater::check_for_updates(&client).await {
                    Ok(Some(info)) => crate::updater::UpdateState::Available(info),
                    Ok(None) => crate::updater::UpdateState::UpToDate,
                    Err(e) => crate::updater::UpdateState::Error(e),
                },
                Err(e) => crate::updater::UpdateState::Error(e),
            };
            *state.lock().unwrap() = next;
            crate::tray::wake_ui();
        });
    }

    /// Download and apply an available OpenDownloader update.
    pub fn spawn_apply_update(
        &self,
        info: crate::updater::UpdateInfo,
        state: Arc<Mutex<crate::updater::UpdateState>>,
    ) {
        self.inner.handle.spawn(async move {
            *state.lock().unwrap() = crate::updater::UpdateState::Downloading {
                version: info.latest_version.clone(),
                progress: None,
            };
            crate::tray::wake_ui();
            let next = match crate::updater::build_updater_client() {
                Ok(client) => match crate::updater::apply_update(&client, &info, Some(state.clone())).await {
                    Ok(done) => done,
                    Err(e) => crate::updater::UpdateState::Error(e),
                },
                Err(e) => crate::updater::UpdateState::Error(e),
            };
            *state.lock().unwrap() = next;
            crate::tray::wake_ui();
        });
    }

    pub fn pause(&self, id: u64) {
        if let Some(c) = self.inner.control_for(id) {
            c.store(CONTROL_PAUSE, Ordering::SeqCst);
        }
        // If queued and not yet spawned (e.g. during boot auto-resume grace period),
        // transition immediately to Paused and persist.
        let was_queued_without_task = self
            .inner
            .snapshot(id)
            .map(|d| d.status == Status::Queued)
            .unwrap_or(false)
            && !self.inner.tasks.lock().unwrap().contains_key(&id);
        if was_queued_without_task {
            update(&self.inner, id, |d| {
                d.status = Status::Paused;
                d.speed_bps = 0.0;
            });
        }
    }

    pub fn resume(&self, id: u64) {
        // only resume paused/failed/canceled; ignore if currently active or completed
        if let Some(d) = self.inner.snapshot(id) {
            if d.status.is_active() || d.status == Status::Completed {
                return;
            }
        }
        update(&self.inner, id, |d| {
            d.status = Status::Queued;
            d.error = None;
        });
        {
            let mut controls = self.inner.controls.lock().unwrap();
            let c = controls
                .entry(id)
                .or_insert_with(|| Arc::new(AtomicU8::new(CONTROL_RUN)));
            c.store(CONTROL_RUN, Ordering::SeqCst);
        }
        self.spawn(id);
    }

    /// Retry a failed download (resumes partial progress if available).
    pub fn retry(&self, id: u64) {
        self.resume(id);
    }

    pub fn cancel(&self, id: u64) {
        if let Some(c) = self.inner.control_for(id) {
            c.store(CONTROL_CANCEL, Ordering::SeqCst);
        }
        // if it's not running, mark canceled + clean up files
        let active = self.inner.snapshot(id).map(|d| d.status.is_active()).unwrap_or(false);
        let has_task = self.inner.tasks.lock().unwrap().contains_key(&id);
        if !active || !has_task {
            update(&self.inner, id, |d| d.status = Status::Canceled);
            remove_partials(&self.inner, id);
        }
    }

    /// Remove a download from the list and delete any partial files.
    pub fn remove(&self, id: u64) {
        self.cancel(id);
        remove_partials(&self.inner, id);
        self.inner.downloads.lock().unwrap().retain(|d| d.id != id);
        self.inner.controls.lock().unwrap().remove(&id);
        self.inner.tasks.lock().unwrap().remove(&id);
        self.inner.save_downloads();
    }

    /// Gracefully flush all active downloads to disk and persist `downloads.json`
    /// before process exit (Quit, Restart, OS shutdown, or SIGTERM).
    /// Downloads that were actively running are saved with `Status::Downloading` so
    /// they automatically resume on next launch; explicitly paused downloads remain `Paused`.
    pub fn shutdown(&self) {
        let active_ids: Vec<u64> = {
            let list = self.inner.downloads.lock().unwrap();
            list.iter()
                .filter(|d| d.status.is_active())
                .map(|d| d.id)
                .collect()
        };

        if !active_ids.is_empty() {
            // Ask every active worker to flush its buffers, sync_data(.part), and save .odlstate.
            for &id in &active_ids {
                if let Some(c) = self.inner.control_for(id) {
                    let _ = c.compare_exchange(
                        CONTROL_RUN,
                        CONTROL_PAUSE,
                        Ordering::SeqCst,
                        Ordering::Relaxed,
                    );
                }
            }

            // Wait up to 1.5s for workers to finish flushing cleanly.
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
            while std::time::Instant::now() < deadline {
                let any_running = {
                    let tasks = self.inner.tasks.lock().unwrap();
                    active_ids
                        .iter()
                        .any(|id| tasks.get(id).map(|h| !h.is_finished()).unwrap_or(false))
                };
                if !any_running {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
        }

        // Snapshot final download list; restore active status for shutdown-interrupted items
        // so they resume automatically on next boot/restart.
        let mut to_save = self.inner.downloads.lock().unwrap().clone();
        for d in &mut to_save {
            d.speed_bps = 0.0;
            if active_ids.contains(&d.id) && d.status == Status::Paused {
                d.status = Status::Downloading;
            }
        }
        self.inner.write_downloads_list(&to_save);
    }

    /// Queue a download request for the GUI to show a "choose folder" popup (does NOT auto-start).
    pub fn push_pending(&self, opts: AddOptions) {
        self.inner.pending.lock().unwrap().push(opts);
        self.request_show();
    }

    /// Take all pending add-requests (e.g. from the browser bridge).
    pub fn drain_pending(&self) -> Vec<AddOptions> {
        std::mem::take(&mut *self.inner.pending.lock().unwrap())
    }

    /// Request the GUI to show/focus the window (e.g. from `/show` or single-instance relaunch).
    pub fn request_show(&self) {
        self.inner.show_request.store(true, Ordering::SeqCst);
        crate::tray::wake_show();
    }

    pub fn take_show_request(&self) -> bool {
        self.inner.show_request.swap(false, Ordering::SeqCst)
    }

    /// Request a full quit (tray menu / settings button), even in background mode.
    pub fn request_quit(&self) {
        self.inner.quit_request.store(true, Ordering::SeqCst);
        crate::tray::wake_quit();
    }

    pub fn take_quit_request(&self) -> bool {
        self.inner.quit_request.swap(false, Ordering::SeqCst)
    }

    /// Enable/disable auto-startup at login (writes/removes `~/.config/autostart/opendownloader.desktop`).
    pub fn set_auto_start(&self, enabled: bool) {
        self.inner.settings.lock().unwrap().auto_start = enabled;
        self.inner.save_settings();
        apply_autostart(enabled);
    }

    /// Keep running in background when window is closed.
    pub fn set_run_background(&self, enabled: bool) {
        self.inner.settings.lock().unwrap().run_background = enabled;
        self.inner.save_settings();
    }

    /// Persist the preferred UI color theme.
    pub fn set_theme(&self, theme: ThemeMode) {
        self.inner.settings.lock().unwrap().theme = theme;
        self.inner.save_settings();
    }

    /// Persist the cookie source used for media (`yt-dlp`) downloads.
    pub fn set_cookie_source(&self, source: CookieSource) {
        self.inner.settings.lock().unwrap().cookie_source = source;
        self.inner.save_settings();
    }

    /// Return the configured ignored site domains.
    pub fn ignored_sites(&self) -> Vec<String> {
        self.inner.settings.lock().unwrap().ignored_sites.clone()
    }

    /// Normalize and add a domain/URL to the ignored sites list. Returns the normalized domain if added.
    pub fn add_ignored_site(&self, raw: &str) -> Option<String> {
        let domain = normalize_site_rule(raw)?;
        let mut s = self.inner.settings.lock().unwrap();
        if !s.ignored_sites.iter().any(|x| x == &domain) {
            s.ignored_sites.push(domain.clone());
            s.ignored_sites.sort();
            drop(s);
            self.inner.save_settings();
        }
        Some(domain)
    }

    /// Remove a domain from the ignored sites list.
    pub fn remove_ignored_site(&self, domain: &str) {
        let target = domain.trim().to_ascii_lowercase();
        let mut s = self.inner.settings.lock().unwrap();
        let before = s.ignored_sites.len();
        s.ignored_sites.retain(|x| x != &target);
        let changed = s.ignored_sites.len() != before;
        drop(s);
        if changed {
            self.inner.save_settings();
        }
    }

    /// Returns the matching ignored rule if `url` belongs to an ignored site.
    pub fn match_ignored_url(&self, url: &str) -> Option<String> {
        let sites = self.inner.settings.lock().unwrap().ignored_sites.clone();
        match_ignored_host(url, &sites)
    }

    /// Path to OpenDownloader's saved Netscape `cookies.txt` file.
    pub fn cookies_txt_path(&self) -> PathBuf {
        self.inner.config_dir.join("cookies.txt")
    }

    /// True if a non-empty `cookies.txt` has been saved.
    pub fn has_cookies_txt(&self) -> bool {
        std::fs::metadata(self.cookies_txt_path())
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false)
    }

    /// Load the saved `cookies.txt` contents (if any) for editing.
    pub fn load_cookies_txt(&self) -> String {
        std::fs::read_to_string(self.cookies_txt_path()).unwrap_or_default()
    }

    /// Validate and save Netscape `cookies.txt` content with owner-only permissions on Unix.
    /// Returns the number of valid cookie entries saved.
    pub fn save_cookies_txt(&self, raw: &str) -> Result<usize, String> {
        let trimmed = raw.trim();
        let path = self.cookies_txt_path();
        if trimmed.is_empty() {
            let _ = std::fs::remove_file(&path);
            return Ok(0);
        }

        let (normalized, count) = normalize_netscape_cookies(trimmed)?;
        crate::state::write_atomic(&path, normalized.as_bytes())
            .map_err(|e| format!("failed to write cookies.txt: {e}"))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }

        self.set_cookie_source(CookieSource::CookiesTxt);
        Ok(count)
    }

    /// Delete the saved `cookies.txt` file.
    pub fn clear_cookies_txt(&self) {
        let _ = std::fs::remove_file(self.cookies_txt_path());
        let mut s = self.inner.settings.lock().unwrap();
        if s.cookie_source == CookieSource::CookiesTxt {
            s.cookie_source = CookieSource::None;
        }
        drop(s);
        self.inner.save_settings();
    }

    pub fn clear_finished(&self) {
        self.inner.downloads.lock().unwrap().retain(|d| d.status.is_active() || d.status == Status::Paused);
        self.inner.save_downloads();
    }

    // ---- settings ----
    pub fn set_download_dir(&self, dir: PathBuf) {
        self.inner.settings.lock().unwrap().download_dir = dir;
        self.inner.save_settings();
    }
    pub fn set_connections(&self, n: usize) {
        self.inner.settings.lock().unwrap().connections = n.clamp(1, 64);
        self.inner.save_settings();
    }
    pub fn set_max_concurrent(&self, n: usize) {
        let n = n.clamp(1, 32);
        self.inner.settings.lock().unwrap().max_concurrent = n;
        self.inner.save_settings();
    }
    pub fn set_retry(&self, max_attempts: u32, base_ms: u64, max_ms: u64) {
        {
            let mut s = self.inner.settings.lock().unwrap();
            s.retry_max_attempts = max_attempts;
            s.retry_base_ms = base_ms.max(50);
            s.retry_max_ms = max_ms.max(s.retry_base_ms);
        }
        self.inner.save_settings();
    }
}

fn remove_partials(inner: &Arc<Inner>, id: u64) {
    if let Some(d) = inner.snapshot(id) {
        if !d.dest_path.is_empty() {
            let part = part_with_suffix(std::path::Path::new(&d.dest_path));
            let st = crate::state::state_path_for(&part);
            let _ = std::fs::remove_file(part);
            let _ = std::fs::remove_file(st);
        }
    }
}

fn part_with_suffix(dest: &std::path::Path) -> PathBuf {
    let mut s = dest.as_os_str().to_os_string();
    s.push(".part");
    PathBuf::from(s)
}

// ---- shared mutation helpers used by download.rs ----

pub(crate) fn update(inner: &Arc<Inner>, id: u64, f: impl FnOnce(&mut DownloadSnapshot)) {
    let mut significant = false;
    let mut touched = false;
    {
        let mut list = inner.downloads.lock().unwrap();
        if let Some(d) = list.iter_mut().find(|d| d.id == id) {
            let prev_status = d.status;
            let prev_name = d.filename.clone();
            let prev_dest = d.dest_path.clone();
            let prev_total = d.total_size;
            let prev_err = d.error.clone();
            f(d);
            touched = true;
            significant = d.status != prev_status
                || d.filename != prev_name
                || d.dest_path != prev_dest
                || d.total_size != prev_total
                || d.error != prev_err;
        }
    }
    if significant {
        inner.save_downloads();
    } else if touched {
        inner.save_downloads_throttled();
    }
}

pub(crate) fn set_status(inner: &Arc<Inner>, id: u64, status: Status) {
    update(inner, id, |d| d.status = status);
}

pub(crate) fn update_downloaded(inner: &Arc<Inner>, id: u64, downloaded: u64) {
    {
        let mut list = inner.downloads.lock().unwrap();
        if let Some(d) = list.iter_mut().find(|d| d.id == id) {
            d.downloaded = downloaded;
        }
    }
    inner.save_downloads_throttled();
}

pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn load_settings(config_dir: &std::path::Path) -> Option<Settings> {
    let data = std::fs::read(config_dir.join("settings.json")).ok()?;
    serde_json::from_slice(&data).ok()
}

fn load_downloads(config_dir: &std::path::Path) -> Vec<DownloadSnapshot> {
    let Ok(data) = std::fs::read(config_dir.join("downloads.json")) else {
        return Vec::new();
    };
    serde_json::from_slice(&data).unwrap_or_default()
}

/// Load persisted downloads, reconcile progress against on-disk `.odlstate`/`.part` files,
/// recover any orphaned `.odlstate` sidecars in `settings.download_dir`, and return
/// `(downloads, ids_to_auto_resume, max_id)`.
fn load_and_reconcile_downloads(
    config_dir: &std::path::Path,
    settings: &Settings,
) -> (Vec<DownloadSnapshot>, Vec<u64>, u64) {
    let mut list = load_downloads(config_dir);
    let mut resume_ids = Vec::new();
    let mut max_id = 0u64;

    for d in &mut list {
        max_id = max_id.max(d.id);
        d.speed_bps = 0.0;

        // Reconcile durable progress for incomplete direct HTTP downloads from sidecar state.
        if d.format == MediaFormat::Direct
            && d.status != Status::Completed
            && d.status != Status::Canceled
            && !d.dest_path.is_empty()
        {
            let dest = std::path::Path::new(&d.dest_path);
            let part = part_with_suffix(dest);
            let st_path = crate::state::state_path_for(&part);
            if let Some(st) = crate::state::load(&st_path) {
                if let Ok(meta) = std::fs::metadata(&st.part_path) {
                    d.downloaded = crate::state::recovered_downloaded_bytes(&st, meta.len());
                    if st.total_size.is_some() {
                        d.total_size = st.total_size;
                    }
                }
            } else if dest.is_file() && !part.exists() {
                // Edge case: power loss happened right after `.part -> dest` rename
                // before `downloads.json` recorded Completed.
                if let Ok(meta) = std::fs::metadata(dest) {
                    let len = meta.len();
                    if d.total_size.map(|t| t == len).unwrap_or(len > 0) {
                        d.downloaded = len;
                        d.total_size = Some(len);
                        d.status = Status::Completed;
                        d.finished_unix = Some(now_unix());
                        d.error = None;
                    }
                }
            }
        }

        if d.status.is_active() {
            d.status = Status::Queued;
            d.error = None;
            resume_ids.push(d.id);
        }
    }

    // Also recover any orphaned `.part.odlstate` files in the default download directory
    // (e.g. downloads interrupted on v1.0.4 before `downloads.json` existed).
    if let Ok(rd) = std::fs::read_dir(&settings.download_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("odlstate") {
                continue;
            }
            let Some(st) = crate::state::load(&p) else {
                continue;
            };
            let part_path = std::path::Path::new(&st.part_path);
            let Ok(part_meta) = std::fs::metadata(part_path) else {
                continue;
            };
            let already_known = list.iter().any(|d| {
                (!d.dest_path.is_empty() && d.dest_path == st.dest_path)
                    || (d.url == st.url && d.status != Status::Completed)
            });
            if already_known {
                continue;
            }
            max_id = max_id.saturating_add(1);
            let dest_dir = std::path::Path::new(&st.dest_path)
                .parent()
                .map(|x| x.to_path_buf())
                .unwrap_or_else(|| settings.download_dir.clone());
            let downloaded = crate::state::recovered_downloaded_bytes(&st, part_meta.len());
            list.push(DownloadSnapshot {
                id: max_id,
                url: st.url,
                final_url: st.final_url,
                filename: st.filename,
                forced_name: None,
                dest_dir,
                dest_path: st.dest_path,
                total_size: st.total_size,
                downloaded,
                speed_bps: 0.0,
                status: Status::Paused,
                error: None,
                connections: settings.connections,
                retries_total: st.retries_total,
                added_unix: now_unix(),
                finished_unix: None,
                referrer: None,
                cookies: None,
                headers: Vec::new(),
                sha256: st.sha256,
                format: MediaFormat::Direct,
            });
        }
    }

    (list, resume_ids, max_id)
}

/// Enable or disable launch-at-login (`~/.config/autostart` on Linux, `HKCU\...\Run` on Windows).
#[cfg(target_os = "linux")]
pub fn apply_autostart(enabled: bool) {
    let Some(config) = dirs::config_dir() else { return };
    let dir = config.join("autostart");
    let path = dir.join("opendownloader.desktop");
    if enabled {
        let _ = std::fs::create_dir_all(&dir);
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "opendownloader".to_string());
        // `--hidden` starts in the tray instead of popping a window at login.
        let contents = format!(
            "[Desktop Entry]\nType=Application\nName=OpenDownloader\nExec={} --hidden\nIcon=opendownloader\nTerminal=false\nCategories=Network;FileTransfer;Utility;\nX-GNOME-Autostart-enabled=true\n",
            desktop_exec_quote(&exe)
        );
        let _ = std::fs::write(&path, contents);
    } else {
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(target_os = "windows")]
pub fn apply_autostart(enabled: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE_NAME: &str = "OpenDownloader";

    if enabled {
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "opendownloader.exe".to_string());
        let value = format!("\"{exe}\" --hidden");
        let _ = std::process::Command::new("reg")
            .args(["add", RUN_KEY, "/v", VALUE_NAME, "/t", "REG_SZ", "/d", &value, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    } else {
        let _ = std::process::Command::new("reg")
            .args(["delete", RUN_KEY, "/v", VALUE_NAME, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn apply_autostart(_enabled: bool) {}

/// Quote a path for the `Exec=` key of a freedesktop `.desktop` file.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_exec_quote(path: &str) -> String {
    // `%` introduces field codes in Exec; a literal percent must be doubled.
    let path = path.replace('%', "%%");
    const SPECIAL: &str = "\"'\\$`()[]{}<>|&;*?!#~";
    if !path
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || SPECIAL.contains(c))
    {
        return path;
    }
    let mut out = String::with_capacity(path.len() + 2);
    out.push('"');
    for ch in path.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '`' => out.push_str("\\`"),
            '$' => out.push_str("\\$"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Normalize a user-entered domain or URL into a lowercase host rule (e.g. `"netflix.com"`).
pub fn normalize_site_rule(raw: &str) -> Option<String> {
    let mut s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    if s.contains("://") {
        if let Ok(u) = reqwest::Url::parse(&s) {
            s = u.host_str()?.to_ascii_lowercase();
        }
    } else {
        // Strip leading wildcards / path / port
        s = s.trim_start_matches("*.").trim_start_matches('.').to_string();
        if let Some((host_port, _)) = s.split_once('/') {
            s = host_port.to_string();
        }
        if let Some((host, _)) = s.split_once(':') {
            s = host.to_string();
        }
    }
    let s = s
        .trim()
        .trim_start_matches("www.")
        .trim_matches('.')
        .to_string();
    if s.is_empty() || s.contains(char::is_whitespace) {
        return None;
    }
    Some(s)
}

/// Returns the matching rule if `url`'s host equals a rule or is a subdomain of it.
pub fn match_ignored_host(url: &str, rules: &[String]) -> Option<String> {
    if rules.is_empty() {
        return None;
    }
    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let host_no_www = host.strip_prefix("www.").unwrap_or(&host);

    for rule in rules {
        let Some(r) = normalize_site_rule(rule) else {
            continue;
        };
        if host == r
            || host_no_www == r
            || host.ends_with(&format!(".{r}"))
        {
            return Some(r);
        }
    }
    None
}

/// Validate and normalize pasted Netscape `cookies.txt` text.
/// Ensures the `# Netscape HTTP Cookie File` header is present and counts valid rows.
pub fn normalize_netscape_cookies(raw: &str) -> Result<(String, usize), String> {
    let mut has_header = false;
    let mut valid_rows = 0usize;
    let mut lines: Vec<&str> = Vec::new();

    for line in raw.lines() {
        let l = line.trim_end_matches('\r');
        let trimmed = l.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("# Netscape HTTP Cookie File")
            || trimmed.starts_with("# HTTP Cookie File")
        {
            has_header = true;
            lines.push(l);
            continue;
        }
        // `#HttpOnly_...` is a valid Netscape cookie line, not a comment.
        if trimmed.starts_with('#') && !trimmed.starts_with("#HttpOnly_") {
            lines.push(l);
            continue;
        }
        let cols: Vec<&str> = l.split('\t').collect();
        if cols.len() >= 6 {
            valid_rows += 1;
            lines.push(l);
        }
    }

    if valid_rows == 0 {
        return Err(
            "No valid Netscape cookie lines found. Export cookies in Netscape cookies.txt format (tab-separated)."
                .into(),
        );
    }

    let mut out = String::new();
    if !has_header {
        out.push_str("# Netscape HTTP Cookie File\n");
    }
    for l in lines {
        out.push_str(l);
        out.push('\n');
    }
    Ok((out, valid_rows))
}

#[cfg(test)]
mod tests {
    use super::{
        desktop_exec_quote, match_ignored_host, normalize_netscape_cookies, normalize_site_rule,
    };

    #[test]
    fn normalizes_and_matches_ignored_sites() {
        assert_eq!(normalize_site_rule("https://www.Netflix.com/watch/123"), Some("netflix.com".into()));
        assert_eq!(normalize_site_rule("*.example.org/path"), Some("example.org".into()));
        assert_eq!(normalize_site_rule("   "), None);

        let rules = vec!["netflix.com".to_string(), "example.org".to_string()];
        assert_eq!(
            match_ignored_host("https://www.netflix.com/title/1", &rules),
            Some("netflix.com".into())
        );
        assert_eq!(
            match_ignored_host("https://cdn.sub.example.org/video.mp4", &rules),
            Some("example.org".into())
        );
        assert_eq!(match_ignored_host("https://notnetflix.com/a", &rules), None);
    }

    #[test]
    fn normalizes_netscape_cookies_and_adds_header() {
        let raw = ".youtube.com\tTRUE\t/\tTRUE\t1999999999\tSID\tabc123\n#HttpOnly_.tiktok.com\tTRUE\t/\tTRUE\t1999999999\tsessionid\txyz789\n";
        let (norm, count) = normalize_netscape_cookies(raw).expect("valid netscape cookies");
        assert_eq!(count, 2);
        assert!(norm.starts_with("# Netscape HTTP Cookie File\n"));
        assert!(norm.contains("#HttpOnly_.tiktok.com"));
    }

    #[test]
    fn rejects_invalid_cookie_text() {
        assert!(normalize_netscape_cookies("just some random text").is_err());
    }

    #[test]
    fn quotes_plain_paths_without_changes() {
        assert_eq!(desktop_exec_quote("/usr/bin/opendownloader"), "/usr/bin/opendownloader");
    }

    #[test]
    fn quotes_paths_with_spaces_and_metacharacters() {
        assert_eq!(
            desktop_exec_quote("/home/me/My Apps/opendownloader"),
            "\"/home/me/My Apps/opendownloader\""
        );
        assert_eq!(desktop_exec_quote("/tmp/a$b"), "\"/tmp/a\\$b\"");
        assert_eq!(desktop_exec_quote("/tmp/100%"), "/tmp/100%%");
    }
}
