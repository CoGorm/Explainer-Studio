//! Pronunciation lexicon: whole-word replacements applied to TTS text.
//!
//! A lexicon file (`lexicon.json`, `tts/lexicon.json`) is a JSON object. Each value is either
//! a string (used for every engine) or an object of per-engine spellings with an optional
//! `"default"`:
//!
//! ```json
//! { "MCP": "M C P",
//!   "Qwen": { "default": "chwen", "qwen3": "Qwen" } }
//! ```
//!
//! An engine with no entry and no `"default"` leaves the word as written.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Key in a per-engine entry that applies to engines not listed.
pub const DEFAULT_KEY: &str = "default";

/// One lexicon value as written in the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Entry {
    Plain(String),
    PerEngine(BTreeMap<String, String>),
}

impl Entry {
    /// The spelling for `engine` (`None` = engine-agnostic: plain value or `"default"`).
    pub fn for_engine(&self, engine: Option<&str>) -> Option<&str> {
        match self {
            Entry::Plain(s) => Some(s),
            Entry::PerEngine(m) => engine
                .and_then(|e| m.get(e))
                .or_else(|| m.get(DEFAULT_KEY))
                .map(String::as_str),
        }
    }
}

/// The raw contents of one lexicon file.
pub type LexiconFile = BTreeMap<String, Entry>;

/// Read one lexicon file (missing file = empty).
pub fn read_file(path: &Path) -> anyhow::Result<LexiconFile> {
    if !path.is_file() {
        return Ok(LexiconFile::new());
    }
    let text = std::fs::read_to_string(path)?;
    serde_json::from_str(&text).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))
}

/// Write a lexicon file: sorted keys, 2-space JSON, trailing newline.
pub fn write_file(path: &Path, lex: &LexiconFile) -> anyhow::Result<()> {
    crate::util::write_atomic(path, (serde_json::to_string_pretty(lex)? + "\n").as_bytes())
}

#[derive(Debug, Clone, Default)]
pub struct Lexicon {
    /// Longest keys first so "MCP server" wins over "MCP".
    entries: Vec<(String, String)>,
    /// Every key in the files, including ones with no spelling for this engine.
    known: Vec<String>,
}

impl Lexicon {
    pub fn from_map(map: BTreeMap<String, String>) -> Self {
        let known = map.keys().cloned().collect();
        let mut entries: Vec<_> = map.into_iter().collect();
        entries.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
        Lexicon { entries, known }
    }

