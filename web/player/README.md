# web/player: the Explainer Studio GUI

Plain ES modules and CSS, with no build step and no dependencies. `xp serve` embeds these files
as they are. Routes (CONTRACT section 4): `/` serves `index.html`, `/app/*` serves this folder
(subfolders included), and `/stage.html` serves `stage.html` with the strict stage CSP. The app
talks to the App API v2 (CONTRACT section 9) for folders, notes, editing, jobs and settings.

## Screens and routes

| Hash | View | What it is |
|---|---|---|
| `#/` | Dashboard (`views/dashboard.js`) | Home: library tree with folders, Generate box, Continue watching, explainer grid for the selected folder, "Being made" jobs. |
| `#/w/<slug>` | Workspace (`views/workspace.js`) | The normal three-panel view: library tree, stage + transport + chapter strip, Transcript / Notes. |
| `#/s/<slug>` | Studio (`views/studio.js`) | Full editing: outline, stage preview with "Loop this cue", cue inspector, bottom timeline (Chapters / Cues / Voice / Notes). |
| `#/t/<slug>` | Theatre (`views/theatre.js`) | Cinema watching: always dark, stage centred, caption, controls that fade when idle. |
| `#/play/<slug>` | Workspace | Alias kept for `xp gui <slug>`. |

The package views take `&t=SECONDS` or `&c=<chapter-id>` deep links. The `t=` part is updated
(with `replaceState`) on pause and after scrubbing while paused.

Switching modes (the header's Workspace / Studio / Theatre switcher) keeps one `PackageSession`:
the `PlayerCore` (clock and narration audio) keeps running, the stage element moves to the new view
and its iframe is recreated at the same `t`, and Studio's unsaved draft survives. Leaving the
package with unsaved Studio changes asks first.

## Modules

| File | Role | Knows the DOM layout? |
|---|---|---|
| `timeline.js` | Types (JSDoc), `estimateTimeline(manifest)` (the same formula as `xp build --engine none`), cue and chapter lookup, `fmtTime`. | no |
| `clock.js` | `MasterClock`: narration `<audio>` as master clock with a `performance.now()` fallback. | no |
| `bridge.js` | `StageBridge`: the `sandbox="allow-scripts"` stage iframe and the `xp:*` postMessage protocol. | only the host element |
| `core.js` | `PlayerCore`: clock + bridge + timeline, frame loop, seek/step/chapter jumps, prefs, saved positions (`xp.pos.<slug>` = `{t, chapter, at}`; `allPositions()` feeds Continue watching). | no |
| `router.js` | Hash routes above, `pkgHash(mode, slug, {t, c})`, `replaceHash`, `go`. | no |
| `api.js` | Client for every section 4 and section 9 endpoint; throws `ApiError {status, body}` (422 issues are in `body.issues`). | no |
| `store.js` | The one `EventSource('/api/events')` (`library`, `notes`, `job`) plus cached library, folders and jobs. | no |
| `theme.js`, `theme-boot.js` | Theme dark / light / system as class `dk` / `lt` on `<html>`; localStorage `xp.theme` + `PUT /api/settings`. `theme-boot.js` is a tiny blocking classic script so the first paint already has the right theme. | no |
| `session.js` | `PackageSession`: the open package, its `PlayerCore`, the stage element and overlays (play button, error card, toast, dev corner), notes, Studio draft, hot reload on `library` events and on finished build/revise jobs (keeping `t`). `bind()` attaches core listeners that survive reloads. | the stage element only |
| `dom.js` | `h()` element helper, the design's inline SVG icons (`icon`, `iconBtn`), small formatters. | helpers |
| `ui/shell.js` | Header (logo, crumbs, mode switcher) and rail (home, generation runs, theme toggle, settings menu). | yes |
| `ui/tree.js` | Library tree, folder model, drag-to-folder, explainer context menu (open / publish / move to / new folder). | yes |
| `ui/transport.js` | Play button, previous/next cue, segmented chapter progress bar (`segBar`, drag to seek), time, speed, volume. | yes |
| `ui/transcript.js` | Transcript: cues by chapter, current cue highlighted and kept in view, click to seek. | yes |
| `ui/checkpoint.js` | End-of-chapter checkpoint card over the stage: quiz choices with feedback, or the "try it" task bar. | yes |
| `ui/notes.js` | Notes list (seek, resolve, delete) and "Add a note at <time>" box. | yes |
| `ui/jobs.js`, `ui/log-drawer.js` | Job cards (running, queued, finished), jobs drawer, and the log drawer that streams `GET /api/jobs/<id>/log?from=`. | yes |
| `ui/keys.js` | Keyboard shortcuts for the package views and the `?` help. | help overlay |
| `ui/overlay.js` | Text prompt dialog, context menu, drawer, app toast. | yes |
| `ui/art.js` | Decorative thumbnail motifs (from the design) for explainer cards. | no |
| `views/*.js` | The four screens; each `mount*(root, ...)` returns a destroy function. | yes |
| `app.js` | Entry point: router, owns the `PackageSession`, mounts views. | no |
| `app.css` | All styling. Theme tokens from the design in `.dk` / `.lt`. Fonts are local stacks only (Inter, Instrument Serif when installed; system fallbacks). | yes |
| `stage.html`, `stage.js` | The sandboxed stage document (unchanged protocol). | n/a |

## Keyboard

Package views: Space/K play-pause, ←/→ 5 s, J/L 10 s, `,`/`.` previous/next cue, 1-9 chapter,
Home/End, M mute, C captions (Theatre), F fullscreen, N add a note at the current time (Workspace:
focuses the note box; Studio: asks for the text), D frame-time readout, Q checkpoints on/off, ? help, Esc back (Workspace
-> Dashboard, Theatre -> the previous mode). Studio: Ctrl/Cmd+S saves. Dashboard: `/` search,
`g` the Generate box.

## Behaviour notes

- Playback starts only from a user gesture (play overlay, play button, Space/K, a click on the stage).
- Opening a package without a deep link resumes at the saved position, with a "Start over" toast.
- `window.xpPlayer` points at the live `PlayerCore`, for debugging and automation.
- End-of-chapter checkpoints (`ui/checkpoint.js`, CONTRACT section 2): when playback runs into the
  end of a chapter that has a `checkpoint`, `PlayerCore` pauses on its last frame and the card opens
  (quiz over a scrim; "try it" as a bar while the stage takes pointer input via `xp:try`). At a
  quiz, 1-9 pick a choice; Enter, Space or Continue play on. Seeks never open one, Studio turns
  them off, and Q toggles them (saved in `xp.prefs`).
- Legacy packages (`xp/legacy-html`) show their page in the stage area in Workspace and Theatre;
  Studio explains that they cannot be edited.
- The Studio Voice lane draws where each cue speaks (from `timeline.json` `start`/`speechEnd`),
  not a real waveform.
