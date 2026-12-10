# Scene runtime v1 reference

Import everything from `"xp:runtime/v1"`:

```js
import { defineScene, defineChapter, draw, ease, theme, rand } from "xp:runtime/v1";
```

`mount` is also exported, but the player calls it; scenes never do.

The reference package `examples/how-tcp-handshake/` uses everything on this page.
Copy its structure when you start a new explainer.

---

## 1. Scene rules

These rules are checked by `xp validate` (layer 3) and by the runtime checks
(layer 4). A scene that breaks them is rejected.

1. **Render is a pure function of `t`.** `render(t, ctx)` must draw the same
   frame for the same `t`, whatever was rendered before. Never keep state
   between frames: no counters, no "last position" variables, no caches that
   change while rendering. The player seeks freely; the validator renders
   `t = 30`, then `t = 10`, and compares with a fresh `t = 10`.
2. **Only these imports:** `"xp:runtime/v1"` and relative `./something.js`.
3. **Forbidden:** `fetch`, `XMLHttpRequest`, `WebSocket`, `EventSource`, `eval`,
   `new Function`, `setTimeout`, `setInterval`, `requestAnimationFrame`, `Date`,
   `Math.random`, `document`, `window`, `globalThis`, `localStorage`,
   `sessionStorage`, `indexedDB`, `navigator`, `import(...)`, `importScripts`,
   `Worker`. Do not use these names for your own variables either. Use
   `rand(seed)` for randomness.
4. **A chapter file only uses its own cue ids** in `ctx.cue/since/progress/active/after/between("...")`.
   Pass cue ids as string literals, so the validator can check them.
5. **Time is relative to cues, never to absolute seconds.** Write
   `ctx.progress("hs-2", { from: 0.4, dur: 1.8 })`, not `t > 41`. Then a new
   voice or edited narration needs no animation changes.
6. **Stay on stage.** The stage is always 1280 x 720 logical pixels. Keep text
   inside it with a margin of about 40 px. Use sizes of at least 14 px.
7. `setup()` functions run once and must not depend on time. Put layout,
   precomputed geometry and seeded random positions there.

---

## 2. Package scene files

```
scene/index.js      composes chapters with defineScene
scene/shared.js     layout, colours and helpers used by several chapters
scene/ch-<id>.js    one chapter each, id = chapter id in explainer.json
```

### `defineScene({ shared, chapters })`

```js
// scene/index.js
import { defineScene } from "xp:runtime/v1";
import shared from "./shared.js";
import why from "./ch-why.js";
import handshake from "./ch-handshake.js";
export default defineScene({ shared, chapters: [why, handshake] });
```

- `shared` (optional): an object with `setup(stage)`. Its return value becomes
  `ctx.shared` in every chapter and is passed to each chapter's `setup`.
  Without `setup`, the object itself is used.
- `chapters`: chapter modules from `defineChapter`. Order does not matter:
  chapters are matched to the timeline **by id**. Duplicate ids throw.
- A timeline chapter that has no module renders a muted placeholder card
  with the chapter title, so a half-finished package still plays.

### `defineChapter({ id, setup?, render, tryIt? })`

```js
import { defineChapter, draw, ease } from "xp:runtime/v1";

export default defineChapter({
  id: "why",
  setup(stage, shared) {           // optional, runs once
    return { y: stage.h / 2 };     // becomes ctx.state
  },
  render(t, ctx) {
    const p = ctx.progress("why-1", { dur: 1.2, ease: ease.out });
    draw.box(ctx.g, { x: 100, y: ctx.state.y - 40, w: 200, h: 80, label: "Host", alpha: p });
  },
});
```

- `id` must match `[a-z0-9-]+` and the chapter id in `explainer.json`.
- `stage` is `{ w: 1280, h: 720 }`.
- `render(t, ctx)` receives the **global** time `t` in seconds. It runs only
  while `t` is inside the chapter's `[start, end)` (the last chapter also at
  `t == duration` and after). Before the first chapter starts, the first
  chapter renders.
- The runtime wraps every `render` call in `save()/restore()` and clears the
  stage to `theme.colors.bg` before each frame, so you always start clean.

### `tryIt`: an interactive "try it" checkpoint (optional)

