//! End-to-end tests of the `xp` binary with isolated workspace and library folders.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Env {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    workspace: PathBuf,
    library: PathBuf,
}

impl Env {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let workspace = root.join("workspace");
        let library = root.join("library");
        Env { _tmp: tmp, root, workspace, library }
    }

    fn xp(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_xp"))
            .args(args)
            .current_dir(&self.root)
            .env("XP_WORKSPACE", &self.workspace)
            .env("XP_LIBRARY", &self.library)
            .env("XP_ROOT", &self.root)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.xp(args);
        assert!(out.status.success(), "xp {args:?} failed:\n{}{}", stdout(&out), stderr(&out));
        stdout(&out)
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn json(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("not JSON ({e}):\n{s}"))
}

fn append(path: &Path, text: &str) {
    let mut s = std::fs::read_to_string(path).unwrap();
    s.push_str(text);
    std::fs::write(path, s).unwrap();
}

#[test]
fn new_validate_and_break_a_scene() {
    let env = Env::new();
    env.ok(&["new", "demo", "Demo"]);
    assert!(env.workspace.join("demo/scene/ch-intro.js").is_file());

    let rep = json(&env.ok(&["validate", "demo", "--json"]));
    assert_eq!(rep["ok"], true, "{rep:#}");
    assert_eq!(rep["errors"].as_array().unwrap().len(), 0);

    append(&env.workspace.join("demo/scene/ch-intro.js"), "\nfetch(\"https://example.com\");\n");
    let out = env.xp(&["validate", "demo", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let rep = json(&stdout(&out));
    assert_eq!(rep["ok"], false);
    let err = &rep["errors"][0];
    assert_eq!(err["layer"], 3);
    assert_eq!(err["code"], "forbidden-api");
    assert_eq!(err["file"], "scene/ch-intro.js");
    assert_eq!(err["chapter"], "intro");

    // Human output also fails and names the file and line.
    let out = env.xp(&["validate", "demo"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).contains("scene/ch-intro.js:"), "{}", stdout(&out));
}

#[test]
fn broken_manifest_is_a_layer_1_error() {
    let env = Env::new();
    env.ok(&["new", "demo", "Demo"]);
    std::fs::write(env.workspace.join("demo/explainer.json"), "{ not json").unwrap();
    let out = env.xp(&["validate", "demo", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(json(&stdout(&out))["errors"][0]["layer"], 1);
}

#[test]
fn schema_is_json() {
    let env = Env::new();
    let schema = json(&env.ok(&["schema"]));
    assert!(schema["properties"]["chapters"].is_object(), "{schema:#}");
}

#[test]
fn pack_import_and_list() {
    let env = Env::new();
    env.ok(&["new", "demo", "Demo"]);
    std::fs::create_dir_all(env.workspace.join("demo/.xp")).unwrap();
    std::fs::write(env.workspace.join("demo/.xp/scratch.txt"), "x").unwrap();
    let pkg = env.root.join("demo.xpkg");
    env.ok(&["pack", "demo", "-o", pkg.to_str().unwrap()]);
    env.ok(&["import", pkg.to_str().unwrap()]);
    assert!(env.library.join("demo/scene/index.js").is_file());
    assert!(!env.library.join("demo/.xp").exists());

    let list = json(&env.ok(&["list", "--json"]));
    let sources: Vec<_> = list.as_array().unwrap().iter().map(|p| p["source"].as_str().unwrap()).collect();
    assert_eq!(sources, vec!["library", "workspace"]);

    let info = json(&env.ok(&["info", "demo", "--json"]));
    assert_eq!(info["chapters"][0]["id"], "intro");
    assert_eq!(info["built"], false);
}

#[test]
fn publish_requires_a_build() {
    let env = Env::new();
    env.ok(&["new", "demo", "Demo"]);
    let out = env.xp(&["publish", "demo"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).contains("not-built"), "{}", stdout(&out));
    assert!(!env.library.join("demo").exists());
    env.ok(&["publish", "demo", "--force"]);
    assert!(env.library.join("demo/explainer.json").is_file());
}

#[test]
fn import_legacy_html() {
    let env = Env::new();
    let html = env.root.join("old.html");
    std::fs::write(&html, "<!doctype html><title>Old</title>").unwrap();
    env.ok(&["import-legacy", html.to_str().unwrap(), "old-one", "Old one"]);
    let m = json(&std::fs::read_to_string(env.library.join("old-one/explainer.json")).unwrap());
    assert_eq!(m["format"], "xp/legacy-html");
    assert_eq!(m["legacy"]["entry"], "index.html");
    assert!(env.library.join("old-one/index.html").is_file());
    env.ok(&["validate", "old-one"]);
    // An existing library package is not replaced without --force.
    assert!(env.xp(&["import-legacy", html.to_str().unwrap(), "old-one", "Again"]).status.code() == Some(1));
}

#[test]
fn gen_dry_run_prints_command() {
    let env = Env::new();
    let out = env.ok(&["gen", "how TCP works", "--quality", "draft", "--dry-run"]);
    assert!(out.contains("claude -p '/explainer --quality draft how TCP works'"), "{out}");
    assert!(out.contains("--output-format stream-json --verbose"));
    assert!(!out.contains("--bare"));
}

#[test]
fn move_sets_library_folder() {
    let env = Env::new();
    env.ok(&["new", "demo", "Demo"]);
    let out = env.ok(&["move", "demo", "Networking/Protocols"]);
    assert!(out.contains("Networking/Protocols"), "{out}");
    let ix = json(&std::fs::read_to_string(env.library.join(".xp/library.json")).unwrap());
    assert_eq!(ix["version"], 1);
    assert_eq!(ix["items"]["demo"]["folder"], "Networking/Protocols");
    let list = json(&env.ok(&["list", "--json"]));
    assert_eq!(list[0]["folder"], "Networking/Protocols");
    assert!(env.ok(&["list"]).contains("Networking/Protocols"));

    env.ok(&["move", "demo", ""]);
    let list = json(&env.ok(&["list", "--json"]));
    assert_eq!(list[0]["folder"], "");
    assert_eq!(env.xp(&["move", "missing", "X"]).status.code(), Some(1));
    assert_eq!(env.xp(&["move", "demo", "a/../b"]).status.code(), Some(1));
}

#[test]
fn progress_prints_signals_and_logs() {
    let env = Env::new();
    // Before the package exists: prints only.
    let out = env.ok(&["progress", "demo", "Researching"]);
    assert_eq!(out, "slug: demo\nXP-PROGRESS {\"stage\":\"Researching\"}\n");
    assert!(!env.workspace.join("demo").exists());

    env.ok(&["new", "demo", "Demo"]);
    let out = env.ok(&[
        "progress", "demo", "Animating chapters", "--done", "2", "--total", "7", "--message",
        "Chapter 6 failed a check, fixing it",
    ]);
    let line = out.lines().nth(1).unwrap();
    let v = json(line.strip_prefix("XP-PROGRESS ").unwrap());
    assert_eq!(v, serde_json::json!({"stage":"Animating chapters","done":2,"total":7,"message":"Chapter 6 failed a check, fixing it"}));
    let log = std::fs::read_to_string(env.workspace.join("demo/.xp/run.md")).unwrap();
    assert!(log.contains("Animating chapters (2/7) - Chapter 6 failed a check, fixing it"), "{log}");
    assert_eq!(env.xp(&["progress", "demo", "X", "--done", "1"]).status.code(), Some(1));
}

#[test]
fn build_prints_progress_only_when_asked() {
    let env = Env::new();
    env.ok(&["new", "demo", "Demo"]);
    let out = env.xp(&["build", "demo", "--engine", "none"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!stderr(&out).contains("XP-PROGRESS"));
    let out = Command::new(env!("CARGO_BIN_EXE_xp"))
        .args(["build", "demo", "--engine", "none"])
        .current_dir(&env.root)
        .env("XP_WORKSPACE", &env.workspace)
        .env("XP_LIBRARY", &env.library)
        .env("XP_ROOT", &env.root)
        .env("XP_PROGRESS", "1")
        .output()
        .unwrap();
    assert!(out.status.success());
    let err = stderr(&out);
    assert!(err.contains(r#"XP-PROGRESS {"stage":"Making narration","done":1,"total":1}"#), "{err}");
    assert!(!stdout(&out).contains("XP-PROGRESS"));
}

#[test]
fn publish_keeps_library_notes_and_pack_skips_them() {
    let env = Env::new();
    env.ok(&["new", "demo", "Demo"]);
    env.ok(&["publish", "demo", "--force"]);
    let note = |id: &str, text: &str| {
        serde_json::json!({"id": id, "t": 1.0, "cue": null, "chapter": null, "text": text, "created": 1, "resolved": false})
    };
    let notes = serde_json::json!({"version": 1, "notes": [note("n-0000000a", "library note")]});
    std::fs::write(env.library.join("demo/notes.json"), notes.to_string()).unwrap();
    let ws_notes = serde_json::json!({"version": 1, "notes": [note("n-0000000b", "workspace note")]});
    std::fs::write(env.workspace.join("demo/notes.json"), ws_notes.to_string()).unwrap();
    append(&env.workspace.join("demo/scene/ch-intro.js"), "\n// edited\n");
    env.ok(&["publish", "demo", "--force"]);
    assert!(std::fs::read_to_string(env.library.join("demo/scene/ch-intro.js")).unwrap().contains("// edited"));
    let kept = json(&std::fs::read_to_string(env.library.join("demo/notes.json")).unwrap());
    let texts: Vec<_> = kept["notes"].as_array().unwrap().iter().map(|n| n["text"].as_str().unwrap()).collect();
    assert!(texts.contains(&"library note") && texts.contains(&"workspace note"), "{texts:?}");
    env.ok(&["validate", "demo"]);

    let pkg = env.root.join("demo.xpkg");
    env.ok(&["pack", "demo", "-o", pkg.to_str().unwrap()]);
    let zip = zip::ZipArchive::new(std::fs::File::open(&pkg).unwrap()).unwrap();
    assert!(zip.file_names().all(|n| n != "notes.json"));
    assert!(zip.file_names().any(|n| n == "explainer.json"));
}
