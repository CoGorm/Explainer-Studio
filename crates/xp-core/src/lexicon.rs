//! Pronunciation lexicon: whole-word replacements applied to TTS text.

use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct Lexicon {
    /// Longest keys first so "MCP server" wins over "MCP".
    entries: Vec<(String, String)>,
}

impl Lexicon {
    pub fn from_map(map: BTreeMap<String, String>) -> Self {
        let mut entries: Vec<_> = map.into_iter().collect();
        entries.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
        Lexicon { entries }
    }

    /// Load and merge lexicon files; later files override earlier ones. Missing files are skipped.
    pub fn load(paths: &[&Path]) -> anyhow::Result<Self> {
        let mut map = BTreeMap::new();
        for p in paths {
            if p.is_file() {
                let text = std::fs::read_to_string(p)?;
                let m: BTreeMap<String, String> = serde_json::from_str(&text)
                    .map_err(|e| anyhow::anyhow!("{}: {e}", p.display()))?;
                map.extend(m);
            }
        }
        Ok(Self::from_map(map))
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Replace whole-word occurrences (word = alphanumeric or `_`).
    pub fn apply(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (k, v) in &self.entries {
            out = replace_word(&out, k, v);
        }
        out
    }

    /// True if `key` occurs as a whole word in `text`.
    pub fn contains_word(text: &str, key: &str) -> bool {
        replace_word(text, key, "\u{0}") != text
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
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
}
