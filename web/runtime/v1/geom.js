// @ts-check
/**
 * Small geometry and colour helpers shared by draw.js. Pure functions.
 * @module geom
 */

/** @typedef {[number, number]} Pt */
/** @typedef {Pt | {x: number, y: number}} PointLike */

/** @param {number} v @param {number} [lo=0] @param {number} [hi=1] */
export const clamp = (v, lo = 0, hi = 1) => (v < lo ? lo : v > hi ? hi : v);
/** @param {number} a @param {number} b @param {number} p */
export const lerp = (a, b, p) => a + (b - a) * p;

/** @param {PointLike} p @returns {Pt} */
export function pt(p) {
  if (Array.isArray(p)) return [+p[0], +p[1]];
  if (p && typeof p === "object") return [+p.x, +p.y];
  throw new Error("xp runtime: expected a point [x, y] or {x, y}, got " + JSON.stringify(p));
}

/**
 * Points of a straight or bent (quadratic) segment from `from` to `to`.
 * Positive `curve` bends to the left of the direction of travel
 * (upwards for a left-to-right arrow); the value is the offset in pixels of
 * the control point from the midpoint.
 * @param {PointLike} from @param {PointLike} to @param {number} [curve=0] @param {number} [n=40]
 * @returns {Pt[]}
 */
export function curvePoints(from, to, curve = 0, n = 40) {
  const a = pt(from), b = pt(to);
  if (!curve) return [a, b];
  const dx = b[0] - a[0], dy = b[1] - a[1];
  const len = Math.hypot(dx, dy) || 1;
  const cx = (a[0] + b[0]) / 2 + (dy / len) * curve;
  const cy = (a[1] + b[1]) / 2 + (-dx / len) * curve;
  /** @type {Pt[]} */ const out = [];
  for (let i = 0; i <= n; i++) {
    const s = i / n, u = 1 - s;
    out.push([u * u * a[0] + 2 * u * s * cx + s * s * b[0], u * u * a[1] + 2 * u * s * cy + s * s * b[1]]);
  }
  return out;
}

/**
 * Catmull-Rom smoothing of a polyline (passes through every point).
 * @param {Pt[]} pts @param {boolean} [closed=false] @param {number} [per=12]
 * @returns {Pt[]}
 */
export function smoothPoints(pts, closed = false, per = 12) {
  if (pts.length < 3) return pts.slice();
  const n = pts.length;
  const get = (/** @type {number} */ i) =>
    closed ? pts[(i + n) % n] : pts[Math.max(0, Math.min(n - 1, i))];
  /** @type {Pt[]} */ const out = [];
  const segs = closed ? n : n - 1;
  for (let i = 0; i < segs; i++) {
    const p0 = get(i - 1), p1 = get(i), p2 = get(i + 1), p3 = get(i + 2);
    for (let k = 0; k < per; k++) {
      const s = k / per, s2 = s * s, s3 = s2 * s;
      out.push([
        0.5 * (2 * p1[0] + (-p0[0] + p2[0]) * s + (2 * p0[0] - 5 * p1[0] + 4 * p2[0] - p3[0]) * s2 + (-p0[0] + 3 * p1[0] - 3 * p2[0] + p3[0]) * s3),
        0.5 * (2 * p1[1] + (-p0[1] + p2[1]) * s + (2 * p0[1] - 5 * p1[1] + 4 * p2[1] - p3[1]) * s2 + (-p0[1] + 3 * p1[1] - 3 * p2[1] + p3[1]) * s3),
      ]);
    }
  }
  out.push(closed ? out[0] : pts[n - 1]);
  return out;
}

/** @param {Pt[]} pts @returns {number[]} cumulative lengths, first 0 */
export function cumLengths(pts) {
  const L = [0];
  for (let i = 1; i < pts.length; i++) {
    L.push(L[i - 1] + Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]));
  }
  return L;
}

/**
 * Point at arc-length fraction p (0..1) along a polyline, plus the tangent angle.
 * @param {Pt[]} pts @param {number} p @param {number[]} [L]
 * @returns {{x: number, y: number, angle: number, index: number}}
 */
export function pointAt(pts, p, L = cumLengths(pts)) {
  if (pts.length === 0) return { x: 0, y: 0, angle: 0, index: 0 };
  if (pts.length === 1) return { x: pts[0][0], y: pts[0][1], angle: 0, index: 0 };
  const total = L[L.length - 1];
  const d = clamp(p) * total;
  let i = 1;
  while (i < L.length - 1 && L[i] < d) i++;
  const seg = L[i] - L[i - 1] || 1;
  const s = clamp((d - L[i - 1]) / seg);
  const a = pts[i - 1], b = pts[i];
  return { x: lerp(a[0], b[0], s), y: lerp(a[1], b[1], s), angle: Math.atan2(b[1] - a[1], b[0] - a[0]), index: i };
}

/**
 * The part of a polyline between arc-length fractions p0 and p1.
 * @param {Pt[]} pts @param {number} p0 @param {number} p1
 * @returns {Pt[]}
 */
export function slicePoints(pts, p0, p1) {
  if (pts.length < 2) return pts.slice();
  const L = cumLengths(pts);
  const a = pointAt(pts, p0, L), b = pointAt(pts, p1, L);
  /** @type {Pt[]} */ const out = [[a.x, a.y]];
  for (let i = a.index; i < b.index; i++) out.push(pts[i]);
  out.push([b.x, b.y]);
  return out;
}

/**
 * Point at arc-length fraction p along a list of points.
 * @param {PointLike[]} points @param {number} p
 * @returns {Pt}
 */
export function along(points, p) {
  const q = pointAt(points.map(pt), p);
  return [q.x, q.y];
}

/** @param {string} hex @returns {[number, number, number]} */
export function hexToRgb(hex) {
  let h = String(hex).trim().replace(/^#/, "");
  if (h.length === 3 || h.length === 4) h = h.slice(0, 3).split("").map((c) => c + c).join("");
  if (!/^[0-9a-fA-F]{6}/.test(h)) throw new Error(`xp runtime: mix() expects hex colours like "#2d6cdf", got "${hex}"`);
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

/**
 * Blend two hex colours. p = 0 gives a, p = 1 gives b.
 * @param {string} a @param {string} b @param {number} p
 * @returns {string} "#rrggbb"
 */
export function mix(a, b, p) {
  const A = hexToRgb(a), B = hexToRgb(b), s = clamp(p);
  const h = (/** @type {number} */ v) => Math.round(v).toString(16).padStart(2, "0");
  return "#" + h(lerp(A[0], B[0], s)) + h(lerp(A[1], B[1], s)) + h(lerp(A[2], B[2], s));
}

/** Hex colour plus alpha -> "rgba(...)". Non-hex colours are returned unchanged. @param {string} c @param {number} a */
export function withAlpha(c, a) {
  if (typeof c !== "string" || c[0] !== "#") return c;
  const [r, g, b] = hexToRgb(c);
  return `rgba(${r},${g},${b},${clamp(a)})`;
}
