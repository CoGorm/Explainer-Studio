"""Explainer Studio TTS sidecar for Kokoro 82M (kokoro-onnx, CPU).

Speaks the JSON-lines protocol from tts/protocol.md on stdin/stdout.
Logs go to stderr only; stdout carries protocol lines only.
"""

from __future__ import annotations

import json
import os
import sys
import time
import urllib.request
from pathlib import Path

PROTOCOL = 1
ENGINE = "kokoro"
SAMPLE_RATE = 24000
RELEASE = "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0"
MODEL_FILES = ("kokoro-v1.0.onnx", "voices-v1.0.bin")


def log(*args: object) -> None:
    print("[kokoro]", *args, file=sys.stderr, flush=True)


def protocol_stdout():
    """Keep the real stdout for protocol lines and point fd 1 at stderr, so stray
    prints from libraries (Python or C) can never corrupt the protocol stream."""
    out_fd = os.dup(1)
    os.dup2(2, 1)
    sys.stdout = sys.stderr
    return os.fdopen(out_fd, "w", buffering=1, encoding="utf-8")


def model_dir() -> Path:
    if os.environ.get("XP_KOKORO_MODEL_DIR"):
        return Path(os.environ["XP_KOKORO_MODEL_DIR"])
    if os.environ.get("XP_CACHE"):
        base = Path(os.environ["XP_CACHE"])
    else:
        xdg = os.environ.get("XDG_CACHE_HOME")
        base = Path(xdg) if xdg else Path.home() / ".cache"
        base = base / "explainers"
    return base / "models" / "kokoro"


def ensure_models() -> tuple[Path, Path]:
    d = model_dir()
    d.mkdir(parents=True, exist_ok=True)
    for name in MODEL_FILES:
        dest = d / name
        if dest.is_file() and dest.stat().st_size > 0:
            continue
        url = f"{RELEASE}/{name}"
        log(f"downloading {url} -> {dest} (first run only)")
        tmp = dest.with_suffix(dest.suffix + ".part")
        t0 = time.time()
        with urllib.request.urlopen(url, timeout=60) as r, open(tmp, "wb") as f:
            while True:
                chunk = r.read(1 << 20)
                if not chunk:
                    break
                f.write(chunk)
        tmp.replace(dest)
        log(f"downloaded {name}: {dest.stat().st_size / 1e6:.1f} MB in {time.time() - t0:.1f}s")
    return d / MODEL_FILES[0], d / MODEL_FILES[1]


def lang_for(voice: str) -> str:
    # Kokoro voice ids start with a language letter: a = US English, b = UK English, ...
    return {
        "a": "en-us",
        "b": "en-gb",
        "e": "es",
        "f": "fr-fr",
        "h": "hi",
        "i": "it",
        "p": "pt-br",
        "j": "ja",
        "z": "cmn",
    }.get(voice[:1], "en-us")


def write_wav(path: str, samples, sr: int) -> float:
    import numpy as np
    import soundfile as sf

    data = np.asarray(samples, dtype=np.float32).reshape(-1)
    data = np.clip(data, -1.0, 1.0)
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    sf.write(path, data, sr, subtype="PCM_16")
    return len(data) / float(sr)


def main() -> int:
    out = protocol_stdout()

    def send(obj: dict) -> None:
        out.write(json.dumps(obj) + "\n")
        out.flush()

    backend = os.environ.get("XP_TTS_BACKEND", "cpu")
    try:
        model, voices = ensure_models()
        from kokoro_onnx import Kokoro

        t0 = time.time()
        kokoro = Kokoro(str(model), str(voices))
        log(f"model loaded in {time.time() - t0:.1f}s")
    except Exception as e:  # report and exit; xp shows stderr
        log(f"failed to load model: {e!r}")
        return 2

    send({"op": "hello", "protocol": PROTOCOL, "engine": ENGINE, "backend": backend,
          "sampleRate": SAMPLE_RATE})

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
                send({"ok": True, "voices": sorted(kokoro.get_voices())})
            except Exception as e:
                send({"ok": False, "error": repr(e)})
            continue
        if op == "synth":
            rid = req.get("id")
            try:
                voice = req.get("voice") or "af_heart"
                pace = float(req.get("pace") or 1.0)
                text = req["text"]
                t0 = time.time()
                samples, sr = kokoro.create(text, voice=voice, speed=pace, lang=lang_for(voice))
                secs = write_wav(req["out"], samples, sr)
                log(f"{rid}: {secs:.2f}s audio in {time.time() - t0:.2f}s")
                send({"id": rid, "ok": True, "seconds": round(secs, 4)})
            except Exception as e:
                send({"id": rid, "ok": False, "error": repr(e)})
            continue
        send({"id": req.get("id"), "ok": False, "error": f"unknown op {op!r}"})
    return 0


if __name__ == "__main__":
    sys.exit(main())
