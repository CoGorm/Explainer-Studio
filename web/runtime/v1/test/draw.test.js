import { test } from "node:test";
import assert from "node:assert/strict";
import { draw } from "../draw.js";
import { fakeContext, count } from "./fake-canvas.js";

test("pure helpers: lerp, clamp, mix, along, typewriter", () => {
  assert.equal(draw.lerp(10, 20, 0.25), 12.5);
  assert.equal(draw.clamp(5), 1);
  assert.equal(draw.clamp(-5), 0);
  assert.equal(draw.clamp(5, 0, 10), 5);
  assert.equal(draw.mix("#000000", "#ffffff", 0.5), "#808080");
  assert.equal(draw.mix("#f00", "#00f", 0), "#ff0000");
  assert.equal(draw.mix("#f00", "#00f", 1), "#0000ff");
  assert.equal(draw.mix("#102030", "#102030", 0.7), "#102030");
  assert.throws(() => draw.mix("red", "#000", 0.5), /hex/);
  assert.deepEqual(draw.along([[0, 0], [10, 0], [10, 10]], 0.5), [10, 0]);
  assert.deepEqual(draw.along([[0, 0], [10, 0], [10, 10]], 0.75), [10, 5]);
  assert.deepEqual(draw.along([{ x: 0, y: 0 }, { x: 0, y: 8 }], 2), [0, 8]);
  assert.equal(draw.typewriter("hello", 0), "");
  assert.equal(draw.typewriter("hello", 0.4), "he");
  assert.equal(draw.typewriter("hello", 1), "hello");
  assert.equal(draw.typewriter("hello", 3), "hello");
});

test("curvePoints bends left of travel for positive curve", () => {
  const pts = draw.curvePoints([0, 100], [200, 100], 80);
  const mid = draw.along(pts, 0.5);
  assert.ok(mid[1] < 100, "bends upwards for a left-to-right arrow");
  assert.equal(draw.curvePoints([0, 0], [1, 1]).length, 2);
});

const smoke = {
  box: (g) => draw.box(g, { x: 10, y: 10, w: 200, h: 80, label: "Host", sub: "a secondary line", alpha: 0.5 }),
  boxTop: (g) => draw.box(g, { x: 10, y: 10, w: 200, h: 80, label: "Container", labelPos: "top", dash: [4, 4], shadow: false }),
  label: (g) => draw.label(g, "hi", { x: 5, y: 5 }),
  arrow: (g) => draw.arrow(g, { from: [0, 0], to: [300, 0], progress: 0.7, curve: 40, label: "SYN", dash: [6, 6] }),
  line: (g) => draw.line(g, { from: [0, 0], to: [10, 10], progress: 0.5 }),
  circle: (g) => draw.circle(g, { x: 50, y: 50, r: 10, label: "1" }),
  path: (g) => draw.path(g, { points: [[0, 0], [50, 20], [100, 0]], smooth: true, progress: 0.6, fill: "#eeeeee" }),
  pathClosed: (g) => draw.path(g, { points: [[0, 0], [50, 20], [100, 0]], closed: true }),
  packet: (g) => draw.packet(g, { path: [[0, 0], [100, 0]], p: 0.5, label: "ACK" }),
  packetDot: (g) => draw.packet(g, { path: { from: [0, 0], to: [100, 0], curve: 20 }, p: 0.3 }),
  highlight: (g) => draw.highlight(g, { x: 0, y: 0, w: 50, h: 20, pulse: 1.3 }),
  codeBlock: (g) => draw.codeBlock(g, { x: 0, y: 0, w: 500, title: "a.js", lineNumbers: true, highlightLine: 1, reveal: 0.6,
    lines: ['const x = "str"; // note', "return 42;", "# comment"] }),
  grid: (g) => draw.grid(g, { step: 80, major: 4 }),
  pill: (g) => draw.pill(g, "tag", { x: 100, y: 100 }),
  fade: (g) => draw.fade(g, 0.5, () => draw.box(g, { x: 0, y: 0, w: 10, h: 10 })),
};

for (const [name, fn] of Object.entries(smoke)) {
  test(`draw.${name} draws and does not leak canvas state`, () => {
    const g = fakeContext();
    g.globalAlpha = 1;
    fn(g);
    assert.equal(g.depth, 0, "save/restore balanced");
    assert.equal(g.globalAlpha, 1, "alpha restored");
    assert.ok(count(g, "fill") + count(g, "stroke") + count(g, "fillText") + count(g, "fillRect") > 0, "something drawn");
  });
}

test("alpha 0 draws nothing", () => {
  const g = fakeContext();
  draw.box(g, { x: 0, y: 0, w: 10, h: 10, label: "x", alpha: 0 });
  draw.arrow(g, { from: [0, 0], to: [10, 0], alpha: 0 });
  draw.label(g, "x", { alpha: 0 });
  draw.fade(g, 0, () => draw.box(g, { x: 0, y: 0, w: 10, h: 10 }));
  assert.equal(count(g, "fill") + count(g, "stroke") + count(g, "fillText"), 0);
});

test("alpha multiplies with the current globalAlpha", () => {
  const g = fakeContext();
  g.globalAlpha = 0.5;
  draw.circle(g, { x: 0, y: 0, alpha: 0.5 });
  assert.ok(g.calls.some((c) => c[0] === "set" && c[1] === "globalAlpha" && c[2] === 0.25));
});

test("label returns its box, wraps on maxWidth and records text boxes", () => {
  const g = fakeContext();
  draw._beginFrame(null);
  const b = draw.label(g, "abcd", { x: 100, y: 50, size: 20, align: "center" });
  assert.equal(b.w, 4 * 20 * 0.55);
  assert.equal(b.x, 100 - b.w / 2);
  assert.equal(b.h, 25);
  assert.equal(b.y, 50 - 12.5);
  const top = draw.label(g, "x", { x: 0, y: 10, size: 20, baseline: "top" });
  assert.equal(top.y, 10);
  const wrapped = draw.label(g, "one two three four", { x: 0, y: 0, size: 10, maxWidth: 40 });
  assert.ok(wrapped.h > 12.5 * 2 && wrapped.w <= 40);
  assert.equal(draw._textBoxes.length, 3);
  assert.equal(draw._textBoxes[0].text, "abcd");
  draw._beginFrame(null);
  assert.equal(draw._textBoxes.length, 0);
});

test("label reports overflow when a single word is wider than maxWidth", () => {
  const g = fakeContext();
  draw._beginFrame(null);
  draw.label(g, "unbreakableword", { size: 20, maxWidth: 30 });
  assert.equal(draw._textBoxes[0].overflow, true);
});

test("packet outside 0..1 draws nothing and returns null", () => {
  const g = fakeContext();
  assert.equal(draw.packet(g, { path: [[0, 0], [10, 0]], p: -0.1 }), null);
  assert.equal(draw.packet(g, { path: [[0, 0], [10, 0]], p: 1.1 }), null);
  assert.equal(g.calls.length, 0);
  assert.deepEqual(draw.packet(g, { path: [[0, 0], [10, 0]], p: 0.5, trail: 0 }), [5, 0]);
});

test("codeBlock height and partial reveal", () => {
  const g = fakeContext();
  const r = draw.codeBlock(g, { x: 0, y: 0, w: 300, lines: ["aaaa", "bbbb"], size: 10, pad: 10, lineHeight: 2, reveal: 0.5 });
  assert.equal(r.h, 10 * 2 + 2 * 20);
  const texts = g.calls.filter((c) => c[0] === "fillText").map((c) => c[1]).join("");
  assert.equal(texts, "aaaa");
});
