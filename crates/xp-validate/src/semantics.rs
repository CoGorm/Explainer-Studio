//! Layer 2: semantics (ids, structure, files, lexicon, build freshness).

use crate::{Issue, Sink, ValidateOptions};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use xp_core::{is_valid_id, CheckpointKind, Lexicon, Manifest, Package, FORMAT_V1, LEXICON_FILE, MANIFEST_FILE};

/// Captions longer than this are hard to read in one go.
const MAX_CAPTION: usize = 160;

pub(crate) fn check(dir: &Path, m: &Manifest, opts: &ValidateOptions, sink: &mut Sink) {
    check_slug(dir, m, sink);
    if m.is_legacy() {
        check_legacy(dir, m, sink);
        return;
    }
    if let Some(only) = &opts.chapter {
        if !m.chapters.iter().any(|c| &c.id == only) {
            sink.error(
                Issue::new(2, "unknown-chapter", format!("no chapter \"{only}\" in {MANIFEST_FILE}"))
                    .chapter(only.clone()),
            );
            return;
        }
    }
    check_structure(dir, m, opts, sink);
    check_lexicon(dir, m, opts, sink);
    if opts.require_build {
        check_build(dir, m, opts, sink);
    }
}

/// Does `opts.chapter` select this chapter?
fn selected(opts: &ValidateOptions, chapter: &str) -> bool {
    opts.chapter.as_deref().is_none_or(|c| c == chapter)
}

fn check_slug(dir: &Path, m: &Manifest, sink: &mut Sink) {
    if !is_valid_id(&m.slug) {
        sink.error(
            Issue::new(2, "slug", format!("slug \"{}\" is not valid", m.slug))
                .file(MANIFEST_FILE)
                .hint("Use lowercase letters, digits and inner dashes, e.g. \"tcp-congestion\"."),
        );
        return;
    }
    let folder = dir
        .canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    if let Some(folder) = folder {
        if folder != m.slug {
            sink.warn(
                Issue::new(2, "slug-folder", format!("slug \"{}\" differs from folder name \"{folder}\"", m.slug))
                    .file(MANIFEST_FILE)
                    .hint("Rename the folder or the slug so they match."),
            );
        }
    }
}

fn check_legacy(dir: &Path, m: &Manifest, sink: &mut Sink) {
    let Some(legacy) = &m.legacy else {
        sink.error(Issue::new(2, "legacy", "legacy package without \"legacy.entry\"").file(MANIFEST_FILE));
        return;
    };
    if !is_safe_relative(&legacy.entry) {
        sink.error(
            Issue::new(2, "legacy-entry", format!("legacy.entry \"{}\" must be a relative path inside the package", legacy.entry))
                .file(MANIFEST_FILE),
        );
    } else if !dir.join(&legacy.entry).is_file() {
        sink.error(
            Issue::new(2, "missing-file", format!("legacy entry file \"{}\" does not exist", legacy.entry))
                .file(legacy.entry.clone()),
        );
    }
}

/// Relative path without `..`, absolute or empty parts.
fn is_safe_relative(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('/')
        && !p.contains('\\')
        && p.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
}

