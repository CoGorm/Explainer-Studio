// PlayerCore: playback logic for one xp/1 package, with no DOM layout
// knowledge. It combines the MasterClock, the StageBridge and the timeline,
// runs the frame loop, and remembers positions. Views subscribe to events and
// call its methods.
//
// Events (all plain Events unless noted; read state from the core):
//   "tick"        every animation frame (t may be unchanged when paused)
//   "state"       play/pause/rate/volume/mute/captions changed
//   "chapter"     current chapter index changed
//   "cue"         current cue index changed
//   "stage"       stage became ready or was reloaded
//   "stage-error" stage reported an error (core.stageError)
//   "stats"       new frame-time sample (core.frameMs)
//   "audio"       audio state changed (core.clock.audioState)
//   "pause"       playback paused or ended (handy for persisting deep links)
//   "checkpoint"  an end-of-chapter checkpoint opened, closed or was done (core.checkpoint)

import { MasterClock } from "./clock.js";
import { StageBridge } from "./bridge.js";
import { estimateTimeline, chapterIndexAt, cueIndexAt, activeCue } from "./timeline.js";

/** @typedef {import("./timeline.js").Timeline} Timeline */
/** @typedef {import("./timeline.js").Manifest} Manifest */

export const RATES = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];
const PREFS_KEY = "xp.prefs";
const posKey = (/** @type {string} */ slug) => `xp.pos.${slug}`;

/** @returns {{volume:number, muted:boolean, captions:boolean, rate:number, checkpoints:boolean}} */
export function loadPrefs() {
  const d = { volume: 1, muted: false, captions: true, rate: 1, checkpoints: true };
  try { return { ...d, ...JSON.parse(localStorage.getItem(PREFS_KEY) || "{}") }; } catch { return d; }
}
/** @param {object} p */
function savePrefs(p) { try { localStorage.setItem(PREFS_KEY, JSON.stringify(p)); } catch { /* ignore */ } }

/** @param {string} slug @returns {number|null} saved position in seconds */
export function loadPosition(slug) {
  try {
    const v = JSON.parse(localStorage.getItem(posKey(slug)) || "null");
    return v && typeof v.t === "number" ? v.t : null;
  } catch { return null; }
}
/** @param {string} slug @param {number} t @param {string|null} [chapter] */
function savePosition(slug, t, chapter = null) {
  try { localStorage.setItem(posKey(slug), JSON.stringify({ t: Math.round(t * 1000) / 1000, chapter, at: Date.now() })); } catch { /* ignore */ }
}

/**
 * Every saved position, most recent first (for "Continue watching").
 * @returns {{slug:string, t:number, chapter:string|null, at:number}[]}
 */
export function allPositions() {
  /** @type {{slug:string, t:number, chapter:string|null, at:number}[]} */
  const out = [];
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (!k || !k.startsWith("xp.pos.")) continue;
      const v = JSON.parse(localStorage.getItem(k) || "null");
      if (v && typeof v.t === "number") out.push({ slug: k.slice(7), t: v.t, chapter: v.chapter ?? null, at: v.at || 0 });
    }
  } catch { /* ignore */ }
  return out.sort((a, b) => b.at - a.at);
}

