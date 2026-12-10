// @ts-check
/**
 * Canvas 2D drawing helpers for scenes. Every helper takes the context first,
 * accepts `alpha` (0..1, multiplied with the current globalAlpha), and restores
 * all canvas state it changes. Coordinates are logical stage pixels (1280x720).
 * @module draw
 */
import { theme } from "./theme.js";
import {
  clamp, lerp, pt, curvePoints, smoothPoints, cumLengths, pointAt, slicePoints, along, mix, withAlpha,
} from "./geom.js";

/** @typedef {import("./geom.js").Pt} Pt */
/** @typedef {import("./geom.js").PointLike} PointLike */
/** @typedef {{x: number, y: number, w: number, h: number}} Rect */
/** @typedef {CanvasRenderingContext2D} G */

const C = theme.colors;
const BORDER = mix(C.grid, C.fg, 0.18);
const SHADOW = "rgba(60, 48, 24, 0.13)";

/**
 * Text boxes drawn this frame, in stage coordinates (for the validator's
 * text-fit check). Cleared by `mount` before each frame.
 * @type {{text: string, x: number, y: number, w: number, h: number, overflow: boolean}[]}
 */
const textBoxes = [];
/** Base transform (stage -> device) set by mount; [scale, offsetX, offsetY]. */
let base = /** @type {null | [number, number, number]} */ (null);

/** @param {G} g @param {number|undefined} alpha @returns {boolean} false when nothing should be drawn */
function begin(g, alpha) {
  const a = alpha == null ? 1 : alpha;
  if (!(a > 0)) return false;
  g.save();
  if (a < 1) g.globalAlpha *= a;
  return true;
}

/** @param {number|string|undefined} weight @param {number} size @param {string} [font] */
function fontStr(weight, size, font) {
  return `${weight ?? 400} ${size}px ${font ?? theme.font.sans}`;
}

/**
 * Add a rounded-rectangle path (does not stroke or fill).
 * @param {G} g @param {number} x @param {number} y @param {number} w @param {number} h @param {number} [r=0]
 */
export function roundRect(g, x, y, w, h, r = 0) {
  const rr = Math.max(0, Math.min(r, Math.abs(w) / 2, Math.abs(h) / 2));
  g.beginPath();
  g.moveTo(x + rr, y);
  g.lineTo(x + w - rr, y);
  g.arcTo(x + w, y, x + w, y + rr, rr);
  g.lineTo(x + w, y + h - rr);
  g.arcTo(x + w, y + h, x + w - rr, y + h, rr);
  g.lineTo(x + rr, y + h);
  g.arcTo(x, y + h, x, y + h - rr, rr);
  g.lineTo(x, y + rr);
  g.arcTo(x, y, x + rr, y, rr);
  g.closePath();
}

/** @param {G} g @param {Pt[]} pts */
function polyline(g, pts) {
  g.beginPath();
  if (!pts.length) return;
  g.moveTo(pts[0][0], pts[0][1]);
  for (let i = 1; i < pts.length; i++) g.lineTo(pts[i][0], pts[i][1]);
}

/**
 * Measure text width with the given font settings.
 * @param {G} g @param {string} text
 * @param {{size?: number, weight?: number|string, font?: string}} [o]
 */
export function measure(g, text, o = {}) {
  g.save();
  g.font = fontStr(o.weight, o.size ?? theme.size.body, o.font);
  const w = g.measureText(String(text)).width;
  g.restore();
  return w;
}

/** @param {G} g @param {string} text @param {number} maxWidth */
function wrap(g, text, maxWidth) {
  /** @type {string[]} */ const lines = [];
  for (const para of String(text).split("\n")) {
    if (!maxWidth) { lines.push(para); continue; }
    const words = para.split(/\s+/).filter(Boolean);
    let cur = "";
    for (const w of words) {
      const next = cur ? cur + " " + w : w;
      if (cur && g.measureText(next).width > maxWidth) { lines.push(cur); cur = w; } else cur = next;
    }
    lines.push(cur);
  }
  return lines;
}

