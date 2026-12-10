# Style guide

How explainer scenes look and move, so that chapters written by different
animators in parallel read as one film. `scene/shared.js` turns this guide
into concrete positions and colour roles for one package; animators use
shared.js and this guide, never their own conventions.

## Palette (runtime theme)

Always read colours from `theme.colors` (or the roles shared.js derives from
it). Never introduce new hex values in a chapter. Runtime v1 default theme, a
warm paper look:

| Key | Value | Role |
|---|---|---|
| `bg` | `#f4f1ea` | stage background (cleared every frame) |
| `panel` | `#ffffff` | box and card fill |
| `fg` | `#2b2d31` | main ink: text, outlines |
| `muted` | `#6b7079` | secondary text, inactive or past things |
| `accent` | `#2d6cdf` | **the thing being explained right now** (blue) |
| `accent2` | `#c2410c` | a second actor or contrast (orange) |
| `good` | `#2f9e44` | success, acknowledged, correct |
| `warn` | `#d48806` | caution, waiting, degraded |
| `bad` | `#d6336c` | error, loss, reset, wrong |
| `grid` | `#e2ddd1` | faint guides, dividers, borders |

**Colour meaning is fixed for the whole explainer.** If the client is blue in
chapter 1, it is blue in chapter 6. `good`/`bad` mean only success/failure.
Colour is never the only signal: pair it with a label, icon or position.

## Type scale

`theme.size`: `title` 40, `body` 22, `small` 16, `code` 18 (logical px).
Fonts: `theme.font.sans` for everything, `theme.font.mono` for code, field
names, addresses and numbers that are "data".

- One `title`-size line per chapter at most (the chapter's heading or the key
  term), usually only in the first cue.
- Labels in boxes: `body`. Annotations, units, axis ticks: `small`. Nothing
  smaller than `small`.
- Labels at most about 40 characters; prefer 1 to 4 words. Width estimate:
  about 0.55 x size per character (sans), 0.6 x size (mono).
- Sentence case. No full stops in labels.

## Layout: 1280 x 720

- **Safe area**: 60 px margin on every side, so content lives in
  x 60 to 1220, y 60 to 660. Keep key content above **y = 620**: the player
  may overlay captions on the bottom band.
- **Grid**: 12 columns over the safe area (1160 px wide, column unit about
  96.7 px), rows in multiples of 20 px. shared.js exposes it, e.g.
  `shared.grid.col(n)`.
- **Zones** (typical): heading band y 60 to 120; main stage y 140 to 600;
  left actor around x 200, right actor around x 1080, centre x 640.
- Leave at least 24 px between unrelated objects and 12 px between a label and
  what it labels.
- At most about 7 labelled things on stage at once. Fade or grey out
  (`muted`) what no longer matters.

## Motion principles

- **Ease in and out.** `ease.out` for things arriving, `ease.in` for things
  leaving, `ease.inOut` for moves between two places. `ease.outBack` only for
  small playful pops; `linear` only for constant-speed travel (a packet on a
  wire) or progress bars.
- **Durations**: appear/fade 0.4 to 0.8 s; moves 0.8 to 1.6 s; never longer
  than the cue. Use `from` to stagger (0.15 to 0.3 s between siblings).
- **One focal change at a time.** If two things move, one leads and the
  other follows after a short stagger.
- **Sync to speech.** The motion happens while its words are spoken. Start a
  motion at its cue, with `from` offsets matched to where the key word falls.
- **Persistent objects stay in place across a chapter**, and recurring
  objects stay where shared.js puts them across chapters. Never teleport;
  move with easing or fade out and in.
- **Continuity at chapter boundaries**: a chapter's first frame should be a
  sensible continuation of the previous chapter's last frame (same actors in
  the same places when they recur).
- **No idle stage**: during a long cue keep a gentle secondary emphasis (a
  pulse, a highlight sweep) on the focal object, not new objects.
- **Pure function of time**: every value comes from `ctx` cue helpers. No
  absolute timestamps.

## Emphasis toolkit

- Highlight the focal object with `draw.highlight` or an `accent` outline.
- Dim the rest to `muted` or lower alpha (0.35) when focusing.
- Callouts: short label plus a thin arrow, placed in empty space, never over
  the object.
- Counters and numbers: interpolate with `lerp` and round, in mono.
