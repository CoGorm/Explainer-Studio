// @ts-check
/**
 * Default theme for runtime v1: a calm, warm "paper" palette with good
 * contrast at 1280x720. Frozen; scenes read from it but never mutate it.
 * @module theme
 */

/**
 * @typedef {Object} ThemeColors
 * @property {string} bg      Stage background.
 * @property {string} panel   Box / card fill.
 * @property {string} fg      Main ink (text, outlines).
 * @property {string} muted   Secondary text, inactive things.
 * @property {string} accent  Primary highlight (blue).
 * @property {string} accent2 Secondary highlight (orange).
 * @property {string} good    Success / acknowledged (green).
 * @property {string} warn    Caution (amber).
 * @property {string} bad     Error / reset (red).
 * @property {string} grid    Faint guide lines and borders.
 */

/**
 * @typedef {Object} Theme
 * @property {ThemeColors} colors
 * @property {{sans: string, mono: string}} font
 * @property {{title: number, body: number, small: number, code: number}} size
 */

/** @type {Theme} */
export const theme = deepFreeze({
  colors: {
    bg: "#f4f1ea",
    panel: "#ffffff",
    fg: "#2b2d31",
    muted: "#6b7079",
    accent: "#2d6cdf",
    accent2: "#c2410c",
    good: "#2f9e44",
    warn: "#d48806",
    bad: "#d6336c",
    grid: "#e2ddd1",
  },
  font: {
    sans: 'system-ui, -apple-system, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif',
    mono: 'ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace',
  },
  size: { title: 40, body: 22, small: 16, code: 18 },
});

/**
 * @template T
 * @param {T} o
 * @returns {T}
 */
function deepFreeze(o) {
  if (o && typeof o === "object") {
    for (const v of Object.values(o)) deepFreeze(v);
    Object.freeze(o);
  }
  return o;
}
