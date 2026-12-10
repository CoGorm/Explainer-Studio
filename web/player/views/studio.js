// Studio: full editing. Outline (chapters and cues) | stage preview with
// "Loop this cue" | cue inspector (narration, say, timing, visual note, redo
// voice / visual, notes, revise with notes) and a bottom timeline with
// Chapters / Cues / Voice / Notes lanes. Edits go to a draft of
// explainer.json kept on the session (it survives mode switches) and are saved
// with PUT /api/p/<slug>/manifest.

import { h, icon, plural } from "../dom.js";
import { store } from "../store.js";
import { saveManifest, validatePackage, createJob, fetchVoices, ApiError } from "../api.js";
import { go, pkgHash, replaceHash } from "../router.js";
import { fmtTime } from "../timeline.js";
import { buildShell } from "../ui/shell.js";
import { playButton, stepButtons, timeReadout, fmtPrecise } from "../ui/transport.js";
import { noteItem } from "../ui/notes.js";
import { runningCard, queuedCard } from "../ui/jobs.js";
import { bindKeys } from "../ui/keys.js";
import { askText, toast, openDrawer } from "../ui/overlay.js";

/** @typedef {import("../session.js").PackageSession} PackageSession */

const clone = (/** @type {any} */ x) => JSON.parse(JSON.stringify(x));

/**
 * @param {HTMLElement} root @param {PackageSession} s @param {{prevMode:string}} _ctx
 * @returns {() => void}
 */