/** Map a local rect through the current transform into stage coordinates. @param {G} g @param {Rect} r @returns {Rect} */
function toStage(g, r) {
  if (!base || typeof g.getTransform !== "function") return r;
  const m = g.getTransform();
  const [s, ox, oy] = base;
  const xs = [], ys = [];
  for (const [x, y] of [[r.x, r.y], [r.x + r.w, r.y], [r.x, r.y + r.h], [r.x + r.w, r.y + r.h]]) {
    xs.push((m.a * x + m.c * y + m.e - ox) / s);
    ys.push((m.b * x + m.d * y + m.f - oy) / s);
  }
  const x0 = Math.min(...xs), y0 = Math.min(...ys);
  return { x: x0, y: y0, w: Math.max(...xs) - x0, h: Math.max(...ys) - y0 };
}

/**
 * @typedef {Object} LabelOptions
 * @property {number} [x=0]
 * @property {number} [y=0]
 * @property {number} [size=theme.size.body]
 * @property {string} [color=theme.colors.fg]
 * @property {CanvasTextAlign} [align="left"] "left" | "center" | "right" (also "start"/"end")
 * @property {"top"|"middle"|"bottom"|"alphabetic"} [baseline="middle"] vertical anchor of the whole text block
 * @property {number|string} [weight=400]
 * @property {string} [font=theme.font.sans]
 * @property {number} [maxWidth] wrap words onto several lines to fit this width
 * @property {number} [lineHeight=1.25] line spacing as a multiple of size
 * @property {number} [alpha=1]
 */

/**
 * Draw text. Supports "\n" and word wrapping (maxWidth). Returns the text
 * block's box {x, y, w, h} in the current coordinates.
 * @param {G} g @param {string|number} text @param {LabelOptions} [o]
 * @returns {Rect}
 */
export function label(g, text, o = {}) {
  const size = o.size ?? theme.size.body;
  const lh = size * (o.lineHeight ?? 1.25);
  const align = o.align ?? "left";
  const x = o.x ?? 0, y = o.y ?? 0;
  g.save();
  g.font = fontStr(o.weight, size, o.font);
  const lines = wrap(g, String(text), o.maxWidth ?? 0);
  let w = 0;
  for (const l of lines) w = Math.max(w, g.measureText(l).width);
  const h = lines.length * lh;
  const bl = o.baseline ?? "middle";
  const top = bl === "top" ? y : bl === "middle" ? y - h / 2 : bl === "alphabetic" ? y - h + lh * 0.25 : y - h;
  const left = align === "center" ? x - w / 2 : align === "right" || align === "end" ? x - w : x;
  const box = { x: left, y: top, w, h };
  const a = o.alpha ?? 1;
  if (a > 0) {
    if (a < 1) g.globalAlpha *= a;
    g.fillStyle = o.color ?? C.fg;
    g.textAlign = align;
    g.textBaseline = "middle";
    lines.forEach((l, i) => g.fillText(l, x, top + (i + 0.5) * lh));
    textBoxes.push({ text: String(text), ...toStage(g, box), overflow: !!o.maxWidth && w > o.maxWidth + 0.5 });
  }
  g.restore();
  return box;
}

/**
 * @typedef {Object} BoxOptions
 * @property {number} x
 * @property {number} y
 * @property {number} w
 * @property {number} h
 * @property {number} [r=14] corner radius
 * @property {string|null} [fill=theme.colors.panel]
 * @property {string|null} [stroke] border colour (a warm grey); null for none
 * @property {number} [lineWidth=2]
 * @property {string} [label] main text, centred, semibold
 * @property {number} [labelSize=theme.size.body]
 * @property {string} [labelColor=theme.colors.fg]
 * @property {"center"|"top"} [labelPos="center"] "top" puts the label in a header row (for containers)
 * @property {string} [sub] secondary line under the label, muted
 * @property {number} [subSize=theme.size.small]
 * @property {string} [subColor=theme.colors.muted]
 * @property {boolean} [shadow=true] soft drop shadow
 * @property {number[]} [dash] border dash pattern, e.g. [6, 6]
 * @property {number} [alpha=1]
 */

/**
 * Rounded box with optional label and secondary line.
 * @param {G} g @param {BoxOptions} o
 * @returns {Rect}
 */
