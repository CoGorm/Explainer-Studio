// App store: one shared EventSource('/api/events') plus small caches for the
// things several views show at once (library, folders, jobs). No DOM.
//
// Events dispatched on `store` (CustomEvent, detail as noted):
//   "library"  {slugs}   a package changed on disk (library list was refreshed first)
//   "folders"            folder list refreshed
//   "notes"    {slug}    notes of a package changed
//   "job"      job       a job changed (store.jobs updated first)
//   "jobs"               the jobs list changed in any way

import { fetchLibrary, fetchFolders, fetchJobs } from "./api.js";

/** @typedef {import("./api.js").Job} Job */
/** @typedef {import("./api.js").LibraryEntry} LibraryEntry */

const ACTIVE = new Set(["queued", "running"]);

class Store extends EventTarget {
  constructor() {
    super();
    /** @type {LibraryEntry[]} */ this.library = [];
    /** @type {string[]} */ this.folders = [];
    /** @type {Map<string, Job>} */ this.jobs = new Map();
    this.libraryLoaded = false;
    /** @type {string|null} */ this.libraryError = null;
    /** @type {EventSource|null} */ this.es = null;
    this._libTimer = 0;
  }

  /** @param {string} type @param {any} [detail] */
  _emit(type, detail) { this.dispatchEvent(new CustomEvent(type, { detail })); }

  /** Subscribe; returns an unsubscribe function. @param {string} type @param {(detail:any) => void} fn */
  on(type, fn) {
    const l = (/** @type {Event} */ e) => fn(/** @type {CustomEvent} */ (e).detail);
    this.addEventListener(type, l);
    return () => this.removeEventListener(type, l);
  }

  start() {
    if (this.es || typeof EventSource === "undefined") return;
    this.refreshLibrary().then(() => this._emit("library", { slugs: [] }));
    this.refreshJobs();
    const es = new EventSource("/api/events");
    this.es = es;
    let opened = false;
    es.addEventListener("open", () => {
      // After a reconnect we may have missed events: refresh everything.
      if (opened) { this.refreshLibrary(); this.refreshJobs(); }
      opened = true;
    });
    es.addEventListener("library", (e) => {
      let slugs = [];
      try { slugs = JSON.parse(/** @type {MessageEvent} */ (e).data).slugs || []; } catch { /* ignore */ }
      this.refreshLibrary().then(() => this._emit("library", { slugs }));
    });
    es.addEventListener("notes", (e) => {
      let slug = "";
      try { slug = JSON.parse(/** @type {MessageEvent} */ (e).data).slug || ""; } catch { /* ignore */ }
      this._emit("notes", { slug });
    });
    es.addEventListener("job", (e) => {
      try { this._putJob(JSON.parse(/** @type {MessageEvent} */ (e).data)); } catch { /* ignore */ }
    });
  }

  /** @param {Job} job */
  _putJob(job) {
    if (!job || !job.id) return;
    const prev = this.jobs.get(job.id);
    this.jobs.set(job.id, job);
    this._emit("job", job);
    this._emit("jobs");
    // A job that starts or ends changes the library's live badges; refresh soon.
    if (!prev || prev.state !== job.state) this._scheduleLibrary();
  }

  _scheduleLibrary() {
    clearTimeout(this._libTimer);
    this._libTimer = window.setTimeout(() => this.refreshLibrary().then(() => this._emit("library", { slugs: [] })), 300);
  }

  async refreshLibrary() {
    try {
      const [lib, folders] = await Promise.all([fetchLibrary(), fetchFolders().catch(() => this.folders)]);
      this.library = lib;
      this.folders = folders;
      this.libraryLoaded = true;
      this.libraryError = null;
      this._emit("folders");
    } catch (e) {
      this.libraryError = /** @type {Error} */ (e).message;
    }
  }

  async refreshJobs() {
    try {
      const list = await fetchJobs();
      this.jobs = new Map(list.map((j) => [j.id, j]));
      this._emit("jobs");
    } catch { /* jobs API missing: no jobs */ }
  }

  /** Jobs newest first. @returns {Job[]} */
  jobList() {
    return [...this.jobs.values()].sort((a, b) => (b.created || 0) - (a.created || 0));
  }
  /** @returns {Job[]} running first, then queued in FIFO order */
  activeJobs() {
    return this.jobList().filter((j) => ACTIVE.has(j.state))
      .sort((a, b) => (a.state === b.state ? (a.created || 0) - (b.created || 0) : a.state === "running" ? -1 : 1));
  }
  /** @param {string} slug @returns {Job[]} active jobs for a package */
  jobsFor(slug) { return this.activeJobs().filter((j) => j.slug === slug || j.params?.slug === slug); }

  /** @param {string} slug */
  entry(slug) { return this.library.find((e) => e.slug === slug) || null; }
}

export const store = new Store();
/** @param {Job} j */
export const isActive = (j) => ACTIVE.has(j.state);
