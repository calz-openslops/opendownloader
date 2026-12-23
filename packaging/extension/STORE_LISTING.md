# OpenDownloader Browser Extension — Store Submission Guide

Ready-to-use walkthrough, copy, and permission justifications for submitting **OpenDownloader** to:
- **Chrome Web Store** (`opendownloader-extension-1.0.5-chrome.zip`)
- **Microsoft Edge Add-ons** (`opendownloader-extension-1.0.5-chrome.zip`)
- **Firefox Add-ons (AMO)** (`opendownloader-extension-1.0.5-firefox.zip`)

---

## 1. Store Listing Copy

- **Name:** `OpenDownloader`
- **Summary / Short description (132 chars max):**  
  `Send download links and detected web media streams from your browser directly to the OpenDownloader desktop app.`
- **Category:** `Productivity` (Chrome/Edge) · `Download Management` (Firefox)
- **Homepage URL:** `https://github.com/calz-openslops/opendownloader`
- **Support URL:** `https://github.com/calz-openslops/opendownloader/issues`
- **Privacy Policy URL:** `https://github.com/calz-openslops/opendownloader/blob/master/PRIVACY.md`
- **Brand / Publisher note:** `A product family of openslops.com`

### Detailed Description
```text
OpenDownloader connects your browser directly to the OpenDownloader desktop app (Linux & Windows) for fast, multithreaded file downloads and web media saving.

Key Features:
• Parallel Download Handoff — Right-click any link, audio, or video (or enable auto-intercept) to hand downloads off to the desktop app with multi-connection acceleration, automatic retries, and pause/resume support.
• Smart Media Detection — Passively detects streaming manifests, direct video, and audio playback on web pages and shows a live count badge on the toolbar icon.
• Floating Media Bar — Displays a compact download bar over web media players so you can send the video or extract an audio track to your desktop app in one click.
• Ignored Sites List — Easily exclude specific domains from interception and media detection directly from the popup or settings page, synced with the desktop app.
• Local-Only Communication — Talks exclusively to your local OpenDownloader desktop app on 127.0.0.1. No analytics, tracking, or external servers.

Requires the free OpenDownloader desktop app:
https://github.com/calz-openslops/opendownloader/releases
```

---

## 2. Chrome Web Store Submission Steps (after \$5 fee)

Open **https://chrome.google.com/webstore/devconsole** → **+ New Item**:

1. **Package tab:** Upload `opendownloader-extension-1.0.5-chrome.zip`.
2. **Store listing tab:**
   - **Title & Summary / Description:** Copy from Section 1 above.
   - **Category:** `Productivity` · **Language:** `English`.
   - **Store icon (`128×128`):** `browser-extension/icons/icon-128.png`.
   - **Screenshots (`1280×800`, upload both):**
     1. `packaging/extension/screenshot-extension-1280x800.png` (Popup Sniffer & Extension Settings)
     2. `packaging/extension/screenshot-desktop-1280x800.png` (Desktop App & Format Picker)
   - **Small Promo Tile (`440×280`):** `packaging/extension/promo-440x280.png`.
   - **Marquee Promo Tile (`1400×560`, optional):** `packaging/extension/marquee-1400x560.png`.
   - **Official URL / Homepage / Support URL:** `https://github.com/calz-openslops/opendownloader`
