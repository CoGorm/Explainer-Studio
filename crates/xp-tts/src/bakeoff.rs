//! Voice tools: one-off synthesis (`xp tts say`) and the voice bake-off (`xp tts bakeoff`),
//! which renders the same lines with several engines and voices for side-by-side listening.

use crate::audio;
use crate::backend;
use crate::engine::{self, BUILTIN_NONE, BUILTIN_TONE};
use crate::sidecar::Sidecar;
use crate::util::{which, write_atomic};
use crate::wav;
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Instant;
use xp_core::lexicon::LexiconFile;
use xp_core::{estimate_speech_seconds, Lexicon, Locations};

const TONE_RATE: u32 = 24000;

/// Lines used when no package is given: plain narration, a question, numbers and units,
/// acronyms the shared lexicon covers, and one long technical sentence.
pub const SAMPLE_LINES: &[&str] = &[
    "Every time you open a web page, two computers quietly agree to talk before a single byte of the page moves.",
    "So why three messages, and not two?",
    "In 2024, a mid-range GPU could run this model in about 40 milliseconds per step, using six gigabytes of VRAM.",
    "The client sends a request over TCP, the server answers in JSON, and DNS told the client where to find it.",
    "Think of it like a phone call: you say hello, they say hello back, and only then does the real conversation begin.",
    "Inverse kinematics works backwards: given where the hand should be, it solves for the angles of the shoulder and the elbow.",
];

/// One engine + voice (+ optional backend) to try: `engine[:voice][@backend]`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Candidate {
    pub engine: String,
    /// Empty = the engine's default voice.
    pub voice: String,
    pub backend: Option<String>,
}

impl Candidate {
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.trim();
        let (rest, backend) = match s.split_once('@') {
            Some((r, b)) if !b.is_empty() => (r, Some(b.to_string())),
            Some(_) => bail!("empty backend in '{s}'"),
            None => (s, None),
        };
        let (engine, voice) = rest.split_once(':').unwrap_or((rest, ""));
        if engine.is_empty() {
            bail!("candidate '{s}' has no engine (use engine[:voice][@backend], e.g. qwen3:Ryan@rocm)");
        }
        Ok(Candidate { engine: engine.into(), voice: voice.into(), backend })
    }

    /// Folder-safe id, e.g. `qwen3-Ryan-rocm`.
    pub fn id(&self) -> String {
        let mut s = format!("{}-{}", self.engine, self.voice);
        if let Some(b) = &self.backend {
            s.push('-');
            s.push_str(b);
        }
        s.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
    }
}

/// Default candidates: every installed engine with its `bakeoff` voices (else its default voice).
pub fn default_candidates(locs: &Locations) -> Vec<Candidate> {
    let mut out = Vec::new();
    for name in crate::engines(locs) {
        if engine::is_builtin(&name) {
            continue;
        }
        match engine::load_engine(locs, &name) {
            Ok(e) => out.extend(
                e.bakeoff_voices().into_iter().map(|v| Candidate { engine: name.clone(), voice: v, backend: None }),
            ),
            Err(_) => out.push(Candidate { engine: name, voice: String::new(), backend: None }),
        }
    }
    out
}

/// An open engine: a running sidecar, or a built-in.
pub struct Synth {
    pub engine: String,
    pub backend: String,
    pub default_voice: String,
    sidecar: Option<Sidecar>,
    /// Seconds from start to the sidecar's hello (environment setup + model load).
    pub load_seconds: f64,
}