export class PlayerCore extends EventTarget {
  /**
   * @param {{slug:string, manifest:Manifest, timeline:Timeline|null, stageHost:HTMLElement,
   *          startAt?:number}} opts
   */
  constructor({ slug, manifest, timeline, stageHost, startAt = 0 }) {
    super();
    this.slug = slug;
    this.manifest = manifest;
    /** True when the package is not built and the timeline is estimated client-side. */
    this.estimated = !timeline;
    /** @type {Timeline} */
    this.timeline = timeline || estimateTimeline(manifest);
    const prefs = loadPrefs();
    this.prefs = prefs;
    this.captions = prefs.captions;
    this.volume = prefs.volume;
    this.muted = prefs.muted;
    /** @type {{message:string, stack:string}|null} */ this.stageError = null;
    /** @type {number|null} */ this.frameMs = null;
    this.chapterIndex = -1;
    this.cueIndex = -1;

    // ---- End-of-chapter checkpoints (explainer.json chapters[].checkpoint) ----
    /** @type {Map<string, any>} chapter id -> checkpoint */
    this.checkpointDefs = new Map();
    for (const c of manifest.chapters || []) if (c && c.checkpoint) this.checkpointDefs.set(c.id, c.checkpoint);
    /** Viewer preference (saved). */
    this.checkpointsOn = prefs.checkpoints !== false;
    /** Set by the view: Studio turns checkpoints off while editing. */
    this.checkpointsAllowed = true;
    /** The open checkpoint, if any. @type {{chapter:string, title:string, def:any, at:number, end:number, done:boolean}|null} */
    this.checkpoint = null;

    const base = `/p/${encodeURIComponent(slug)}/`;
    this.clock = new MasterClock({
      duration: this.timeline.duration,
      audioSrc: this.timeline.narration ? base + this.timeline.narration : null,
    });
    this.clock.setVolume(this.volume);
    this.clock.setMuted(this.muted);
    this.clock.setRate(RATES.includes(prefs.rate) ? prefs.rate : 1);
    this.clock.seek(startAt);
    this.clock.addEventListener("state", () => this._emit("state"));
    this.clock.addEventListener("audio", () => this._emit("audio"));
    this.clock.addEventListener("ended", () => { this._dirty = true; this._persist(); this._emit("pause"); });

    this.bridge = new StageBridge(stageHost, `/stage.html?slug=${encodeURIComponent(slug)}`);
    this.bridge.addEventListener("ready", () => {
      this.stageError = null;
      this.bridge.init(this.manifest, this.timeline);
      if (this.checkpoint && this.checkpoint.def.kind === "try") this.bridge.tryMode(true, this.checkpoint.at);
      this._dirty = true;
      this._emit("stage");
    });
    this.bridge.addEventListener("error", (e) => {
      const d = /** @type {CustomEvent} */ (e).detail;
      // Keep the first error of a burst; render errors repeat every frame.
      if (!this.stageError || this.stageError.message !== d.message) {
        this.stageError = d;
        this._emit("stage-error");
      }
    });
    this.bridge.addEventListener("stats", (e) => {
      this.frameMs = /** @type {CustomEvent} */ (e).detail.frameMs;
      this._emit("stats");
    });
    this.bridge.addEventListener("resize", () => { this._dirty = true; });
    this.bridge.addEventListener("try-done", () => {
      if (this.checkpoint && !this.checkpoint.done) { this.checkpoint.done = true; this._emit("checkpoint"); }
    });

    this._dirty = true;
    this._lastSave = 0;
    this._raf = 0;
    this._destroyed = false;
    this._loop = this._loop.bind(this);
    this._onHide = () => this._persist();
    window.addEventListener("pagehide", this._onHide);
    this._raf = requestAnimationFrame(this._loop);
    this._updateIndices(this.clock.t);
  }

  /** @param {string} name */
  _emit(name) { this.dispatchEvent(new Event(name)); }

  get t() { return this.clock.t; }
  get duration() { return this.timeline.duration; }
  get playing() { return this.clock.playing; }
  get rate() { return this.clock.rate; }
  get chapters() { return this.timeline.chapters; }
  get cues() { return this.timeline.cues; }
  /** Current cue for captions (whole span of the active cue). */
  get activeCue() { return activeCue(this.timeline, this.t); }

  _loop() {
    if (this._destroyed) return;
    const wasPlaying = this.clock.playing;
    const prevT = this.clock.t;
    let t = this.clock.tick();
    if (wasPlaying && this._checkCrossing(prevT, t)) t = this.clock.t;
    if (wasPlaying || this._dirty) {
      this.bridge.frame(t, this.clock.playing, this.clock.rate);
      this._dirty = false;
    }
    this._updateIndices(t);
    if (this.clock.playing && performance.now() - this._lastSave > 5000) this._persist();
    this._emit("tick");
    this._raf = requestAnimationFrame(this._loop);
  }

  /** @param {number} t */
  _updateIndices(t) {
    const ci = chapterIndexAt(this.timeline, t);
    if (ci !== this.chapterIndex) { this.chapterIndex = ci; this._emit("chapter"); }
    const qi = cueIndexAt(this.timeline, t);
    if (qi !== this.cueIndex) { this.cueIndex = qi; this._emit("cue"); }
  }

  /** Are checkpoints shown right now? */
  get checkpointsActive() { return this.checkpointsOn && this.checkpointsAllowed && this.checkpointDefs.size > 0; }

  /**
   * Playback ran from prevT to t: open the checkpoint of a chapter whose end it crossed.
   * Only natural playback counts (seeks never open one).
   * @param {number} prevT @param {number} t @returns {boolean} opened
   */
  _checkCrossing(prevT, t) {
    if (this.checkpoint || !this.checkpointsActive || !(t > prevT)) return false;
    for (const ch of this.chapters) {
      const def = this.checkpointDefs.get(ch.id);
      if (def && prevT < ch.end && ch.end <= t + 1e-6 && prevT >= ch.start) { this._openCheckpoint(ch, def); return true; }
    }
    return false;
  }

