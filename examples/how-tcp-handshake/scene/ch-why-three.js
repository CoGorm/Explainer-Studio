// Chapter "why-three": four logical steps folded into three segments, then
// two things the handshake protects against (stale SYNs and guessed numbers).
import { defineChapter, draw, ease, rand, theme } from "xp:runtime/v1";

const C = theme.colors;

export default defineChapter({
  id: "why-three",

  setup(stage, shared) {
    const { colors } = shared;
    const steps = [
      { n: 1, dir: "Client → Server", flag: "SYN", color: colors.syn, text: "my first number is 1000" },
      { n: 2, dir: "Server → Client", flag: "ACK", color: colors.ack, text: "got it, next I expect 1001" },
      { n: 3, dir: "Server → Client", flag: "SYN", color: colors.syn, text: "my first number is 5000" },
      { n: 4, dir: "Client → Server", flag: "ACK", color: colors.ack, text: "got it, next I expect 5001" },
    ];
    // Number line for the 32-bit sequence space; positions are precomputed
    // with a seeded generator so every frame is identical.
    const r = rand("tcp-isn");
    const line = { x0: 250, x1: 1030, y: 378 };
    const guesses = Array.from({ length: 70 }, () => ({
      x: draw.lerp(line.x0 + 6, line.x1 - 6, r()), dy: (r() - 0.5) * 34,
    }));
    const isnX = draw.lerp(line.x0, line.x1, 0.6180339);
    return { steps, row: { x: 240, w: 800, h: 58, y: [168, 246, 324, 402] }, line, guesses, isnX };
  },

  render(t, ctx) {
    const { g, shared: S, state } = ctx;
    const { colors } = S;
    S.heading(g, ctx.chapter.title, ctx.progress("w3-1", { dur: 0.6, ease: ease.out }));

    // Part A: four logical steps -> three segments.
    const partA = 1 - ctx.progress("w3-3", { dur: 0.6 });
    if (partA > 0) {
      const merge = ctx.progress("w3-2", { from: 0.6, dur: 1.4 });
      const R = state.row;
      // Rows 2 and 3 slide together; row 4 follows.
      const ys = [R.y[0], R.y[1] + 14 * merge, R.y[2] - 6 * merge, R.y[3] - 6 * merge];
      state.steps.forEach((s, i) => {
        const a = partA * ctx.progress("w3-1", { from: 0.8 + i * 1.3, dur: 0.6, ease: ease.out });
        if (a <= 0) return;
        drawStep(g, R, s, ys[i] + (1 - Math.min(1, a / Math.max(partA, 1e-6))) * 12, a);
      });
      if (merge > 0) {
        drawMerged(g, colors, R, ys, partA * merge, partA * ctx.progress("w3-2", { from: 1.6, dur: 0.6 }),
          partA * ctx.progress("w3-2", { from: 2.6, dur: 0.8, ease: ease.out }));
      }
    }

    // Part B: a stale SYN from an old connection is rejected with a reset.
    const partB = ctx.progress("w3-3", { from: 0.3, dur: 0.7 }) * (1 - 0.88 * ctx.progress("w3-5", { dur: 0.8 }));
    if (partB > 0) {
      S.lifelines(g, 1, partB);
      S.host(g, "client", { alpha: partB });
      S.host(g, "server", { alpha: partB });
      S.stateTag(g, "client", 176, "SYN-SENT", { color: C.fg, alpha: partB });
      draw.label(g, "own SYN had seq=100,", { x: 284, y: 200, align: "right", size: 14, color: C.muted, alpha: partB });
      draw.label(g, "so expects ack=101", { x: 284, y: 218, align: "right", size: 14, color: C.muted, alpha: partB });
      S.stateTag(g, "server", 176, "LISTEN", { alpha: partB });

      const pOld = ctx.progress("w3-3", { from: 1.0, dur: 2.2 });
      S.sendPacket(g, { from: "client", y: 246, drop: 70, p: pOld, label: "old SYN  seq=90", color: colors.stale, dash: [7, 6], alpha: partB });
      draw.label(g, "a delayed duplicate from an earlier connection", { x: 640, y: 228, align: "center", size: 15, color: C.muted,
        alpha: partB * ctx.progress("w3-3", { from: 1.6, dur: 0.6 }) });
      S.stateTag(g, "server", 316, "SYN-RECEIVED", { color: C.fg, alpha: partB * ctx.progress("w3-3", { from: 3.2, dur: 0.4 }) });
      const pReply = ctx.progress("w3-3", { from: 4.4, dur: 2.0 });
      S.sendPacket(g, { from: "server", y: 336, drop: 70, p: pReply, label: "SYN-ACK  seq=300  ack=91", color: colors.synack, alpha: partB });

      // w3-4: the client notices the unexpected acknowledgement and resets.
      const bad = partB * ctx.progress("w3-4", { from: 0.2, dur: 0.5, ease: ease.out });
      if (bad > 0) {
        const x = S.seq.lifeX.client, y = 406, k = 9;
        draw.circle(g, { x, y, r: 15, fill: C.panel, stroke: C.bad, lineWidth: 2.5, alpha: bad });
        draw.line(g, { from: [x - k / 1.4, y - k / 1.4], to: [x + k / 1.4, y + k / 1.4], color: C.bad, width: 3, alpha: bad });
        draw.line(g, { from: [x - k / 1.4, y + k / 1.4], to: [x + k / 1.4, y - k / 1.4], color: C.bad, width: 3, alpha: bad });
        draw.label(g, "ack=91? I expected 101", { x: x - 26, y, align: "right", size: 15, weight: 650, color: C.bad, alpha: bad });
      }
      const pRst = ctx.progress("w3-4", { from: 1.4, dur: 1.8 });
      S.sendPacket(g, { from: "client", y: 446, drop: 70, p: pRst, label: "RST  seq=91", color: colors.rst, alpha: partB });
      S.stateTag(g, "server", 516, "LISTEN again", { alpha: partB * ctx.progress("w3-4", { from: 3.2, dur: 0.5 }) });
      draw.label(g, "no ghost connection is opened", { x: 640, y: 600, align: "center", size: 20, weight: 600, color: C.fg,
        alpha: partB * ctx.progress("w3-4", { from: 3.8, dur: 0.6 }) });
    }

    // Part C: starting numbers are hard to guess.
    const partC = ctx.progress("w3-5", { from: 0.4, dur: 0.8, ease: ease.out });
    if (partC > 0) {
      const L = state.line;
      draw.box(g, { x: 190, y: 196 + (1 - partC) * 14, w: 900, h: 330, label: "The 32-bit sequence space", labelPos: "top", labelSize: 24,
        sub: "about 4.3 billion possible starting numbers", subSize: 17, alpha: partC });
      draw.line(g, { from: [L.x0, L.y], to: [L.x1, L.y], color: C.fg, width: 2, alpha: partC });
      for (const x of [L.x0, L.x1]) draw.line(g, { from: [x, L.y - 8], to: [x, L.y + 8], color: C.fg, width: 2, alpha: partC });
      draw.label(g, "0", { x: L.x0, y: L.y + 28, align: "center", size: 15, color: C.muted, alpha: partC });
      draw.label(g, "4,294,967,295", { x: L.x1, y: L.y + 28, align: "center", size: 15, color: C.muted, alpha: partC });

      const shown = Math.floor(state.guesses.length * ctx.progress("w3-5", { from: 1.4, dur: 4.0, ease: ease.linear }));
      for (let i = 0; i < shown; i++) {
        const q = state.guesses[i];
        draw.circle(g, { x: q.x, y: L.y + q.dy, r: 3.5, fill: C.bad, stroke: null, alpha: partC * 0.45 });
      }
      draw.label(g, "attacker's guesses", { x: L.x0, y: L.y - 44, size: 15, weight: 600, color: C.bad,
        alpha: partC * ctx.progress("w3-5", { from: 1.6, dur: 0.5 }) });

      const real = partC * ctx.progress("w3-5", { from: 0.9, dur: 0.6, ease: ease.outBack });
      draw.box(g, { x: state.isnX - 5, y: L.y - 14, w: 10, h: 28, r: 3, fill: colors.syn, stroke: null, shadow: false, alpha: Math.min(1, real) });
      draw.label(g, "the real starting number", { x: state.isnX, y: L.y - 34, align: "center", size: 15, weight: 650, color: colors.syn, alpha: Math.min(1, real) });

      draw.label(g, "A forged segment is accepted only if its number lands in the range the receiver expects.", {
        x: 640, y: 470, align: "center", size: 18, color: C.fg, maxWidth: 840,
        alpha: partC * ctx.progress("w3-5", { from: 3.0, dur: 0.6 }) });
    }
  },

  // "Try it" checkpoint: drag the server's SYN (step 3) onto its ACK (step 2)
  // to fold four steps into three packets. Pure function of the pointer input.
  tryIt: {
    render(t, ctx, input) {
      const { g, shared: S, state } = ctx;
      const R = state.row;
      const d = foldDrag(R, input);
      const base = [R.y[0], R.y[1], R.y[2], R.y[3]];
      if (d.merged) {
        const ys = [R.y[0], R.y[1] + 14, R.y[2] - 6, R.y[3] - 6];
        state.steps.forEach((s, i) => drawStep(g, R, s, ys[i], 1));
        drawMerged(g, S.colors, R, ys, 1, 1, 1);
        return;
      }
      // Hint: a dashed arrow from step 3 up to step 2 until the viewer grabs it.
      if (!d.dragging) {
        const x = R.x + R.w + 30;
        draw.arrow(g, { from: [x, R.y[2] + R.h / 2], to: [x, R.y[1] + R.h / 2], color: S.colors.synack, width: 2.5, dash: [5, 5], head: 9 });
        draw.label(g, "drag", { x: x + 14, y: (R.y[1] + R.y[2] + R.h) / 2, size: 16, weight: 600, color: S.colors.synack });
      }
      state.steps.forEach((s, i) => { if (i !== 2) drawStep(g, R, s, base[i], d.dragging && d.over && i === 1 ? 0.6 : 1); });
      if (d.over) draw.highlight(g, { x: R.x, y: R.y[1], w: R.w, h: R.h, r: 14, color: S.colors.synack, pad: 6 });
      // Step 3 follows the pointer while dragged, and lifts when hovered.
      drawStep(g, R, state.steps[2], R.y[2] + d.dy, 1, d.dragging || d.hover);
      draw.label(g, "Both go from the server to the client. Can they travel together?", { x: 640, y: 560, align: "center", size: 19, color: C.muted });
    },
    done(input, ctx) {
      return foldDrag(ctx.state.row, input).merged;
    },
  },
});

