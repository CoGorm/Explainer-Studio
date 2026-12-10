# Explainer Studio

Animated, narrated explainers that Claude Code writes for you, played in a
local app.

You ask Claude Code for an explainer ("how the TCP handshake works"). A team of
Claude subagents researches the topic, writes a narrated script, animates each
chapter in parallel, checks the result, and publishes a **package** to your
library. The `xp` command-line app turns the script into speech with a local
text-to-speech (TTS) engine, validates the package, and serves a player with
captions, chapters, scrubbing and pitch-preserving speed control.

Everything runs on your machine with a normal Claude subscription. No API key
is needed.

## Quick start

### 1. Install the prerequisites

| Tool | Why | Install |
|---|---|---|
| Rust (stable) | builds `xp` | <https://rustup.rs> |
| ffmpeg (with Opus) | trims, normalises and encodes narration | your package manager, e.g. `sudo apt install ffmpeg` |
| uv | runs each TTS engine in its own Python environment | <https://docs.astral.sh/uv/> |
| Chromium or Chrome | browser player, and headless validation (Phase 2) | your package manager |
| Claude Code | writes the explainers | <https://code.claude.com> |

### 2. Build and check

```bash
cargo install --path crates/xp
xp doctor          # checks ffmpeg, uv, Chromium, TTS engines and your GPU backend
```

### 3. Watch something

```bash
xp serve           # local server on http://127.0.0.1:7420
xp gui             # opens the player (starts the server if needed)
xp gui how-tcp-handshake
```

The reference package lives in `examples/how-tcp-handshake`. To add it to your
library: `xp import examples/how-tcp-handshake`.

### 4. Make a new explainer

**Interactive (recommended).** From the repository root:

```bash
claude
> /explainer how TCP congestion control works
> /explainer --quality best how public-key cryptography works
```

You can watch each stage and steer. When it finishes, open it with
`xp gui <slug>`.

**Headless.**

```bash
xp gen "how TCP congestion control works" --quality standard
xp gen "how DNS resolution works" --dry-run     # show the claude command without running it
```

**Quality levels** trade subscription usage for polish:

| Level | Researchers | Script review | Best-of-N | Review rounds |
|---|---|---|---|---|
| `draft` | 1 | critic only | none | 0 (validator only) |
| `standard` (default) | 2 | critic + fact-checker | none | 1 |
| `best` | 3 | critic + fact-checker | 2 candidates for hard chapters | 2 |

`best` uses roughly two to three times the usage of `draft`.

**Revising.** In Claude Code: `/explainer-revise <slug> <your notes>`, for
example `/explainer-revise how-tcp-handshake "chapter 2 is too fast; the SYN
packet label overlaps the arrow"`.

Drafts live in `workspace/<slug>/` until `xp publish <slug>` copies them into
the library (`~/.local/share/explainers/library`, or `$XP_LIBRARY`).

## Narration (TTS)

`xp build` speaks each cue with a TTS engine running as a sidecar process
(JSON lines over stdio, see `docs/CONTRACT.md` section 7). Each engine is a
`uv` project in `tts/engines/<engine>/` with an `engine.toml` listing the
backends it supports, in preference order.

**Hardware-neutral by design.** Nothing assumes NVIDIA. `xp` detects what
you have, in this order:

| Backend | Detected with | Notes |
|---|---|---|
| ROCm (AMD) | `rocminfo` lists a `gfx*` agent | RDNA4 (`gfx1201`) is an official ROCm 7.2 target |
| CUDA (NVIDIA) | `nvidia-smi` | same PyTorch code path as ROCm |
| Vulkan (AMD, NVIDIA, Intel) | `vulkaninfo --summary` | GGML ports; no ROCm or CUDA install needed |
| CPU | always | slowest, works everywhere |

Override with `xp build <slug> --backend cpu` or `tts.backend` in
`~/.config/explainers/config.toml`.

**Engines:**

- **Kokoro 82M** (CPU, ONNX): works everywhere, faster than real time. The
  `--draft` engine and the fallback when nothing else is installed.
- **Qwen3-TTS 1.7B**: the planned primary voice (ROCm/CUDA via PyTorch,
  Vulkan/CPU via a GGML port), **pending a listening bake-off** against
  Chatterbox Turbo (`xp tts bakeoff`, see below).
- **Chatterbox Turbo**: clones a narrator from a short reference clip.
- `none` (no audio, durations estimated at 15 characters per second) and
  `tone` (test tones) are built in and need no sidecar.

```bash
xp build my-topic --draft            # fast Kokoro voice, for iterating
xp build my-topic                    # the voice in explainer.json
xp build my-topic --engine none      # no audio; the player runs on its own clock
```

Clips are cached by engine, voice, pace and text, so editing one cue
re-renders one clip. Pronunciations go in `lexicon.json`
(`{"MCP": "M C P"}`, optionally per engine) or a cue's `say` field.

**Choosing a voice.** Compare engines and voices by ear, then set the winner per
explainer or as your default. Full guide: [`tts/BAKEOFF.md`](tts/BAKEOFF.md).

```bash
xp tts bakeoff --open                              # same lines, every engine and voice, blind-test page
xp voice my-topic --engine qwen3 --voice Ryan      # this explainer (or Studio's Voice picker)
xp voice --default --engine qwen3 --voice Ryan     # new explainers
xp tts lint my-topic --fix                         # find and fix words the voice may misread
xp tts say "Runs on ROCm and CUDA." --play         # listen to one line
xp tts fix my-topic SYN "sin" --engine kokoro      # one word, optionally for one engine
```

## The package format (in brief)

```
<slug>/
  explainer.json      chapters, cues (caption text, optional TTS text, visual notes), quiz, sources
  scene/index.js      composes the chapters
  scene/shared.js     layout, recurring objects, colours shared by all chapters
  scene/ch-<id>.js    one canvas module per chapter
  lexicon.json        optional pronunciations
  assets/             optional images and fonts
  audio/ timeline.json build.json     generated by `xp build`
```

A scene is a **pure function of time**: `render(t, ctx)` draws one frame on a
1280x720 canvas. Animations are timed **relative to narration cues**
(`ctx.progress("why-1", {dur: 1.2})`), never absolute seconds, so a new voice
or edited text needs no animation changes, and scrubbing just works. Scenes
run in a sandboxed iframe with no network access.

- Full contract: [`docs/CONTRACT.md`](docs/CONTRACT.md)
- Scene API: [`web/runtime/v1/API.md`](web/runtime/v1/API.md)
- JSON Schema: `xp schema`

Old single-file HTML explainers can be wrapped: `xp import-legacy
old.html my-slug "My title"`.

## Development

```bash
cargo build && cargo test
node --test web/runtime/v1/test/
```

See [`CLAUDE.md`](CLAUDE.md) for the repository layout and house rules.

## Roadmap

The full plan (architecture, the parallel agent pipeline, TTS evaluation and
phases) is `plans/explainer-app/PLAN.md` in the project files. In short:

- **Phase 0**: voice bake-off (Qwen3-TTS vs Chatterbox Turbo vs Kokoro).
- **Phase 1 (MVP)**: `xp` core, player, runtime v1, one TTS engine, the
  `/explainer` skill at `draft` and `standard`.
- **Phase 2**: headless-Chromium validation, `xp snap` screenshots and
  contact sheets, screenshot-based visual review, best-of-N, `xp voices`.
- **Phase 3**: generate and leave feedback from inside the GUI, MP4 export.
