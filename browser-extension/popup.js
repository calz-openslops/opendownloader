"use strict";
const api = globalThis.browser || globalThis.chrome || {};

async function getCfg() {
  const d = { port: 7377, token: "", theme: "dark" };
  try {
    return { ...d, ...(await api.storage.local.get(d)) };
  } catch (_e) {
    return d;
  }
}

function applyTheme(mode) {
  const theme = mode === "light" ? "light" : "dark";
  document.documentElement.setAttribute("data-theme", theme);
  const lbl = document.getElementById("themeLabel");
  if (lbl) lbl.textContent = theme === "dark" ? "Light" : "Night";
}

async function initTheme() {
  const cfg = await getCfg();
  applyTheme(cfg.theme);
  const btn = document.getElementById("themeToggle");
  if (btn) {
    btn.addEventListener("click", async () => {
      const cur = document.documentElement.getAttribute("data-theme");
      const next = cur === "light" ? "dark" : "light";
      applyTheme(next);
      try {
        await api.storage.local.set({ theme: next });
      } catch (_e) {}
    });
  }
}

function setStatus(text, state) {
  const el = document.getElementById("status");
  if (!el) return;
  el.textContent = text;
  el.className = "status" + (state ? " " + state : "");
}

function fmtSize(bytes) {
  if (!bytes || bytes <= 0) return "";
  const units = ["B", "KiB", "MiB", "GiB"];
  let b = bytes;
  let u = 0;
  while (b >= 1024 && u < units.length - 1) {
    b /= 1024;
    u++;
  }
  return u === 0 ? `${b} B` : `${b.toFixed(1)} ${units[u]}`;
}

async function currentTab() {
  try {
    if (!api.tabs) return null;
    const tabs = await api.tabs.query({ active: true, currentWindow: true });
    return tabs && tabs[0] ? tabs[0] : null;
  } catch (_e) {
    return null;
  }
}

function prettyUrl(url) {
  try {
    const u = new URL(url);
    const path = u.pathname === "/" ? "" : u.pathname;
    return u.hostname + path;
  } catch (_e) {
    return url;
  }
}

async function sendMedia(url, referrer, format, btn) {
  const orig = btn.textContent;
  btn.disabled = true;
  btn.textContent = "…";
  try {
    const resp = await api.runtime.sendMessage({
      type: "SEND_TO_APP",
      url,
      referrer,
      format,
    });
    if (resp && resp.ok) {
      window.close();
      return;
    }
    throw new Error((resp && resp.error) || "app unreachable");
  } catch (_e) {
    setStatus("Could not reach OpenDownloader. Is it running?", "bad");
    btn.disabled = false;
    btn.textContent = orig;
  }
}

function makeMiniBtn(label, primary, onClick) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "mini-btn" + (primary ? " primary" : "");
  b.textContent = label;
  b.addEventListener("click", () => onClick(b));
  return b;
}

