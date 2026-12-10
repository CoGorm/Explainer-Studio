// Job cards ("Being made", queued, finished) and the jobs drawer behind the
// rail's "Generation runs" button.

import { h, icon, relDay } from "../dom.js";
import { cancelJob } from "../api.js";
import { store, isActive } from "../store.js";
import { openDrawer } from "./overlay.js";
import { openLogDrawer } from "./log-drawer.js";

/** @typedef {import("../api.js").Job} Job */

const QUALITY = /** @type {Record<string,string>} */ ({ draft: "Draft", standard: "Standard", best: "Best" });
const KIND = /** @type {Record<string,string>} */ ({ gen: "Generate", build: "Build voice", revise: "Revise", publish: "Publish" });

/** @param {Job} j */
export function jobTitle(j) {
  if (j.title) return j.title;
  if (j.kind === "gen") return j.params?.topic || "New explainer";
  const slug = j.slug || j.params?.slug || "";
  const e = slug ? store.entry(slug) : null;
  return e ? e.title : slug || KIND[j.kind] || j.kind;
}

/** Folder / quality / kind line under the title. @param {Job} j */
export function jobMeta(j) {
  if (j.kind === "gen") {
    const parts = [];
    const folder = j.params?.folder;
    parts.push(folder ? folder.split("/").join(" / ") : "Library");
    if (j.params?.quality) parts.push(QUALITY[j.params.quality] || j.params.quality);
    return parts.join(" · ");
  }
  const p = j.params || {};
  let what = KIND[j.kind] || j.kind;
  if (j.kind === "build" && p.draft) what += " (draft)";
  if (j.kind === "revise") what = p.useNotes ? "Revise with notes" : p.cue ? `Redo visual · ${p.cue}` : "Revise";
  if (p.chapter && !p.cue) what += ` · ${p.chapter}`;
  return what;
}

/** One-line status. @param {Job} j */
export function jobStatusLine(j) {
  switch (j.state) {
    case "queued": return "Queued";
    case "running": {
      const p = j.progress;
      const s = j.stage || "Running";
      return p && p.total ? `${s} · ${p.done} of ${p.total} ready` : s;
    }
    case "done": return `Finished ${relDay(j.finished)}`;
    case "failed": return `Failed${j.exitCode != null ? ` (exit ${j.exitCode})` : ""} ${relDay(j.finished)}`;
    case "cancelled": return `Stopped ${relDay(j.finished)}`;
  }
  return j.state;
}

/** Segmented progress bar. @param {Job} j */
export function jobBar(j) {
  const p = j.progress;
  if (!p || !p.total) return h("div", { class: "bar bar--job bar--busy" }, h("i", {}));
  const n = Math.min(p.total, 40);
  const done = Math.round((p.done / p.total) * n);
  return h("div", { class: "bar bar--job" }, ...Array.from({ length: n }, (_, i) =>
    h("i", { class: i < done ? "is-done" : i === done && j.state === "running" ? "is-live" : "" })));
}

/** @param {Job} j */
async function stop(j) {
  try { await cancelJob(j.id); } catch { /* the job event will tell */ }
}

/**
 * A running job: title, meta, bar, stage, message, View log / Stop.
 * @param {Job} j
 */
export function runningCard(j) {
  return h("div", { class: "jobcard", "data-job": j.id },
    h("div", { class: "jobcard__title" }, jobTitle(j)),
    h("div", { class: "jobcard__meta" }, jobMeta(j)),
    jobBar(j),
    h("div", { class: "jobcard__stage" }, jobStatusLine(j)),
    j.message ? h("div", { class: "jobcard__msg" }, j.message) : null,
    h("div", { class: "jobcard__actions" },
      h("button", { class: "btn btn--sm", type: "button", onclick: () => openLogDrawer(j.id) }, "View log"),
      h("button", { class: "btn btn--sm", type: "button", title: "Stop this run", onclick: () => stop(j) }, "Stop")));
}

/** @param {Job} j @param {number} pos 1 = starts next */
export function queuedCard(j, pos) {
  return h("div", { class: "jobcard jobcard--queued", "data-job": j.id },
    h("div", { class: "jobcard__row" },
      h("div", { class: "jobcard__title" }, jobTitle(j)),
      h("button", { class: "ib ib--xs", type: "button", title: "Remove from queue", "aria-label": "Remove from queue", html: icon("close", 13), onclick: () => stop(j) })),
    h("div", { class: "jobcard__meta" }, `${jobMeta(j)} · queued, ${pos === 1 ? "starts next" : `#${pos} in line`}`));
}

/** @param {Job} j */
export function finishedItem(j) {
  const bad = j.state === "failed";
  return h("div", { class: "jobdone" + (bad ? " is-failed" : ""), "data-job": j.id },
    h("div", { class: "jobdone__title" }, jobTitle(j)),
    h("div", { class: "jobdone__meta" }, `${jobMeta(j)} · `, h("span", { class: bad ? "live-t" : "" }, jobStatusLine(j)),
      " · ", h("button", { class: "linkbtn", type: "button", onclick: () => openLogDrawer(j.id) }, "log")));
}

/**
 * Render the job list sections into `el`: running cards, queued cards, finished.
 * @param {HTMLElement} el @param {{finished?:number, filter?:(j:Job) => boolean, emptyText?:string}} [opts]
 */
export function renderJobList(el, opts = {}) {
  const filter = opts.filter || (() => true);
  const active = store.activeJobs().filter(filter);
  const running = active.filter((j) => j.state === "running");
  const queued = active.filter((j) => j.state === "queued");
  const finished = store.jobList().filter((j) => !isActive(j) && filter(j)).slice(0, opts.finished ?? 3);
  const out = [];
  out.push(h("p", { class: "lab jobs__lab" }, "Being made"));
  if (!running.length && !queued.length) out.push(h("p", { class: "jobs__empty" }, opts.emptyText || "Nothing is being made right now."));
  out.push(...running.map(runningCard));
  out.push(...queued.map((j, i) => queuedCard(j, i + 1)));
  if (finished.length) {
    out.push(h("p", { class: "lab jobs__lab jobs__lab--fin" }, "Finished"));
    out.push(h("div", { class: "jobs__fin" }, ...finished.map(finishedItem)));
  }
  el.replaceChildren(...out);
}

/** The rail's jobs drawer (all jobs, live). */
export function openJobsDrawer() {
  const body = h("div", { class: "jobs jobs--drawer" });
  const render = () => renderJobList(body, { finished: 20 });
  render();
  const unsub = store.on("jobs", render);
  return openDrawer("Generation runs", body, { onClose: unsub });
}
