# OpenDownloader

A **fast, robust, multithreaded download manager for Linux and Windows** — built with Rust and `egui`, paired with a `yt-dlp` + `ffmpeg` media engine and an IDM-style **browser extension**.

*A product family of [openslops.com](https://openslops.com).*

---

## Features

### Parallel Segmented File Engine
- **Segmented parallel downloads:** Splits `Range`-capable `http(s)` files into chunks across 1–64 connections (default 8) with work-stealing load balancing, HTTP/2 adaptive windows, and TCP keepalive.
- **Exact byte integrity:** Requests `Accept-Encoding: identity` (no silent decompression corruption), writes chunks at exact file offsets, verifies `Content-Length` + optional **SHA-256**, and atomically renames `.part` → final file without clobbering (`name (1).ext`).
- **Automatic retry & durable resume:** Per-chunk exponential backoff + jitter, `Retry-After` handling, `If-Range` (`ETag`/`Last-Modified`) safety, and `.odlstate` sidecars so downloads survive pauses and app restarts.

### Video & Audio Downloader (`yt-dlp` + `ffmpeg`)
- Download from **YouTube, Vimeo, TikTok, Twitch, X, HLS (`.m3u8`), DASH (`.mpd`)**, and 1,000+ other sites.
- Choose output format & quality right before starting:
  - **Video (Best MP4)**, **1080p MP4**, **720p MP4**, **480p MP4**
  - **Audio (MP3)**, **Audio (M4A)**
  - **Direct file** (fast segmented Rust engine)
- **Rename before download:** Set a custom output file name directly in the **New download** dialog.
- **One-click `yt-dlp` setup:** Automatically downloads the standalone `yt-dlp` binary on first media download (or via **Settings → MEDIA ENGINE → Install / Update yt-dlp**). Automatically detects `ffmpeg` and JS runtimes (`deno`, `bun`, `node >= 22`, including `~/.nvm` / `~/.fnm` / `~/.deno`).
- **Built-in Site Cookies:** Supports both **Pasted Netscape `cookies.txt`** (stored locally with `0600` permissions on Linux) and **Browser Cookie Profiles** (Firefox, Chrome, Brave, Edge, Chromium, Vivaldi, Opera) for authenticated or bot-checked sites.

### BitTorrent (`magnet:` & `.torrent`)
- Built-in pure-Rust BitTorrent engine (`librqbit` with DHT, trackers, and peer exchange).
- Paste any `magnet:` link or `.torrent` URL, **drag-and-drop a `.torrent` file** onto the window, or right-click a magnet link in the browser extension → **Download with OpenDownloader**.
- Live peer count, download speed, progress bar, Pause/Resume, Cancel, and **Open folder / Open file** on completion.

### Modern Neon2 UI & System Tray
- **Night & Light modes** (V2 Neon2 palette in [Style.md](Style.md)) configurable in **Settings → APPEARANCE**.
- **System tray background mode:**
  - **Linux:** freedesktop StatusNotifierItem (`ksni`, no GTK/AppIndicator package deps).
  - **Windows:** native Win32 notification-area tray icon (`tray-icon`).
- **Autostart on login** (`--hidden` straight to tray) and **built-in Check & Update** in **Settings → UPDATES**.

### IDM-Style Browser Extension (`browser-extension/`)
- **Passive media sniffer:** Detects hidden HLS (`.m3u8`), DASH (`.mpd`), MP4/WebM, and audio streams via `webRequest` + DOM scanning and surfaces a live count badge on the toolbar icon.
- **Floating video download bar:** Compact Shadow-DOM **↓ Download video | MP3** overlay on playing `<video>` elements (toggleable in extension settings).
- **Popup & context menus:** One-click **Video (MP4)**, **MP3**, **M4A**, optional auto-intercept of browser downloads, and optional cookie forwarding to the local `127.0.0.1` bridge.

---

## Install

Download prebuilt packages from **[GitHub Releases](https://github.com/calz-openslops/opendownloader/releases/latest)**:

- **Linux:**
  - Debian / Ubuntu / Zorin OS / Mint: `.deb` (`sudo apt install ./opendownloader_*.deb`)
  - Fedora / RHEL / openSUSE: `.rpm` (`sudo dnf install ./opendownloader-*.rpm`)
  - Any Linux distro: `.AppImage` (`chmod +x` and run) or `.tar.gz`
- **Windows:**
  - Installer: `OpenDownloader-*-windows-x64-setup.exe`
  - Enterprise / GPO / Intune MSI: `OpenDownloader-*-windows-x64.msi` (`msiexec /i OpenDownloader-*-windows-x64.msi /qn`)
  - Portable: `OpenDownloader-*-windows-x64-portable.zip`
- **Optional media tools:** Install `ffmpeg` (`sudo apt install ffmpeg` on Debian/Ubuntu or `winget install Gyan.FFmpeg` on Windows) for MP3 conversion and 1080p/4K merging, plus `deno` or `node >= 22` for YouTube JS challenges.

---

## Build from Source

Requirements: **Rust 1.80+** (`cargo`).

```bash
cargo test --locked
cargo build --release --locked
```

On Linux, you can install the release build, `.desktop` launcher, and icon into `~/.local` with:

```bash
./install.sh
```

---

## Browser Extension Setup

1. Start OpenDownloader.
2. Load unpacked / temporary extension from [`browser-extension/`](browser-extension/) (or download the extension `.zip` from [GitHub Releases](https://github.com/calz-openslops/opendownloader/releases/latest)).
3. Click the toolbar icon, use the floating **↓ Download video** bar, or right-click any link/media → **Download with OpenDownloader**.

The extension talks exclusively to the localhost HTTP bridge on `127.0.0.1` (default port `7377`, advertised in `bridge.json`; optional `OPENDOWNLOADER_PORT` / `OPENDOWNLOADER_TOKEN`).

### Bridge API
- `GET  /ping` → `{ "ok": true, "app": "opendownloader", "version": "..." }`
- `GET|POST /show` → `{ "ok": true }`
- `GET  /status` → array of `DownloadSnapshot`
- `POST /request` `{ "url", "filename"?, "format"?, "referrer"?, "cookies"?, ... }` → queue popup confirmation
- `POST /add` `{ "url", "filename"?, "format"?, "dest_dir"?, "connections"?, "sha256"?, ... }` → start immediately

---

## Project Layout

```
src/
  main.rs        GUI entry + tokio runtime + bridge + `--hidden` startup
  lib.rs         module roots
  app.rs         egui GUI (Neon2 Night/Light themes, modals, folder picker, settings)
  engine.rs      Engine/Inner: queue, settings, cookies.txt, autostart, updates
  download.rs    segmented parallel HTTP engine: probe, chunking, retry, resume, verify
  media.rs       yt-dlp + ffmpeg + JS runtime media download engine
  torrent.rs     pure-Rust BitTorrent (magnet: & .torrent) engine via librqbit
  updater.rs     GitHub Releases check & cross-platform updater
  http.rs        reqwest client + server probing
  retry.rs       RetryPolicy: exponential backoff + jitter + Retry-After
  state.rs       chunk model, .odlstate persistence, atomic write
  filename.rs    sanitization, Content-Disposition parsing, collision-free naming
  error.rs       DownloadError + retry classification
  bridge.rs      tiny_http localhost server for the browser extension
  tray.rs        Linux (ksni) + Windows (tray-icon) system tray integration
browser-extension/   Manifest V3 extension (Chrome, Edge, Firefox)
packaging/windows/   NSIS Windows installer script
tests/               end-to-end + bridge tests
```

---

## Privacy & License

- See [PRIVACY.md](PRIVACY.md) for the browser extension and desktop privacy policy.
- Licensed under the [MIT License](LICENSE).
