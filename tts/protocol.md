# TTS sidecar protocol (version 1)

Every TTS engine lives in `tts/engines/<name>/` and talks to `xp` with JSON lines over stdio.
This expands docs/CONTRACT.md section 7; the contract wins if they ever disagree.

## Process

`xp build` starts **one sidecar per build** (the model loads once) and only when at least one
clip is not cached:

```
cd tts/engines/<engine>
uv run --project tts/engines/<engine> [--extra <extra>] xp-tts
```

- `--extra <extra>` is added when the chosen backend's table in `engine.toml` has `extra`
  (it selects the torch wheel index: `rocm`, `cuda`, `cpu`).
- Backends with `runtime = "ggml"` run `binary` (relative to the engine folder, or on PATH)
  with `args` instead of `uv run`. Such binaries speak this same protocol.
- Environment: the backend's `env` table, plus
  - `XP_TTS_BACKEND=<rocm|cuda|vulkan|cpu>`
  - `XP_TTS_DTYPE=<bf16|fp16|fp32>` when the backend sets `dtype`
  - `XP_CACHE=<cache dir>` (engines put downloaded models under `$XP_CACHE/models/<engine>`)
- **stdout carries protocol lines only.** Logs, progress bars and warnings go to stderr, which
  xp passes through to the user. (The Python engines re-point fd 1 at stderr at startup and keep
  a private handle for protocol output, so library prints cannot corrupt the stream.)
- xp waits up to `XP_TTS_HELLO_TIMEOUT` seconds (default 1800: the first run may install the
  environment and download models) for the hello line, and `XP_TTS_SYNTH_TIMEOUT` (default 900)
  per synth response.

## Messages

All messages are single-line JSON objects terminated by `\n`.

### 1. hello (sidecar -> xp, first line)

```json
{"op":"hello","protocol":1,"engine":"kokoro","backend":"cpu","sampleRate":24000}
```

xp refuses any `protocol` other than 1. `sampleRate` is the engine's native output rate.

### 2. synth

```json
{"op":"synth","id":"why-1","text":"An M C P server exposes tools.","voice":"af_heart","pace":1.0,"out":"/home/me/.cache/explainers/tmp/build-x/ab12.wav"}
```

- `text` is the final speech text (the cue's `say` or `text`, with the lexicon already applied).
- `out` is an absolute path; the sidecar creates parent directories if needed.
- Write a **mono 16-bit PCM WAV at the engine's native rate**. Do not trim or normalise: xp
  trims silence, normalises loudness (-16 LUFS) and encodes Opus itself.

Answer, one line, in request order:

```json
{"id":"why-1","ok":true,"seconds":2.84}
{"id":"why-1","ok":false,"error":"voice 'xx' not found"}
```

A failed synth does not end the sidecar; xp decides (it currently aborts the build with the
error).

xp may send several requests before reading answers (it keeps a small window in flight), so
always answer strictly in order.

### 3. voices

```json
{"op":"voices"}
```
```json
{"ok":true,"voices":["af_heart","af_bella","am_michael"]}
```

### 4. quit

```json
{"op":"quit"}
```

The sidecar exits with status 0. Closing stdin (EOF) must also end it cleanly.

## Example session

```
<- {"op":"hello","protocol":1,"engine":"kokoro","backend":"cpu","sampleRate":24000}
-> {"op":"synth","id":"a-1","text":"Hello.","voice":"af_heart","pace":1.0,"out":"/tmp/a.wav"}
-> {"op":"synth","id":"a-2","text":"Goodbye.","voice":"af_heart","pace":1.0,"out":"/tmp/b.wav"}
<- {"id":"a-1","ok":true,"seconds":0.91}
<- {"id":"a-2","ok":true,"seconds":1.02}
-> {"op":"quit"}
   (exit 0)
```

Try an engine by hand:

```sh
cd tts/engines/kokoro
printf '%s\n' '{"op":"voices"}' '{"op":"quit"}' | uv run --project . xp-tts
```

## engine.toml

```toml
name = "qwen3"
protocol = 1
default_voice = "Ryan"
sample_rate = 24000                       # informational
backends = ["rocm", "cuda", "vulkan", "cpu"]   # preference order
voices = ["Ryan", "Aiden"]                # optional: offered in pickers (plus voices/*.wav clips)
bakeoff = ["Ryan", "Aiden"]               # optional: voices `xp tts bakeoff` tries

[backend.rocm]
runtime = "torch"          # torch | onnx | ggml
extra = "rocm"             # uv extra -> torch wheel index
dtype = "bf16"             # -> XP_TTS_DTYPE
env = { MIOPEN_FIND_MODE = "FAST" }

[backend.vulkan]
runtime = "ggml"
binary = "bin/qwen3-tts-xp"
args = ["--model", "models/q.gguf"]
```

## Backend choice

1. `xp build --backend B` (must be listed in `backends`).
2. `~/.config/explainers/config.toml` `[tts] backend = "B"`, if the engine supports it.
3. Otherwise the first entry of `backends` that was detected: ROCm (`rocminfo` lists a `gfx*`
   agent), CUDA (`nvidia-smi -L` lists a GPU), Vulkan (`vulkaninfo --summary` lists a GPU
   device), CPU (always).

Clips are cached per engine, voice, pace and text (`<cache>/clips/<sha256>.wav`), not per
backend; `build.json` records the backend used.
