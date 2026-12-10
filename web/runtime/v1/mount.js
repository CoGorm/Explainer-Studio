// @ts-check
/**
 * mount(): attach a scene to a canvas and render frames as a pure function of t.
 * @module mount
 */
import { theme } from "./theme.js";
import { draw, roundRect } from "./draw.js";
import { estimateTimeline, indexCues, selectChapter, makeCtx } from "./ctx.js";

export const STAGE_W = 1280;
export const STAGE_H = 720;

/** Input before the viewer has touched the stage. */
const emptyInput = Object.freeze({ x: null, y: null, down: false, downX: null, downY: null, clicks: 0, moved: 0 });

/**
 * @typedef {Object} MountOptions
 * @property {HTMLCanvasElement} canvas
 * @property {any} manifest parsed explainer.json
 * @property {any} [timeline] parsed timeline.json; when null, timings are estimated from the manifest
 * @property {number} [dpr] device pixel ratio; defaults to the canvas window's devicePixelRatio or 1
 */

/**
 * @typedef {Object} Mounted
 * @property {(t: number) => void} render draw the frame at global time t (seconds)
 * @property {(w?: number, h?: number) => void} resize set the CSS size; defaults to canvas.clientWidth/Height. Re-renders the last frame.
 * @property {(t: number, input: import("./scene.js").TryInput) => boolean} renderTry draw the "try it" frame of the chapter at t
 *   (its tryIt.render, or plain render when it has none) and return tryIt.done(input, ctx)
 * @property {(t: number) => boolean} hasTry does the chapter at t define tryIt?
 * @property {(x: number, y: number) => [number, number]} toStage CSS pixels relative to the canvas -> logical stage units
 * @property {() => void} destroy stop rendering; further calls are no-ops
 */

/**
 * Mount a scene on a canvas.
 * @param {any} scene result of defineScene (or a module namespace whose default is one)
 * @param {MountOptions} opts
 * @returns {Mounted}
 */
