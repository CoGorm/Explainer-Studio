// Library tree (folders and explainers) for the left panel, plus the shared
// folder model and the explainer context menu (open / move / publish).
// Drag an explainer row or card onto a folder row to move it.

import { h, icon } from "../dom.js";
import { store } from "../store.js";
import { moveToFolder, createFolder, deleteFolder, createJob } from "../api.js";
import { go, pkgHash } from "../router.js";
import { showMenu, askText, toast } from "./overlay.js";

/** @typedef {import("../api.js").LibraryEntry} LibraryEntry */
/** @typedef {{path:string, name:string, folders:FolderNode[], items:LibraryEntry[], count:number}} FolderNode */

const OPEN_KEY = "xp.tree.open";
const DRAG_TYPE = "application/x-xp-slug";

/** @returns {Set<string>} */
function loadOpen() {
  try { return new Set(JSON.parse(localStorage.getItem(OPEN_KEY) || "[]")); } catch { return new Set(); }
}
/** @param {Set<string>} s */
function saveOpen(s) { try { localStorage.setItem(OPEN_KEY, JSON.stringify([...s])); } catch { /* ignore */ } }
export const openFolders = loadOpen();

/** Build the folder tree from the store. @returns {FolderNode} root */
export function folderTree() {
  const paths = new Set(store.folders);
  for (const e of store.library) if (e.folder) paths.add(e.folder);
  for (const p of [...paths]) { const parts = p.split("/"); for (let i = 1; i < parts.length; i++) paths.add(parts.slice(0, i).join("/")); }
  /** @type {Map<string, FolderNode>} */
  const nodes = new Map();
  const root = { path: "", name: "Library", folders: [], items: [], count: 0 };
  nodes.set("", root);
  for (const p of [...paths].sort((a, b) => a.localeCompare(b))) {
    const name = p.split("/").pop() || p;
    nodes.set(p, { path: p, name, folders: [], items: [], count: 0 });
  }
  for (const [p, n] of nodes) {
    if (!p) continue;
    const parent = nodes.get(p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : "") || root;
    parent.folders.push(n);
  }
  for (const e of [...store.library].sort((a, b) => a.title.localeCompare(b.title))) {
    (nodes.get(e.folder || "") || root).items.push(e);
  }
  /** @param {FolderNode} n @returns {number} */
  const count = (n) => (n.count = n.items.length + n.folders.reduce((a, f) => a + count(f), 0));
  count(root);
  return root;
}

/** @param {FolderNode} root @param {string} path */
export function findFolder(root, path) {
  if (!path) return root;
  /** @type {FolderNode|null} */ let hit = null;
  /** @param {FolderNode} n */
  const walk = (n) => { if (n.path === path) hit = n; else n.folders.forEach(walk); };
  walk(root);
  return hit;
}

/** Dot colour class for an explainer row. @param {string} slug */
export function liveState(slug) {
  const jobs = store.jobsFor(slug);
  if (jobs.some((j) => j.state === "running")) return "running";
  if (jobs.length) return "queued";
  return "";
}

/** Move a package, with a toast. @param {string} slug @param {string} folder */
export async function moveTo(slug, folder) {
  const e = store.entry(slug);
  if (e && (e.folder || "") === folder) return;
  try {
    await moveToFolder(slug, folder);
    await store.refreshLibrary();
    store.dispatchEvent(new CustomEvent("library", { detail: { slugs: [] } }));
    toast(`Moved to ${folder ? folder.split("/").join(" / ") : "Library"}`);
  } catch (err) { toast(`Could not move: ${/** @type {Error} */ (err).message}`, { error: true }); }
}

