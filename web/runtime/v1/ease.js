// @ts-check
/**
 * Easing functions. Each maps 0..1 to 0..1 (input is clamped first);
 * outBack and outElastic overshoot a little in between.
 * @module ease
 */

/** @typedef {(p: number) => number} Easing */

const c01 = (/** @type {number} */ p) => (p <= 0 ? 0 : p >= 1 ? 1 : p);

/** @type {Easing} */
const linear = (p) => c01(p);
/** Cubic ease-in. @type {Easing} */
const easeIn = (p) => { p = c01(p); return p * p * p; };
/** Cubic ease-out. @type {Easing} */
const easeOut = (p) => { p = c01(p); const q = 1 - p; return 1 - q * q * q; };
/** Cubic ease-in-out. @type {Easing} */
const inOut = (p) => {
  p = c01(p);
  return p < 0.5 ? 4 * p * p * p : 1 - Math.pow(-2 * p + 2, 3) / 2;
};
/** Ease-out with a small overshoot (about 10%). @type {Easing} */
const outBack = (p) => {
  p = c01(p);
  if (p === 0 || p === 1) return p;
  const c1 = 1.70158, c3 = c1 + 1;
  return 1 + c3 * Math.pow(p - 1, 3) + c1 * Math.pow(p - 1, 2);
};
/** Springy ease-out. @type {Easing} */
const outElastic = (p) => {
  p = c01(p);
  if (p === 0 || p === 1) return p;
  const c4 = (2 * Math.PI) / 3;
  return Math.pow(2, -10 * p) * Math.sin((p * 10 - 0.75) * c4) + 1;
};
/**
 * Staircase easing with n equal steps; reaches 1 only at p = 1.
 * @param {number} n number of steps (>= 1)
 * @returns {Easing}
 */
const step = (n) => {
  const k = Math.max(1, Math.floor(n));
  return (p) => { p = c01(p); return p >= 1 ? 1 : Math.floor(p * k) / k; };
};

export const ease = Object.freeze({
  linear,
  in: easeIn,
  out: easeOut,
  inOut,
  outBack,
  outElastic,
  step,
});
