//! Progress signals in child output (CONTRACT section 9): `XP-PROGRESS {json}` and `slug: <slug>`.

use serde::{Deserialize, Serialize};

pub const PROGRESS_PREFIX: &str = "XP-PROGRESS";

/// Is `XP_PROGRESS=1` set (the job runner sets it so `xp build` prints progress lines)?
pub fn enabled() -> bool {
    std::env::var("XP_PROGRESS").is_ok_and(|v| v == "1")
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Progress {
    pub fn stage(stage: &str) -> Self {
        Progress { stage: Some(stage.to_string()), ..Default::default() }
    }

    pub fn counts(mut self, done: u64, total: u64) -> Self {
        self.done = Some(done);
        self.total = Some(total);
        self
    }

    /// The `XP-PROGRESS {...}` line for this update.
    pub fn line(&self) -> String {
        format!("{PROGRESS_PREFIX} {}", serde_json::to_string(self).unwrap_or_else(|_| "{}".into()))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Signal {
    Progress(Progress),
    Slug(String),
}

/// The signal on one output line, if any.
pub fn parse_line(line: &str) -> Option<Signal> {
    let l = line.trim();
    if let Some(rest) = l.strip_prefix(PROGRESS_PREFIX) {
        let p: Progress = serde_json::from_str(rest.trim()).ok()?;
        return Some(Signal::Progress(p));
    }
    if let Some(rest) = l.strip_prefix("slug:") {
        let s = rest.trim();
        if crate::is_valid_id(s) {
            return Some(Signal::Slug(s.to_string()));
        }
    }
    None
}

/// Every signal in a block of text, in order.
pub fn scan_text(text: &str) -> Vec<Signal> {
    text.lines().filter_map(parse_line).collect()
}

/// Lines of `text` that carry a signal (to re-print them verbatim).
pub fn signal_lines(text: &str) -> Vec<String> {
    text.lines().filter(|l| parse_line(l).is_some()).map(|l| l.trim().to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lines() {
        assert_eq!(
            parse_line(r#"  XP-PROGRESS {"stage":"Researching","done":1,"total":3}"#),
            Some(Signal::Progress(Progress::stage("Researching").counts(1, 3)))
        );
        assert_eq!(parse_line("slug: how-tcp"), Some(Signal::Slug("how-tcp".into())));
        assert_eq!(parse_line("slug: Not A Slug"), None);
        assert_eq!(parse_line("XP-PROGRESS not json"), None);
        assert_eq!(parse_line("hello"), None);
        let p = Progress { message: Some("x".into()), ..Progress::stage("S") };
        assert_eq!(parse_line(&p.line()), Some(Signal::Progress(p)));
        assert_eq!(signal_lines("a\nslug: x\nb").len(), 1);
    }
}
