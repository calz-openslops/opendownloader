"use strict";
const api = globalThis.browser || globalThis.chrome;

async function getCfg() {
  const d = { port: 7377, token: "" };
  try { return { ...d, ...(await api.storage.local.get(d)) }; } catch (_e) { return d; }
}

async function ping() {
  const el = document.getElementById("status");
  const cfg = await getCfg();
  try {
    const headers = {};
    if (cfg.token) headers["X-OpenDownloader-Token"] = cfg.token;
    const r = await fetch(`http://127.0.0.1:${cfg.port}/ping`, { headers });
    const j = await r.json();
    if (j && j.ok) {
      el.textContent = `Connected to OpenDownloader ${j.version || ""}`.trim();
      el.className = "ok";
      return true;
    }
    throw new Error("bad response");
  } catch (_e) {
    el.textContent = "Not connected. Start OpenDownloader.";
    el.className = "bad";
    return false;
  }
}

document.getElementById("addTab").addEventListener("click", async () => {
  const cfg = await getCfg();
  const tabs = await api.tabs.query({ active: true, currentWindow: true });
  const url = tabs && tabs[0] && tabs[0].url;
  if (!url || !/^https?:/i.test(url)) return;
  const headers = { "Content-Type": "application/json" };
  if (cfg.token) headers["X-OpenDownloader-Token"] = cfg.token;
  try {
    await fetch(`http://127.0.0.1:${cfg.port}/request`, {
      method: "POST", headers, body: JSON.stringify({ url, referrer: url }),
    });
    window.close();
  } catch (_e) { /* ignore */ }
});

document.getElementById("openOptions").addEventListener("click", () => {
  if (api.runtime.openOptionsPage) api.runtime.openOptionsPage();
  else window.open(api.runtime.getURL("options.html"));
});

ping();