fn check_structure(dir: &Path, m: &Manifest, opts: &ValidateOptions, sink: &mut Sink) {
    if m.format == FORMAT_V1 && m.chapters.is_empty() {
        sink.error(Issue::new(2, "no-chapters", "the package has no chapters").file(MANIFEST_FILE));
    }
    let pace = m.voice.pace;
    if !(0.5..=2.0).contains(&pace) {
        sink.error(
            Issue::new(2, "pace", format!("voice.pace {pace} is outside 0.5..2.0"))
                .file(MANIFEST_FILE)
                .hint("1.0 is normal speed."),
        );
    }
    if !dir.join("scene/index.js").is_file() {
        sink.error(
            Issue::new(2, "missing-file", "scene/index.js does not exist")
                .file("scene/index.js")
                .hint("scene/index.js composes the chapters with defineScene."),
        );
    }

    let mut chapter_ids = HashSet::new();
    let mut cue_ids: HashMap<&str, &str> = HashMap::new();
    for ch in &m.chapters {
        if !is_valid_id(&ch.id) {
            sink.error(
                Issue::new(2, "invalid-id", format!("chapter id \"{}\" is not valid", ch.id))
                    .chapter(ch.id.clone())
                    .file(MANIFEST_FILE)
                    .hint("Ids use [a-z0-9-]+ and do not start or end with '-'."),
            );
        }
        if !chapter_ids.insert(ch.id.as_str()) {
            sink.error(
                Issue::new(2, "duplicate-id", format!("chapter id \"{}\" is used more than once", ch.id))
                    .chapter(ch.id.clone())
                    .file(MANIFEST_FILE),
            );
        }
        for cue in &ch.cues {
            if !is_valid_id(&cue.id) {
                sink.error(
                    Issue::new(2, "invalid-id", format!("cue id \"{}\" is not valid", cue.id))
                        .chapter(ch.id.clone())
                        .cue(cue.id.clone())
                        .file(MANIFEST_FILE)
                        .hint("Ids use [a-z0-9-]+ and do not start or end with '-'."),
                );
            }
            if let Some(prev) = cue_ids.insert(&cue.id, &ch.id) {
                sink.error(
                    Issue::new(2, "duplicate-id", format!("cue id \"{}\" is used more than once (also in chapter \"{prev}\")", cue.id))
                        .chapter(ch.id.clone())
                        .cue(cue.id.clone())
                        .file(MANIFEST_FILE)
                        .hint("Cue ids must be unique across the whole package."),
                );
            }
        }
        if selected(opts, &ch.id) {
            check_chapter(dir, ch, sink);
        }
    }

    // Chapter modules with no matching chapter are probably leftovers.
    if opts.chapter.is_none() {
        if let Ok(rd) = std::fs::read_dir(dir.join("scene")) {
            let mut orphans: Vec<String> = rd
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| {
                    n.strip_prefix("ch-")
                        .and_then(|r| r.strip_suffix(".js"))
                        .is_some_and(|id| !chapter_ids.contains(id))
                })
                .collect();
            orphans.sort();
            for n in orphans {
                sink.warn(
                    Issue::new(2, "orphan-file", format!("scene/{n} does not belong to any chapter"))
                        .file(format!("scene/{n}"))
                        .hint("Delete it or add the chapter to explainer.json."),
                );
            }
        }
    }
}

fn check_chapter(dir: &Path, ch: &xp_core::Chapter, sink: &mut Sink) {
    let file = format!("scene/ch-{}.js", ch.id);
    if !dir.join(&file).is_file() {
        sink.error(
            Issue::new(2, "missing-file", format!("{file} does not exist"))
                .chapter(ch.id.clone())
                .file(file.clone())
                .hint("Each chapter needs its own module scene/ch-<id>.js."),
        );
    }
    if ch.cues.is_empty() {
        sink.error(
            Issue::new(2, "empty-chapter", format!("chapter \"{}\" has no cues", ch.id))
                .chapter(ch.id.clone())
                .file(MANIFEST_FILE),
        );
    }
    if ch.goal.trim().is_empty() {
        sink.warn(
            Issue::new(2, "missing-goal", format!("chapter \"{}\" has no goal", ch.id))
                .chapter(ch.id.clone())
                .file(MANIFEST_FILE)
                .hint("Say what the viewer should understand after this chapter."),
        );
    }
    check_checkpoint(dir, ch, &file, sink);
    for cue in &ch.cues {
        let issue = |code: &str, msg: String| {
            Issue::new(2, code, msg).chapter(ch.id.clone()).cue(cue.id.clone()).file(MANIFEST_FILE)
        };
        if cue.text.trim().is_empty() {
            sink.error(issue("empty-text", format!("cue \"{}\" has empty text", cue.id)));
        }
        let len = cue.text.chars().count();
        if len > MAX_CAPTION {
            sink.warn(
                issue("caption-length", format!("cue \"{}\" caption is {len} characters (over {MAX_CAPTION})", cue.id))
                    .hint("Split the cue into two shorter ones."),
            );
        }
        for (name, val) in [("gapAfter", cue.gap_after), ("minDur", cue.min_dur)] {
            if let Some(v) = val {
                if !v.is_finite() || v < 0.0 {
                    sink.error(
                        issue("timing", format!("cue \"{}\" {name} is {v}; it must be >= 0", cue.id))
                            .hint("Times are in seconds."),
                    );
                }
            }
        }
    }
}

