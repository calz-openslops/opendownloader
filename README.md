# OpenDownloader

A **fast, robust, multithreaded download manager for Linux** (built for **Zorin OS**, works on any
X11/Wayland desktop). Native GUI + a multithreaded segmented download engine + a **browser extension**
that links download links straight to the engine.

Code name: `opendownloader`.

## Why it's fast *and* robust

**Speed — parallel segmented downloading.** For any `http(s)` URL that reports its size and supports
`Range`, OpenDownloader:

- splits the file into byte-range chunks and downloads them **in parallel** over N connections
  (default 8 per file; configurable 1–64), with load-balancing via a shared work queue;
- reuses pooled connections, enables HTTP/2 adaptive window + TCP keepalive;
- **disables transparent decompression** and requests `Accept-Encoding: identity`, so `Content-Length`
  and `Range` semantics stay exact (no corrupt output on compressed responses);
- pre-allocates the output file and writes each chunk at its exact offset (`pwrite` on separate fds),
  then atomically renames `.part` → final name. No clobbering existing files (`name (1).ext`, …);
- falls back to a single resumable stream automatically when a server doesn't support ranges / size,
  or *lies* about range support (`200` instead of `206`).

**Robustness — built-in retry, no stopping mid-download.** Failure handling is per chunk:

- **transient errors are retried automatically** — connection resets, timeouts, **stalls**
  (read-idle timeout), premature EOF/truncated bodies, `408/425/429/500/502/503/504`, and
  `Retry-After`; non-retryable errors (`400/401/403/404/410`, bad URL, checksum, disk I/O) fail fast;
- **exponential backoff + jitter** (default base 500 ms, cap 30 s, up to 5 attempts; `0` = retry
  forever) honoring server `Retry-After`; attempts are per-chunk so one bad chunk doesn't sink the rest;
- **partial-chunk resume**: on a truncated read it resumes the chunk from the exact byte it stopped at;
- **`If-Range`** with `ETag`/`Last-Modified` so a changed server file can't silently corrupt a resume;
- **durable progress**: a `.part` file + atomic `.odlstate` JSON sidecar is flushed periodically and on
  every chunk completion; **Pause/Resume** and even **restart the app** to resume where it left off;
  state is reconciled against on-disk bytes;
- **integrity checks**: final byte count must equal `Content-Length`; optional **SHA-256** verification
  (from the UI/API); clean **cancel** removes partials; completed files are written atomically;
- **size + disk safety**: known-size pre-allocation; no partial file is ever presented as complete.

**Simultaneous downloads** are bounded (`max_concurrent`, default 4).

## Requirements

- Linux (X11 or Wayland). Built for **Zorin OS 18** (Ubuntu 24.04). No extra GUI system packages
  needed beyond what a normal desktop has.
- A **Rust** toolchain (1.80+; `cargo`). No Node/npm needed for the GUI; the browser extension is
  plain MV3 JavaScript.

## Build & run

```bash
cargo build --release
./target/release/opendownloader
# or
cargo run --release
```

Run the test suite (unit + end-to-end against a local range-capable server + bridge test):

```bash
cargo test
```

## GUI

- **Add** a link (and optional output filename / per-file connections).
- Per download: **Pause / Resume / Cancel / Retry / Remove**, progress bar, speed, size, retry count,
  connection count, status, error, **Open file / Open folder**.
- **Settings**: download folder, default connections per file, max simultaneous downloads,
  retry attempts + backoff base/max, clear finished.
- **Download folder** defaults to `~/Downloads/OpenDownloader`; persisted in
  `~/.config/opendownloader/settings.json`.
- *Open folder* uses `xdg-open`.

## Background mode & tray

OpenDownloader is designed to stay out of the way: close the window and it keeps running in the
system tray, ready for browser handoffs.

- A **StatusNotifierItem tray icon** appears while the app runs (works with the GNOME/KDE/Xfce
  panels; no GTK/AppIndicator packages needed). Left-click it, or choose **Show OpenDownloader**, to
  bring the window back.
