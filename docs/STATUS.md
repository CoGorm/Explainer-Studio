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
The whole flow runs from the GUI through the App API v2 (docs/CONTRACT.md section 9): generate,
build, revise and publish run as queued jobs with live progress. Checked in headless Chrome against
the real server, with fake `claude`/TTS commands standing in for the jobs.

## Voice (2026-12-10)
- `xp tts bakeoff`: same lines through every engine and voice, with a listening page (blind test,
  ratings, load time and speed). `xp voice` sets a package's voice or the default for new
  explainers; Studio has a Voice picker (`GET /api/voices`).
- Pronunciation: per-engine lexicon entries, `xp tts lint [--fix]`, `xp tts fix`, `xp tts say`;
  `xp validate` warns about acronyms, units, versions, symbols and paths no entry covers.
- Chatterbox's `pyproject.toml` installed PyPI's CUDA torch for every extra (the
  `override-dependencies` dropped the per-extra wheel index). Replaced with `dependency-metadata`;
  checked that uv now asks the PyTorch index, but download.pytorch.org is blocked here, so the
  ROCm install is still unverified.
- Tested here: Kokoro bake-off on CPU, the tone engine, the Studio picker in headless Chrome. Not
  tested: Qwen3 and Chatterbox (Hugging Face and the PyTorch index are blocked here, no GPU).
  Guide: `tts/BAKEOFF.md`.

## Not tested yet
- A real `/explainer` generation or revise job started from the GUI (needs Claude Code logged in on your machine).
- Qwen3-TTS and Chatterbox engines: code and uv extras written, only syntax-checked (PyTorch wheel index was blocked here, no GPU). Needs the Phase 0 bake-off on the target machine: `xp tts bakeoff --open` (see `tts/BAKEOFF.md`).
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
