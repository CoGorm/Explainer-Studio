// Transport pieces bound to a PackageSession's PlayerCore: play button,
// previous/next cue, the segmented chapter progress bar, time readout, speed
// and volume. Each takes a `cleanup` array and pushes its unbind functions.

import { h, icon } from "../dom.js";
import { RATES } from "../core.js";
import { fmtTime, chapterIndexAt } from "../timeline.js";

/** @typedef {import("../session.js").PackageSession} PackageSession */
/** @typedef {{start:number, end:number, title?:string, id?:string}} Seg */

/**
 * Segmented progress bar: one segment per chapter, widths by duration.
 * @param {Seg[]} chapters @param {number} duration
 * @param {{onSeek?:(t:number) => void, onScrubEnd?:() => void, cls?:string}} [o]
 * @returns {{el:HTMLElement, update:(t:number) => void}}
 */
export function segBar(chapters, duration, o = {}) {
  const segs = chapters.length ? chapters : [{ start: 0, end: duration || 1 }];
  const items = segs.map((c) => h("i", { style: `flex:${Math.max(0.001, c.end - c.start)}` }));
  const bar = h("div", { class: "bar" }, ...items);
  const tip = h("div", { class: "seg-tip", hidden: true });
  const el = h("div", { class: "segbar" + (o.cls ? " " + o.cls : "") + (o.onSeek ? " is-seekable" : ""), role: o.onSeek ? "slider" : "progressbar",
    "aria-label": "Progress", "aria-valuemin": "0", "aria-valuemax": String(Math.round(duration)) }, bar, tip);
  let last = -1;
  /** @param {number} t */
  function update(t) {
    if (Math.abs(t - last) < 0.02) return;
    last = t;
    for (let i = 0; i < segs.length; i++) {
      const c = segs[i];
      const f = c.end <= c.start ? (t >= c.end ? 1 : 0) : Math.max(0, Math.min(1, (t - c.start) / (c.end - c.start)));
      const p = Math.round(f * 1000) / 10;
      items[i].style.background = f >= 1 ? "var(--seg-on)" : f <= 0 ? "var(--seg-off)" : `linear-gradient(90deg, var(--seg-on) ${p}%, var(--seg-off) ${p}%)`;
    }
    const ci = chapterIndexAt({ chapters: segs, cues: [] }, t);
    el.setAttribute("aria-valuenow", String(Math.round(t)));
    el.setAttribute("aria-valuetext", `${fmtTime(t)}${segs[ci]?.title ? `, chapter ${ci + 1} of ${segs.length}` : ""}`);
  }
  if (o.onSeek) {
    // Map x to time segment by segment, so the gaps between segments don't skew it.
    /** @param {PointerEvent} e */
    const timeAt = (e) => {
      for (let i = 0; i < items.length; i++) {
        const r = items[i].getBoundingClientRect();
        if (e.clientX <= r.right + 1 || i === items.length - 1) {
          const f = Math.max(0, Math.min(1, (e.clientX - r.left) / Math.max(1, r.width)));
          return segs[i].start + f * (segs[i].end - segs[i].start);
        }
      }
      return 0;
    };
    let drag = false;
    el.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      drag = true; el.setPointerCapture(e.pointerId); el.classList.add("is-drag");
      o.onSeek?.(timeAt(e));
    });
    el.addEventListener("pointermove", (e) => {
      const t = timeAt(e);
      const ci = chapterIndexAt({ chapters: segs, cues: [] }, t);
      tip.textContent = `${fmtTime(t)}${segs[ci]?.title ? ` · ${segs[ci].title}` : ""}`;
      tip.hidden = false;
      const r = el.getBoundingClientRect();
      tip.style.left = `${Math.max(0, Math.min(r.width, e.clientX - r.left))}px`;
      if (drag) o.onSeek?.(t);
    });
    el.addEventListener("pointerleave", () => { if (!drag) tip.hidden = true; });
    const end = () => { if (!drag) return; drag = false; el.classList.remove("is-drag"); tip.hidden = true; o.onScrubEnd?.(); };
    el.addEventListener("pointerup", end);
    el.addEventListener("pointercancel", end);
  }
  update(0);
  return { el, update };
}

/**
 * Chapter progress bar wired to the session's core.
 * @param {PackageSession} s @param {Function[]} cleanup @param {{cls?:string, onScrubEnd?:() => void}} [o]
 */
export function coreBar(s, cleanup, o = {}) {
  const wrap = h("div", { class: "segbar-host" });
  let bar = /** @type {ReturnType<typeof segBar>|null} */ (null);
  function build() {
    const c = s.core;
    if (!c) { wrap.replaceChildren(); return; }
    bar = segBar(c.chapters, c.duration, { cls: o.cls, onSeek: (t) => s.core?.seek(t), onScrubEnd: o.onScrubEnd });
    wrap.replaceChildren(bar.el);
    bar.update(c.t);
  }
  build();
  cleanup.push(s.on("loaded", build));
  cleanup.push(s.bind({ tick: () => { if (bar && s.core) bar.update(s.core.t); } }));
  return wrap;
}

