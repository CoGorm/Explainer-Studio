//! `xp build`: synthesize (or estimate) every cue, post-process, write timeline.json and build.json.

use crate::audio::{self, Placement};
use crate::backend;
use crate::engine::{self, EngineDir, BUILTIN_NONE, BUILTIN_TONE};
use crate::sidecar::Sidecar;
use crate::util::{cache_dir, which, write_atomic};
use crate::wav;
use crate::{BuildEvent, BuildOptions, BuildReport};
use anyhow::{bail, Context, Result};
use serde_json::json;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use xp_core::{
    build_timeline, clip_key, estimate_speech_seconds, narration_hash, Locations, Package, Voice,
    BUILD_FILE, TIMELINE_FILE,
};

const NARRATION: &str = "audio/narration.opus";
/// Sample rate of the built-in tone engine (like a typical TTS model).
const TONE_RATE: u32 = 24000;
/// Synth requests kept in flight so ffmpeg work overlaps with synthesis.
const WINDOW: usize = 4;

struct CueJob {
    id: String,
    speech: String,
    key: String,
}

fn cue_audio_rel(id: &str) -> String {
    format!("audio/cue-{id}.opus")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Clip cache: `<cache>/clips/<key>.wav` (processed 48 kHz mono) + `<key>.json` {seconds}.
struct ClipCache {
    dir: PathBuf,
}

impl ClipCache {
    fn wav(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.wav"))
    }
    fn meta(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.json"))
    }
    fn get(&self, key: &str) -> Option<f64> {
        if !self.wav(key).is_file() {
            return None;
        }
        read_json(&self.meta(key))?.get("seconds")?.as_f64()
    }
    /// Process a raw TTS wav into the cache; returns speech seconds.
    fn put(&self, key: &str, raw: &Path) -> Result<f64> {
        let tmp = self.dir.join(format!(".tmp-{}-{key}.wav", std::process::id()));
        let secs = audio::process_clip(raw, &tmp)?;
        std::fs::rename(&tmp, self.wav(key))?;
        write_atomic(&self.meta(key), json!({ "seconds": secs }).to_string().as_bytes())?;
        Ok(secs)
    }
}

fn remove_stale_audio(audio_dir: &Path, keep: &dyn Fn(&str) -> bool) -> Result<()> {
    let Ok(rd) = std::fs::read_dir(audio_dir) else { return Ok(()) };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(id) = name.strip_prefix("cue-").and_then(|n| n.strip_suffix(".opus")) {
            if !keep(id) {
                std::fs::remove_file(e.path())
                    .with_context(|| format!("removing stale {}", e.path().display()))?;
            }
        }
    }
    Ok(())
}

