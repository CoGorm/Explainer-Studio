//! Doctor and engine listing against the repo's own tts/engines folder.

use std::path::PathBuf;
use xp_core::Locations;

fn locs() -> Locations {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    Locations { library: root.join("no-lib"), workspace: root.join("no-ws"), root: Some(root) }
}

#[test]
fn engines_lists_builtins_and_folders() {
    let e = xp_tts::engines(&locs());
    assert_eq!(&e[..2], ["none", "tone"]);
    for name in ["kokoro", "qwen3", "chatterbox"] {
        assert!(e.iter().any(|x| x == name), "{e:?}");
    }
    let none = Locations { root: None, ..locs() };
    assert_eq!(xp_tts::engines(&none), ["none", "tone"]);
}

#[test]
fn doctor_reports() {
    let r = xp_tts::doctor(&locs(), false);
    assert_eq!(r.backends.last().map(String::as_str), Some("cpu"));
    for name in ["ffmpeg", "ffprobe", "uv", "claude", "browser", "backends"] {
        assert!(r.checks.iter().any(|c| c.name == name), "missing {name}");
    }
    // Every shipped engine.toml parses and has a usable backend on any machine (cpu).
    for name in ["engine:kokoro", "engine:qwen3", "engine:chatterbox"] {
        let c = r.checks.iter().find(|c| c.name == name).unwrap();
        assert!(c.ok, "{c:?}");
    }
    eprintln!("{}", serde_json::to_string_pretty(&r).unwrap());
}
