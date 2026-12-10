// Chapter "why": unreliable IP underneath, numbered bytes on top, and the
// question that the handshake answers.
import { defineChapter, draw, ease, theme } from "xp:runtime/v1";

const C = theme.colors;
const CELL_ORDER = [3, 0, 5, 1, 7, 2, 6, 4]; // scrambled arrival slots for the byte strip

export default defineChapter({
  id: "why",

  setup(stage, shared) {
    const { client, server } = shared.wide;
    const y = client.y + client.h / 2;
    const x0 = client.x + client.w, x1 = server.x;
    // Three routes through the network for packets 1, 2, 3.
    const lane = (ly) => [[x0 + 4, y], [x0 + 110, ly], [x1 - 110, ly], [x1 - 4, y]];
    return {
      y, x0, x1,
      routes: { 1: lane(y - 52), 2: lane(y), 3: lane(y + 52) },
      strip: { x: 640 - (8 * 62 - 6) / 2, y: 462, cw: 56, ch: 42, gap: 6 },
    };
  },

  render(t, ctx) {
    const { g, shared: S, state } = ctx;
    const { colors } = S;

    S.heading(g, ctx.chapter.title, ctx.progress("why-1", { dur: 0.8, ease: ease.out }));

    // Hosts.
    S.host(g, "client", { layout: S.wide, appear: ctx.progress("why-1", { from: 0.2, dur: 0.9, ease: ease.outBack }) });
    S.host(g, "server", { layout: S.wide, appear: ctx.progress("why-1", { from: 0.5, dur: 0.9, ease: ease.outBack }) });

    // why-1: an idealised byte stream flows between the programs.
    const s1 = ctx.since("why-1");
    const streamA = ctx.progress("why-1", { from: 1.4, dur: 0.8 }) * (1 - ctx.progress("why-2", { dur: 0.7 }));
    if (streamA > 0) {
      const span = state.x1 - state.x0 - 40;
      const n = Math.floor(span / 40), gap = span / n; // evenly spaced, so the loop is seamless
      for (let i = 0; i < n; i++) {
        const d = (s1 * 90 + i * gap) % span;
        const edge = Math.min(d, span - d) / 40; // fade near both ends
        draw.box(g, { x: state.x0 + 20 + d - 9, y: state.y - 9, w: 18, h: 18, r: 4,
          fill: i % 2 ? colors.client : draw.mix(colors.client, C.panel, 0.4), stroke: null, shadow: false,
          alpha: streamA * Math.min(1, edge) });
      }
      draw.label(g, "reliable, ordered byte stream", { x: 640, y: state.y - 44, align: "center", size: 20, weight: 600, color: colors.client, alpha: streamA });
    }

    // why-2: the best-effort network underneath.
    const netA = ctx.progress("why-2", { dur: 0.8 }) * (1 - 0.6 * ctx.progress("why-4", { dur: 0.8 }));
    const net = S.wide.network;
    draw.box(g, { ...net, r: 26, fill: "#ece7dc", stroke: draw.mix(C.grid, C.fg, 0.2), dash: [8, 7], shadow: false,
      label: "IP network: best effort", labelPos: "top", labelSize: 18, labelColor: C.muted, alpha: netA });

    const s2 = ctx.since("why-2");
    const pktA = 1 - ctx.progress("why-3", { dur: 0.6 });
    if (s2 > 0 && pktA > 0) {
      // Faint routes through the network.
      for (const k of [1, 2, 3]) {
        draw.path(g, { points: state.routes[k], color: draw.mix(C.grid, C.fg, 0.15), width: 2, dash: [3, 6], alpha: pktA * netA });
      }
      // Travel progress of a packet that leaves `start` s into the cue; -1 = not sent yet.
      const travel = (start, dur) => (s2 < start ? -1 : ease.inOut((s2 - start) / dur));
      const p1 = travel(0.8, 3.2), p3 = travel(1.8, 1.6), p1b = travel(2.6, 2.0);
      const p2 = Math.min(0.5, travel(1.3, 2.4));
      const show = (p) => (p > 0 && p < 1 ? p : -1); // hide once arrived (the tag takes over)
      draw.packet(g, { path: state.routes[1], p: show(p1), label: "1", color: colors.client, alpha: pktA, trail: 0.06 });
      draw.packet(g, { path: state.routes[3], p: show(p3), label: "3", color: colors.client, alpha: pktA, trail: 0.06 });
      draw.packet(g, { path: state.routes[1], p: show(p1b), label: "1", color: colors.client, alpha: pktA, trail: 0.06 });
      // Packet 2 is dropped half way: it fades and a red cross marks the spot.
      if (p2 > 0) {
        const lost = ease.out((s2 - 2.5) / 0.6);
        draw.packet(g, { path: state.routes[2], p: p2, label: "2", color: colors.client, alpha: pktA * (1 - lost), trail: 0 });
        if (lost > 0) {
          const [x, y] = draw.along(state.routes[2], 0.5);
          const k = 11;
          draw.line(g, { from: [x - k, y - k], to: [x + k, y + k], color: C.bad, width: 4, alpha: pktA * lost });
          draw.line(g, { from: [x - k, y + k], to: [x + k, y - k], color: C.bad, width: 4, alpha: pktA * lost });
          draw.label(g, "lost", { x, y: y + 26, align: "center", size: 17, weight: 600, color: C.bad, alpha: pktA * lost });
        }
      }
      // Arrival tags under the server, in the order they arrived.
      const arrivals = [{ n: "3", at: 3.4 }, { n: "1", at: 4.0 }, { n: "1", at: 4.6 }];
      const sx = S.wide.server.x, sy = S.wide.server.y + S.wide.server.h + 30;
      draw.label(g, "arrived:", { x: sx + 6, y: sy, size: 16, color: C.muted, alpha: pktA * ease.out((s2 - 3.2) / 0.4) });
      arrivals.forEach(({ n, at }, i) => {
        const a = ease.out((s2 - at) / 0.35);
        draw.pill(g, n, { x: sx + 96 + i * 40, y: sy, fill: colors.client, color: "#fff", alpha: pktA * a, padX: 9 });
      });
      const noteA = pktA * ease.out((s2 - 5.0) / 0.6);
      draw.label(g, "out of order, duplicated,", { x: sx + 110, y: sy + 36, align: "center", size: 16, color: C.muted, alpha: noteA });
      draw.label(g, "and 2 never came", { x: sx + 110, y: sy + 58, align: "center", size: 16, color: C.muted, alpha: noteA });
    }

    // why-3: every byte gets a sequence number; the receiver reorders and acknowledges.
    const stripA = ctx.progress("why-3", { from: 0.3, dur: 0.8 }) * (1 - ctx.progress("why-4", { dur: 0.8 }));
    if (stripA > 0) {
      const st = state.strip;
      const sort = ctx.progress("why-3", { from: 1.8, dur: 1.8 });
      draw.label(g, "every byte has a sequence number", { x: 640, y: st.y - 18, align: "center", size: 17, color: C.muted, alpha: stripA });
      for (let i = 0; i < 8; i++) {
        const from = st.x + CELL_ORDER[i] * (st.cw + st.gap);
        const to = st.x + i * (st.cw + st.gap);
        const x = draw.lerp(from, to, sort);
        draw.box(g, { x, y: st.y, w: st.cw, h: st.ch, r: 8, label: String(1000 + i), labelSize: 15,
          stroke: colors.client, lineWidth: 2, shadow: false, alpha: stripA });
      }
      draw.label(g, sort >= 1 ? "back in order" : "", { x: 640, y: st.y + st.ch + 22, align: "center", size: 17, weight: 600, color: C.good, alpha: stripA * ctx.progress("why-3", { from: 3.6, dur: 0.5 }) });

      // ACK 1008 travels back from server to client, under the strip.
      const ackPath = { from: [S.wide.server.x + 110, S.wide.server.y + S.wide.server.h + 8], to: [S.wide.client.x + 110, S.wide.client.y + S.wide.client.h + 8], curve: 400 };
      const pa = ctx.progress("why-3", { from: 4.4, dur: 2.2 });
      if (pa > 0) {
        draw.arrow(g, { ...ackPath, progress: pa, color: colors.ack, width: 2.5, alpha: stripA });
        if (pa < 1) draw.packet(g, { path: ackPath, p: pa, label: "ACK 1008", color: colors.ack, trail: 0, fadeEnds: 0.1, alpha: stripA });
        else {
          const pts = draw.curvePoints(ackPath.from, ackPath.to, ackPath.curve);
          const [mx, my] = draw.along(pts, 0.5);
          draw.pill(g, "ACK 1008: got everything before byte 1008", { x: mx, y: my, fill: colors.ack, color: "#fff", shadow: true, alpha: stripA });
        }
      }
    }

    // why-4: where does the counting start? Both sides need to agree.
    const qA = ctx.progress("why-4", { from: 0.6, dur: 0.6, ease: ease.outBack });
    for (const side of ["client", "server"]) {
      const r = S.wide[side];
      draw.pill(g, "my first number = ?", { x: r.x + r.w / 2, y: r.y - 34 + (1 - qA) * 10, fill: C.panel, stroke: colors[side], color: colors[side], alpha: Math.min(1, qA), shadow: true });
    }
    const hsA = ctx.progress("why-4", { from: 3.2, dur: 0.8, ease: ease.outBack });
    if (hsA > 0) {
      draw.pill(g, "three-way handshake", { x: 640, y: state.y + 10 + (1 - hsA) * 14, size: 30, padX: 26, padY: 14, fill: colors.syn, color: "#fff", shadow: true, alpha: Math.min(1, hsA) });
    }
  },
});
