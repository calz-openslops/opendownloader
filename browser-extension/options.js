"use strict";
const api = globalThis.browser || globalThis.chrome;

const DEFAULTS = { port: 7377, token: "", autoIntercept: false, forwardCookies: true, floatingButton: true, ignoredSites: [], theme: "dark" };

function applyTheme(mode) {
  const theme = mode === "light" ? "light" : "dark";
  document.documentElement.setAttribute("data-theme", theme);
  const lbl = document.getElementById("themeLabel");
  if (lbl) lbl.textContent = theme === "dark" ? "Light" : "Night";
}

async function load() {
  try {
    const s = { ...DEFAULTS, ...(await api.storage.local.get(DEFAULTS)) };
    applyTheme(s.theme);
    document.getElementById("port").value = s.port;
    document.getElementById("token").value = s.token;
    document.getElementById("autoIntercept").checked = !!s.autoIntercept;
    document.getElementById("forwardCookies").checked = !!s.forwardCookies;
    document.getElementById("floatingButton").checked = s.floatingButton !== false;
    const ignoredEl = document.getElementById("ignoredSites");
    if (ignoredEl) {
      ignoredEl.value = Array.isArray(s.ignoredSites) ? s.ignoredSites.join("\n") : "";
    }
  } catch (_e) {
    applyTheme("dark");
  }
}

const themeToggle = document.getElementById("themeToggle");
if (themeToggle) {
  themeToggle.addEventListener("click", async () => {
    const cur = document.documentElement.getAttribute("data-theme");
    const next = cur === "light" ? "dark" : "light";
    applyTheme(next);
    try {
      await api.storage.local.set({ theme: next });
    } catch (_e) {}
  });
}

document.getElementById("save").addEventListener("click", async () => {
  const saved = document.getElementById("saved");
  const btn = document.getElementById("save");
  const port = parseInt(document.getElementById("port").value, 10) || 7377;
  const token = document.getElementById("token").value.trim();
  const autoIntercept = document.getElementById("autoIntercept").checked;
  const forwardCookies = document.getElementById("forwardCookies").checked;
  const floatingButton = document.getElementById("floatingButton").checked;
  const ignoredRaw = (document.getElementById("ignoredSites")?.value || "");
  const ignoredSites = [...new Set(
    ignoredRaw
      .split(/\r?\n/)
      .map((line) => {
        let s = line.trim().toLowerCase();
        if (!s) return "";
        if (s.includes("://")) {
          try { s = new URL(s).hostname.toLowerCase(); } catch (_e) { return ""; }
        } else {
          s = s.replace(/^\*\./, "").replace(/^\.+/, "").split("/")[0].split(":")[0];
        }
        return s.replace(/^www\./, "").replace(/^\.+|\.+$/g, "").trim();
      })
      .filter(Boolean)
  )].sort();

  btn.disabled = true;
  try {
    await api.storage.local.set({ port, token, autoIntercept, forwardCookies, floatingButton, ignoredSites });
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
