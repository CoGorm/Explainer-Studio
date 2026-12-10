"""Explainer Studio TTS sidecar for Qwen3-TTS 1.7B (PyTorch; ROCm, CUDA or CPU).

UNTESTED on real hardware (Phase 0 bake-off pending). Uses the official `qwen-tts` package:
    Qwen3TTSModel.from_pretrained(..., attn_implementation="sdpa")
    model.generate_custom_voice(text=..., language=..., speaker=..., instruct=...)

Voices are the CustomVoice model's built-in speakers (e.g. "Ryan", "Aiden" for English).
Settings (environment):
    XP_QWEN3_MODEL     model id or local dir (default Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice)
    XP_QWEN3_LANGUAGE  language name passed to the model (default "Auto")
    XP_QWEN3_INSTRUCT  optional plain-words voice direction ("calm, warm narrator")
    XP_TTS_DTYPE       bf16 | fp16 | fp32 (engine.toml sets it per backend)
"""

from __future__ import annotations

import os
import sys
import time

from .protocol import log, protocol_stdout, serve, torch_device_and_dtype

ENGINE = "qwen3"
DEFAULT_MODEL = "Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice"
SAMPLE_RATE = 24000  # informational; each generate call returns the real rate


def main() -> int:
    out = protocol_stdout()
    backend = os.environ.get("XP_TTS_BACKEND", "cpu")
    model_id = os.environ.get("XP_QWEN3_MODEL", DEFAULT_MODEL)
    language = os.environ.get("XP_QWEN3_LANGUAGE", "Auto")
    instruct = os.environ.get("XP_QWEN3_INSTRUCT") or None
    try:
        import torch
        from qwen_tts import Qwen3TTSModel

        device, dtype = torch_device_and_dtype(backend)
        log(ENGINE, f"loading {model_id} on {device} as {dtype} (torch {torch.__version__})")
        t0 = time.time()
        # sdpa only: flash-attn is CUDA-first and only partly supported on ROCm.
        model = Qwen3TTSModel.from_pretrained(
            model_id, device_map=device, dtype=dtype, attn_implementation="sdpa"
        )
        log(ENGINE, f"model loaded in {time.time() - t0:.1f}s")
    except Exception as e:
        log(ENGINE, f"failed to load model: {e!r}")
        return 2

    def voices() -> list[str]:
        try:
            return sorted(model.get_supported_speakers())
        except Exception:
            return ["Aiden", "Ryan"]

    def synth(text: str, voice: str, pace: float):
        if abs(pace - 1.0) > 1e-3:
            log(ENGINE, f"pace {pace} ignored (Qwen3-TTS has no speed control; use instruct)")
        kwargs = {"text": text, "language": language, "speaker": voice or "Ryan"}
        if instruct:
            kwargs["instruct"] = instruct
        with torch.inference_mode():
            wavs, sr = model.generate_custom_voice(**kwargs)
        return wavs[0], sr

    return serve(ENGINE, backend, SAMPLE_RATE, synth, voices, out)


if __name__ == "__main__":
    sys.exit(main())
