// App chrome shared by Dashboard, Workspace and Studio: the 44 px header
// (logo, breadcrumbs, a right-hand slot, the mode switcher) and the 56 px rail
// (home, generation runs, theme toggle, settings).

import { h, icon, iconBtn } from "../dom.js";
import { go, pkgHash } from "../router.js";
import { store } from "../store.js";
import { settings, setTheme, toggleTheme, effectiveTheme, onThemeChange, setDefaultQuality } from "../theme.js";
import { openJobsDrawer } from "./jobs.js";
import { showMenu } from "./overlay.js";

/** @typedef {import("../router.js").Mode} Mode */

/**
 * @param {{
 *   home?: boolean,
 *   crumbs?: ({label:string, onclick?:() => void, strong?:boolean})[],
 *   right?: (Node|null)[],
 *   mode?: Mode, slug?: string,
 *   beforeMode?: (mode:Mode) => boolean,
 * }} o
 * @returns {{el:HTMLElement, body:HTMLElement, header:HTMLElement, setCrumbs:(c:any[]) => void, destroy:() => void}}
 */
export function buildShell(o) {
  const logo = h("a", { class: "logo", href: "#/" },
    h("span", { class: "logo__mark", html: icon("logo", 11) }), "Explainer Studio");
  const crumbsEl = h("span", { class: "crumbs" });
  /** @param {NonNullable<typeof o.crumbs>} list */
  const setCrumbs = (list) => crumbsEl.replaceChildren(...list.flatMap((c) => [
    h("span", { class: "crumb-sep" }, "/"),
    c.onclick
      ? h("button", { class: "crumb", type: "button", onclick: c.onclick }, c.label)
      : h("span", { class: c.strong ? "crumb crumb--here" : "crumb crumb--dim" }, c.label),
  ]));
  setCrumbs(o.crumbs || []);
  const header = h("header", { class: "hdr" }, logo, crumbsEl, ...(o.right || []).filter(Boolean));
  if (o.mode && o.slug) header.append(modeSwitch(o.mode, o.slug, o.beforeMode));

  // Rail
  const homeBtn = h("a", { class: "ib ib--rail" + (o.home ? " is-on" : ""), href: "#/", "aria-label": "Home", title: "Home", html: icon("home", 19, 1.8) });
  if (o.home) homeBtn.setAttribute("aria-current", "page");
  const dot = h("span", { class: "rail-dot", hidden: true });
  const runsBtn = h("button", { class: "ib ib--rail", type: "button", "aria-label": "Generation runs", title: "Generation runs",
    onclick: () => openJobsDrawer(), html: icon("runs", 19, 1.8) }, dot);
  const themeBtn = h("button", { class: "ib ib--rail rail-theme", type: "button", onclick: () => toggleTheme() });
  const setBtn = h("button", { class: "ib ib--rail", type: "button", "aria-label": "Settings", title: "Settings", html: icon("settings", 19, 1.8),
    onclick: (/** @type {MouseEvent} */ e) => openSettings(/** @type {HTMLElement} */ (e.currentTarget)) });
  const rail = h("nav", { class: "rail", "aria-label": "Main" }, homeBtn, runsBtn, themeBtn, setBtn);

  function syncTheme() {
    const dark = effectiveTheme() === "dark";
    themeBtn.innerHTML = icon(dark ? "sun" : "moon", 18, 1.8);
    const label = dark ? "Switch to light theme" : "Switch to dark theme";
    themeBtn.setAttribute("aria-label", label);
    themeBtn.title = label;
  }
  function syncRuns() {
    const n = store.activeJobs().length;
    dot.hidden = n === 0;
    const label = n ? `Generation runs, ${n} active` : "Generation runs";
    runsBtn.setAttribute("aria-label", label);
    runsBtn.title = label;
  }
  syncTheme(); syncRuns();
  const unsubs = [onThemeChange(syncTheme), store.on("jobs", syncRuns)];

  const body = h("div", { class: "shell__body" });
  const el = h("div", { class: "shell" }, header, h("div", { class: "shell__main" }, rail, body));
  return { el, body, header, setCrumbs, destroy: () => unsubs.forEach((u) => u()) };
}

/**
 * Workspace / Studio / Theatre switcher. Navigation keeps the session (t and
 * play state live in the PlayerCore), so the links carry no deep link.
 * @param {Mode} mode @param {string} slug @param {(m:Mode) => boolean} [before]
 */
export function modeSwitch(mode, slug, before) {
  /** @param {Mode} m @param {string} label @param {string} [ic] */
  const link = (m, label, ic) => {
    const a = h("a", { class: "mode", href: pkgHash(m, slug), html: (ic || "") + label,
      onclick: (/** @type {MouseEvent} */ e) => {
        e.preventDefault();
        if (m === mode) return;
        if (before && !before(m)) return;
        go(pkgHash(m, slug));
      } });
    if (m === mode) a.setAttribute("aria-current", "page");
    return a;
  };
  return h("nav", { class: "modes", "aria-label": "Mode" },
    link("w", "Workspace"), link("s", "Studio"), link("t", "Theatre", icon("theatre", 13)));
}

/** @param {HTMLElement} anchor */
function openSettings(anchor) {
  const r = anchor.getBoundingClientRect();
  const t = settings.theme, q = settings.defaultQuality;
  showMenu(r.right + 6, r.top - 150, [
    { heading: "Theme" },
    { label: "Dark", current: t === "dark", onclick: () => setTheme("dark") },
    { label: "Light", current: t === "light", onclick: () => setTheme("light") },
    { label: "Match system", current: t === "system", onclick: () => setTheme("system") },
    "sep",
    { heading: "Default quality" },
    { label: "Draft", current: q === "draft", onclick: () => setDefaultQuality("draft") },
    { label: "Standard", current: q === "standard", onclick: () => setDefaultQuality("standard") },
    { label: "Best", current: q === "best", onclick: () => setDefaultQuality("best") },
  ]);
}

/** Folder path -> crumbs (each opens the dashboard at that folder). @param {string} folder */
export function folderCrumbs(folder) {
  if (!folder) return [{ label: "Library", onclick: () => openFolder("") }];
  const parts = folder.split("/");
  return parts.map((p, i) => ({ label: p, onclick: () => openFolder(parts.slice(0, i + 1).join("/")) }));
}

/** Open the dashboard on a folder. @param {string} folder */
export function openFolder(folder) {
  try { localStorage.setItem("xp.dash.folder", folder); } catch { /* ignore */ }
  go("#/");
}
export { iconBtn };