impl Synth {
    pub fn open(locs: &Locations, engine_name: &str, backend_opt: Option<&str>) -> Result<Self> {
        if engine_name == BUILTIN_NONE {
            bail!("engine 'none' makes no audio; pick a real engine (or 'tone' for a test tone)");
        }
        if engine_name == BUILTIN_TONE {
            return Ok(Synth {
                engine: BUILTIN_TONE.into(),
                backend: backend::CPU.into(),
                default_voice: BUILTIN_TONE.into(),
                sidecar: None,
                load_seconds: 0.0,
            });
        }
        let e = engine::load_engine(locs, engine_name)?;
        let configured = backend::configured_backend();
        let backend = backend::select(
            &e.config.name,
            &e.config.backends,
            &backend::detect(),
            backend_opt,
            configured.as_deref(),
        )?;
        let t0 = Instant::now();
        let sc = Sidecar::start(&e, &backend)?;
        Ok(Synth {
            engine: e.config.name.clone(),
            backend,
            default_voice: e.config.default_voice.clone(),
            sidecar: Some(sc),
            load_seconds: t0.elapsed().as_secs_f64(),
        })
    }

    /// Voices reported by the engine itself.
    pub fn voices(&mut self) -> Result<Vec<String>> {
        match self.sidecar.as_mut() {
            Some(sc) => sc.voices(),
            None => Ok(vec![self.default_voice.clone()]),
        }
    }

    /// Synthesize one raw clip (engine's native rate). Returns its length in seconds.
    pub fn raw_clip(&mut self, id: &str, text: &str, voice: &str, pace: f64, out: &Path) -> Result<f64> {
        let voice = if voice.is_empty() { self.default_voice.clone() } else { voice.to_string() };
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match self.sidecar.as_mut() {
            Some(sc) => {
                let r = sc.synth(id, text, &voice, pace, out)?;
                if !r.ok {
                    bail!("{}", r.error.unwrap_or_else(|| "synthesis failed".into()));
                }
                Ok(r.seconds)
            }
            None => {
                let secs = estimate_speech_seconds(text, pace);
                wav::write_wav(out, TONE_RATE, &wav::tone(TONE_RATE, secs))?;
                Ok(secs)
            }
        }
    }

    /// Synthesize, then trim and loudness-normalise like `xp build` (if ffmpeg is installed),
    /// so clips from different engines are compared at the same loudness.
    pub fn clip(&mut self, id: &str, text: &str, voice: &str, pace: f64, out: &Path) -> Result<f64> {
        let raw = out.with_extension("raw.wav");
        let secs = self.raw_clip(id, text, voice, pace, &raw)?;
        if which("ffmpeg").is_some() {
            let s = audio::process_clip(&raw, out)?;
            let _ = std::fs::remove_file(&raw);
            Ok(s)
        } else {
            std::fs::rename(&raw, out)?;
            Ok(secs)
        }
    }

