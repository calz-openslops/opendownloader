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

  const cfg = await getCfg();
  const headers = { "Content-Type": "application/json" };
  if (cfg.token) headers["X-OpenDownloader-Token"] = cfg.token;

  const label = btn.textContent;
  btn.disabled = true;
  btn.textContent = "Sending…";
  try {
    const resp = await fetch(`http://127.0.0.1:${cfg.port}/request`, {
      method: "POST",
      headers,
      body: JSON.stringify({ url, referrer: url }),
    });
    if (!resp.ok) throw new Error(`app responded ${resp.status}`);
    window.close();
  } catch (_e) {
    setStatus("Could not reach OpenDownloader. Is it running?", "bad");
    btn.disabled = false;
    btn.textContent = label;
  }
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
ping();