When the chapter's `checkpoint` in `explainer.json` has `"kind": "try"`, the
player pauses on the chapter's last frame at its end and hands the stage to
`tryIt` until the viewer continues. `xp validate` requires `tryIt` for such
a chapter.

```js
export default defineChapter({
  id: "fold",
  render(t, ctx) { /* the normal animation */ },
  tryIt: {
    // Draws the interactive frame. t is the paused time (chapter end - 1 ms).
    render(t, ctx, input) {
      const grabbed = hit(input.downX, input.downY);          // did the press start on the card?
      const y = grabbed && input.down ? input.y : HOME_Y;      // follow the pointer while dragged
      draw.box(ctx.g, { x: 500, y, w: 280, h: 60, label: "drag me" });
    },
    // True once the task is done; the player then shows the checkpoint's explain.
    done(input, ctx) { return hit(input.downX, input.downY) && !input.down && near(input.y, TARGET_Y); },
  },
});
```

`input`, in logical stage units (1280 x 720), frozen:

| Field | Meaning |
|---|---|
| `x`, `y` | pointer position; `null` before the pointer has entered the stage |
| `down` | primary button or touch is pressed |
| `downX`, `downY` | where the current (or last) press started; `null` before the first press |
| `clicks` | completed presses so far |
| `moved` | total pointer travel while pressed |

Rules: both functions are **pure** functions of their arguments, like
`render` (no state kept between calls, same forbidden list). Derive
everything from `input`: "the last press started on X and was released over
Y" covers drags, clicks and drop targets. Leave the top 110 px free of
anything important: the player's task bar sits there. Keep the task small
(one drag, one click, one slider) and draw an affordance (a dashed arrow, a
"drag" label, a lifted look on hover). Example:
`examples/how-tcp-handshake/scene/ch-why-three.js`.

---

## 3. `ctx`

| Field | Meaning |
|---|---|
| `g` | `CanvasRenderingContext2D` already scaled to the 1280 x 720 logical stage. |
| `w`, `h` | `1280`, `720`. |
| `t` | Global time in seconds (same as the `t` argument). |
| `local` | `t - chapter.start`. |
| `chapter` | `{ id, title, start, end }` of the current chapter. |
| `shared` | What `shared.setup(stage)` returned. |
| `state` | What this chapter's `setup(stage, shared)` returned. |
| `theme` | The theme (see below). |
| `manifest` | Parsed `explainer.json`. |
| `timeline` | Parsed `timeline.json` (or estimated timings, see `mount`). |

### Cue helpers

All are pure functions of `t`. All throw an `Error` naming the id and the
chapter if the cue id does not exist.

| Helper | Returns |
|---|---|
| `ctx.cue(id)` | `{ id, chapter, start, speechEnd, end, text }`. `speechEnd` is when the voice stops; `end` includes the pause after it. |
| `ctx.since(id)` | `t - cue.start` (negative before the cue). |
| `ctx.progress(id, { from = 0, dur = 1, ease = ease.inOut })` | 0..1. Starts at `cue.start + from`, reaches 1 after `dur` seconds, then stays 1. `dur <= 0` jumps from 0 to 1. |
| `ctx.active(id)` | `cue.start <= t < cue.end`. |
| `ctx.after(id)` | `t >= cue.start`. |
| `ctx.between(a, b)` | `cue(a).start <= t < cue(b).end`. |

**Patterns**

```js
// Appear when a cue starts and stay (most common).
const a = ctx.progress("hs-1", { dur: 0.6, ease: ease.out });

// Something that travels while the narration names it.
const p = ctx.progress("hs-2", { from: 0.4, dur: 1.8 });

// Appear in one cue, fade out when a later cue starts.
const a2 = ctx.progress("why-3", { dur: 0.8 }) * (1 - ctx.progress("why-4", { dur: 0.8 }));

// Stagger a list.
items.forEach((it, i) => {
  const a = ctx.progress("w3-1", { from: 0.8 + i * 1.3, dur: 0.6, ease: ease.out });
});

// A repeating motion that is still a pure function of t.
const phase = (ctx.since("hs-5") % 1.1) / 1.1;
```

Animations that should keep their final look in later cues of the same
chapter need no extra code: `progress` stays at 1.

---

## 4. `ease`

Each maps 0..1 to 0..1 and clamps its input.