- Closing the window **hides it instead of quitting** while **Keep running in background** is enabled
  in Settings. The tray menu also has **Quit OpenDownloader**; the Settings panel has the same
  **Quit OpenDownloader** action and a **Keep running in background** toggle.
- The first hide shows a one-time desktop notification (skipped when `notify-send` is unavailable).
- A browser handoff (`POST /request` from the extension) **pops the add-download window** even when
  the app is hidden.
- Launching the app while it is already running just shows the existing window (single instance).
- If no tray is available, closing really quits, so the app can never disappear with no way back.

**Start at login:** enable **Start on login** in Settings. The generated
`~/.config/autostart/opendownloader.desktop` launches the app with `--hidden`, so login starts it
straight into the tray without popping a window. `--hidden` is ignored (with a warning) when no tray
is available.

## Browser extension

See [`browser-extension/`](browser-extension/). Manifest V3, works in **Chromium-based** and **Firefox**.

1. Start OpenDownloader.
2. Load unpacked / temporary extension from `browser-extension/`.
3. Right-click any link → **Download with OpenDownloader**, or use the toolbar popup, or enable
   **auto-intercept** in extension settings.

The extension talks to a **localhost-only** HTTP bridge on `127.0.0.1`. Connection details are written
to `~/.config/opendownloader/bridge.json`. Port default `7377` (override `OPENDOWNLOADER_PORT`);
optional shared token `OPENDOWNLOADER_TOKEN` → extension setting `X-OpenDownloader-Token`.

### Bridge API

- `GET  /ping` → `{ "ok": true, "app": "opendownloader", "version": "..." }`
- `GET|POST /show` → `{ "ok": true }`: bring the window to the front (used by the tray, single-instance
  launches, and the extension).
- `GET  /status` → array of download snapshots
- `POST /request` `{ "url", "referrer"?, ... }` → `{ "ok": true }`: queue a browser download and pop the
  app's add-download window for confirmation (does not start downloading by itself).
- `POST /add` `{ "url", "filename"?, "referrer"?, "cookies"?, "headers"?, "connections"?, "sha256"?, "dest_dir"? }`
  → `{ "ok": true, "id": N }`
- CORS allowed; only `chrome-extension://`, `moz-extension://`, `safari-web-extension://`, and local
  origins are accepted. Bound to `127.0.0.1`. **Only `http(s)` URLs.**

**Cookies/referer:** the extension can forward site cookies + referer for logged-in downloads
(toggle in settings). Those go only to your local app and are used solely to fetch that URL.

## Desktop integration

```bash
./install.sh   # builds release, installs binary + .desktop launcher + icon into ~/.local
```

## Layout

```
src/
  main.rs        GUI entry + tokio runtime + bridge + `--hidden` startup
  lib.rs         module roots
  app.rs         egui GUI
  tray.rs        StatusNotifierItem tray: Show / Quit / background notification
  engine.rs      Engine/Inner: queue, snapshots, controls, settings persistence
  download.rs    segmented parallel engine: probe, chunk planning, retry, resume, verify
  http.rs        reqwest client + server probing (size, ranges, ETag, filename, Content-Disposition)
  retry.rs       RetryPolicy: exponential backoff + jitter + Retry-After
  state.rs       chunk model, .odlstate persistence, atomic write, chunk planner
  filename.rs    sanitization, Content-Disposition parsing, collision-free naming
  error.rs       DownloadError + retry classification
  bridge.rs      tiny_http localhost server for the browser extension
browser-extension/   Manifest V3 extension (Chromium + Firefox)
tests/               end-to-end + bridge tests
```

## Resume format

While downloading, output goes to `NAME.part`; progress is in `NAME.part.odlstate`. On completion the
`.part` is atomically renamed to `NAME` and the sidecar removed. Incomplete downloads are picked up on
restart / Retry.

## Security notes

- The bridge binds **127.0.0.1 only**; no remote access. Cross-origin web pages are rejected; only
  extension origins + local origins are allowed. Optional token.
- No auto-decompression → no content-encoding tricks.
- No arbitrary local file reads; downloads only write under the chosen download directory with
  sanitized, non-colliding names.
- Cookies/extra headers are passed per-request and never logged.

## License

MIT.
