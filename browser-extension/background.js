// OpenDownloader browser-extension background worker.
// - Sniffs hidden video/audio streams (HLS .m3u8, DASH .mpd, MP4/WebM/M4A/MP3) per tab
// - Detects video platforms (YouTube, Vimeo, TikTok, Twitch, X, etc.)
// - Sends links + cookies + referer + format to the local 127.0.0.1 OpenDownloader bridge.
"use strict";

const api = globalThis.browser || globalThis.chrome;

const DEFAULTS = {
  port: 7377,
  token: "",
  autoIntercept: true,     // intercept normal browser downloads (on by default)
  forwardCookies: true,    // forward cookies for authenticated downloads
  floatingButton: true,    // show IDM-style floating download pill on videos
  ignoredSites: [],        // domains where extension skips sniffing & intercepting
};

// Cached settings & ignored sites for zero-latency synchronous download interception
let cachedCfg = { ...DEFAULTS };
let cfgLoaded = false;
let appIgnoredSites = [];
let localIgnoredSites = [];
let lastAppSync = 0;
let appOnline = false;
let lastAppPing = 0;

const IS_FIREFOX =
  typeof globalThis.browser !== "undefined" &&
  typeof navigator !== "undefined" &&
  /Firefox/i.test(navigator.userAgent || "");

// Per-tab detected network/DOM media streams: Map<tabId, Map<url, MediaItem>>
const tabMedia = new Map();
// Recent request Referer headers keyed by requestId
const reqReferers = new Map();

const MAX_ITEMS_PER_TAB = 20;
const MIN_VIDEO_BYTES = 150 * 1024; // ignore tiny beacons/thumbnails
const MIN_AUDIO_BYTES = 48 * 1024;

const VIDEO_PAGE_HOSTS = [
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
  "dailymotion.com",
  "dai.ly",
  "bilibili.com",
  "soundcloud.com",
  "rumble.com",
  "kick.com",
  "odysee.com",
  "streamable.com",
];

async function getCfg() {
  try {
    const stored = await api.storage.local.get({ ...DEFAULTS, _appIgnoredSites: [] });
    const merged = { ...DEFAULTS, ...stored };
    cachedCfg = merged;
    cfgLoaded = true;
    if (Array.isArray(merged.ignoredSites)) {
      localIgnoredSites = merged.ignoredSites;
    }
    if (Array.isArray(stored._appIgnoredSites) && appIgnoredSites.length === 0) {
      appIgnoredSites = stored._appIgnoredSites;
    }
    return merged;
  } catch (_e) {
    return { ...DEFAULTS };
  }
}

// Hide Chrome/Edge's native download bubble/shelf while auto-intercept is active
// so only the OpenDownloader desktop popup appears.
function setBrowserDownloadUiEnabled(enabled) {
  try {
    if (api.downloads && typeof api.downloads.setUiOptions === "function") {
      const res = api.downloads.setUiOptions({ enabled: !!enabled });
      if (res && typeof res.catch === "function") res.catch(() => {});
      return;
    }
    if (api.downloads && typeof api.downloads.setShelfEnabled === "function") {
      api.downloads.setShelfEnabled(!!enabled);
    }
  } catch (_e) { /* downloads.ui unsupported in this browser */ }
}

function applyDownloadUiPolicy(cfg) {
  const c = cfg || cachedCfg;
  setBrowserDownloadUiEnabled(!c.autoIntercept);
}

function normalizeSiteRule(raw) {
  if (!raw) return null;
  let s = String(raw).trim().toLowerCase();
  if (!s) return null;
  if (s.includes("://")) {
    try {
      s = new URL(s).hostname.toLowerCase();
    } catch (_e) {
      return null;
    }
  } else {
    s = s.replace(/^\*\./, "").replace(/^\.+/, "");
    s = s.split("/")[0].split(":")[0];
  }
  s = s.replace(/^www\./, "").replace(/^\.+|\.+$/g, "").trim();
  if (!s || /\s/.test(s)) return null;
  return s;
}

