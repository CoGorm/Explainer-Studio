// Shared layout, colours and drawing helpers for every chapter.
// Anything that appears in more than one chapter lives here, so the chapters
// look like one piece. Chapters receive the object returned by setup() as
// ctx.shared (and as the second argument of their own setup).
import { draw, ease, theme } from "xp:runtime/v1";

const C = theme.colors;

/** Segment colours: one per TCP flag, used consistently in every chapter. */
const colors = {
  client: C.accent,
  server: C.accent2,
  syn: C.accent,
  synack: draw.mix(C.accent, C.good, 0.55),
  ack: C.good,
  fin: C.accent2,
  rst: C.bad,
  data: C.muted,
  stale: "#9a9488",
};

export default {
  setup(stage) {
    // Sequence-diagram layout (chapters handshake, why-three, teardown):
    // host boxes at the top, lifelines running down, time flows downwards.
    const seq = {
      client: { x: 190, y: 84, w: 220, h: 62 },
      server: { x: 870, y: 84, w: 220, h: 62 },
      lifeX: { client: 300, server: 980 },
      top: 146,
      bottom: 690,
    };
    // Side-by-side layout (chapter why): hosts at mid height.
    const wide = {
      client: { x: 70, y: 250, w: 220, h: 110 },
      server: { x: 990, y: 250, w: 220, h: 110 },
      network: { x: 380, y: 200, w: 520, h: 210 },
    };

    /** Chapter heading, top left. */
    function heading(g, text, alpha = 1) {
      draw.label(g, text, { x: 60, y: 44, size: 28, weight: 650, color: C.fg, alpha });
    }

    /** A host box in either layout. side: "client" | "server". */
    function host(g, side, o = {}) {
      const r = (o.layout || seq)[side];
      const label = side === "client" ? "Client" : "Server";
      const sub = o.sub ?? (side === "client" ? "browser, port 51734" : "web server, port 443");
      const k = o.appear ?? 1; // 0..1 entrance
      const dy = (1 - k) * 16;
      draw.box(g, {
        x: r.x, y: r.y + dy, w: r.w, h: r.h, label, sub,
        stroke: o.stroke ?? draw.mix(colors[side], C.panel, 0.35), lineWidth: o.lineWidth ?? 2.5,
        alpha: (o.alpha ?? 1) * k,
      });
      return r;
    }

    /** Vertical lifelines under both host boxes; progress draws them downwards. */
    function lifelines(g, progress = 1, alpha = 1) {
      for (const side of ["client", "server"]) {
        const x = seq.lifeX[side];
        draw.line(g, { from: [x, seq.top], to: [x, seq.bottom], progress, color: C.grid, width: 3, alpha });
      }
    }

    /**
     * One TCP segment in the sequence diagram.
     *   from: "client" | "server"   y: where it leaves   drop: vertical travel (time passing)
     *   p: 0..1 travel progress (0 = not sent yet, 1 = arrived)
     *   label: text of the segment, color: flag colour
     * While travelling, the arrow grows behind a pill; once arrived, the pill
     * rests at the middle of the arrow. Returns the arrow end points.
     */
    function sendPacket(g, o) {
      const fromX = seq.lifeX[o.from];
      const toX = seq.lifeX[o.from === "client" ? "server" : "client"];
      const dir = toX > fromX ? 1 : -1;
      const y = o.y, drop = o.drop ?? 70;
      const from = [fromX + dir * 6, y];
      const to = [toX - dir * 6, y + drop];
      const p = o.p ?? 1;
      const alpha = o.alpha ?? 1;
      if (p <= 0 || alpha <= 0) return { from, to, pill: null };
      const color = o.color ?? colors.syn;
      draw.arrow(g, { from, to, progress: p, color, width: 2.5, dash: o.dash, alpha: alpha * (o.arrowAlpha ?? 1) });
      let pill = null;
      if (o.label) {
        // The travelling pill fades in after leaving and out before arriving
        // (so it never covers the state tags on the lifelines); the resting
        // pill at the middle of the arrow fades in as it arrives.
        if (p < 1) draw.packet(g, { path: { from, to }, p, label: o.label, color, trail: 0, fadeEnds: 0.14, alpha });
        const rest = Math.max(0, Math.min(1, (p - 0.86) / 0.14));
        if (rest > 0) {
          const mid = draw.along([from, to], 0.5);
          pill = draw.pill(g, o.label, { x: mid[0], y: mid[1], fill: color, color: "#ffffff", shadow: true, alpha: alpha * rest });
        }
      }
      return { from, to, pill };
    }

    /**
     * A connection-state tag beside a lifeline at height y.
     * Client tags sit left of its lifeline, server tags right of its lifeline.
     */
    function stateTag(g, side, y, text, o = {}) {
      const x = seq.lifeX[side];
      const a = o.alpha ?? 1;
      if (a <= 0) return null;
      const color = o.color ?? C.muted;
      draw.circle(g, { x, y, r: 5, fill: color, stroke: null, alpha: a });
      return draw.label(g, text, {
        x: side === "client" ? x - 16 : x + 16, y, align: side === "client" ? "right" : "left",
        size: 15, weight: 650, color, font: theme.font.sans, alpha: a,
      });
    }

    /** Fade-in-then-out envelope for something that lives from a to b (seconds since its cue). */
    function envelope(since, a, b, fadeIn = 0.5, fadeOut = 0.5) {
      const i = ease.out((since - a) / fadeIn);
      const o = 1 - ease.inOut((since - (b - fadeOut)) / fadeOut);
      return Math.max(0, Math.min(i, o));
    }

    return { stage, colors, seq, wide, heading, host, lifelines, sendPacket, stateTag, envelope };
  },
};