| Name | Shape |
|---|---|
| `ease.linear` | constant speed |
| `ease.in` | cubic, slow start |
| `ease.out` | cubic, slow end (good for things appearing) |
| `ease.inOut` | cubic, slow start and end (default for `progress`; good for travel) |
| `ease.outBack` | overshoots about 10% then settles (pop-in) |
| `ease.outElastic` | springy settle |
| `ease.step(n)` | `n` equal steps; 1 only at the end |

`outBack` and `outElastic` return values above 1 in between. When you use them
for opacity, wrap with `Math.min(1, v)`; for position or scale the overshoot
is the point.

---

## 5. `theme`

```js
theme.colors = {
  bg: "#f4f1ea",      // stage background (warm paper)
  panel: "#ffffff",   // box fill
  fg: "#2b2d31",      // main ink
  muted: "#6b7079",   // secondary text
  accent: "#2d6cdf",  // blue
  accent2: "#c2410c", // orange
  good: "#2f9e44",    // green
  warn: "#d48806",    // amber (use for strokes or text, not as a fill under white text)
  bad: "#d6336c",     // red/pink
  grid: "#e2ddd1",    // faint lines, borders
};
theme.font = { sans: "system-ui, ...", mono: "ui-monospace, ..." };
theme.size = { title: 40, body: 22, small: 16, code: 18 };
```

The theme is frozen. Derive extra colours with `draw.mix`, for example
`draw.mix(theme.colors.accent, theme.colors.good, 0.5)`.

---

## 6. `rand(seed)`

```js
const r = rand(42);          // or rand("any string")
const x = 100 + r() * 1080;  // floats in [0, 1)
```

A mulberry32 generator: the same seed always gives the same sequence. Create
it in `setup()` and precompute positions there; calling `rand(seed)` inside
`render` is also fine as long as you create a fresh generator every frame.

---

## 7. `draw`

Every helper takes the canvas context `g` first. Every helper:

- accepts `alpha` (0..1). It is multiplied with the current `globalAlpha`, so
  helpers nest inside `draw.fade`. `alpha <= 0` draws nothing.
- restores every canvas setting it changes (`save/restore` inside).
- works in logical stage pixels.

Points can be `[x, y]` or `{ x, y }`.

### `draw.box(g, opts) -> {x, y, w, h}`

Rounded card with optional label and secondary line.

| Option | Default | Notes |
|---|---|---|
| `x, y, w, h` | required | top-left corner and size |
| `r` | `14` | corner radius |
| `fill` | `theme.colors.panel` | `null` for none |
| `stroke` | warm grey | `null` for none |
| `lineWidth` | `2` | |
| `dash` | none | border dash, e.g. `[6, 6]` |
| `label` | none | semibold, centred |
| `labelSize` | `22` | |
| `labelColor` | `theme.colors.fg` | |
| `labelPos` | `"center"` | `"top"` puts label (and sub) in a header row, for containers |
| `sub` | none | second line under the label, muted |
| `subSize` | `16` | |
| `subColor` | `theme.colors.muted` | |
| `shadow` | `true` | soft drop shadow |
| `alpha` | `1` | |

Label and sub wrap to the box width (minus padding) and are centred as a block.

```js
draw.box(g, { x: 190, y: 84, w: 220, h: 62, label: "Client", sub: "browser", stroke: theme.colors.accent });
```

### `draw.label(g, text, opts) -> {x, y, w, h}`

| Option | Default | Notes |
|---|---|---|
| `x, y` | `0, 0` | anchor point |
| `size` | `22` | px |
| `color` | `theme.colors.fg` | |
| `align` | `"left"` | `"left"`, `"center"`, `"right"` |
| `baseline` | `"middle"` | vertical anchor of the whole block: `"top"`, `"middle"`, `"bottom"`, `"alphabetic"` |
| `weight` | `400` | e.g. `600` for semibold |
| `font` | `theme.font.sans` | |
| `maxWidth` | none | wraps words onto several lines |
| `lineHeight` | `1.25` | multiple of `size` |
| `alpha` | `1` | |

`"\n"` starts a new line. Returns the measured box of the text block (top-left
corner and size). Every visible label is recorded in `draw._textBoxes` (stage
coordinates, `overflow: true` when a single word is wider than `maxWidth`); the
validator uses this to warn about text that leaves the stage. Treat it as
read-only.

