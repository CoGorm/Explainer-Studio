// StageBridge: owns the sandboxed stage <iframe> and speaks the
// player <-> stage postMessage protocol (CONTRACT section 5).
// It only needs a host element to put the iframe in; it knows nothing else
// about the page layout.
//
// Events: "ready", "error" (detail: {message, stack}), "stats" (detail: {frameMs}),
// "try-done" (the viewer finished a "try it" checkpoint).

export class StageBridge extends EventTarget {
  /**
   * @param {HTMLElement} host element the iframe fills (position it with CSS)
   * @param {string} src stage document URL, e.g. /stage.html?slug=x
   */
  constructor(host, src) {
    super();
    this.host = host;
    this.src = src;
    this.ready = false;
    /** @type {HTMLIFrameElement|null} */ this.iframe = null;
    /** @type {{w:number,h:number}|null} */ this._size = null;
    this._onMessage = this._onMessage.bind(this);
    window.addEventListener("message", this._onMessage);
    this._ro = new ResizeObserver(() => this._measure());
    this._ro.observe(host);
    this.reload();
  }

  /** Recreate the iframe (a fresh scene instance). */
  reload() {
    if (this.iframe) this.iframe.remove();
    this.ready = false;
    const f = document.createElement("iframe");
    f.className = "stage-frame";
    f.setAttribute("sandbox", "allow-scripts");
    f.setAttribute("title", "Explainer stage");
    f.src = this.src;
    this.iframe = f;
    this.host.appendChild(f);
  }

  _measure() {
    const r = this.host.getBoundingClientRect();
    const w = Math.round(r.width), h = Math.round(r.height);
    if (!this._size || this._size.w !== w || this._size.h !== h) {
      this._size = { w, h };
      if (this.ready) this.send({ type: "xp:resize", w, h });
      this.dispatchEvent(new Event("resize"));
    }
  }

  /** @param {MessageEvent} e */
  _onMessage(e) {
    if (!this.iframe || e.source !== this.iframe.contentWindow) return;
    const m = e.data;
    if (!m || typeof m.type !== "string") return;
    switch (m.type) {
      case "xp:ready":
        this.ready = true;
        this.dispatchEvent(new Event("ready"));
        break;
      case "xp:error":
        this.dispatchEvent(new CustomEvent("error", {
          detail: { message: String(m.message ?? "Unknown error"), stack: m.stack ? String(m.stack) : "" },
        }));
        break;
      case "xp:try-done":
        this.dispatchEvent(new Event("try-done"));
        break;
      case "xp:stats":
        this.dispatchEvent(new CustomEvent("stats", { detail: { frameMs: Number(m.frameMs) } }));
        break;
    }
  }

  /** @param {any} msg */
  send(msg) {
    const w = this.iframe?.contentWindow;
    // Opaque-origin sandbox: targetOrigin must be "*".
    if (w) w.postMessage(msg, "*");
  }

  /** @param {any} manifest @param {any} timeline */
  init(manifest, timeline) {
    this.send({ type: "xp:init", manifest, timeline });
    this._measure();
    if (this._size) this.send({ type: "xp:resize", w: this._size.w, h: this._size.h });
  }

  /** @param {number} t @param {boolean} playing @param {number} rate */
  frame(t, playing, rate) {
    if (this.ready) this.send({ type: "xp:frame", t, playing, rate });
  }

  /** Start ("try it" at t) or end the interactive checkpoint mode. @param {boolean} active @param {number} [t] */
  tryMode(active, t) {
    if (this.ready) this.send({ type: "xp:try", active, t });
  }

  destroy() {
    window.removeEventListener("message", this._onMessage);
    this._ro.disconnect();
    if (this.iframe) this.iframe.remove();
    this.iframe = null;
  }
}
