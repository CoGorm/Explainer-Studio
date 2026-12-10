// Theatre: cinema watching. Always dark (a dark room keeps the paper stage the
// brightest thing on screen), stage centred, caption under it, minimal
// controls that fade out while playing and idle. Esc goes back, F fullscreen.

import { h, icon } from "../dom.js";
import { go, pkgHash, replaceHash } from "../router.js";
import { coreBar, playButton, timeReadout, volumeControl } from "../ui/transport.js";
import { bindKeys } from "../ui/keys.js";

/** @typedef {import("../session.js").PackageSession} PackageSession */

const IDLE_MS = 2500;

/**
 * @param {HTMLElement} root @param {PackageSession} s @param {{prevMode:string}} ctx
 * @returns {() => void}
 */
export function mountTheatre(root, s, ctx) {
  /** @type {Function[]} */ const cleanup = [];
  const back = () => go(pkgHash(/** @type {any} */ (ctx.prevMode === "s" ? "s" : "w"), s.slug));

  const title = h("span", { class: "ser th-title" }, s.manifest?.title || s.slug);
  const header = h("header", { class: "th-head" },
    h("a", { class: "th-exit", href: pkgHash(/** @type {any} */ (ctx.prevMode === "s" ? "s" : "w"), s.slug),
      onclick: (/** @type {Event} */ e) => { e.preventDefault(); back(); } },
      h("span", { class: "icon", html: icon("back", 16) }), "Exit theatre"),
    h("div", { class: "th-titlewrap" }, title),
    h("span", { class: "th-hint" }, "Esc to exit"));

  const stageSlot = h("div", { class: "stage-slot th-stage" });
  const caption = h("p", { class: "th-cap" });
  const capWrap = h("div", { class: "th-capwrap", "aria-live": "polite" }, caption);
  const chLabel = h("span", { class: "th-ch" });
  const ccBtn = h("button", { class: "ib th-ib", type: "button", "aria-label": "Captions", title: "Captions (C)", html: icon("cc", 18, 1.8),
    onclick: () => s.core?.toggleCaptions() });
  const fsBtn = h("button", { class: "ib th-ib", type: "button", "aria-label": "Full screen", title: "Full screen (F)", html: icon("theatre", 18, 1.8),
    onclick: () => toggleFs() });
  const controls = h("div", { class: "th-controls" },
    playButton(s, cleanup, "th-play"),
    h("div", { class: "th-progress" },
      coreBar(s, cleanup, { cls: "th-bar", onScrubEnd: () => persistHash() }),
      h("div", { class: "th-labels" }, chLabel, timeReadout(s, cleanup))),
    ccBtn, volumeControl(s, cleanup, 18), fsBtn);
  const main = h("main", { class: "th-main" }, stageSlot, capWrap, controls);
  const el = h("div", { class: "theatre dk" }, header, main);
  root.replaceChildren(el);
  s.attach(stageSlot);

  function toggleFs() {
    if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
    else el.requestFullscreen?.().catch(() => {});
  }
  const onFs = () => el.classList.toggle("is-fs", document.fullscreenElement === el);
  document.addEventListener("fullscreenchange", onFs);
  cleanup.push(() => {
    document.removeEventListener("fullscreenchange", onFs);
    if (document.fullscreenElement === el) document.exitFullscreen().catch(() => {});
  });

  // Fade the chrome out while playing and idle.
  let idleTimer = 0;
  const wake = () => {
    el.classList.remove("is-idle");
    clearTimeout(idleTimer);
    idleTimer = window.setTimeout(() => { if (s.core?.playing && !controls.matches(":hover")) el.classList.add("is-idle"); }, IDLE_MS);
  };
  el.addEventListener("pointermove", wake);
  el.addEventListener("pointerdown", wake);
  document.addEventListener("keydown", wake);
  cleanup.push(() => { clearTimeout(idleTimer); document.removeEventListener("keydown", wake); });

  let lastCap = /** @type {string|null} */ (null);
  function syncCaption() {
    const c = s.core;
    const cue = c && c.captions ? c.activeCue : null;
    const txt = cue ? cue.text : "";
    if (txt !== lastCap) { caption.textContent = txt; lastCap = txt; }
  }
  function syncState() {
    const c = s.core;
    ccBtn.setAttribute("aria-pressed", String(!!c?.captions));
    ccBtn.classList.toggle("is-off", !c?.captions);
    lastCap = null; syncCaption();
    if (c && !c.playing) el.classList.remove("is-idle"); else wake();
  }
  function syncChapter() {
    const c = s.core;
    const ch = c ? c.chapters[c.chapterIndex] : null;
    chLabel.textContent = ch && c ? `${c.chapterIndex + 1} · ${ch.title}` : "";
  }
  function build() {
    title.textContent = s.manifest?.title || s.slug;
    document.title = `${s.manifest?.title || s.slug} · Theatre`;
    el.classList.toggle("is-legacy", s.legacy);
    syncState(); syncChapter();
  }
  function persistHash() { if (s.core && !s.core.playing) replaceHash(pkgHash("t", s.slug, { t: s.core.t })); }

  if (s.loaded) build();
  cleanup.push(
    s.on("loaded", build),
    s.bind({ cue: syncCaption, tick: syncCaption, state: syncState, chapter: syncChapter, pause: persistHash }),
    bindKeys(s, { onEscape: back, onFullscreen: toggleFs }),
  );
  wake();
  return () => { for (const f of cleanup) f(); };
}