pub fn build(
    pkg: &Package,
    locs: &Locations,
    opts: &BuildOptions,
    progress: &mut dyn FnMut(&BuildEvent),
) -> Result<BuildReport> {
    let m = &pkg.manifest;
    if m.is_legacy() {
        bail!("'{}' is a legacy package: it has no narration to build", m.slug);
    }
    let shared_lex = locs.shared_lexicon();
    let voice = engine::resolve_voice(
        &m.voice,
        opts.draft,
        opts.engine.as_deref(),
        opts.voice.as_deref(),
        |e| engine::default_voice_for(locs, e),
    )?;
    let lex = pkg.lexicon_for(shared_lex.as_deref(), &voice.engine)?;
    let eng: Option<EngineDir> =
        if engine::is_builtin(&voice.engine) { None } else { Some(engine::load_engine(locs, &voice.engine)?) };
    let backend = match (&eng, voice.engine.as_str()) {
        (None, BUILTIN_NONE) => "none".to_string(),
        (None, _) => backend::CPU.to_string(),
        (Some(e), _) => {
            let configured = backend::configured_backend();
            backend::select(
                &e.config.name,
                &e.config.backends,
                &backend::detect(),
                opts.backend.as_deref(),
                configured.as_deref(),
            )?
        }
    };
    let hash = narration_hash(m, &voice, &lex);
    let jobs: Vec<CueJob> = m
        .cues()
        .map(|(_, c)| {
            let speech = lex.apply(c.speech_text());
            let key = clip_key(&voice.engine, &voice.voice, voice.pace, &speech);
            CueJob { id: c.id.clone(), speech, key }
        })
        .collect();
    let total = jobs.len();
    progress(&BuildEvent::Started {
        engine: voice.engine.clone(),
        backend: backend.clone(),
        voice: voice.voice.clone(),
        cues: total,
    });

    let audio_dir = pkg.path("audio");
    if voice.engine == BUILTIN_NONE {
        return finish_none(pkg, &voice, &backend, &hash, &jobs, progress);
    }

    if which("ffmpeg").is_none() {
        bail!("ffmpeg is not installed (needed to process narration); try `--engine none` or install ffmpeg");
    }
    let cache_root = cache_dir();
    let cache = ClipCache { dir: cache_root.join("clips") };
    std::fs::create_dir_all(&cache.dir).with_context(|| format!("creating {}", cache.dir.display()))?;
    let tmp_root = cache_root.join("tmp");
    std::fs::create_dir_all(&tmp_root)?;
    let scratch = tempfile::Builder::new().prefix("build-").tempdir_in(&tmp_root)?;

    // Which clips need synthesis (dedupe identical texts within the package).
    let mut speech_secs: HashMap<String, f64> = HashMap::new();
    let mut cached_keys: HashMap<String, f64> = HashMap::new();
    let mut misses: Vec<&CueJob> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for j in &jobs {
        if let Some(s) = cache.get(&j.key) {
            cached_keys.insert(j.key.clone(), s);
        } else if seen.insert(j.key.clone()) {
            misses.push(j);
        }
    }

    let raw_path = |j: &CueJob| scratch.path().join(format!("{}.wav", j.key));
    let mut sidecar = if !misses.is_empty() && voice.engine != BUILTIN_TONE {
        let e = eng.as_ref().expect("non-builtin engine is loaded");
        let sc = Sidecar::start(e, &backend)?;
        if sc.hello.backend != backend {
            eprintln!("xp: note: sidecar reports backend '{}' (asked for '{backend}')", sc.hello.backend);
        }
        Some(sc)
    } else {
        None
    };
    let mut pending: VecDeque<usize> = (0..misses.len()).collect();
    let mut inflight: VecDeque<usize> = VecDeque::new();
    let pump = |sc: &mut Sidecar, pending: &mut VecDeque<usize>, inflight: &mut VecDeque<usize>| -> Result<()> {
        while inflight.len() < WINDOW {
            let Some(i) = pending.pop_front() else { break };
            let j = misses[i];
            sc.send(&Sidecar::synth_request(&j.id, &j.speech, &voice.voice, voice.pace, &raw_path(j)))?;
            inflight.push_back(i);
        }
        Ok(())
    };
    if let Some(sc) = sidecar.as_mut() {
        pump(sc, &mut pending, &mut inflight)?;
    }

    let mut synthesized = 0usize;
    let mut cached = 0usize;
    let mut done_keys: HashMap<String, f64> = HashMap::new();
    for (index, j) in jobs.iter().enumerate() {
        let (secs, was_cached) = if let Some(&s) = cached_keys.get(&j.key) {
            (s, true)
        } else if let Some(&s) = done_keys.get(&j.key) {
            (s, true)
        } else {
            let raw = raw_path(j);
            if let Some(sc) = sidecar.as_mut() {
                let expect = misses[inflight.pop_front().context("sidecar response without request")?];
                let r = sc.recv_synth()?;
                if r.id != expect.id {
                    bail!("sidecar answered '{}' but '{}' was next", r.id, expect.id);
                }
                if !r.ok {
                    bail!("synthesis of cue '{}' failed: {}", r.id, r.error.unwrap_or_default());
                }
                pump(sc, &mut pending, &mut inflight)?;
            } else {
                let secs = estimate_speech_seconds(&j.speech, voice.pace);
                wav::write_wav(&raw, TONE_RATE, &wav::tone(TONE_RATE, secs))?;
            }
            let s = cache.put(&j.key, &raw).with_context(|| format!("processing cue '{}'", j.id))?;
            let _ = std::fs::remove_file(&raw);
            done_keys.insert(j.key.clone(), s);
            synthesized += 1;
            (s, false)
        };
        if was_cached {
            cached += 1;
        }
        speech_secs.insert(j.id.clone(), secs);
        progress(&BuildEvent::Clip { id: j.id.clone(), cached: was_cached, seconds: secs, index, total });
    }
    if let Some(sc) = sidecar.take() {
        sc.quit()?;
    }

    progress(&BuildEvent::Encoding);
    let timeline = build_timeline(
        m,
        &hash,
        Some(NARRATION.to_string()),
        |id| speech_secs.get(id).copied().unwrap_or(0.0),
        |id| Some(cue_audio_rel(id)),
    );

    std::fs::create_dir_all(&audio_dir)?;
    // Reuse encoded cue files when the previous build used the same clip.
    let prev_build = read_json(&pkg.path(BUILD_FILE));
    let prev_clips: BTreeMap<String, String> = prev_build
        .as_ref()
        .and_then(|b| serde_json::from_value(b.get("clips")?.clone()).ok())
        .unwrap_or_default();
    let mut clips = BTreeMap::new();
    let mut reencoded = false;
    for j in &jobs {
        let out = pkg.path(&cue_audio_rel(&j.id));
        if prev_clips.get(&j.id) != Some(&j.key) || !out.is_file() {
            audio::encode_opus(&cache.wav(&j.key), &out)
                .with_context(|| format!("encoding cue '{}'", j.id))?;
            reencoded = true;
        }
        clips.insert(j.id.clone(), j.key.clone());
    }
    let ids: std::collections::HashSet<&str> = jobs.iter().map(|j| j.id.as_str()).collect();
    remove_stale_audio(&audio_dir, &|id| ids.contains(id))?;

    let narration_path = pkg.path(NARRATION);
    let prev_tl = pkg.timeline().ok().flatten();
    let narration_fresh = !reencoded
        && narration_path.is_file()
        && prev_clips == clips
        && prev_tl.as_ref().is_some_and(|t| t.cues == timeline.cues && t.duration == timeline.duration);
    if !narration_fresh {
        let wavs: Vec<PathBuf> = jobs.iter().map(|j| cache.wav(&j.key)).collect();
        let placements: Vec<Placement> = timeline
            .cues
            .iter()
            .zip(&wavs)
            .map(|(c, w)| Placement { clip: w, start: c.start, end: c.end })
            .collect();
        let nwav = scratch.path().join("narration.wav");
        audio::write_narration_wav(&nwav, &placements, timeline.duration)?;
        audio::encode_opus(&nwav, &narration_path).context("encoding narration")?;
    }

    write_outputs(pkg, &timeline, &voice, &backend, &clips)?;
    progress(&BuildEvent::Done { duration: timeline.duration });
    Ok(BuildReport {
        slug: m.slug.clone(),
        engine: voice.engine.clone(),
        backend,
        voice: voice.voice.clone(),
        duration: timeline.duration,
        cues: total,
        synthesized,
        cached,
        narration: Some(NARRATION.to_string()),
    })
}