export function mountStudio(root, s, _ctx) {
  /** @type {Function[]} */ const cleanup = [];
  let entry = store.entry(s.slug);

  // ---- Header ----
  const unsaved = h("span", { class: "hdr__unsaved" });
  const saveBtn = h("button", { class: "btn btn--sm", type: "button", title: "Save explainer.json (Ctrl+S)", onclick: () => save() }, "Save");
  const pubBtn = h("button", { class: "btn btn--sm", type: "button", title: "Validate and copy into the library", onclick: () => publish() }, "Publish");
  const shell = buildShell({
    crumbs: [],
    right: [unsaved, h("div", { class: "hdr__acts" }, saveBtn, pubBtn)],
    mode: "s", slug: s.slug,
  });
  cleanup.push(shell.destroy);
  const studioCrumbs = () => [...(entry?.folder || "").split("/").filter(Boolean).map((p) => ({ label: p })), { label: s.manifest?.title || s.slug, strong: true }];
  shell.setCrumbs(studioCrumbs());
  cleanup.push(store.on("library", () => {
    const e = store.entry(s.slug);
    if (e && (!entry || e.folder !== entry.folder)) { entry = e; shell.setCrumbs(studioCrumbs()); }
  }));

  // ---- Legacy / fatal ----
  if (s.loaded && s.legacy) return legacyNotice();

  // ---- State ----
  /** @type {string|null} */ let sel = null;
  let loop = false;
  /** @type {any[]|null} */ let saveIssues = null;
  /** @type {any} */ let report = null;
  let stale = false;
  let zoom = 1;
  /** @type {Set<string>} */ const expanded = new Set();

  const doc = () => s.draft || s.manifest || { chapters: [] };
  /** @param {(m:any) => void} fn */
  function edit(fn) {
    if (!s.draft) { s.draft = clone(s.manifest); /** @type {any} */ (s).draftBase = JSON.stringify(s.manifest); }
    fn(s.draft);
    syncDirty();
  }
  /** @param {string|null} id */
  function findCue(id) {
    for (const ch of doc().chapters || []) for (const q of ch.cues || []) if (q.id === id) return { ch, q };
    return null;
  }
  /** @param {string|null} id */
  const tlCue = (id) => s.core?.cues.find((c) => c.id === id) || null;

  // ---- Outline ----
  const outlineList = h("div", { class: "outline" });
  const outline = h("aside", { class: "side side--outline", "aria-label": "Outline" },
    h("div", { class: "side__head" }, h("p", { class: "lab" }, "Outline"),
      h("button", { class: "btn btn--xs", type: "button", onclick: () => addChapter() }, "Add chapter")),
    outlineList);

  function renderOutline() {
    const m = doc();
    const selHit = findCue(sel);
    const rows = [];
    (m.chapters || []).forEach((/** @type {any} */ ch, i) => {
      const isSelCh = selHit && selHit.ch.id === ch.id;
      const open = isSelCh || expanded.has(ch.id);
      const openNotes = s.openNotes(ch.id).length;
      rows.push(h("button", { class: "ch" + (isSelCh ? " is-sel" : ""), type: "button", "data-chapter": ch.id,
        onclick: () => {
          if (open && !isSelCh) { expanded.delete(ch.id); renderOutline(); return; }
          expanded.add(ch.id);
          const first = ch.cues?.[0];
          if (first) select(first.id, true); else renderOutline();
        } },
        h("span", { class: "ch__n" }, String(i + 1)), h("span", { class: "ch__title" }, ch.title || ch.id),
        open ? h("span", { class: "ch__count" }, plural((ch.cues || []).length, "cue")) : openNotes ? h("span", { class: "dot dot--live" }) : null));
      if (!open) return;
      for (const q of ch.cues || []) {
        const hasNote = s.notes.some((n) => !n.resolved && n.cue === q.id);
        rows.push(h("button", { class: "cue" + (q.id === sel ? " is-sel" : ""), type: "button", "data-cue": q.id, title: q.text,
          onclick: () => select(q.id, true) },
          h("span", { class: "cue__id" }, q.id), h("span", { class: "cue__text" }, q.text || "(empty)"),
          hasNote ? h("span", { class: "dot dot--live" }) : null));
      }
      rows.push(h("button", { class: "cue cue--add", type: "button", onclick: () => addCue(ch.id) },
        h("span", { class: "cue__id", html: icon("plus", 12) }), h("span", { class: "cue__text" }, "Add cue")));
    });
    if (!(m.chapters || []).length) rows.push(h("p", { class: "muted side__empty" }, "No chapters yet."));
    outlineList.replaceChildren(...rows);
    outlineList.querySelector(".cue.is-sel")?.scrollIntoView({ block: "nearest" });
  }

  /** @param {string} base @param {Set<string>} used */
  const uniqueId = (base, used) => { let n = 1; while (used.has(`${base}-${n}`)) n++; return `${base}-${n}`; };
  const allCueIds = () => new Set((doc().chapters || []).flatMap((/** @type {any} */ c) => (c.cues || []).map((/** @type {any} */ q) => q.id)));

  async function addChapter() {
    const title = await askText({ title: "Add chapter", label: "Title", placeholder: "e.g. Why it matters", ok: "Add" });
    if (!title) return;
    let id = title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 24) || "chapter";
    const ids = new Set((doc().chapters || []).map((/** @type {any} */ c) => c.id));
    if (ids.has(id)) id = uniqueId(id, ids);
    const cueId = uniqueId(id, allCueIds());
    edit((m) => { m.chapters = m.chapters || []; m.chapters.push({ id, title, goal: "", cues: [{ id: cueId, text: "", visual: "" }] }); });
    expanded.add(id);
    select(cueId, false);
  }
  /** @param {string} chId */
  function addCue(chId) {
    const used = allCueIds();
    const id = uniqueId(chId, used);
    edit((m) => {
      const ch = m.chapters.find((/** @type {any} */ c) => c.id === chId);
      if (!ch) return;
      ch.cues = ch.cues || [];
      const at = ch.cues.findIndex((/** @type {any} */ q) => q.id === sel);
      ch.cues.splice(at >= 0 ? at + 1 : ch.cues.length, 0, { id, text: "", visual: "" });
    });
    select(id, false);
    /** @type {HTMLElement|null} */ (inspector.querySelector("textarea"))?.focus();
  }

  // ---- Centre: stage + transport ----
  const stageSlot = h("div", { class: "stage-slot st-stage" });
  const loopBox = /** @type {HTMLInputElement} */ (h("input", { type: "checkbox", onchange: () => { loop = loopBox.checked; } }));
  const transport = h("div", { class: "transport transport--studio" },
    playButton(s, cleanup, "ib--play-sm"), ...stepButtons(s, 15), timeReadout(s, cleanup, { precise: true }),
    h("label", { class: "loop" }, loopBox, "Loop this cue"));
  const centre = h("main", { class: "st-main" }, stageSlot, transport);

  // ---- Inspector ----
  const inspector = h("aside", { class: "inspector", "aria-label": "Inspector" });
  const checks = h("button", { class: "checks", type: "button", title: "Validation (xp validate)", onclick: () => showReport() });
  const jobsBox = h("div", { class: "st-jobs" });

  /** @param {string} label @param {HTMLElement} field */
  const fl = (label, field) => h("label", { class: "fl" }, label, field);

  /** Engines and voices from GET /api/voices, loaded once. @type {any} */
  let voiceList = null;
  /** @param {any} v the manifest's voice */
  function voicePicker(v) {
    const engine = v.engine || "kokoro", voice = v.voice || "af_heart";
    const pick = /** @type {HTMLSelectElement} */ (h("select", { class: "f", "data-field": "voice",
      title: "Narration voice for the whole explainer. Save, then Redo voice. Compare voices with: xp tts bakeoff" }));
    const fill = () => {
      const groups = (voiceList?.engines || []).map((/** @type {any} */ e) => {
        const names = e.voices.includes(e.defaultVoice) ? e.voices : [e.defaultVoice, ...e.voices];
        return h("optgroup", { label: e.engine }, ...names.map((/** @type {string} */ n) =>
          h("option", { value: `${e.engine}\u0000${n}` }, `${n} · ${e.engine}` + (n === e.defaultVoice ? " (default)" : ""))));
      });
      const cur = `${engine}\u0000${voice}`;
      const known = groups.some((g) => [...g.children].some((o) => /** @type {HTMLOptionElement} */ (o).value === cur));
      if (!known) groups.unshift(h("option", { value: cur }, `${voice} · ${engine}`));
      pick.replaceChildren(...groups);
      pick.value = cur;
    };
    fill();
    if (!voiceList) fetchVoices().then((r) => { voiceList = r; fill(); }).catch(() => {});
    pick.addEventListener("change", () => {
      const [e, n] = pick.value.split("\u0000");
      edit((d) => { d.voice = { engine: e, voice: n, pace: (d.voice && d.voice.pace) || 1 }; });
    });
    return pick;
  }

  function renderInspector() {
    const hit = findCue(sel);
    const kids = [];
    kids.push(h("div", { class: "insp__head" }, h("p", { class: "lab" }, hit ? `Cue ${hit.q.id}` : "No cue selected"), checks));
    if (/** @type {any} */ (s).draftBase && s.draft && /** @type {any} */ (s).draftBase !== JSON.stringify(s.manifest)) {
      kids.push(h("div", { class: "issues" }, h("p", {}, "The package changed on disk while you were editing."),
        h("button", { class: "btn btn--sm", type: "button", onclick: () => { s.draft = null; /** @type {any} */ (s).draftBase = null; syncDirty(); renderAll(); } }, "Discard my changes")));
    }
    if (saveIssues) {
      kids.push(h("div", { class: "issues", role: "alert" }, h("p", { class: "issues__title" }, "Not saved: fix these first"),
        h("ul", {}, ...saveIssues.map((i) => h("li", {}, issueText(i))))));
    }
    if (stale) kids.push(h("p", { class: "hint" }, "Saved. The voice is out of date: Redo voice to rebuild the timing and audio."));
    kids.push(jobsBox);
    if (hit) {
      const q = hit.q;
      const tq = tlCue(q.id);
      const text = /** @type {HTMLTextAreaElement} */ (h("textarea", { class: "f", rows: "4", "data-field": "text" }));
      text.value = q.text || "";
      text.addEventListener("input", () => { edit(() => { const c = findCue(sel); if (c) c.q.text = text.value; }); renderOutlineSoon(); });
      const say = /** @type {HTMLTextAreaElement} */ (h("textarea", { class: "f", rows: "2", placeholder: "Same as narration", "data-field": "say" }));
      say.value = q.say || "";
      say.addEventListener("input", () => edit(() => { const c = findCue(sel); if (!c) return; if (say.value.trim()) c.q.say = say.value; else delete c.q.say; }));
      const visual = /** @type {HTMLTextAreaElement} */ (h("textarea", { class: "f", rows: "2", placeholder: "Note to the animator", "data-field": "visual" }));
      visual.value = q.visual || "";
      visual.addEventListener("input", () => edit(() => { const c = findCue(sel); if (!c) return; if (visual.value) c.q.visual = visual.value; else delete c.q.visual; }));
      /** @param {"gapAfter"|"minDur"} key @param {string} ph */
      const num = (key, ph) => {
        const inp = /** @type {HTMLInputElement} */ (h("input", { class: "f", type: "number", min: "0", step: "0.05", placeholder: ph, "data-field": key }));
        inp.value = q[key] != null ? String(q[key]) : "";
        inp.addEventListener("input", () => edit(() => {
          const c = findCue(sel); if (!c) return;
          const v = inp.value.trim();
          if (v === "" || !isFinite(Number(v))) delete c.q[key]; else c.q[key] = Number(v);
        }));
        return inp;
      };
      const ro = (/** @type {string} */ v, /** @type {string} */ title) => h("input", { class: "f f--ro", value: v, readonly: true, title });
      const v = doc().voice || {};
      kids.push(
        fl("Narration", text),
        fl("Say (spoken text, optional)", say),
        h("div", { class: "grid2" },
          fl("Start", ro(tq ? fmtPrecise(tq.start) : "not built", "From timeline.json")),
          fl("Speech", ro(tq ? `${(tq.speechEnd - tq.start).toFixed(1)} s` : "not built", "Length of the spoken audio"))),
        h("div", { class: "grid2" }, fl("Gap after (s)", num("gapAfter", "0.35")), fl("Min duration (s)", num("minDur", "auto"))),
        fl("Voice (whole explainer)", voicePicker(v)),
        fl("Visual", visual),
      );
      const redoBox = h("div", { class: "redo", hidden: true });
      const redoInput = /** @type {HTMLTextAreaElement} */ (h("textarea", { class: "f", rows: "2", placeholder: "What should change in this visual?" }));
      redoBox.append(redoInput, h("div", { class: "redo__acts" },
        h("button", { class: "btn btn--sm", type: "button", onclick: () => { redoBox.hidden = true; } }, "Cancel"),
        h("button", { class: "btn btn--sm p", type: "button", onclick: () => redoVisual(hit.ch.id, q.id, redoInput.value.trim()) }, "Send to Claude")));
      kids.push(h("div", { class: "grid2 grid2--tight" },
        h("button", { class: "btn", type: "button", title: "Rebuild the narration audio (xp build)", onclick: () => redoVoice() }, "Redo voice"),
        h("button", { class: "btn", type: "button", title: "Ask Claude to redo this cue's animation",
          onclick: () => { redoBox.hidden = !redoBox.hidden; if (!redoBox.hidden) redoInput.focus(); } }, "Redo visual")), redoBox);
    }
    kids.push(h("div", { class: "insp__sep" }));
    const chId = hit ? hit.ch.id : null;
    const here = s.openNotes(chId);
    kids.push(h("div", { class: "insp__noteshead" }, h("p", { class: "lab" }, "Notes here"),
      h("button", { class: "linkbtn", type: "button", onclick: () => quickNote() }, "Add at playhead (N)")));
    if (here.length) kids.push(...here.map((n) => noteItem(s, n, { compact: true })));
    else kids.push(h("p", { class: "muted insp__nonotes" }, "No open notes in this chapter."));
    kids.push(h("button", { class: "btn p btn--tall", type: "button", disabled: !here.length || !chId,
      title: here.length ? "Ask Claude to revise this chapter using its open notes" : "Add notes first",
      onclick: () => reviseWithNotes(chId) }, "Revise chapter with notes"));
    inspector.replaceChildren(...kids);
    renderJobs();
  }
  /** @param {any} i */
  function issueText(i) {
    if (typeof i === "string") return i;
    const where = [i.path, i.chapter, i.cue].filter(Boolean).join(" · ");
    return `${where ? where + ": " : ""}${i.message || JSON.stringify(i)}${i.hint ? ` (${i.hint})` : ""}`;
  }
  let outlineTimer = 0;
  function renderOutlineSoon() { clearTimeout(outlineTimer); outlineTimer = window.setTimeout(renderOutline, 250); }
  cleanup.push(() => clearTimeout(outlineTimer));

  function renderChecks() {
    checks.replaceChildren();
    if (!report) { checks.append(h("span", { class: "dot dot--faint" }), "Checking…"); return; }
    const errs = report.errors?.length || 0, warns = report.warnings?.length || 0;
    if (report.ok && !errs) checks.append(h("span", { class: "dot dot--ok" }), warns ? `Checks pass · ${plural(warns, "warning")}` : "Checks pass");
    else checks.append(h("span", { class: "dot dot--live" }), `${plural(errs, "issue")}`);
  }
  async function revalidate() {
    report = null; renderChecks();
    try { report = await validatePackage(s.slug); } catch (e) { report = { ok: false, errors: [{ message: /** @type {Error} */ (e).message }], warnings: [] }; }
    renderChecks();
  }
  function showReport() {
    if (!report) return;
    const all = [...(report.errors || []).map((/** @type {any} */ i) => ["error", i]), ...(report.warnings || []).map((/** @type {any} */ i) => ["warning", i])];
    const body = h("div", { class: "report" }, all.length ? h("ul", {}, ...all.map(([k, i]) => h("li", { class: `report__${k}` },
      h("b", {}, k), " ", issueText(i),
      i.cue ? h("button", { class: "linkbtn", type: "button", onclick: () => select(i.cue, true) }, " show") : null))) : h("p", {}, "All checks pass."));
    openDrawer("Validation", body);
  }

  // ---- Jobs for this slug ----
  function renderJobs() {
    const jobs = store.jobsFor(s.slug);
    jobsBox.replaceChildren(...jobs.map((j, i) => (j.state === "running" ? runningCard(j) : queuedCard(j, i))));
    jobsBox.hidden = !jobs.length;
  }

  // ---- Actions ----
  /** @param {string|null} id @param {boolean} seek */
  function select(id, seek) {
    sel = id;
    const tq = tlCue(id);
    if (seek && tq && s.core) s.core.seek(tq.start);
    renderOutline(); renderInspector(); renderLanes();
  }
  function dirtyCount() {
    if (!s.draft || !s.manifest) return 0;
    const a = s.manifest, b = s.draft;
    let n = 0;
    /** @param {any} m */
    const cues = (m) => { const out = new Map(); for (const ch of m.chapters || []) for (const q of ch.cues || []) out.set(q.id, JSON.stringify([ch.id, q])); return out; };
    const ca = cues(a), cb = cues(b);
    for (const [id, v] of cb) if (ca.get(id) !== v) n++;
    for (const id of ca.keys()) if (!cb.has(id)) n++;
    /** @param {any} m */
    const chs = (m) => new Map((m.chapters || []).map((/** @type {any} */ c) => [c.id, JSON.stringify([c.title, c.goal])]));
    const ha = chs(a), hb = chs(b);
    for (const [id, v] of hb) if (ha.get(id) !== v) n++;
    for (const id of ha.keys()) if (!hb.has(id)) n++;
    const top = (/** @type {any} */ m) => JSON.stringify({ ...m, chapters: (m.chapters || []).map((/** @type {any} */ c) => c.id) });
    if (top(a) !== top(b)) n++;
    return n;
  }
  function syncDirty() {
    const n = dirtyCount();
    unsaved.textContent = n ? `${plural(n, "unsaved change")}` : "";
    saveBtn.classList.toggle("p", n > 0);
    saveBtn.toggleAttribute("disabled", n === 0);
  }

  async function save() {
    if (!s.draft || !dirtyCount()) return true;
    saveBtn.setAttribute("disabled", "");
    try {
      const draft = clone(s.draft);
      const r = await saveManifest(s.slug, draft);
      saveIssues = null;
      s.manifest = draft;
      s.draft = null; /** @type {any} */ (s).draftBase = null;
      stale = !!(r && r.stale);
      toast(stale ? "Saved. Redo voice to rebuild the audio." : "Saved");
      syncDirty(); renderAll(); revalidate();
      return true;
    } catch (e) {
      if (e instanceof ApiError && e.status === 422) {
        saveIssues = (e.body && e.body.issues) || [e.message];
      } else toast(`Could not save: ${/** @type {Error} */ (e).message}`, { error: true });
      syncDirty(); renderInspector();
      return false;
    }
  }
  /** @param {string} kind @param {any} params @param {string} msg */
  async function startJob(kind, params, msg) {
    try {
      const j = await createJob(/** @type {any} */ (kind), params);
      if (j && j.id) { store.jobs.set(j.id, j); store.dispatchEvent(new CustomEvent("jobs")); }
      toast(msg);
    } catch (e) { toast(`Could not start: ${/** @type {Error} */ (e).message}`, { error: true }); }
  }
  async function redoVoice() {
    if (!(await save())) return;
    startJob("build", { slug: s.slug, draft: false }, "Rebuilding the voice. The timeline reloads when it is done.");
  }
  /** @param {string} chapter @param {string} cue @param {string} instructions */
  async function redoVisual(chapter, cue, instructions) {
    if (!instructions) { toast("Say what should change first.", { error: true }); return; }
    if (!(await save())) return;
    startJob("revise", { slug: s.slug, chapter, cue, instructions }, `Asked Claude to redo the visual for ${cue}.`);
  }
  /** @param {string|null} chapter */
  async function reviseWithNotes(chapter) {
    if (!chapter) return;
    if (!(await save())) return;
    startJob("revise", { slug: s.slug, chapter, useNotes: true }, "Asked Claude to revise the chapter with its notes.");
  }
  async function publish() {
    if (!(await save())) return;
    startJob("publish", { slug: s.slug }, "Publishing to the library.");
  }
  async function quickNote() {
    const t = s.core ? s.core.t : 0;
    const text = await askText({ title: `Note at ${fmtTime(t)}`, placeholder: "What should change here?", ok: "Add note" });
    if (!text) return;
    try { await s.addNote(t, text); toast("Note added"); } catch (e) { toast(`Could not add the note: ${/** @type {Error} */ (e).message}`, { error: true }); }
  }

  // ---- Timeline ----
  const zoomIn = /** @type {HTMLInputElement} */ (h("input", { type: "range", min: "1", max: "8", step: "0.25", value: "1", "aria-label": "Timeline zoom",
    oninput: () => { zoom = Number(zoomIn.value); layoutZoom(); } }));
  const laneCh = h("div", { class: "lane lane--ch" });
  const laneCue = h("div", { class: "lane lane--cue" });
  const voiceCanvas = /** @type {HTMLCanvasElement} */ (h("canvas", { class: "voice" }));
  const laneVoice = h("div", { class: "lane lane--voice" }, voiceCanvas);
  const laneNotes = h("div", { class: "lane lane--notes" });
  const lanes = [laneCh, laneCue, laneVoice, laneNotes];
  const phs = lanes.map((l) => { const p = h("span", { class: "ph" }); l.append(p); return p; });
  const inner = h("div", { class: "tl-inner" }, ...lanes);
  const scroll = h("div", { class: "tl-scroll" }, inner);
  const timeline = h("section", { class: "tl", "aria-label": "Timeline" },
    h("div", { class: "tl-bar" },
      h("p", { class: "lab tl-lab" }, "Timeline"),
      h("button", { class: "ib", type: "button", "aria-label": "Add note at playhead", title: "Add note at playhead (N)", html: icon("plus", 15), onclick: () => quickNote() }),
      h("span", { class: "tl-zoomlab" }, "Zoom"), zoomIn),
    h("div", { class: "tl-grid" },
      h("div", { class: "tl-labels" }, ...["Chapters", "Cues", "Voice", "Notes"].map((l, i) => h("span", { class: "lab" + (i === 2 ? " tl-l--voice" : "") }, l))),
      scroll));

  /** @param {MouseEvent} e */
  const timeAtX = (e) => {
    const r = inner.getBoundingClientRect();
    return Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * (s.core?.duration || 0);
  };
  inner.addEventListener("click", (e) => {
    const t = /** @type {HTMLElement} */ (e.target);
    if (t.closest("[data-cue],[data-note]")) return;
    s.core?.seek(timeAtX(e));
  });

  function layoutZoom() { inner.style.width = `${zoom * 100}%`; drawVoice(); followPlayhead(true); }

  function renderLanes() {
    const c = s.core;
    if (!c) { for (const l of [laneCh, laneCue, laneNotes]) l.querySelectorAll(":scope > :not(.ph)").forEach((x) => x.remove()); return; }
    const D = c.duration || 1;
    const pct = (/** @type {number} */ x) => `${(x / D) * 100}%`;
    const curCh = c.chapters[c.chapterIndex]?.id;
    const selCh = findCue(sel)?.ch.id;
    laneCh.replaceChildren(...c.chapters.map((ch, i) => h("span", { class: "lane__ch" + (ch.id === (selCh || curCh) ? " is-cur" : ""),
      style: `left:${pct(ch.start)};width:calc(${pct(ch.end - ch.start)} - 3px)`, title: ch.title }, `${i + 1}  ${ch.title}`)), phs[0]);
    laneCue.replaceChildren(...c.cues.map((q) => h("span", { class: "lane__cue" + (q.id === sel ? " is-sel" : q.chapter === (selCh || curCh) ? " is-ch" : ""),
      style: `left:${pct(q.start)};width:calc(${pct(q.end - q.start)} - 2px)`, title: `${q.id}: ${q.text}`, "data-cue": q.id,
      onclick: () => select(q.id, true) })), phs[1]);
    laneNotes.replaceChildren(...s.notes.map((n) => h("span", { class: "lane__note" + (n.resolved ? " is-resolved" : ""), style: `left:calc(${pct(n.t)} - 5px)`,
      title: `${fmtTime(n.t)} · ${n.text}`, "data-note": n.id, onclick: () => s.core?.seek(n.t) })), phs[3]);
    drawVoice();
    syncPlayhead();
  }

  // Voice lane: speech vs silence from the timeline (where each cue speaks),
  // drawn as bars; played part brighter.
  let voiceW = 0, lastPhX = -1;
  function drawVoice() {
    const c = s.core;
    const dpr = window.devicePixelRatio || 1;
    const w = laneVoice.clientWidth, hgt = laneVoice.clientHeight;
    if (!w || !hgt) return;
    if (voiceCanvas.width !== Math.round(w * dpr) || voiceCanvas.height !== Math.round(hgt * dpr)) {
      voiceCanvas.width = Math.round(w * dpr); voiceCanvas.height = Math.round(hgt * dpr);
    }
    voiceW = w;
    const g = /** @type {CanvasRenderingContext2D} */ (voiceCanvas.getContext("2d"));
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, hgt);
    if (!c) return;
    const cs = getComputedStyle(laneVoice);
    const played = cs.getPropertyValue("--wave-on").trim() || "#a1a1aa";
    const rest = cs.getPropertyValue("--wave-off").trim() || "#4a4a52";
    const D = c.duration || 1;
    const step = 4, bw = 3;
    const phX = (c.t / D) * w;
    let qi = 0;
    for (let x = 2; x < w - 2; x += step) {
      const t = ((x + bw / 2) / w) * D;
      while (qi < c.cues.length - 1 && c.cues[qi].end <= t) qi++;
      const q = c.cues[qi];
      const speaking = q && t >= q.start && t < q.speechEnd;
      let v = 0.06;
      if (speaking) {
        const k = Math.floor(t * 9);
        v = Math.abs(Math.sin(k * 1.7) * Math.cos(k * 0.31)) * 0.85 + 0.12;
        if (c.estimated) v = 0.35;
      }
      const bh = Math.max(2, v * (hgt - 8));
      g.fillStyle = x < phX ? played : rest;
      g.fillRect(x, (hgt - bh) / 2, bw, bh);
    }
    lastPhX = Math.round(phX);
  }
  function syncPlayhead() {
    const c = s.core;
    if (!c) return;
    const p = `${(c.t / (c.duration || 1)) * 100}%`;
    for (const ph of phs) ph.style.left = p;
    if (voiceW && Math.round((c.t / (c.duration || 1)) * voiceW) !== lastPhX) drawVoice();
    followPlayhead(false);
  }
  /** @param {boolean} force */
  function followPlayhead(force) {
    const c = s.core;
    if (!c || zoom <= 1) return;
    const x = (c.t / (c.duration || 1)) * inner.scrollWidth;
    const { scrollLeft, clientWidth } = scroll;
    if (force || x < scrollLeft + 20 || x > scrollLeft + clientWidth - 40) {
      if (c.playing || force) scroll.scrollLeft = Math.max(0, x - clientWidth * 0.3);
    }
  }
  const ro = new ResizeObserver(() => drawVoice());
  ro.observe(laneVoice);
  cleanup.push(() => ro.disconnect());

  // ---- Assemble ----
  const column = h("div", { class: "st-col" }, h("div", { class: "st-row" }, centre, inspector), timeline);
  shell.body.append(outline, column);
  root.replaceChildren(shell.el);
  s.attach(stageSlot);

  function renderAll() {
    const m = s.manifest || {};
    shell.setCrumbs(studioCrumbs());
    document.title = `${m.title || s.slug} · Studio`;
    if (sel && !findCue(sel)) sel = null;
    if (!sel && s.core) sel = s.core.cues[Math.max(0, s.core.cueIndex)]?.id || doc().chapters?.[0]?.cues?.[0]?.id || null;
    if (!sel) sel = doc().chapters?.[0]?.cues?.[0]?.id || null;
    renderOutline(); renderInspector(); renderLanes(); syncDirty();
  }

  function onLoaded() {
    if (s.legacy) { cleanupAll(); legacyNotice(); return; }
    renderAll();
    revalidate();
  }
  if (s.loaded) onLoaded();

  // Loop this cue; selection follows playback when not looping.
  function onTick() {
    syncPlayhead();
    const c = s.core;
    if (!c || !c.playing || !loop) return;
    const q = tlCue(sel);
    if (!q) return;
    if (c.t >= q.end - 0.02 || c.t < q.start - 0.25) c.seek(q.start);
  }
  function onCue() {
    const c = s.core;
    if (!c || loop || !c.playing) return;
    if (inspector.contains(document.activeElement)) return;
    const q = c.cues[c.cueIndex];
    if (q && q.id !== sel && findCue(q.id)) select(q.id, false);
  }
  function onChapter() { renderLanes(); }
  function persistHash() { if (s.core && !s.core.playing) replaceHash(pkgHash("s", s.slug, { t: s.core.t })); }

  /** @param {KeyboardEvent} e */
  const onSaveKey = (e) => { if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") { e.preventDefault(); save(); } };
  document.addEventListener("keydown", onSaveKey);

  let jobRender = 0;
  cleanup.push(
    s.on("loaded", onLoaded),
    s.on("notes", () => { renderOutline(); renderInspector(); renderLanes(); }),
    s.on("fatal", (msg) => { centre.replaceChildren(h("div", { class: "fatal" }, h("p", {}, msg), h("button", { class: "btn", type: "button", onclick: () => go("#/") }, "Back to the library"))); }),
    s.bind({ tick: onTick, cue: onCue, chapter: onChapter, pause: persistHash }),
    store.on("job", (j) => {
      if (j.slug !== s.slug && j.params?.slug !== s.slug) return;
      if (j.state === "done" && j.kind === "build") stale = false;
      if (jobRender) return;
      jobRender = window.setTimeout(() => { jobRender = 0; renderJobs(); if (!["queued", "running"].includes(j.state)) { renderInspector(); revalidate(); } }, 100);
    }),
    () => clearTimeout(jobRender),
    () => document.removeEventListener("keydown", onSaveKey),
    bindKeys(s, {
      onNote: () => quickNote(),
      onEscape: () => { /** @type {HTMLElement|null} */ (document.activeElement)?.blur?.(); },
    }),
  );
  syncDirty();

  let done = false;
  function cleanupAll() { if (done) return; done = true; for (const f of cleanup) f(); }

  function legacyNotice() {
    const body = h("main", { class: "st-legacy" },
      h("div", { class: "st-legacy__card" },
        h("p", { class: "ser st-legacy__title" }, "Legacy explainers can’t be edited"),
        h("p", { class: "muted" }, "This explainer is a single HTML page from before the xp/1 format. Watch it in the Workspace or the Theatre, or regenerate it as a new explainer from the dashboard."),
        h("div", { class: "st-legacy__acts" },
          h("button", { class: "btn p", type: "button", onclick: () => go(pkgHash("w", s.slug)) }, "Open in Workspace"),
          h("button", { class: "btn", type: "button", onclick: () => go(pkgHash("t", s.slug)) }, "Watch in Theatre"))));
    saveBtn.hidden = true; pubBtn.hidden = true;
    shell.body.replaceChildren(body);
    root.replaceChildren(shell.el);
    return () => shell.destroy();
  }

  return () => { cleanupAll(); };
}
