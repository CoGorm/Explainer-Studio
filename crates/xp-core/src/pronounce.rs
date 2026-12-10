//! Pronunciation checker: finds words a TTS engine is likely to misread (acronyms, units,
//! symbols, code, paths, versions) that no lexicon entry covers, and suggests a spoken form.
//!
//! Used by `xp validate` (warnings) and `xp tts lint` / `xp tts lint --fix`.

use crate::lexicon::Lexicon;
use crate::manifest::Manifest;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// All-caps word such as `TCP` or `APIs`.
    Acronym,
    /// Number with a unit such as `10ms` or `4GB`.
    Unit,
    /// Version such as `v1.2`.
    Version,
    /// Letters and digits mixed (`gfx1201`, `x86`, `H264`).
    Alphanumeric,
    /// Operators and code punctuation (`->`, `tools/call`, `snake_case`, `C++`).
    Symbol,
    /// URL, file path or file name.
    Path,
    /// camelCase / PascalCase identifier. Often fine; worth one listen.
    MixedCase,
}

impl Kind {
    /// Kinds worth a validation warning (mixed case is often read fine, so it is only listed by
    /// `xp tts lint`).
    pub fn is_warning(self) -> bool {
        self != Kind::MixedCase
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Acronym => "acronym",
            Kind::Unit => "unit",
            Kind::Version => "version",
            Kind::Alphanumeric => "letters and digits",
            Kind::Symbol => "symbol",
            Kind::Path => "path or URL",
            Kind::MixedCase => "mixed case",
        }
    }
}

/// One risky word in one piece of text.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hit {
    pub word: String,
    pub kind: Kind,
    /// Suggested spoken form for the lexicon, if there is a safe guess.
    pub suggestion: Option<String>,
}

/// A risky word across a package, with the cues that use it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub word: String,
    pub kind: Kind,
    pub suggestion: Option<String>,
    pub cues: Vec<String>,
}

/// Scan one TTS text. Words covered by `lex` are skipped.
pub fn scan(text: &str, lex: &Lexicon) -> Vec<Hit> {
    let mut out = Vec::new();
    let mut last = 0;
    let mut spans = lex.covered(text);
    spans.push((text.len(), text.len()));
    for (s, e) in spans {
        if s > last {
            for chunk in text[last..s].split_whitespace() {
                scan_chunk(chunk, &mut out);
            }
        }
        last = last.max(e);
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|h| seen.insert(h.word.clone()));
    out
}

/// Scan every cue's TTS text (`say`, else `text`) and group by word.
pub fn scan_manifest(m: &Manifest, lex: &Lexicon, chapter: Option<&str>) -> Vec<Finding> {
    let mut by_word: BTreeMap<String, Finding> = BTreeMap::new();
    for (ch, cue) in m.cues() {
        if chapter.is_some_and(|c| c != ch.id) {
            continue;
        }
        for h in scan(cue.speech_text(), lex) {
            let f = by_word.entry(h.word.clone()).or_insert_with(|| Finding {
                word: h.word.clone(),
                kind: h.kind,
                suggestion: h.suggestion.clone(),
                cues: Vec::new(),
            });
            if !f.cues.contains(&cue.id) {
                f.cues.push(cue.id.clone());
            }
        }
    }
    let mut v: Vec<Finding> = by_word.into_values().collect();
    v.sort_by(|a, b| a.kind.cmp(&b.kind).then(a.word.cmp(&b.word)));
    v
}

const EDGE_PUNCT: &[char] = &[
    '.', ',', ';', ':', '!', '?', '"', '\'', '(', ')', '[', ']', '{', '}', '“', '”', '‘', '’', '…', '`', '*',
];