fn finish_none(
    pkg: &Package,
    voice: &Voice,
    backend: &str,
    hash: &str,
    jobs: &[CueJob],
    progress: &mut dyn FnMut(&BuildEvent),
) -> Result<BuildReport> {
    let total = jobs.len();
    let mut secs = HashMap::new();
    for (index, j) in jobs.iter().enumerate() {
        let s = estimate_speech_seconds(&j.speech, voice.pace);
        secs.insert(j.id.clone(), s);
        progress(&BuildEvent::Clip { id: j.id.clone(), cached: false, seconds: s, index, total });
    }
    let timeline = build_timeline(&pkg.manifest, hash, None, |id| secs[id], |_| None);
    // No audio: drop generated audio so nothing stale is left behind.
    let audio_dir = pkg.path("audio");
    remove_stale_audio(&audio_dir, &|_| false)?;
    let narr = pkg.path(NARRATION);
    if narr.is_file() {
        std::fs::remove_file(&narr)?;
    }
    write_outputs(pkg, &timeline, voice, backend, &BTreeMap::new())?;
    progress(&BuildEvent::Done { duration: timeline.duration });
    Ok(BuildReport {
        slug: pkg.manifest.slug.clone(),
        engine: voice.engine.clone(),
        backend: backend.to_string(),
        voice: voice.voice.clone(),
        duration: timeline.duration,
        cues: total,
        synthesized: 0,
        cached: 0,
        narration: None,
    })
}

fn write_outputs(
    pkg: &Package,
    timeline: &xp_core::Timeline,
    voice: &Voice,
    backend: &str,
    clips: &BTreeMap<String, String>,
) -> Result<()> {
    let build = json!({
        "engine": voice.engine,
        "backend": backend,
        "voice": voice,
        "builtAt": now_secs(),
        "xpVersion": env!("CARGO_PKG_VERSION"),
        "clips": clips,
    });
    write_atomic(&pkg.path(BUILD_FILE), (serde_json::to_string_pretty(&build)? + "\n").as_bytes())?;
    write_atomic(&pkg.path(TIMELINE_FILE), (serde_json::to_string_pretty(timeline)? + "\n").as_bytes())?;
    Ok(())
}
