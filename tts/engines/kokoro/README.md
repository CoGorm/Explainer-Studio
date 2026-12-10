# kokoro: Kokoro 82M engine (draft and fallback)

ONNX on the CPU via [kokoro-onnx](https://github.com/thewh1teagle/kokoro-onnx). The model files
`kokoro-v1.0.onnx` (325 MB) and `voices-v1.0.bin` (28 MB) are downloaded from the kokoro-onnx
GitHub release into `$XP_CACHE/models/kokoro` (default `~/.cache/explainers/models/kokoro`) on
first run; set `XP_KOKORO_MODEL_DIR` to use existing copies. Voice ids: `af_heart` (default),
`af_bella`, `am_michael`, `bf_emma`, ... (`{"op":"voices"}` lists them). `pace` maps to
Kokoro's `speed`.
