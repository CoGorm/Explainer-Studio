//! Compute backend detection and selection. Never assumes a GPU vendor.

use crate::util::run_with_timeout;
use anyhow::{bail, Result};
use std::path::PathBuf;
use std::time::Duration;

pub const ROCM: &str = "rocm";
pub const CUDA: &str = "cuda";
pub const VULKAN: &str = "vulkan";
pub const CPU: &str = "cpu";

/// `rocminfo` output lists at least one `gfx*` agent.
pub fn rocminfo_has_gpu(out: &str) -> bool {
    out.lines().any(|l| {
        let l = l.trim();
        (l.starts_with("Name:") || l.starts_with("Marketing Name:") || l.starts_with("ISA"))
            && l.split_whitespace().any(|w| w.starts_with("gfx") || w.contains("--gfx"))
    })
}

/// `nvidia-smi -L` prints one `GPU n: ...` line per device.
pub fn nvidia_smi_has_gpu(out: &str) -> bool {
    out.lines().any(|l| l.trim_start().starts_with("GPU "))
}

/// `vulkaninfo --summary` lists a non-CPU physical device (llvmpipe/lavapipe are CPU devices).
pub fn vulkaninfo_has_gpu(out: &str) -> bool {
    out.lines().any(|l| {
        let l = l.trim();
        l.starts_with("deviceType")
            && (l.contains("DISCRETE_GPU") || l.contains("INTEGRATED_GPU") || l.contains("VIRTUAL_GPU"))
    })
}

/// Detect backends on this machine, in preference order, always ending with "cpu".
pub fn detect() -> Vec<String> {
    let t = Duration::from_secs(10);
    let mut out = Vec::new();
    if let Some((ok, s)) = run_with_timeout("rocminfo", &[], t) {
        if ok && rocminfo_has_gpu(&s) {
            out.push(ROCM.to_string());
        }
    }
    if let Some((ok, s)) = run_with_timeout("nvidia-smi", &["-L"], t) {
        if ok && nvidia_smi_has_gpu(&s) {
            out.push(CUDA.to_string());
        }
    }
    if let Some((ok, s)) = run_with_timeout("vulkaninfo", &["--summary"], t) {
        if ok && vulkaninfo_has_gpu(&s) {
            out.push(VULKAN.to_string());
        }
    }
    out.push(CPU.to_string());
    out
}

pub fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("explainers").join("config.toml"))
}

/// `[tts] backend = "..."` from `~/.config/explainers/config.toml`, if set.
pub fn configured_backend() -> Option<String> {
    let text = std::fs::read_to_string(config_path()?).ok()?;
    parse_config_backend(&text)
}

pub fn parse_config_backend(text: &str) -> Option<String> {
    let v: toml::Value = toml::from_str(text).ok()?;
    v.get("tts")?.get("backend")?.as_str().map(str::to_string)
}

/// Choose a backend for an engine.
///
/// - `explicit` (`--backend`) must be supported by the engine, else error. It is honoured
///   even when not detected (the user knows best; the sidecar fails loudly if wrong).
/// - `configured` (config file) is used when the engine supports it, otherwise ignored.
/// - Otherwise the first detected backend the engine supports, in the engine's preference
///   order among detected ones.
pub fn select(
    engine: &str,
    supported: &[String],
    detected: &[String],
    explicit: Option<&str>,
    configured: Option<&str>,
) -> Result<String> {
    if let Some(b) = explicit {
        if supported.iter().any(|s| s == b) {
            return Ok(b.to_string());
        }
        bail!("engine '{engine}' does not support backend '{b}' (supports: {})", supported.join(", "));
    }
    if let Some(b) = configured {
        if supported.iter().any(|s| s == b) {
            return Ok(b.to_string());
        }
    }
    for s in supported {
        if detected.iter().any(|d| d == s) {
            return Ok(s.clone());
        }
    }
    bail!(
        "engine '{engine}' supports {} but this machine has {}",
        supported.join(", "),
        detected.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn selection() {
        let qwen = v(&["rocm", "cuda", "vulkan", "cpu"]);
        let kokoro = v(&["cpu"]);
        // AMD box.
        assert_eq!(select("q", &qwen, &v(&["rocm", "vulkan", "cpu"]), None, None).unwrap(), "rocm");
        // NVIDIA box.
        assert_eq!(select("q", &qwen, &v(&["cuda", "vulkan", "cpu"]), None, None).unwrap(), "cuda");
        // Intel GPU: Vulkan only.
        assert_eq!(select("q", &qwen, &v(&["vulkan", "cpu"]), None, None).unwrap(), "vulkan");
        // CPU only.
        assert_eq!(select("q", &qwen, &v(&["cpu"]), None, None).unwrap(), "cpu");
        // Kokoro always CPU even on a GPU box.
        assert_eq!(select("k", &kokoro, &v(&["rocm", "cpu"]), None, None).unwrap(), "cpu");
        // Explicit override.
        assert_eq!(select("q", &qwen, &v(&["rocm", "cpu"]), Some("cpu"), None).unwrap(), "cpu");
        assert!(select("k", &kokoro, &v(&["cpu"]), Some("rocm"), None).is_err());
        // Config override applies when supported, ignored otherwise.
        assert_eq!(select("q", &qwen, &v(&["rocm", "vulkan", "cpu"]), None, Some("vulkan")).unwrap(), "vulkan");
        assert_eq!(select("k", &kokoro, &v(&["rocm", "cpu"]), None, Some("rocm")).unwrap(), "cpu");
        // Explicit beats config.
        assert_eq!(select("q", &qwen, &v(&["cpu"]), Some("cuda"), Some("rocm")).unwrap(), "cuda");
        // No overlap.
        assert!(select("g", &v(&["cuda"]), &v(&["cpu"]), None, None).is_err());
    }

    #[test]
    fn parses_tool_output() {
        assert!(rocminfo_has_gpu("Agent 2\n  Name:                    gfx1201\n  Marketing Name:  AMD Radeon RX 9070 XT\n"));
        assert!(!rocminfo_has_gpu("Agent 1\n  Name:   AMD Ryzen 9 7950X\n  Device Type: CPU\n"));
        assert!(nvidia_smi_has_gpu("GPU 0: NVIDIA GeForce RTX 4090 (UUID: GPU-abc)\n"));
        assert!(!nvidia_smi_has_gpu("No devices were found\n"));
        assert!(vulkaninfo_has_gpu("GPU0:\n\tdeviceType         = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU\n"));
        assert!(!vulkaninfo_has_gpu("GPU0:\n\tdeviceType         = PHYSICAL_DEVICE_TYPE_CPU\n\tdeviceName = llvmpipe\n"));
    }

    #[test]
    fn parses_config() {
        assert_eq!(parse_config_backend("[tts]\nbackend = \"rocm\"\n").as_deref(), Some("rocm"));
        assert_eq!(parse_config_backend("[other]\nx = 1\n"), None);
        assert_eq!(parse_config_backend("not toml ["), None);
    }

    #[test]
    fn detect_ends_with_cpu() {
        assert_eq!(detect().last().map(String::as_str), Some("cpu"));
    }
}
