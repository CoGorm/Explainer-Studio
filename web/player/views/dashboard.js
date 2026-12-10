// Dashboard (home): library tree, Generate box, Continue watching, the
// explainer grid for the selected folder, and the "Being made" job list.

import { h, icon, plural } from "../dom.js";
import { store } from "../store.js";
import { createJob, fetchPackage } from "../api.js";
import { allPositions } from "../core.js";
import { StageBridge } from "../bridge.js";
import { fmtTime } from "../timeline.js";
import { pkgHash } from "../router.js";
import { settings } from "../theme.js";
import { buildShell } from "../ui/shell.js";
import { libraryTree, folderTree, findFolder, explainerMenu, makeDraggable, makeDropTarget, newFolderUnder, liveState, openFolders } from "../ui/tree.js";
import { renderJobList, jobStatusLine } from "../ui/jobs.js";
import { segBar } from "../ui/transport.js";
import { motifSvg } from "../ui/art.js";
import { toast } from "../ui/overlay.js";

/** @typedef {import("../api.js").LibraryEntry} LibraryEntry */
/** @typedef {import("../ui/tree.js").FolderNode} FolderNode */

const FOLDER_KEY = "xp.dash.folder";
const KIND_BADGE = /** @type {Record<string,string>} */ ({ gen: "Generating", build: "Building voice", revise: "Revising", publish: "Publishing" });

