// TypeScript declarations for the Explainer Studio scene runtime v1.
// Scenes import it as "xp:runtime/v1". See API.md for the full reference.
// Editor setup (jsconfig.json in a package):
//   { "compilerOptions": { "checkJs": true, "module": "esnext", "moduleResolution": "bundler",
//       "paths": { "xp:runtime/v1": ["<repo>/web/runtime/v1/index.d.ts"] } } }

/** [x, y] or {x, y}. Plain arrays are accepted so JS literals type-check. */
export type Point = readonly number[] | { x: number; y: number };
export interface Rect { x: number; y: number; w: number; h: number }
export type G = CanvasRenderingContext2D;
export type Easing = (p: number) => number;

export interface Stage { readonly w: 1280; readonly h: 720 }

export interface CueInfo {
  readonly id: string;
  readonly chapter: string;
  readonly start: number;
  readonly speechEnd: number;
  readonly end: number;
  readonly text: string;
}

export interface ChapterInfo { readonly id: string; readonly title: string; readonly start: number; readonly end: number }

export interface Timeline {
  version: number;
  duration: number;
  hash?: string;
  narration: string | null;
  cues: Array<CueInfo & { audio?: string | null }>;
  chapters: ChapterInfo[];
}

export interface ProgressOptions {
  /** Seconds after the cue start at which to begin. Default 0. */
  from?: number;
  /** Seconds to go from 0 to 1. Default 1. */
  dur?: number;
  /** Easing applied to the result. Default ease.inOut. */
  ease?: Easing;
}

export interface Ctx<Shared = any, State = any> {
  g: G;
  w: 1280;
  h: 720;
  t: number;
  local: number;
  chapter: ChapterInfo;
  shared: Shared;
  state: State;
  theme: Theme;
  manifest: any;
  timeline: Timeline;
  /** Cue fields; throws on unknown ids. */
  cue(id: string): CueInfo;
  /** t - cue.start (negative before the cue). */
  since(id: string): number;
  /** 0..1 starting at cue.start + from over dur seconds, eased. */
  progress(id: string, opts?: ProgressOptions): number;
  /** cue.start <= t < cue.end */
  active(id: string): boolean;
  /** t >= cue.start */
  after(id: string): boolean;
  /** cue(a).start <= t < cue(b).end */
  between(a: string, b: string): boolean;
}

export interface ChapterDef<Shared = any, State = any> {
  id: string;
  setup?(stage: Stage, shared: Shared): State;
  render(t: number, ctx: Ctx<Shared, State>): void;
  /** Interactive "try it" checkpoint at the chapter's end (explainer.json checkpoint kind "try"). */
  tryIt?: TryIt<Shared, State>;
}

/** Pointer state for a "try it" checkpoint, in logical stage units (1280 x 720). */
export interface TryInput {
  /** Pointer position, or null before the pointer has entered the stage. */
  readonly x: number | null;
  readonly y: number | null;
  /** The primary button or a touch is pressed. */
  readonly down: boolean;
  /** Where the current (or last) press started; null before the first press. */
  readonly downX: number | null;
  readonly downY: number | null;
  /** Completed presses so far. */
  readonly clicks: number;
  /** Total pointer travel while pressed. */
  readonly moved: number;
}

export interface TryIt<Shared = any, State = any> {
  /** Draws the interactive frame. Pure function of (t, input): same rules as render. */
  render(t: number, ctx: Ctx<Shared, State>, input: TryInput): void;
  /** True once the viewer has done the task. Pure. */
  done?(input: TryInput, ctx: Ctx<Shared, State>): boolean;
}

export interface SharedDef<Shared = any> {
  setup?(stage: Stage): Shared;
  [key: string]: any;
}

export interface Scene {
  readonly kind: "xp-scene";
  readonly shared: SharedDef;
  readonly chapters: ReadonlyArray<ChapterDef>;
}

export function defineChapter<Shared = any, State = any>(def: ChapterDef<Shared, State>): Readonly<ChapterDef<Shared, State>>;
export function defineScene(def: { shared?: SharedDef; chapters: ChapterDef[] }): Scene;

export interface Theme {
  readonly colors: {
    readonly bg: string; readonly panel: string; readonly fg: string; readonly muted: string;
    readonly accent: string; readonly accent2: string; readonly good: string; readonly warn: string;
    readonly bad: string; readonly grid: string;
  };
  readonly font: { readonly sans: string; readonly mono: string };
  readonly size: { readonly title: number; readonly body: number; readonly small: number; readonly code: number };
}
export const theme: Theme;

export const ease: {
  readonly linear: Easing;
  readonly in: Easing;
  readonly out: Easing;
  readonly inOut: Easing;
  readonly outBack: Easing;
  readonly outElastic: Easing;
  step(n: number): Easing;
};

/** Seeded PRNG (mulberry32); returns floats in [0, 1). */
export function rand(seed?: number | string): () => number;

export interface LabelOptions {
  x?: number; y?: number; size?: number; color?: string;
  align?: CanvasTextAlign; baseline?: "top" | "middle" | "bottom" | "alphabetic";
  weight?: number | string; font?: string; maxWidth?: number; lineHeight?: number; alpha?: number;
}