export function box(g, o) {
  const { x, y, w, h } = o;
  const rect = { x, y, w, h };
  if (!begin(g, o.alpha)) return rect;
  const r = o.r ?? 14;
  const fill = o.fill === undefined ? C.panel : o.fill;
  const stroke = o.stroke === undefined ? BORDER : o.stroke;
  roundRect(g, x, y, w, h, r);
  if (fill) {
    if (o.shadow !== false) {
      g.save();
      g.shadowColor = SHADOW; g.shadowBlur = 18; g.shadowOffsetY = 4;
      g.fillStyle = fill; g.fill();
      g.restore();
    } else { g.fillStyle = fill; g.fill(); }
  }
  if (stroke) {
    g.lineWidth = o.lineWidth ?? 2;
    g.strokeStyle = stroke;
    if (o.dash) g.setLineDash(o.dash);
    g.stroke();
    g.setLineDash([]);
  }
  const ls = o.labelSize ?? theme.size.body, ss = o.subSize ?? theme.size.small;
  const maxWidth = Math.max(10, w - Math.min(24, w * 0.15));
  const L = { align: /** @type {CanvasTextAlign} */ ("center"), size: ls, weight: 600, color: o.labelColor ?? C.fg, maxWidth };
  const S = { align: /** @type {CanvasTextAlign} */ ("center"), size: ss, color: o.subColor ?? C.muted, maxWidth };
  // Measure first (alpha 0 draws nothing) so wrapped lines stay centred.
  const lh = o.label != null ? label(g, o.label, { ...L, alpha: 0 }).h : 0;
  const sh = o.sub != null ? label(g, o.sub, { ...S, alpha: 0 }).h : 0;
  const gap = lh && sh ? 2 : 0;
  const cx = x + w / 2;
  const top = o.labelPos === "top" ? y + 14 : y + h / 2 - (lh + gap + sh) / 2;
  if (o.label != null) label(g, o.label, { ...L, x: cx, y: top, baseline: "top" });
  if (o.sub != null) label(g, o.sub, { ...S, x: cx, y: top + lh + gap + (o.labelPos === "top" ? 2 : 0), baseline: "top" });
  g.restore();
  return rect;
}

/**
 * Text in a rounded "pill" (used by arrow and packet labels; also handy for tags).
 * @param {G} g @param {string} text
 * @param {{x: number, y: number, size?: number, color?: string, fill?: string, stroke?: string|null, weight?: number|string, padX?: number, padY?: number, alpha?: number, shadow?: boolean}} o
 * @returns {Rect} centred on (x, y)
 */
export function pill(g, text, o) {
  const size = o.size ?? theme.size.small;
  const tw = measure(g, text, { size, weight: o.weight ?? 600 });
  const pw = tw + 2 * (o.padX ?? 10), ph = size + 2 * (o.padY ?? 6);
  const rect = { x: o.x - pw / 2, y: o.y - ph / 2, w: pw, h: ph };
  if (!begin(g, o.alpha)) return rect;
  roundRect(g, rect.x, rect.y, pw, ph, ph / 2);
  if (o.shadow) { g.shadowColor = SHADOW; g.shadowBlur = 8; g.shadowOffsetY = 2; }
  g.fillStyle = o.fill ?? C.bg;
  g.fill();
  g.shadowColor = "transparent";
  if (o.stroke) { g.lineWidth = 1.5; g.strokeStyle = o.stroke; g.stroke(); }
  label(g, text, { x: o.x, y: o.y, size, align: "center", weight: o.weight ?? 600, color: o.color ?? C.fg });
  g.restore();
  return rect;
}

/** @param {G} g @param {number} x @param {number} y @param {number} angle @param {number} size @param {string} color */
function arrowHead(g, x, y, angle, size, color) {
  g.beginPath();
  g.moveTo(x, y);
  g.lineTo(x - size * Math.cos(angle - 0.42), y - size * Math.sin(angle - 0.42));
  g.lineTo(x - size * 0.72 * Math.cos(angle), y - size * 0.72 * Math.sin(angle));
  g.lineTo(x - size * Math.cos(angle + 0.42), y - size * Math.sin(angle + 0.42));
  g.closePath();
  g.fillStyle = color;
  g.fill();
}

/**
 * @typedef {Object} ArrowOptions
 * @property {PointLike} from
 * @property {PointLike} to
 * @property {number} [progress=1] draw only the first fraction (0..1), head follows the tip
 * @property {string} [color=theme.colors.fg]
 * @property {number} [width=2.5]
 * @property {number|false} [head=12] head size in px; 0 or false for none
 * @property {number[]} [dash] dash pattern, e.g. [8, 6]
 * @property {number} [curve=0] bend in px; positive bends left of travel (up for left-to-right)
 * @property {string} [label] text in a pill at the middle, fades in with progress
 * @property {number} [labelSize=theme.size.small]
 * @property {string} [labelColor] defaults to color
 * @property {number} [labelOffset=0] shift the label perpendicular to the arrow (px, + = left of travel)
 * @property {number} [alpha=1]
 */

