// Overlay primitives: a text prompt dialog, a context menu, a side drawer and
// an app-level toast. Each returns a close function or a promise.

import { h, iconBtn } from "../dom.js";

/**
 * Ask for a line of text in a small modal dialog.
 * @param {{title:string, label?:string, value?:string, placeholder?:string, ok?:string}} o
 * @returns {Promise<string|null>} trimmed text, or null when cancelled
 */
export function askText(o) {
  return new Promise((resolve) => {
    const input = /** @type {HTMLInputElement} */ (h("input", { class: "f", value: o.value || "", placeholder: o.placeholder || "", "aria-label": o.label || o.title }));
    const close = (/** @type {string|null} */ v) => { back.remove(); document.removeEventListener("keydown", onKey, true); resolve(v); };
    const form = h("form", { class: "dialog", role: "dialog", "aria-label": o.title,
      onsubmit: (/** @type {Event} */ e) => { e.preventDefault(); const v = input.value.trim(); close(v || null); } },
      h("p", { class: "dialog__title ser" }, o.title),
      o.label ? h("label", { class: "fl" }, o.label, input) : input,
      h("div", { class: "dialog__actions" },
        h("button", { class: "btn", type: "button", onclick: () => close(null) }, "Cancel"),
        h("button", { class: "btn p", type: "submit" }, o.ok || "OK")));
    const back = h("div", { class: "backdrop", onmousedown: (/** @type {Event} */ e) => { if (e.target === back) close(null); } }, form);
    /** @param {KeyboardEvent} e */
    const onKey = (e) => { if (e.key === "Escape") { e.stopPropagation(); e.preventDefault(); close(null); } };
    document.addEventListener("keydown", onKey, true);
    document.body.append(back);
    input.focus();
    input.select();
  });
}

/** @type {(() => void)|null} */
let menuClose = null;

/**
 * Show a context menu at a point.
 * @param {number} x @param {number} y
 * @param {({label:string, onclick:() => void, current?:boolean, disabled?:boolean}|"sep"|{heading:string})[]} items
 */
export function showMenu(x, y, items) {
  menuClose?.();
  const menu = h("div", { class: "menu", role: "menu" }, ...items.map((it) => {
    if (it === "sep") return h("div", { class: "menu__sep" });
    if ("heading" in it) return h("div", { class: "menu__head lab" }, it.heading);
    return h("button", { class: "menu__item" + (it.current ? " is-current" : ""), type: "button", role: "menuitem", disabled: it.disabled,
      onclick: () => { close(); it.onclick(); } }, it.label);
  }));
  document.body.append(menu);
  const r = menu.getBoundingClientRect();
  menu.style.left = `${Math.min(x, innerWidth - r.width - 8)}px`;
  menu.style.top = `${Math.min(y, innerHeight - r.height - 8)}px`;
  const onDown = (/** @type {Event} */ e) => { if (!menu.contains(/** @type {Node} */ (e.target))) close(); };
  const onKey = (/** @type {KeyboardEvent} */ e) => { if (e.key === "Escape") { e.stopPropagation(); close(); } };
  function close() {
    menu.remove();
    document.removeEventListener("mousedown", onDown, true);
    document.removeEventListener("keydown", onKey, true);
    if (menuClose === close) menuClose = null;
  }
  setTimeout(() => {
    document.addEventListener("mousedown", onDown, true);
    document.addEventListener("keydown", onKey, true);
  });
  menuClose = close;
  /** @type {HTMLElement|null} */ (menu.querySelector(".menu__item"))?.focus();
  return close;
}

/**
 * Open a drawer on the right edge. Only one at a time.
 * @param {string} title @param {HTMLElement} body @param {{onClose?:() => void, wide?:boolean}} [opts]
 * @returns {() => void} close
 */
let drawerClose = /** @type {(() => void)|null} */ (null);
export function openDrawer(title, body, opts = {}) {
  drawerClose?.();
  const el = h("aside", { class: "drawer" + (opts.wide ? " drawer--wide" : ""), role: "dialog", "aria-label": title },
    h("div", { class: "drawer__head" }, h("p", { class: "lab" }, title), iconBtn("Close", "close", { onclick: () => close() })),
    h("div", { class: "drawer__body" }, body));
  const onKey = (/** @type {KeyboardEvent} */ e) => { if (e.key === "Escape") { e.stopPropagation(); e.preventDefault(); close(); } };
  document.addEventListener("keydown", onKey, true);
  document.body.append(el);
  function close() {
    el.remove();
    document.removeEventListener("keydown", onKey, true);
    if (drawerClose === close) drawerClose = null;
    opts.onClose?.();
  }
  drawerClose = close;
  return close;
}
export function closeDrawer() { drawerClose?.(); }

let toastTimer = 0;
/**
 * App-level toast at the bottom centre.
 * @param {string} msg @param {{error?:boolean, action?:{label:string, fn:() => void}}} [opts]
 */
export function toast(msg, opts = {}) {
  let el = document.querySelector(".app-toast");
  if (!el) { el = h("div", { class: "app-toast", role: "status" }); document.body.append(el); }
  el.classList.toggle("is-error", !!opts.error);
  el.replaceChildren(h("span", {}, msg),
    opts.action ? h("button", { class: "btn", type: "button", onclick: () => { opts.action?.fn(); el?.remove(); } }, opts.action.label) : "");
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => el?.remove(), opts.error ? 7000 : 4000);
}
