// Log drawer: streams a job's log (GET /api/jobs/<id>/log?from=<offset>),
// polling while the job is active.

import { h } from "../dom.js";
import { fetchJobLog } from "../api.js";
import { store, isActive } from "../store.js";
import { openDrawer } from "./overlay.js";
import { jobTitle, jobStatusLine } from "./jobs.js";

const MAX_CHARS = 400_000;

/** @param {string} jobId */
export function openLogDrawer(jobId) {
  let offset = 0, alive = true, timer = 0;
  const pre = h("pre", { class: "log" });
  const status = h("div", { class: "log-status" });
  const head = h("div", { class: "log-head" }, h("div", { class: "log-title" }), status);
  const body = h("div", { class: "log-wrap" }, head, pre);
  const unsub = store.on("job", (j) => { if (j.id === jobId) renderHead(); });

  function renderHead() {
    const j = store.jobs.get(jobId);
    /** @type {HTMLElement} */ (head.firstElementChild).textContent = j ? jobTitle(j) : jobId;
    status.textContent = j ? jobStatusLine(j) : "";
  }

  async function poll() {
    if (!alive) return;
    try {
      const { text, size } = await fetchJobLog(jobId, offset);
      if (!alive) return;
      if (text) {
        const atBottom = pre.scrollTop + pre.clientHeight >= pre.scrollHeight - 24;
        let s = (pre.textContent || "") + text;
        if (s.length > MAX_CHARS) s = "…\n" + s.slice(-MAX_CHARS);
        pre.textContent = s;
        if (atBottom) pre.scrollTop = pre.scrollHeight;
      }
      offset = size;
    } catch (e) {
      if (!pre.textContent) pre.textContent = `Could not read the log: ${/** @type {Error} */ (e).message}`;
    }
    const j = store.jobs.get(jobId);
    const active = !j || isActive(j);
    timer = window.setTimeout(poll, active ? 1000 : 4000);
  }

  renderHead();
  poll();
  return openDrawer("Run log", body, {
    wide: true,
    onClose: () => { alive = false; clearTimeout(timer); unsub(); },
  });
}
