// Chapter "teardown": FIN/ACK in each direction (half-close), TIME-WAIT,
// and a three-card summary of the whole lifecycle.
import { defineChapter, draw, ease, theme } from "xp:runtime/v1";

const C = theme.colors;
const FLIGHT = { from: 0.4, dur: 1.7, ease: ease.inOut };

export default defineChapter({
  id: "teardown",

  setup(stage, shared) {
    return {
      finC: 200, ackS: 282, data: [362, 412], finS: 498, ackC: 580, drop: 62,
      ring: { x: 250, y: 646, r: 20 },
      cards: [
        { label: "Open", sub: "3 segments\nSYN, SYN-ACK, ACK", color: shared.colors.syn },
        { label: "Transfer", sub: "a reliable, ordered\nbyte stream both ways", color: shared.colors.ack },
        { label: "Close", sub: "usually 4 segments\nFIN, ACK, FIN, ACK", color: shared.colors.fin },
      ],
    };
  },

  render(t, ctx) {
    const { g, shared: S, state: L } = ctx;
    const { colors } = S;
    const intro = ctx.progress("td-1", { dur: 0.6, ease: ease.out });
    S.heading(g, ctx.chapter.title, intro);

    // Everything except the summary fades out during td-5.
    const dim = 1 - ctx.progress("td-5", { from: 0.3, dur: 0.8 });

    draw.fade(g, dim, () => {
      S.lifelines(g, 1, intro);
      S.host(g, "client", { appear: intro });
      S.host(g, "server", { appear: intro });
      S.stateTag(g, "client", 170, "ESTABLISHED", { color: colors.ack, alpha: intro });
      S.stateTag(g, "server", 170, "ESTABLISHED", { color: colors.ack, alpha: intro });

      // td-1: the client is done sending: FIN.
      S.sendPacket(g, { from: "client", y: L.finC, drop: L.drop, p: ctx.progress("td-1", { ...FLIGHT, from: 2.2 }), label: "FIN", color: colors.fin });
      S.stateTag(g, "client", L.finC, "FIN-WAIT-1", { color: C.fg, alpha: ctx.progress("td-1", { from: 2.2, dur: 0.5 }) });
      S.stateTag(g, "server", L.finC + L.drop, "CLOSE-WAIT", { color: C.fg, alpha: ctx.progress("td-1", { from: 3.9, dur: 0.5 }) });

      // td-2: the server acknowledges, but keeps sending its remaining data.
      S.sendPacket(g, { from: "server", y: L.ackS, drop: L.drop, p: ctx.progress("td-2", FLIGHT), label: "ACK", color: colors.ack });
      S.stateTag(g, "client", L.ackS + L.drop, "FIN-WAIT-2", { color: C.fg, alpha: ctx.progress("td-2", { from: 2.1, dur: 0.5 }) });
      L.data.forEach((y, i) => {
        S.sendPacket(g, { from: "server", y, drop: 40, p: ctx.progress("td-2", { from: 2.6 + i * 1.0, dur: 1.4 }), label: "data", color: colors.data });
      });
      const half = ctx.progress("td-2", { from: 4.6, dur: 0.6, ease: ease.out });
      draw.pill(g, "half-closed: only the server still sends", { x: 640, y: 474, size: 16, fill: C.panel, stroke: C.grid, color: C.muted, alpha: half, shadow: true });

      // td-3: the server finishes too: FIN, answered by the client's ACK.
      S.sendPacket(g, { from: "server", y: L.finS, drop: L.drop, p: ctx.progress("td-3", { ...FLIGHT, from: 0.3 }), label: "FIN", color: colors.fin });
      S.stateTag(g, "server", L.finS, "LAST-ACK", { color: C.fg, alpha: ctx.progress("td-3", { from: 0.3, dur: 0.5 }) });
      S.sendPacket(g, { from: "client", y: L.ackC, drop: L.drop, p: ctx.progress("td-3", { from: 2.6, dur: 1.6 }), label: "ACK", color: colors.ack });
      S.stateTag(g, "client", L.ackC, "TIME-WAIT", { color: C.warn, alpha: ctx.progress("td-3", { from: 2.6, dur: 0.5 }) });
      S.stateTag(g, "server", L.ackC + L.drop, "CLOSED", { color: C.muted, alpha: ctx.progress("td-3", { from: 4.2, dur: 0.5 }) });

      // td-4: TIME-WAIT lasts 2 x MSL, then the client closes as well.
      const ringA = ctx.progress("td-4", { from: 0.3, dur: 0.6 });
      const sweep = ctx.progress("td-4", { from: 0.8, dur: 6.5, ease: ease.linear });
      if (ringA > 0) {
        const R = L.ring;
        const done = ctx.progress("td-4", { from: 7.4, dur: 0.5 });
        draw.fade(g, ringA * (1 - done), () => {
          draw.circle(g, { x: R.x, y: R.y, r: R.r, fill: C.panel, stroke: C.grid, lineWidth: 5 });
          g.beginPath();
          g.arc(R.x, R.y, R.r, -Math.PI / 2, -Math.PI / 2 + sweep * Math.PI * 2);
          g.strokeStyle = C.warn;
          g.lineWidth = 5;
          g.lineCap = "round";
          if (sweep > 0) g.stroke();
          draw.label(g, "waiting 2 × MSL", { x: R.x - R.r - 12, y: R.y - 8, align: "right", size: 15, weight: 600, color: C.warn });
          draw.label(g, "(max segment lifetime)", { x: R.x - R.r - 12, y: R.y + 11, align: "right", size: 13, color: C.muted });
        });
        S.stateTag(g, "client", R.y, "CLOSED", { color: C.muted, alpha: done });
      }
    });

    // td-5: the summary.
    const sum = ctx.progress("td-5", { from: 0.8, dur: 0.8, ease: ease.out });
    if (sum > 0) {
      draw.label(g, "The TCP connection lifecycle", { x: 640, y: 222, align: "center", size: 30, weight: 650, alpha: sum });
      L.cards.forEach((c, i) => {
        const a = ctx.progress("td-5", { from: 1.2 + i * 0.7, dur: 0.6, ease: ease.out });
        draw.box(g, { x: 120 + i * 360, y: 280 + (1 - a) * 16, w: 320, h: 160, label: c.label, labelSize: 28, sub: c.sub, subSize: 18,
          stroke: c.color, lineWidth: 3, alpha: a });
        if (i < 2) draw.arrow(g, { from: [448 + i * 360, 360], to: [472 + i * 360, 360], head: 9, width: 2.5, color: C.muted, alpha: a });
      });
      draw.label(g, "Specified in RFC 9293, Transmission Control Protocol", { x: 640, y: 492, align: "center", size: 16, color: C.muted,
        alpha: ctx.progress("td-5", { from: 3.4, dur: 0.6 }) });
    }
  },
});
