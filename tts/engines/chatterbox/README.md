# chatterbox: Chatterbox Turbo engine

A/B candidate against Qwen3-TTS in Phase 0 (MIT code and weights, English only, zero-shot
cloning from a ~10 s clip, inaudible PerTh watermark). **Untested on real hardware**; only
`python -m py_compile` was run.

- Voices are reference clips: `voices/<voice>.wav`; default `narrator`. Without the file the
  model's built-in conditioning is used (if the installed version has one).
- `pace` is ignored (no speed control).
- Runs in fp32 on every backend.

## ROCm

- torch/torchaudio come from `download.pytorch.org/whl/rocm7.2` through the `rocm` uv extra
  (`uv run --extra rocm xp-tts`; xp adds the flag from `engine.toml`).
- Upstream pins `torch==2.6.0`; `pyproject.toml` overrides that pin
  (`[tool.uv] override-dependencies`), which is the uv equivalent of installing
  `chatterbox-tts --no-deps` on top of a ROCm torch.
- The PerTh watermarker has been reported to fail to load on ROCm (RDNA3.5). The sidecar makes
  it optional: on failure it logs a warning and continues unwatermarked. Force this with
  `XP_CHATTERBOX_WATERMARK=0`.
- CPU works but is reported about 9x slower than a GPU.

Check the wheel index versions in `pyproject.toml` against what download.pytorch.org publishes.
