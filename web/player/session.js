// PackageSession: everything about the one open package that outlives a mode
// switch (Workspace / Studio / Theatre): the fetched package, the PlayerCore
// (clock + audio keep running across modes), the stage element (moved between
// views; the iframe is recreated at the same t), the notes, and Studio's
// unsaved draft. Views attach the stage where they want it and bind to core
// events through `bind()`, which survives a package reload.
//
// Events (CustomEvent): "loaded" (package (re)loaded, core may be new),
// "notes" (notes list changed), "fatal" (could not load; session.error).

import { PlayerCore, loadPosition } from "./core.js";
import { fetchPackage, fetchNotes, addNote, patchNote, deleteNote } from "./api.js";
import { store } from "./store.js";
import { h, icon } from "./dom.js";
import { fmtTime } from "./timeline.js";
import { checkpointCard } from "./ui/checkpoint.js";

/** @typedef {import("./api.js").Note} Note */
/** @typedef {import("./router.js").Route} Route */

export class PackageSession extends EventTarget {
  /** @param {string} slug */
  constructor(slug) {
    super();
    this.slug = slug;
    /** @type {any} */ this.manifest = null;
    /** @type {any} */ this.timeline = null;
    /** @type {PlayerCore|null} */ this.core = null;
    this.legacy = false;
    this.loaded = false;
    /** @type {string|null} */ this.error = null;
    /** @type {Note[]} */ this.notes = [];
    /** Studio's working copy of explainer.json (null = no edits yet). @type {any} */ this.draft = null;
    /** Playback has been started by a user gesture at least once. */
    this.started = false;
    this._pkgJson = "";
    this._alive = true;
    /** @type {{map:Record<string, EventListener>}[]} */ this._bindings = [];

    // ---- Stage element (moved between views) ----
    this.frameHost = h("div", { class: "stage__frame" });
    const click = h("div", { class: "stage__click", "aria-hidden": "true",
      onclick: () => this.toggle(), ondblclick: () => this.toggleFullscreen() });
    this.playOverlay = h("button", { class: "stage__play", type: "button", "aria-label": "Play", onclick: () => this.start() },
      h("span", { html: icon("play", 22) }));
    this.errMsg = h("p", { class: "errcard__msg" });
    this.errStack = h("pre", { class: "errcard__stack" });
    this.errCard = h("div", { class: "errcard", hidden: true, role: "alert" },
      h("p", { class: "lab" }, "Scene error"), this.errMsg,
      h("details", {}, h("summary", {}, "Stack trace"), this.errStack),
      h("div", { class: "errcard__actions" },
        h("button", { class: "btn p", type: "button", onclick: () => this.core?.reloadStage() }, "Reload scene"),
        h("button", { class: "btn", type: "button", onclick: () => { this.errCard.hidden = true; } }, "Dismiss")));
    this.dev = h("div", { class: "stage__dev", hidden: true });
    this.toastEl = h("div", { class: "stage__toast", hidden: true });
    this.stageEl = h("div", { class: "stage" }, this.frameHost, click, this.playOverlay, this.errCard, this.dev, this.toastEl);
    /** End-of-chapter checkpoints are shown unless a view (Studio) turns them off. */
    this.checkpointsAllowed = true;
    this.checkpointUI = checkpointCard(this);
    this.stageEl.insertBefore(this.checkpointUI.el, this.errCard);
    this._toastTimer = 0;
    this._attached = false;

    this._unsubs = [
      store.on("library", (d) => { if (d && Array.isArray(d.slugs) && d.slugs.includes(this.slug)) this.reload(); }),
      store.on("notes", (d) => { if (d && d.slug === this.slug) this.refreshNotes(); }),
      store.on("job", (j) => {
        // A finished build/revise changed the package: reload keeping t (the watcher
        // usually fires too; reload() is a no-op when nothing changed).
        if ((j.slug === this.slug || j.params?.slug === this.slug) && j.state === "done" && j.kind !== "publish") this.reload();
      }),
    ];
    this._onFs = () => this.stageEl.classList.toggle("is-fullscreen", document.fullscreenElement === this.stageEl);
    document.addEventListener("fullscreenchange", this._onFs);
  }

  /** @param {string} name @param {any} [detail] */
  _emit(name, detail) { this.dispatchEvent(new CustomEvent(name, { detail })); }

  /** @param {string} name @param {(d:any) => void} fn @returns {() => void} */
  on(name, fn) {
    const l = (/** @type {Event} */ e) => fn(/** @type {CustomEvent} */ (e).detail);
    this.addEventListener(name, l);
    return () => this.removeEventListener(name, l);
  }

