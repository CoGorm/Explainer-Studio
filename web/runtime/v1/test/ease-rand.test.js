import { test } from "node:test";
import assert from "node:assert/strict";
import { ease } from "../ease.js";
import { rand } from "../rand.js";

test("easings hit 0 and 1 at the ends and clamp input", () => {
  for (const [name, fn] of Object.entries(ease)) {
    if (name === "step") continue;
    assert.equal(fn(0), 0, name);
    assert.equal(fn(1), 1, name);
    assert.equal(fn(-3), 0, name);
    assert.equal(fn(7), 1, name);
  }
});

test("linear, in, out, inOut are monotonic", () => {
  for (const name of ["linear", "in", "out", "inOut"]) {
    let prev = -1;
    for (let i = 0; i <= 100; i++) {
      const v = ease[name](i / 100);
      assert.ok(v >= prev, `${name} at ${i}`);
      prev = v;
    }
  }
  assert.ok(ease.in(0.5) < 0.5 && ease.out(0.5) > 0.5);
  assert.ok(Math.abs(ease.inOut(0.5) - 0.5) < 1e-12);
});

test("outBack and outElastic overshoot", () => {
  assert.ok([...Array(100).keys()].some((i) => ease.outBack(i / 100) > 1));
  assert.ok([...Array(100).keys()].some((i) => ease.outElastic(i / 100) > 1));
});

test("step(n) makes n levels", () => {
  const s = ease.step(4);
  assert.equal(s(0), 0);
  assert.equal(s(0.24), 0);
  assert.equal(s(0.25), 0.25);
  assert.equal(s(0.99), 0.75);
  assert.equal(s(1), 1);
  assert.equal(ease.step(0)(0.5), 0); // n is clamped to >= 1
});

test("rand is deterministic per seed and in [0, 1)", () => {
  const a = rand(42), b = rand(42), c = rand(43);
  const xs = Array.from({ length: 1000 }, () => a());
  const ys = Array.from({ length: 1000 }, () => b());
  assert.deepEqual(xs, ys);
  assert.notDeepEqual(xs.slice(0, 10), Array.from({ length: 10 }, () => c()));
  assert.ok(xs.every((x) => x >= 0 && x < 1));
  const mean = xs.reduce((s, x) => s + x, 0) / xs.length;
  assert.ok(Math.abs(mean - 0.5) < 0.05);
});

test("rand accepts string seeds", () => {
  assert.equal(rand("tcp")(), rand("tcp")());
  assert.notEqual(rand("tcp")(), rand("udp")());
});
