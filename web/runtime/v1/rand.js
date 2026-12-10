// @ts-check
/**
 * Deterministic PRNG (mulberry32). Never use Math.random in scenes.
 * @module rand
 */

/**
 * Create a seeded random generator.
 * @param {number|string} [seed=1] integer seed, or a string that is hashed
 * @returns {() => number} function returning floats in [0, 1)
 * @example
 * const r = rand(42);
 * const xs = Array.from({ length: 10 }, () => 100 + r() * 1080);
 */
export function rand(seed = 1) {
  let a = typeof seed === "string" ? hashString(seed) : (Math.floor(Number(seed)) || 0) >>> 0;
  return function next() {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** FNV-1a 32-bit. @param {string} s */
function hashString(s) {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return h >>> 0;
}
