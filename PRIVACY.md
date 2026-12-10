# OpenDownloader Privacy Policy

**Last updated:** December 10, 2026  
**Project:** OpenDownloader (a product family of [openslops.com](https://openslops.com))  
**Repository:** https://github.com/calz-openslops/opendownloader

OpenDownloader is an open-source desktop download manager and companion browser extension. **We do not collect, sell, track, or transmit any user data to external servers.**

## 1. What Data the Browser Extension Accesses

To hand off downloads and detect embedded media streams in your browser, the OpenDownloader browser extension requests the following permissions:

- **`tabs` & `webRequest` (`http://*/*`, `https://*/*`):** Used locally in your browser to passively inspect media response headers (such as `.m3u8`, `.mpd`, `.mp4`, `.mp3`, `.m4a`) and read the active tab's URL/title when you open the popup or click the floating video button. Detected stream metadata stays in browser memory for that tab only and is cleared when the tab closes or navigates.
- **`cookies`:** Optional (enabled by default, toggleable in extension settings). When you initiate a download, the extension reads cookies for that download's URL/page so authenticated downloads work in the desktop app. Cookies are sent **only** to your local OpenDownloader desktop app over `http://127.0.0.1` and are never logged or sent elsewhere.
- **`downloads`:** Used only if you explicitly enable *"Intercept normal browser downloads"* in extension settings (disabled by default) to hand browser downloads over to OpenDownloader.
- **`contextMenus`, `notifications`, `storage`:** Used to provide right-click download menus, local status notifications, and save your local extension settings (bridge port, optional shared token, theme, and toggles) inside browser storage.

## 2. Local Desktop Bridge (`127.0.0.1`)

The extension communicates **exclusively** with the OpenDownloader desktop application running on your own computer (`http://127.0.0.1:7377` or your configured local port). No telemetry, analytics, crash reports, or browsing history leave your device.

## 3. Desktop Application Data

The OpenDownloader desktop application stores settings (`settings.json`), bridge connection info (`bridge.json`), and any user-provided Netscape `cookies.txt` locally inside your OS config directory:
- **Linux:** `~/.config/opendownloader/` (`cookies.txt` is stored with `0600` owner-only permissions)
- **Windows:** `%APPDATA%\opendownloader\`

External network requests made by the desktop app occur **only** when:
1. Downloading files or media URLs that you explicitly add.
2. Installing/updating `yt-dlp` from `github.com/yt-dlp/yt-dlp` when requested or on first media download.
3. Checking for OpenDownloader updates from `api.github.com/repos/calz-openslops/opendownloader/releases/latest` when you click **Check for updates**.

## 4. Contact

If you have privacy questions or issues, please open an issue at:  
https://github.com/calz-openslops/opendownloader/issues