function allIgnoredRules() {
  const set = new Set();
  for (const r of localIgnoredSites) {
    const n = normalizeSiteRule(r);
    if (n) set.add(n);
  }
  for (const r of appIgnoredSites) {
    const n = normalizeSiteRule(r);
    if (n) set.add(n);
  }
  return [...set].sort();
}

function matchIgnoredUrl(rawUrl) {
  if (!rawUrl || !/^https?:/i.test(rawUrl)) return null;
  const rules = allIgnoredRules();
  if (rules.length === 0) return null;
  let host = "";
  try {
    host = new URL(rawUrl).hostname.toLowerCase();
  } catch (_e) {
    return null;
  }
  const hostNoWww = host.replace(/^www\./, "");
  for (const r of rules) {
    if (host === r || hostNoWww === r || host.endsWith("." + r)) {
      return r;
    }
  }
  return null;
}

async function syncAppIgnoredSites(force) {
  const now = Date.now();
  if (!force && now - lastAppSync < 5000) return;
  lastAppSync = now;
  const cfg = await getCfg();
  try {
    const headers = {};
    if (cfg.token) headers["X-OpenDownloader-Token"] = cfg.token;
    const resp = await fetch(`http://127.0.0.1:${cfg.port}/ignored`, { headers });
    if (!resp.ok) {
      appOnline = false;
      return;
    }
    appOnline = true;
    lastAppPing = now;
    const j = await resp.json();
    if (j && j.ok && Array.isArray(j.ignored_sites)) {
      appIgnoredSites = j.ignored_sites;
      api.storage.local.set({ _appIgnoredSites: appIgnoredSites }).catch(() => {});
    }
  } catch (_e) {
    appOnline = false;
  }
}

async function pushAppIgnoredChange(body) {
  const cfg = await getCfg();
  try {
    const headers = { "Content-Type": "application/json" };
    if (cfg.token) headers["X-OpenDownloader-Token"] = cfg.token;
    const resp = await fetch(`http://127.0.0.1:${cfg.port}/ignored`, {
      method: "POST",
      headers,
      body: JSON.stringify(body),
    });
    if (resp.ok) {
      appOnline = true;
      lastAppPing = Date.now();
      const j = await resp.json();
      if (j && j.ok && Array.isArray(j.ignored_sites)) {
        appIgnoredSites = j.ignored_sites;
        api.storage.local.set({ _appIgnoredSites: appIgnoredSites }).catch(() => {});
      }
    }
  } catch (_e) {
    appOnline = false;
  }
}

// Keep local settings, download UI policy, and ignoredSites cache warm on startup & changes
function bootstrapState() {
  getCfg()
    .then((cfg) => {
      applyDownloadUiPolicy(cfg);
      return syncAppIgnoredSites(true);
    })
    .catch(() => {});
}
bootstrapState();
try {
  if (api.runtime && api.runtime.onStartup) {
    api.runtime.onStartup.addListener(bootstrapState);
  }
  if (api.runtime && api.runtime.onInstalled) {
    api.runtime.onInstalled.addListener(bootstrapState);
  }
} catch (_e) {}
try {
  if (api.storage && api.storage.onChanged) {
    api.storage.onChanged.addListener((changes) => {
      if (changes.port) cachedCfg.port = changes.port.newValue ?? DEFAULTS.port;
      if (changes.token) cachedCfg.token = changes.token.newValue ?? DEFAULTS.token;
      if (changes.forwardCookies) cachedCfg.forwardCookies = changes.forwardCookies.newValue !== false;
      if (changes.floatingButton) cachedCfg.floatingButton = changes.floatingButton.newValue !== false;
      if (changes.autoIntercept) {
        cachedCfg.autoIntercept = !!changes.autoIntercept.newValue;
        applyDownloadUiPolicy(cachedCfg);
        if (cachedCfg.autoIntercept) syncAppIgnoredSites(true).catch(() => {});
      }
      if (changes.ignoredSites && Array.isArray(changes.ignoredSites.newValue)) {
        localIgnoredSites = changes.ignoredSites.newValue;
        cachedCfg.ignoredSites = changes.ignoredSites.newValue;
      }
    });
  }
} catch (_e) {}

