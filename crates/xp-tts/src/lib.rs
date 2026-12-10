//! xp-tts: TTS sidecar orchestration and `xp build`.
//!
//! PUBLIC API CONTRACT (the CLI depends on exactly these items; keep the signatures).

use serde::Serialize;
use xp_core::{Locations, Package};

pub mod audio;
pub mod backend;
pub mod bakeoff;
mod builder;
pub mod doctor;
pub mod engine;
pub mod sidecar;
pub mod util;
pub mod wav;

pub use backend::detect as detect_backends;

#[derive(Debug, Clone, Default)]
pub struct BuildOptions {
    /// Use the draft engine (kokoro on CPU) regardless of the manifest voice.
    pub draft: bool,
    /// Override engine: an engine folder name under tts/engines, or the built-ins "none" / "tone".
    pub engine: Option<String>,
    /// Override backend: "rocm" | "cuda" | "vulkan" | "cpu".
    pub backend: Option<String>,
    /// Override voice id.
    pub voice: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum BuildEvent {
    Started { engine: String, backend: String, voice: String, cues: usize },
    Clip { id: String, cached: bool, seconds: f64, index: usize, total: usize },
    Encoding,
    Done { duration: f64 },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildReport {
    pub slug: String,
    pub engine: String,
    pub backend: String,
    pub voice: String,
    pub duration: f64,
    pub cues: usize,
    pub synthesized: usize,
    pub cached: usize,
    pub narration: Option<String>,
}

/// Build narration audio and timeline.json for a package. Writes audio/, timeline.json, build.json.
pub fn build(
    pkg: &Package,
    locs: &Locations,
    opts: &BuildOptions,
    progress: &mut dyn FnMut(&BuildEvent),
) -> anyhow::Result<BuildReport> {
    builder::build(pkg, locs, opts, progress)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorCheck {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    /// Detected GPU/compute backends in preference order, always ending with "cpu".
    pub backends: Vec<String>,
    pub checks: Vec<DoctorCheck>,
}

/// Check ffmpeg/ffprobe/uv/claude/chrome and TTS engines; detect backends.
pub fn doctor(locs: &Locations, synth_test: bool) -> DoctorReport {
    doctor::doctor(locs, synth_test)
}

/// Engine names available (built-ins plus folders under tts/engines).
pub fn engines(locs: &Locations) -> Vec<String> {
    let mut out = vec![engine::BUILTIN_NONE.to_string(), engine::BUILTIN_TONE.to_string()];
    if let Some(dir) = locs.engines_dir() {
        let mut found: Vec<String> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.path().join(engine::ENGINE_FILE).is_file())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        found.sort();
        out.extend(found);
    }
    out
}
