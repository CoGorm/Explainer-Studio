//! Layer 3: static safety scan of scene modules, and cue references in `ctx.*("<id>")` calls.

use crate::js::{tokenize, Tok, Token};
use crate::{Issue, Sink, ValidateOptions};
use std::collections::HashMap;
use std::path::Path;
use xp_core::Manifest;

/// Globals a scene must not touch (CONTRACT.md section 6).
const FORBIDDEN: &[&str] = &[
    "fetch",
    "XMLHttpRequest",
    "WebSocket",
    "EventSource",
    "eval",
    "setTimeout",
    "setInterval",
    "requestAnimationFrame",
    "Date",
    "document",
    "window",
    "globalThis",
    "localStorage",
    "sessionStorage",
    "indexedDB",
    "navigator",
    "importScripts",
    "Worker",
];

/// `ctx` methods whose first argument (both for `between`) is a cue id.
const CUE_METHODS: &[&str] = &["cue", "since", "progress", "active", "after", "between"];

const RUNTIME_SPECIFIER: &str = "xp:runtime/v1";

pub(crate) fn check(dir: &Path, m: &Manifest, opts: &ValidateOptions, sink: &mut Sink) {
    let scene = dir.join("scene");
    let mut files: Vec<String> = walkdir::WalkDir::new(&scene)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "js"))
        .filter_map(|e| {
            let rel = e.path().strip_prefix(dir).ok()?;
            Some(rel.to_string_lossy().replace('\\', "/"))
        })
        .collect();
    files.sort();
    if let Some(ch) = &opts.chapter {
        let own = format!("scene/ch-{ch}.js");
        files.retain(|f| *f == own);
    }
    let cue_chapter: HashMap<&str, &str> =
        m.cues().map(|(ch, c)| (c.id.as_str(), ch.id.as_str())).collect();
    for rel in files {
        match std::fs::read_to_string(dir.join(&rel)) {
            Ok(src) => check_source(&rel, &src, &cue_chapter, sink),
            Err(e) => sink.error(Issue::new(3, "read", format!("{rel}: {e}")).file(rel.clone())),
        }
    }
}

/// Scan one module. `rel` is its package-relative path, used for messages and chapter scoping.
pub(crate) fn check_source(rel: &str, src: &str, cue_chapter: &HashMap<&str, &str>, sink: &mut Sink) {
    let own_chapter = rel
        .strip_prefix("scene/ch-")
        .and_then(|r| r.strip_suffix(".js"))
        .filter(|id| !id.contains('/'));
    let issue = |code: &str, line: usize, msg: String| {
        let mut i = Issue::new(3, code, format!("{rel}:{line}: {msg}")).file(rel.to_string());
        i.chapter = own_chapter.map(String::from);
        i
    };
    let toks = match tokenize(src) {
        Ok(t) => t,
        Err(e) => {
            sink.error(issue("syntax", e.line, e.message).hint("Fix the syntax error first."));
            return;
        }
    };
    let ident = |i: usize| match toks.get(i).map(|t| &t.tok) {
        Some(Tok::Ident(s)) => Some(s.as_str()),
        _ => None,
    };
    let punct = |i: usize| match toks.get(i).map(|t| &t.tok) {
        Some(Tok::Punct(p)) => Some(*p),
        _ => None,
    };
    let string = |i: usize| match toks.get(i).map(|t| &t.tok) {
        Some(Tok::Str(s)) => Some(s.as_str()),
        Some(Tok::Template { text, plain: true }) => Some(text.as_str()),
        _ => None,
    };

    for (i, t) in toks.iter().enumerate() {
        let Some(name) = ident(i) else { continue };
        let prev = i.checked_sub(1).and_then(punct);
        // `obj.name`, `obj?.name` and `#name` are property names, not globals.
        if matches!(prev, Some("." | "?." | "#")) {
            continue;
        }
        let line = t.line;
        if FORBIDDEN.contains(&name) {
            sink.error(
                issue("forbidden-api", line, format!("`{name}` is not allowed in scenes"))
                    .hint("Scenes are pure functions of t: no network, timers, clocks or DOM access."),
            );
        } else if name == "Function"
            && (i.checked_sub(1).and_then(ident) == Some("new") || punct(i + 1) == Some("("))
        {
            sink.error(
                issue("forbidden-api", line, "`Function` constructor is not allowed in scenes".into())
                    .hint("Write the code directly instead of compiling strings."),
            );
        } else if name == "Math"
            && ((punct(i + 1) == Some(".") && ident(i + 2) == Some("random"))
                || (punct(i + 1) == Some("[") && string(i + 2) == Some("random")))
        {
            sink.error(
                issue("forbidden-api", line, "`Math.random` is not allowed in scenes".into())
                    .hint("Use rand(seed) from xp:runtime/v1 for deterministic randomness."),
            );
        } else if name == "import" {
            match (punct(i + 1), toks.get(i + 1).map(|t| &t.tok)) {
                (Some("("), _) => sink.error(
                    issue("dynamic-import", line, "dynamic `import()` is not allowed".into())
                        .hint("Use a static import of \"xp:runtime/v1\" or \"./file.js\"."),
                ),
                (Some("."), _) => {} // import.meta
                (_, Some(Tok::Str(spec))) => check_specifier(spec, line, &issue, sink),
                _ => {
                    if let Some((spec, l)) = from_specifier(&toks, i + 1) {
                        check_specifier(&spec, l, &issue, sink);
                    }
                }
            }
        } else if name == "export" && matches!(punct(i + 1), Some("*" | "{")) {
            if let Some((spec, l)) = from_specifier(&toks, i + 1) {
                check_specifier(&spec, l, &issue, sink);
            }
        } else if name == "ctx" && matches!(punct(i + 1), Some("." | "?.")) {
            let Some(method) = ident(i + 2).filter(|m| CUE_METHODS.contains(m)) else { continue };
            if punct(i + 3) != Some("(") {
                continue;
            }
            let mut args = vec![(i + 4, string(i + 4))];
            if method == "between" && punct(i + 5) == Some(",") {
                args.push((i + 6, string(i + 6)));
            }
            for (k, id) in args {
                let Some(id) = id else { continue };
                let line = toks[k].line;
                match cue_chapter.get(id) {
                    None => sink.error(
                        issue("unknown-cue", line, format!("ctx.{method}(\"{id}\"): no cue with id \"{id}\""))
                            .cue(id)
                            .hint("Use a cue id from explainer.json."),
                    ),
                    Some(ch) if own_chapter.is_some_and(|own| own != *ch) => sink.error(
                        issue(
                            "foreign-cue",
                            line,
                            format!("ctx.{method}(\"{id}\"): cue \"{id}\" belongs to chapter \"{ch}\""),
                        )
                        .cue(id)
                        .hint("A chapter may only reference its own cues."),
                    ),
                    Some(_) => {}
                }
            }
        }
    }
}

