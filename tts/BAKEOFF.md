# Voice bake-off and pronunciation

How to pick the narration voice by ear, set it per explainer (or as your default), and fix words
the voice gets wrong. Everything runs locally; nothing here assumes a GPU vendor.

## 1. Run the bake-off

```bash
cargo install --path crates/xp     # from the repo root, after pulling
xp doctor                          # shows the backends found: rocm, cuda, vulkan, cpu
xp tts bakeoff --open
```

With no arguments this reads six sample lines (plain narration, a question, numbers and units,
acronyms, a long technical sentence) with every engine under `tts/engines/` and the voices listed
under `bakeoff` in each `engine.toml`:

| engine | voices tried | backends (preference order) |
|---|---|---|
| qwen3 (Qwen3-TTS 1.7B) | Ryan, Aiden | rocm, cuda, vulkan, cpu |
| chatterbox (Chatterbox Turbo) | narrator | rocm, cuda, cpu |
| kokoro (Kokoro 82M) | af_heart, am_michael | cpu |

The backend is picked the same way as `xp build`: `--backend`, else `[tts] backend` in
`~/.config/explainers/config.toml`, else the first detected backend the engine supports. On an
AMD RDNA4 card with ROCm 7.2 installed that is `rocm`.

The first run of each engine installs its Python environment (`uv`, PyTorch from
download.pytorch.org for your backend) and downloads the model from Hugging Face, which can take
a while and several GB. Later runs start in seconds. A candidate that fails (no GPU, missing
reference clip, download error) is listed with its error and the others still run.

The listening page (`index.html` in the output folder, default `workspace/.xp/bakeoff/<time>/`)
has one row per line and one column per voice. Use **Play row** to hear one line in every voice,
**Blind test** to hide names and shuffle the columns, and rate each voice 1 to 5 with notes. It
also shows load time and speed (RTF: compute seconds per second of audio; below 1 is faster than
real time). Every clip is trimmed and loudness-normalised exactly like `xp build`, so loudness
does not bias the comparison.

Useful variations:

```bash
xp tts bakeoff how-tcp-handshake --lines 8          # read cues from a real explainer (its lexicon applies)
xp tts bakeoff --candidates qwen3:Ryan@rocm,qwen3:Ryan@vulkan,qwen3:Ryan@cpu   # compare backends
xp tts bakeoff --candidates qwen3:Ryan,qwen3:Aiden,chatterbox,kokoro:bf_emma --text "Your own line."
xp tts voices                                        # voices each engine offers
xp tts voices qwen3 --probe                          # ask the model itself (starts it)
```

Engine notes:

- **Qwen3-TTS**: `XP_QWEN3_INSTRUCT="calm, warm documentary narrator"` adds a plain-words
  direction. It ignores `pace`. Vulkan needs the GGML binary described in
  `tts/engines/qwen3/README.md`.
- **Chatterbox** clones a voice from `tts/engines/chatterbox/voices/<voice>.wav` (about 10 s of
  clean speech you have the rights to). Put a clip at `voices/narrator.wav` before the bake-off.
  The voice id is the file name, and new clips show up in pickers automatically.
- **Kokoro** is CPU only and the fast draft voice (`xp build --draft`).

## 2. Use the winner

```bash
xp voice how-tcp-handshake --engine qwen3 --voice Ryan   # this explainer
xp build how-tcp-handshake                               # rebuild its narration
xp voice --default --engine qwen3 --voice Ryan           # default for new explainers
xp voice how-tcp-handshake                               # show its voice and whether the build is current
```

The default lives in `[tts]` of `~/.config/explainers/config.toml` (`engine`, `voice`, `pace`)
and is written into `explainer.json` by `xp new`, so `/explainer` runs pick it up. In the GUI,
Studio's inspector has a **Voice** picker for the whole explainer: choose, Save, then Redo voice.

## 3. Fix pronunciation

```bash
xp tts lint how-tcp-handshake            # words the voice may misread, with suggestions
xp tts lint how-tcp-handshake --fix      # write every suggestion into the package's lexicon.json
xp tts say "We ran it on ROCm with gfx1201." --pkg how-tcp-handshake --play   # listen first
xp tts fix how-tcp-handshake CUDA "kooda"                  # one word, this package
xp tts fix how-tcp-handshake SYN "sin" --engine kokoro     # only for one engine
xp tts fix how-tcp-handshake ROCm "rock M" --shared        # every package (tts/lexicon.json)
xp tts fix how-tcp-handshake SYN --remove
```

The checker flags acronyms (`TCP`, `APIs`), units (`10ms`, `4GB`), versions (`v1.2`), letters
with digits (`gfx1201`), symbols and code (`tools/call`, `->`, `C++`), and paths or URLs (those
need the cue's `say`). `--all` also lists mixed-case words like `WebSocket`, which most voices
read fine. `xp validate` shows the same findings as warnings.

Engines differ: Qwen3 often reads a name that Kokoro mangles. A lexicon value can be per engine:

```json
{ "MCP": "M C P",
  "Qwen": { "default": "chwen", "qwen3": "Qwen" } }
```

An engine with no entry and no `"default"` reads the word as written. A per-engine entry in a
package refines the shared `tts/lexicon.json` entry for that word instead of replacing it.
