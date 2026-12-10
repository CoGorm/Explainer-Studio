// Click-to-revise (Studio): a layer over the stage that shows notes pinned to
// a point on the frame, and in pin mode turns a click on the paused frame into
// a note at that time and position. "Save and fix chapter" also queues a
// chapter-scoped revise job (CONTRACT section 9) that uses the chapter's open
// notes, so only that chapter is redone.
//
// Positions are in logical stage pixels (1280 x 720, scene runtime v1). The
// stage slot is 16:9, so the stage fills it and the mapping is a plain scale.

import { h } from "../dom.js";
import { fmtTime } from "../timeline.js";
import { toast } from "./overlay.js";

/** @typedef {import("../session.js").PackageSession} PackageSession */
/** @typedef {import("../api.js").Note} Note */

export const STAGE_W = 1280;
export const STAGE_H = 720;

/**
 * Map a pointer position to stage pixels, or null outside the stage.
 * @param {number} clientX @param {number} clientY @param {{left:number, top:number, width:number, height:number}} rect
 * @returns {{x:number, y:number}|null}
 */
export function toStage(clientX, clientY, rect) {
  if (!rect.width || !rect.height) return null;
  // Letterbox like the runtime's mount() in case the slot is not exactly 16:9.
  const scale = Math.min(rect.width / STAGE_W, rect.height / STAGE_H);
  const ox = (rect.width - STAGE_W * scale) / 2, oy = (rect.height - STAGE_H * scale) / 2;
  const x = (clientX - rect.left - ox) / scale, y = (clientY - rect.top - oy) / scale;
  if (x < 0 || y < 0 || x > STAGE_W || y > STAGE_H) return null;
  return { x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10 };
}

/**
 * @param {PackageSession} s @param {Function[]} cleanup
 * @param {{onFix:(chapter:string) => Promise<void>|void, onModeChange?:(on:boolean) => void}} o
 * @returns {{el:HTMLElement, toggle:(on?:boolean) => void, readonly active:boolean}}
 */
