// Notes: review feedback pinned to a time. A list (click to seek, resolve,
// delete) and an "Add a note at <time>" box. Used by Workspace and Studio.

import { h, icon } from "../dom.js";
import { fmtTime } from "../timeline.js";
import { toast } from "./overlay.js";

/** @typedef {import("../session.js").PackageSession} PackageSession */
/** @typedef {import("../api.js").Note} Note */

/**
 * One note row.
 * @param {PackageSession} s @param {Note} n @param {{compact?:boolean}} [o]
 */
export function noteItem(s, n, o = {}) {
  const resolve = h("button", { class: "ib ib--xs note__resolve", type: "button",
    title: n.resolved ? "Mark as open" : "Resolve", "aria-label": n.resolved ? "Mark as open" : "Resolve", html: icon("check", 14, 2.2),
    onclick: (/** @type {Event} */ e) => { e.stopPropagation(); s.patchNote(n.id, { resolved: !n.resolved }).catch((err) => toast(err.message, { error: true })); } });
  const del = h("button", { class: "ib ib--xs note__del", type: "button", title: "Delete note", "aria-label": "Delete note", html: icon("trash", 13, 1.8),
    onclick: (/** @type {Event} */ e) => { e.stopPropagation(); s.deleteNote(n.id).catch((err) => toast(err.message, { error: true })); } });
  const where = [fmtTime(n.t), s.chapterTitle(n.chapter)].filter(Boolean).join(" · ");
  return h("div", { class: "note" + (n.resolved ? " is-resolved" : "") + (o.compact ? " note--compact" : ""), "data-note": n.id, tabindex: "0", role: "button",
    title: `Go to ${fmtTime(n.t)}`,
    onclick: () => s.core?.seek(n.t),
    onkeydown: (/** @type {KeyboardEvent} */ e) => { if (e.key === "Enter" && e.target === e.currentTarget) s.core?.seek(n.t); } },
    o.compact
      ? h("div", { class: "note__body" }, h("span", { class: "note__dot" }), h("span", { class: "note__text" }, n.text),
        h("span", { class: "note__when" }, ` · ${fmtTime(n.t)}`))
      : h("div", { class: "note__body" },
        h("div", { class: "note__text" }, n.text),
        h("div", { class: "note__meta" }, h("span", { class: "note__dot" }), where)),
    h("div", { class: "note__acts" }, resolve, del));
}

/**
 * Notes panel: list plus the add box.
 * @param {PackageSession} s @param {Function[]} cleanup
 * @param {{footer?:HTMLElement}} [o]
 * @returns {{el:HTMLElement, focus:() => void}}
 */
export function notesPanel(s, cleanup, o = {}) {
  const list = h("div", { class: "notes__list" });
  const label = h("label", { class: "lab notes__label", for: "note-input" });
  const input = /** @type {HTMLTextAreaElement} */ (h("textarea", { id: "note-input", class: "f notes__input", rows: "3", placeholder: "What should change here?" }));
  const add = h("button", { class: "btn", type: "button", onclick: () => submit() }, "Add note");
  let showResolved = false;
  const toggleResolved = h("button", { class: "linkbtn notes__toggle", type: "button", onclick: () => { showResolved = !showResolved; renderList(); } });
  /** Time the note will be pinned to: frozen while the box has focus or text. */
  let pinned = /** @type {number|null} */ (null);

  input.addEventListener("focus", () => { if (pinned == null) pinned = s.core ? s.core.t : 0; renderLabel(); });
  input.addEventListener("blur", () => { if (!input.value.trim()) { pinned = null; renderLabel(); } });
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); submit(); }
    if (e.key === "Escape") { e.preventDefault(); input.value = ""; pinned = null; input.blur(); }
  });

  async function submit() {
    const text = input.value.trim();
    if (!text) { input.focus(); return; }
    const t = pinned ?? (s.core ? s.core.t : 0);
    try {
      await s.addNote(t, text);
      input.value = ""; pinned = null; renderLabel();
      input.blur();
    } catch (err) { toast(`Could not add the note: ${/** @type {Error} */ (err).message}`, { error: true }); }
  }

  let lastLabel = "";
  function renderLabel() {
    const t = pinned ?? (s.core ? s.core.t : 0);
    const txt = `Add a note at ${fmtTime(t)}`;
    if (txt !== lastLabel) { label.textContent = txt; lastLabel = txt; }
  }
  function renderList() {
    const open = s.notes.filter((n) => !n.resolved);
    const done = s.notes.filter((n) => n.resolved);
    const shown = showResolved ? s.notes : open;
    list.replaceChildren(...(shown.length ? shown.map((n) => noteItem(s, n)) : [h("p", { class: "muted notes__empty" }, open.length || !done.length ? "No notes yet. Pause where something should change and add one." : "All notes are resolved.")]));
    toggleResolved.hidden = !done.length;
    toggleResolved.textContent = showResolved ? "Hide resolved" : `Show ${done.length} resolved`;
  }

  renderLabel(); renderList();
  cleanup.push(s.on("notes", renderList), s.on("loaded", renderList), s.bind({ tick: renderLabel }));
  const el = h("div", { class: "notes" }, list, toggleResolved, label, input, h("div", { class: "notes__actions" }, add), o.footer || null);
  return { el, focus: () => { pinned = s.core ? s.core.t : 0; input.focus(); renderLabel(); } };
}