    pub fn close(mut self) {
        if let Some(sc) = self.sidecar.take() {
            let _ = sc.quit();
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BakeoffLine {
    pub n: usize,
    /// Caption text as written.
    pub text: String,
    /// Cue id when the lines come from a package.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cue: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BakeoffClip {
    pub n: usize,
    /// Relative to the bake-off folder.
    pub file: Option<String>,
    /// Text sent to the engine (after the lexicon).
    pub speech: String,
    pub seconds: f64,
    pub synth_seconds: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BakeoffResult {
    pub id: String,
    pub engine: String,
    pub voice: String,
    pub backend: Option<String>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub load_seconds: f64,
    /// Total audio seconds produced.
    pub audio_seconds: f64,
    /// Total wall seconds spent synthesizing (excluding load).
    pub synth_seconds: f64,
    /// synth_seconds / audio_seconds (lower is faster; below 1 is faster than real time).
    pub rtf: Option<f64>,
    pub clips: Vec<BakeoffClip>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BakeoffReport {
    pub version: u32,
    pub created: u64,
    /// Package slug the lines came from, if any.
    pub package: Option<String>,
    pub pace: f64,
    pub detected_backends: Vec<String>,
    pub lines: Vec<BakeoffLine>,
    pub candidates: Vec<BakeoffResult>,
    pub dir: String,
}

pub struct BakeoffOptions {
    pub candidates: Vec<Candidate>,
    pub lines: Vec<BakeoffLine>,
    pub package: Option<String>,
    /// Lexicon files (shared first, then the package's), resolved per candidate engine.
    pub lexicon: Vec<LexiconFile>,
    pub pace: f64,
    /// Backend for candidates that do not name one.
    pub backend: Option<String>,
    pub out: PathBuf,
}

#[derive(Debug, Clone)]
pub enum BakeoffEvent<'a> {
    Loading { candidate: &'a Candidate },
    Loaded { candidate: &'a Candidate, backend: &'a str, seconds: f64 },
    Clip { candidate: &'a Candidate, n: usize, total: usize, seconds: f64, synth_seconds: f64 },
    Failed { candidate: &'a Candidate, error: &'a str },
}

/// Render every line with every candidate into `opts.out`, then write `report.json` and an
/// `index.html` listening page. A candidate that fails (engine missing, no GPU, model download
/// error) is recorded with its error; the others still run.
pub fn bakeoff(
    locs: &Locations,
    opts: &BakeoffOptions,
    progress: &mut dyn FnMut(BakeoffEvent),
) -> Result<BakeoffReport> {
    if opts.candidates.is_empty() {
        bail!("no candidates: no engines found under tts/engines (pass --candidates, e.g. tone)");
    }
    if opts.lines.is_empty() {
        bail!("no lines to read");
    }
    std::fs::create_dir_all(&opts.out).with_context(|| format!("creating {}", opts.out.display()))?;
    let mut results = Vec::new();
    for cand in &opts.candidates {
        progress(BakeoffEvent::Loading { candidate: cand });
        let mut res = BakeoffResult {
            id: cand.id(),
            engine: cand.engine.clone(),
            voice: cand.voice.clone(),
            backend: cand.backend.clone(),
            ok: false,
            error: None,
            load_seconds: 0.0,
            audio_seconds: 0.0,
            synth_seconds: 0.0,
            rtf: None,
            clips: Vec::new(),
        };
        let backend_opt = cand.backend.as_deref().or(opts.backend.as_deref());
        let mut synth = match Synth::open(locs, &cand.engine, backend_opt) {
            Ok(s) => s,
            Err(e) => {
                let msg = format!("{e:#}");
                progress(BakeoffEvent::Failed { candidate: cand, error: &msg });
                res.error = Some(msg);
                results.push(res);
                continue;
            }
        };
        if res.voice.is_empty() {
            res.voice = synth.default_voice.clone();
            res.id = Candidate { voice: res.voice.clone(), ..cand.clone() }.id();
        }
        res.backend = Some(synth.backend.clone());
        res.load_seconds = round3(synth.load_seconds);
        progress(BakeoffEvent::Loaded { candidate: cand, backend: &synth.backend, seconds: synth.load_seconds });
        let lex = Lexicon::from_files(&opts.lexicon, Some(&synth.engine));
        let mut failures = 0;
        for line in &opts.lines {
            let speech = lex.apply(&line.text);
            let rel = format!("{}/line-{}.wav", res.id, line.n);
            let t0 = Instant::now();
            let r = synth.clip(&format!("line-{}", line.n), &speech, &res.voice, opts.pace, &opts.out.join(&rel));
            let wall = t0.elapsed().as_secs_f64();
            match r {
                Ok(secs) => {
                    res.audio_seconds += secs;
                    res.synth_seconds += wall;
                    progress(BakeoffEvent::Clip {
                        candidate: cand,
                        n: line.n,
                        total: opts.lines.len(),
                        seconds: secs,
                        synth_seconds: wall,
                    });
                    res.clips.push(BakeoffClip {
                        n: line.n,
                        file: Some(rel),
                        speech,
                        seconds: round3(secs),
                        synth_seconds: round3(wall),
                        error: None,
                    });
                }
                Err(e) => {
                    failures += 1;
                    let msg = format!("{e:#}");
                    progress(BakeoffEvent::Failed { candidate: cand, error: &msg });
                    res.clips.push(BakeoffClip {
                        n: line.n,
                        file: None,
                        speech,
                        seconds: 0.0,
                        synth_seconds: round3(wall),
                        error: Some(msg),
                    });
                    // A dead sidecar fails every following line the same way.
                    if e.to_string().contains("sidecar") {
                        break;
                    }
                }
            }
        }
        synth.close();
        res.ok = failures == 0 && res.clips.len() == opts.lines.len();
        if !res.ok && res.error.is_none() {
            res.error = res.clips.iter().find_map(|c| c.error.clone());
        }
        res.audio_seconds = round3(res.audio_seconds);
        res.synth_seconds = round3(res.synth_seconds);
        res.rtf = (res.audio_seconds > 0.0).then(|| round3(res.synth_seconds / res.audio_seconds));
        results.push(res);
    }
    let report = BakeoffReport {
        version: 1,
        created: xp_core::util::now_secs(),
        package: opts.package.clone(),
        pace: opts.pace,
        detected_backends: backend::detect(),
        lines: opts.lines.clone(),
        candidates: results,
        dir: opts.out.display().to_string(),
    };
    write_atomic(&opts.out.join("report.json"), (serde_json::to_string_pretty(&report)? + "\n").as_bytes())?;
    write_atomic(&opts.out.join("index.html"), listening_page(&report)?.as_bytes())?;
    Ok(report)
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Pick up to `n` items spread evenly over `len` (always including the first).
pub fn spread(len: usize, n: usize) -> Vec<usize> {
    if n == 0 || len == 0 {
        return Vec::new();
    }
    if n >= len {
        return (0..len).collect();
    }
    let mut v: Vec<usize> = (0..n).map(|i| i * len / n).collect();
    v.dedup();
    v
}

/// The self-contained listening page (reads the report embedded in it; audio files are
/// relative, so the folder can be moved or zipped).
pub fn listening_page(report: &BakeoffReport) -> Result<String> {
    // `</` cannot appear inside the JSON script block.
    let data = serde_json::to_string(report)?.replace("</", "<\\/");
    Ok(PAGE.replace("/*REPORT*/null", &data))
}

const PAGE: &str = include_str!("bakeoff.html");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_candidates() {
        assert_eq!(
            Candidate::parse("qwen3:Ryan@rocm").unwrap(),
            Candidate { engine: "qwen3".into(), voice: "Ryan".into(), backend: Some("rocm".into()) }
        );
        assert_eq!(
            Candidate::parse("kokoro").unwrap(),
            Candidate { engine: "kokoro".into(), voice: "".into(), backend: None }
        );
        assert_eq!(Candidate::parse("chatterbox@cpu").unwrap().backend.as_deref(), Some("cpu"));
        assert!(Candidate::parse(":x").is_err());
        assert!(Candidate::parse("a@").is_err());
        assert_eq!(Candidate::parse("qwen3:Uncle Fu@cuda").unwrap().id(), "qwen3-Uncle_Fu-cuda");
    }

    #[test]
    fn spreads_lines() {
        assert_eq!(spread(19, 6), [0, 3, 6, 9, 12, 15]);
        assert_eq!(spread(3, 6), [0, 1, 2]);
        assert!(spread(0, 6).is_empty());
    }

    #[test]
    fn page_embeds_report() {
        let r = BakeoffReport {
            version: 1,
            created: 0,
            package: None,
            pace: 1.0,
            detected_backends: vec!["cpu".into()],
            lines: vec![BakeoffLine { n: 1, text: "a </script> b".into(), cue: None }],
            candidates: vec![],
            dir: "/x".into(),
        };
        let html = listening_page(&r).unwrap();
        assert!(html.contains("a <\\/script> b"));
        assert!(!html.contains("/*REPORT*/null"));
    }
}
