//! `xp doctor`: tools, browser, engines, backends.

use crate::engine::{EngineConfig, ENGINE_FILE};
use crate::util::{run_with_timeout, which};
use crate::{backend, DoctorCheck, DoctorReport};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use xp_core::Locations;

fn check(name: &str, ok: bool, detail: impl Into<String>) -> DoctorCheck {
    DoctorCheck { name: name.to_string(), ok, detail: detail.into() }
}

fn first_line(s: &str) -> String {
    s.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string()
}

fn tool_version(name: &str, args: &[&str]) -> DoctorCheck {
    match which(name) {
        None => check(name, false, "not found on PATH"),
        Some(p) => match run_with_timeout(name, args, Duration::from_secs(20)) {
            Some((true, out)) => check(name, true, format!("{} ({})", first_line(&out), p.display())),
            Some((false, out)) => check(name, false, format!("{} exited with an error: {}", p.display(), first_line(&out))),
            None => check(name, false, format!("{} did not answer", p.display())),
        },
    }
}

const BROWSERS: &[&str] = &[
    "chromium",
    "chromium-browser",
    "google-chrome",
    "google-chrome-stable",
    "chrome",
    "brave-browser",
    "brave",
    "microsoft-edge",
    "microsoft-edge-stable",
    "vivaldi",
    "thorium-browser",
];

const MAC_BROWSERS: &[&str] = &[
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
];

/// Find a Chromium-family browser (`$XP_BROWSER` first).
pub fn find_browser() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("XP_BROWSER") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
        if let Some(w) = which(&p.to_string_lossy()) {
            return Some(w);
        }
    }
    for b in BROWSERS {
        if let Some(p) = which(b) {
            return Some(p);
        }
    }
    MAC_BROWSERS.iter().map(PathBuf::from).find(|p| p.is_file())
}

pub fn doctor(locs: &Locations, synth_test: bool) -> DoctorReport {
    let mut checks = Vec::new();
    let mut ff = tool_version("ffmpeg", &["-hide_banner", "-version"]);
    if ff.ok {
        let has_opus = run_with_timeout("ffmpeg", &["-hide_banner", "-encoders"], Duration::from_secs(20))
            .is_some_and(|(_, out)| out.contains("libopus"));
        if !has_opus {
            ff.ok = false;
            ff.detail.push_str("; missing the libopus encoder");
        }
    }
    checks.push(ff);
    checks.push(tool_version("ffprobe", &["-hide_banner", "-version"]));
    checks.push(tool_version("uv", &["--version"]));
    checks.push(tool_version("claude", &["--version"]));
    checks.push(match find_browser() {
        Some(p) => check("browser", true, format!("Chromium-family browser at {}", p.display())),
        None => check("browser", false, "no Chromium-family browser found (set XP_BROWSER)"),
    });

    let backends = backend::detect();
    let configured = backend::configured_backend();
    checks.push(check(
        "backends",
        true,
        format!(
            "detected: {}{}",
            backends.join(", "),
            configured.as_ref().map(|c| format!("; config.toml [tts] backend = \"{c}\"")).unwrap_or_default()
        ),
    ));

    match locs.engines_dir() {
        None => checks.push(check("engines", false, "repo root with tts/engines not found (set XP_ROOT)")),
        Some(dir) => {
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| e.path().is_dir())
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            if names.is_empty() {
                checks.push(check("engines", false, format!("no engines in {}", dir.display())));
            }
            for name in names {
                let edir = dir.join(&name);
                let label = format!("engine:{name}");
                let cfg = match EngineConfig::load(&edir.join(ENGINE_FILE)) {
                    Ok(c) => c,
                    Err(e) => {
                        checks.push(check(&label, false, format!("{e:#}")));
                        continue;
                    }
                };
                let chosen = backend::select(&cfg.name, &cfg.backends, &backends, None, configured.as_deref());
                let installed = edir.join(".venv").is_dir();
                let detail = format!(
                    "backends {} -> {}; default voice {}; {}",
                    cfg.backends.join("/"),
                    chosen.as_deref().unwrap_or("none usable"),
                    cfg.default_voice,
                    if installed { "environment installed" } else { "not installed yet (first build runs uv sync)" }
                );
                checks.push(check(&label, chosen.is_ok(), detail));
                if synth_test && installed {
                    if let Ok(b) = chosen {
                        let e = crate::engine::EngineDir { dir: edir.clone(), config: cfg.clone() };
                        checks.push(synth_check(&e, &b));
                    }
                }
            }
        }
    }
    DoctorReport { backends, checks }
}

fn synth_check(e: &crate::engine::EngineDir, backend: &str) -> DoctorCheck {
    let label = format!("synth:{}", e.config.name);
    let run = || -> anyhow::Result<String> {
        let tmp = tempfile::tempdir()?;
        let out = tmp.path().join("test.wav");
        let t0 = Instant::now();
        let mut sc = crate::sidecar::Sidecar::start(e, backend)?;
        let load = t0.elapsed().as_secs_f64();
        let t1 = Instant::now();
        let r = sc.synth(
            "doctor",
            "This is a short test of the narration voice.",
            &e.config.default_voice,
            1.0,
            &out,
        )?;
        let synth = t1.elapsed().as_secs_f64();
        sc.quit()?;
        if !r.ok {
            anyhow::bail!("synth failed: {}", r.error.unwrap_or_default());
        }
        Ok(format!(
            "{:.2}s of audio in {:.2}s ({:.1}x real time) on {}; startup {:.1}s",
            r.seconds,
            synth,
            if synth > 0.0 { r.seconds / synth } else { 0.0 },
            backend,
            load
        ))
    };
    match run() {
        Ok(d) => check(&label, true, d),
        Err(err) => check(&label, false, format!("{err:#}")),
    }
}
