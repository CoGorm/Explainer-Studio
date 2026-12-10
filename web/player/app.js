// Entry point: hash router. Owns the one PackageSession (kept while switching
// between Workspace, Studio and Theatre of the same package, so the clock, the
// audio and Studio's unsaved draft carry over) and mounts the views.

import { parseHash, replaceHash } from "./router.js";
import { store } from "./store.js";
import { initTheme } from "./theme.js";
import { PackageSession } from "./session.js";
import { mountDashboard } from "./views/dashboard.js";
import { mountWorkspace } from "./views/workspace.js";
import { mountStudio } from "./views/studio.js";
import { mountTheatre } from "./views/theatre.js";
import { closeDrawer } from "./ui/overlay.js";

const root = /** @type {HTMLElement} */ (document.getElementById("app"));

/** @type {PackageSession|null} */ let session = null;
/** @type {{key:string, destroy:() => void}|null} */ let view = null;
/** @type {"w"|"s"|"t"} */ let lastMode = "w";
let lastHash = location.hash;

const MOUNT = { w: mountWorkspace, s: mountStudio, t: mountTheatre };

/** Studio edits that would be lost by leaving this package. */
function hasUnsavedDraft() {
  return !!(session && session.draft && JSON.stringify(session.draft) !== JSON.stringify(session.manifest));
}

function route() {
  const r = parseHash();
  const leavingPkg = session && (r.view === "home" || r.slug !== session.slug);
  if (leavingPkg && hasUnsavedDraft() && !confirm("Leave without saving your Studio changes?")) {
    replaceHash(lastHash);
    return;
  }
  lastHash = location.hash;
  closeDrawer();

  if (r.view === "home") {
    if (view?.key === "home") return;
    teardownView();
    dropSession();
    document.title = "Explainer Studio";
    view = { key: "home", destroy: mountDashboard(root) };
    return;
  }

  let fresh = false;
  if (session && session.slug !== r.slug) dropSession();
  if (!session) {
    session = new PackageSession(r.slug);
    session.open({ t: r.t, c: r.c });
    fresh = true;
  } else if (session.core && (r.t != null || r.c)) {
    // An explicit deep link on the open package.
    if (r.c) session.core.jumpChapterId(r.c);
    else if (r.t != null && Math.abs(r.t - session.core.t) > 0.5) session.core.seek(r.t);
  }

  const key = `${r.mode}:${r.slug}`;
  if (view?.key === key && !fresh) return;
  const prevMode = view && view.key.startsWith(`${lastMode}:`) ? lastMode : "w";
  teardownView();
  view = { key, destroy: MOUNT[r.mode](root, session, { prevMode: r.mode === "t" ? prevMode : r.mode }) };
  if (r.mode !== "t") lastMode = r.mode;
}

function teardownView() {
  if (!view) return;
  view.destroy();
  view = null;
}
function dropSession() {
  session?.destroy();
  session = null;
}

window.addEventListener("beforeunload", (e) => { if (hasUnsavedDraft()) { e.preventDefault(); e.returnValue = ""; } });
window.addEventListener("hashchange", route);
initTheme();
store.start();
route();