function notify(title, message) {
  try {
    api.notifications.create({
      type: "basic",
      iconUrl: "icons/icon-128.png",
      title,
      message,
    });
  } catch (_e) { /* notifications optional */ }
}

function basename(p) {
  if (!p) return null;
  const parts = String(p).split(/[\\/]/);
  return parts[parts.length - 1] || null;
}

function isVideoPageUrl(rawUrl) {
  if (!rawUrl || !/^https?:/i.test(rawUrl)) return false;
  try {
    const u = new URL(rawUrl);
    const host = u.hostname.toLowerCase();
    const matched = VIDEO_PAGE_HOSTS.some((h) => host === h || host.endsWith("." + h));
    if (!matched) return false;
    // Skip homepages without a specific video/post path on major hubs
    if ((host === "www.youtube.com" || host === "youtube.com" || host === "m.youtube.com") &&
        !(u.pathname.startsWith("/watch") || u.pathname.startsWith("/shorts/") || u.pathname.startsWith("/live/"))) {
      return false;
    }
    return true;
  } catch (_e) {
    return false;
  }
}

function guessNameFromUrl(rawUrl, fallback) {
  try {
    const u = new URL(rawUrl);
    const seg = decodeURIComponent(u.pathname.split("/").filter(Boolean).pop() || "");
    if (seg && seg.length <= 90) return seg;
    return u.hostname + (fallback ? ` (${fallback})` : "");
  } catch (_e) {
    return fallback || "media";
  }
}

function getHeader(headers, name) {
  if (!headers) return "";
  const lower = name.toLowerCase();
  const h = headers.find((x) => x.name && x.name.toLowerCase() === lower);
  return h && h.value ? String(h.value) : "";
}

function classifyStream(url, contentType, contentLength) {
  if (!url || !/^https?:/i.test(url)) return null;
  if (url.startsWith("http://127.0.0.1") || url.startsWith("http://localhost")) return null;

  let pathLower = "";
  try {
    pathLower = new URL(url).pathname.toLowerCase();
  } catch (_e) {
    return null;
  }

  // Skip raw HLS/DASH media segment chunks so we surface manifests & full videos.
  if (/\.(ts|m4s|cmfv|cmfa|vtt|srt|key)(\?|$)/i.test(pathLower)) return null;

  const ct = (contentType || "").split(";")[0].trim().toLowerCase();
  const size = Number.isFinite(contentLength) && contentLength > 0 ? contentLength : null;

  // 1. Streaming manifests (HLS / DASH) — how sites hide videos behind blob: URLs
  if (
    ct === "application/vnd.apple.mpegurl" ||
    ct === "application/x-mpegurl" ||
    ct === "audio/mpegurl" ||
    pathLower.endsWith(".m3u8")
  ) {
    return { kind: "HLS", format: "video_best", size, priority: 100 };
  }
  if (ct === "application/dash+xml" || pathLower.endsWith(".mpd")) {
    return { kind: "DASH", format: "video_best", size, priority: 95 };
  }

  // 2. Direct video streams
  if (
    ct.startsWith("video/") ||
    /\.(mp4|webm|mkv|mov|m4v|flv)$/.test(pathLower)
  ) {
    // Ignore tiny video beacons/icons when size is known
    if (size !== null && size < MIN_VIDEO_BYTES) return null;
    // Ignore partial range-sliced video segments from YouTube/Googlevideo (handled cleanly via page URL)
    if (/googlevideo\.com\/videoplayback/i.test(url)) return null;
    const ext = (pathLower.match(/\.(mp4|webm|mkv|mov|m4v|flv)$/) || [])[1];
    return {
      kind: ext ? ext.toUpperCase() : "VIDEO",
      format: "direct",
      size,
      priority: 80,
    };
  }

  // 3. Direct audio streams
  if (
    ct.startsWith("audio/") ||
    /\.(mp3|m4a|aac|ogg|opus|flac|wav)$/.test(pathLower)
  ) {
    if (size !== null && size < MIN_AUDIO_BYTES) return null;
    if (/googlevideo\.com\/videoplayback/i.test(url)) return null;
    return { kind: "AUDIO", format: "direct", size, priority: 60 };
  }

  return null;
}