/**
 * Straight or curved arrow, optionally partially drawn.
 * @param {G} g @param {ArrowOptions} o
 * @returns {Pt[]} the full arrow path (use with packet / along)
 */
export function arrow(g, o) {
  const pts = curvePoints(o.from, o.to, o.curve ?? 0);
  const prog = clamp(o.progress ?? 1);
  if (prog <= 0 || !begin(g, o.alpha)) return pts;
  const color = o.color ?? C.fg;
  const head = o.head === false ? 0 : o.head ?? 12;
  const width = o.width ?? 2.5;
  const part = slicePoints(pts, 0, prog);
  const L = cumLengths(part);
  const len = L[L.length - 1];
  const tip = pointAt(part, 1, L);
  const shaft = head && len > head ? slicePoints(part, 0, 1 - (head * 0.6) / len) : part;
  g.strokeStyle = color;
  g.lineWidth = width;
  g.lineCap = "round"; g.lineJoin = "round";
  if (o.dash) g.setLineDash(o.dash);
  polyline(g, shaft);
  g.stroke();
  g.setLineDash([]);
  if (head && len > 1) arrowHead(g, tip.x, tip.y, tip.angle, head, color);
  if (o.label) {
    const la = clamp((prog - 0.35) / 0.35);
    if (la > 0) {
      const m = pointAt(pts, 0.5);
      const off = o.labelOffset ?? 0;
      const nx = Math.sin(m.angle), ny = -Math.cos(m.angle);
      pill(g, o.label, { x: m.x + nx * off, y: m.y + ny * off, size: o.labelSize, color: o.labelColor ?? color, alpha: la });
    }
  }
  g.restore();
  return pts;
}

/**
 * Straight line, optionally partially drawn.
 * @param {G} g
 * @param {{from: PointLike, to: PointLike, color?: string, width?: number, dash?: number[], progress?: number, cap?: CanvasLineCap, alpha?: number}} o
 */
export function line(g, o) {
  const prog = clamp(o.progress ?? 1);
  if (prog <= 0 || !begin(g, o.alpha)) return;
  const a = pt(o.from), b = pt(o.to);
  g.strokeStyle = o.color ?? C.muted;
  g.lineWidth = o.width ?? 2;
  g.lineCap = o.cap ?? "round";
  if (o.dash) g.setLineDash(o.dash);
  g.beginPath();
  g.moveTo(a[0], a[1]);
  g.lineTo(lerp(a[0], b[0], prog), lerp(a[1], b[1], prog));
  g.stroke();
  g.restore();
}

/**
 * Circle with optional centred label.
 * @param {G} g
 * @param {{x: number, y: number, r?: number, fill?: string|null, stroke?: string|null, lineWidth?: number, label?: string, labelSize?: number, labelColor?: string, alpha?: number}} o
 */
export function circle(g, o) {
  if (!begin(g, o.alpha)) return;
  const r = o.r ?? 20;
  g.beginPath();
  g.arc(o.x, o.y, Math.max(0, r), 0, Math.PI * 2);
  const fill = o.fill === undefined ? C.panel : o.fill;
  const stroke = o.stroke === undefined ? C.fg : o.stroke;
  if (fill) { g.fillStyle = fill; g.fill(); }
  if (stroke) { g.lineWidth = o.lineWidth ?? 2; g.strokeStyle = stroke; g.stroke(); }
  if (o.label != null) label(g, o.label, { x: o.x, y: o.y, align: "center", size: o.labelSize ?? theme.size.small, weight: 600, color: o.labelColor ?? C.fg });
  g.restore();
}

/**
 * Polyline or smooth curve through points, optionally partially drawn.
 * @param {G} g
 * @param {{points: PointLike[], progress?: number, closed?: boolean, color?: string|null, width?: number, fill?: string|null, smooth?: boolean, dash?: number[], alpha?: number}} o
 * @returns {Pt[]} the sampled path
 */