### `draw.pill(g, text, opts) -> {x, y, w, h}`

Text in a rounded capsule, centred on `(x, y)`. Used for packet labels and tags.

Options: `x, y` (required), `size = 16`, `color = fg` (text), `fill = theme.colors.bg`,
`stroke = none`, `weight = 600`, `padX = 10`, `padY = 6`, `shadow = false`, `alpha = 1`.

### `draw.arrow(g, opts) -> points[]`

| Option | Default | Notes |
|---|---|---|
| `from`, `to` | required | points |
| `progress` | `1` | draw only the first part (0..1); the head follows the tip |
| `color` | `theme.colors.fg` | |
| `width` | `2.5` | |
| `head` | `12` | head size; `0` or `false` for none |
| `dash` | none | e.g. `[8, 6]` |
| `curve` | `0` | bend in px. Positive bends to the left of the direction of travel (upwards for a left-to-right arrow) |
| `label` | none | pill at the middle, fades in as `progress` passes about 0.5 |
| `labelSize` | `16` | |
| `labelColor` | `color` | |
| `labelOffset` | `0` | move the label sideways (px, positive = left of travel) |
| `alpha` | `1` | |

Returns the sampled path, so a packet can follow it exactly.

### `draw.packet(g, opts) -> [x, y] | null`

Something travelling along a path: a dot, or a coloured pill when it has a label.

| Option | Default | Notes |
|---|---|---|
| `path` | required | array of points, or the same `{ from, to, curve }` you gave `arrow` |
| `p` | required | position 0..1 by arc length. Outside 0..1 nothing is drawn (returns `null`) |
| `color` | `theme.colors.accent` | |
| `r` | `9` | dot radius (no label) |
| `label` | none | draws a pill instead of a dot |
| `labelSize` | `16` | |
| `labelColor` | `"#ffffff"` | |
| `trail` | `0.12` | fading trail length as a fraction of the path; `0` for none |
| `fadeEnds` | `0` | fade in over the first and out over the last fraction (e.g. `0.12`), so the packet does not cover labels at either end |
| `alpha` | `1` | |

```js
const seg = { from: [306, 200], to: [974, 270] };
const p = ctx.progress("hs-1", { from: 0.4, dur: 1.8 });
draw.arrow(g, { ...seg, progress: p, color: theme.colors.accent });
draw.packet(g, { path: seg, p, label: "SYN seq=1000", trail: 0, fadeEnds: 0.14 });
```

### `draw.line(g, opts)`

`from`, `to` (required), `color = theme.colors.muted`, `width = 2`, `dash`,
`progress = 1` (partial from `from`), `cap = "round"`, `alpha = 1`.

### `draw.circle(g, opts)`

`x, y` (required), `r = 20`, `fill = panel` (`null` for none),
`stroke = fg` (`null` for none), `lineWidth = 2`, `label`, `labelSize = 16`,
`labelColor = fg`, `alpha = 1`.

### `draw.path(g, opts) -> points[]`

`points` (required), `progress = 1` (partial draw by arc length),
`closed = false`, `color = fg` (`null` for no stroke), `width = 2.5`,
`fill = null` (fades in with progress), `smooth = false` (Catmull-Rom curve
through the points), `dash`, `alpha = 1`. Returns the sampled points.

### `draw.highlight(g, opts)`

Emphasis ring around a rectangle with a soft tint.
`x, y, w, h` (required), `r = 12`, `color = theme.colors.accent`,
`pulse` (pass a time such as `ctx.since("hs-3")` to make it breathe; omit for
static), `pad = 6`, `lineWidth = 3`, `fill = true`, `alpha = 1`.

### `draw.codeBlock(g, opts) -> {x, y, w, h}`

Dark code panel with simple language-agnostic colouring: strings, `//` and `#`
comments, numbers, and common keywords.

| Option | Default | Notes |
|---|---|---|
| `x, y, w` | required | height follows from the lines |
| `lines` | required | array of strings, or one string with `\n` |
| `size` | `18` | monospace px |
| `reveal` | `1` | 0..1 fraction of all characters typed, with a caret |
| `highlightLine` | `-1` | 0-based line index, or an array of them |
| `title` | none | header bar text, e.g. a file name |
| `lineNumbers` | `false` | |
| `lineHeight` | `1.55` | |
| `pad` | `18` | |
| `alpha` | `1` | |

