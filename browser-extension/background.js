// OpenDownloader browser-extension background worker.
// Sends links to the local OpenDownloader app via its 127.0.0.1 HTTP bridge.
"use strict";

const api = globalThis.browser || globalThis.chrome;

const DEFAULTS = {
  port: 7377,
  token: "",
  autoIntercept: false,   // intercept normal browser downloads
  forwardCookies: true,   // forward cookies for authenticated downloads
};

async function getCfg() {
  try {
    const stored = await api.storage.local.get(DEFAULTS);
    return { ...DEFAULTS, ...stored };
  } catch (_e) {
    return { ...DEFAULTS };
  }
}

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

async function sendToApp(url, referrer, filename) {
  const cfg = await getCfg();
  const payload = { url };
  if (referrer) payload.referrer = referrer;
  if (filename) payload.filename = filename;

  if (cfg.forwardCookies) {
    try {
      const cookies = await api.cookies.getAll({ url });
      if (cookies && cookies.length) {
        payload.cookies = cookies.map((c) => `${c.name}=${c.value}`).join("; ");
      }
    } catch (_e) { /* cookies permission / non-http */ }
  }

  const headers = { "Content-Type": "application/json" };
  if (cfg.token) headers["X-OpenDownloader-Token"] = cfg.token;

  const endpoint = `http://127.0.0.1:${cfg.port}/request`;
  const resp = await fetch(endpoint, { method: "POST", headers, body: JSON.stringify(payload) });
  if (!resp.ok) throw new Error(`app responded ${resp.status}`);
  return resp.json();
}

// ---- context menus ----
function createMenus() {
  try { api.contextMenus.removeAll(() => {}); } catch (_e) {}
  try {
    api.contextMenus.create({ id: "od-link", title: "Download with OpenDownloader", contexts: ["link"] });
    api.contextMenus.create({ id: "od-media", title: "Download with OpenDownloader", contexts: ["image", "video", "audio", "source"] });
    api.contextMenus.create({ id: "od-page", title: "Download page with OpenDownloader", contexts: ["page"] });
  } catch (_e) { /* menus may already exist */ }
}

try { api.runtime.onInstalled.addListener(createMenus); } catch (_e) {}
createMenus();

api.contextMenus.onClicked.addListener((info, tab) => {
  const url = info.linkUrl || info.srcUrl || info.pageUrl;
  const referrer = (tab && tab.url) || info.pageUrl || null;
  if (!url || !/^https?:/i.test(url)) return;
  sendToApp(url, referrer, null)
    .then(() => notify("OpenDownloader", "Choose a folder to save to in the app."))
    .catch((e) => notify("OpenDownloader error", `Could not reach the app. Is OpenDownloader running? (${e.message})`));
});

// ---- optional auto-intercept of normal browser downloads ----
try {
  api.downloads.onCreated.addListener(async (item) => {
    const cfg = await getCfg();
    if (!cfg.autoIntercept) return;
    const url = item.finalUrl || item.url;
    if (!url || !/^https?:/i.test(url)) return; // don't hijack blob:/data:/file:
    try { api.downloads.cancel(item.id); } catch (_e) {}
    try { api.downloads.erase({ id: item.id }); } catch (_e) {}
    sendToApp(url, item.referrer || null, basename(item.filename)).catch(() => {});
  });
} catch (_e) { /* downloads API unavailable */ }
