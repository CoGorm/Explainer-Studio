// Theme: "dark" | "light" | "system". Applied as class `dk` / `lt` on <html>.
// Persisted in localStorage (read by theme-boot.js before first paint) and
// mirrored to the server settings (PUT /api/settings).

import { fetchSettings, saveSettings } from "./api.js";

const KEY = "xp.theme";
/** @typedef {"dark"|"light"|"system"} ThemePref */

/** @type {{theme:ThemePref, defaultQuality:"draft"|"standard"|"best"}} */
export const settings = { theme: readLocal(), defaultQuality: "standard" };
const listeners = new Set();

/** @returns {ThemePref} */
function readLocal() {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "dark" || v === "light" || v === "system") return v;
  } catch { /* ignore */ }
  return "system";
}

const mq = window.matchMedia ? matchMedia("(prefers-color-scheme: light)") : null;

/** @returns {"dark"|"light"} the theme actually shown */
export function effectiveTheme() {
  if (settings.theme === "system") return mq && mq.matches ? "light" : "dark";
  return settings.theme;
}

function apply() {
  const t = effectiveTheme();
  document.documentElement.classList.toggle("dk", t === "dark");
  document.documentElement.classList.toggle("lt", t === "light");
  for (const l of [...listeners]) l(t);
}

/** @param {(t:"dark"|"light") => void} fn @returns {() => void} */
export function onThemeChange(fn) { listeners.add(fn); return () => listeners.delete(fn); }

/** @param {ThemePref} pref */
export function setTheme(pref) {
  settings.theme = pref;
  try { localStorage.setItem(KEY, pref); } catch { /* ignore */ }
  apply();
  saveSettings(settings).catch(() => {});
}

/** Flip between dark and light (leaves "system"). */
export function toggleTheme() { setTheme(effectiveTheme() === "dark" ? "light" : "dark"); }

/** @param {"draft"|"standard"|"best"} q */
export function setDefaultQuality(q) {
  settings.defaultQuality = q;
  saveSettings(settings).catch(() => {});
}

/** Apply now, follow the OS when on "system", and adopt the server's settings. */
export async function initTheme() {
  apply();
  mq?.addEventListener?.("change", () => { if (settings.theme === "system") apply(); });
  try {
    const s = await fetchSettings();
    if (s && (s.theme === "dark" || s.theme === "light" || s.theme === "system")) {
      // localStorage wins when it was set explicitly in this browser.
      let local = null;
      try { local = localStorage.getItem(KEY); } catch { /* ignore */ }
      if (!local) { settings.theme = s.theme; try { localStorage.setItem(KEY, s.theme); } catch { /* ignore */ } }
    }
    if (s && (s.defaultQuality === "draft" || s.defaultQuality === "standard" || s.defaultQuality === "best")) settings.defaultQuality = s.defaultQuality;
    apply();
  } catch { /* settings API missing: keep local */ }
}
