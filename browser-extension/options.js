"use strict";
const api = globalThis.browser || globalThis.chrome;

const DEFAULTS = { port: 7377, token: "", autoIntercept: false, forwardCookies: true };

async function load() {
  const s = { ...DEFAULTS, ...(await api.storage.local.get(DEFAULTS)) };
  document.getElementById("port").value = s.port;
  document.getElementById("token").value = s.token;
  document.getElementById("autoIntercept").checked = !!s.autoIntercept;
  document.getElementById("forwardCookies").checked = !!s.forwardCookies;
}

document.getElementById("save").addEventListener("click", async () => {
  const port = parseInt(document.getElementById("port").value, 10) || 7377;
  const token = document.getElementById("token").value.trim();
  const autoIntercept = document.getElementById("autoIntercept").checked;
  const forwardCookies = document.getElementById("forwardCookies").checked;
  await api.storage.local.set({ port, token, autoIntercept, forwardCookies });
  const saved = document.getElementById("saved");
  saved.textContent = "Saved";
  setTimeout(() => (saved.textContent = ""), 1500);
});

load();