fn scan_chunk(raw: &str, out: &mut Vec<Hit>) {
    // Possessive / contraction endings are read fine: "TCP's" -> "TCP".
    let chunk = raw.trim_matches(EDGE_PUNCT);
    let chunk = chunk.strip_suffix("'s").or_else(|| chunk.strip_suffix("’s")).unwrap_or(chunk);
    if chunk.is_empty() || !chunk.chars().any(|c| c.is_alphanumeric() || is_symbolic(c)) {
        return;
    }
    if is_path(chunk) {
        out.push(Hit { word: chunk.into(), kind: Kind::Path, suggestion: None });
        return;
    }
    if let Some(s) = version(chunk) {
        out.push(Hit { word: chunk.into(), kind: Kind::Version, suggestion: Some(s) });
        return;
    }
    if has_symbols(chunk) {
        out.push(Hit { word: chunk.into(), kind: Kind::Symbol, suggestion: speak_symbols(chunk) });
        return;
    }
    for word in chunk.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        if let Some(h) = classify_word(word) {
            out.push(h);
        }
    }
}

fn is_symbolic(c: char) -> bool {
    matches!(c, '/' | '\\' | '_' | '=' | '<' | '>' | '+' | '#' | '@' | '%' | '&' | '|' | '~' | '^' | '$')
}

fn has_symbols(chunk: &str) -> bool {
    // Hyphens and apostrophes inside words are normal English; a lone "&" or "%" after a number
    // is handled by speak_symbols too.
    chunk.contains("->") || chunk.contains("=>") || chunk.contains("::") || chunk.chars().any(is_symbolic)
}

fn is_path(chunk: &str) -> bool {
    if chunk.contains("://") || chunk.starts_with("www.") {
        return true;
    }
    if chunk.starts_with('/') && chunk.len() > 1 && chunk[1..].contains(|c: char| c.is_alphanumeric()) {
        return chunk.matches('/').count() >= 2 || chunk.contains('.');
    }
    if chunk.starts_with("./") || chunk.starts_with("../") || chunk.starts_with("~/") {
        return true;
    }
    // file.ext with a short known extension
    if let Some((stem, ext)) = chunk.rsplit_once('.') {
        const EXTS: &[&str] = &[
            "js", "ts", "json", "rs", "py", "md", "html", "css", "toml", "yaml", "yml", "txt", "wav",
            "mp3", "opus", "png", "jpg", "svg", "sh", "c", "h", "cpp", "go", "java", "exe", "zip",
        ];
        return !stem.is_empty()
            && stem.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '.'))
            && EXTS.contains(&ext);
    }
    false
}

/// `v1.2`, `v2`, `1.2.3` (three parts) -> "version 1 point 2".
fn version(chunk: &str) -> Option<String> {
    let (body, v) = match chunk.strip_prefix(['v', 'V']) {
        Some(rest) => (rest, true),
        None => (chunk, false),
    };
    let parts: Vec<&str> = body.split('.').collect();
    if parts.iter().any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    if !(v || parts.len() >= 3) {
        return None;
    }
    let spoken = parts.join(" point ");
    Some(format!("version {spoken}"))
}

const UNITS: &[(&str, &str, &str)] = &[
    // (unit, singular, plural)
    ("ns", "nanosecond", "nanoseconds"),
    ("us", "microsecond", "microseconds"),
    ("µs", "microsecond", "microseconds"),
    ("ms", "millisecond", "milliseconds"),
    ("s", "second", "seconds"),
    ("min", "minute", "minutes"),
    ("h", "hour", "hours"),
    ("Hz", "hertz", "hertz"),
    ("kHz", "kilohertz", "kilohertz"),
    ("MHz", "megahertz", "megahertz"),
    ("GHz", "gigahertz", "gigahertz"),
    ("B", "byte", "bytes"),
    ("KB", "kilobyte", "kilobytes"),
    ("kB", "kilobyte", "kilobytes"),
    ("MB", "megabyte", "megabytes"),
    ("GB", "gigabyte", "gigabytes"),
    ("TB", "terabyte", "terabytes"),
    ("KiB", "kibibyte", "kibibytes"),
    ("MiB", "mebibyte", "mebibytes"),
    ("GiB", "gibibyte", "gibibytes"),
    ("kbps", "kilobit per second", "kilobits per second"),
    ("Kbps", "kilobit per second", "kilobits per second"),
    ("Mbps", "megabit per second", "megabits per second"),
    ("Gbps", "gigabit per second", "gigabits per second"),
    ("fps", "frame per second", "frames per second"),
    ("px", "pixel", "pixels"),
    ("dB", "decibel", "decibels"),
    ("mm", "millimetre", "millimetres"),
    ("cm", "centimetre", "centimetres"),
    ("km", "kilometre", "kilometres"),
    ("kg", "kilogram", "kilograms"),
    ("W", "watt", "watts"),
    ("kW", "kilowatt", "kilowatts"),
    ("V", "volt", "volts"),
    ("x", "times", "times"),
];

