# Visual patterns

Proven ways to show common ideas, with short code sketches against runtime v1.
Option names follow `web/runtime/v1/draw.js`; the authoritative reference is
`web/runtime/v1/API.md`. Sketches assume:

```js
import { defineChapter, draw, ease, theme } from "xp:runtime/v1";
const C = theme.colors;
```

and that positions come from `ctx.shared` (layout) or `ctx.state` (what the
chapter's `setup` returned). Every value is derived from cue helpers, so each
sketch is a pure function of `t`.

Cue ids below (`syn-1`, ...) stand for your own chapter's cues.

---

## 1. Packets on paths (messages, requests, data flow)

Two endpoints, a wire, a labelled packet travelling while the line is spoken.
`arrow` returns its path; give the same `{from, to, curve}` to `packet`.

```js
render(t, ctx) {
  const { client, server } = ctx.shared.pos;            // {x, y} centres
  draw.box(ctx.g, { x: client.x - 90, y: client.y - 40, w: 180, h: 80, label: "Client" });
  draw.box(ctx.g, { x: server.x - 90, y: server.y - 40, w: 180, h: 80, label: "Server" });

  const wire = { from: [client.x + 90, client.y - 20], to: [server.x - 90, server.y - 20], curve: 0 };
  const grow = ctx.progress("syn-1", { dur: 0.8, ease: ease.out });
  draw.arrow(ctx.g, { ...wire, progress: grow, color: C.muted, dash: [6, 6], head: 0 });

  const fly = ctx.progress("syn-1", { from: 0.6, dur: 1.4, ease: ease.inOut });
  draw.packet(ctx.g, { path: wire, p: fly, label: "SYN", color: C.accent });   // nothing drawn outside 0..1

  if (ctx.after("syn-2")) {                              // arrival lands, then stays
    const s = ctx.state.serverRect;
    draw.highlight(ctx.g, { ...s, color: C.accent, pulse: ctx.progress("syn-2", { dur: 0.6 }) });
  }
}
```

Tips: the return trip uses a curved path (`curve: 40` vs `-40`) so the two
directions do not overlap. Keep packets `linear` if they model constant speed.

## 2. Layered stack (protocol layers, architecture tiers)

Layers drop in one per cue, then one layer is focused while the rest dim.

```js
setup(stage, shared) {
  const names = ["Application", "Transport", "Network", "Link"];
  return { layers: names.map((n, i) => ({ n, x: 440, y: 150 + i * 100, w: 400, h: 80 })) };
},
render(t, ctx) {
  const ids = ["stack-1", "stack-2", "stack-3", "stack-4"];   // one cue introduces each layer
  const focus = ctx.after("stack-5") ? 1 : -1;                // stack-5 zooms in on Transport
  ctx.state.layers.forEach((L, i) => {
    const p = ctx.progress(ids[i], { dur: 0.6, ease: ease.out });
    const dim = focus >= 0 && i !== focus ? 1 - 0.65 * ctx.progress("stack-5", { dur: 0.5 }) : 1;
    draw.box(ctx.g, { x: L.x, y: L.y - 30 * (1 - p), w: L.w, h: L.h, label: L.n,
      stroke: i === focus ? C.accent : undefined, alpha: p * dim });
  });
}
```

## 3. Before / after split

The stage splits into two halves with headings; the "before" plays first,
then the "after" mirrors it with the improvement highlighted.

```js
render(t, ctx) {
  const split = ctx.progress("cmp-1", { dur: 0.7 });
  draw.line(ctx.g, { from: [640, 120], to: [640, 600], color: C.grid, width: 2, progress: split });
  draw.label(ctx.g, "Before", { x: 340, y: 110, size: theme.size.body, align: "center", color: C.muted, alpha: split });
  draw.label(ctx.g, "After",  { x: 940, y: 110, size: theme.size.body, align: "center", color: C.accent,
    alpha: ctx.progress("cmp-3", { dur: 0.6 }) });
  drawTangle(ctx, { cx: 340, reveal: ctx.progress("cmp-2", { dur: 2, ease: ease.linear }) });
  drawHub(ctx,    { cx: 940, reveal: ctx.progress("cmp-3", { from: 0.3, dur: 1.5 }) });
}
```

Keep both halves at the same scale and positions so the difference is the
only thing that changes. Use `bad` for the pain point and `good` for the fix.

## 4. Step-by-step reveal (numbered process)

Each cue reveals the next step; past steps turn `muted`, the current step is
`accent`.

```js
const STEPS = ["Resolve name", "Open connection", "Send request", "Read response"];
render(t, ctx) {
  STEPS.forEach((s, i) => {
    const id = `flow-${i + 1}`;
    const p = ctx.progress(id, { dur: 0.5, ease: ease.out });
    if (p <= 0) return;
    const current = ctx.active(id);
    draw.circle(ctx.g, { x: 160, y: 170 + i * 110, r: 22, label: String(i + 1),
      fill: current ? C.accent : C.panel, labelColor: current ? "#ffffff" : C.fg, alpha: p });
    draw.label(ctx.g, s, { x: 205, y: 170 + i * 110, color: current ? C.fg : C.muted, alpha: p });
  });
}
```

`ctx.active` switches exactly at cue boundaries; for a softer handover mix
colours with `draw.mix(C.accent, C.muted, ctx.progress(nextId, { dur: 0.4 }))`.

## 5. Highlight + callout

Draw attention to one part of an existing picture, with a short note in empty
space and a thin arrow pointing at it.

```js
render(t, ctx) {
  drawPersistentDiagram(ctx);                         // what earlier cues built (ctx.after)
  const r = ctx.state.flagsField;                     // {x, y, w, h}
  const p = ctx.progress("hdr-3", { dur: 0.6, ease: ease.out });
  draw.highlight(ctx.g, { ...r, color: C.accent2, pulse: p, alpha: p });
  draw.arrow(ctx.g, { from: [r.x + r.w + 140, r.y - 60], to: [r.x + r.w + 8, r.y + 4],
    color: C.accent2, progress: ctx.progress("hdr-3", { from: 0.3, dur: 0.5 }) });
  draw.label(ctx.g, "Flags: SYN, ACK, FIN", { x: r.x + r.w + 150, y: r.y - 60,
    size: theme.size.small, color: C.accent2, alpha: ctx.progress("hdr-3", { from: 0.5, dur: 0.4 }) });
}
```

Fade the callout out on the next cue unless the note says it stays.

## 6. Code walkthrough with `highlightLine`

Type the code in, then walk through it line by line, one cue per line.

```js
const CODE = [
  "sock = socket()",
  "sock.connect((host, 443))",
  "sock.send(request)",
  "reply = sock.recv(4096)",
];
const NOTES = ["Make a socket", "Handshake with the server", "Bytes go out", "Wait for bytes back"];
render(t, ctx) {
  const reveal = ctx.progress("code-1", { dur: 2.5, ease: ease.linear });
  const walk = ["code-2", "code-3", "code-4", "code-5"];
  const line = walk.findIndex((id) => ctx.active(id));          // -1 when none is active
  draw.codeBlock(ctx.g, { x: 120, y: 140, w: 640, lines: CODE, title: "client.py",
    reveal, highlightLine: line, lineNumbers: true });
  if (line >= 0) {                                              // side note for the current line
    draw.label(ctx.g, NOTES[line], { x: 800, y: 180 + line * 28, maxWidth: 360,
      size: theme.size.small, alpha: ctx.progress(walk[line], { dur: 0.4 }) });
  }
}
```

Keep code to about 12 lines and 50 columns; split longer listings across cues.
Code and identifiers in captions need a `say`.

## 7. Timeline / sequence diagram

Two or more lifelines; messages are arrows sloping down in time order, one per
cue. Good for handshakes, protocols and request flows.

```js
setup(stage, shared) {
  return { A: 300, B: 980, top: 150, step: 70 };
},
render(t, ctx) {
  const { A, B, top, step } = ctx.state;
  for (const [x, name] of [[A, "Client"], [B, "Server"]]) {
    draw.label(ctx.g, name, { x, y: top - 30, align: "center", weight: 600 });
    draw.line(ctx.g, { from: [x, top], to: [x, 600], color: C.grid, dash: [4, 6] });
  }
  const msgs = [["seq-1", A, B, "SYN"], ["seq-2", B, A, "SYN-ACK"], ["seq-3", A, B, "ACK"]];
  msgs.forEach(([id, x1, x2, text], i) => {
    const p = ctx.progress(id, { dur: 1.2, ease: ease.inOut });
    if (p <= 0) return;
    const y = top + 30 + i * step;
    draw.arrow(ctx.g, { from: [x1, y], to: [x2, y + step * 0.6], progress: p, label: text,
      color: ctx.active(id) ? C.accent : C.muted });
  });
}
```

## 8. Counter / quantity change

Numbers that change with the story (window size, latency, cost): interpolate
and round, in mono, with the unit in `small`.

```js
const v = Math.round(draw.lerp(1, 64, ctx.progress("cwnd-3", { dur: 2, ease: ease.out })));
draw.label(ctx.g, `${v}`, { x: 1000, y: 200, size: theme.size.title, font: theme.font.mono, align: "right" });
draw.label(ctx.g, "segments", { x: 1010, y: 206, size: theme.size.small, color: C.muted });
```

---

## Anti-patterns

- `if (t > 12)` or any literal timestamp: use cue helpers.
- Module-level variables that change during `render` (hidden state).
- Everything appearing at once at cue start: stagger with `from`.
- Text on top of arrows or other text; labels wider than their boxes.
- A new colour per chapter for the same object.
- Objects that jump position between cues or chapters.
