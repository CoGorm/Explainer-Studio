//! Real Kokoro build through the Python sidecar. Opt-in (downloads ~350 MB of model files
//! on first run): `XP_TEST_KOKORO=1 cargo test -p xp-tts --test build_kokoro -- --nocapture`.

use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;
use xp_core::{Locations, Package};
use xp_tts::{build, BuildEvent, BuildOptions};

#[test]
fn kokoro_build() {
    if std::env::var_os("XP_TEST_KOKORO").is_none() {
        eprintln!("skipping: set XP_TEST_KOKORO=1 to run the real Kokoro sidecar");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    if std::env::var_os("XP_CACHE").is_none() {
        std::env::set_var("XP_CACHE", tmp.path().join("cache"));
    }
    let l = Locations { library: tmp.path().join("lib"), workspace: tmp.path().join("ws"), root: Some(root) };
    let dir = tmp.path().join("ws/k");
    std::fs::create_dir_all(&dir).unwrap();
    let m = json!({
        "format": "xp/1", "slug": "k", "title": "Kokoro",
        "voice": { "engine": "kokoro", "voice": "af_heart", "pace": 1.0 },
        "chapters": [{ "id": "a", "title": "A", "cues": [
            { "id": "a-1", "text": "An MCP server exposes tools to the host over JSON messages." },
            { "id": "a-2", "text": "The host decides which tools the model may call, and when." },
            { "id": "a-3", "text": "Each result flows back to the model as plain text." }
        ]}]
    });
    std::fs::write(dir.join("explainer.json"), m.to_string()).unwrap();
    let pkg = Package::load(&dir).unwrap();
    let t0 = Instant::now();
    let rep = build(&pkg, &l, &BuildOptions::default(), &mut |e| {
        if let BuildEvent::Clip { id, seconds, cached, .. } = e {
            eprintln!("clip {id}: {seconds:.2}s cached={cached}");
        }
    })
    .unwrap();
    let wall = t0.elapsed().as_secs_f64();
    eprintln!("kokoro build: {rep:?} in {wall:.1}s");
    assert_eq!(rep.engine, "kokoro");
    assert_eq!(rep.backend, "cpu");
    let tl = pkg.timeline().unwrap().unwrap();
    let nd = xp_tts::audio::probe_duration(&dir.join("audio/narration.opus")).unwrap();
    assert!((nd - tl.duration).abs() < 0.02, "{nd} vs {}", tl.duration);
    for c in &tl.cues {
        assert!(c.speech_end - c.start > 1.5, "{c:?}");
    }
    let t1 = Instant::now();
    let rep2 = build(&pkg, &l, &BuildOptions::default(), &mut |_| {}).unwrap();
    eprintln!("cached rebuild in {:.2}s", t1.elapsed().as_secs_f64());
    assert_eq!(rep2.cached, 3);

    let d = xp_tts::doctor(&l, true);
    let synth = d.checks.iter().find(|c| c.name == "synth:kokoro").expect("synth check");
    eprintln!("doctor: {synth:?}");
    assert!(synth.ok);
}