/** @param {HTMLElement} root @returns {() => void} destroy */
export function mountDashboard(root) {
  /** @type {Function[]} */ const cleanup = [];
  let folder = "";
  try { folder = localStorage.getItem(FOLDER_KEY) || ""; } catch { /* ignore */ }
  let query = "";

  // ---- Header ----
  const search = /** @type {HTMLInputElement} */ (h("input", { "aria-label": "Search explainers", placeholder: "Search explainers",
    oninput: () => { query = search.value.trim().toLowerCase(); renderGrid(); } }));
  const searchBox = h("label", { class: "search" }, h("span", { class: "icon", html: icon("search", 15) }), search);
  const shell = buildShell({ home: true, crumbs: [{ label: "Home" }], right: [h("div", { class: "hdr__right" }, searchBox)] });
  cleanup.push(shell.destroy);

  // ---- Tree ----
  const treeHead = h("div", { class: "side__head" }, h("p", { class: "lab" }, "Library"),
    h("button", { class: "ib ib--sm", type: "button", "aria-label": "New folder", title: "New folder", html: icon("newFolder", 16, 1.8),
      onclick: () => addFolder() }));
  const tree = libraryTree({ selected: () => (query ? null : folder), onFolder: (p) => setFolder(p), showRoot: true, header: treeHead });
  cleanup.push(tree.destroy);

  // ---- Generate ----
  /** @type {"standard"|"draft"|"best"} */ let quality = settings.defaultQuality || "standard";
  const topic = /** @type {HTMLInputElement} */ (h("input", { class: "gen__input", "aria-label": "New explainer topic", placeholder: "Explain something new, e.g. how a CPU cache works" }));
  const qBtns = /** @type {const} */ (["standard", "draft", "best"]).map((q) => h("button", { type: "button", class: "seg__btn", "data-q": q,
    "aria-pressed": String(q === quality), onclick: () => { quality = q; syncQ(); } }, q[0].toUpperCase() + q.slice(1)));
  const syncQ = () => qBtns.forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.q === quality)));
  const genBtn = h("button", { type: "submit", class: "btn p gen__go" }, "Generate");
  const genForm = h("form", { class: "gen", onsubmit: (/** @type {Event} */ e) => { e.preventDefault(); generate(); } },
    h("span", { class: "icon gen__plus", html: icon("plus", 16) }), topic,
    h("div", { class: "seg", role: "group", "aria-label": "Quality" }, ...qBtns), genBtn);

  async function generate() {
    const t = topic.value.trim();
    if (!t) { topic.focus(); return; }
    genBtn.setAttribute("disabled", "");
    try {
      const job = await createJob("gen", { topic: t, quality, folder: folder || undefined });
      if (job && job.id) { store.jobs.set(job.id, job); store.dispatchEvent(new CustomEvent("jobs")); }
      topic.value = "";
      toast(`Started “${t}”${folder ? ` in ${folder.split("/").join(" / ")}` : ""}`);
    } catch (err) { toast(`Could not start: ${/** @type {Error} */ (err).message}`, { error: true }); }
    genBtn.removeAttribute("disabled");
  }

  // ---- Continue watching ----
  const cont = h("div", { class: "cont-host" });
  /** @type {StageBridge|null} */ let thumbBridge = null;
  let contSlug = "";
  async function renderContinue() {
    const pos = allPositions().find((p) => p.t > 3 && store.entry(p.slug)?.format === "xp/1");
    if (!pos) { contSlug = ""; thumbBridge?.destroy(); thumbBridge = null; cont.replaceChildren(); return; }
    if (pos.slug === contSlug) return;
    contSlug = pos.slug;
    const e = /** @type {LibraryEntry} */ (store.entry(pos.slug));
    let pkg = null;
    try { pkg = await fetchPackage(pos.slug); } catch { /* ignore */ }
    if (!pkg || contSlug !== pos.slug) return;
    const tl = pkg.timeline;
    const chapters = tl ? tl.chapters : [];
    const dur = tl ? tl.duration : e.duration || 0;
    const ci = chapters.findIndex((/** @type {any} */ c) => pos.t >= c.start && pos.t < c.end);
    const ch = chapters[ci];
    const bar = segBar(chapters, dur);
    bar.update(pos.t);
    const thumb = h("div", { class: "pos cont__thumb" });
    const href = pkgHash("w", pos.slug, { t: pos.t });
    cont.replaceChildren(h("a", { class: "card cont", href },
      thumb,
      h("div", { class: "cont__info" },
        h("p", { class: "lab" }, "Continue watching"),
        h("div", { class: "ser cont__title" }, e.title),
        h("div", { class: "cont__meta" }, [ch ? `Chapter ${ci + 1} of ${chapters.length} · ${ch.title}` : "", `${fmtTime(pos.t)} of ${fmtTime(dur)}`].filter(Boolean).join(" · ")),
        h("div", { class: "cont__bar" }, bar.el),
        h("div", { class: "cont__acts" }, h("span", { class: "btn p" }, h("span", { class: "icon", html: icon("play", 11) }), "Resume")))));
    // A live frame of the stage at the resume point (no audio, no clock).
    thumbBridge?.destroy();
    if (tl) {
      const b = new StageBridge(thumb, `/stage.html?slug=${encodeURIComponent(pos.slug)}`);
      b.addEventListener("ready", () => { b.init(pkg.manifest, tl); b.frame(pos.t, false, 1); });
      b.addEventListener("resize", () => b.frame(pos.t, false, 1));
      thumbBridge = b;
    } else thumb.innerHTML = motifSvg(pos.slug);
  }
  cleanup.push(() => thumbBridge?.destroy());

  // ---- Grid ----
  const crumbsEl = h("div", { class: "lib-crumbs" });
  const summary = h("span", { class: "lib-summary" });
  const newFolderBtn = h("button", { class: "btn lib-newfolder", type: "button", onclick: () => addFolder() }, "New folder");
  const grid = h("div", { class: "grid" });
  const libSection = h("section", { class: "lib", "aria-label": "Explainers" },
    h("div", { class: "lib-head" }, crumbsEl, summary, newFolderBtn), grid);

  /** @param {string} p */
  function setFolder(p) {
    folder = p;
    try { localStorage.setItem(FOLDER_KEY, p); } catch { /* ignore */ }
    if (query) { query = ""; search.value = ""; }
    tree.render();
    renderGrid();
  }
  async function addFolder() {
    const p = await newFolderUnder(folder);
    if (p) setFolder(p);
  }

  function renderGrid() {
    const rootNode = folderTree();
    let node = findFolder(rootNode, folder);
    if (!node) { if (store.libraryLoaded) folder = ""; node = rootNode; }
    tree.render();

    // Crumbs
    if (query) {
      crumbsEl.replaceChildren(h("button", { class: "ser crumb-big", type: "button", onclick: () => setFolder(folder) }, "Search"));
    } else {
      const parts = folder ? folder.split("/") : [];
      const chain = [{ name: "Library", path: "" }, ...parts.map((p, i) => ({ name: p, path: parts.slice(0, i + 1).join("/") }))];
      crumbsEl.replaceChildren(...chain.flatMap((c, i) => [
        ...(i > 0 ? [h("span", { class: "ser crumb-big crumb-big--sep" }, "/")] : []),
        h("button", { class: "ser crumb-big" + (i === chain.length - 1 ? " is-here" : ""), type: "button", onclick: () => setFolder(c.path) }, c.name),
      ]));
      for (const b of crumbsEl.querySelectorAll("button")) {
        const idx = [...crumbsEl.querySelectorAll("button")].indexOf(/** @type {HTMLButtonElement} */ (b));
        makeDropTarget(/** @type {HTMLElement} */ (b), chain[idx].path);
      }
    }

    /** @type {HTMLElement[]} */ const cards = [];
    if (query) {
      const hits = store.library.filter((e) => `${e.title} ${e.summary} ${e.slug}`.toLowerCase().includes(query));
      cards.push(...hits.map(expCard));
      summary.textContent = plural(hits.length, "result");
    } else {
      cards.push(...node.folders.map(folderCard));
      // Generation runs headed for this folder whose package does not exist yet.
      const pending = store.activeJobs().filter((j) => j.kind === "gen" && (j.params?.folder || "") === folder && !(j.slug && store.entry(j.slug)));
      cards.push(...node.items.map(expCard), ...pending.map(pendingCard));
      const nf = node.folders.length, ne = node.items.length;
      summary.textContent = [nf ? plural(nf, "folder") : "", ne ? plural(ne, "explainer") : ""].filter(Boolean).join(" · ");
    }
    if (!cards.length) {
      cards.push(h("div", { class: "grid__empty" },
        query ? "Nothing matches." : store.libraryError ? `Could not load the library: ${store.libraryError}` :
          !store.libraryLoaded ? "Loading…" : folder ? "This folder is empty. Drag explainers here, or generate one." : "No explainers yet. Type a topic above and press Generate."));
    }
    grid.replaceChildren(...cards);
  }

  /** @param {FolderNode} f */
  function folderCard(f) {
    /** @type {LibraryEntry|null} */ let first = null;
    /** @param {FolderNode} n */
    const pick = (n) => { if (first) return; if (n.items[0]) first = n.items[0]; else n.folders.forEach(pick); };
    pick(f);
    const b = h("button", { class: "card fcard", type: "button", "data-folder": f.path,
      onclick: () => { openFolders.add(f.path); setFolder(f.path); } },
      h("div", { class: "pos fcard__stack" },
        h("span", { class: "fcard__p1" }), h("span", { class: "fcard__p2" }),
        h("span", { class: "fcard__p3", html: motifSvg(first ? /** @type {LibraryEntry} */ (first).slug : f.path) })),
      h("div", { class: "card__gap" }),
      h("div", { class: "card__title" }, f.name),
      h("div", { class: "card__meta" }, plural(f.count, "explainer")));
    makeDropTarget(b, f.path);
    return b;
  }

  /** @param {LibraryEntry} e */
  function expCard(e) {
    const jobs = store.jobsFor(e.slug);
    const running = jobs.find((j) => j.state === "running");
    const live = liveState(e.slug);
    const legacy = e.format === "xp/legacy-html";
    /** @type {[string,string]|null} */ let badge = null;
    if (running) badge = [KIND_BADGE[running.kind] || "Working", "live"];
    else if (live === "queued") badge = ["Queued", "faint"];
    else if (legacy) badge = ["Legacy", "faint"];
    else if (e.duration == null) badge = ["Not built", "faint"];
    else if (e.source === "workspace") badge = ["Draft", "faint"];
    const busy = running && running.kind === "gen";
    const saved = allPositions().find((p) => p.slug === e.slug);
    const n = Math.max(1, e.chapters || 1);
    const watched = saved && e.duration ? (saved.t / e.duration) * n : 0;
    const segs = Array.from({ length: n }, (_, i) => {
      if (running && running.progress && running.progress.total) {
        const d = (running.progress.done / running.progress.total) * n;
        return h("i", { class: i < Math.floor(d) ? "is-done" : i === Math.floor(d) ? "is-live" : "" });
      }
      const f = Math.max(0, Math.min(1, watched - i));
      const p = Math.round(f * 100);
      return h("i", { style: f >= 1 ? "background:var(--seg-on)" : f > 0 ? `background:linear-gradient(90deg,var(--seg-on) ${p}%,var(--seg-off) ${p}%)` : "" });
    });
    const meta = running ? jobStatusLine(running)
      : live === "queued" ? "Starts after the current run"
      : legacy ? "Legacy explainer"
      : `${plural(e.chapters, "chapter")}${e.duration != null ? ` · ${fmtTime(e.duration)}` : ""}`;
    const a = h("a", { class: "card ecard", href: pkgHash("w", e.slug), "data-slug": e.slug, title: e.summary || e.title,
      oncontextmenu: (/** @type {MouseEvent} */ ev) => explainerMenu(ev, e) },
      h("div", { class: "pos ecard__thumb", html: motifSvg(e.slug, busy ? 0.35 : 1) },
        badge ? h("span", { class: "badge" }, h("span", { class: `badge__dot is-${badge[1]}` }), badge[0]) : null),
      h("div", { class: "bar ecard__bar" }, ...segs),
      h("div", { class: "card__title" }, e.title),
      h("div", { class: "card__meta" }, meta));
    makeDraggable(a, e.slug);
    return a;
  }

  /** A generation run that has no package yet. @param {import("../api.js").Job} j */
  function pendingCard(j) {
    const running = j.state === "running";
    const p = j.progress;
    const n = p && p.total ? Math.min(p.total, 12) : 6;
    const done = p && p.total ? Math.floor((p.done / p.total) * n) : 0;
    return h("div", { class: "card ecard is-pending", "data-job": j.id },
      h("div", { class: "pos ecard__thumb", html: motifSvg(j.params?.topic || j.id, 0.35) },
        h("span", { class: "badge" }, h("span", { class: `badge__dot is-${running ? "live" : "faint"}` }), running ? "Generating" : "Queued")),
      h("div", { class: "bar ecard__bar" }, ...Array.from({ length: n }, (_, i) => h("i", { class: running ? (i < done ? "is-done" : i === done ? "is-live" : "") : "" }))),
      h("div", { class: "card__title" }, j.title || j.params?.topic || "New explainer"),
      h("div", { class: "card__meta" }, running ? (p && p.total ? `${p.done} of ${p.total} ready` : j.stage || "Starting") : "Starts after the current run"));
  }

  // ---- Jobs ----
  const jobsEl = h("section", { class: "jobs", "aria-label": "Generation runs" });
  const renderJobs = () => renderJobList(jobsEl, { finished: 3 });

  // ---- Layout ----
  const mainCol = h("div", { class: "dash__col" }, genForm, cont, libSection);
  const main = h("main", { class: "dash" }, mainCol, jobsEl);
  shell.body.append(tree.el, main);
  root.replaceChildren(shell.el);

  renderGrid(); renderJobs(); renderContinue();
  let jobsTimer = 0;
  cleanup.push(
    store.on("library", () => { renderGrid(); renderContinue(); }),
    store.on("folders", renderGrid),
    store.on("jobs", () => {
      // Job events can arrive many times a second; coalesce.
      if (jobsTimer) return;
      jobsTimer = window.setTimeout(() => { jobsTimer = 0; renderJobs(); renderGrid(); }, 120);
    }),
    () => clearTimeout(jobsTimer),
  );
  // Keyboard: "/" focuses search, "g" focuses the Generate box.
  /** @param {KeyboardEvent} e */
  const onKey = (e) => {
    const t = /** @type {HTMLElement} */ (e.target);
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA")) { if (e.key === "Escape") t.blur(); return; }
    if (e.key === "/") { e.preventDefault(); search.focus(); }
    else if (e.key === "g" && !e.ctrlKey && !e.metaKey) { e.preventDefault(); topic.focus(); }
  };
  document.addEventListener("keydown", onKey);
  cleanup.push(() => document.removeEventListener("keydown", onKey));
  return () => { for (const f of cleanup) f(); };
}
