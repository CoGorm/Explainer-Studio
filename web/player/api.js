// Client for the xp serve HTTP API: CONTRACT section 4 (library, packages)
// and section 9 (App API v2: folders, notes, manifest editing, jobs, settings).
// No DOM. Every call throws an ApiError on a non-2xx status.

/**
 * @typedef {{slug:string, title:string, summary:string, format:string,
 *            duration:number|null, chapters:number, updated:number,
 *            source:"library"|"workspace", folder?:string, jobs?:number}} LibraryEntry
 * @typedef {{id:string, t:number, cue:string|null, chapter:string|null, text:string,
 *            created:number, resolved:boolean}} Note
 * @typedef {{id:string, kind:"gen"|"build"|"revise"|"publish", params:any, slug:string|null,
 *            title:string|null, state:"queued"|"running"|"done"|"failed"|"cancelled",
 *            stage:string|null, progress:{done:number,total:number}|null, message:string|null,
 *            created:number, started:number|null, finished:number|null, exitCode:number|null}} Job
 * @typedef {{theme:"dark"|"light"|"system", defaultQuality:"draft"|"standard"|"best"}} Settings
 */

export class ApiError extends Error {
  /** @param {string} message @param {number} status @param {any} body */
  constructor(message, status, body) {
    super(message);
    this.status = status;
    this.body = body;
  }
}

const enc = encodeURIComponent;

/**
 * @param {string} method @param {string} url @param {any} [body]
 * @returns {Promise<any>} parsed JSON, or null for 204 / empty bodies
 */
async function req(method, url, body) {
  /** @type {RequestInit} */
  const init = { method, cache: "no-store", headers: {} };
  if (body !== undefined) {
    init.body = JSON.stringify(body);
    /** @type {Record<string,string>} */ (init.headers)["Content-Type"] = "application/json";
  }
  const r = await fetch(url, init);
  const text = await r.text();
  let data = null;
  if (text) { try { data = JSON.parse(text); } catch { data = text; } }
  if (!r.ok) {
    const msg = data && typeof data === "object" && data.error ? data.error : `${method} ${url}: ${r.status}`;
    throw new ApiError(msg, r.status, data);
  }
  return data;
}

// ---- Library and packages (section 4) ---------------------------------------

/** @returns {Promise<LibraryEntry[]>} */
export const fetchLibrary = () => req("GET", "/api/library");

/** @param {string} slug @returns {Promise<{manifest:any, timeline:any}|null>} null when missing */
export async function fetchPackage(slug) {
  try { return await req("GET", `/api/p/${enc(slug)}`); } catch (e) {
    if (e instanceof ApiError && e.status === 404) return null;
    throw e;
  }
}

// ---- Folders ------------------------------------------------------------------

/** @returns {Promise<string[]>} */
export async function fetchFolders() {
  const d = await req("GET", "/api/folders");
  return (d && d.folders) || [];
}
/** @param {string} path */
export const createFolder = (path) => req("POST", "/api/folders", { path });
/** @param {string} path */
export const deleteFolder = (path) => req("DELETE", "/api/folders", { path });
/** @param {string} slug @param {string} folder "" = root */
export const moveToFolder = (slug, folder) => req("PUT", `/api/p/${enc(slug)}/folder`, { folder });

// ---- Notes --------------------------------------------------------------------

/** @param {string} slug @returns {Promise<Note[]>} */
export async function fetchNotes(slug) {
  const d = await req("GET", `/api/p/${enc(slug)}/notes`);
  return (d && d.notes) || [];
}
/** @param {string} slug @param {number} t @param {string} text @returns {Promise<Note>} */
export const addNote = (slug, t, text) => req("POST", `/api/p/${enc(slug)}/notes`, { t: Math.round(t * 1000) / 1000, text });
/** @param {string} slug @param {string} id @param {{text?:string, resolved?:boolean}} patch @returns {Promise<Note>} */
export const patchNote = (slug, id, patch) => req("PATCH", `/api/p/${enc(slug)}/notes/${enc(id)}`, patch);
/** @param {string} slug @param {string} id */
export const deleteNote = (slug, id) => req("DELETE", `/api/p/${enc(slug)}/notes/${enc(id)}`);

// ---- Editing (Studio) -----------------------------------------------------------

/**
 * Save explainer.json. Throws ApiError (status 422, body.issues) when the schema check fails.
 * @param {string} slug @param {any} manifest @returns {Promise<{ok:boolean, stale:boolean}>}
 */
export const saveManifest = (slug, manifest) => req("PUT", `/api/p/${enc(slug)}/manifest`, manifest);
/** @param {string} slug @returns {Promise<any>} the `xp validate --json` report */
export const validatePackage = (slug) => req("GET", `/api/p/${enc(slug)}/validate`);
/** @param {string} slug @param {string} file e.g. "ch-why" @returns {Promise<string>} */
export async function fetchSceneFile(slug, file) {
  const r = await fetch(`/api/p/${enc(slug)}/scene/${enc(file)}`, { cache: "no-store" });
  if (!r.ok) throw new ApiError(`scene/${file}: ${r.status}`, r.status, null);
  return r.text();
}

// ---- Jobs -------------------------------------------------------------------------

/** @returns {Promise<Job[]>} */
export async function fetchJobs() {
  const d = await req("GET", "/api/jobs");
  return (d && d.jobs) || [];
}
/** @param {Job["kind"]} kind @param {any} params @returns {Promise<Job>} */
export const createJob = (kind, params) => req("POST", "/api/jobs", { kind, params });
/** @param {string} id @returns {Promise<Job>} */
export const fetchJob = (id) => req("GET", `/api/jobs/${enc(id)}`);
/** @param {string} id */
export const cancelJob = (id) => req("POST", `/api/jobs/${enc(id)}/cancel`);
/**
 * Read the job log from a byte offset.
 * @param {string} id @param {number} from
 * @returns {Promise<{text:string, size:number}>} size = total log size (next offset)
 */
export async function fetchJobLog(id, from) {
  const r = await fetch(`/api/jobs/${enc(id)}/log?from=${from}`, { cache: "no-store" });
  if (!r.ok) throw new ApiError(`log: ${r.status}`, r.status, null);
  const buf = await r.arrayBuffer();
  const size = Number(r.headers.get("X-Log-Size"));
  return { text: new TextDecoder().decode(buf), size: isFinite(size) && size > 0 ? size : from + buf.byteLength };
}

// ---- Voices --------------------------------------------------------------------------

/**
 * Engines and voices for the Studio voice picker, plus the user's default voice.
 * @returns {Promise<{engines:{engine:string, defaultVoice:string, backends:string[], voices:string[]}[],
 *                    default:{engine:string, voice:string, pace:number}|null}>}
 */
export const fetchVoices = () => req("GET", "/api/voices");

// ---- Settings ------------------------------------------------------------------------

/** @returns {Promise<Settings>} */
export const fetchSettings = () => req("GET", "/api/settings");
/** @param {Settings} s */
export const saveSettings = (s) => req("PUT", "/api/settings", s);
