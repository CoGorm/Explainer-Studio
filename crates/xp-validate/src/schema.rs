//! Layer 1: `explainer.json` against the JSON Schema generated from the Rust types.

use crate::{Issue, Sink};
use serde_json::Value;
use std::path::Path;
use std::sync::OnceLock;
use xp_core::{Manifest, FORMAT_LEGACY, FORMAT_V1, MANIFEST_FILE};

/// Read and check `dir/explainer.json`. Returns the typed manifest if it parsed.
pub(crate) fn check_dir(dir: &Path, sink: &mut Sink) -> Option<Manifest> {
    let path = dir.join(MANIFEST_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            sink.error(
                Issue::new(1, "missing-manifest", format!("cannot read {MANIFEST_FILE}: {e}"))
                    .file(MANIFEST_FILE)
                    .hint("Every package needs an explainer.json at its top level."),
            );
            return None;
        }
    };
    let raw: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            sink.error(
                Issue::new(
                    1,
                    "json-syntax",
                    format!("{MANIFEST_FILE}:{}:{}: invalid JSON: {e}", e.line(), e.column()),
                )
                .file(MANIFEST_FILE)
                .hint("Fix the JSON syntax (comments and trailing commas are not allowed)."),
            );
            return None;
        }
    };
    check_value(&raw, sink);
    if !sink.errors.is_empty() {
        return None;
    }
    match serde_json::from_value::<Manifest>(raw) {
        Ok(m) => Some(m),
        Err(e) => {
            sink.error(Issue::new(1, "schema", format!("{MANIFEST_FILE}: {e}")).file(MANIFEST_FILE));
            None
        }
    }
}

fn validator() -> Result<&'static jsonschema::Validator, String> {
    static V: OnceLock<Result<jsonschema::Validator, String>> = OnceLock::new();
    V.get_or_init(|| jsonschema::validator_for(&xp_core::manifest_schema()).map_err(|e| e.to_string()))
        .as_ref()
        .map_err(Clone::clone)
}

/// Check a raw manifest value: JSON Schema, then format and runtime values.
pub(crate) fn check_value(raw: &Value, sink: &mut Sink) {
    match validator() {
        Ok(v) => {
            for err in v.iter_errors(raw) {
                let pointer = err.instance_path.to_string();
                let at = if pointer.is_empty() { "top level".to_string() } else { pointer.clone() };
                let mut issue = Issue::new(1, "schema", format!("{MANIFEST_FILE} at {at}: {err}"))
                    .file(MANIFEST_FILE)
                    .hint("Run `xp schema` to see the expected shape.");
                let (ch, cue) = locate(raw, &pointer);
                issue.chapter = ch;
                issue.cue = cue;
                sink.error(issue);
            }
        }
        Err(e) => sink.error(Issue::new(1, "schema", format!("internal: schema does not compile: {e}"))),
    }
    if !sink.errors.is_empty() {
        return;
    }
    let format = raw.get("format").and_then(Value::as_str).unwrap_or_default();
    if format != FORMAT_V1 && format != FORMAT_LEGACY {
        sink.error(
            Issue::new(1, "format", format!("unknown format \"{format}\""))
                .file(MANIFEST_FILE)
                .hint(format!("Use \"{FORMAT_V1}\" (or \"{FORMAT_LEGACY}\" for wrapped HTML).")),
        );
    }
    if let Some(rt) = raw.get("runtime") {
        if rt.as_str() != Some("1") {
            sink.error(
                Issue::new(1, "runtime", format!("unsupported runtime {rt}"))
                    .file(MANIFEST_FILE)
                    .hint("Only runtime \"1\" exists."),
            );
        }
    }
    if format == FORMAT_LEGACY && raw.get("legacy").is_none_or(Value::is_null) {
        sink.error(
            Issue::new(1, "legacy", "legacy packages need \"legacy\": {\"entry\": \"index.html\"}")
                .file(MANIFEST_FILE),
        );
    }
}

/// Map a JSON pointer like `/chapters/1/cues/0/text` to the chapter and cue ids it points into.
fn locate(raw: &Value, pointer: &str) -> (Option<String>, Option<String>) {
    let parts: Vec<&str> = pointer.split('/').skip(1).collect();
    let id_of = |v: Option<&Value>| v.and_then(|v| v.get("id")).and_then(Value::as_str).map(String::from);
    if parts.first() != Some(&"chapters") {
        return (None, None);
    }
    let ch = parts.get(1).and_then(|i| i.parse::<usize>().ok()).and_then(|i| raw["chapters"].get(i));
    let cue = match (parts.get(2), parts.get(3).and_then(|i| i.parse::<usize>().ok())) {
        (Some(&"cues"), Some(i)) => ch.and_then(|c| c["cues"].get(i)),
        _ => None,
    };
    (id_of(ch), id_of(cue))
}

#[cfg(test)]
mod tests {
    use crate::testutil::*;
    use crate::{validate_dir, ValidateOptions};

    fn codes(d: &std::path::Path) -> Vec<(u8, String)> {
        validate_dir(d, &ValidateOptions::default())
            .errors
            .into_iter()
            .map(|e| (e.layer, e.code))
            .collect()
    }

    #[test]
    fn invalid_json() {
        let (_t, d) = pkg_dir();
        write(&d, "explainer.json", "{ \"format\": \"xp/1\", }");
        let r = validate_dir(&d, &ValidateOptions::default());
        assert_eq!(r.errors[0].code, "json-syntax");
        assert!(r.errors[0].message.contains(":1:"), "{}", r.errors[0].message);
    }

    #[test]
    fn missing_manifest() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(codes(t.path()), vec![(1, "missing-manifest".to_string())]);
    }

    #[test]
    fn schema_errors_locate_chapter_and_cue() {
        let (_t, d) = pkg_dir();
        edit_manifest(&d, |v| {
            v["chapters"][1]["cues"][0]["text"] = serde_json::json!(5);
            v["chapters"][0]["colour"] = serde_json::json!("red");
            v.as_object_mut().unwrap().remove("title");
        });
        let r = validate_dir(&d, &ValidateOptions::default());
        assert_eq!(r.errors.len(), 3, "{:#?}", r.errors);
        assert!(r.errors.iter().all(|e| e.layer == 1 && e.code == "schema"));
        let text_err = r.errors.iter().find(|e| e.message.contains("/chapters/1/cues/0/text")).unwrap();
        assert_eq!(text_err.chapter.as_deref(), Some("b"));
        assert_eq!(text_err.cue.as_deref(), Some("b-1"));
    }

    #[test]
    fn format_and_runtime() {
        let (_t, d) = pkg_dir();
        edit_manifest(&d, |v| {
            v["format"] = "xp/9".into();
            v["runtime"] = "2".into();
        });
        assert_eq!(codes(&d), vec![(1, "format".into()), (1, "runtime".into())]);
        edit_manifest(&d, |v| v["format"] = "xp/legacy-html".into());
        let c = codes(&d);
        assert!(c.contains(&(1, "legacy".into())), "{c:?}");
    }
}