/// Find the `from "<spec>"` that ends an import/export clause starting at token `start`.
fn from_specifier(toks: &[Token], start: usize) -> Option<(String, usize)> {
    let mut depth = 0i32;
    for (k, t) in toks.iter().enumerate().skip(start).take(500) {
        match &t.tok {
            Tok::Punct("{") => depth += 1,
            Tok::Punct("}") => depth -= 1,
            Tok::Punct(";") if depth == 0 => return None,
            Tok::Ident(id) if id == "from" && depth == 0 => {
                return match toks.get(k + 1).map(|t| &t.tok) {
                    Some(Tok::Str(s)) => Some((s.clone(), toks[k + 1].line)),
                    _ => None,
                };
            }
            _ => {}
        }
    }
    None
}

fn check_specifier(spec: &str, line: usize, issue: &dyn Fn(&str, usize, String) -> Issue, sink: &mut Sink) {
    if spec == RUNTIME_SPECIFIER || is_local_module(spec) {
        return;
    }
    sink.error(
        issue("forbidden-import", line, format!("import of \"{spec}\" is not allowed"))
            .hint("Only \"xp:runtime/v1\" and relative \"./file.js\" modules may be imported."),
    );
}

/// `./name.js` or `./dir/name.js`, staying inside the scene folder.
fn is_local_module(spec: &str) -> bool {
    let Some(rest) = spec.strip_prefix("./") else { return false };
    rest.ends_with(".js")
        && rest.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
        && !rest.contains(['\\', '?', '#', ':'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::*;
    use crate::{validate_dir, ValidateOptions};

    fn scan(rel: &str, src: &str) -> Vec<Issue> {
        let cues: HashMap<&str, &str> = [("a-1", "a"), ("a-2", "a"), ("b-1", "b")].into_iter().collect();
        let mut sink = Sink::default();
        check_source(rel, src, &cues, &mut sink);
        assert!(sink.warnings.is_empty());
        sink.errors
    }

    fn codes(rel: &str, src: &str) -> Vec<String> {
        scan(rel, src).into_iter().map(|e| e.code).collect()
    }

    #[test]
    fn forbidden_globals() {
        for src in [
            "fetch('/x')",
            "const w = window;",
            "new Date()",
            "setTimeout(f, 1)",
            "globalThis.x",
            "x = document.body",
            "new Function('return 1')",
            "Function('x')()",
            "Math.random()",
            "Math['random']()",
            "\\u0066etch('x')",
            "const s = `${eval('1')}`",
            "new Worker('w.js')",
        ] {
            assert_eq!(codes("scene/shared.js", src), vec!["forbidden-api"], "{src}");
        }
    }

    #[test]
    fn comments_strings_and_properties_are_fine() {
        let src = r#"
            // fetch(x) and window.document and Math.random()
            /* new Function eval setTimeout */
            const label = "uses fetch() and Date";
            const t = 'window';
            const tpl = `document ${ctx.w} Math.random()`;
            const re = /fetch|Date/g;
            obj.fetch(); obj?.window; this.#document = 1;
            const m = Math.max(1, 2); const f = myFunction(1);
            const { random } = helpers;
        "#;
        assert!(scan("scene/shared.js", src).is_empty(), "{:#?}", scan("scene/shared.js", src));
    }

    #[test]
    fn imports() {
        let ok = r#"
            import { defineScene, draw } from "xp:runtime/v1";
            import shared from './shared.js';
            import * as h from "./lib/helpers.js";
            import "./side.js";
            export { a, b as c } from "./ch-a.js";
            export * from "./util.js";
            export const cfg = { from: "../nope.js" };
            export default defineScene({ chapters: [] });
        "#;
        assert!(scan("scene/index.js", ok).is_empty(), "{:#?}", scan("scene/index.js", ok));
        for src in [
            "import x from 'https://evil.example/x.js';",
            "import x from '../other/x.js';",
            "import x from './a/../../x.js';",
            "import fs from 'fs';",
            "import \"/abs.js\";",
            "export * from 'lodash';",
            "export { x } from \"./x.mjs\";",
        ] {
            assert_eq!(codes("scene/index.js", src), vec!["forbidden-import"], "{src}");
        }
        assert_eq!(codes("scene/index.js", "const m = await import('./x.js');"), vec!["dynamic-import"]);
    }

    #[test]
    fn cue_references() {
        let src = "ctx.progress('a-1', { dur: 1 });\nctx.between(\"a-1\", \"a-2\");\nctx.cue(`a-2`);\nctx.cue(id);";
        assert!(scan("scene/ch-a.js", src).is_empty());

        let errs = scan("scene/ch-a.js", "ctx.active('b-1');\n\nctx.between('a-1', 'zz-9');");
        assert_eq!(errs.len(), 2);
        assert_eq!(errs[0].code, "foreign-cue");
        assert_eq!(errs[0].chapter.as_deref(), Some("a"));
        assert_eq!(errs[0].cue.as_deref(), Some("b-1"));
        assert!(errs[0].message.starts_with("scene/ch-a.js:1:"), "{}", errs[0].message);
        assert_eq!(errs[1].code, "unknown-cue");
        assert!(errs[1].message.starts_with("scene/ch-a.js:3:"));

        // Shared modules may reference any known cue.
        assert!(scan("scene/shared.js", "ctx.after('b-1'); ctx.since('a-1')").is_empty());
        assert_eq!(codes("scene/shared.js", "ctx.after('nope')"), vec!["unknown-cue"]);
    }

    #[test]
    fn syntax_error_reports_line() {
        let errs = scan("scene/ch-a.js", "const a = 1;\nconst s = 'oops;\n");
        assert_eq!(errs[0].code, "syntax");
        assert!(errs[0].message.starts_with("scene/ch-a.js:2:"));
    }

    #[test]
    fn package_scan_and_chapter_filter() {
        let (_t, d) = pkg_dir();
        write(&d, "scene/ch-b.js", "export default { render(t, ctx) { ctx.cue('a-1'); fetch('x'); } };");
        write(&d, "scene/lib/util.js", "export const now = () => Date.now();");
        let r = validate_dir(&d, &ValidateOptions::default());
        let mut got: Vec<_> = r.errors.iter().map(|e| (e.file.clone().unwrap(), e.code.clone())).collect();
        got.sort();
        assert_eq!(
            got,
            vec![
                ("scene/ch-b.js".to_string(), "forbidden-api".to_string()),
                ("scene/ch-b.js".to_string(), "foreign-cue".to_string()),
                ("scene/lib/util.js".to_string(), "forbidden-api".to_string()),
            ]
        );
        let only_a = ValidateOptions { chapter: Some("a".into()), ..Default::default() };
        assert!(validate_dir(&d, &only_a).ok);
    }
}
