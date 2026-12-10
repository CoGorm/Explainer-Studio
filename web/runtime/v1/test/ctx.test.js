import { test } from "node:test";
import assert from "node:assert/strict";
import { cueHelpers, indexCues, selectChapter, estimateTimeline, makeCtx } from "../ctx.js";
import { ease } from "../ease.js";

const timeline = {
  version: 1, duration: 10,
  cues: [
    { id: "a-1", chapter: "a", start: 0, speechEnd: 1.5, end: 2, text: "one" },
    { id: "a-2", chapter: "a", start: 2, speechEnd: 3.6, end: 4, text: "two" },
    { id: "b-1", chapter: "b", start: 4, speechEnd: 9, end: 10, text: "three" },
  ],
  chapters: [
    { id: "a", title: "A", start: 0, end: 4 },
    { id: "b", title: "B", start: 4, end: 10 },
  ],
};
const cues = indexCues(timeline);

test("cue() returns the cue fields", () => {
  const h = cueHelpers(cues, 1, "a");
  assert.deepEqual({ ...h.cue("a-2") }, { id: "a-2", chapter: "a", start: 2, speechEnd: 3.6, end: 4, text: "two" });
});

test("unknown cue ids throw a clear error naming id and chapter", () => {
  const h = cueHelpers(cues, 1, "a");
  for (const fn of ["cue", "since", "progress", "active", "after"]) {
    assert.throws(() => h[fn]("nope"), (e) => e instanceof Error && e.message.includes('"nope"') && e.message.includes('"a"'));
  }
  assert.throws(() => h.between("a-1", "zzz"), /zzz/);
});

test("since / after / active / between", () => {
  const h = cueHelpers(cues, 2, "a");
  assert.equal(h.since("a-1"), 2);
  assert.equal(h.since("b-1"), -2);
  assert.equal(h.after("a-2"), true);
  assert.equal(h.after("b-1"), false);
  assert.equal(h.active("a-1"), false); // end is exclusive
  assert.equal(h.active("a-2"), true);  // start is inclusive
  assert.equal(h.between("a-1", "a-2"), true);
  assert.equal(cueHelpers(cues, 4, "b").between("a-1", "a-2"), false);
});

test("progress honours from, dur and ease (default inOut)", () => {
  const at = (t, o) => cueHelpers(cues, t, "a").progress("a-2", o);
  assert.equal(at(1.9), 0);
  assert.equal(at(2.5), ease.inOut(0.5));
  assert.equal(at(3.5), 1);
  assert.equal(at(2.5, { ease: ease.linear }), 0.5);
  assert.equal(at(3, { from: 0.5, dur: 2, ease: ease.linear }), 0.25);
  assert.equal(at(2.49, { from: 0.5, dur: 0 }), 0);
  assert.equal(at(2.5, { from: 0.5, dur: 0 }), 1);
});

test("selectChapter uses [start, end), last chapter also at duration", () => {
  const id = (t) => selectChapter(timeline, t)?.id;
  assert.equal(id(0), "a");
  assert.equal(id(3.999), "a");
  assert.equal(id(4), "b");
  assert.equal(id(10), "b");
  assert.equal(id(12), "b");
  assert.equal(id(-1), "a");
  assert.equal(selectChapter({ chapters: [] }, 1), null);
  const gap = { chapters: [{ id: "x", start: 0, end: 2 }, { id: "y", start: 3, end: 5 }] };
  assert.equal(selectChapter(gap, 2.5).id, "x");
});

test("estimateTimeline follows the 15 chars/s rule", () => {
  const m = { chapters: [
    { id: "c", title: "C", cues: [
      { id: "c-1", text: "x".repeat(30) },               // 2 s + 0.35
      { id: "c-2", text: "short", gapAfter: 0.1 },        // min 1 s + 0.1
      { id: "c-3", text: "x".repeat(15), minDur: 4 },     // minDur wins
    ] },
  ] };
  const tl = estimateTimeline(m);
  assert.deepEqual(tl.cues.map((c) => [c.start, c.end]), [[0, 2.35], [2.35, 3.45], [3.45, 7.45]]);
  assert.equal(tl.cues[0].speechEnd, 2);
  assert.equal(tl.duration, 7.45);
  assert.deepEqual(tl.chapters, [{ id: "c", title: "C", start: 0, end: 7.45 }]);
  assert.equal(tl.narration, null);
});

test("makeCtx exposes the contract fields", () => {
  const ctx = makeCtx({ g: {}, t: 5, chapter: timeline.chapters[1], cues, shared: { s: 1 }, state: { k: 2 }, manifest: {}, timeline });
  for (const k of ["g", "w", "h", "t", "local", "chapter", "shared", "state", "theme", "manifest", "timeline",
    "cue", "since", "progress", "active", "after", "between"]) assert.ok(k in ctx, k);
  assert.equal(ctx.local, 1);
  assert.equal(ctx.w, 1280);
  assert.equal(ctx.h, 720);
  assert.deepEqual({ ...ctx.chapter }, { id: "b", title: "B", start: 4, end: 10 });
});