/// `10ms` -> "10 milliseconds", `1GB` -> "1 gigabyte".
fn unit(word: &str) -> Option<String> {
    let split = word.find(|c: char| !c.is_ascii_digit())?;
    if split == 0 {
        return None;
    }
    let (num, u) = word.split_at(split);
    let (_, one, many) = UNITS.iter().find(|(name, _, _)| *name == u)?;
    Some(format!("{num} {}", if num == "1" { one } else { many }))
}

/// Spell letters out: "TCP" -> "T C P", "APIs" -> "A P Is".
pub fn spell_out(word: &str) -> String {
    if let Some(stem) = word.strip_suffix('s').filter(|s| s.len() >= 2 && s.chars().all(|c| c.is_ascii_uppercase())) {
        let mut letters: Vec<String> = stem.chars().map(String::from).collect();
        if let Some(last) = letters.last_mut() {
            last.push('s');
        }
        return letters.join(" ");
    }
    word.chars().map(|c| c.to_string()).collect::<Vec<_>>().join(" ")
}

fn classify_word(word: &str) -> Option<Hit> {
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    let digits = word.chars().filter(|c| c.is_ascii_digit()).count();
    if letters == 0 {
        return None;
    }
    if digits > 0 {
        if let Some(s) = unit(word) {
            return Some(Hit { word: word.into(), kind: Kind::Unit, suggestion: Some(s) });
        }
        return Some(Hit { word: word.into(), kind: Kind::Alphanumeric, suggestion: Some(spell_digits(word)) });
    }
    let is_acronym = |w: &str| {
        let l = w.chars().filter(|c| c.is_alphabetic()).count();
        l >= 2 && w.chars().all(|c| c.is_ascii_uppercase())
    };
    let plural_acronym = word.strip_suffix('s').is_some_and(is_acronym);
    if is_acronym(word) || plural_acronym {
        return Some(Hit { word: word.into(), kind: Kind::Acronym, suggestion: Some(spell_out(word)) });
    }
    // An uppercase letter after a lowercase one: camelCase, iPhone, WebSocket.
    let chars: Vec<char> = word.chars().collect();
    if chars.windows(2).any(|w| w[0].is_lowercase() && w[1].is_uppercase()) {
        return Some(Hit { word: word.into(), kind: Kind::MixedCase, suggestion: Some(split_case(word)) });
    }
    None
}