function recordMedia(tabId, item) {
  if (tabId == null || tabId < 0) return;
  let map = tabMedia.get(tabId);
  if (!map) {
    map = new Map();
    tabMedia.set(tabId, map);
  }
  const existing = map.get(item.url);
  if (existing) {
    if (!existing.size && item.size) existing.size = item.size;
    if (!existing.referrer && item.referrer) existing.referrer = item.referrer;
    return;
  }
  map.set(item.url, { ...item, ts: Date.now() });
  if (map.size > MAX_ITEMS_PER_TAB) {
    // Drop lowest-priority / oldest entry
    const entries = [...map.values()].sort((a, b) => b.priority - a.priority || b.ts - a.ts);
    const keep = new Map(entries.slice(0, MAX_ITEMS_PER_TAB).map((x) => [x.url, x]));
    tabMedia.set(tabId, keep);
  }
  refreshBadge(tabId);
}

async function refreshBadge(tabId, knownTab) {
  if (tabId == null || tabId < 0 || !api.action) return;
  let tab = knownTab;
  if (!tab) {
    try { tab = await api.tabs.get(tabId); } catch (_e) { return; }
  }
  const ignored = tab && matchIgnoredUrl(tab.url);
  const streams = ignored ? null : tabMedia.get(tabId);
  const streamCount = streams ? streams.size : 0;
  const hasPage = !ignored && tab && isVideoPageUrl(tab.url) ? 1 : 0;
  const total = streamCount + hasPage;

  try {
    await api.action.setBadgeText({ tabId, text: total > 0 ? String(Math.min(total, 99)) : "" });
    if (total > 0) {
      await api.action.setBadgeBackgroundColor({ tabId, color: "#00e0bb" });
      if (api.action.setBadgeTextColor) {
        await api.action.setBadgeTextColor({ tabId, color: "#0b132b" });
      }
    }
  } catch (_e) {}
}

// ---- passive network sniffer (Manifest V3 read-only webRequest) ----
try {
  if (api.webRequest) {
    api.webRequest.onBeforeSendHeaders.addListener(
      (details) => {
        if (details.tabId < 0) return;
        const ref = getHeader(details.requestHeaders, "referer");
        if (ref) {
          reqReferers.set(details.requestId, ref);
          if (reqReferers.size > 400) {
            const firstKey = reqReferers.keys().next().value;
            reqReferers.delete(firstKey);
          }
        }
      },
      { urls: ["http://*/*", "https://*/*"] },
      ["requestHeaders"]
    );

    api.webRequest.onHeadersReceived.addListener(
      (details) => {
        if (details.tabId < 0) return;
        if (details.statusCode && details.statusCode >= 400) return;
        const ct = getHeader(details.responseHeaders, "content-type");
        const cl = parseInt(getHeader(details.responseHeaders, "content-length"), 10);
        const info = classifyStream(details.url, ct, cl);
        if (!info) return;

        const ref = reqReferers.get(details.requestId) || details.initiator || details.documentUrl || null;
        reqReferers.delete(details.requestId);
        if (matchIgnoredUrl(details.url) || (ref && matchIgnoredUrl(ref))) return;

        recordMedia(details.tabId, {
          url: details.url,
          kind: info.kind,
          format: info.format,
          size: info.size,
          priority: info.priority,
          name: guessNameFromUrl(details.url, info.kind),
          referrer: ref,
          source: "network",
        });
      },
      { urls: ["http://*/*", "https://*/*"] },
      ["responseHeaders"]
    );
  }
} catch (_e) { /* webRequest unavailable */ }

// ---- tab lifecycle cleanup & page badge updates ----
try {
  api.tabs.onRemoved.addListener((tabId) => {
    tabMedia.delete(tabId);
  });
  api.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
    if (changeInfo.url) {
      tabMedia.delete(tabId);
    }
    if (changeInfo.status === "complete" || changeInfo.url) {
      refreshBadge(tabId, tab);
    }
  });
} catch (_e) {}

