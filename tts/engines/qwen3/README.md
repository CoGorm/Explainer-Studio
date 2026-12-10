# qwen3: Qwen3-TTS 1.7B engine

Primary narration candidate (Apache-2.0 code and weights). **Untested on real hardware**:
written against the official [`qwen-tts`](https://pypi.org/project/qwen-tts/) package (0.1.1) and
[QwenLM/Qwen3-TTS](https://github.com/QwenLM/Qwen3-TTS); only `python -m py_compile` was run.
Phase 0 (the voice bake-off) has to confirm it works and sounds right.

## Model and voices

- Default model `Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice` (override with `XP_QWEN3_MODEL`, e.g. a
  local directory). Downloaded by Hugging Face on first run (several GB, into the HF cache).
- Voice ids are the CustomVoice speakers: `Ryan` (default) and `Aiden` are native English;
  `Vivian`, `Serena`, `Uncle_Fu`, `Dylan`, `Eric` (Chinese), `Ono_Anna` (Japanese), `Sohee` (Korean).
  `{"op":"voices"}` asks the model.
- `XP_QWEN3_INSTRUCT` adds a plain-words direction ("calm, warm documentary narrator").
- `XP_QWEN3_LANGUAGE` (default `Auto`).
- `pace` is ignored (the model has no speed control); use the instruct text instead.
- Later: voice cloning from a fixed reference clip with the `-Base` model
  (`generate_voice_clone`), so every explainer has the same narrator.

## Backends (`engine.toml`)

| backend | how | notes |
|---|---|---|
| rocm | `uv run --extra rocm` -> torch from `download.pytorch.org/whl/rocm7.2` | bf16, `sdpa`; ROCm torch keeps the `cuda` device name. `MIOPEN_FIND_MODE=FAST`. |
| cuda | `uv run --extra cuda` -> torch from `whl/cu128` | bf16, `sdpa` |
| vulkan | GGML binary (`bin/qwen3-tts-xp`) | not built here, see below |
| cpu | `uv run --extra cpu` -> torch from `whl/cpu` | fp32, slow |

Attention is always PyTorch `sdpa`; never install `flash-attn` (CUDA-first, partial ROCm support).
Check the wheel index versions in `pyproject.toml` against what download.pytorch.org publishes
(`rocm7.x`, `cu12x`) before the first run. Python is pinned to 3.12 by `.python-version`
(what upstream recommends; ROCm wheels lag on newer Pythons).

## Vulkan (GGML) backend

For machines where neither ROCm nor CUDA is wanted: a community GGML port such as
[qwen3-tts.cpp](https://github.com/predict-woo/qwen3-tts.cpp), built with Vulkan, runs on AMD,
NVIDIA and Intel GPUs. xp runs `bin/qwen3-tts-xp` directly (cwd = this folder) with the `args`
from `engine.toml`, so the binary (or a small wrapper script around the port's CLI) must speak
the same JSON-lines protocol as the Python sidecar (`tts/protocol.md`).

```sh
git clone https://github.com/predict-woo/qwen3-tts.cpp && cd qwen3-tts.cpp
cmake -B build -DGGML_VULKAN=ON -DCMAKE_BUILD_TYPE=Release && cmake --build build -j
# convert/download a GGUF of the 1.7B model into models/, then provide bin/qwen3-tts-xp:
# a wrapper that reads protocol requests on stdin and calls the port per request.
```

Not built or tested here.

## Try it

```sh
xp build <pkg> --engine qwen3            # auto-detects rocm > cuda > vulkan > cpu
xp build <pkg> --engine qwen3 --backend cpu
xp doctor                                # lists detected backends and the chosen one
```