  /**
   * First load. Deep link: t / c from the route; else resume the saved position.
   * @param {{t:number|null, c:string|null}} deep
   */
  async open(deep) {
    let pkg;
    try { pkg = await fetchPackage(this.slug); } catch (e) { return this._fatal(`Could not load “${this.slug}”: ${/** @type {Error} */ (e).message}`); }
    if (!this._alive) return;
    if (!pkg) return this._fatal(`No explainer called “${this.slug}”.`);
    this._apply(pkg, { deep, t: null, playing: false });
    this.refreshNotes();
  }

  /** Re-fetch the package and rebuild in place, keeping t and the play state. */
  async reload() {
    if (!this._alive || !this.loaded) return;
    let pkg;
    try { pkg = await fetchPackage(this.slug); } catch { return; }
    if (!this._alive || !pkg) return;
    if (JSON.stringify(pkg) === this._pkgJson) { this.core?.reloadStage(); return; } // scene files only
    const keep = this.core ? { t: this.core.t, playing: this.core.playing } : { t: null, playing: false };
    this._apply(pkg, { deep: null, ...keep });
  }

  /** @param {string} msg */
  _fatal(msg) { this.error = msg; this._emit("fatal", msg); }

  /**
   * @param {{manifest:any, timeline:any}} pkg
   * @param {{deep:{t:number|null,c:string|null}|null, t:number|null, playing:boolean}} opts
   */
  _apply(pkg, opts) {
    this._pkgJson = JSON.stringify(pkg);
    this.manifest = pkg.manifest || {};
    this.timeline = pkg.timeline;
    this.legacy = this.manifest.format === "xp/legacy-html";
    if (this.draft && JSON.stringify(this.draft) === JSON.stringify(this.manifest)) this.draft = null;
    const old = this.core;
    if (old) { this._unbindAll(old); old.destroy(); }
    this.core = null;
    this.frameHost.replaceChildren();

    if (this.legacy) {
      this.stageEl.classList.add("stage--legacy");
      const entry = (this.manifest.legacy && this.manifest.legacy.entry) || "index.html";
      this.legacyFrame = h("iframe", { class: "stage-frame", sandbox: "allow-scripts", title: this.manifest.title || this.slug,
        src: `/p/${encodeURIComponent(this.slug)}/${entry.split("/").map(encodeURIComponent).join("/")}` });
      this.frameHost.append(this.legacyFrame);
      this.playOverlay.hidden = true;
    } else {
      this.stageEl.classList.remove("stage--legacy");
      const c = new PlayerCore({ slug: this.slug, manifest: this.manifest, timeline: this.timeline, stageHost: this.frameHost });
      this.core = c;
      /** @type {any} */ (window).xpPlayer = c; // debugging / automation hook
      let startAt = opts.t ?? 0, resumed = false;
      if (opts.t == null) {
        const d = opts.deep;
        if (d && d.c) { const i = c.chapters.findIndex((x) => x.id === d.c); startAt = i >= 0 ? c.chapters[i].start : 0; }
        else if (d && d.t != null) startAt = d.t;
        else {
          const saved = loadPosition(this.slug);
          if (saved && saved > 3 && saved < c.duration - 1) { startAt = saved; resumed = true; }
        }
      }
      c.seek(startAt);
      if (opts.playing) c.play();
      c.setCheckpointsAllowed(this.checkpointsAllowed);
      c.addEventListener("state", () => this._syncOverlay());
      c.addEventListener("checkpoint", () => this.checkpointUI.sync());
      c.addEventListener("stage-error", () => this._renderError());
      c.addEventListener("stage", () => this._renderError());
      let n = 0;
      c.addEventListener("tick", () => { if (!this.dev.hidden && ++n % 15 === 0) this._renderDev(); });
      for (const b of this._bindings) this._bindOne(c, b);
      this._syncOverlay();
      this._renderError();
      this.checkpointUI.sync();
      if (resumed) this.toast(`Resumed at ${fmtTime(startAt)}`, { label: "Start over", fn: () => c.seek(0) });
    }
    this.loaded = true;
    this._emit("loaded");
  }

  /**
   * Bind handlers to core events; they move to the new core on reload.
   * @param {Record<string, () => void>} map event name -> handler
   * @returns {() => void} unbind
   */
  bind(map) {
    const b = { map: /** @type {Record<string, EventListener>} */ (map) };
    this._bindings.push(b);
    if (this.core) this._bindOne(this.core, b);
    return () => {
      if (this.core) for (const [k, fn] of Object.entries(b.map)) this.core.removeEventListener(k, fn);
      this._bindings = this._bindings.filter((x) => x !== b);
    };
  }
  /** @param {PlayerCore} c @param {{map:Record<string, EventListener>}} b */
  _bindOne(c, b) { for (const [k, fn] of Object.entries(b.map)) c.addEventListener(k, fn); }
  /** @param {PlayerCore} c */
  _unbindAll(c) { for (const b of this._bindings) for (const [k, fn] of Object.entries(b.map)) c.removeEventListener(k, fn); }