/** One step row: number, direction, flag pill and quote. */
function drawStep(g, R, s, y, a, lifted = false) {
  draw.box(g, { x: R.x, y, w: R.w, h: R.h, r: 12, alpha: a, shadow: lifted || undefined, stroke: lifted ? s.color : undefined });
  draw.circle(g, { x: R.x + 34, y: y + R.h / 2, r: 16, fill: draw.mix(C.grid, C.panel, 0.3), stroke: null, label: String(s.n), labelSize: 16, alpha: a });
  draw.label(g, s.dir, { x: R.x + 66, y: y + R.h / 2, size: 18, color: C.muted, weight: 500, alpha: a });
  draw.pill(g, s.flag, { x: R.x + 300, y: y + R.h / 2, fill: s.color, color: "#fff", alpha: a });
  draw.label(g, "“" + s.text + "”", { x: R.x + 350, y: y + R.h / 2, size: 19, color: C.fg, alpha: a });
}

/** Steps 2 and 3 framed as one SYN-ACK segment, and the "4 steps, 3 packets" line. */
function drawMerged(g, colors, R, ys, hiAlpha, tagAlpha, res) {
  const hy = ys[1], hh = ys[2] + R.h - ys[1];
  draw.highlight(g, { x: R.x, y: hy, w: R.w, h: hh, r: 14, color: colors.synack, pad: 8, alpha: hiAlpha });
  const tagW = draw.measure(g, "one segment: SYN-ACK", { size: 17, weight: 600 }) + 20;
  draw.pill(g, "one segment: SYN-ACK", { x: R.x + R.w - 24 - tagW / 2, y: hy + hh / 2, fill: colors.synack, color: "#fff", size: 17, shadow: true, alpha: tagAlpha });
  // Result: three packets on the wire.
  const y = 560;
  const items = [["SYN", colors.syn], ["SYN-ACK", colors.synack], ["ACK", colors.ack]];
  const widths = items.map(([txt]) => draw.measure(g, txt, { size: 18, weight: 600 }) + 24);
  const head = draw.measure(g, "4 steps, 3 packets:", { size: 22, weight: 650 });
  const total = head + 24 + widths.reduce((a, b) => a + b, 0) + 40 * (items.length - 1);
  let x = 640 - total / 2;
  draw.label(g, "4 steps, 3 packets:", { x, y, size: 22, weight: 650, alpha: res });
  x += head + 24;
  items.forEach(([txt, col], i) => {
    draw.pill(g, txt, { x: x + widths[i] / 2, y, size: 18, fill: col, color: "#fff", alpha: res });
    x += widths[i] + 40;
    if (i < items.length - 1) draw.arrow(g, { from: [x - 34, y], to: [x - 8, y], head: 8, width: 2, color: C.muted, alpha: res });
  });
}

/**
 * Where the drag of step 3 stands, from the pointer input alone.
 * merged: the last press started on step 3 and was released over step 2.
 */
function foldDrag(R, input) {
  const onRow = (x, y, i) => x != null && y != null && x >= R.x && x <= R.x + R.w && y >= R.y[i] && y <= R.y[i] + R.h;
  const grabbed = onRow(input.downX, input.downY, 2);
  const dy = grabbed && input.y != null ? draw.clamp(input.y - input.downY, R.y[1] - R.y[2] - 30, R.h) : 0;
  const over = grabbed && Math.abs(R.y[2] + dy - R.y[1]) < R.h * 0.6;
  const dragging = grabbed && input.down;
  return {
    dragging,
    dy: dragging ? dy : 0,
    over: dragging && over,
    hover: !input.down && onRow(input.x, input.y, 2),
    merged: grabbed && !input.down && over,
  };
}
