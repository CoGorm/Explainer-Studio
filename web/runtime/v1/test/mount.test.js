import { test } from "node:test";
import assert from "node:assert/strict";
import { mount, defineScene, defineChapter, draw } from "../index.js";
import { fakeCanvas, count } from "./fake-canvas.js";

const manifest = { title: "T", chapters: [
  { id: "a", title: "Chapter A", cues: [{ id: "a-1", text: "x".repeat(30) }] },
  { id: "b", title: "Chapter B", cues: [{ id: "b-1", text: "y".repeat(30) }] },
] };
const timeline = { version: 1, duration: 8, cues: [
  { id: "a-1", chapter: "a", start: 0, speechEnd: 3, end: 4, text: "x" },
  { id: "b-1", chapter: "b", start: 4, speechEnd: 7, end: 8, text: "y" },
], chapters: [{ id: "a", title: "Chapter A", start: 0, end: 4 }, { id: "b", title: "Chapter B", start: 4, end: 8 }] };

function makeScene(log) {
  const shared = { setup(stage) { log.push(["shared", stage.w, stage.h]); return { tag: "S" }; } };
  const a = defineChapter({
    id: "a",
    setup(stage, s) { log.push(["setup-a", s.tag]); return { st: "A" }; },
    render(t, ctx) {
      log.push(["render-a", t, ctx.local, ctx.chapter.id, ctx.state.st, ctx.shared.tag, ctx.progress("a-1", { dur: 2 })]);
      draw.label(ctx.g, "hello", { x: 10, y: 10 });
      ctx.g.save(); // a sloppy chapter that forgets to restore
    },
  });
  const b = defineChapter({ id: "b", render(t, ctx) { log.push(["render-b", t, ctx.local]); } });
  return defineScene({ shared, chapters: [b, a] });
}

test("mount runs setup once and renders the right chapter with global t", () => {
  const log = [];
  const canvas = fakeCanvas();
  const m = mount(makeScene(log), { canvas, manifest, timeline, dpr: 1 });
  m.render(1); m.render(1); m.render(5); m.render(8);
  assert.deepEqual(log.filter((l) => l[0] === "shared"), [["shared", 1280, 720]]);
  assert.equal(log.filter((l) => l[0] === "setup-a").length, 1);
  const ra = log.filter((l) => l[0] === "render-a");
  assert.deepEqual(ra[0], ["render-a", 1, 1, "a", "A", "S", 0.5]);
  assert.deepEqual(log.filter((l) => l[0] === "render-b"), [["render-b", 5, 1], ["render-b", 8, 4]]);
});

test("render clears to bg, is balanced even if a chapter leaks a save, and clears text boxes", () => {
  const log = [];
  const canvas = fakeCanvas();
  const m = mount(makeScene(log), { canvas, manifest, timeline, dpr: 1 });
  m.render(1);
  assert.equal(draw._textBoxes.length, 1);
  m.render(1);
  assert.equal(draw._textBoxes.length, 1, "cleared each frame");
  assert.ok(canvas.g.calls.some((c) => c[0] === "fillRect" && c[3] === 1280 && c[4] === 720));
  m.render(5);
  assert.equal(draw._textBoxes.length, 0);
});

test("resize: DPR and letterboxing", () => {
  const canvas = fakeCanvas(1000, 1000);
  const m = mount(makeScene([]), { canvas, manifest, timeline, dpr: 2 });
  assert.equal(canvas.width, 2000);
  assert.equal(canvas.height, 2000);
  m.render(1);
  const st = canvas.g.calls.filter((c) => c[0] === "setTransform").pop();
  const s = 2000 / 1280;
  assert.deepEqual(st.slice(1), [s, 0, 0, s, 0, (2000 - 720 * s) / 2]);
  m.resize(640, 360);
  assert.equal(canvas.width, 1280);
  assert.equal(canvas.height, 720);
});