// ---- send to local OpenDownloader app ----
async function sendToApp(url, referrer, filename, format) {
  const cfg = await getCfg();
  const payload = { url };
  if (referrer) payload.referrer = referrer;
  if (filename) payload.filename = filename;
  if (format) payload.format = format;

  if (cfg.forwardCookies) {
    try {
      const cookies = await api.cookies.getAll({ url });
      if (cookies && cookies.length) {
        payload.cookies = cookies.map((c) => `${c.name}=${c.value}`).join("; ");
      } else if (referrer && /^https?:/i.test(referrer)) {
        const refCookies = await api.cookies.getAll({ url: referrer });
        if (refCookies && refCookies.length) {
          payload.cookies = refCookies.map((c) => `${c.name}=${c.value}`).join("; ");
        }
      }
    } catch (_e) { /* cookies permission / non-http */ }
  }

  const headers = { "Content-Type": "application/json" };
  if (cfg.token) headers["X-OpenDownloader-Token"] = cfg.token;

  const endpoint = `http://127.0.0.1:${cfg.port}/request`;
  let resp;
  try {
    resp = await fetch(endpoint, { method: "POST", headers, body: JSON.stringify(payload) });
  } catch (e) {
    appOnline = false;
    throw e;
  }
  if (!resp.ok) throw new Error(`app responded ${resp.status}`);
  appOnline = true;
  lastAppPing = Date.now();
  return resp.json();
}

// ---- message bridge for popup.js & content.js ----
api.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  if (!msg || !msg.type) return false;

  if (msg.type === "DOM_MEDIA_FOUND") {
    const tabId = sender && sender.tab ? sender.tab.id : msg.tabId;
    const ref = (sender && sender.tab && sender.tab.url) || msg.referrer || null;
    if (ref && matchIgnoredUrl(ref)) {
      sendResponse({ ok: true, ignored: true });
      return false;
    }
    if (Array.isArray(msg.items)) {
      for (const raw of msg.items) {
        if (matchIgnoredUrl(raw.url)) continue;
        const info = classifyStream(raw.url, raw.type || "", 0) ||
          (/^https?:/i.test(raw.url) ? { kind: raw.kind || "VIDEO", format: "direct", size: null, priority: 75 } : null);
        if (info) {
          recordMedia(tabId, {
            url: raw.url,
            kind: info.kind,
            format: info.format,
            size: info.size,
            priority: info.priority,
            name: raw.name || guessNameFromUrl(raw.url, info.kind),
            referrer: ref,
            source: "dom",
          });
        }
      }
    }
    sendResponse({ ok: true });
    return false;
  }

  if (msg.type === "GET_TAB_MEDIA") {
    (async () => {
      await getCfg();
      await syncAppIgnoredSites(false);
      let tab = sender && sender.tab ? sender.tab : null;
      if (!tab && msg.tabId != null) {
        try { tab = await api.tabs.get(msg.tabId); } catch (_e) {}
      }
      if (!tab) {
        try {
          const tabs = await api.tabs.query({ active: true, currentWindow: true });
          tab = tabs && tabs[0] ? tabs[0] : null;
        } catch (_e) {}
      }
      const tabId = tab ? tab.id : -1;
      const tabUrl = tab && tab.url ? tab.url : "";
      const tabTitle = tab && tab.title ? tab.title : "";
      const ignoredRule = matchIgnoredUrl(tabUrl);
      if (ignoredRule) {
        sendResponse({ ok: true, tabUrl, tabTitle, ignored: true, ignoredRule, pageMedia: null, streams: [] });
        return;
      }
      const map = tabMedia.get(tabId);
      const streams = map
        ? [...map.values()].sort((a, b) => b.priority - a.priority || (b.size || 0) - (a.size || 0) || b.ts - a.ts)
        : [];
      const pageMedia = isVideoPageUrl(tabUrl)
        ? { url: tabUrl, title: tabTitle || tabUrl, kind: "VIDEO" }
        : null;
      sendResponse({ ok: true, tabUrl, tabTitle, ignored: false, ignoredRule: null, pageMedia, streams });
    })();
    return true;
  }

  if (msg.type === "TOGGLE_IGNORE_SITE") {
    (async () => {
      const cfg = await getCfg();
      const rule = normalizeSiteRule(msg.site || msg.url);
      if (!rule) {
        sendResponse({ ok: false, error: "Invalid site" });
        return;
      }
      const currentlyIgnored = !!matchIgnoredUrl(`https://${rule}/`);
      const nextLocal = new Set((cfg.ignoredSites || []).map(normalizeSiteRule).filter(Boolean));
      if (currentlyIgnored) {
        nextLocal.delete(rule);
        appIgnoredSites = appIgnoredSites.filter((x) => normalizeSiteRule(x) !== rule);
        await api.storage.local.set({ ignoredSites: [...nextLocal].sort() });
        localIgnoredSites = [...nextLocal].sort();
        await pushAppIgnoredChange({ remove: rule });
      } else {
        nextLocal.add(rule);
        await api.storage.local.set({ ignoredSites: [...nextLocal].sort() });
        localIgnoredSites = [...nextLocal].sort();
        await pushAppIgnoredChange({ add: rule });
        if (msg.tabId != null) tabMedia.delete(msg.tabId);
      }
      if (msg.tabId != null) refreshBadge(msg.tabId);
      sendResponse({ ok: true, ignored: !currentlyIgnored, rule });
    })();
    return true;
  }

  if (msg.type === "SEND_TO_APP") {
    (async () => {
      try {
        const ref = msg.referrer || (sender && sender.tab && sender.tab.url) || null;
        await sendToApp(msg.url, ref, msg.filename || null, msg.format || null);
        sendResponse({ ok: true });
      } catch (e) {
        const err = e.message || String(e);
        if (msg.notifyOnError) {
          notify("OpenDownloader", `Could not reach the desktop app. Start OpenDownloader and retry. (${err})`);
        }
        sendResponse({ ok: false, error: err });
      }
    })();
    return true;
  }

  if (msg.type === "CLEAR_TAB_MEDIA") {
    const tabId = msg.tabId != null ? msg.tabId : (sender && sender.tab ? sender.tab.id : -1);
    tabMedia.delete(tabId);
    refreshBadge(tabId);
    sendResponse({ ok: true });
    return false;
  }

  return false;
});

