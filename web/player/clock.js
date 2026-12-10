// MasterClock: timeline time from the narration <audio> element, with a
// performance.now() fallback that takes over whenever audio is missing, failed,
// stalled or seeking. No DOM layout knowledge.
//
// Model: the fallback clock (baseT + elapsed * rate) is always running. While
// the audio is healthy and within DRIFT_MAX of it, the fallback is gently
// pulled onto audio.currentTime every tick (so t == audio time in steady state,
// without visible jumps when switching sources). If audio drifts further than
// DRIFT_MAX, the audio is re-seeked to the clock instead. The animation never
// waits for audio.

/** Re-seek audio when it is further than this from the clock (seconds). */
export const DRIFT_MAX = 0.25;
/** Fraction of the audio/clock difference corrected per tick. */
const SLEW = 0.08;

/** @typedef {"none"|"loading"|"ok"|"error"} AudioState */
/** @typedef {"paused"|"audio"|"fallback"} ClockSource */

export class MasterClock extends EventTarget {
  /**
   * @param {{duration:number, audioSrc?:string|null}} opts
   */
  constructor({ duration, audioSrc = null }) {
    super();
    this.duration = duration;
    this.rate = 1;
    this.playing = false;
    /** @type {ClockSource} */ this.source = "paused";
    this._baseT = 0;
    this._basePerf = performance.now();
    this._lastT = 0;
    this._lastResync = 0;
    this._lastRetry = 0;
    /** @type {AudioState} */ this.audioState = audioSrc ? "loading" : "none";
    /** @type {HTMLAudioElement|null} */ this.audio = null;
    if (audioSrc) {
      const a = document.createElement("audio");
      a.preload = "auto";
      a.preservesPitch = true;
      a.src = audioSrc;
      a.addEventListener("error", () => this._setAudioState("error"));
      a.addEventListener("canplay", () => { if (this.audioState === "loading") this._setAudioState("ok"); });
      a.addEventListener("loadedmetadata", () => {
        if (this.audioState === "loading") this._setAudioState("ok");
        if (Math.abs(a.currentTime - this._baseT) > 0.05) a.currentTime = this._baseT;
      });
      this.audio = a;
    }
  }

  /** @param {AudioState} s */
  _setAudioState(s) {
    this.audioState = s;
    if (s === "error" && this.audio) { try { this.audio.pause(); } catch { /* ignore */ } }
    this.dispatchEvent(new Event("audio"));
  }

  get audioUsable() { return !!this.audio && this.audioState !== "error"; }

  /** Last computed time (seconds). */
  get t() { return this._lastT; }

  /** @param {number} now */
  _fallback(now) {
    return this.playing ? this._baseT + ((now - this._basePerf) / 1000) * this.rate : this._baseT;
  }

  /** @param {number} t @param {number} now */
  _anchor(t, now) { this._baseT = t; this._basePerf = now; }

  /** @param {number} t */
  _startAudio(t) {
    const a = this.audio;
    if (!a || !this.audioUsable) return;
    try {
      if (a.readyState >= 1 && Math.abs(a.currentTime - t) > 0.05) a.currentTime = t;
      a.playbackRate = this.rate;
      a.preservesPitch = true;
      const p = a.play();
      if (p) p.catch((e) => { if (e && e.name !== "AbortError") console.warn("[xp] audio play:", e.message); });
    } catch (e) { console.warn("[xp] audio:", e); }
  }

  /**
   * Advance the clock. Call once per animation frame.
   * @returns {number} t
   */
  tick() {
    const now = performance.now();
    if (!this.playing) { this.source = "paused"; return (this._lastT = this._baseT); }
    const prev = this._lastT;
    let t = this._fallback(now);
    /** @type {ClockSource} */ let src = "fallback";
    const a = this.audio;
    if (a && this.audioUsable) {
      const healthy = !a.paused && !a.seeking && !a.ended && a.readyState >= 3;
      if (healthy) {
        const d = a.currentTime - t;
        if (Math.abs(d) > DRIFT_MAX) {
          if (now - this._lastResync > 500) { this._lastResync = now; a.currentTime = Math.min(t, this.duration); }
        } else {
          let corr = d * SLEW;
          if (corr < 0) corr = Math.max(corr, -0.5 * Math.max(0, t - prev)); // never run backwards
          t += corr;
          this._anchor(t, now);
          src = "audio";
        }
      } else if (a.paused && !a.ended && now - this._lastRetry > 1000 &&
                 t < (isFinite(a.duration) ? a.duration : Infinity) - 0.1) {
        this._lastRetry = now;
        this._startAudio(t);
      }
    }
    this.source = src;
    if (t >= this.duration) {
      t = this.duration;
      this.playing = false;
      this.source = "paused";
      this._anchor(t, now);
      this._lastT = t;
      if (a) a.pause();
      this.dispatchEvent(new Event("ended"));
      this.dispatchEvent(new Event("state"));
      return t;
    }
    return (this._lastT = t);
  }

  play() {
    if (this.playing) return;
    const now = performance.now();
    if (this._baseT >= this.duration - 0.05) this._baseT = 0;
    this._anchor(this._baseT, now);
    this._lastT = this._baseT;
    this.playing = true;
    this._lastRetry = now;
    this._startAudio(this._baseT);
    this.dispatchEvent(new Event("state"));
  }

  pause() {
    if (!this.playing) return;
    const t = this.tick();
    this.playing = false;
    this._anchor(t, performance.now());
    this._lastT = t;
    if (this.audio) this.audio.pause();
    this.dispatchEvent(new Event("state"));
  }

  /** @param {number} t */
  seek(t) {
    t = Math.max(0, Math.min(this.duration, t));
    const now = performance.now();
    this._anchor(t, now);
    this._lastT = t;
    const a = this.audio;
    if (a && this.audioUsable && a.readyState >= 1) {
      try { a.currentTime = t; } catch { /* ignore */ }
    }
  }

  /** @param {number} rate */
  setRate(rate) {
    const now = performance.now();
    this._anchor(this._fallback(now), now);
    this.rate = rate;
    if (this.audio) { this.audio.preservesPitch = true; this.audio.playbackRate = rate; }
    this.dispatchEvent(new Event("state"));
  }

  /** @param {number} v 0..1 */
  setVolume(v) { if (this.audio) this.audio.volume = Math.max(0, Math.min(1, v)); }
  /** @param {boolean} m */
  setMuted(m) { if (this.audio) this.audio.muted = m; }

  destroy() {
    const a = this.audio;
    if (a) { a.pause(); a.removeAttribute("src"); a.load(); }
    this.audio = null;
  }
}
