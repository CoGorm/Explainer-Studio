// Workspace: the normal three-panel view. Library tree | title, stage,
// transport, chapter strip | Transcript and Notes.

import { h } from "../dom.js";
import { store } from "../store.js";
import { createJob } from "../api.js";
import { go, pkgHash, replaceHash } from "../router.js";
import { buildShell, folderCrumbs } from "../ui/shell.js";
import { libraryTree, openFolders } from "../ui/tree.js";
import { coreBar, playButton, stepButtons, timeReadout, speedButton, volumeControl } from "../ui/transport.js";
import { transcript } from "../ui/transcript.js";
import { notesPanel } from "../ui/notes.js";
import { bindKeys } from "../ui/keys.js";
import { toast } from "../ui/overlay.js";

/** @typedef {import("../session.js").PackageSession} PackageSession */

const TAB_KEY = "xp.ws.tab";

/**
 * @param {HTMLElement} root @param {PackageSession} s @param {{prevMode:string}} _ctx
 * @returns {() => void}
 */
export function mountWorkspace(root, s, _ctx) {
  /** @type {Function[]} */ const cleanup = [];
  let entry = store.entry(s.slug);
  const shell = buildShell({ crumbs: folderCrumbs(entry?.folder || ""), mode: "w", slug: s.slug });
  cleanup.push(shell.destroy);

  /** Show the open package in the tree (expand its folder's ancestors) and in the crumbs. */
  function revealEntry() {
    if (!entry) return;
    shell.setCrumbs(folderCrumbs(entry.folder || ""));
    if (entry.folder) {
      const parts = entry.folder.split("/");
      parts.forEach((_, i) => openFolders.add(parts.slice(0, i + 1).join("/")));
    }
  }
  revealEntry();
  const tree = libraryTree({ current: s.slug });
  cleanup.push(tree.destroy);
  cleanup.push(store.on("library", () => {
    const e = store.entry(s.slug);
    if (e && (!entry || e.folder !== entry.folder || e.source !== entry.source)) { entry = e; revealEntry(); tree.render(); build(); }
  }));

  // ---- Centre ----
  const title = h("h1", { class: "ser ws-title" }, s.manifest?.title || s.slug);
  const chLine = h("span", { class: "ws-chline" });
  const badges = h("span", { class: "ws-badges" });
  const stageSlot = h("div", { class: "stage-slot ws-stage" });
  const transport = h("div", { class: "transport" },
    playButton(s, cleanup), ...stepButtons(s),
    coreBar(s, cleanup, { cls: "transport__bar", onScrubEnd: () => persistHash() }),
    timeReadout(s, cleanup), speedButton(s, cleanup), volumeControl(s, cleanup));
  const strip = h("nav", { class: "chstrip", "aria-label": "Chapters" });
  const fatal = h("div", { class: "fatal", hidden: true });
  const main = h("main", { class: "ws-main" },
    h("div", { class: "ws-head" }, title, chLine, badges), fatal, stageSlot, transport, strip);

  // ---- Right panel ----
  let tab = "Transcript";
  try { tab = localStorage.getItem(TAB_KEY) || "Transcript"; } catch { /* ignore */ }
  const tabBtns = ["Transcript", "Notes"].map((name) => h("button", { class: "tab", role: "tab", type: "button", "data-tab": name,
    onclick: () => setTab(name) }, name));
  const tr = transcript(s, cleanup);
  const studioBtn = h("button", { class: "btn notes__studio", type: "button", onclick: () => go(pkgHash("s", s.slug)) }, "Open in Studio to revise");
  const notes = notesPanel(s, cleanup, { footer: studioBtn });
  const panelBody = h("div", { class: "panel__body" });
  const panel = h("aside", { class: "panel", "aria-label": "Transcript and notes" },
    h("div", { class: "tabs", role: "tablist" }, ...tabBtns), panelBody);
  /** @param {string} name */
  function setTab(name) {
    tab = name;
    try { localStorage.setItem(TAB_KEY, name); } catch { /* ignore */ }
    for (const b of tabBtns) b.setAttribute("aria-selected", String(b.dataset.tab === name));
    panelBody.replaceChildren(name === "Notes" ? notes.el : tr);
  }
  function syncNoteCount() {
    const n = s.openNotes().length;
    tabBtns[1].textContent = n ? `Notes · ${n}` : "Notes";
  }
  setTab(tab === "Notes" ? "Notes" : "Transcript");
  syncNoteCount();
  cleanup.push(s.on("notes", syncNoteCount));

  shell.body.append(tree.el, main, panel);
  root.replaceChildren(shell.el);
  s.attach(stageSlot);

  // ---- Package-dependent parts ----
  /** @type {HTMLElement[]} */ let chapEls = [];
  function build() {
    const m = s.manifest || {};
    title.textContent = m.title || s.slug;
    document.title = `${m.title || s.slug} · Explainer Studio`;
    main.classList.toggle("is-legacy", s.legacy);
    const c = s.core;
    const b = [];
    if (s.legacy) b.push(h("span", { class: "pill" }, "Legacy"));
    if (c && c.estimated) {
      b.push(h("span", { class: "pill pill--warn", title: "Not built yet: estimated timings and no audio" }, "Not built"),
        h("button", { class: "btn btn--sm", type: "button", onclick: () => buildDraft() }, "Build draft voice"));
    }
    if (entry?.source === "workspace") b.push(h("span", { class: "pill", title: "In the workspace, not published to the library yet" }, "Draft"));
    badges.replaceChildren(...b);
    chapEls = (c ? c.chapters : []).map((ch, i) => h("button", { class: "chap", type: "button", title: ch.title, onclick: () => s.core?.jumpChapter(i) },
      h("span", { class: "chap__pos" }, h("span", { class: "ser chap__n" }, String(i + 1))),
      h("span", { class: "chap__name" }, ch.title)));
    strip.style.gridTemplateColumns = `repeat(${Math.max(8, Math.min(12, chapEls.length))}, minmax(0, 1fr))`;
    strip.replaceChildren(...chapEls);
    syncChapter();
  }
  function syncChapter() {
    const c = s.core;
    if (!c) { chLine.textContent = s.legacy ? "Legacy explainer" : ""; return; }
    const i = c.chapterIndex;
    const ch = c.chapters[i];
    chLine.textContent = ch ? `Chapter ${i + 1} of ${c.chapters.length} · ${ch.title}` : "";
    chapEls.forEach((el, j) => {
      el.classList.toggle("is-past", j < i);
      el.classList.toggle("is-cur", j === i);
      if (j === i) el.setAttribute("aria-current", "step"); else el.removeAttribute("aria-current");
    });
  }
  async function buildDraft() {
    try { await createJob("build", { slug: s.slug, draft: true }); toast("Building a draft voice. The player reloads when it is done."); }
    catch (err) { toast(`Could not start the build: ${/** @type {Error} */ (err).message}`, { error: true }); }
  }
  function persistHash() { if (s.core && !s.core.playing) replaceHash(pkgHash("w", s.slug, { t: s.core.t })); }

  if (s.loaded) build();
  if (s.error) showFatal(s.error);
  /** @param {string} msg */
  function showFatal(msg) {
    fatal.hidden = false;
    fatal.replaceChildren(h("p", {}, msg), h("button", { class: "btn", type: "button", onclick: () => go("#/") }, "Back to the library"));
    stageSlot.hidden = true; transport.hidden = true;
  }
  cleanup.push(
    s.on("loaded", build),
    s.on("fatal", showFatal),
    s.bind({ chapter: syncChapter, pause: persistHash }),
    bindKeys(s, {
      onEscape: () => go("#/"),
      onNote: () => { setTab("Notes"); notes.focus(); },
      onFullscreen: () => s.toggleFullscreen(),
    }),
  );
  return () => { for (const f of cleanup) f(); };
}
