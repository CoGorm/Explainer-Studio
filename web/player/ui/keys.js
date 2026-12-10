// Keyboard shortcuts for the package views, and the "?" help overlay.

import { h, isTyping } from "../dom.js";

/** @typedef {import("../session.js").PackageSession} PackageSession */

export const SHORTCUTS = [
  ["Space / K", "Play or pause"],
  ["← / →", "Seek 5 s"],
  ["J / L", "Seek 10 s"],
  [", / .", "Previous / next cue"],
  ["1 – 9", "Jump to chapter"],
  ["Home / End", "Start / end"],
  ["M", "Mute"],
  ["C", "Captions (Theatre)"],
  ["F", "Fullscreen"],
  ["N", "Add a note at the current time"],
  ["Q", "Chapter checkpoints on / off"],
  ["1 – 9 / Enter", "Answer / continue (at a checkpoint)"],
  ["D", "Frame-time readout"],
  ["Esc", "Back"],
  ["?", "This help"],
];

let helpEl = /** @type {HTMLElement|null} */ (null);
/** @param {boolean} [show] */
export function toggleHelp(show) {
  const want = show ?? !helpEl;
  if (!want) { helpEl?.remove(); helpEl = null; return; }
  if (helpEl) return;
  helpEl = h("div", { class: "backdrop", onmousedown: (/** @type {Event} */ e) => { if (e.target === helpEl) toggleHelp(false); } },
    h("div", { class: "dialog help", role: "dialog", "aria-label": "Keyboard shortcuts" },
      h("p", { class: "dialog__title ser" }, "Keyboard shortcuts"),
      h("dl", {}, ...SHORTCUTS.flatMap(([k, d]) => [h("dt", {}, h("kbd", {}, k)), h("dd", {}, d)])),
      h("div", { class: "dialog__actions" }, h("button", { class: "btn", type: "button", onclick: () => toggleHelp(false) }, "Close"))));
  document.body.append(helpEl);
}

/**
 * Bind the player shortcuts. Handlers that are not given fall back to defaults.
 * @param {PackageSession} s
 * @param {{onEscape?:() => void, onNote?:() => void, onFullscreen?:() => void, onCaptions?:() => void,
 *          extra?:(e:KeyboardEvent) => boolean}} o
 * @returns {() => void} unbind
 */
export function bindKeys(s, o) {
  /** @param {KeyboardEvent} e */
  const onKey = (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (isTyping(e.target)) return;
    if (document.querySelector(".backdrop") && !(helpEl && (e.key === "?" || e.key === "Escape"))) return;
    if (s.checkpointUI.key(e)) { e.preventDefault(); return; }
    if (o.extra && o.extra(e)) { e.preventDefault(); return; }
    const c = s.core;
    const k = e.key;
    let handled = true;
    switch (k) {
      case " ": case "k": case "K": s.toggle(); break;
      case "ArrowLeft": c?.seekBy(-5); break;
      case "ArrowRight": c?.seekBy(5); break;
      case "j": case "J": c?.seekBy(-10); break;
      case "l": case "L": c?.seekBy(10); break;
      case ",": case "<": c?.stepCue(-1); break;
      case ".": case ">": c?.stepCue(1); break;
      case "m": case "M": if (c?.clock.audio) c.toggleMute(); break;
      case "c": case "C": if (o.onCaptions) o.onCaptions(); else c?.toggleCaptions(); break;
      case "f": case "F": if (o.onFullscreen) o.onFullscreen(); else s.toggleFullscreen(); break;
      case "n": case "N": if (o.onNote) o.onNote(); else handled = false; break;
      case "d": case "D": s.toggleDev(); break;
      case "q": case "Q": s.toggleCheckpoints(); break;
      case "Home": c?.seek(0); break;
      case "End": if (c) c.seek(c.duration); break;
      case "?": toggleHelp(); break;
      case "Escape":
        if (helpEl) toggleHelp(false);
        else if (document.fullscreenElement) handled = false;
        else if (o.onEscape) o.onEscape();
        else handled = false;
        break;
      default:
        if (c && /^[1-9]$/.test(k) && Number(k) <= c.chapters.length) c.jumpChapter(Number(k) - 1);
        else handled = false;
    }
    if (handled) {
      e.preventDefault();
      const t = /** @type {HTMLElement} */ (e.target);
      if (t && t !== document.body && (t.tagName === "BUTTON" || t.tagName === "A" || t.tagName === "INPUT")) t.blur();
    }
  };
  document.addEventListener("keydown", onKey);
  return () => { document.removeEventListener("keydown", onKey); toggleHelp(false); };
}