  /** Move the stage into `slot` (a view's stage container). @param {HTMLElement} slot */
  attach(slot) {
    if (this.stageEl.parentElement === slot) return;
    slot.append(this.stageEl);
    // Re-inserting an iframe reloads it anyway; make it a clean new stage at the same t.
    if (this._attached) { if (this.core) this.core.reloadStage(); else if (this.legacyFrame) this.frameHost.replaceChildren(this.legacyFrame); }
    this._attached = true;
  }

  // ---- Playback helpers shared by the views ----
  start() { this.started = true; this.core?.play(); this._syncOverlay(); }
  toggle() { if (!this.core) return; if (!this.started || !this.core.playing) this.start(); else this.core.pause(); }
  toggleFullscreen(el = this.stageEl) {
    if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
    else el.requestFullscreen?.().catch(() => {});
  }
  /** Studio turns checkpoints off while editing. @param {boolean} allowed */
  setCheckpointsAllowed(allowed) {
    this.checkpointsAllowed = allowed;
    this.core?.setCheckpointsAllowed(allowed);
  }
  /** Viewer preference: checkpoints on or off (saved). */
  toggleCheckpoints() {
    const c = this.core;
    if (!c) return;
    if (!c.checkpointDefs.size) { this.toast("This explainer has no checkpoints"); return; }
    c.setCheckpoints(!c.checkpointsOn);
    this.toast(c.checkpointsOn ? "Checkpoints on: playback pauses for a quick check after chapters" : "Checkpoints off");
  }
  toggleDev() { this.dev.hidden = !this.dev.hidden; this._renderDev(); }

  _syncOverlay() {
    const c = this.core;
    if (c && c.playing) this.started = true;
    this.playOverlay.hidden = !c || this.started;
    this.stageEl.classList.toggle("is-playing", !!c && c.playing);
  }
  _renderError() {
    const e = this.core?.stageError;
    this.errCard.hidden = !e;
    if (e) { this.errMsg.textContent = e.message; this.errStack.textContent = e.stack || "(no stack)"; }
  }
  _renderDev() {
    const c = this.core;
    if (!c) { this.dev.textContent = "legacy"; return; }
    const ms = c.frameMs == null ? "–" : c.frameMs.toFixed(2);
    this.dev.textContent = `${ms} ms/frame · clock: ${c.clock.source} · audio: ${c.clock.audioState}`;
  }

  /** @param {string} msg @param {{label:string, fn:() => void}} [action] */
  toast(msg, action) {
    this.toastEl.replaceChildren(h("span", {}, msg),
      action ? h("button", { class: "btn", type: "button", onclick: () => { action.fn(); this.toastEl.hidden = true; } }, action.label) : "");
    this.toastEl.hidden = false;
    clearTimeout(this._toastTimer);
    this._toastTimer = window.setTimeout(() => { this.toastEl.hidden = true; }, 6000);
  }

  // ---- Timeline lookups ----
  /** @param {string|null|undefined} id */
  chapterIndex(id) { return this.core ? this.core.chapters.findIndex((c) => c.id === id) : -1; }
  /** @param {string|null|undefined} id */
  chapterTitle(id) { const i = this.chapterIndex(id); return i >= 0 && this.core ? this.core.chapters[i].title : ""; }

  // ---- Notes ----
  async refreshNotes() {
    try { this.notes = await fetchNotes(this.slug); } catch { this.notes = []; }
    this.notes.sort((a, b) => a.t - b.t);
    if (this._alive) this._emit("notes");
  }
  /** @param {number} t @param {string} text */
  async addNote(t, text) {
    const n = await addNote(this.slug, t, text);
    if (n && n.id && !this.notes.some((x) => x.id === n.id)) { this.notes.push(n); this.notes.sort((a, b) => a.t - b.t); }
    this._emit("notes");
    return n;
  }
  /** @param {string} id @param {{text?:string, resolved?:boolean}} patch */
  async patchNote(id, patch) {
    const n = await patchNote(this.slug, id, patch);
    this.notes = this.notes.map((x) => (x.id === id ? { ...x, ...(n || patch) } : x));
    this._emit("notes");
  }
  /** @param {string} id */
  async deleteNote(id) {
    await deleteNote(this.slug, id);
    this.notes = this.notes.filter((x) => x.id !== id);
    this._emit("notes");
  }
  /** Unresolved notes, optionally for one chapter. @param {string|null} [chapter] */
  openNotes(chapter = null) { return this.notes.filter((n) => !n.resolved && (!chapter || n.chapter === chapter)); }

  destroy() {
    this._alive = false;
    for (const u of this._unsubs) u();
    document.removeEventListener("fullscreenchange", this._onFs);
    clearTimeout(this._toastTimer);
    if (this.core) { this.core.destroy(); if (/** @type {any} */ (window).xpPlayer === this.core) delete /** @type {any} */ (window).xpPlayer; }
    this.core = null;
    this.stageEl.remove();
  }
}
