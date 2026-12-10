//! xp-validate: layers 1-3 (schema, semantics, static safety).
//!
//! PUBLIC API CONTRACT (the CLI depends on exactly these items; keep the signatures).

use serde::Serialize;
use std::path::{Path, PathBuf};
use xp_core::{Manifest, Package};

pub mod js;
mod safety;
mod schema;
mod semantics;

#[derive(Debug, Clone, Default)]
pub struct ValidateOptions {
    pub chapter: Option<String>,
    pub shared_lexicon: Option<PathBuf>,
    /// Require built audio + fresh timeline (true for publish).
    pub require_build: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Issue {
    pub layer: u8,
    pub code: String,
    pub chapter: Option<String>,
    pub cue: Option<String>,
    pub file: Option<String>,
    pub message: String,
    pub hint: String,
}

impl Issue {
    /// A new issue with no chapter, cue, file or hint.
    pub fn new(layer: u8, code: &str, message: impl Into<String>) -> Self {
        Issue {
            layer,
            code: code.to_string(),
            chapter: None,
            cue: None,
            file: None,
            message: message.into(),
            hint: String::new(),
        }
    }

    pub fn chapter(mut self, id: impl Into<String>) -> Self {
        self.chapter = Some(id.into());
        self
    }

    pub fn cue(mut self, id: impl Into<String>) -> Self {
        self.cue = Some(id.into());
        self
    }

    pub fn file(mut self, path: impl Into<String>) -> Self {
        self.file = Some(path.into());
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub ok: bool,
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
}

/// Collects issues while the layers run.
#[derive(Debug, Default)]
pub(crate) struct Sink {
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
}

impl Sink {
    pub fn error(&mut self, issue: Issue) {
        self.errors.push(issue);
    }

    pub fn warn(&mut self, issue: Issue) {
        self.warnings.push(issue);
    }