/** Round play/pause button. @param {PackageSession} s @param {Function[]} cleanup @param {string} [cls] */
export function playButton(s, cleanup, cls = "") {
  const b = h("button", { class: "ib ib--play " + cls, type: "button", onclick: () => s.toggle() });
  const sync = () => {
    const p = !!s.core?.playing;
    b.innerHTML = p ? icon("pause", 15, 2.8) : icon("play", 13);
    b.setAttribute("aria-label", p ? "Pause" : "Play");
    b.title = p ? "Pause (Space)" : "Play (Space)";
  };
  sync();
  cleanup.push(s.bind({ state: sync }), s.on("loaded", sync));
  return b;
}

/** Previous / next cue buttons. @param {PackageSession} s @param {number} [size] */
export function stepButtons(s, size = 16) {
  return [
    h("button", { class: "ib", type: "button", "aria-label": "Previous cue", title: "Previous cue (,)", html: icon("prev", size), onclick: () => s.core?.stepCue(-1) }),
    h("button", { class: "ib", type: "button", "aria-label": "Next cue", title: "Next cue (.)", html: icon("next", size), onclick: () => s.core?.stepCue(1) }),
  ];
}

/**
 * "2:38 / 9:42" readout. `precise` shows hundredths ("2:38.20").
 * @param {PackageSession} s @param {Function[]} cleanup @param {{precise?:boolean}} [o]
 */
export function timeReadout(s, cleanup, o = {}) {
  const cur = h("span", { class: "time__cur" });
  const tot = h("span", { class: "time__tot" });
  const el = h("span", { class: "time" + (o.precise ? " time--precise" : "") }, cur, tot);
  let lastTxt = "";
  const sync = () => {
    const c = s.core;
    const t = c ? c.t : 0;
    const txt = o.precise ? fmtPrecise(t) : fmtTime(t);
    if (txt !== lastTxt) { cur.textContent = txt; lastTxt = txt; }
    tot.textContent = ` / ${fmtTime(c ? c.duration : 0)}`;
  };
  sync();
  cleanup.push(s.bind({ tick: sync }), s.on("loaded", sync));
  return el;
}

/** m:ss.cc @param {number} t */
export function fmtPrecise(t) {
  t = Math.max(0, t);
  const m = Math.floor(t / 60), s = t - m * 60;
  return `${m}:${s.toFixed(2).padStart(5, "0")}`;
}

/** Speed button: click cycles 1× -> 1.25× ... -> 0.5×. @param {PackageSession} s @param {Function[]} cleanup */
export function speedButton(s, cleanup) {
  const b = h("button", { class: "btn btn--ghost btn--speed", type: "button", title: "Playback speed",
    onclick: () => {
      const c = s.core; if (!c) return;
      const i = RATES.indexOf(c.rate);
      c.setRate(RATES[(i + 1) % RATES.length]);
    } });
  const sync = () => { b.textContent = `${s.core ? s.core.rate : 1}×`; };
  sync();
  cleanup.push(s.bind({ state: sync }), s.on("loaded", sync));
  return b;
}

/** Volume: click mutes, hover shows a slider. @param {PackageSession} s @param {Function[]} cleanup @param {number} [size] */
export function volumeControl(s, cleanup, size = 17) {
  const btn = h("button", { class: "ib", type: "button", onclick: () => { if (s.core?.clock.audio) s.core.toggleMute(); } });
  const range = /** @type {HTMLInputElement} */ (h("input", { class: "vol__range", type: "range", min: "0", max: "1", step: "0.05", "aria-label": "Volume",
    oninput: () => s.core?.setVolume(Number(range.value)) }));
  const el = h("div", { class: "vol" }, btn, h("div", { class: "vol__pop" }, range));
  const sync = () => {
    const c = s.core;
    const none = !c || c.clock.audioState === "none" || c.clock.audioState === "error";
    const muted = !c || c.muted || none;
    btn.innerHTML = icon(muted ? "muted" : "volume", size, 1.8);
    const label = none ? (c && c.clock.audioState === "error" ? "Narration failed to load" : "No narration") : muted ? "Unmute (M)" : "Mute (M)";
    btn.setAttribute("aria-label", label);
    btn.title = label;
    range.disabled = none;
    range.value = String(c ? (c.muted ? 0 : c.volume) : 0);
  };
  sync();
  cleanup.push(s.bind({ state: sync, audio: sync }), s.on("loaded", sync));
  return el;
}
