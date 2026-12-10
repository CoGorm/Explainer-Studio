// @ts-check
/**
 * defineScene / defineChapter: light validation and freezing of scene modules.
 * @module scene
 */

/**
 * @typedef {Object} Stage
 * @property {number} w always 1280
 * @property {number} h always 720
 */

/**
 * @typedef {Object} ChapterDef
 * @property {string} id chapter id from explainer.json
 * @property {(stage: Stage, shared: any) => any} [setup] runs once; its return value is ctx.state
 * @property {(t: number, ctx: any) => void} render draws one frame; must be a pure function of t
 * @property {TryIt} [tryIt] interactive "try it" checkpoint at the chapter's end (see API.md)
 */

/**
 * Pointer state for a "try it" checkpoint, in logical stage units (1280 x 720).
 * @typedef {Object} TryInput
 * @property {number|null} x pointer x, or null before the pointer has entered the stage
 * @property {number|null} y pointer y, or null before the pointer has entered the stage
 * @property {boolean} down the primary button or a touch is pressed
 * @property {number|null} downX where the current (or last) press started
 * @property {number|null} downY where the current (or last) press started
 * @property {number} clicks completed presses so far
 * @property {number} moved total pointer travel while pressed
 */

/**
 * @typedef {Object} TryIt
 * @property {(t: number, ctx: any, input: TryInput) => void} render draws the interactive frame; a pure function of (t, input)
 * @property {(input: TryInput, ctx: any) => boolean} [done] true once the viewer has done the task
 */

/**
 * @typedef {Object} SharedDef
 * @property {(stage: Stage) => any} [setup] runs once; its return value is ctx.shared
 */

/**
 * Declare one chapter module.
 * @param {ChapterDef} def
 * @returns {Readonly<ChapterDef>}
 */
export function defineChapter(def) {
  if (!def || typeof def !== "object") throw new Error("xp runtime: defineChapter() expects an object");
  if (typeof def.id !== "string" || !/^[a-z0-9-]+$/.test(def.id)) {
    throw new Error(`xp runtime: defineChapter() needs an id matching [a-z0-9-]+, got ${JSON.stringify(def.id)}`);
  }
  if (typeof def.render !== "function") throw new Error(`xp runtime: chapter "${def.id}" has no render(t, ctx) function`);
  if (def.setup != null && typeof def.setup !== "function") throw new Error(`xp runtime: chapter "${def.id}" setup must be a function`);
  if (def.tryIt != null) {
    if (typeof def.tryIt !== "object" || typeof def.tryIt.render !== "function") {
      throw new Error(`xp runtime: chapter "${def.id}" tryIt needs a render(t, ctx, input) function`);
    }
    if (def.tryIt.done != null && typeof def.tryIt.done !== "function") throw new Error(`xp runtime: chapter "${def.id}" tryIt.done must be a function`);
  }
  return Object.freeze({ ...def, kind: "xp-chapter" });
}

/**
 * Compose the scene from the shared module and the chapter modules.
 * @param {{shared?: SharedDef, chapters: ChapterDef[]}} def
 */
export function defineScene(def) {
  if (!def || !Array.isArray(def.chapters)) throw new Error("xp runtime: defineScene() expects { shared, chapters: [...] }");
  const seen = new Set();
  for (const c of def.chapters) {
    if (!c || typeof c.render !== "function") throw new Error("xp runtime: defineScene() got a chapter without render(); wrap chapters in defineChapter()");
    if (seen.has(c.id)) throw new Error(`xp runtime: chapter id "${c.id}" is listed twice in defineScene()`);
    seen.add(c.id);
  }
  return Object.freeze({ kind: "xp-scene", shared: def.shared ?? {}, chapters: Object.freeze(def.chapters.slice()) });
}
