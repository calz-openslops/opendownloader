// OpenDownloader IDM-style content script:
// 1. Sniffs direct <video>/<audio>/<source> URLs from the DOM and reports them to background.js.
// 2. Renders a sleek Shadow-DOM floating "Download video" pill over active <video> players.
"use strict";

(() => {
  if (window.__odContentLoaded) return;
  window.__odContentLoaded = true;

  const api = globalThis.browser || globalThis.chrome;
  if (!api || !api.runtime) return;

  let enabled = true;
  let autoIntercept = true;
  let siteIgnored = false;
  let dismissed = false;
  let activeVideo = null;
  let hostEl = null;
  let pillEl = null;
  let statusEl = null;
  let reportedUrls = new Set();

  // Load user preference & check if this site is ignored.
  function refreshIgnoredState() {
    try {
      api.runtime.sendMessage({ type: "GET_TAB_MEDIA" }).then((resp) => {
        siteIgnored = !!(resp && resp.ignored);
        if (siteIgnored && hostEl) hostEl.style.display = "none";
      }).catch(() => {});
    } catch (_e) {}
  }

  try {
    api.storage.local.get({ floatingButton: true, autoIntercept: true }).then((s) => {
      enabled = s.floatingButton !== false;
      autoIntercept = s.autoIntercept !== false;
      if (!enabled && hostEl) hostEl.style.display = "none";
    }).catch(() => {});
    if (api.storage.onChanged) {
      api.storage.onChanged.addListener((changes) => {
        if (changes.floatingButton) {
          enabled = changes.floatingButton.newValue !== false;
          if (!enabled && hostEl) hostEl.style.display = "none";
        }
        if (changes.autoIntercept) {
          autoIntercept = changes.autoIntercept.newValue !== false;
        }
        if (changes.ignoredSites) {
          refreshIgnoredState();
        }
      });
    }
  } catch (_e) {}
  refreshIgnoredState();

  // When auto-intercept is active, intercept direct `<a download href="http(s)://...">`
  // clicks before the browser starts a native download or shows its download popup.
  document.addEventListener(
    "click",
    (e) => {
      if (!autoIntercept || siteIgnored) return;
      if (e.defaultPrevented || e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) {
        return;
      }
      const target = e.target && e.target.closest ? e.target.closest("a[href][download]") : null;
      if (!target) return;
      const href = target.href;
      if (!href || !/^https?:/i.test(href)) return;
      if (href.startsWith("http://127.0.0.1") || href.startsWith("http://localhost")) return;
      e.preventDefault();
      e.stopPropagation();
      const suggested = (target.getAttribute("download") || "").trim() || null;
      const format = /\.torrent(\?|$)/i.test(href) ? "torrent" : "direct";
      api.runtime
        .sendMessage({
          type: "SEND_TO_APP",
          url: href,
          referrer: location.href,
          filename: suggested,
          format,
          notifyOnError: true,
        })
        .catch(() => {});
    },
    true
  );

  function scanDomMedia() {
    if (siteIgnored) return;
    const found = [];
    const els = document.querySelectorAll("video, audio, source");
    for (const el of els) {
      const candidates = [el.currentSrc, el.src, el.getAttribute("src")].filter(Boolean);
      for (const u of candidates) {
        if (/^https?:/i.test(u) && !reportedUrls.has(u)) {
          reportedUrls.add(u);
          found.push({
            url: u,
            type: el.getAttribute("type") || "",
            kind: el.tagName === "AUDIO" ? "AUDIO" : "VIDEO",
            name: document.title || "",
          });
        }
      }
    }
    if (found.length > 0) {
      try {
        api.runtime.sendMessage({
          type: "DOM_MEDIA_FOUND",
          items: found,
          referrer: location.href,
        }).catch(() => {});
      } catch (_e) {}
    }
  }

  function ensureOverlay() {
    if (hostEl) return;
    hostEl = document.createElement("div");
    hostEl.id = "opendownloader-video-overlay";
    hostEl.style.cssText = "position:fixed;z-index:2147483647;display:none;pointer-events:auto;";
    const shadow = hostEl.attachShadow({ mode: "closed" });

    const style = document.createElement("style");
    style.textContent = `
      .od-bar {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        padding: 5px 7px 5px 10px;
        border-radius: 10px;
        background: rgba(11, 19, 43, 0.92);
        border: 1px solid rgba(138, 228, 255, 0.45);
        box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
        backdrop-filter: blur(8px);
        font-family: Inter, system-ui, -apple-system, "Segoe UI", sans-serif;
        font-size: 12px;
        color: #f3f4f4;
        user-select: none;
      }
      .od-btn {
        border: 0;
        border-radius: 7px;
        padding: 5px 10px;
        font: inherit;
        font-weight: 600;
        cursor: pointer;
        transition: filter 0.14s ease, transform 0.06s ease;
      }
      .od-btn:active { transform: translateY(1px); }
      .od-btn-primary {
        background: linear-gradient(90deg, #8ae4ff 0%, #00e0bb 100%);
        color: #0b132b;
      }
      .od-btn-primary:hover { filter: brightness(1.08); }
      .od-btn-audio {
        background: rgba(154, 42, 234, 0.25);
        border: 1px solid rgba(154, 42, 234, 0.65);
        color: #f3f4f4;
      }
      .od-btn-audio:hover { background: rgba(154, 42, 234, 0.42); }
      .od-close {
        background: transparent;
        border: 0;
        color: #96a5c4;
        cursor: pointer;
        font-size: 15px;
        line-height: 1;
        padding: 2px 4px;
      }
      .od-close:hover { color: #f3f4f4; }
      .od-msg {
        color: #00e0bb;
        font-size: 11px;
        padding: 0 4px;
        display: none;
      }
    `;

    pillEl = document.createElement("div");
    pillEl.className = "od-bar";

    const btnVideo = document.createElement("button");
    btnVideo.className = "od-btn od-btn-primary";
    btnVideo.type = "button";
    btnVideo.textContent = "↓ Download video";
    btnVideo.addEventListener("click", (e) => {
      e.stopPropagation();
      triggerDownload("video_best");
    });

    const btnAudio = document.createElement("button");
    btnAudio.className = "od-btn od-btn-audio";
    btnAudio.type = "button";
    btnAudio.textContent = "MP3";
    btnAudio.title = "Download audio as MP3";
    btnAudio.addEventListener("click", (e) => {
      e.stopPropagation();
      triggerDownload("audio_mp3");
    });

    statusEl = document.createElement("span");
    statusEl.className = "od-msg";

    const btnClose = document.createElement("button");
    btnClose.className = "od-close";
    btnClose.type = "button";
    btnClose.textContent = "×";
    btnClose.title = "Hide on this page";
    btnClose.addEventListener("click", (e) => {
      e.stopPropagation();
      dismissed = true;
      hostEl.style.display = "none";
    });

    pillEl.append(btnVideo, btnAudio, statusEl, btnClose);
    shadow.append(style, pillEl);
    (document.body || document.documentElement).appendChild(hostEl);
  }

  function showStatus(text) {
    if (!statusEl) return;
    statusEl.textContent = text;
    statusEl.style.display = "inline";
    setTimeout(() => {
      if (statusEl) statusEl.style.display = "none";
    }, 2400);
  }

  async function triggerDownload(format) {
    try {
      const resp = await api.runtime.sendMessage({ type: "GET_TAB_MEDIA" });
      let targetUrl = null;
      let targetFormat = format;
      let referrer = location.href;

      if (resp && resp.pageMedia) {
        // Supported video site (YouTube, Vimeo, TikTok, etc.): send page URL to yt-dlp.
        targetUrl = resp.pageMedia.url;
      } else if (resp && Array.isArray(resp.streams) && resp.streams.length > 0) {
        // Hidden stream detected via webRequest (.m3u8, .mpd, .mp4, etc.).
        const best = resp.streams[0];
        targetUrl = best.url;
        referrer = best.referrer || location.href;
        if (format === "video_best" && best.format === "direct") {
          targetFormat = "direct";
        }
      } else if (activeVideo && activeVideo.currentSrc && /^https?:/i.test(activeVideo.currentSrc)) {
        targetUrl = activeVideo.currentSrc;
        if (format === "video_best") targetFormat = "direct";
      } else {
        // Fallback: let yt-dlp try extracting the current page URL.
        targetUrl = location.href;
      }

      const sent = await api.runtime.sendMessage({
        type: "SEND_TO_APP",
        url: targetUrl,
        referrer,
        format: targetFormat,
      });
      if (sent && sent.ok) {
        showStatus("Sent!");
      } else {
        showStatus("Start OpenDownloader");
      }
    } catch (_e) {
      showStatus("App not running");
    }
  }

  function findBestVisibleVideo() {
    const videos = document.querySelectorAll("video");
    let best = null;
    let bestScore = 0;
    for (const v of videos) {
      const r = v.getBoundingClientRect();
      if (r.width < 240 || r.height < 140) continue;
      if (r.bottom < 40 || r.top > window.innerHeight - 40) continue;
      const area = r.width * r.height;
      const playingBonus = !v.paused && !v.ended ? 2.0 : 1.0;
      const score = area * playingBonus;
      if (score > bestScore) {
        bestScore = score;
        best = v;
      }
    }
    return best;
  }

  function updateOverlayPosition() {
    if (!enabled || siteIgnored || dismissed || document.fullscreenElement) {
      if (hostEl) hostEl.style.display = "none";
      return;
    }
    const v = findBestVisibleVideo();
    activeVideo = v;
    if (!v) {
      if (hostEl) hostEl.style.display = "none";
      return;
    }
    ensureOverlay();
    const r = v.getBoundingClientRect();
    const top = Math.max(8, Math.min(window.innerHeight - 48, r.top + 10));
    const right = Math.max(8, window.innerWidth - r.right + 10);
    hostEl.style.top = `${top}px`;
    hostEl.style.right = `${right}px`;
    hostEl.style.display = "block";
  }

  scanDomMedia();
  updateOverlayPosition();

  const mo = new MutationObserver(() => {
    scanDomMedia();
    updateOverlayPosition();
  });
  try {
    mo.observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ["src"] });
  } catch (_e) {}

  window.addEventListener("scroll", updateOverlayPosition, { passive: true });
  window.addEventListener("resize", updateOverlayPosition, { passive: true });
  document.addEventListener("fullscreenchange", updateOverlayPosition, { passive: true });
  setInterval(() => {
    scanDomMedia();
    updateOverlayPosition();
  }, 2000);
})();
