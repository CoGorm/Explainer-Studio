//! `engine.toml` parsing and engine/voice resolution.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use xp_core::{Locations, Voice};

/// Built-in engines that need no sidecar.
pub const BUILTIN_NONE: &str = "none";
pub const BUILTIN_TONE: &str = "tone";
/// Engine used by `--draft`.
pub const DRAFT_ENGINE: &str = "kokoro";
pub const ENGINE_FILE: &str = "engine.toml";

pub fn is_builtin(engine: &str) -> bool {
    engine == BUILTIN_NONE || engine == BUILTIN_TONE
}

/// Parsed `engine.toml` (see docs/CONTRACT.md section 7 and PLAN 3.5).
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct EngineConfig {
    pub name: String,
    #[serde(default = "default_protocol")]
    pub protocol: u32,
    pub default_voice: String,
    /// Native sample rate (informational; the hello line is authoritative).
    #[serde(default)]
    pub sample_rate: Option<u32>,
    /// Supported backends in order of preference.
    pub backends: Vec<String>,
    /// Voice ids worth offering in pickers (optional; the sidecar's `voices` op is the full list).
    #[serde(default)]
    pub voices: Vec<String>,
    /// Voices `xp tts bakeoff` tries by default (optional; else just `default_voice`).
    #[serde(default)]
    pub bakeoff: Vec<String>,
    #[serde(default)]
    pub backend: BTreeMap<String, BackendConfig>,
}

fn default_protocol() -> u32 {
    1
}

/// Per-backend settings, `[backend.<name>]`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct BackendConfig {
    /// "torch" | "onnx" | "ggml" ... ; "ggml" means: run `binary` directly instead of `uv run`.
    #[serde(default)]
    pub runtime: Option<String>,
    /// uv extra to enable (`uv run --extra <extra>`), e.g. picks the torch wheel index.
    #[serde(default)]
    pub extra: Option<String>,
    /// Preferred dtype, passed to the sidecar as `XP_TTS_DTYPE`.
    #[serde(default)]
    pub dtype: Option<String>,
    /// Executable for non-Python runtimes (relative to the engine dir, or on PATH).
    #[serde(default)]
    pub binary: Option<String>,
    /// Extra arguments for `binary`.
    #[serde(default)]
    pub args: Vec<String>,
    /// Environment variables for the sidecar process. Non-string values are stringified.
    #[serde(default, deserialize_with = "de_env")]
    pub env: BTreeMap<String, String>,
}

fn de_env<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    let raw: BTreeMap<String, toml::Value> = BTreeMap::deserialize(d)?;
    Ok(raw
        .into_iter()
        .map(|(k, v)| {
            let s = match v {
                toml::Value::String(s) => s,
                other => other.to_string(),
            };
            (k, s)
        })
        .collect())
}

impl EngineConfig {
    pub fn parse(text: &str) -> Result<Self> {
        let cfg: EngineConfig = toml::from_str(text)?;
        if cfg.backends.is_empty() {
            bail!("engine '{}' lists no backends", cfg.name);
        }
        if cfg.protocol != 1 {
            bail!("engine '{}' speaks protocol {}, xp speaks 1", cfg.name, cfg.protocol);
        }
        Ok(cfg)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn backend_config(&self, backend: &str) -> BackendConfig {
        self.backend.get(backend).cloned().unwrap_or_default()
    }
}

/// An engine folder under `tts/engines`.
#[derive(Debug, Clone)]
pub struct EngineDir {
    pub dir: PathBuf,
    pub config: EngineConfig,
}

pub fn engine_dir_path(locs: &Locations, name: &str) -> Option<PathBuf> {
    locs.engines_dir().map(|d| d.join(name))
}

pub fn load_engine(locs: &Locations, name: &str) -> Result<EngineDir> {
    let Some(dir) = engine_dir_path(locs, name) else {
        bail!(
            "engine '{name}': cannot find the repo root holding tts/engines (set XP_ROOT); \
             built-in engines 'none' and 'tone' work without it"
        );
    };
    let toml_path = dir.join(ENGINE_FILE);
    if !toml_path.is_file() {
        let known = crate::engines(locs).join(", ");
        bail!("unknown engine '{name}' (no {}); available: {known}", toml_path.display());
    }
    let config = EngineConfig::load(&toml_path)?;
    Ok(EngineDir { dir, config })
}

impl EngineDir {
    /// Voices to offer: the default, `voices` from engine.toml, and reference clips in
    /// `voices/*.wav` (engines that clone from a clip, such as chatterbox).
    pub fn known_voices(&self) -> Vec<String> {
        let mut out = vec![self.config.default_voice.clone()];
        out.extend(self.config.voices.iter().cloned());
        if let Ok(rd) = std::fs::read_dir(self.dir.join("voices")) {
            let mut clips: Vec<String> = rd
                .flatten()
                .filter_map(|e| {
                    let p = e.path();
                    if p.extension()? != "wav" { return None; }
                    Some(p.file_stem()?.to_string_lossy().into_owned())
                })
                .collect();
            clips.sort();
            out.extend(clips);
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|v| seen.insert(v.clone()));
        out
    }