export function path(g, o) {
  let pts = o.points.map(pt);
  if (o.closed && pts.length > 1) pts = o.smooth ? smoothPoints(pts, true) : [...pts, pts[0]];
  else if (o.smooth) pts = smoothPoints(pts, false);
  const prog = clamp(o.progress ?? 1);
  if (prog <= 0 || pts.length < 2 || !begin(g, o.alpha)) return pts;
  if (o.fill) {
    g.save();
    g.globalAlpha *= prog;
    polyline(g, pts); g.closePath();
    g.fillStyle = o.fill; g.fill();
    g.restore();
  }
  const color = o.color === undefined ? C.fg : o.color;
  if (color) {
    polyline(g, prog < 1 ? slicePoints(pts, 0, prog) : pts);
    if (o.closed && prog >= 1) g.closePath();
    g.strokeStyle = color;
    g.lineWidth = o.width ?? 2.5;
    g.lineCap = "round"; g.lineJoin = "round";
    if (o.dash) g.setLineDash(o.dash);
    g.stroke();
  }
  g.restore();
  return pts;
}

/**
 * @typedef {Object} PacketOptions
 * @property {PointLike[] | {from: PointLike, to: PointLike, curve?: number}} path points, or the same {from, to, curve} you gave arrow()
 * @property {number} p position along the path 0..1; nothing is drawn outside 0..1
 * @property {string} [color=theme.colors.accent]
 * @property {number} [r=9] dot radius (when there is no label)
 * @property {string} [label] draws a coloured pill with this text instead of a dot
 * @property {number} [labelSize=theme.size.small]
 * @property {string} [labelColor="#ffffff"]
 * @property {number} [trail=0.12] length of the fading trail, as a fraction of the path
 * @property {number} [fadeEnds=0] fade in over the first and out over the last fraction of the path (e.g. 0.12)
 * @property {number} [alpha=1]
 */

/**
 * Something travelling along a path: a dot or a labelled pill, with a fading trail.
 * @param {G} g @param {PacketOptions} o
 * @returns {Pt|null} current position, or null when p is outside 0..1
 */
export function packet(g, o) {
  const p = o.p;
  if (!(p >= 0 && p <= 1)) return null;
  const src = /** @type {any} */ (o.path);
  const pts = Array.isArray(src) ? src.map(pt) : curvePoints(src.from, src.to, src.curve ?? 0);
  const L = cumLengths(pts);
  const at = pointAt(pts, p, L);
  const fe = o.fadeEnds ?? 0;
  const endA = fe > 0 ? clamp(Math.min(p, 1 - p) / fe) ** 2 : 1;
  if (!begin(g, (o.alpha ?? 1) * endA)) return [at.x, at.y];
  const color = o.color ?? C.accent;
  const r = o.r ?? 9;
  const trail = o.trail ?? 0.12;
  if (trail > 0 && p > 0) {
    const t0 = Math.max(0, p - trail);
    const N = 10;
    g.lineCap = "round";
    for (let i = 0; i < N; i++) {
      const a = lerp(t0, p, i / N), b = lerp(t0, p, (i + 1) / N);
      g.strokeStyle = withAlpha(color, 0.35 * ((i + 1) / N));
      g.lineWidth = Math.max(2, r * 0.9) * ((i + 1) / N);
      polyline(g, slicePoints(pts, a, b));
      g.stroke();
    }
  }
  if (o.label) {
    pill(g, o.label, { x: at.x, y: at.y, size: o.labelSize, fill: color, color: o.labelColor ?? "#ffffff", shadow: true });
  } else {
    g.shadowColor = SHADOW; g.shadowBlur = 8; g.shadowOffsetY = 2;
    g.beginPath(); g.arc(at.x, at.y, r, 0, Math.PI * 2);
    g.fillStyle = color; g.fill();
  }
  g.restore();
  return [at.x, at.y];
}

/**
 * Emphasis ring around a rectangle, with a soft tint. Pass `pulse: ctx.t`
 * (or any time value) to make it breathe.
 * @param {G} g
 * @param {{x: number, y: number, w: number, h: number, r?: number, color?: string, pulse?: number, pad?: number, lineWidth?: number, fill?: boolean, alpha?: number}} o
 */
export function highlight(g, o) {
  if (!begin(g, o.alpha)) return;
  const color = o.color ?? C.accent;
  const k = o.pulse == null ? 0 : 0.5 + 0.5 * Math.sin(o.pulse * Math.PI * 2 * 0.8);
  const pad = (o.pad ?? 6) + k * 4;
  const r = (o.r ?? 12) + pad;
  roundRect(g, o.x - pad, o.y - pad, o.w + 2 * pad, o.h + 2 * pad, r);
  if (o.fill !== false) { g.fillStyle = withAlpha(color, 0.1 + 0.05 * k); g.fill(); }
  g.lineWidth = o.lineWidth ?? 3;
  g.strokeStyle = withAlpha(color, 0.9 - 0.3 * k);
  g.stroke();
  g.restore();
}