3. **Privacy practices tab:**
   - **Single purpose:**  
     `Hand off download links and detected web media streams from the browser to the user's local OpenDownloader desktop application.`
   - **Permission justifications** *(you will be prompted for every permission below because `webRequest`, `cookies`, `downloads`, and `<all_urls>` trigger manual review)*:
     - **`cookies`:** `Optional (user-toggleable). Used only when the user initiates a download to read cookies for that URL/page and forward them solely to the user's local OpenDownloader desktop app on http://127.0.0.1 so authenticated downloads succeed. Cookies are never sent to any external server.`
     - **`downloads` & `downloads.ui`:** `Used only when the user explicitly enables "Intercept normal browser downloads" in extension options (off by default) to hide the browser's default download popup, cancel the browser's built-in download, and send the URL to the local OpenDownloader desktop app.`
     - **`webRequest` (and `webRequestBlocking` on Firefox):** `Used passively (read-only, non-blocking) on Chrome/Edge to inspect media response headers such as Content-Type and Content-Length for streaming manifests, video, and audio files per tab so the popup can display downloadable media items. On Firefox, webRequestBlocking is also used when auto-intercept is enabled to cancel attachment download responses before the native download dialog opens.`
     - **`tabs`:** `Used to read the active tab's URL and title when the user opens the popup or sends the current video page to OpenDownloader, and to clear/update per-tab detected media badges.`
     - **`contextMenus`:** `Adds "Download with OpenDownloader" and "Download video/audio from this page" items to the browser right-click menu.`
     - **`storage`:** `Stores local extension settings (bridge port, optional shared token, Light/Night theme, and user toggles) locally in browser storage.`
     - **`notifications`:** `Shows brief local status notifications if the desktop app is unreachable when a context-menu download is clicked.`
     - **`host_permissions` (`http://127.0.0.1/*`, `http://localhost/*`, `http://*/*`, `https://*/*`):** `127.0.0.1/localhost is used to talk to the user's local OpenDownloader desktop bridge. http://*/* and https://*/* are needed solely for the passive webRequest media sniffer and optional floating video overlay on web pages.`
   - **Remote code:** Select **No, I am not using Remote code**.
   - **Data usage:** Leave **all** data-collection checkboxes **unchecked** (extension does not collect or transmit any user data to the developer or third parties; all communication is strictly local to `127.0.0.1`). Check the certification boxes.
   - **Privacy Policy URL:** `https://github.com/calz-openslops/opendownloader/blob/master/PRIVACY.md`
4. **Distribution tab:** Visibility `Public`, Regions `All regions`.
5. **Testing instructions for reviewers (optional note at bottom of Privacy/Distribution):**
   `This extension is a companion to the open-source OpenDownloader desktop app (https://github.com/calz-openslops/opendownloader/releases). Without the desktop app running, the extension popup displays "Not connected. Start OpenDownloader", and the media sniffer/settings pages can still be inspected on any video page.`
6. Click **Submit for Review** (typically takes 2–5 business days when `webRequest` + `cookies` + `<all_urls>` are requested).

---

## 3. Firefox Add-ons (AMO) Submission Steps (Free)

Open **https://addons.mozilla.org/developers/addon/submit/upload-listed**:

1. Choose **On this site** (Listed) and upload `opendownloader-extension-1.0.5-firefox.zip`.
2. **Source code question:** Select **No** (the extension is plain un-minified JavaScript/HTML/CSS with no bundler or transpiler).
3. **Listing details:**
   - **Name / Summary / Description:** Copy from Section 1.
   - **Categories:** `Download Management` (and `Other`).
   - **License:** `MIT License`.
   - **Privacy Policy:** Copy the contents of `PRIVACY.md` (or link `https://github.com/calz-openslops/opendownloader/blob/master/PRIVACY.md`).
   - **Screenshots:** Upload `screenshot-extension-1280x800.png` and `screenshot-desktop-1280x800.png`.
4. **Notes for Reviewers:** Same note as Chrome Step 5 above.
5. Submit for review (usually approved within 1–3 days).

---

## 4. Microsoft Edge Add-ons Submission Steps (Free)

Open **https://partner.microsoft.com/dashboard/microsoftedge/overview** → **Create new extension**:

1. Upload the exact same **`opendownloader-extension-1.0.5-chrome.zip`**.
2. **Properties:** Category `Productivity`, Website `https://github.com/calz-openslops/opendownloader`, Privacy Policy `https://github.com/calz-openslops/opendownloader/blob/master/PRIVACY.md`.
3. **Store listings (English):** Copy Title, Short Description, Detailed Description, and upload `icon-128.png` + `screenshot-extension-1280x800.png` + `screenshot-desktop-1280x800.png` + `promo-440x280.png`.
4. **Notes for certification:** Paste the permission justifications + desktop companion note from Section 2, then **Publish**.
