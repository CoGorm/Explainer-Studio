// Transcript panel: the timeline's cues grouped by chapter, the current cue
// highlighted and kept in view, click a cue to seek to it.

import { h } from "../dom.js";

/** @typedef {import("../session.js").PackageSession} PackageSession */

/** @param {PackageSession} s @param {Function[]} cleanup */
export function transcript(s, cleanup) {
  const el = h("div", { class: "transcript" });
  /** @type {HTMLElement[]} */ let cueEls = [];
  let userScrollAt = 0;
  let cur = -1;
  const scroller = () => /** @type {HTMLElement|null} */ (el.closest(".panel__body"));
  const markUser = () => { userScrollAt = performance.now(); };
  el.addEventListener("wheel", markUser, { passive: true });
  el.addEventListener("touchmove", markUser, { passive: true });

  function build() {
    const c = s.core;
    cur = -1;
    if (!c) {
      el.replaceChildren(h("p", { class: "muted" }, s.legacy ? "Legacy explainers have no transcript." : "Loading…"));
      cueEls = [];
      return;
    }
    const out = [];
    cueEls = [];
    c.chapters.forEach((ch, i) => {
      out.push(h("p", { class: "lab transcript__ch" }, `${i + 1} · ${ch.title}`));
      for (const q of c.cues) {
        if (q.chapter !== ch.id) continue;
        const p = h("p", { class: "transcript__cue", "data-cue": q.id, tabindex: "0", role: "button",
          onclick: () => { s.core?.seek(q.start); },
          onkeydown: (/** @type {KeyboardEvent} */ e) => { if (e.key === "Enter") { e.preventDefault(); s.core?.seek(q.start); } } }, q.text);
        cueEls.push(p);
        out.push(p);
      }
    });
    if (!c.cues.length) out.push(h("p", { class: "muted" }, "No cues."));
    el.replaceChildren(...out);
    sync(true);
  }

  /** @param {boolean} [instant] */
  function sync(instant = false) {
    const c = s.core;
    if (!c) return;
    const i = c.cueIndex;
    if (i === cur) return;
    cueEls[cur]?.classList.remove("is-cur");
    cur = i;
    const elCue = cueEls[i];
    if (!elCue) return;
    elCue.classList.add("is-cur");
    const sc = scroller();
    if (sc && performance.now() - userScrollAt > 4000 && el.isConnected) {
      const r = elCue.getBoundingClientRect(), sr = sc.getBoundingClientRect();
      const target = sc.scrollTop + (r.top - sr.top) - sr.height * 0.3;
      sc.scrollTo({ top: Math.max(0, target), behavior: instant ? "auto" : "smooth" });
    }
  }

  build();
  cleanup.push(s.on("loaded", build), s.bind({ cue: () => sync() }));
  return el;
}
