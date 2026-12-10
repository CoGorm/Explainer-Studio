// Loads examples/how-tcp-handshake with a resolve hook for "xp:runtime/v1",
// renders the whole timeline on a fake canvas and checks it never throws,
// keeps save/restore balanced and keeps text inside the stage.
import { test } from "node:test";
import assert from "node:assert/strict";
import { register } from "node:module";
import { readFileSync, existsSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const runtime = pathToFileURL(here + "../index.js").href;
const pkg = here + "../../../../examples/how-tcp-handshake/";

const hook = `export async function resolve(spec, ctx, next) {
  if (spec === "xp:runtime/v1") return { url: ${JSON.stringify(runtime)}, shortCircuit: true };
  return next(spec, ctx);
}`;

test("example package renders every frame cleanly", { skip: !existsSync(pkg + "explainer.json") }, async () => {
  register("data:text/javascript," + encodeURIComponent(hook));
  const { mount, draw } = await import(runtime);
  const { fakeCanvas } = await import("./fake-canvas.js");
  const scene = (await import(pathToFileURL(pkg + "scene/index.js").href)).default;
  const manifest = JSON.parse(readFileSync(pkg + "explainer.json", "utf8"));
  const timeline = JSON.parse(readFileSync(pkg + "timeline.json", "utf8"));
  const canvas = fakeCanvas();
  const m = mount(scene, { canvas, manifest, timeline, dpr: 1 });
  for (let t = 0; t <= timeline.duration; t += 0.1) {
    m.render(t);
    assert.equal(canvas.g.depth, 0, `balanced at t=${t}`);
    for (const b of draw._textBoxes) {
      assert.ok(b.x >= 0 && b.y >= 0 && b.x + b.w <= 1280 && b.y + b.h <= 720, `text "${b.text}" off stage at t=${t.toFixed(1)}`);
      assert.ok(!b.overflow, `text "${b.text}" overflows at t=${t.toFixed(1)}`);
    }
  }

  // "Try it" checkpoint of why-three: drag step 3 onto step 2.
  const ch = timeline.chapters.find((c) => c.id === "why-three");
  const at = ch.end - 0.001;
  assert.equal(m.hasTry(at), true);
  const R = { x: 240, w: 800, h: 58, y: [168, 246, 324, 402] };
  const grab = { downX: 500, downY: R.y[2] + 20 };
  const steps = [
    [{}, false],
    [{ x: 500, y: R.y[2] + 20 }, false],                                         // hover
    [{ ...grab, down: true, x: 500, y: R.y[2] + 20 }, false],                    // pressed
    [{ ...grab, down: true, x: 500, y: R.y[1] + 20, moved: 78 }, false],         // dragged over step 2
    [{ ...grab, down: false, x: 500, y: R.y[1] + 20, moved: 78, clicks: 1 }, true], // dropped: done
    [{ ...grab, down: false, x: 500, y: R.y[2] + 40, moved: 20, clicks: 1 }, false], // dropped in place
    [{ downX: 100, downY: 100, x: 100, y: R.y[1] + 20, clicks: 1 }, false],     // press elsewhere
  ];
  for (const [input, want] of steps) {
    assert.equal(m.renderTry(at, input), want, JSON.stringify(input));
    assert.equal(canvas.g.depth, 0);
    for (const b of draw._textBoxes) assert.ok(b.x >= 0 && b.x + b.w <= 1280 && !b.overflow, `try text "${b.text}"`);
  }
});