export interface BoxOptions {
  x: number; y: number; w: number; h: number;
  r?: number; fill?: string | null; stroke?: string | null; lineWidth?: number; dash?: number[];
  label?: string; labelSize?: number; labelColor?: string; labelPos?: "center" | "top";
  sub?: string; subSize?: number; subColor?: string;
  shadow?: boolean; alpha?: number;
}

export interface PillOptions {
  x: number; y: number; size?: number; color?: string; fill?: string; stroke?: string | null;
  weight?: number | string; padX?: number; padY?: number; shadow?: boolean; alpha?: number;
}

export interface ArrowOptions {
  from: Point; to: Point; progress?: number; color?: string; width?: number;
  head?: number | false; dash?: number[]; curve?: number;
  label?: string; labelSize?: number; labelColor?: string; labelOffset?: number; alpha?: number;
}

export interface LineOptions {
  from: Point; to: Point; color?: string; width?: number; dash?: number[];
  progress?: number; cap?: CanvasLineCap; alpha?: number;
}

export interface CircleOptions {
  x: number; y: number; r?: number; fill?: string | null; stroke?: string | null; lineWidth?: number;
  label?: string; labelSize?: number; labelColor?: string; alpha?: number;
}

export interface PathOptions {
  points: Point[]; progress?: number; closed?: boolean; color?: string | null; width?: number;
  fill?: string | null; smooth?: boolean; dash?: number[]; alpha?: number;
}

export interface PacketOptions {
  path: Point[] | { from: Point; to: Point; curve?: number };
  p: number; color?: string; r?: number; label?: string; labelSize?: number; labelColor?: string;
  trail?: number; fadeEnds?: number; alpha?: number;
}

export interface HighlightOptions {
  x: number; y: number; w: number; h: number; r?: number; color?: string;
  pulse?: number; pad?: number; lineWidth?: number; fill?: boolean; alpha?: number;
}

export interface CodeBlockOptions {
  x: number; y: number; w: number; lines: string[] | string; size?: number; reveal?: number;
  highlightLine?: number | number[]; title?: string; lineNumbers?: boolean;
  lineHeight?: number; pad?: number; alpha?: number;
}

export interface GridOptions {
  x?: number; y?: number; w?: number; h?: number; step?: number; color?: string;
  lineWidth?: number; major?: number; majorColor?: string; alpha?: number;
}

export interface TextBox extends Rect { text: string; overflow: boolean }

export const draw: {
  box(g: G, opts: BoxOptions): Rect;
  label(g: G, text: string | number, opts?: LabelOptions): Rect;
  pill(g: G, text: string, opts: PillOptions): Rect;
  arrow(g: G, opts: ArrowOptions): [number, number][];
  line(g: G, opts: LineOptions): void;
  circle(g: G, opts: CircleOptions): void;
  path(g: G, opts: PathOptions): [number, number][];
  packet(g: G, opts: PacketOptions): [number, number] | null;
  highlight(g: G, opts: HighlightOptions): void;
  codeBlock(g: G, opts: CodeBlockOptions): Rect;
  grid(g: G, opts?: GridOptions): void;
  fade(g: G, alpha: number, fn: () => void): void;
  typewriter(text: string, p: number): string;
  lerp(a: number, b: number, p: number): number;
  clamp(v: number, lo?: number, hi?: number): number;
  mix(colorA: string, colorB: string, p: number): string;
  along(points: Point[], p: number): [number, number];
  curvePoints(from: Point, to: Point, curve?: number, n?: number): [number, number][];
  measure(g: G, text: string, opts?: { size?: number; weight?: number | string; font?: string }): number;
  roundRect(g: G, x: number, y: number, w: number, h: number, r?: number): void;
  withAlpha(hex: string, a: number): string;
  /** Text boxes drawn this frame, in stage coordinates. Read-only; cleared by mount each frame. */
  readonly _textBoxes: ReadonlyArray<TextBox>;
};

export interface MountOptions {
  canvas: HTMLCanvasElement;
  manifest: any;
  /** When null, timings are estimated from the manifest (15 chars/s). */
  timeline?: Timeline | null;
  /** Device pixel ratio; defaults to the canvas window's devicePixelRatio. */
  dpr?: number;
}

export interface Mounted {
  render(t: number): void;
  /** Draw the chapter's tryIt frame at t (plain render if it has none); returns tryIt.done(input, ctx). */
  renderTry(t: number, input: Partial<TryInput>): boolean;
  /** Does the chapter at t define tryIt? */
  hasTry(t: number): boolean;
  /** CSS pixels relative to the canvas -> logical stage units. */
  toStage(x: number, y: number): [number, number];
  /** CSS size; defaults to canvas.clientWidth/clientHeight. Re-renders the last frame. */
  resize(w?: number, h?: number): void;
  destroy(): void;
}

export function mount(scene: Scene | { default: Scene }, opts: MountOptions): Mounted;
export const version: string;
