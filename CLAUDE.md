# Explainer Studio (`xp`)

A Rust CLI-first app that hosts and plays animated explainer videos. Claude Code
(on a normal Claude subscription, no API key) writes each explainer as a
**content package**: a script with narration cues (`explainer.json`) plus one
canvas scene module per chapter. `xp` builds the narration with a local TTS
engine, validates the package, publishes it to a library, and serves a web
player (the GUI sidecar).

The interface contract is **`docs/CONTRACT.md`**: package format `xp/1`,
`timeline.json`, HTTP API, player/stage protocol, scene runtime v1, TTS sidecar
protocol and the CLI. Read it before changing any interface; change it only
together with every consumer. The full plan and roadmap live outside the repo in
`PLAN.md` (see README).

## Layout

```
Cargo.toml                 Rust workspace
crates/xp/                 the `xp` binary (clap commands, wiring)
crates/xp-core/            package types (serde + schemars), library, timeline, template for `xp new`
crates/xp-validate/        `xp validate` layers 1-3 (schema, semantics, static safety)
crates/xp-tts/             TTS sidecar client, backend detection, ffmpeg post-processing
crates/xp-serve/           axum server, SSE, watcher, embedded player and runtime
web/player/                player UI (library + player views, sandboxed stage iframe)
web/runtime/v1/            scene runtime v1 (`xp:runtime/v1`); full API in web/runtime/v1/API.md
tts/engines/<engine>/      one uv project per TTS engine, each with engine.toml
examples/                  reference packages (also test fixtures), e.g. examples/how-tcp-handshake
docs/CONTRACT.md           the interface contract
.claude/agents/            subagents for the explainer pipeline
.claude/skills/explainer/  the /explainer skill and its reference guides
.claude/skills/explainer-revise/  revise a package from feedback
workspace/                 drafts made by `xp new` / `/explainer` (not published yet)
```

## Build and test

```bash
cargo build                          # all crates
cargo test                           # Rust unit + fixture tests
node --test web/runtime/v1/test/     # scene runtime tests (Node's built-in runner)
cargo install --path crates/xp       # put `xp` on PATH
xp doctor                            # check ffmpeg, uv, Chromium, TTS engines, GPU backend
```

## The `xp` commands

Package arguments take a slug (workspace first, then library) or a path.

```
xp new <slug> "<title>"                 create workspace/<slug> from the template
xp build <pkg> [--draft] [--engine E] [--backend B] [--voice V] [--json]
xp validate <pkg> [--json] [--chapter ID]
xp publish <pkg> [--force]              validate, then copy into the library
xp preview <pkg>                        serve with the workspace visible and open the GUI on it
xp list [--json] / xp info <pkg> [--json]
xp move <slug> <folder>                 put a library package in a folder ("" = root)
xp progress <slug> "<stage>" [--done N --total M] [--message "..."]   report pipeline progress to the GUI
xp pack <pkg> [-o file.xpkg] / xp import <file.xpkg|dir>
xp import-legacy <index.html> <slug> "<title>"
xp serve [--port 7420] [--no-workspace]
xp gui [slug]
xp gen "<topic>" [--quality draft|standard|best] [--dry-run]
xp voice [<pkg>] [--engine E] [--voice V] [--pace P] [--default] [--json]
                                        show/set a package's narration voice; --default = for new explainers
xp tts bakeoff [<pkg>] [--candidates engine[:voice][@backend],...] [--lines N] [--text "..."]
               [--backend B] [--pace P] [-o dir] [--open] [--json]
                                        same lines with several engines/voices + listening page
xp tts say "<text>" [--pkg P] [--engine E] [--voice V] [--backend B] [-o file.wav] [--play]
xp tts voices [<engine>] [--probe] [--json]
xp tts lint <pkg> [--fix] [--engine E] [--all] [--json]   words the voice may misread (+ fix them)
xp tts fix <pkg> <word> ["<spoken>"] [--engine E] [--shared] [--remove] [--listen]
xp doctor [--json]
xp schema                               print the explainer.json JSON Schema
```

`xp snap` (screenshots and contact sheets) and validation layer 4 (headless
Chromium) arrive in Phase 2. Until then, visual review is reasoning over scene
code against each cue's `visual` note.

Locations: library `$XP_LIBRARY` or `~/.local/share/explainers/library`;
workspace `$XP_WORKSPACE` or `./workspace`; repo root `$XP_ROOT` or found by
walking up to `tts/engines`.

## Making explainers

- Interactive: run `claude` from the repo root, then
  `/explainer [--quality draft|standard|best] <topic>`. Revise with
  `/explainer-revise <slug> <feedback>`.
- Headless: `xp gen "<topic>" --quality standard` (runs `claude -p` with the
  right flags).
- Generated packages live in `workspace/<slug>/` until `xp publish <slug>`
  copies them to the library. Never hand-edit packages inside the library.
- Run logs: `workspace/<slug>/.xp/run.md` (stage status, so a run can resume).
- Voices: `xp tts bakeoff` compares engines by ear; `xp voice` sets a package's
  voice or the user's default (`[tts]` in `~/.config/explainers/config.toml`,
  written into new packages by `xp new`). Keep the voice `xp new` wrote unless
  the user asks for another. `xp tts lint <slug> --fix` fixes pronunciations.
  Guide: `tts/BAKEOFF.md`.

## House rules

1. **Scenes are pure `render(t)`.** Every pixel is derived from `t`, `ctx` and
   what `setup` returned. No hidden state between frames, no timers, no
   `Date`, no `Math.random` (use `rand(seed)`), no DOM, no network. Scrubbing
   backwards must give the same frame as playing forwards. `xp validate` layer 3
   enforces the forbidden list in CONTRACT section 6.
2. **Cue-relative timing only.** Animate with `ctx.progress`, `ctx.since`,
   `ctx.active`, `ctx.after`, `ctx.between` on cue ids. Never hard-code absolute
   seconds; real durations come from the audio and change on every rebuild.
3. **A chapter file references only its own chapter's cue ids.**
4. **Ownership in the pipeline:** only the lead (main session) edits
   `explainer.json`, `scene/shared.js` and `scene/index.js`; each animator
   writes only its own `scene/ch-<id>.js`. Generated files (`audio/`,
   `timeline.json`, `build.json`) are never hand-written.
5. **Never use `claude --bare`.** It ignores the subscription login and needs
   an API key. `xp gen` owns the headless flags.
6. **Model rule:** subagents use Opus by default; Sonnet only for
   well-structured checking tasks (the script critic); never Haiku.
7. **Hardware-neutral TTS.** Never assume NVIDIA or CUDA. Engines declare
   backends (ROCm, CUDA, Vulkan, CPU) in `engine.toml`; quirks live there, not in
   code. PyTorch engines use `sdpa` attention, never `flash-attn`. CI and tests
   use the CPU backend or the built-in `tone`/`none` engines.
8. **Contract first.** Command names, flags, JSON shapes and file paths must
   match `docs/CONTRACT.md`. If you need to change one, change the contract and
   every consumer together.
9. Wait for every subagent's result before starting the next pipeline stage.