/// Most choices a quiz checkpoint may have.
const MAX_CHOICES: usize = 5;

/// The optional end-of-chapter checkpoint, and the chapter module's `tryIt` for a "try" one.
fn check_checkpoint(dir: &Path, ch: &xp_core::Chapter, file: &str, sink: &mut Sink) {
    let issue = |code: &str, msg: String| Issue::new(2, code, msg).chapter(ch.id.clone()).file(MANIFEST_FILE);
    let id = &ch.id;
    // Does the chapter module mention `tryIt` (outside comments and strings)?
    let has_try_it = std::fs::read_to_string(dir.join(file)).ok().and_then(|src| crate::js::tokenize(&src).ok()).map(|toks| {
        toks.iter().any(|t| matches!(&t.tok, crate::js::Tok::Ident(n) if n == "tryIt"))
    });
    let Some(cp) = &ch.checkpoint else {
        if has_try_it == Some(true) {
            sink.warn(
                Issue::new(2, "checkpoint-unused", format!("{file} defines tryIt but chapter \"{id}\" has no \"try\" checkpoint"))
                    .chapter(id.clone())
                    .file(file.to_string())
                    .hint("Add a checkpoint with kind \"try\" to the chapter, or remove tryIt."),
            );
        }
        return;
    };
    if cp.prompt.trim().is_empty() {
        sink.error(issue("checkpoint", format!("chapter \"{id}\" checkpoint has an empty prompt")));
    }
    match cp.kind {
        CheckpointKind::Quiz => {
            let n = cp.choices.len();
            if !(2..=MAX_CHOICES).contains(&n) {
                sink.error(
                    issue("checkpoint", format!("chapter \"{id}\" quiz checkpoint has {n} choices"))
                        .hint(format!("Give 2 to {MAX_CHOICES} choices.")),
                );
            }
            if cp.choices.iter().any(|c| c.trim().is_empty()) {
                sink.error(issue("checkpoint", format!("chapter \"{id}\" quiz checkpoint has an empty choice")));
            }
            let mut seen = HashSet::new();
            if cp.choices.iter().any(|c| !seen.insert(c.trim())) {
                sink.error(issue("checkpoint", format!("chapter \"{id}\" quiz checkpoint repeats a choice")));
            }
            match cp.answer {
                None => sink.error(
                    issue("checkpoint", format!("chapter \"{id}\" quiz checkpoint has no answer"))
                        .hint("Set \"answer\" to the index of the correct choice, from 0."),
                ),
                Some(a) if a >= n => sink.error(issue(
                    "checkpoint",
                    format!("chapter \"{id}\" quiz checkpoint answer {a} is out of range (choices 0..{})", n.saturating_sub(1)),
                )),
                Some(_) => {}
            }
            if cp.hint.is_some() {
                sink.warn(issue("checkpoint", format!("chapter \"{id}\" quiz checkpoint has a hint; only \"try\" shows hints")));
            }
            if cp.explain.as_deref().is_none_or(|e| e.trim().is_empty()) {
                sink.warn(
                    issue("checkpoint-explain", format!("chapter \"{id}\" quiz checkpoint has no explain"))
                        .hint("Say in one sentence why the answer is right; the viewer sees it after answering."),
                );
            }
        }
        CheckpointKind::Try => {
            if !cp.choices.is_empty() || cp.answer.is_some() {
                sink.error(
                    issue("checkpoint", format!("chapter \"{id}\" try checkpoint has choices or an answer"))
                        .hint("Only \"quiz\" checkpoints have choices and an answer."),
                );
            }
            if has_try_it == Some(false) {
                sink.error(
                    Issue::new(2, "checkpoint-try", format!("chapter \"{id}\" has a \"try\" checkpoint but {file} defines no tryIt"))
                        .chapter(id.clone())
                        .file(file.to_string())
                        .hint("Add tryIt: { render(t, ctx, input), done(input, ctx) } to defineChapter (see scene runtime API)."),
                );
            }
        }
    }
}

