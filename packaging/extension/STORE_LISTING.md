# OpenDownloader Browser Extension — Store Submission Guide

Ready-to-use copy and permission explanations for submitting **OpenDownloader** (`browser-extension/`) to:
- **Chrome Web Store** (`opendownloader-extension-<version>-chrome.zip`)
- **Microsoft Edge Add-ons** (`opendownloader-extension-<version>-chrome.zip`)
- **Firefox Add-ons (AMO)** (`opendownloader-extension-<version>-firefox.zip`)

---

## 1. Store Listing Copy

- **Name:** `OpenDownloader`
- **Short description (132 chars max):**  
  `Send download links and detected web videos/audio (YouTube, HLS, DASH, MP4, MP3, M4A) to the OpenDownloader desktop app.`
- **Category:** `Productivity` / `Download Management`
- **Homepage URL:** `https://github.com/calz-openslops/opendownloader`
- **Support URL:** `https://github.com/calz-openslops/opendownloader/issues`
- **Privacy Policy URL:** `https://github.com/calz-openslops/opendownloader/blob/master/PRIVACY.md`
- **Brand / Publisher note:** `A product family of openslops.com`

### Detailed Description
```text
OpenDownloader links your browser directly to the OpenDownloader desktop app (Linux & Windows) for fast, multithreaded segmented file downloads and video/audio extraction.

Key Features:
• Parallel Download Handoff — Right-click any link, audio, or video (or enable auto-intercept) to download with up to 64 parallel connections, automatic retries, and durable pause/resume.
• Smart Media Sniffer — Automatically detects HLS (.m3u8), DASH (.mpd), MP4/WebM, and audio streams on web pages and shows a live count badge on the extension icon.
• Floating Video Download Bar — Displays a compact "Download video | MP3" overlay on playing web videos so you can save Video (MP4), Audio (MP3), or M4A with one click.
• Local-Only Communication — Talks exclusively to your OpenDownloader desktop app on http://127.0.0.1. No analytics, tracking, or external servers.

Requires the free OpenDownloader desktop app (v1.0.0+):
https://github.com/calz-openslops/opendownloader/releases
```

---

## 2. Permission Justifications (for Chrome Web Store & Edge Review)

Paste these directly into the store review questionnaire:

- **`Single Purpose`:**  
  `Hand off download links and detected web media streams from the browser to the user's local OpenDownloader desktop application.`
- **`cookies`:**  
  `Optional (user-toggleable). Used only when the user clicks to send a download to OpenDownloader so session cookies for that URL/page can be forwarded to the user's local desktop app (http://127.0.0.1) for authenticated downloads. Cookies are never sent to any remote server.`
- **`downloads`:**  
  `Used only when the user enables "Intercept normal browser downloads" in extension options (off by default) to cancel the browser's built-in download and send the URL to the local OpenDownloader desktop app.`
- **`webRequest` + Host Permissions (`http://*/*`, `https://*/*`):**  
  `Used passively (read-only, non-blocking) to inspect media response headers (Content-Type / Content-Length for .m3u8, .mpd, video/*, audio/*) per tab so the popup can list downloadable media streams. Also required for http://127.0.0.1/* and http://localhost/* to communicate with the local OpenDownloader desktop bridge.`
- **`tabs`:**  
  `Used to read the active tab's URL and title when the user opens the popup or sends the current video page to OpenDownloader, and to maintain per-tab detected stream badges.`
- **`contextMenus`:**  
  `Adds "Download with OpenDownloader" and "Download video/audio from this page" items to the browser right-click menu.`
- **`storage`:**  
  `Persists local extension preferences (bridge port, optional shared token, theme, cookie forwarding, floating button toggle, auto-intercept toggle).`
- **`notifications`:**  
  `Displays brief status feedback if the local OpenDownloader desktop app is unreachable when triggering a context-menu download.`
- **Remote code:**  
  `No — the extension loads zero remote scripts or eval code; all JS is bundled in the package.`

---

## 3. Included Graphics

- `promo-440x280.png` — Chrome Web Store Small Promo Tile (`440×280`)
- `marquee-1400x560.png` — Chrome Web Store Marquee Promo Tile (`1400×560`)
- `screenshot-desktop-1280x800.png` — Store Screenshot (`1280×800`)