    fn into_report(self) -> Report {
        Report { ok: self.errors.is_empty(), errors: self.errors, warnings: self.warnings }
    }
}

/// Validate a loaded package. Layer 1 checks the manifest as loaded (format and runtime
/// values, and the schema of its serialized form); use [`validate_dir`] to check raw JSON.
pub fn validate(pkg: &Package, opts: &ValidateOptions) -> Report {
    let mut sink = Sink::default();
    match serde_json::to_value(&pkg.manifest) {
        Ok(raw) => schema::check_value(&raw, &mut sink),
        Err(e) => sink.error(Issue::new(1, "schema", format!("manifest does not serialize: {e}"))),
    }
    if sink.errors.is_empty() {
        run_layers_2_3(&pkg.dir, &pkg.manifest, opts, &mut sink);
    }
    sink.into_report()
}

/// Validate a package directory whose explainer.json may not even parse (layer 1 needs raw JSON).
pub fn validate_dir(dir: &Path, opts: &ValidateOptions) -> Report {
    let mut sink = Sink::default();
    if let Some(manifest) = schema::check_dir(dir, &mut sink) {
        if sink.errors.is_empty() {
            run_layers_2_3(dir, &manifest, opts, &mut sink);
        }
    }
    sink.into_report()
}

/// Layer 1 only, on a raw `explainer.json` value (used by the GUI's script editor before it
/// writes the file). `ok` is false if the value does not match the schema or does not parse
/// into a manifest.
pub fn validate_manifest_value(raw: &serde_json::Value) -> Report {
    let mut sink = Sink::default();
    schema::check_value(raw, &mut sink);
    if sink.errors.is_empty() {
        if let Err(e) = serde_json::from_value::<Manifest>(raw.clone()) {
            sink.error(Issue::new(1, "schema", format!("{}: {e}", xp_core::MANIFEST_FILE)).file(xp_core::MANIFEST_FILE));
        }
    }
    sink.into_report()
}

fn run_layers_2_3(dir: &Path, m: &Manifest, opts: &ValidateOptions, sink: &mut Sink) {
    semantics::check(dir, m, opts, sink);
    if sink.errors.is_empty() {
        safety::check(dir, m, opts, sink);
    }
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::path::Path;

    /// Write a minimal valid two-chapter xp/1 package into `dir`.
    pub fn write_pkg(dir: &Path) {
        let m = serde_json::json!({
            "format": "xp/1", "runtime": "1", "slug": dir.file_name().unwrap().to_str().unwrap(),
            "title": "Demo",
            "chapters": [
                { "id": "a", "title": "A", "goal": "Get A.",
                  "cues": [ { "id": "a-1", "text": "Hello there." }, { "id": "a-2", "text": "More." } ] },
                { "id": "b", "title": "B", "goal": "Get B.",
                  "cues": [ { "id": "b-1", "text": "Bye." } ] }
            ]
        });
        write(dir, "explainer.json", &serde_json::to_string_pretty(&m).unwrap());
        write(
            dir,
            "scene/index.js",
            "import { defineScene } from \"xp:runtime/v1\";\nimport a from \"./ch-a.js\";\nimport b from \"./ch-b.js\";\nexport default defineScene({ chapters: [a, b] });\n",
        );
        write(
            dir,
            "scene/ch-a.js",
            "import { defineChapter } from \"xp:runtime/v1\";\nexport default defineChapter({ id: \"a\", render(t, ctx) { ctx.between(\"a-1\", \"a-2\"); } });\n",
        );
        write(
            dir,
            "scene/ch-b.js",
            "import { defineChapter } from \"xp:runtime/v1\";\nexport default defineChapter({ id: \"b\", render(t, ctx) { ctx.progress(\"b-1\"); } });\n",
        );
    }

    pub fn write(dir: &Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// Edit explainer.json as JSON.
    pub fn edit_manifest(dir: &Path, f: impl FnOnce(&mut serde_json::Value)) {
        let p = dir.join("explainer.json");
        let mut v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        f(&mut v);
        std::fs::write(p, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    }

    pub fn pkg_dir() -> (tempfile::TempDir, std::path::PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("demo");
        std::fs::create_dir_all(&d).unwrap();
        write_pkg(&d);
        (t, d)
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;

    #[test]
    fn valid_package_is_ok() {
        let (_t, d) = pkg_dir();
        let r = validate_dir(&d, &ValidateOptions::default());
        assert!(r.ok, "{:#?}", r.errors);
        assert!(r.warnings.is_empty(), "{:#?}", r.warnings);
        let pkg = Package::load(&d).unwrap();
        assert!(validate(&pkg, &ValidateOptions::default()).ok);
    }

    #[test]
    fn stops_at_first_failing_layer() {
        let (_t, d) = pkg_dir();
        // Layer 2 error (missing chapter file) and a layer 3 error: only layer 2 is reported.
        std::fs::remove_file(d.join("scene/ch-b.js")).unwrap();
        write(&d, "scene/ch-a.js", "fetch('x');");
        let r = validate_dir(&d, &ValidateOptions::default());
        assert!(!r.ok);
        assert!(r.errors.iter().all(|e| e.layer == 2), "{:#?}", r.errors);
    }

    #[test]
    fn notes_json_is_ignored() {
        let (_t, d) = pkg_dir();
        write(&d, "notes.json", r#"{"version":1,"notes":[{"id":"n-1","t":1,"text":"x","created":0,"resolved":false}]}"#);
        let r = validate_dir(&d, &ValidateOptions::default());
        assert!(r.ok && r.warnings.is_empty(), "{r:#?}");
    }

    #[test]
    fn manifest_value_layer_1() {
        let ok = serde_json::json!({"format":"xp/1","slug":"s","title":"T"});
        assert!(validate_manifest_value(&ok).ok);
        let bad = serde_json::json!({"format":"xp/1","slug":"s"});
        let r = validate_manifest_value(&bad);
        assert!(!r.ok && r.errors.iter().all(|e| e.layer == 1));
        let bad = serde_json::json!({"format":"xp/9","slug":"s","title":"T"});
        assert_eq!(validate_manifest_value(&bad).errors[0].code, "format");
    }

    #[test]
    fn validate_checks_format_of_loaded_manifest() {
        let (_t, d) = pkg_dir();
        let mut pkg = Package::load(&d).unwrap();
        pkg.manifest.format = "xp/2".into();
        let r = validate(&pkg, &ValidateOptions::default());
        assert_eq!(r.errors[0].code, "format");
    }
}