fn check_lexicon(dir: &Path, m: &Manifest, opts: &ValidateOptions, sink: &mut Sink) {
    let own_path = dir.join(LEXICON_FILE);
    let own: BTreeMap<String, String> = if own_path.is_file() {
        match std::fs::read_to_string(&own_path)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
        {
            Ok(map) => map,
            Err(e) => {
                sink.error(
                    Issue::new(2, "lexicon", format!("{LEXICON_FILE}: {e}"))
                        .file(LEXICON_FILE)
                        .hint("lexicon.json is an object of strings, e.g. {\"MCP\": \"M C P\"}."),
                );
                return;
            }
        }
    } else {
        BTreeMap::new()
    };
    let shared = match &opts.shared_lexicon {
        Some(p) => Lexicon::load(&[p.as_path()]).unwrap_or_default(),
        None => Lexicon::default(),
    };
    let keys: Vec<&str> = own.keys().map(String::as_str).chain(shared.keys()).collect();

    // Unused entries are a package-wide concern; skip them when checking one chapter.
    if opts.chapter.is_none() {
        for key in own.keys() {
            if !m.cues().any(|(_, c)| Lexicon::contains_word(c.speech_text(), key)) {
                sink.warn(
                    Issue::new(2, "unused-lexicon", format!("lexicon entry \"{key}\" is not used by any cue"))
                        .file(LEXICON_FILE)
                        .hint("Remove it, or check the spelling."),
                );
            }
        }
    }

    let mut reported = HashSet::new();
    for (ch, cue) in m.cues().filter(|(ch, _)| selected(opts, &ch.id)) {
        for word in caps_words(cue.speech_text()) {
            let covered = keys.iter().any(|k| *k == word || Lexicon::contains_word(k, word));
            if !covered && reported.insert(word.to_string()) {
                sink.warn(
                    Issue::new(2, "pronunciation", format!("\"{word}\" in cue \"{}\" may be read as a word", cue.id))
                        .chapter(ch.id.clone())
                        .cue(cue.id.clone())
                        .file(MANIFEST_FILE)
                        .hint(format!(
                            "Add \"{word}\" to lexicon.json (e.g. spelled out with spaces) or set the cue's \"say\"."
                        )),
                );
            }
        }
    }
}

/// Words (alphanumeric runs) whose letters are all ASCII uppercase, with at least two letters.
fn caps_words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| {
        let letters = w.chars().filter(|c| c.is_alphabetic()).count();
        letters >= 2 && w.chars().all(|c| !c.is_alphabetic() || c.is_ascii_uppercase())
    })
}

