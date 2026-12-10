# Explainer Studio: build status (updated 2026-12-11)

## What works (verified in the build container)
- `cargo build --release` with no warnings; `cargo test`: 76 Rust tests pass (core, validate, tts, serve, CLI integration).
- `node --test web/runtime/v1/test/`: 45 runtime tests pass.
- End to end: `xp validate` -> `xp build --draft` (real Kokoro on CPU, 147 s of narration for the TCP example in 47 s) -> `xp publish` -> `xp serve` -> player in headless Chrome. The narration `<audio>` drives the clock, captions and chapters follow, no console errors.
- `xp import-legacy` wraps an old single-file explainer (tested with QAM).

## GUI (2026-12-11)
Four views from the "Explainer Studio screens" design, dark and light (Theatre always dark):
Dashboard (home: library folders, Generate box, continue watching, jobs being made), Workspace
(three panels: library, stage + transport, transcript and notes), Studio (outline, cue inspector,
save, checks, redo voice/visual, revise with notes, publish, timeline lanes) and Theatre (cinema).
Studio has click-to-revise: press P (or "Pin a note"), click a spot on the paused frame and type a
note; it is saved with time, chapter, cue and stage position. "Save and fix chapter" queues a revise
job scoped to that chapter (joining one already queued), and `/explainer-revise` takes a fast path
that redoes only that chapter's animation with no voice rebuild. Checked in headless Chrome with a
fake `claude`; not yet run against a real Claude Code revise.
The whole flow runs from the GUI through the App API v2 (docs/CONTRACT.md section 9): generate,
build, revise and publish run as queued jobs with live progress. Checked in headless Chrome against
the real server, with fake `claude`/TTS commands standing in for the jobs.

## Not tested yet
- A real `/explainer` generation or revise job started from the GUI (needs Claude Code logged in on your machine).
- Qwen3-TTS and Chatterbox engines: code and uv extras written, only syntax-checked (PyTorch wheel index was blocked here, no GPU). Needs the Phase 0 bake-off on the target machine.
- ROCm / CUDA / Vulkan backend detection on real hardware (this container is CPU only).
- `/explainer` skill and agent team in a live Claude Code run.
- `xp gui` opening a real window (no display here); fullscreen.

## Assumptions made during the first build
1. Player and runtime are plain JavaScript ES modules with JSDoc and an `index.d.ts`, no TypeScript build step or Vite. They are embedded into the binary as-is. Easier to change, nothing to compile.
2. Narration plays through one `<audio>` element (pitch-preserving speed), as in PLAN section 2, not WebAudio. A timer clock takes over if audio is missing or fails.
3. The static safety scan (layer 3) uses a small hand-written JS tokenizer in Rust instead of `oxc`, to keep the build light.
4. The reference package is a new TCP handshake explainer (4 chapters, 19 cues), not a port of MCP connectors. The old explainers can be added with `xp import-legacy`.
5. GUI is minimal and swappable: layout lives in `web/player/player-view.js`, `library.js` and `app.css`; clock, routing and stage bridge are separate (see `web/player/README.md`). Waiting on the mockup choice.
6. Default draft voice is Kokoro `af_heart`; Qwen3 default speaker `Ryan` until the bake-off.
7. Not a git repository yet. `.gitignore` is ready if a GitHub repo is added.
8. Phase 2 items not built: `xp snap` and validation layer 4 (headless screenshots), best-of-N judging, thumbnails. Agents fall back to reviewing code against the visual notes.

## Try it on your machine
```bash
cd explainer-app
cargo install --path crates/xp
xp doctor
mkdir -p workspace && cp -r examples/how-tcp-handshake workspace/
xp build how-tcp-handshake --draft && xp publish how-tcp-handshake
xp gui how-tcp-handshake
# then, in Claude Code from this folder:  /explainer how DNS resolution works
```
