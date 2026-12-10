// Timeline helpers: types, client-side estimate, lookups, formatting.
// Pure functions, no DOM.

/**
 * @typedef {{id:string, chapter:string, start:number, speechEnd:number, end:number,
 *            audio?:string|null, text:string}} Cue
 * @typedef {{id:string, title:string, start:number, end:number}} Chapter
 * @typedef {{version:number, duration:number, hash?:string, narration:string|null,
 *            cues:Cue[], chapters:Chapter[], estimated?:boolean}} Timeline
 * @typedef {{id:string, text:string, say?:string, gapAfter?:number, minDur?:number}} ManifestCue
 * @typedef {{id:string, title:string, cues:ManifestCue[]}} ManifestChapter
 * @typedef {{format:string, slug:string, title:string, summary?:string,
 *            voice?:{engine?:string, voice?:string, pace?:number},
 *            chapters?:ManifestChapter[], legacy?:{entry:string}}} Manifest
 */

const round3 = (/** @type {number} */ x) => Math.round(x * 1000) / 1000;

/** Default silence after a cue's speech, seconds (CONTRACT section 2). */
export const DEFAULT_GAP = 0.35;
/** Estimated speech rate when there is no audio (CONTRACT section 3). */
export const CHARS_PER_SECOND = 15;

/**
 * Build a timeline from the manifest alone, the same way `xp build --engine none`
 * does: speech = max(chars / 15 / pace, 1), cue length = max(speech + gapAfter, minDur).
 * @param {Manifest} manifest
 * @returns {Timeline}
 */
export function estimateTimeline(manifest) {
  const pace = manifest?.voice?.pace && manifest.voice.pace > 0 ? manifest.voice.pace : 1;
  let t = 0;
  /** @type {Cue[]} */ const cues = [];
  /** @type {Chapter[]} */ const chapters = [];
  for (const ch of manifest?.chapters ?? []) {
    const chStart = t;
    for (const c of ch.cues ?? []) {
      const spoken = c.say ?? c.text ?? "";
      const speech = Math.max([...spoken].length / CHARS_PER_SECOND / pace, 1);
      const gap = typeof c.gapAfter === "number" ? c.gapAfter : DEFAULT_GAP;
      let len = speech + gap;
      if (typeof c.minDur === "number" && c.minDur > len) len = c.minDur;
      cues.push({
        id: c.id, chapter: ch.id, start: round3(t), speechEnd: round3(t + speech),
        end: round3(t + len), audio: null, text: c.text ?? "",
      });
      t = round3(t + len);
    }
    chapters.push({ id: ch.id, title: ch.title, start: round3(chStart), end: round3(t) });
  }
  return { version: 1, duration: round3(t), hash: "estimated", narration: null, cues, chapters, estimated: true };
}

/**
 * Index of the last item whose start <= t, or -1.
 * @param {{start:number}[]} list sorted by start
 * @param {number} t
 */
export function indexAt(list, t) {
  let lo = 0, hi = list.length - 1, ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (list[mid].start <= t + 1e-6) { ans = mid; lo = mid + 1; } else hi = mid - 1;
  }
  return ans;
}

/** @param {Timeline} tl @param {number} t */
export const chapterIndexAt = (tl, t) => indexAt(tl.chapters, t);
/** @param {Timeline} tl @param {number} t */
export const cueIndexAt = (tl, t) => indexAt(tl.cues, t);

/**
 * The cue whose [start, end) contains t (the last cue also at t == duration).
 * @param {Timeline} tl @param {number} t
 * @returns {Cue|null}
 */
export function activeCue(tl, t) {
  const i = cueIndexAt(tl, t);
  if (i < 0) return null;
  const c = tl.cues[i];
  if (t < c.end || (i === tl.cues.length - 1 && t <= tl.duration)) return c;
  return null;
}

/**
 * Format seconds as m:ss or h:mm:ss.
 * @param {number|null|undefined} s
 */
export function fmtTime(s) {
  if (s == null || !isFinite(s)) return "--:--";
  s = Math.max(0, Math.floor(s));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
  const ss = String(sec).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}