```js
draw.codeBlock(g, { x: 700, y: 160, w: 520, title: "client.py",
  lines: ['s = socket.create_connection(("example.com", 443))', "s.sendall(b\"GET /\")"],
  reveal: ctx.progress("code-1", { dur: 3, ease: ease.linear }), highlightLine: 0 });
```

### `draw.grid(g, opts?)`

Faint background grid. `x = 0, y = 0, w = 1280, h = 720, step = 40`,
`color = theme.colors.grid`, `lineWidth = 1`, `major = 0` (every n-th line
darker), `majorColor`, `alpha = 1`.

### `draw.fade(g, alpha, fn)`

Runs `fn()` with `globalAlpha` multiplied by `alpha`, then restores. Skips `fn`
when `alpha <= 0`. Use it to fade a whole group:

```js
draw.fade(g, 1 - ctx.progress("td-5", { dur: 0.8 }), () => { /* whole diagram */ });
```

### Pure helpers (no canvas)

| Helper | Result |
|---|---|
| `draw.typewriter(text, p)` | first `p` fraction of `text` (0..1) |
| `draw.lerp(a, b, p)` | `a + (b - a) * p` |
| `draw.clamp(v, lo = 0, hi = 1)` | `v` limited to `[lo, hi]` |
| `draw.mix(colorA, colorB, p)` | blend of two hex colours (`#rgb` or `#rrggbb`) as `#rrggbb` |
| `draw.along(points, p)` | `[x, y]` at fraction `p` of the polyline by arc length |
| `draw.curvePoints(from, to, curve = 0)` | the points `arrow` would use |
| `draw.measure(g, text, { size, weight, font })` | text width in px |
| `draw.roundRect(g, x, y, w, h, r)` | adds a rounded-rectangle path (no fill/stroke) |
| `draw.withAlpha(hex, a)` | `"rgba(...)"` string |

You can also draw with the raw `ctx.g` (arcs, gradients, images). Wrap that in
`g.save()/g.restore()` or `draw.fade`.

---

## 8. `mount(scene, { canvas, manifest, timeline, dpr? })`

Used by the player's stage (`web/player/stage.js`) and by test harnesses.

```js
const m = mount(scene, { canvas, manifest, timeline });
m.render(12.5);         // draw the frame at t = 12.5 s
m.renderTry(t, input); // draw the chapter's tryIt frame at t; returns tryIt.done(input, ctx)
m.hasTry(t);            // does the chapter at t define tryIt?
m.toStage(x, y);        // CSS px relative to the canvas -> [x, y] in stage units
m.resize();             // re-read canvas.clientWidth/clientHeight (or pass w, h in CSS px)
m.destroy();
```

- Calls `shared.setup(stage)` once, then each chapter's `setup(stage, shared)` once.
- Scales the 1280 x 720 stage into the canvas, preserving aspect (letterboxed
  when the canvas aspect differs) and honouring `devicePixelRatio`
  (or `dpr` if given). The whole canvas is cleared to `theme.colors.bg`.
- `render(t)` picks the chapter (by id) whose `[start, end)` contains `t`,
  builds `ctx`, and calls its `render` inside `save()/restore()`, clipped to
  the stage. Errors thrown by a chapter propagate to the caller.
- `resize` re-renders the last frame.
- If `timeline` is `null`, timings are estimated from the manifest exactly like
  `xp build --engine none` (15 characters per second, at least 1 s, plus
  `gapAfter` (default 0.35), at least `minDur`).

---

## 9. Checklist for a polished chapter

- Every element eases in (`ease.out` or `ease.outBack`); nothing pops.
- Things that move use `ease.inOut` and arrive while the narration names them
  (start them 0.3-0.5 s into the cue).
- One idea per cue; fade out what is no longer needed rather than piling up.
- Use `shared` for anything that appears in more than one chapter (layout,
  host boxes, colours, a `sendPacket`-style helper).
- Text: body 18-22 px, small labels 14-16 px, headings 28-40 px; at least 40 px
  from the stage edges; never overlapping other text.
- Colours from `theme`; one meaning per colour across the whole explainer.
- Check frames at the start, middle and end of every cue (`xp validate`).