fn check_build(dir: &Path, m: &Manifest, opts: &ValidateOptions, sink: &mut Sink) {
    let pkg = Package { dir: dir.to_path_buf(), manifest: m.clone() };
    let tl = match pkg.timeline() {
        Ok(Some(tl)) => tl,
        Ok(None) => {
            sink.error(
                Issue::new(2, "not-built", "timeline.json is missing")
                    .file("timeline.json")
                    .hint(format!("Run `xp build {}`.", m.slug)),
            );
            return;
        }
        Err(e) => {
            sink.error(Issue::new(2, "timeline", format!("{e:#}")).file("timeline.json"));
            return;
        }
    };
    match pkg.timeline_fresh(opts.shared_lexicon.as_deref()) {
        Ok(true) => {}
        Ok(false) => sink.error(
            Issue::new(2, "stale-timeline", "timeline.json is out of date with the cue text or voice")
                .file("timeline.json")
                .hint(format!("Run `xp build {}` again.", m.slug)),
        ),
        Err(e) => sink.error(Issue::new(2, "timeline", format!("{e:#}")).file("timeline.json")),
    }
    let Some(narration) = &tl.narration else { return };
    let mut missing = |rel: &str, chapter: Option<&str>, cue: Option<&str>| {
        if !is_safe_relative(rel) || !dir.join(rel).is_file() {
            let mut i = Issue::new(2, "missing-audio", format!("audio file \"{rel}\" is missing"))
                .file(rel.to_string())
                .hint(format!("Run `xp build {}` again.", m.slug));
            i.chapter = chapter.map(String::from);
            i.cue = cue.map(String::from);
            sink.error(i);
        }
    };
    missing(narration, None, None);
    for c in &tl.cues {
        if selected(opts, &c.chapter) {
            match &c.audio {
                Some(a) => missing(a, Some(&c.chapter), Some(&c.id)),
                None => missing(&format!("audio/cue-{}.opus", c.id), Some(&c.chapter), Some(&c.id)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::testutil::*;
    use crate::{validate_dir, Report, ValidateOptions};
    use serde_json::json;

    fn run(d: &std::path::Path) -> Report {
        validate_dir(d, &ValidateOptions::default())
    }

    fn has(issues: &[crate::Issue], code: &str) -> bool {
        issues.iter().any(|i| i.code == code)
    }

    #[test]
    fn ids_must_be_valid_and_unique() {
        let (_t, d) = pkg_dir();
        edit_manifest(&d, |v| {
            v["chapters"][1]["cues"][0]["id"] = "a-1".into();
            v["chapters"][0]["cues"][1]["id"] = "Bad_Id".into();
        });
        let r = run(&d);
        assert!(r.errors.iter().any(|e| e.code == "duplicate-id" && e.chapter.as_deref() == Some("b")));
        assert!(r.errors.iter().any(|e| e.code == "invalid-id" && e.cue.as_deref() == Some("Bad_Id")));
        assert!(r.errors.iter().all(|e| e.layer == 2));
    }

    #[test]
    fn chapter_structure() {
        let (_t, d) = pkg_dir();
        edit_manifest(&d, |v| {
            v["chapters"][1]["cues"] = json!([]);
            v["chapters"][0]["goal"] = "".into();
            v["chapters"][0]["cues"][0]["text"] = "x".repeat(161).into();
            v["chapters"][0]["cues"][1]["gapAfter"] = json!(-1);
            v["voice"] = json!({"pace": 3.0});
        });
        let r = run(&d);
        for code in ["empty-chapter", "timing", "pace"] {
            assert!(has(&r.errors, code), "{code}: {:#?}", r.errors);
        }
        assert!(has(&r.warnings, "missing-goal"));
        assert!(has(&r.warnings, "caption-length"));
    }

    #[test]
    fn checkpoints() {
        let (_t, d) = pkg_dir();
        edit_manifest(&d, |v| {
            v["chapters"][0]["checkpoint"] = json!({
                "kind": "quiz", "prompt": "Which?", "choices": ["x", "y"], "answer": 1, "explain": "Because y."
            });
        });
        let r = run(&d);
        assert!(r.errors.is_empty() && r.warnings.is_empty(), "{:#?}", r);

        edit_manifest(&d, |v| {
            v["chapters"][0]["checkpoint"] = json!({ "kind": "quiz", "prompt": " ", "choices": ["x", "x", ""], "answer": 3 });
            v["chapters"][1]["checkpoint"] = json!({ "kind": "try", "prompt": "Drag it.", "answer": 0 });
        });
        let r = run(&d);
        let msgs: Vec<_> = r.errors.iter().filter(|e| e.code == "checkpoint").map(|e| e.message.as_str()).collect();
        for want in ["empty prompt", "empty choice", "repeats a choice", "out of range", "choices or an answer"] {
            assert!(msgs.iter().any(|m| m.contains(want)), "{want}: {msgs:#?}");
        }
        assert!(r.errors.iter().any(|e| e.code == "checkpoint-try" && e.file.as_deref() == Some("scene/ch-b.js")));
        assert!(has(&r.warnings, "checkpoint-explain"));

        // A tryIt in the module satisfies "try"; one in a comment does not.
        edit_manifest(&d, |v| {
            v["chapters"][0]["checkpoint"] = json!({ "kind": "quiz", "prompt": "Q?", "choices": ["x"] });
            v["chapters"][1]["checkpoint"] = json!({ "kind": "try", "prompt": "Drag it.", "hint": "Grab the dot." });
        });
        write(&d, "scene/ch-b.js", "import { defineChapter } from \"xp:runtime/v1\";\n// tryIt\nexport default defineChapter({ id: \"b\", render(t, ctx) {} });\n");
        let r = run(&d);
        assert!(r.errors.iter().any(|e| e.code == "checkpoint" && e.message.contains("1 choices")));
        assert!(r.errors.iter().any(|e| e.code == "checkpoint" && e.message.contains("no answer")));
        assert!(has(&r.errors, "checkpoint-try"));
        write(&d, "scene/ch-b.js", "import { defineChapter } from \"xp:runtime/v1\";\nexport default defineChapter({ id: \"b\", render(t, ctx) {}, tryIt: { render(t, ctx, input) {}, done(input) { return input.clicks > 0; } } });\n");
        let r = run(&d);
        assert!(!has(&r.errors, "checkpoint-try"), "{:#?}", r.errors);

        // tryIt without a try checkpoint is a warning.
        edit_manifest(&d, |v| { v["chapters"][1].as_object_mut().unwrap().remove("checkpoint"); });
        let r = run(&d);
        assert!(has(&r.warnings, "checkpoint-unused"));
    }

    #[test]
    fn checkpoint_schema() {
        let (_t, d) = pkg_dir();
        edit_manifest(&d, |v| { v["chapters"][0]["checkpoint"] = json!({ "kind": "poll", "prompt": "Q?" }); });
        let r = run(&d);
        assert!(r.errors.iter().any(|e| e.layer == 1), "{:#?}", r.errors);
    }

    #[test]
    fn scene_files() {
        let (_t, d) = pkg_dir();
        std::fs::remove_file(d.join("scene/index.js")).unwrap();
        std::fs::remove_file(d.join("scene/ch-b.js")).unwrap();
        write(&d, "scene/ch-old.js", "");
        let r = run(&d);
        let files: Vec<_> = r.errors.iter().filter_map(|e| e.file.as_deref()).collect();
        assert_eq!(files, vec!["scene/index.js", "scene/ch-b.js"]);
        assert!(has(&r.warnings, "orphan-file"));
    }

    #[test]
    fn slug_and_folder() {
        let (_t, d) = pkg_dir();
        edit_manifest(&d, |v| v["slug"] = "other".into());
        let r = run(&d);
        assert!(r.ok);
        assert!(has(&r.warnings, "slug-folder"));
        edit_manifest(&d, |v| v["slug"] = "Not Valid".into());
        assert!(has(&run(&d).errors, "slug"));
    }

    #[test]
    fn legacy_entry() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("old");
        write(
            &d,
            "explainer.json",
            r#"{"format":"xp/legacy-html","slug":"old","title":"Old","legacy":{"entry":"index.html"}}"#,
        );
        assert!(has(&run(&d).errors, "missing-file"));
        write(&d, "index.html", "<html></html>");
        let r = run(&d);
        assert!(r.ok && r.warnings.is_empty(), "{r:#?}");
    }

    #[test]
    fn lexicon_and_pronunciation() {
        let (_t, d) = pkg_dir();
        edit_manifest(&d, |v| {
            v["chapters"][0]["cues"][0]["text"] = "MCP and HTTP and A or GPT4 and JSON.".into();
            v["chapters"][0]["cues"][1]["text"] = "SSE is spelled out.".into();
            v["chapters"][0]["cues"][1]["say"] = "S S E is spelled out.".into();
        });
        write(&d, "lexicon.json", r#"{"MCP": "M C P", "UNUSED": "x"}"#);
        let r = run(&d);
        assert!(r.ok);
        let words: Vec<_> = r
            .warnings
            .iter()
            .filter(|w| w.code == "pronunciation")
            .map(|w| w.message.split('"').nth(1).unwrap().to_string())
            .collect();
        assert_eq!(words, vec!["HTTP", "GPT4", "JSON"]);
        assert!(r.warnings.iter().any(|w| w.code == "unused-lexicon" && w.message.contains("UNUSED")));

        // A shared lexicon also covers words.
        let shared = d.parent().unwrap().join("shared.json");
        std::fs::write(&shared, r#"{"HTTP": "H T T P", "JSON": "jason", "GPT4": "G P T 4"}"#).unwrap();
        let opts = ValidateOptions { shared_lexicon: Some(shared), ..Default::default() };
        let r = validate_dir(&d, &opts);
        assert!(!has(&r.warnings, "pronunciation"), "{:#?}", r.warnings);

        write(&d, "lexicon.json", "[1]");
        assert!(has(&run(&d).errors, "lexicon"));
    }

    #[test]
    fn chapter_filter() {
        let (_t, d) = pkg_dir();
        edit_manifest(&d, |v| v["chapters"][1]["cues"] = json!([]));
        let only_a = ValidateOptions { chapter: Some("a".into()), ..Default::default() };
        assert!(validate_dir(&d, &only_a).ok);
        let only_b = ValidateOptions { chapter: Some("b".into()), ..Default::default() };
        assert!(has(&validate_dir(&d, &only_b).errors, "empty-chapter"));
        let only_x = ValidateOptions { chapter: Some("x".into()), ..Default::default() };
        assert!(has(&validate_dir(&d, &only_x).errors, "unknown-chapter"));
    }

    #[test]
    fn require_build() {
        let (_t, d) = pkg_dir();
        let opts = ValidateOptions { require_build: true, ..Default::default() };
        assert!(has(&validate_dir(&d, &opts).errors, "not-built"));

        let pkg = xp_core::Package::load(&d).unwrap();
        let m = &pkg.manifest;
        let hash = xp_core::narration_hash(m, &m.voice, &xp_core::Lexicon::default());
        let tl = xp_core::build_timeline(
            m,
            &hash,
            Some("audio/narration.opus".into()),
            |_| 1.0,
            |id| Some(format!("audio/cue-{id}.opus")),
        );
        write(&d, "timeline.json", &serde_json::to_string(&tl).unwrap());
        let r = validate_dir(&d, &opts);
        assert_eq!(r.errors.iter().filter(|e| e.code == "missing-audio").count(), 4);
        assert!(!has(&r.errors, "stale-timeline"));
        for f in ["narration", "cue-a-1", "cue-a-2", "cue-b-1"] {
            write(&d, &format!("audio/{f}.opus"), "x");
        }
        assert!(validate_dir(&d, &opts).ok);
        edit_manifest(&d, |v| v["chapters"][0]["cues"][0]["text"] = "Changed.".into());
        assert!(has(&validate_dir(&d, &opts).errors, "stale-timeline"));
    }
}
