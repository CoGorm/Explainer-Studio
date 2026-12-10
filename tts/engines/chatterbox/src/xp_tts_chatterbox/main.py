"""Explainer Studio TTS sidecar for Chatterbox Turbo (PyTorch; ROCm, CUDA or CPU).

UNTESTED on real hardware (Phase 0 A/B candidate). Uses the upstream API:
    from chatterbox.tts_turbo import ChatterboxTurboTTS
    model = ChatterboxTurboTTS.from_pretrained(device="cuda")
    wav = model.generate(text, audio_prompt_path="ref.wav")   # tensor, model.sr

Voices: `voices/<voice>.wav` reference clips (about 10 s) next to engine.toml.
ROCm notes:
  * torch comes from the ROCm wheel index (uv extra "rocm"); upstream's torch==2.6.0 pin is
    overridden in pyproject.toml (the uv form of `pip install --no-deps`).
  * The PerTh watermarker can fail to load on ROCm builds. It is optional here: if it fails
    (or XP_CHATTERBOX_WATERMARK=0) a no-op watermarker is used and a warning is logged.
"""

from __future__ import annotations

import os
import sys
import time
import types
from pathlib import Path

from .protocol import log, protocol_stdout, serve, torch_device_and_dtype

ENGINE = "chatterbox"
SAMPLE_RATE = 24000
VOICES_DIR = Path(os.environ.get("XP_CHATTERBOX_VOICES", Path.cwd() / "voices"))


class _NoWatermark:
    def apply_watermark(self, wav, sample_rate=None, **_):
        return wav

    def get_watermark(self, *_, **__):
        return 0.0


def make_watermark_optional() -> None:
    """Patch `perth` so a broken or disabled watermarker never stops synthesis."""
    disabled = os.environ.get("XP_CHATTERBOX_WATERMARK", "1") == "0"
    try:
        import perth  # resemble-perth
    except Exception as e:
        log(ENGINE, f"watermarker unavailable ({e!r}); continuing without it")
        stub = types.ModuleType("perth")
        stub.PerthImplicitWatermarker = _NoWatermark
        stub.DummyWatermarker = _NoWatermark
        sys.modules["perth"] = stub
        return
    if disabled:
        log(ENGINE, "watermarking disabled by XP_CHATTERBOX_WATERMARK=0")
        perth.PerthImplicitWatermarker = _NoWatermark
        return
    try:
        perth.PerthImplicitWatermarker()
    except Exception as e:
        log(ENGINE, f"watermarker failed to load ({e!r}), common on ROCm; continuing without it")
        perth.PerthImplicitWatermarker = _NoWatermark


def main() -> int:
    out = protocol_stdout()
    backend = os.environ.get("XP_TTS_BACKEND", "cpu")
    try:
        import torch

        device, _dtype = torch_device_and_dtype(backend)  # Chatterbox runs in fp32
        make_watermark_optional()
        from chatterbox.tts_turbo import ChatterboxTurboTTS

        log(ENGINE, f"loading Chatterbox Turbo on {device} (torch {torch.__version__})")
        t0 = time.time()
        model = ChatterboxTurboTTS.from_pretrained(device=device.split(":")[0])
        log(ENGINE, f"model loaded in {time.time() - t0:.1f}s")
    except Exception as e:
        log(ENGINE, f"failed to load model: {e!r}")
        return 2

    def voices() -> list[str]:
        return sorted(p.stem for p in VOICES_DIR.glob("*.wav"))

    def synth(text: str, voice: str, pace: float):
        if abs(pace - 1.0) > 1e-3:
            log(ENGINE, f"pace {pace} ignored (Chatterbox has no speed control)")
        ref = VOICES_DIR / f"{voice}.wav"
        kwargs = {}
        if ref.is_file():
            kwargs["audio_prompt_path"] = str(ref)
        elif voice:
            log(ENGINE, f"no reference clip {ref}; using the model's built-in voice")
        with torch.inference_mode():
            wav = model.generate(text, **kwargs)
        return wav.detach().float().cpu().numpy().reshape(-1), int(model.sr)

    return serve(ENGINE, backend, SAMPLE_RATE, synth, voices, out)


if __name__ == "__main__":
    sys.exit(main())