    /// Voices `xp tts bakeoff` tries by default.
    pub fn bakeoff_voices(&self) -> Vec<String> {
        if self.config.bakeoff.is_empty() {
            vec![self.config.default_voice.clone()]
        } else {
            self.config.bakeoff.clone()
        }
    }
}

/// Pick the engine and voice for a build.
///
/// Engine: `opt_engine` > (`draft` => kokoro) > manifest engine.
/// Voice: `opt_voice` > (engine differs from the manifest's => that engine's default voice)
/// > manifest voice. Pace always comes from the manifest.
pub fn resolve_voice(
    manifest: &Voice,
    draft: bool,
    opt_engine: Option<&str>,
    opt_voice: Option<&str>,
    default_voice: impl Fn(&str) -> Result<String>,
) -> Result<Voice> {
    let engine = match (opt_engine, draft) {
        (Some(e), _) => e.to_string(),
        (None, true) => DRAFT_ENGINE.to_string(),
        (None, false) => manifest.engine.clone(),
    };
    let voice = match opt_voice {
        Some(v) => v.to_string(),
        None if engine != manifest.engine => default_voice(&engine)?,
        None => manifest.voice.clone(),
    };
    Ok(Voice { engine, voice, pace: manifest.pace })
}

/// Default voice of an engine: built-ins use their own name, others read engine.toml.
pub fn default_voice_for(locs: &Locations, engine: &str) -> Result<String> {
    if is_builtin(engine) {
        return Ok(engine.to_string());
    }
    Ok(load_engine(locs, engine)?.config.default_voice)
}

#[cfg(test)]
mod tests {
    use super::*;

    const QWEN: &str = r#"
name = "qwen3"
protocol = 1
default_voice = "narrator"
backends = ["rocm", "cuda", "vulkan", "cpu"]

[backend.rocm]
runtime = "torch"
extra = "rocm"
dtype = "bf16"
env = { MIOPEN_FIND_MODE = "FAST", OMP_NUM_THREADS = 8 }

[backend.vulkan]
runtime = "ggml"
binary = "bin/qwen3-tts-xp"
args = ["--model", "models/q.gguf"]

[backend.cpu]
extra = "cpu"
"#;

    #[test]
    fn parses_engine_toml() {
        let c = EngineConfig::parse(QWEN).unwrap();
        assert_eq!(c.name, "qwen3");
        assert_eq!(c.default_voice, "narrator");
        assert_eq!(c.backends, ["rocm", "cuda", "vulkan", "cpu"]);
        let r = c.backend_config("rocm");
        assert_eq!(r.extra.as_deref(), Some("rocm"));
        assert_eq!(r.dtype.as_deref(), Some("bf16"));
        assert_eq!(r.env["MIOPEN_FIND_MODE"], "FAST");
        assert_eq!(r.env["OMP_NUM_THREADS"], "8");
        let v = c.backend_config("vulkan");
        assert_eq!(v.runtime.as_deref(), Some("ggml"));
        assert_eq!(v.binary.as_deref(), Some("bin/qwen3-tts-xp"));
        assert_eq!(v.args.len(), 2);
        // Missing table -> defaults.
        assert_eq!(c.backend_config("cuda"), BackendConfig::default());
    }

    #[test]
    fn parses_contract_example() {
        let c = EngineConfig::parse(
            "name = \"kokoro\"\nprotocol = 1\ndefault_voice = \"af_heart\"\nbackends = [\"cpu\"]\n[backend.cpu]\nenv = { OMP_NUM_THREADS = \"8\" }\n",
        )
        .unwrap();
        assert_eq!(c.backend_config("cpu").env["OMP_NUM_THREADS"], "8");
        assert_eq!(c.backend_config("cpu").extra, None);
    }

    #[test]
    fn rejects_bad_engine_toml() {
        assert!(EngineConfig::parse("name = \"x\"\ndefault_voice = \"v\"\nbackends = []\n").is_err());
        assert!(EngineConfig::parse("name = \"x\"\nbackends = [\"cpu\"]\n").is_err());
        assert!(EngineConfig::parse(
            "name = \"x\"\nprotocol = 2\ndefault_voice = \"v\"\nbackends = [\"cpu\"]\n"
        )
        .is_err());
    }

    fn defaults(e: &str) -> Result<String> {
        Ok(match e {
            "kokoro" => "af_heart".into(),
            "qwen3" => "narrator".into(),
            "tone" => "tone".into(),
            other => bail!("unknown {other}"),
        })
    }

    fn mv(engine: &str, voice: &str) -> Voice {
        Voice { engine: engine.into(), voice: voice.into(), pace: 1.1 }
    }

    #[test]
    fn resolution_order() {
        let m = mv("qwen3", "my-voice");
        // Manifest as-is.
        assert_eq!(resolve_voice(&m, false, None, None, defaults).unwrap(), mv("qwen3", "my-voice"));
        // Draft switches to kokoro and its default voice.
        assert_eq!(resolve_voice(&m, true, None, None, defaults).unwrap(), mv("kokoro", "af_heart"));
        // Explicit voice wins.
        assert_eq!(
            resolve_voice(&m, true, None, Some("af_bella"), defaults).unwrap(),
            mv("kokoro", "af_bella")
        );
        // Engine override wins over draft.
        assert_eq!(resolve_voice(&m, true, Some("tone"), None, defaults).unwrap(), mv("tone", "tone"));
        // Override to the manifest's own engine keeps the manifest voice.
        assert_eq!(
            resolve_voice(&m, false, Some("qwen3"), None, defaults).unwrap(),
            mv("qwen3", "my-voice")
        );
        // Draft on a kokoro manifest keeps its voice (engine unchanged).
        let k = mv("kokoro", "af_bella");
        assert_eq!(resolve_voice(&k, true, None, None, defaults).unwrap(), mv("kokoro", "af_bella"));
        // Unknown engine errors.
        assert!(resolve_voice(&m, false, Some("nope"), None, defaults).is_err());
    }
}