export function pinLayer(s, cleanup, o) {
  let active = false;
  /** @type {{t:number, x:number, y:number}|null} */ let draft = null;
  const markers = h("div", { class: "pins__marks" });
  const el = h("div", { class: "pins", "aria-label": "Notes pinned to this frame" }, markers);

  /** @param {number} x @param {number} y */
  const place = (x, y) => `left:${(x / STAGE_W) * 100}%;top:${(y / STAGE_H) * 100}%`;

  // ---- Markers for notes near the playhead ----
  let lastKey = "";
  function renderMarkers() {
    const c = s.core;
    const cue = c && c.cueIndex >= 0 ? c.cues[c.cueIndex]?.id : null;
    const t = c ? c.t : 0;
    const shown = s.notes.filter((n) => !n.resolved && n.x != null && n.y != null && (Math.abs(n.t - t) < 0.75 || (cue && n.cue === cue)));
    const key = shown.map((n) => n.id + n.text).join("|") + (draft ? `|d${draft.x},${draft.y}` : "");
    if (key === lastKey) return;
    lastKey = key;
    const kids = shown.map((n, i) => h("button", {
      class: "pin", type: "button", style: place(/** @type {number} */ (n.x), /** @type {number} */ (n.y)),
      title: `${fmtTime(n.t)} · ${n.text}`, "aria-label": `Note at ${fmtTime(n.t)}: ${n.text}`,
      onclick: (/** @type {Event} */ e) => { e.stopPropagation(); s.core?.pause(); s.core?.seek(n.t); },
    }, h("span", {}, String(i + 1))));
    if (draft) kids.push(h("span", { class: "pin pin--draft", style: place(draft.x, draft.y) }));
    markers.replaceChildren(...kids);
  }

  // ---- Pin mode ----
  /** @param {boolean} [on] */
  function toggle(on) {
    const want = on ?? !active;
    if (want === active) return;
    active = want;
    el.classList.toggle("is-pinning", active);
    if (active) { s.core?.pause(); toast("Click the frame where something should change. Esc to stop."); }
    else closeForm();
    o.onModeChange?.(active);
  }

  /** @param {MouseEvent} e */
  function onClick(e) {
    if (!active || e.target !== el) return;
    const c = s.core;
    if (!c) return;
    const pos = toStage(e.clientX, e.clientY, el.getBoundingClientRect());
    if (!pos) return;
    c.pause();
    openForm({ t: c.t, ...pos });
  }
  el.addEventListener("click", onClick);

  // ---- Note form (anchored at the click) ----
  /** @type {HTMLElement|null} */ let form = null;
  function closeForm() { form?.remove(); form = null; draft = null; lastKey = ""; renderMarkers(); }

  /** @param {{t:number, x:number, y:number}} d */
  function openForm(d) {
    closeForm();
    draft = d;
    const input = /** @type {HTMLTextAreaElement} */ (h("textarea", { class: "f", rows: "3", placeholder: "What should change here? e.g. label this arrow", "aria-label": "Note" }));
    const chapterTitle = () => {
      const c = s.core;
      const ch = c?.chapters.find((x) => d.t >= x.start && d.t < x.end) || c?.chapters[c.chapters.length - 1];
      return ch ? ch.title : "";
    };
    /** @param {boolean} fix */
    const submit = async (fix) => {
      const text = input.value.trim();
      if (!text) { input.focus(); return; }
      let n;
      try { n = await s.addNote(d.t, text, { x: d.x, y: d.y }); } catch (err) { toast(`Could not add the note: ${/** @type {Error} */ (err).message}`, { error: true }); return; }
      closeForm();
      if (fix && n && n.chapter) { toggle(false); await o.onFix(n.chapter); } else toast("Note pinned");
    };
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); submit(e.ctrlKey || e.metaKey); }
      if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closeForm(); }
    });
    form = h("form", { class: "pinform", role: "dialog", "aria-label": "Pin a note",
      onsubmit: (/** @type {Event} */ e) => { e.preventDefault(); submit(false); },
      onclick: (/** @type {Event} */ e) => e.stopPropagation() },
      h("p", { class: "lab pinform__where" }, [fmtTime(d.t), chapterTitle()].filter(Boolean).join(" · ")),
      input,
      h("div", { class: "pinform__acts" },
        h("button", { class: "btn btn--sm", type: "button", onclick: () => closeForm() }, "Cancel"),
        h("button", { class: "btn btn--sm", type: "submit", title: "Save the note (Enter)" }, "Save note"),
        h("button", { class: "btn btn--sm p", type: "button", title: "Save and ask Claude to redo this chapter with its open notes (Ctrl+Enter)",
          onclick: () => submit(true) }, "Save and fix chapter")));
    // Open beside the click, flipped to stay inside the stage.
    const left = d.x / STAGE_W, top = d.y / STAGE_H;
    form.style.cssText = `${left < 0.55 ? `left:calc(${left * 100}% + 14px)` : `right:calc(${(1 - left) * 100}% + 14px)`};`
      + `${top < 0.5 ? `top:calc(${top * 100}% - 10px)` : `bottom:calc(${(1 - top) * 100}% - 10px)`}`;
    el.append(form);
    renderMarkers();
    input.focus();
  }

  /** @param {KeyboardEvent} e */
  const onKey = (e) => { if (e.key === "Escape" && active && !form) { e.preventDefault(); toggle(false); } };
  document.addEventListener("keydown", onKey);
  cleanup.push(
    () => document.removeEventListener("keydown", onKey),
    s.on("notes", () => { lastKey = ""; renderMarkers(); }),
    s.on("loaded", renderMarkers),
    s.bind({ tick: renderMarkers, cue: renderMarkers }),
  );
  renderMarkers();
  return { el, toggle, get active() { return active; } };
}
