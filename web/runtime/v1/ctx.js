// @ts-check
/**
 * Timeline lookup and the per-frame `ctx` object handed to chapter renders.
 * Everything here is a pure function of its inputs.
 * @module ctx
 */
import { ease } from "./ease.js";
import { theme } from "./theme.js";

/**
 * @typedef {{id: string, chapter: string, start: number, speechEnd: number, end: number, text: string}} CueInfo
 * @typedef {{id: string, title: string, start: number, end: number}} ChapterInfo
 * @typedef {{version?: number, duration: number, cues: any[], chapters: any[], narration?: string|null, hash?: string}} Timeline
 */

/** Characters per second used to estimate speech when there is no audio. */
export const EST_CPS = 15;
/** Default silence after a cue, seconds. */
export const DEFAULT_GAP = 0.35;

/**
 * Build an estimated timeline from a manifest, using the same rule as
 * `xp build --engine none`: speech = max(1, chars / 15) s,
 * end = start + max(speech + gapAfter, minDur).
 * Used by `mount` when no timeline is supplied.
 * @param {any} manifest
 * @returns {Timeline}
 */
export function estimateTimeline(manifest) {
  /** @type {any[]} */ const cues = [];
  /** @type {any[]} */ const chapters = [];
  let t = 0;
  for (const ch of (manifest && manifest.chapters) || []) {
    const cs = t;
    for (const c of ch.cues || []) {
      const text = c.say || c.text || "";
      const speech = Math.max(1, text.length / EST_CPS);
      const gap = c.gapAfter == null ? DEFAULT_GAP : c.gapAfter;
      const len = Math.max(speech + gap, c.minDur || 0);
      cues.push({ id: c.id, chapter: ch.id, start: round3(t), speechEnd: round3(t + speech),
        end: round3(t + len), audio: null, text: c.text || "" });
      t += len;
    }
    chapters.push({ id: ch.id, title: ch.title || ch.id, start: round3(cs), end: round3(t) });
  }
  return { version: 1, duration: round3(t), hash: "", narration: null, cues, chapters };
}

/** @param {number} x */
function round3(x) { return Math.round(x * 1000) / 1000; }

/**
 * Index cues by id.
 * @param {Timeline} timeline
 * @returns {Map<string, CueInfo>}
 */
export function indexCues(timeline) {
  /** @type {Map<string, CueInfo>} */
  const m = new Map();
  for (const c of (timeline && timeline.cues) || []) {
    m.set(c.id, Object.freeze({
      id: c.id, chapter: c.chapter, start: +c.start, speechEnd: +(c.speechEnd ?? c.end),
      end: +c.end, text: c.text ?? "",
    }));
  }
  return m;
}

/**
 * Pick the timeline chapter that renders at time t: the one whose
 * [start, end) contains t. The last chapter also renders at t == duration
 * (and beyond); the first chapter renders for t before its start. If t falls
 * in a gap, the last chapter that started before t is used.
 * @param {Timeline} timeline
 * @param {number} t
 * @returns {ChapterInfo|null}
 */
export function selectChapter(timeline, t) {
  const chs = (timeline && timeline.chapters) || [];
  if (!chs.length) return null;
  for (const c of chs) if (t >= c.start && t < c.end) return c;
  const last = chs[chs.length - 1];
  if (t >= last.end || t >= last.start) return last;
  if (t < chs[0].start) return chs[0];
  let pick = chs[0];
  for (const c of chs) if (c.start <= t) pick = c;
  return pick;
}

/**
 * @typedef {Object} ProgressOptions
 * @property {number} [from=0] seconds after the cue start at which to begin
 * @property {number} [dur=1]  seconds to go from 0 to 1
 * @property {(p:number)=>number} [ease=ease.inOut] easing applied to the result
 */

/**
 * Build the cue helper functions for one frame.
 * @param {Map<string, CueInfo>} cues
 * @param {number} t global time
 * @param {string} chapterId used in error messages
 */
export function cueHelpers(cues, t, chapterId) {
  /** @param {string} id @returns {CueInfo} */
  const cue = (id) => {
    const c = cues.get(id);
    if (!c) {
      throw new Error(`xp runtime: unknown cue id "${id}" (used in chapter "${chapterId}"). ` +
        `Check the cue ids in explainer.json and rebuild timeline.json.`);
    }
    return c;
  };
  return {
    cue,
    /** @param {string} id */
    since: (id) => t - cue(id).start,
    /** @param {string} id @param {ProgressOptions} [o] */
    progress: (id, o = {}) => {
      const from = o.from ?? 0, dur = o.dur ?? 1, fn = o.ease ?? ease.inOut;
      const s = t - (cue(id).start + from);
      const raw = dur <= 0 ? (s >= 0 ? 1 : 0) : Math.min(1, Math.max(0, s / dur));
      return fn(raw);
    },
    /** @param {string} id */
    active: (id) => { const c = cue(id); return c.start <= t && t < c.end; },
    /** @param {string} id */
    after: (id) => t >= cue(id).start,
    /** @param {string} a @param {string} b */
    between: (a, b) => cue(a).start <= t && t < cue(b).end,
  };
}

/**
 * Build the full ctx object for a chapter render.
 * @param {{g: CanvasRenderingContext2D, t: number, chapter: ChapterInfo, cues: Map<string, CueInfo>,
 *   shared: any, state: any, manifest: any, timeline: Timeline}} o
 */
export function makeCtx(o) {
  const { g, t, chapter, cues, shared, state, manifest, timeline } = o;
  return {
    g, w: 1280, h: 720, t, local: t - chapter.start,
    chapter: Object.freeze({ id: chapter.id, title: chapter.title, start: chapter.start, end: chapter.end }),
    shared, state, theme, manifest, timeline,
    ...cueHelpers(cues, t, chapter.id),
  };
}
