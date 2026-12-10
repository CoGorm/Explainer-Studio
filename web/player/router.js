// Hash routing.
//   #/                      dashboard (home)
//   #/w/<slug>              workspace (the three-panel normal view)
//   #/s/<slug>              studio (full editing)
//   #/t/<slug>              theatre (cinema watching)
//   #/play/<slug>           alias for the workspace (what `xp gui <slug>` opens)
// The three package views accept `&t=SECONDS` or `&c=<chapter-id>` deep links.

/** @typedef {"w"|"s"|"t"} Mode */
/** @typedef {{view:"home"} | {view:"pkg", mode:Mode, slug:string, t:number|null, c:string|null}} Route */

const MODES = /** @type {Record<string, Mode>} */ ({ w: "w", s: "s", t: "t", play: "w" });

/** @param {string} [hash] @returns {Route} */
export function parseHash(hash = location.hash) {
  const h = hash.replace(/^#/, "");
  const [path, ...rest] = h.split("&");
  const params = new URLSearchParams(rest.join("&"));
  const m = /^\/(w|s|t|play)\/([a-z0-9-]+)\/?$/i.exec(path || "");
  if (!m) return { view: "home" };
  const tRaw = params.get("t");
  const t = tRaw != null && tRaw !== "" && isFinite(Number(tRaw)) ? Math.max(0, Number(tRaw)) : null;
  return { view: "pkg", mode: MODES[m[1].toLowerCase()], slug: m[2], t, c: params.get("c") };
}

/**
 * @param {Mode} mode @param {string} slug
 * @param {{t?:number|null, c?:string|null}} [opts]
 */
export function pkgHash(mode, slug, opts = {}) {
  let h = `#/${mode}/${slug}`;
  if (opts.c) h += `&c=${encodeURIComponent(opts.c)}`;
  else if (opts.t != null && opts.t > 0) h += `&t=${Math.round(opts.t * 1000) / 1000}`;
  return h;
}

/** Back-compat helper: workspace deep link. @param {string} slug @param {{t?:number, c?:string}} [opts] */
export const playHash = (slug, opts = {}) => pkgHash("w", slug, opts);

/** Update the hash without a history entry or a hashchange event. @param {string} h */
export function replaceHash(h) {
  if (location.hash !== h) history.replaceState(history.state, "", h);
}

/** @param {string} h */
export function go(h) { location.hash = h; }