    /// Resolve merged files for one engine (`None` = engine-agnostic spellings only).
    pub fn from_files(files: &[LexiconFile], engine: Option<&str>) -> Self {
        let mut merged = LexiconFile::new();
        for f in files {
            for (k, v) in f {
                let new = match (merged.remove(k), v) {
                    // A per-engine entry refines an earlier one instead of replacing it, so
                    // {"SSE": {"qwen3": "..."}} in a package keeps the shared "S S E" for others.
                    (Some(old), Entry::PerEngine(m)) => {
                        let mut base = match old {
                            Entry::PerEngine(o) => o,
                            Entry::Plain(s) => [(DEFAULT_KEY.to_string(), s)].into_iter().collect(),
                        };
                        base.extend(m.iter().map(|(a, b)| (a.clone(), b.clone())));
                        Entry::PerEngine(base)
                    }
                    (_, v) => v.clone(),
                };
                merged.insert(k.clone(), new);
            }
        }
        let known: Vec<String> = merged.keys().cloned().collect();
        let map: BTreeMap<String, String> = merged
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.for_engine(engine)?.to_string())))
            .collect();
        Lexicon { known, ..Self::from_map(map) }
    }

    /// Load and merge lexicon files with engine-agnostic spellings; later files override
    /// earlier ones. Missing files are skipped.
    pub fn load(paths: &[&Path]) -> anyhow::Result<Self> {
        Self::load_for(paths, None)
    }

    /// Load and merge lexicon files, resolving per-engine spellings for `engine`.
    pub fn load_for(paths: &[&Path], engine: Option<&str>) -> anyhow::Result<Self> {
        let files = paths.iter().map(|p| read_file(p)).collect::<anyhow::Result<Vec<_>>>()?;
        Ok(Self::from_files(&files, engine))
    }

    /// Every key, whether or not it has a spelling for this lexicon's engine.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.known.iter().map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    /// The spelling for a key, if it has one for this engine.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// Replace whole-word occurrences (word = alphanumeric or `_`).
    pub fn apply(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (k, v) in &self.entries {
            out = replace_word(&out, k, v);
        }
        out
    }

    /// Byte ranges of `text` covered by a lexicon key (whole-word matches, longest key first,
    /// non-overlapping). Keys without a spelling for this engine count as covered too: the
    /// author decided the engine reads them right.
    pub fn covered(&self, text: &str) -> Vec<(usize, usize)> {
        let mut keys: Vec<&str> = self.known.iter().map(String::as_str).filter(|k| !k.is_empty()).collect();
        keys.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for k in keys {
            let mut i = 0;
            while let Some(pos) = text[i..].find(k) {
                let s = i + pos;
                let e = s + k.len();
                i = s + k.chars().next().map_or(1, char::len_utf8);
                if at_word_bounds(text, s, e) && !spans.iter().any(|&(a, b)| s < b && a < e) {
                    spans.push((s, e));
                }
            }
        }
        spans.sort();
        spans
    }

    /// True if `key` occurs as a whole word in `text`.
    pub fn contains_word(text: &str, key: &str) -> bool {
        replace_word(text, key, "\u{0}") != text
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn at_word_bounds(text: &str, s: usize, e: usize) -> bool {
    let key = &text[s..e];
    // Only check a boundary where the key itself starts/ends with a word character
    // (so keys like "I/O" or "e.g." still match next to punctuation).
    let before_ok = !key.chars().next().is_some_and(is_word)
        || text[..s].chars().next_back().map_or(true, |c| !is_word(c));
    let after_ok = !key.chars().next_back().is_some_and(is_word)
        || text[e..].chars().next().map_or(true, |c| !is_word(c));
    before_ok && after_ok
}

fn replace_word(text: &str, key: &str, val: &str) -> String {
    if key.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(pos) = text[i..].find(key) {
        let s = i + pos;
        let e = s + key.len();
        let before_ok = text[..s].chars().next_back().map_or(true, |c| !is_word(c));
        let after_ok = text[e..].chars().next().map_or(true, |c| !is_word(c));
        out.push_str(&text[i..s]);
        if before_ok && after_ok {
            out.push_str(val);
        } else {
            out.push_str(key);
        }
        i = e;
    }
    out.push_str(&text[i..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_words_only() {
        let lex = Lexicon::from_map(
            [("MCP".to_string(), "M C P".to_string()), ("AI".to_string(), "A I".to_string())]
                .into_iter()
                .collect(),
        );
        assert_eq!(lex.apply("MCP and AI, not MCPX or SAID."), "M C P and A I, not MCPX or SAID.");
        assert!(Lexicon::contains_word("use MCP.", "MCP"));
        assert!(!Lexicon::contains_word("MCPX", "MCP"));
    }

    #[test]
    fn per_engine_entries() {
        let file: LexiconFile = serde_json::from_str(
            r#"{"MCP":"M C P","Qwen":{"default":"chwen","qwen3":"Qwen"},"SYN":{"kokoro":"sin"}}"#,
        )
        .unwrap();
        let files = [file];
        let k = Lexicon::from_files(&files, Some("kokoro"));
        assert_eq!(k.apply("Qwen sends SYN over MCP"), "chwen sends sin over M C P");
        let q = Lexicon::from_files(&files, Some("qwen3"));
        assert_eq!(q.apply("Qwen sends SYN over MCP"), "Qwen sends SYN over M C P");
        let any = Lexicon::from_files(&files, None);
        assert_eq!(any.apply("Qwen sends SYN"), "chwen sends SYN");
        // SYN is still a known key for every engine.
        assert!(q.keys().any(|k| k == "SYN"));
        assert_eq!(q.get("SYN"), None);
    }

    #[test]
    fn later_files_override() {
        let a: LexiconFile = serde_json::from_str(r#"{"GUI":"gooey","CPU":"C P U"}"#).unwrap();
        let b: LexiconFile = serde_json::from_str(r#"{"GUI":"G U I"}"#).unwrap();
        let lex = Lexicon::from_files(&[a.clone(), b], None);
        assert_eq!(lex.apply("GUI on CPU"), "G U I on C P U");
        // A per-engine entry refines the earlier spelling instead of replacing it.
        let c: LexiconFile = serde_json::from_str(r#"{"GUI":{"qwen3":"gooey!"}}"#).unwrap();
        let files = [a, c];
        assert_eq!(Lexicon::from_files(&files, Some("kokoro")).apply("GUI"), "gooey");
        assert_eq!(Lexicon::from_files(&files, Some("qwen3")).apply("GUI"), "gooey!");
    }

    #[test]
    fn covered_spans() {
        let lex = Lexicon::from_map(
            [("MCP", "M C P"), ("MCP server", "M C P server"), ("I/O", "I O")]
                .into_iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect(),
        );
        let t = "An MCP server does I/O; MCPX not.";
        let spans: Vec<&str> = lex.covered(t).into_iter().map(|(s, e)| &t[s..e]).collect();
        assert_eq!(spans, ["MCP server", "I/O"]);
    }
}