/** Ask for a folder name and create it under `parent`. @param {string} parent @returns {Promise<string|null>} */
export async function newFolderUnder(parent) {
  const name = await askText({ title: parent ? `New folder in ${parent.split("/").pop()}` : "New folder", label: "Name", placeholder: "e.g. Hardware", ok: "Create" });
  if (!name) return null;
  const clean = name.replace(/\//g, " ").trim();
  if (!clean) return null;
  const path = parent ? `${parent}/${clean}` : clean;
  try {
    await createFolder(path);
    openFolders.add(parent); saveOpen(openFolders);
    await store.refreshLibrary();
    store.dispatchEvent(new CustomEvent("library", { detail: { slugs: [] } }));
    return path;
  } catch (err) { toast(`Could not create the folder: ${/** @type {Error} */ (err).message}`, { error: true }); return null; }
}

/**
 * Context menu for an explainer (tree row or dashboard card).
 * @param {MouseEvent} ev @param {LibraryEntry} e
 */
export function explainerMenu(ev, e) {
  ev.preventDefault();
  const root = folderTree();
  /** @type {any[]} */ const folders = [];
  /** @param {FolderNode} n @param {number} d */
  const walk = (n, d) => { for (const f of n.folders) { folders.push({ path: f.path, label: `${" ".repeat(d)}${f.name}` }); walk(f, d + 1); } };
  walk(root, 0);
  const cur = e.folder || "";
  const xp1 = e.format === "xp/1";
  showMenu(ev.clientX, ev.clientY, [
    { label: "Open in Workspace", onclick: () => go(pkgHash("w", e.slug)) },
    { label: "Open in Studio", disabled: !xp1, onclick: () => go(pkgHash("s", e.slug)) },
    { label: "Watch in Theatre", onclick: () => go(pkgHash("t", e.slug)) },
    ...(e.source === "workspace" && xp1 ? [{ label: "Publish to library", onclick: () => publish(e) }] : []),
    "sep",
    { heading: "Move to" },
    { label: "Library (top level)", current: cur === "", onclick: () => moveTo(e.slug, "") },
    ...folders.map((f) => ({ label: f.label, current: f.path === cur, onclick: () => moveTo(e.slug, f.path) })),
    { label: "New folder…", onclick: async () => { const p = await newFolderUnder(cur); if (p) moveTo(e.slug, p); } },
  ]);
}

/** @param {LibraryEntry} e */
async function publish(e) {
  try { await createJob("publish", { slug: e.slug }); toast(`Publishing “${e.title}”`); } catch (err) { toast(`Could not publish: ${/** @type {Error} */ (err).message}`, { error: true }); }
}

/** Make an element a drag source for an explainer. @param {HTMLElement} el @param {string} slug */
export function makeDraggable(el, slug) {
  el.setAttribute("draggable", "true");
  el.addEventListener("dragstart", (e) => {
    e.dataTransfer?.setData(DRAG_TYPE, slug);
    e.dataTransfer?.setData("text/plain", slug);
    if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
    document.body.classList.add("is-dragging");
  });
  el.addEventListener("dragend", () => document.body.classList.remove("is-dragging"));
}

/** Make an element a drop target that moves explainers into `folder`. @param {HTMLElement} el @param {string} folder */
export function makeDropTarget(el, folder) {
  el.addEventListener("dragover", (e) => {
    if (!e.dataTransfer?.types.includes(DRAG_TYPE)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    el.classList.add("is-drop");
  });
  el.addEventListener("dragleave", () => el.classList.remove("is-drop"));
  el.addEventListener("drop", (e) => {
    el.classList.remove("is-drop");
    const slug = e.dataTransfer?.getData(DRAG_TYPE);
    if (!slug) return;
    e.preventDefault();
    moveTo(slug, folder);
  });
}

/**
 * The library tree panel.
 * @param {{
 *   selected?: () => string|null,         // selected folder (dashboard), null = none
 *   current?: string|null,                // open package slug (workspace)
 *   onFolder?: (path:string) => void,     // folder row clicked
 *   showRoot?: boolean,                   // "All explainers" row
 *   header?: HTMLElement,                 // replaces the plain "Library" label
 * }} o
 */
export function libraryTree(o) {
  const list = h("div", { class: "tree", role: "tree" });
  const el = h("aside", { class: "side", "aria-label": "Library" },
    o.header || h("p", { class: "lab side__lab" }, "Library"), list);

  function render() {
    const root = folderTree();
    const sel = o.selected ? o.selected() : null;
    const rows = [];
    if (o.showRoot) {
      const r = h("button", { class: "row" + (sel === "" ? " is-sel" : ""), type: "button", style: "padding-left:8px",
        onclick: () => o.onFolder?.("") }, "All explainers", h("span", { class: "row__count" }, String(root.count)));
      makeDropTarget(r, "");
      rows.push(r);
    }
    /** @param {FolderNode} n @param {number} depth */
    const walk = (n, depth) => {
      for (const f of n.folders) {
        const isOpen = openFolders.has(f.path);
        const r = h("button", { class: "row row--folder" + (sel === f.path ? " is-sel" : ""), type: "button", role: "treeitem",
          "aria-expanded": String(isOpen), style: `padding-left:${8 + depth * 14}px`, "data-folder": f.path,
          onclick: () => {
            if (o.onFolder && sel !== f.path) { openFolders.add(f.path); o.onFolder(f.path); }
            else { isOpen ? openFolders.delete(f.path) : openFolders.add(f.path); }
            saveOpen(openFolders);
            render();
          },
          oncontextmenu: (/** @type {MouseEvent} */ e) => {
            e.preventDefault();
            showMenu(e.clientX, e.clientY, [
              { label: "New folder inside…", onclick: () => newFolderUnder(f.path) },
              { label: "Delete folder", onclick: () => removeFolder(f.path) },
            ]);
          } },
          h("span", { class: "chev" + (isOpen ? " is-open" : ""), html: icon("chevron", 12, 2.2) }),
          h("span", { class: "row__name" }, f.name), h("span", { class: "row__count" }, String(f.count)));
        makeDropTarget(r, f.path);
        rows.push(r);
        if (isOpen) walk(f, depth + 1);
      }
      for (const e of n.items) {
        const live = liveState(e.slug);
        const isCur = e.slug === o.current;
        const a = h("a", { class: "row row--exp" + (isCur ? " is-cur" : ""), href: pkgHash("w", e.slug), role: "treeitem",
          style: `padding-left:${depth === 0 ? 8 : 28 + (depth - 1) * 14}px`, title: e.title, "data-slug": e.slug,
          oncontextmenu: (/** @type {MouseEvent} */ ev) => explainerMenu(ev, e) },
          h("span", { class: "dot-rect" + (isCur ? " is-cur" : live === "running" ? " is-live" : live === "queued" ? " is-queued" : "") }),
          h("span", { class: "row__name" }, e.title));
        if (isCur) a.setAttribute("aria-current", "page");
        makeDraggable(a, e.slug);
        rows.push(a);
      }
    };
    walk(root, 0);
    if (!store.library.length && store.libraryLoaded) rows.push(h("p", { class: "side__empty" }, "No explainers yet."));
    list.replaceChildren(...rows);
  }

  /** @param {string} path */
  async function removeFolder(path) {
    try {
      await deleteFolder(path);
      await store.refreshLibrary();
      store.dispatchEvent(new CustomEvent("library", { detail: { slugs: [] } }));
    } catch (err) { toast(`Could not delete: ${/** @type {Error} */ (err).message}`, { error: true }); }
  }

  render();
  const unsubs = [store.on("folders", render), store.on("library", render), store.on("jobs", render)];
  return { el, render, destroy: () => unsubs.forEach((u) => u()) };
}

