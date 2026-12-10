//! End-to-end build with the built-in `tone` engine (no Python, no models).
//! Skips gracefully when ffmpeg/ffprobe are missing.

use serde_json::json;
use std::path::Path;
use std::process::Command;
use xp_core::{Locations, Package};
use xp_tts::{build, BuildEvent, BuildOptions};

fn have(tool: &str) -> bool {
    Command::new(tool).arg("-version").output().map(|o| o.status.success()).unwrap_or(false)
}

fn locs(base: &Path) -> Locations {
    Locations { library: base.join("lib"), workspace: base.join("ws"), root: None }
}

fn write_pkg(dir: &Path, manifest: serde_json::Value) -> Package {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("explainer.json"), serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    Package::load(dir).unwrap()
}

fn read_json(p: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn probe(p: &Path) -> f64 {
    xp_tts::audio::probe_duration(p).unwrap()
}

/// Decode an audio file to mono 48 kHz samples.
fn decode(p: &Path, tmp: &Path) -> Vec<i16> {
    let out = tmp.join("decoded.wav");
    let st = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(p)
        .args(["-ac", "1", "-ar", "48000", "-c:a", "pcm_s16le"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(st.success());
    xp_tts::wav::read_wav(&out).unwrap().samples
}

fn rms(s: &[i16], from: f64, to: f64) -> f64 {
    let a = ((from * 48000.0) as usize).min(s.len());
    let b = ((to * 48000.0) as usize).min(s.len());
    if b <= a {
        return 0.0;
    }
    (s[a..b].iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / (b - a) as f64).sqrt()
}

fn manifest(cues_b: serde_json::Value) -> serde_json::Value {
    json!({
        "format": "xp/1", "slug": "tone-test", "title": "Tone test",
        "voice": { "engine": "kokoro", "voice": "af_heart", "pace": 1.0 },
        "chapters": [
            { "id": "a", "title": "A", "cues": [
                { "id": "a-1", "text": "Hello there, this is the first cue." },
                { "id": "a-2", "text": "Short.", "minDur": 3.0 }
            ]},
            { "id": "b", "title": "B", "cues": cues_b }
        ]
    })
}

#[test]
fn tone_build_end_to_end() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skipping: ffmpeg/ffprobe not installed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("XP_CACHE", tmp.path().join("cache"));
    let l = locs(tmp.path());
    let dir = tmp.path().join("ws").join("tone-test");
    let pkg = write_pkg(
        &dir,
        manifest(json!([
            { "id": "b-1", "text": "Use MCP here.", "say": "Use the model context protocol here.", "gapAfter": 0.5 },
            { "id": "b-2", "text": "The end of the test package." }
        ])),
    );
    std::fs::write(dir.join("lexicon.json"), r#"{"MCP":"M C P"}"#).unwrap();
    // A stale cue file from an earlier version.
    std::fs::create_dir_all(dir.join("audio")).unwrap();
    std::fs::write(dir.join("audio/cue-old.opus"), b"x").unwrap();

    let opts = BuildOptions { engine: Some("tone".into()), ..Default::default() };
    let mut events = Vec::new();
    let rep = build(&pkg, &l, &opts, &mut |e| events.push(e.clone())).unwrap();
    assert_eq!(rep.engine, "tone");
    assert_eq!(rep.voice, "tone");
    assert_eq!(rep.cues, 4);
    assert_eq!(rep.synthesized, 4);
    assert_eq!(rep.narration.as_deref(), Some("audio/narration.opus"));
    assert!(matches!(events.first(), Some(BuildEvent::Started { .. })));
    assert!(matches!(events.last(), Some(BuildEvent::Done { .. })));

    let tl = pkg.timeline().unwrap().unwrap();
    assert_eq!(tl.cues.len(), 4);
    assert_eq!(tl.narration.as_deref(), Some("audio/narration.opus"));
    assert!((tl.duration - rep.duration).abs() < 1e-9);
    // Speech ≈ estimate (15 chars/s) since the tone has that length; trim keeps it close.
    let a1 = &tl.cues[0];
    let est = xp_core::estimate_speech_seconds("Hello there, this is the first cue.", 1.0);
    assert!((a1.speech_end - a1.start - est).abs() < 0.2, "{a1:?} vs {est}");
    assert!((tl.cues[1].end - tl.cues[1].start - 3.0).abs() < 1e-6, "minDur respected");
    for c in &tl.cues {
        let p = dir.join(c.audio.as_ref().unwrap());
        assert!(p.is_file(), "{}", p.display());
        let d = probe(&p);
        assert!((d - (c.speech_end - c.start)).abs() < 0.03, "{} {d}", c.id);
    }
    assert!(!dir.join("audio/cue-old.opus").exists(), "stale cue removed");

    // Narration length == timeline length.
    let narr = dir.join("audio/narration.opus");
    let nd = probe(&narr);
    assert!((nd - tl.duration).abs() < 0.02, "narration {nd} vs timeline {}", tl.duration);
    // And each cue's speech starts at its timeline start.
    let pcm = decode(&narr, tmp.path());
    for c in &tl.cues {
        assert!(rms(&pcm, c.start + 0.07, c.start + 0.12) > 1000.0, "speech at start of {}", c.id);
        if c.start > 0.0 {
            assert!(rms(&pcm, c.start - 0.15, c.start - 0.03) < 50.0, "silence before {}", c.id);
        }
    }

    // build.json shape: Package::built_voice reads it, and the timeline is fresh.
    let b = read_json(&dir.join("build.json"));
    assert_eq!(b["engine"], "tone");
    assert_eq!(b["backend"], "cpu");
    assert_eq!(b["clips"].as_object().unwrap().len(), 4);
    assert!(b["builtAt"].as_u64().unwrap() > 0);
    let bv = pkg.built_voice().unwrap();
    assert_eq!((bv.engine.as_str(), bv.voice.as_str()), ("tone", "tone"));
    assert!(pkg.timeline_fresh(None).unwrap());

    // Second build: everything cached; outputs identical timings.
    let rep2 = build(&pkg, &l, &opts, &mut |_| {}).unwrap();
    assert_eq!(rep2.synthesized, 0);
    assert_eq!(rep2.cached, 4);
    assert_eq!(pkg.timeline().unwrap().unwrap().cues, tl.cues);

    // Remove a cue: its audio disappears, narration shrinks.
    let pkg = write_pkg(&dir, manifest(json!([{ "id": "b-2", "text": "The end of the test package." }])));
    let rep3 = build(&pkg, &l, &opts, &mut |_| {}).unwrap();
    assert_eq!(rep3.synthesized, 0);
    assert!(!dir.join("audio/cue-b-1.opus").exists());
    let tl3 = pkg.timeline().unwrap().unwrap();
    assert!((probe(&narr) - tl3.duration).abs() < 0.02);

    // Engine none: estimated durations, no audio.
    let none = BuildOptions { engine: Some("none".into()), ..Default::default() };
    let rep4 = build(&pkg, &l, &none, &mut |_| {}).unwrap();
    assert_eq!(rep4.narration, None);
    let tl4 = pkg.timeline().unwrap().unwrap();
    assert_eq!(tl4.narration, None);
    assert!(tl4.cues.iter().all(|c| c.audio.is_none()));
    assert!(!narr.exists());
    assert!(!dir.join("audio/cue-a-1.opus").exists());
    let est = xp_core::estimate_speech_seconds("Hello there, this is the first cue.", 1.0);
    assert!((tl4.cues[0].speech_end - est).abs() < 0.001);

    // Long package: 10 minutes of cues must not drift (> 20 ms) between narration and timeline.
    let text = "This sentence is about ten seconds long when it is read at fifteen characters per second, which is our estimate rate here and there.";
    let cues: Vec<_> = (0..70).map(|i| json!({ "id": format!("c-{i}"), "text": text, "gapAfter": 0.317 })).collect();
    let long = write_pkg(
        &tmp.path().join("ws").join("long"),
        json!({ "format": "xp/1", "slug": "long", "title": "Long",
                "chapters": [{ "id": "c", "title": "C", "cues": cues }] }),
    );
    let rep5 = build(&long, &l, &opts, &mut |_| {}).unwrap();
    assert_eq!(rep5.synthesized, 1, "identical texts are synthesized once");
    let tl5 = long.timeline().unwrap().unwrap();
    assert!(tl5.duration > 600.0, "{}", tl5.duration);
    let n5 = long.path("audio/narration.opus");
    let d5 = probe(&n5);
    eprintln!("long package: timeline {:.3}s, narration {:.4}s, diff {:.1} ms", tl5.duration, d5, (d5 - tl5.duration) * 1000.0);
    assert!((d5 - tl5.duration).abs() < 0.02, "narration {d5} vs timeline {}", tl5.duration);
    let pcm5 = decode(&n5, tmp.path());
    let last = tl5.cues.last().unwrap();
    assert!(rms(&pcm5, last.start + 0.07, last.start + 0.12) > 1000.0);
    assert!(rms(&pcm5, last.start - 0.15, last.start - 0.03) < 50.0);
}