async function loadDetectedMedia() {
  const card = document.getElementById("mediaCard");
  const list = document.getElementById("mediaList");
  if (!card || !list) return;

  const tab = await currentTab();
  if (!tab) return;

  let data = null;
  try {
    data = await api.runtime.sendMessage({ type: "GET_TAB_MEDIA", tabId: tab.id });
  } catch (_e) {
    return;
  }
  if (!data || !data.ok) return;

  const ignoreBtn = document.getElementById("toggleIgnore");
  const addTabBtn = document.getElementById("addTab");
  let host = "";
  try {
    if (data.tabUrl && /^https?:/i.test(data.tabUrl)) {
      host = new URL(data.tabUrl).hostname.replace(/^www\./, "");
    }
  } catch (_e) {}

  if (ignoreBtn && host) {
    ignoreBtn.hidden = false;
    ignoreBtn.textContent = data.ignored
      ? `Unignore ${data.ignoredRule || host}`
      : `Ignore ${host}`;
    ignoreBtn.onclick = async () => {
      ignoreBtn.disabled = true;
      try {
        await api.runtime.sendMessage({
          type: "TOGGLE_IGNORE_SITE",
          site: data.ignoredRule || host,
          tabId: tab.id,
        });
        await loadDetectedMedia();
      } finally {
        ignoreBtn.disabled = false;
      }
    };
  }
  if (addTabBtn) {
    addTabBtn.disabled = !!data.ignored;
    addTabBtn.textContent = data.ignored ? "Site is ignored" : "Download this page";
  }

  if (data.ignored) {
    card.hidden = true;
    return;
  }

  const hasPage = !!data.pageMedia;
  const streams = Array.isArray(data.streams) ? data.streams : [];
  if (!hasPage && streams.length === 0) {
    card.hidden = true;
    return;
  }

  list.innerHTML = "";
  card.hidden = false;

  if (hasPage) {
    const item = document.createElement("div");
    item.className = "media-item";

    const head = document.createElement("div");
    head.className = "media-head";
    const badge = document.createElement("span");
    badge.className = "badge";
    badge.textContent = "VIDEO";
    const name = document.createElement("span");
    name.className = "media-name";
    name.textContent = data.pageMedia.title;
    name.title = data.pageMedia.url;
    head.append(badge, name);

    const actions = document.createElement("div");
    actions.className = "media-actions";
    actions.append(
      makeMiniBtn("Video (MP4)", true, (b) => sendMedia(data.pageMedia.url, data.tabUrl, "video_best", b)),
      makeMiniBtn("MP3", false, (b) => sendMedia(data.pageMedia.url, data.tabUrl, "audio_mp3", b)),
      makeMiniBtn("M4A", false, (b) => sendMedia(data.pageMedia.url, data.tabUrl, "audio_m4a", b))
    );

    item.append(head, actions);
    list.appendChild(item);
  }

  for (const s of streams.slice(0, 8)) {
    const item = document.createElement("div");
    item.className = "media-item";

    const head = document.createElement("div");
    head.className = "media-head";
    const badge = document.createElement("span");
    const kindLower = (s.kind || "VIDEO").toLowerCase();
    badge.className = "badge " + kindLower;
    badge.textContent = s.kind || "VIDEO";
    const name = document.createElement("span");
    name.className = "media-name";
    name.textContent = s.name || prettyUrl(s.url);
    name.title = s.url;
    head.append(badge, name);
    if (s.size) {
      const sz = document.createElement("span");
      sz.className = "media-size";
      sz.textContent = fmtSize(s.size);
      head.appendChild(sz);
    }

    const actions = document.createElement("div");
    actions.className = "media-actions";
    const ref = s.referrer || data.tabUrl;
    const dlLabel = s.kind === "HLS" || s.kind === "DASH" ? "Download MP4" : "Download";
    actions.append(
      makeMiniBtn(dlLabel, true, (b) => sendMedia(s.url, ref, s.format || "video_best", b)),
      makeMiniBtn("MP3", false, (b) => sendMedia(s.url, ref, "audio_mp3", b))
    );

    item.append(head, actions);
    list.appendChild(item);
  }
}

async function showPage() {
  const el = document.getElementById("pageUrl");
  if (!el) return;
  const tab = await currentTab();
  const url = tab && tab.url ? tab.url : "";
  if (!url || !/^https?:/i.test(url)) {
    el.textContent = "This page can't be downloaded";
    el.title = "";
    return;
  }
  el.textContent = prettyUrl(url);
  el.title = url;
}

async function ping() {
  const cfg = await getCfg();
  try {
    const headers = {};
    if (cfg.token) headers["X-OpenDownloader-Token"] = cfg.token;
    const r = await fetch(`http://127.0.0.1:${cfg.port}/ping`, { headers });
    const j = await r.json();
    if (j && j.ok) {
      setStatus(`Connected to OpenDownloader ${j.version || ""}`.trim(), "ok");
      return true;
    }
    throw new Error("bad response");
  } catch (_e) {
    setStatus("Not connected. Start OpenDownloader.", "bad");
    return false;
  }
}

document.getElementById("addTab").addEventListener("click", async () => {
  const btn = document.getElementById("addTab");
  const tab = await currentTab();
  const url = tab && tab.url ? tab.url : "";
  if (!url || !/^https?:/i.test(url)) {
    setStatus("This page can't be downloaded.", "bad");
    return;
  }
  await sendMedia(url, url, null, btn);
});

document.getElementById("openOptions").addEventListener("click", () => {
  if (api.runtime && api.runtime.openOptionsPage) {
    api.runtime.openOptionsPage();
  } else {
    window.open(api.runtime ? api.runtime.getURL("options.html") : "options.html");
  }
});

initTheme();
showPage();
loadDetectedMedia();
ping();