/// "gfx1201" -> "G F X 1201", "x86" -> "x 86", "H264" -> "H 264".
fn spell_digits(word: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_digit: Option<bool> = None;
    for c in word.chars() {
        let d = c.is_ascii_digit();
        if cur_digit.is_some_and(|x| x != d) {
            parts.push(std::mem::take(&mut cur));
        }
        cur.push(c);
        cur_digit = Some(d);
    }
    parts.push(cur);
    parts
        .into_iter()
        .map(|p| {
            if p.chars().all(|c| c.is_ascii_digit()) || p.len() == 1 {
                p
            } else {
                p.to_uppercase().chars().map(String::from).collect::<Vec<_>>().join(" ")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// "WebSocket" -> "Web Socket".
fn split_case(word: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in word.chars() {
        if prev_lower && c.is_uppercase() {
            out.push(' ');
        }
        out.push(c);
        prev_lower = c.is_lowercase();
    }
    out
}

const SYMBOL_WORDS: &[(&str, &str)] = &[
    ("->", " to "),
    ("=>", " gives "),
    ("<=", " less than or equal to "),
    (">=", " greater than or equal to "),
    ("!=", " not equal to "),
    ("==", " equals "),
    ("::", " "),
    ("&&", " and "),
    ("||", " or "),
    ("++", " plus plus "),
    ("/", " slash "),
    ("\\", " backslash "),
    ("_", " "),
    ("=", " equals "),
    ("<", " less than "),
    (">", " greater than "),
    ("+", " plus "),
    ("#", " hash "),
    ("@", " at "),
    ("%", " percent "),
    ("&", " and "),
    ("|", " pipe "),
    ("~", " about "),
    ("^", " to the power of "),
    ("$", " dollar "),
];

/// Replace symbols with words: "tools/call" -> "tools slash call", "C++" -> "C plus plus".
fn speak_symbols(chunk: &str) -> Option<String> {
    let mut s = chunk.to_string();
    for (sym, word) in SYMBOL_WORDS {
        s = s.replace(sym, word);
    }
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex(pairs: &[(&str, &str)]) -> Lexicon {
        Lexicon::from_map(pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect())
    }

    fn words(text: &str, l: &Lexicon) -> Vec<(String, Kind, Option<String>)> {
        scan(text, l).into_iter().map(|h| (h.word, h.kind, h.suggestion)).collect()
    }

    #[test]
    fn finds_acronyms_and_skips_covered() {
        let l = lex(&[("TCP", "T C P")]);
        let w = words("TCP and UDP carry APIs, not TCP's cousin. I am OK.", &l);
        assert_eq!(
            w,
            [
                ("UDP".into(), Kind::Acronym, Some("U D P".into())),
                ("APIs".into(), Kind::Acronym, Some("A P Is".into())),
                ("OK".into(), Kind::Acronym, Some("O K".into())),
            ]
        );
    }

    #[test]
    fn units_versions_symbols_paths() {
        let l = Lexicon::default();
        let w = words("It takes 10ms and 1GB on v1.2; call tools/call -> done, see https://x.io and index.js.", &l);
        assert!(w.contains(&("10ms".into(), Kind::Unit, Some("10 milliseconds".into()))));
        assert!(w.contains(&("1GB".into(), Kind::Unit, Some("1 gigabyte".into()))));
        assert!(w.contains(&("v1.2".into(), Kind::Version, Some("version 1 point 2".into()))));
        assert!(w.contains(&("tools/call".into(), Kind::Symbol, Some("tools slash call".into()))));
        assert!(w.contains(&("->".into(), Kind::Symbol, Some("to".into()))));
        assert!(w.iter().any(|(w, k, _)| w == "https://x.io" && *k == Kind::Path));
        assert!(w.iter().any(|(w, k, _)| w == "index.js" && *k == Kind::Path));
    }

    #[test]
    fn alphanumeric_and_mixed_case() {
        let w = words("An RX 9700 uses gfx1201 and WebSocket in C++.", &Lexicon::default());
        assert!(w.contains(&("RX".into(), Kind::Acronym, Some("R X".into()))));
        assert!(w.contains(&("gfx1201".into(), Kind::Alphanumeric, Some("G F X 1201".into()))));
        assert!(w.contains(&("WebSocket".into(), Kind::MixedCase, Some("Web Socket".into()))));
        assert!(w.contains(&("C++".into(), Kind::Symbol, Some("C plus plus".into()))));
        // Plain numbers and ordinary words are fine.
        assert!(!w.iter().any(|(w, _, _)| w == "9700" || w == "uses"));
    }

    #[test]
    fn plain_english_is_clean() {
        let t = "So why three messages, and not two? Think of a phone call: hello, hello back - then talk. It's 2024.";
        assert!(scan(t, &Lexicon::default()).is_empty(), "{:?}", scan(t, &Lexicon::default()));
    }

    #[test]
    fn spell_out_plurals() {
        assert_eq!(spell_out("GPU"), "G P U");
        assert_eq!(spell_out("GPUs"), "G P Us");
    }
}