  /** @param {{id:string, title:string, start:number, end:number}} ch @param {any} def */
  _openCheckpoint(ch, def) {
    // Hold on the chapter's last frame ([start, end) contains end - 1 ms).
    const at = Math.max(ch.start, ch.end - 0.001);
    this.clock.pause();
    this.clock.seek(at);
    this.checkpoint = { chapter: ch.id, title: ch.title, def, at, end: ch.end, done: false };
    if (def.kind === "try") this.bridge.tryMode(true, at);
    this._dirty = true;
    this._updateIndices(at);
    this._emit("checkpoint");
    this._emit("state");
  }

  /** Close the open checkpoint without moving. */
  _closeCheckpoint() {
    const cp = this.checkpoint;
    if (!cp) return null;
    this.checkpoint = null;
    if (cp.def.kind === "try") this.bridge.tryMode(false);
    this._dirty = true;
    this._emit("checkpoint");
    return cp;
  }

  /** Close the open checkpoint and play on from the chapter's end. */
  continueCheckpoint() {
    const cp = this._closeCheckpoint();
    if (!cp) return;
    this.clock.seek(cp.end);
    this._updateIndices(this.clock.t);
    if (cp.end < this.duration) this.clock.play();
    else { this._persist(); this._emit("pause"); }
    this._emit("tick");
  }

  /** Turn checkpoints on or off (saved). @param {boolean} on */
  setCheckpoints(on) {
    this.checkpointsOn = on;
    this.prefs.checkpoints = on; savePrefs(this.prefs);
    if (!this.checkpointsActive) this._closeCheckpoint();
    this._emit("state");
  }
  /** Studio turns checkpoints off while editing. @param {boolean} allowed */
  setCheckpointsAllowed(allowed) {
    this.checkpointsAllowed = allowed;
    if (!this.checkpointsActive) this._closeCheckpoint();
  }

  _persist() {
    this._lastSave = performance.now();
    const t = this.t;
    const end = t >= this.duration - 1;
    savePosition(this.slug, end ? 0 : t, end ? null : (this.chapters[this.chapterIndex]?.id ?? null));
  }

  play() {
    if (this.checkpoint) { this.continueCheckpoint(); return; }
    this.clock.play();
  }
  pause() {
    if (!this.clock.playing) return;
    this.clock.pause();
    this._persist();
    this._emit("pause");
  }
  toggle() { this.clock.playing ? this.pause() : this.play(); }

  /** @param {number} t */
  seek(t) {
    this._closeCheckpoint();
    this.clock.seek(t);
    this._dirty = true;
    this._updateIndices(this.clock.t);
    this._emit("tick");
    if (!this.clock.playing) this._persist();
  }
  /** @param {number} dt */
  seekBy(dt) { this.seek(this.t + dt); }

  /** Jump to the previous (-1) or next (+1) cue start. @param {number} dir */
  stepCue(dir) {
    const cues = this.cues, t = this.t;
    if (!cues.length) return;
    if (dir > 0) {
      const next = cues.find((c) => c.start > t + 0.01);
      this.seek(next ? next.start : this.duration);
    } else {
      // Within 0.3 s of a cue start, go to the one before it.
      let target = 0;
      for (const c of cues) { if (c.start < t - 0.3) target = c.start; else break; }
      this.seek(target);
    }
  }

  /** @param {number} i chapter index */
  jumpChapter(i) {
    const ch = this.chapters[i];
    if (ch) this.seek(ch.start);
  }
  /** @param {string} id */
  jumpChapterId(id) { this.jumpChapter(this.chapters.findIndex((c) => c.id === id)); }

  /** @param {number} r */
  setRate(r) {
    this.clock.setRate(r);
    this.prefs.rate = r; savePrefs(this.prefs);
  }
  /** @param {number} v 0..1 */
  setVolume(v) {
    this.volume = Math.max(0, Math.min(1, v));
    this.clock.setVolume(this.volume);
    if (this.volume > 0 && this.muted) this.setMuted(false);
    this.prefs.volume = this.volume; savePrefs(this.prefs);
    this._emit("state");
  }
  /** @param {boolean} m */
  setMuted(m) {
    this.muted = m;
    this.clock.setMuted(m);
    this.prefs.muted = m; savePrefs(this.prefs);
    this._emit("state");
  }
  toggleMute() { this.setMuted(!this.muted); }
  toggleCaptions() {
    this.captions = !this.captions;
    this.prefs.captions = this.captions; savePrefs(this.prefs);
    this._emit("state");
  }

  /** Recreate the stage iframe (after an error or a scene edit). */
  reloadStage() {
    this.stageError = null;
    this.bridge.reload();
    this._emit("stage");
  }

  destroy() {
    if (this._destroyed) return;
    this._persist();
    this._destroyed = true;
    cancelAnimationFrame(this._raf);
    window.removeEventListener("pagehide", this._onHide);
    this.bridge.destroy();
    this.clock.destroy();
  }
}