export function mount(scene, opts) {
  if (scene && !scene.chapters && scene.default) scene = scene.default;
  if (!scene || !Array.isArray(scene.chapters)) throw new Error("xp runtime: mount() expects a scene from defineScene()");
  const { canvas, manifest } = opts;
  if (!canvas || typeof canvas.getContext !== "function") throw new Error("xp runtime: mount() needs { canvas }");
  const timeline = opts.timeline || estimateTimeline(manifest);
  const g = /** @type {CanvasRenderingContext2D} */ (canvas.getContext("2d"));
  const stage = Object.freeze({ w: STAGE_W, h: STAGE_H });
  const cues = indexCues(timeline);

  const sharedDef = scene.shared || {};
  const shared = typeof sharedDef.setup === "function" ? (sharedDef.setup(stage) ?? {}) : sharedDef;

  /** @type {Map<string, {def: any, state: any}>} */
  const chapters = new Map();
  for (const def of scene.chapters) {
    chapters.set(def.id, { def, state: typeof def.setup === "function" ? (def.setup(stage, shared) ?? {}) : {} });
  }
  /** @type {Map<string, string>} */
  const titles = new Map();
  for (const c of (manifest && manifest.chapters) || []) titles.set(c.id, c.title);

  let W = 0, H = 0, scale = 1, ox = 0, oy = 0, dpr = 1;
  let destroyed = false;
  /** @type {number|null} */ let lastT = null;
  /** @type {any} */ let lastInput = null;

  /** @param {number} [w] @param {number} [h] */
  function resize(w, h) {
    if (destroyed) return;
    const view = /** @type {any} */ (canvas).ownerDocument?.defaultView;
    dpr = opts.dpr ?? (view && view.devicePixelRatio) ?? 1;
    const cw = w ?? (canvas.clientWidth || canvas.width / dpr || STAGE_W);
    const ch = h ?? (canvas.clientHeight || canvas.height / dpr || STAGE_H);
    W = Math.max(1, Math.round(cw * dpr));
    H = Math.max(1, Math.round(ch * dpr));
    if (canvas.width !== W) canvas.width = W;
    if (canvas.height !== H) canvas.height = H;
    scale = Math.min(W / STAGE_W, H / STAGE_H);
    ox = (W - STAGE_W * scale) / 2;
    oy = (H - STAGE_H * scale) / 2;
    if (lastT != null) frame(lastT, lastInput);
  }

  /** @param {number} t */
  function render(t) { frame(t, null); }

  /** @param {number} t @param {any} input @returns {boolean} */
  function renderTry(t, input) { return frame(t, Object.freeze({ ...emptyInput, ...input })); }

  /** @param {number} t */
  function hasTry(t) {
    const info = selectChapter(timeline, Number(t) || 0);
    return !!(info && chapters.get(info.id)?.def.tryIt);
  }

  /** @param {number} x @param {number} y @returns {[number, number]} */
  function toStage(x, y) { return [(x * dpr - ox) / scale, (y * dpr - oy) / scale]; }

  /**
   * Draw one frame. With `input`, the chapter's tryIt draws it instead of render.
   * @param {number} t @param {any} input @returns {boolean} tryIt.done
   */
  function frame(t, input) {
    if (destroyed) return false;
    t = Number(t) || 0;
    lastT = t;
    lastInput = input;
    let done = false;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.globalAlpha = 1;
    g.fillStyle = theme.colors.bg;
    g.fillRect(0, 0, W, H);
    g.setTransform(scale, 0, 0, scale, ox, oy);
    draw._beginFrame([scale, ox, oy]);
    g.save();
    g.beginPath();
    g.rect(0, 0, STAGE_W, STAGE_H);
    g.clip();
    const info = selectChapter(timeline, t);
    if (info) {
      const entry = chapters.get(info.id);
      const title = info.title ?? titles.get(info.id) ?? info.id;
      const chapter = { id: info.id, title, start: +info.start, end: +info.end };
      if (entry) {
        const ctx = makeCtx({ g, t, chapter, cues, shared, state: entry.state, manifest, timeline });
        const tryIt = input ? entry.def.tryIt : null;
        g.save();
        try {
          if (tryIt) {
            tryIt.render(t, ctx, input);
            done = typeof tryIt.done === "function" && !!tryIt.done(input, ctx);
          } else {
            entry.def.render(t, ctx);
          }
        } finally { g.restore(); }
      } else {
        placeholder(g, title, `No scene module for chapter "${info.id}"`);
      }
    } else {
      placeholder(g, (manifest && manifest.title) || "Empty explainer", "The timeline has no chapters");
    }
    g.restore();
    return done;
  }

  resize();
  return {
    render,
    renderTry,
    hasTry,
    toStage,
    resize,
    destroy() { destroyed = true; chapters.clear(); },
  };
}

/** @param {CanvasRenderingContext2D} g @param {string} title @param {string} note */
function placeholder(g, title, note) {
  const w = 720, h = 220, x = (STAGE_W - w) / 2, y = (STAGE_H - h) / 2;
  g.save();
  roundRect(g, x, y, w, h, 18);
  g.fillStyle = theme.colors.panel;
  g.globalAlpha = 0.7;
  g.fill();
  g.globalAlpha = 1;
  g.setLineDash([8, 8]);
  g.lineWidth = 2;
  g.strokeStyle = theme.colors.grid;
  g.stroke();
  g.setLineDash([]);
  draw.label(g, title, { x: STAGE_W / 2, y: y + h / 2 - 18, align: "center", size: theme.size.title * 0.8, weight: 600, color: theme.colors.muted, maxWidth: w - 60 });
  draw.label(g, note, { x: STAGE_W / 2, y: y + h / 2 + 30, align: "center", size: theme.size.small, color: theme.colors.muted, maxWidth: w - 60 });
  g.restore();
}