test("chapters without a module get a placeholder card", () => {
  const scene = defineScene({ chapters: [defineChapter({ id: "a", render() {} })] });
  const canvas = fakeCanvas();
  const m = mount(scene, { canvas, manifest, timeline, dpr: 1 });
  draw._beginFrame(null);
  m.render(6);
  const texts = canvas.g.calls.filter((c) => c[0] === "fillText").map((c) => c[1]);
  assert.ok(texts.includes("Chapter B"));
});

test("missing timeline falls back to estimated timings", () => {
  const log = [];
  const m = mount(makeScene(log), { canvas: fakeCanvas(), manifest, timeline: null, dpr: 1 });
  m.render(2.5);   // a-1 lasts 2 + 0.35 s
  m.render(2.2);
  assert.deepEqual(log.filter((l) => l[0].startsWith("render")).map((l) => l[0]), ["render-b", "render-a"]);
});

test("unknown cue ids surface as errors from render", () => {
  const scene = defineScene({ chapters: [defineChapter({ id: "a", render(t, ctx) { ctx.since("ghost"); } })] });
  const m = mount(scene, { canvas: fakeCanvas(), manifest, timeline, dpr: 1 });
  assert.throws(() => m.render(1), /unknown cue id "ghost".*chapter "a"/);
});

test("destroy stops rendering", () => {
  const log = [];
  const m = mount(makeScene(log), { canvas: fakeCanvas(), manifest, timeline, dpr: 1 });
  m.destroy();
  m.render(1);
  assert.equal(log.filter((l) => l[0].startsWith("render")).length, 0);
});

test("defineChapter / defineScene validate input", () => {
  assert.throws(() => defineChapter({ id: "Bad Id", render() {} }), /id/);
  assert.throws(() => defineChapter({ id: "ok" }), /render/);
  const c = defineChapter({ id: "x", render() {} });
  assert.throws(() => defineScene({ chapters: [c, c] }), /twice/);
  assert.throws(() => defineScene({}), /chapters/);
});

test("tryIt: renderTry draws the interactive frame, reports done, and maps pointer coordinates", () => {
  const log = [];
  const a = defineChapter({
    id: "a",
    render(t) { log.push(["render", t]); },
    tryIt: {
      render(t, ctx, input) { log.push(["try", t, ctx.chapter.id, input.x, input.clicks]); },
      done(input) { return input.clicks >= 2; },
    },
  });
  const b = defineChapter({ id: "b", render(t) { log.push(["render-b", t]); } });
  const canvas = fakeCanvas(640, 720); // letterboxed: scale 0.5, oy = 180
  const m = mount(defineScene({ chapters: [a, b] }), { canvas, manifest, timeline, dpr: 1 });
  assert.equal(m.hasTry(3.99), true);
  assert.equal(m.hasTry(5), false);
  assert.equal(m.renderTry(3.99, {}), false);
  assert.deepEqual(log.at(-1), ["try", 3.99, "a", null, 0]);
  assert.equal(m.renderTry(3.99, { x: 100, clicks: 2 }), true);
  // A chapter without tryIt falls back to render and is never done.
  assert.equal(m.renderTry(5, { clicks: 9 }), false);
  assert.deepEqual(log.at(-1), ["render-b", 5]);
  // Resize re-renders the last frame with its input.
  m.renderTry(3.99, { x: 7 });
  m.resize(640, 720);
  assert.deepEqual(log.at(-1), ["try", 3.99, "a", 7, 0]);
  assert.deepEqual(m.toStage(320, 360), [640, 360]);
  assert.deepEqual(m.toStage(0, 180), [0, 0]);
  assert.throws(() => defineChapter({ id: "x", render() {}, tryIt: {} }), /tryIt needs a render/);
  assert.throws(() => defineChapter({ id: "x", render() {}, tryIt: { render() {}, done: 1 } }), /tryIt.done/);
});
