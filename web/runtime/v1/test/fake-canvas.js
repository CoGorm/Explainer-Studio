// A minimal fake CanvasRenderingContext2D for Node tests. Records calls,
// tracks save/restore depth and approximates measureText.
export function fakeContext() {
  const calls = [];
  let depth = 0, maxDepth = 0;
  const state = { globalAlpha: 1, font: "400 22px sans-serif", fillStyle: "#000", strokeStyle: "#000", lineWidth: 1,
    textAlign: "left", textBaseline: "alphabetic", lineCap: "butt", lineJoin: "miter",
    shadowColor: "transparent", shadowBlur: 0, shadowOffsetX: 0, shadowOffsetY: 0 };
  const stack = [];
  const g = {
    calls,
    get depth() { return depth; },
    get maxDepth() { return maxDepth; },
    save() { stack.push({ ...state }); depth++; maxDepth = Math.max(maxDepth, depth); calls.push(["save"]); },
    restore() { if (stack.length) Object.assign(state, stack.pop()); depth--; calls.push(["restore"]); },
    measureText(s) {
      const m = /(\d+(?:\.\d+)?)px/.exec(state.font);
      const size = m ? +m[1] : 10;
      return { width: String(s).length * size * 0.55 };
    },
    setLineDash(d) { calls.push(["setLineDash", d]); },
    getLineDash() { return []; },
  };
  for (const k of Object.keys(state)) {
    Object.defineProperty(g, k, { get: () => state[k], set: (v) => { state[k] = v; calls.push(["set", k, v]); }, enumerable: true });
  }
  for (const m of ["beginPath", "closePath", "moveTo", "lineTo", "arc", "arcTo", "rect", "fill", "stroke", "clip",
    "fillRect", "strokeRect", "clearRect", "fillText", "strokeText", "setTransform", "translate", "scale", "rotate",
    "quadraticCurveTo", "bezierCurveTo"]) {
    g[m] = (...a) => calls.push([m, ...a]);
  }
  return g;
}

export function fakeCanvas(w = 1280, h = 720) {
  const g = fakeContext();
  return { width: 0, height: 0, clientWidth: w, clientHeight: h, getContext: () => g, g };
}

export const count = (g, name) => g.calls.filter((c) => c[0] === name).length;