const KEYWORDS = new Set(("async await break case catch class const continue def default do elif else enum export extends " +
  "false finally fn for from func function if impl import in interface let loop match mod mut new nil None null " +
  "package pub return self Self static struct super switch this throw true True False try type typeof use var " +
  "void while with yield SELECT FROM WHERE JOIN INSERT UPDATE DELETE GET POST PUT HTTP").split(" "));
const CODE = { bg: "#2b2d31", fg: "#e8e6e3", kw: "#8ab4ff", str: "#a5d6a7", com: "#8b9099", num: "#ffb27a", gutter: "#6b7079" };
const TOKEN = /(\/\/.*$|#(?![0-9a-fA-F]{3,8}\b).*$)|("(?:[^"\\]|\\.)*"?|'(?:[^'\\]|\\.)*'?|`[^`]*`?)|(\b\d+(?:\.\d+)?\b)|([A-Za-z_][A-Za-z0-9_]*)|(\s+|.)/g;

/** @param {string} line @returns {{s: string, c: string}[]} */
function tokenize(line) {
  /** @type {{s: string, c: string}[]} */ const out = [];
  TOKEN.lastIndex = 0;
  let m;
  while ((m = TOKEN.exec(line)) && m[0].length) {
    const c = m[1] ? CODE.com : m[2] ? CODE.str : m[3] ? CODE.num : m[4] && KEYWORDS.has(m[4]) ? CODE.kw : CODE.fg;
    out.push({ s: m[0], c });
  }
  return out;
}

/**
 * @typedef {Object} CodeBlockOptions
 * @property {number} x
 * @property {number} y
 * @property {number} w
 * @property {string[]|string} lines
 * @property {number} [size=theme.size.code]
 * @property {number} [reveal=1] 0..1 fraction of characters typed (across all lines), with a caret
 * @property {number|number[]} [highlightLine=-1] 0-based line index (or indexes) to emphasise
 * @property {string} [title] small header text (e.g. a file name)
 * @property {boolean} [lineNumbers=false]
 * @property {number} [lineHeight=1.55]
 * @property {number} [pad=18]
 * @property {number} [alpha=1]
 */

/**
 * Dark code panel with simple language-agnostic colouring (strings, comments,
 * numbers, common keywords), typing reveal and line highlight.
 * @param {G} g @param {CodeBlockOptions} o
 * @returns {Rect}
 */
export function codeBlock(g, o) {
  const lines = Array.isArray(o.lines) ? o.lines : String(o.lines).split("\n");
  const size = o.size ?? theme.size.code;
  const lh = size * (o.lineHeight ?? 1.55);
  const pad = o.pad ?? 18;
  const head = o.title ? size * 1.9 : 0;
  const h = head + pad * 2 + lines.length * lh;
  const rect = { x: o.x, y: o.y, w: o.w, h };
  if (!begin(g, o.alpha)) return rect;
  g.save();
  g.shadowColor = SHADOW; g.shadowBlur = 18; g.shadowOffsetY = 4;
  roundRect(g, o.x, o.y, o.w, h, 12);
  g.fillStyle = CODE.bg; g.fill();
  g.restore();
  if (o.title) {
    g.fillStyle = "rgba(255,255,255,0.06)";
    g.fillRect(o.x, o.y + head - 1, o.w, 1);
    for (let i = 0; i < 3; i++) circle(g, { x: o.x + 20 + i * 16, y: o.y + head / 2, r: 4.5, fill: ["#ff6b6b", "#f7c948", "#5ccf7a"][i], stroke: null });
    label(g, o.title, { x: o.x + o.w / 2, y: o.y + head / 2, size: size * 0.8, align: "center", color: CODE.gutter, font: theme.font.mono });
  }
  const hl = Array.isArray(o.highlightLine) ? o.highlightLine : [o.highlightLine ?? -1];
  const total = lines.reduce((n, l) => n + l.length, 0);
  let budget = Math.floor(clamp(o.reveal ?? 1) * total + 1e-6);
  const gutter = o.lineNumbers ? size * 2.2 : 0;
  g.font = fontStr(400, size, theme.font.mono);
  g.textBaseline = "middle";
  g.textAlign = "left";
  const top = o.y + head + pad;
  const typing = (o.reveal ?? 1) < 1;
  for (let i = 0; i < lines.length; i++) {
    const cy = top + (i + 0.5) * lh;
    if (hl.includes(i)) {
      g.fillStyle = "rgba(138,180,255,0.14)";
      g.fillRect(o.x, cy - lh / 2, o.w, lh);
      g.fillStyle = CODE.kw;
      g.fillRect(o.x, cy - lh / 2, 4, lh);
    }
    if (o.lineNumbers) {
      g.fillStyle = CODE.gutter;
      g.textAlign = "right";
      g.fillText(String(i + 1), o.x + pad + gutter - size * 0.6, cy);
      g.textAlign = "left";
    }
    let x = o.x + pad + gutter;
    const len = lines[i].length;
    const drawn = Math.min(budget, len);
    let left = drawn;
    for (const tok of tokenize(lines[i])) {
      if (left <= 0) break;
      const s = tok.s.length <= left ? tok.s : tok.s.slice(0, left);
      left -= s.length;
      g.fillStyle = tok.c;
      g.fillText(s, x, cy);
      x += g.measureText(s).width;
    }
    budget -= drawn;
    if (typing && (drawn < len || budget === 0)) {
      g.fillStyle = CODE.fg;
      g.fillRect(x + 1, cy - size * 0.55, Math.max(2, size * 0.1), size * 1.1);
      break;
    }
  }
  textBoxes.push({ text: lines.join("\n"), ...toStage(g, rect), overflow: false });
  g.restore();
  return rect;
}

/**
 * Faint background grid.
 * @param {G} g
 * @param {{x?: number, y?: number, w?: number, h?: number, step?: number, color?: string, lineWidth?: number, major?: number, majorColor?: string, alpha?: number}} [o]
 */
export function grid(g, o = {}) {
  if (!begin(g, o.alpha)) return;
  const x0 = o.x ?? 0, y0 = o.y ?? 0, w = o.w ?? 1280, h = o.h ?? 720, s = o.step ?? 40;
  const major = o.major ?? 0;
  g.lineWidth = o.lineWidth ?? 1;
  for (let pass = 0; pass < (major ? 2 : 1); pass++) {
    g.beginPath();
    let k = 0;
    for (let x = x0; x <= x0 + w + 0.01; x += s, k++) {
      if (major && (pass === 1) !== (k % major === 0)) continue;
      g.moveTo(Math.round(x) + 0.5, y0); g.lineTo(Math.round(x) + 0.5, y0 + h);
    }
    k = 0;
    for (let y = y0; y <= y0 + h + 0.01; y += s, k++) {
      if (major && (pass === 1) !== (k % major === 0)) continue;
      g.moveTo(x0, Math.round(y) + 0.5); g.lineTo(x0 + w, Math.round(y) + 0.5);
    }
    g.strokeStyle = pass === 1 ? (o.majorColor ?? mix(C.grid, C.fg, 0.12)) : (o.color ?? C.grid);
    g.stroke();
  }
  g.restore();
}

/**
 * The first fraction p of a string (for typing effects).
 * @param {string} text @param {number} p 0..1
 */
export function typewriter(text, p) {
  const s = String(text);
  return s.slice(0, Math.floor(clamp(p) * s.length + 1e-6));
}

/**
 * Run fn with globalAlpha multiplied by alpha, restoring state afterwards.
 * Skips fn entirely when alpha <= 0.
 * @param {G} g @param {number} alpha @param {() => void} fn
 */
export function fade(g, alpha, fn) {
  if (!(alpha > 0)) return;
  g.save();
  g.globalAlpha *= clamp(alpha);
  try { fn(); } finally { g.restore(); }
}

export const draw = {
  box, label, arrow, line, circle, packet, highlight, codeBlock, path, grid, pill,
  typewriter, lerp, clamp, mix, along, fade,
  roundRect, measure, curvePoints, withAlpha,
  /** Text boxes recorded this frame (stage coordinates). Read-only for scenes. */
  _textBoxes: textBoxes,
  /** @internal used by mount */
  _beginFrame(/** @type {null|[number, number, number]} */ b) { textBoxes.length = 0; base = b; },
};