// ---- context menus ----
function createMenus() {
  try { api.contextMenus.removeAll(() => {}); } catch (_e) {}
  try {
    api.contextMenus.create({ id: "od-link", title: "Download with OpenDownloader", contexts: ["link"] });
    api.contextMenus.create({ id: "od-media", title: "Download media with OpenDownloader", contexts: ["image", "video", "audio", "source"] });
    api.contextMenus.create({ id: "od-page-video", title: "Download video/audio from this page", contexts: ["page"] });
  } catch (_e) { /* menus may already exist */ }
}

try { api.runtime.onInstalled.addListener(createMenus); } catch (_e) {}
createMenus();

api.contextMenus.onClicked.addListener((info, tab) => {
  const isPageVideo = info.menuItemId === "od-page-video";
  const url = isPageVideo ? (info.pageUrl || (tab && tab.url)) : (info.linkUrl || info.srcUrl || info.pageUrl);
  const referrer = (tab && tab.url) || info.pageUrl || null;
  if (!url || !/^(https?:|magnet:)/i.test(url)) return;
  const isTorrent = /^magnet:/i.test(url) || /\.torrent(\?|$)/i.test(url);
  const format = isTorrent ? "torrent" : (isPageVideo || isVideoPageUrl(url) ? "video_best" : null);
  sendToApp(url, referrer, null, format)
    .then(() => notify("OpenDownloader", "Choose format & folder in the OpenDownloader window."))
    .catch((e) => notify("OpenDownloader error", `Could not reach the app. Is OpenDownloader running? (${e.message})`));
});

