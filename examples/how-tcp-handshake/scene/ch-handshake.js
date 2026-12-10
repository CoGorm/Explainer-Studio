// Chapter "handshake": SYN, SYN-ACK, ACK as a sequence diagram, with the
// sequence/acknowledgement numbers and each side's connection state.
import { defineChapter, draw, ease, theme } from "xp:runtime/v1";

const C = theme.colors;
// Travel timing for a segment: leaves shortly after its cue starts, so the
// packet is in flight while the narration names it.
const FLIGHT = { from: 0.4, dur: 1.8, ease: ease.inOut };

export default defineChapter({
  id: "handshake",

  setup(stage, shared) {
    // Heights (time flows downwards) of the three segments.
    return { syn: 196, synack: 296, ack: 396, drop: 70, data: [516, 606] };
  },

  render(t, ctx) {
    const { g, shared: S, state: L } = ctx;
    const { colors } = S;
    const intro = ctx.progress("hs-1", { dur: 0.6, ease: ease.out });

    S.heading(g, ctx.chapter.title, intro);
    S.lifelines(g, ctx.progress("hs-1", { dur: 1.0, ease: ease.out }));
    const established = ctx.progress("hs-5", { dur: 0.8 });
    for (const side of ["client", "server"]) {
      S.host(g, side, { appear: intro, stroke: established > 0 ? draw.mix(draw.mix(colors[side], C.panel, 0.35), colors.ack, established) : undefined });
    }

    // Initial states.
    S.stateTag(g, "client", 170, "CLOSED", { alpha: intro });
    S.stateTag(g, "server", 170, "LISTEN", { alpha: intro });

    // 1. SYN, carrying the client's initial sequence number.
    const pSyn = ctx.progress("hs-1", FLIGHT);
    S.sendPacket(g, { from: "client", y: L.syn, drop: L.drop, p: pSyn, label: "SYN  seq=1000", color: colors.syn });
    S.stateTag(g, "client", L.syn, "SYN-SENT", { color: C.fg, alpha: ctx.progress("hs-1", { from: 0.4, dur: 0.5 }) });
    S.stateTag(g, "server", L.syn + L.drop, "SYN-RECEIVED", { color: C.fg, alpha: ctx.progress("hs-1", { from: 2.2, dur: 0.5 }) });

    // 2. SYN-ACK: the server's own number plus the acknowledgement of 1000 + 1.
    const pSynAck = ctx.progress("hs-2", FLIGHT);
    const synack = S.sendPacket(g, { from: "server", y: L.synack, drop: L.drop, p: pSynAck, label: "SYN-ACK  seq=5000  ack=1001", color: colors.synack });

    // 3. Why 1001: highlight the acknowledgement and explain the +1.
    const why = ctx.progress("hs-3", { from: 0.3, dur: 0.7, ease: ease.out }) * (1 - ctx.progress("hs-4", { dur: 0.6 }));
    if (why > 0 && synack.pill) {
      const r = synack.pill;
      draw.highlight(g, { x: r.x, y: r.y, w: r.w, h: r.h, r: r.h / 2, color: colors.synack, pulse: ctx.since("hs-3"), alpha: why });
      const card = { x: 420, y: 500, w: 440, h: 100 };
      draw.line(g, { from: [640, card.y], to: [640, r.y + r.h + 12], color: colors.synack, width: 2, dash: [4, 5], alpha: why });
      draw.box(g, { ...card, label: "The SYN flag uses one sequence number", labelSize: 20, sub: "so ack = 1000 + 1 = 1001: \"next I expect byte 1001\"", subSize: 17,
        stroke: colors.synack, alpha: why });
    }

    // 4. ACK of the server's number plus one.
    const pAck = ctx.progress("hs-4", FLIGHT);
    S.sendPacket(g, { from: "client", y: L.ack, drop: L.drop, p: pAck, label: "ACK  ack=5001", color: colors.ack });
    S.stateTag(g, "client", L.ack, "ESTABLISHED", { color: colors.ack, alpha: ctx.progress("hs-4", { from: 0.4, dur: 0.5 }) });
    S.stateTag(g, "server", L.ack + L.drop, "ESTABLISHED", { color: colors.ack, alpha: ctx.progress("hs-4", { from: 2.2, dur: 0.5 }) });

    // 5. Data flows both ways.
    if (established > 0) {
      const s = ctx.since("hs-5");
      const lanes = [
        { from: "client", y: L.data[0] },
        { from: "server", y: L.data[1] },
      ];
      lanes.forEach((lane, i) => {
        const fromX = S.seq.lifeX[lane.from], toX = S.seq.lifeX[lane.from === "client" ? "server" : "client"];
        const dir = toX > fromX ? 1 : -1;
        const path = { from: [fromX + dir * 6, lane.y], to: [toX - dir * 6, lane.y + 36] };
        draw.arrow(g, { ...path, color: draw.mix(C.grid, C.fg, 0.25), width: 2, dash: [6, 6], head: 9, alpha: established });
        // A packet launches every 1.1 s on each lane and takes 1.6 s to cross,
        // so at most two are in flight. Pure function of s: no state.
        const since = s - 0.4 - i * 0.55;
        const last = Math.floor(since / 1.1);
        for (let k = Math.max(0, last - 1); k <= last; k++) {
          const p = (since - k * 1.1) / 1.6;
          if (p < 0 || p > 1) continue;
          draw.packet(g, { path, p: ease.inOut(p), label: "data", color: colors.data, fadeEnds: 0.1, alpha: established });
        }
      });
      draw.label(g, "data flows in both directions", { x: 640, y: 676, align: "center", size: 17, color: C.muted, alpha: established });
    }
  },
});
