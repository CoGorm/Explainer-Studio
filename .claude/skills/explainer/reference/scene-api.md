# Scene API cheat sheet (runtime v1)

The full reference, with every option of every function, is
**[`web/runtime/v1/API.md`](../../../../web/runtime/v1/API.md)**. The
contract is `docs/CONTRACT.md` section 6. This page is a summary; when it and
API.md disagree, API.md wins.

## Modules

```js
// scene/index.js (lead)
import { defineScene } from "xp:runtime/v1";
import shared from "./shared.js";
import why from "./ch-why.js";
export default defineScene({ shared, chapters: [why] });

// scene/shared.js (lead)
import { theme } from "xp:runtime/v1";
export default { setup(stage) { return { /* shared object: layout, positions, colour roles */ }; } };

// scene/ch-why.js (one animator)
import { defineChapter, draw, ease, theme, rand } from "xp:runtime/v1";
export default defineChapter({
  id: "why",
  setup(stage, shared) { return { /* precomputed layout; must not depend on t */ }; },
  render(t, ctx) { /* draw the frame */ },
});
```

Allowed imports: `"xp:runtime/v1"` and relative `./*.js` only.

## Stage

Logical size always **1280 x 720** (`stage.w`, `stage.h`, `ctx.w`, `ctx.h`).
The runtime scales to the real size and clears to `theme.colors.bg` every
frame. Only the chapter containing `t` renders; `render` gets the **global**
`t`.

## `ctx`

| Field | Meaning |
|---|---|
| `g` | CanvasRenderingContext2D in logical units |
| `w`, `h` | 1280, 720 |
| `t` | global time (s) |
| `local` | `t - chapter.start` |
| `chapter` | `{id, title, start, end}` |
| `shared` | what `shared.setup` returned |
| `state` | what this chapter's `setup` returned |
| `theme`, `manifest`, `timeline` | theme object, explainer.json, timeline.json |

## Cue helpers (pure functions of t; own chapter's cue ids only)

| Call | Returns |
|---|---|
| `ctx.cue(id)` | `{id, chapter, start, speechEnd, end, text}`; throws on unknown id |
| `ctx.since(id)` | `t - cue.start` (negative before the cue) |
| `ctx.progress(id, {from = 0, dur = 1, ease = ease.inOut})` | 0..1, starting at `cue.start + from` |
| `ctx.active(id)` | `cue.start <= t < cue.end` |
| `ctx.after(id)` | `t >= cue.start` |
| `ctx.between(a, b)` | `cue(a).start <= t < cue(b).end` |

## `ease`

`linear, in, out, inOut, outBack, outElastic, step(n)`.

## `draw` (context first; all accept `alpha`; none leak canvas state)

| Function | Key options (see API.md for all) |
|---|---|
| `draw.box(g, o)` | `x, y, w, h, r, fill, stroke, lineWidth, label, labelSize, labelColor, labelPos, sub, shadow, dash`; returns rect |
| `draw.label(g, text, o)` | `x, y, size, color, align, baseline, weight, font, maxWidth, lineHeight`; returns rect |
| `draw.arrow(g, o)` | `from, to, progress, color, width, head, dash, curve, label, labelOffset`; returns path points |
| `draw.line(g, o)` | `from, to, color, width, dash, progress` |
| `draw.circle(g, o)` | `x, y, r, fill, stroke, label, labelColor` |
| `draw.packet(g, o)` | `path` (points or `{from, to, curve}`), `p` 0..1, `color, r, label, trail` |
| `draw.highlight(g, o)` | `x, y, w, h, color, pulse, pad` |
| `draw.codeBlock(g, o)` | `x, y, w, lines, size, reveal, highlightLine, title, lineNumbers` |
| `draw.path(g, o)` | `points, progress, closed, color, width, fill, smooth, dash` |
| `draw.grid(g, o)` | `x, y, w, h, step, color, major` |

Pure helpers: `draw.typewriter(text, p) -> string`, `draw.lerp(a, b, p)`,
`draw.clamp(v, lo, hi)`, `draw.mix(colorA, colorB, p)`,
`draw.along(points, p) -> [x, y]`, `draw.fade(g, alpha, fn)`.
Points are `[x, y]` or `{x, y}`.

## `theme`

```js
theme.colors  // bg, panel, fg, muted, accent, accent2, good, warn, bad, grid
theme.font    // sans, mono
theme.size    // title 40, body 22, small 16, code 18
```

## Randomness

`rand(seed)` returns a deterministic PRNG function giving 0..1. Create it in
`setup` or per frame from a constant seed; never use `Math.random`.

## `tryIt` (only for a chapter whose checkpoint is `"kind": "try"`)

```js
defineChapter({ id, render(t, ctx) {...},
  tryIt: {
    render(t, ctx, input) { /* interactive frame at the paused t */ },
    done(input, ctx) { return /* task done? */; },
  } });
```

`input` (stage units): `x, y` (null before the pointer enters), `down`,
`downX, downY` (where the current or last press started), `clicks`, `moved`.
Pure functions of their arguments; keep the top 110 px clear (task bar).
Details in API.md section 2.

## Forbidden (validator layer 3)

`fetch`, `XMLHttpRequest`, `WebSocket`, `EventSource`, `eval`, `new Function`,
`setTimeout`, `setInterval`, `requestAnimationFrame`, `Date`, `Math.random`,
`document`, `window`, `globalThis`, `localStorage`, `sessionStorage`,
`indexedDB`, `navigator`, `import(...)`, `importScripts`, `Worker`, and any
import other than the allowed ones.
