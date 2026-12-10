// End-of-chapter checkpoint card, shown over the stage when PlayerCore opens a
// checkpoint (explainer.json chapters[].checkpoint, CONTRACT section 2).
//
// quiz: a multiple-choice question over a scrim; picking a choice reveals the
//       answer and the explanation, then Continue plays on.
// try:  a slim bar at the top; the stage takes pointer input (the chapter's
//       tryIt). When the scene reports the task done, the bar says so.
// Skip / Continue / Space all play on from the chapter's end.

import { h } from "../dom.js";

/** @typedef {import("../session.js").PackageSession} PackageSession */

/**
 * @param {PackageSession} s
 * @returns {{el: HTMLElement, sync: () => void, key: (e: KeyboardEvent) => boolean}}
 */
export function checkpointCard(s) {
  const el = h("div", { class: "cp", hidden: true });
  /** Key of the checkpoint being shown, so a re-sync keeps the viewer's pick. */
  let shownKey = "";
  /** @type {number|null} */ let picked = null;
  let hintOpen = false;

  const cont = () => s.core?.continueCheckpoint();

  /** @param {number} i */
  function pick(i) {
    const cp = s.core?.checkpoint;
    if (!cp || cp.def.kind !== "quiz" || picked != null || i < 0 || i >= (cp.def.choices || []).length) return false;
    picked = i;
    render();
    return true;
  }

  function render() {
    const cp = s.core?.checkpoint;
    s.stageEl.classList.toggle("is-checkpoint", !!cp);
    s.stageEl.classList.toggle("is-trying", !!cp && cp.def.kind === "try");
    if (!cp) { el.hidden = true; el.replaceChildren(); shownKey = ""; return; }
    const d = cp.def;
    const key = `${cp.chapter}@${cp.at}`;
    if (key !== shownKey) { shownKey = key; picked = null; hintOpen = false; }
    el.hidden = false;
    el.className = d.kind === "try" ? "cp cp--try" : "cp cp--quiz";
    const head = h("p", { class: "lab cp__lab" }, d.kind === "try" ? "Try it" : "Quick check", h("span", { class: "cp__ch" }, ` · ${cp.title}`));

    if (d.kind === "try") {
      const done = cp.done;
      el.replaceChildren(h("div", { class: "cp__bar", role: "dialog", "aria-label": "Try it" },
        h("div", { class: "cp__text" }, head,
          h("p", { class: "cp__prompt" }, done ? "Nice, you got it." : d.prompt),
          done && d.explain ? h("p", { class: "cp__explain" }, d.explain) : null,
          !done && hintOpen && d.hint ? h("p", { class: "cp__explain" }, d.hint) : null),
        h("div", { class: "cp__actions" },
          !done && d.hint && !hintOpen ? h("button", { class: "btn", type: "button", onclick: () => { hintOpen = true; render(); } }, "Hint") : null,
          h("button", { class: "btn" + (done ? " p" : ""), type: "button", onclick: cont }, done ? "Continue" : "Skip"))));
      return;
    }

    const choices = Array.isArray(d.choices) ? d.choices : [];
    const answered = picked != null;
    const right = answered && picked === d.answer;
    el.replaceChildren(h("div", { class: "cp__card", role: "dialog", "aria-label": "Quick check" },
      head,
      h("p", { class: "cp__prompt ser" }, d.prompt),
      h("ol", { class: "cp__choices" }, ...choices.map((/** @type {string} */ c, /** @type {number} */ i) => {
        let cls = "cp__choice";
        if (answered && i === d.answer) cls += " is-right";
        else if (answered && i === picked) cls += " is-wrong";
        return h("li", {}, h("button", { class: cls, type: "button", disabled: answered, onclick: () => pick(i) },
          h("span", { class: "cp__n" }, String(i + 1)), h("span", {}, c)));
      })),
      answered ? h("p", { class: "cp__verdict" },
        h("strong", { class: right ? "is-right" : "is-wrong" }, right ? "Right." : "Not quite."),
        d.explain ? ` ${d.explain}` : null) : null,
      h("div", { class: "cp__actions" },
        h("button", { class: "btn" + (answered ? " p" : ""), type: "button", onclick: cont }, answered ? "Continue" : "Skip"))));
    if (answered) /** @type {HTMLElement|null} */ (el.querySelector(".cp__actions .btn"))?.focus();
  }

  /**
   * Keys while a checkpoint is open: 1-9 pick a choice, Enter continues once answered or done.
   * @param {KeyboardEvent} e @returns {boolean} handled
   */
  function key(e) {
    const cp = s.core?.checkpoint;
    if (!cp) return false;
    if (/^[1-9]$/.test(e.key) && cp.def.kind === "quiz") { pick(Number(e.key) - 1); return true; }
    if (e.key === "Enter" && (picked != null || cp.done)) { cont(); return true; }
    return false;
  }

  return { el, sync: render, key };
}