// ---- optional auto-intercept of normal browser downloads ----
function parseContentDispositionFilename(cd) {
  if (!cd) return null;
  const star = cd.match(/filename\*\s*=\s*(?:UTF-8''|utf-8'')?([^;\r\n]+)/i);
  if (star && star[1]) {
    try {
      return basename(decodeURIComponent(star[1].trim().replace(/^["']|["']$/g, "")));
    } catch (_e) {}
  }
  const plain = cd.match(/filename\s*=\s*"([^"]+)"|filename\s*=\s*([^;\r\n]+)/i);
  if (plain) {
    return basename((plain[1] || plain[2] || "").trim().replace(/^["']|["']$/g, ""));
  }
  return null;
}

function cancelAndEraseDownload(id) {
  try {
    const cancelRes = api.downloads.cancel(id);
    if (cancelRes && typeof cancelRes.then === "function") {
      cancelRes
        .catch(() => {})
        .finally(() => {
          try {
            const eraseRes = api.downloads.erase({ id });
            if (eraseRes && typeof eraseRes.catch === "function") eraseRes.catch(() => {});
          } catch (_e) {}
        });
    } else {
      try {
        api.downloads.erase({ id });
      } catch (_e) {}
    }
  } catch (_e) {
    try {
      api.downloads.erase({ id });
    } catch (_e2) {}
  }
}

function handoffInterceptedDownload(url, referrer, filename) {
  const isTorrent = /\.torrent(\?|$)/i.test(url);
  const format = isTorrent ? "torrent" : "direct";
  sendToApp(url, referrer || null, filename || null, format).catch((e) => {
    notify(
      "OpenDownloader",
      `Could not reach the desktop app. Start OpenDownloader and retry. (${e.message || e})`
    );
  });
}

// Firefox MV3 supports blocking webRequest: cancel `Content-Disposition: attachment`
// navigations BEFORE Firefox spawns its native download popup or Save As dialog.
try {
  if (IS_FIREFOX && api.webRequest && api.webRequest.onHeadersReceived) {
    api.webRequest.onHeadersReceived.addListener(
      (details) => {
        if (!cfgLoaded || !cachedCfg.autoIntercept || !appOnline) return;
        if (details.statusCode && (details.statusCode < 200 || details.statusCode >= 300)) return;
        const cd = getHeader(details.responseHeaders, "content-disposition");
        if (!/^\s*attachment\b/i.test(cd)) return;
        const url = details.url;
        if (!url || !/^https?:/i.test(url)) return;
        if (url.startsWith("http://127.0.0.1") || url.startsWith("http://localhost")) return;
        const ref = reqReferers.get(details.requestId) || details.originUrl || details.documentUrl || null;
        if (matchIgnoredUrl(url) || (ref && matchIgnoredUrl(ref))) return;
        const filename = parseContentDispositionFilename(cd);
        handoffInterceptedDownload(url, ref, filename);
        return { cancel: true };
      },
      { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "sub_frame"] },
      ["blocking", "responseHeaders"]
    );
  }
} catch (_e) { /* webRequestBlocking unavailable (Chrome/Edge MV3) */ }

try {
  api.downloads.onCreated.addListener((item) => {
    const url = item.finalUrl || item.url;
    if (!url || !/^https?:/i.test(url)) return; // don't hijack blob:/data:/file:
    if (url.startsWith("http://127.0.0.1") || url.startsWith("http://localhost")) return;

    // Fast synchronous path: cancel BEFORE the browser has time to show a Save As
    // dialog or download popup window. Never block on network fetches here.
    if (cfgLoaded) {
      if (!cachedCfg.autoIntercept) return;
      if (matchIgnoredUrl(url) || (item.referrer && matchIgnoredUrl(item.referrer))) {
        return;
      }
      setBrowserDownloadUiEnabled(false);
      cancelAndEraseDownload(item.id);
      handoffInterceptedDownload(url, item.referrer || null, basename(item.filename));
      syncAppIgnoredSites(false).catch(() => {});
      return;
    }

    // Cold service-worker wake fallback: read local storage only (no network fetch before cancel).
    (async () => {
      const cfg = await getCfg();
      applyDownloadUiPolicy(cfg);
      if (!cfg.autoIntercept) return;
      if (matchIgnoredUrl(url) || (item.referrer && matchIgnoredUrl(item.referrer))) return;
      cancelAndEraseDownload(item.id);
      handoffInterceptedDownload(url, item.referrer || null, basename(item.filename));
      syncAppIgnoredSites(false).catch(() => {});
    })();
  });
} catch (_e) { /* downloads API unavailable */ }
