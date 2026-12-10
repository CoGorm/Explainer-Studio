// Stage document logic: runs inside <iframe sandbox="allow-scripts">.
// Loads the package's scene and the runtime, then renders frames on request
// from the player (CONTRACT section 5). Every error is reported to the player
// as {type:"xp:error"} and never escapes.

/** @typedef {{render(t:number):void, renderTry(t:number, input:any):boolean, toStage(x:number, y:number):[number, number],
 *   resize(w:number,h:number):void, destroy():void}} SceneHandle */

const canvas = /** @type {HTMLCanvasElement} */ (document.getElementById("stage"));
const slug = new URLSearchParams(location.search).get("slug") || "";

/** Opaque origin: the parent's origin can't be named, so "*" it is. @param {any} msg */
const post = (msg) => window.parent.postMessage(msg, "*");

let lastErr = "", lastErrAt = 0;
/** @param {unknown} err @param {string} [prefix] */
function reportError(err, prefix = "") {
  const e = /** @type {any} */ (err);
  const message = prefix + (e && e.message ? String(e.message) : String(e));
  const stack = e && e.stack ? String(e.stack) : "";
  const now = performance.now();
  // Render errors repeat every frame: post each distinct message, repeats at most every 2 s.
  if (message === lastErr && now - lastErrAt < 2000) return;
  lastErr = message; lastErrAt = now;
  post({ type: "xp:error", message, stack });
}

window.addEventListener("error", (e) => reportError(e.error || e.message));
window.addEventListener("unhandledrejection", (e) => reportError(e.reason, "Unhandled rejection: "));

/** @type {any} */ let scene = null;
/** @type {any} */ let mount = null;
/** @type {SceneHandle|null} */ let handle = null;
/** @type {number|null} */ let pendingT = null;
/** @type {number|null} */ let lastT = null;
let renderMs = 0, renderCount = 0;

// "Try it" checkpoint (CONTRACT section 5): while active, the stage takes
// pointer input and draws the chapter's tryIt frame at the paused t.
let tryActive = false, tryDone = false;
/** @type {{x:number|null,y:number|null,down:boolean,downX:number|null,downY:number|null,clicks:number,moved:number}} */
let input = freshInput();
function freshInput() { return { x: null, y: null, down: false, downX: null, downY: null, clicks: 0, moved: 0 }; }

/** @param {number} t */
function render(t) {
  lastT = t;
  if (!handle) { pendingT = t; return; }
  const t0 = performance.now();
  try {
    if (tryActive) {
      const done = handle.renderTry(t, input);
      if (done && !tryDone) { tryDone = true; post({ type: "xp:try-done" }); }
    } else {
      handle.render(t);
    }
  } catch (err) { reportError(err, "Render error: "); }
  renderMs += performance.now() - t0;
  renderCount++;
}

/** @param {boolean} active @param {number} [t] */
function setTry(active, t) {
  tryActive = active;
  tryDone = false;
  input = freshInput();
  canvas.style.cursor = active ? "crosshair" : "";
  canvas.style.touchAction = active ? "none" : "";
  if (typeof t === "number") render(t);
  else if (lastT != null) render(lastT);
}

/** @param {PointerEvent} e @returns {[number, number]} */
function stagePoint(e) {
  const r = canvas.getBoundingClientRect();
  return handle ? handle.toStage(e.clientX - r.left, e.clientY - r.top) : [0, 0];
}
/** @param {PointerEvent} e */
function onPointer(e) {
  if (!tryActive || !handle || !e.isPrimary) return;
  const [x, y] = stagePoint(e);
  if (e.type === "pointerdown") {
    try { canvas.setPointerCapture(e.pointerId); } catch { /* ignore */ }
    input = { ...input, x, y, down: true, downX: x, downY: y };
  } else if (e.type === "pointermove") {
    const moved = input.down && input.x != null && input.y != null ? Math.hypot(x - input.x, y - input.y) : 0;
    input = { ...input, x, y, moved: input.moved + moved };
  } else if (input.down) { // pointerup / pointercancel
    input = { ...input, x, y, down: false, clicks: input.clicks + (e.type === "pointerup" ? 1 : 0) };
  } else return;
  e.preventDefault();
  if (lastT != null) render(lastT);
}
for (const type of ["pointerdown", "pointermove", "pointerup", "pointercancel"]) {
  canvas.addEventListener(type, /** @type {EventListener} */ (onPointer));
}

async function load() {
  if (!/^[a-z0-9-]+$/i.test(slug)) throw new Error(`Invalid slug: "${slug}"`);
  const [sceneMod, runtime] = await Promise.all([
    import(`/p/${slug}/scene/index.js`).catch((e) => { throw wrap(e, `Could not load /p/${slug}/scene/index.js: `); }),
    import("xp:runtime/v1").catch((e) => { throw wrap(e, "Could not load the runtime (xp:runtime/v1): "); }),
  ]);
  scene = sceneMod.default;
  mount = runtime.mount;
  if (!scene) throw new Error("scene/index.js has no default export (expected `export default defineScene({...})`)");
  if (typeof mount !== "function") throw new Error("The runtime does not export mount()");
  post({ type: "xp:ready" });
}

/** @param {any} e @param {string} prefix */
function wrap(e, prefix) {
  const w = new Error(prefix + (e && e.message ? e.message : String(e)));
  w.stack = e && e.stack ? String(e.stack) : w.stack;
  return w;
}

/** @param {any} manifest @param {any} timeline */
async function init(manifest, timeline) {
  if (!scene || !mount) return;
  try { handle?.destroy(); } catch (err) { reportError(err); }
  handle = null;
  try {
    handle = await mount(scene, { canvas, manifest, timeline });
  } catch (err) {
    handle = null;
    reportError(err, "Scene setup failed: ");
    return;
  }
  try { handle?.resize(canvas.clientWidth, canvas.clientHeight); } catch (err) { reportError(err, "Resize error: "); }
  if (pendingT != null) { const t = pendingT; pendingT = null; render(t); }
}

window.addEventListener("message", (e) => {
  if (e.source !== window.parent) return;
  const m = e.data;
  if (!m || typeof m.type !== "string") return;
  switch (m.type) {
    case "xp:init": init(m.manifest, m.timeline); break;
    case "xp:frame": if (typeof m.t === "number") render(m.t); break;
    case "xp:try": setTry(!!m.active, typeof m.t === "number" ? m.t : undefined); break;
    case "xp:resize":
      if (!handle) break;
      try { handle.resize(m.w, m.h); } catch (err) { reportError(err, "Resize error: "); }
      if (lastT != null) render(lastT); // resizing clears the canvas
      break;
  }
});

setInterval(() => {
  if (renderCount) {
    post({ type: "xp:stats", frameMs: renderMs / renderCount });
    renderMs = 0; renderCount = 0;
  }
}, 1000);

load().catch((err) => reportError(err));
