"""JSON-lines protocol loop shared by the torch engines (see tts/protocol.md).

Copied per engine on purpose: every engine is its own uv project with its own pins.
"""

from __future__ import annotations

import json
import os
import sys
import time
from pathlib import Path
from typing import Callable


def log(engine: str, *args: object) -> None:
    print(f"[{engine}]", *args, file=sys.stderr, flush=True)


def protocol_stdout():
    """Keep the real stdout for protocol lines; point fd 1 (and sys.stdout) at stderr so
    stray prints from libraries never corrupt the protocol stream."""
    out_fd = os.dup(1)
    os.dup2(2, 1)
    sys.stdout = sys.stderr
    return os.fdopen(out_fd, "w", buffering=1, encoding="utf-8")


def cache_dir() -> Path:
    if os.environ.get("XP_CACHE"):
        return Path(os.environ["XP_CACHE"])
    xdg = os.environ.get("XDG_CACHE_HOME")
    return (Path(xdg) if xdg else Path.home() / ".cache") / "explainers"


def write_wav(path: str, samples, sr: int) -> float:
    """Write mono 16-bit PCM; returns seconds."""
    import numpy as np
    import soundfile as sf

    data = np.asarray(samples, dtype=np.float32).reshape(-1)
    data = np.clip(data, -1.0, 1.0)
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    sf.write(path, data, sr, subtype="PCM_16")
    return len(data) / float(sr)


def serve(
    engine: str,
    backend: str,
    sample_rate: int,
    synth: Callable[[str, str, float], tuple[object, int]],
    voices: Callable[[], list[str]],
    out,
) -> int:
    """Run the request loop. `synth(text, voice, pace)` returns (samples, sample_rate)."""

    def send(obj: dict) -> None:
        out.write(json.dumps(obj) + "\n")
        out.flush()

    send({"op": "hello", "protocol": 1, "engine": engine, "backend": backend,
          "sampleRate": sample_rate})
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
        except json.JSONDecodeError as e:
            send({"ok": False, "error": f"bad json: {e}"})
            continue
        op = req.get("op")
        if op == "quit":
            return 0
        if op == "voices":
            try:
                send({"ok": True, "voices": voices()})
            except Exception as e:
                send({"ok": False, "error": repr(e)})
        elif op == "synth":
            rid = req.get("id")
            try:
                t0 = time.time()
                samples, sr = synth(req["text"], req.get("voice") or "", float(req.get("pace") or 1.0))
                secs = write_wav(req["out"], samples, sr)
                log(engine, f"{rid}: {secs:.2f}s audio in {time.time() - t0:.2f}s")
                send({"id": rid, "ok": True, "seconds": round(secs, 4)})
            except Exception as e:
                log(engine, f"{rid}: failed: {e!r}")
                send({"id": rid, "ok": False, "error": repr(e)})
        else:
            send({"id": req.get("id"), "ok": False, "error": f"unknown op {op!r}"})
    return 0


def torch_device_and_dtype(backend: str):
    """ROCm and CUDA builds of PyTorch both use the "cuda" device name."""
    import torch

    gpu = backend in ("rocm", "cuda")
    if gpu and not torch.cuda.is_available():
        raise RuntimeError(f"backend {backend} requested but torch sees no GPU "
                           f"(torch {torch.__version__}, hip={getattr(torch.version, 'hip', None)}, "
                           f"cuda={torch.version.cuda})")
    device = "cuda:0" if gpu else "cpu"
    name = os.environ.get("XP_TTS_DTYPE") or ("bf16" if gpu else "fp32")
    dtype = {"bf16": torch.bfloat16, "fp16": torch.float16, "fp32": torch.float32}[name]
    return device, dtype
