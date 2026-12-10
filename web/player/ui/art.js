// Decorative thumbnail art for explainers that have no rendered thumbnail:
// the motifs from the design, picked deterministically from the slug.

const MOTIFS = [
  ["M20 30h34v30H20zM106 30h34v30h-34z", "M56 45h46", 79, 45, 3.5, "#2f5d9e"],
  ["M16 72h128M16 72V18", "M16 68L44 40L48 56L80 28L84 50L120 22L124 46L144 34", 120, 22, 3.5, "#d9502b"],
  ["M12 45C27 15 42 15 57 45S87 75 102 45S132 15 147 45", "M12 45C27 75 42 75 57 45S87 15 102 45S132 75 147 45", 57, 45, 3.5, "#7a4a8c"],
  ["M80 28v12M80 40L46 62M80 40l34 24", "M46 62h0", 114, 64, 5, "#12806a"],
  ["M18 32h124v26H18zM60 32v26M90 32v26M112 32v26", "M60 32h30v26H60z", 0, 0, 0, "#2f5d9e"],
  ["M28 26h104v38H28zM54 26v38M80 26v38M106 26v38M28 45h104", "M80 26h26v19H80z", 0, 0, 0, "#c98a14"],
  ["M44 74L72 46L112 36", "M36 74h16", 112, 36, 4, "#12806a"],
  ["M26 30h108M26 42h76M26 54h92M26 66h48", "M78 61v10", 0, 0, 0, "#d9502b"],
];

/** @param {string} s */
function hash(s) {
  let x = 2166136261;
  for (let i = 0; i < s.length; i++) { x ^= s.charCodeAt(i); x = Math.imul(x, 16777619); }
  return x >>> 0;
}

/** SVG markup (viewBox 160x90) for a slug. @param {string} slug @param {number} [opacity] */
export function motifSvg(slug, opacity = 1) {
  const [d1, d2, cx, cy, r, col] = MOTIFS[hash(slug) % MOTIFS.length];
  return `<svg viewBox="0 0 160 90" width="100%" height="100%" aria-hidden="true" style="opacity:${opacity}">` +
    `<path d="${d1}" fill="none" stroke="#22201c" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>` +
    `<path d="${d2}" fill="none" stroke="${col}" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>` +
    (r ? `<circle cx="${cx}" cy="${cy}" r="${r}" fill="${col}"/>` : "") + `</svg>`;
}
