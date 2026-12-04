"use strict";
const api = globalThis.browser || globalThis.chrome;

const DEFAULTS = { port: 7377, token: "", autoIntercept: false, forwardCookies: true };

async function load() {
  try {
    const s = { ...DEFAULTS, ...(await api.storage.local.get(DEFAULTS)) };
    document.getElementById("port").value = s.port;
    document.getElementById("token").value = s.token;
    document.getElementById("autoIntercept").checked = !!s.autoIntercept;
    document.getElementById("forwardCookies").checked = !!s.forwardCookies;
  } catch (_e) {
    /* storage unavailable — leave the defaults in place */
  }
}

document.getElementById("save").addEventListener("click", async () => {
  const saved = document.getElementById("saved");
  const btn = document.getElementById("save");
  const port = parseInt(document.getElementById("port").value, 10) || 7377;
  const token = document.getElementById("token").value.trim();
  const autoIntercept = document.getElementById("autoIntercept").checked;
  const forwardCookies = document.getElementById("forwardCookies").checked;

  btn.disabled = true;
  try {
    await api.storage.local.set({ port, token, autoIntercept, forwardCookies });
    saved.className = "saved";
    saved.textContent = "Saved";
  } catch (_e) {
    saved.className = "saved bad";
    saved.textContent = "Could not save";
  } finally {
    btn.disabled = false;
    setTimeout(() => (saved.textContent = ""), 1800);
  }
});

load();
