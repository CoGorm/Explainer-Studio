//! Review notes stored per package in `notes.json` (CONTRACT section 9). Not authored content:
//! `xp publish` keeps the library copy's notes and `xp pack` leaves the file out.

use crate::package::Package;
use crate::timeline::{build_timeline, estimate_speech_seconds, Timeline};
use crate::util::write_json_atomic;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const NOTES_FILE: &str = "notes.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub t: f64,
    #[serde(default)]
    pub cue: Option<String>,
    #[serde(default)]
    pub chapter: Option<String>,
    pub text: String,
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotesFile {
    pub version: u32,
    #[serde(default)]
    pub notes: Vec<Note>,
}

impl Default for NotesFile {
    fn default() -> Self {
        NotesFile { version: 1, notes: Vec::new() }
    }
}

impl NotesFile {
    /// Load `<dir>/notes.json` (empty if missing).
    pub fn load(dir: &Path) -> Result<Self> {
        let p = dir.join(NOTES_FILE);
        match std::fs::read_to_string(&p) {
            Ok(text) => serde_json::from_str(&text).with_context(|| format!("parsing {}", p.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", p.display())),
        }
    }

    /// Sort by time and write atomically.
    pub fn save(&mut self, dir: &Path) -> Result<()> {
        self.sort();
        write_json_atomic(&dir.join(NOTES_FILE), self)
    }

    pub fn sort(&mut self) {
        self.notes.sort_by(|a, b| a.t.total_cmp(&b.t).then_with(|| a.created.cmp(&b.created)));
    }

    /// Union of two note sets by id; on an id clash `newer` wins.
    pub fn merged(base: &NotesFile, newer: &NotesFile) -> NotesFile {
        let mut out = newer.clone();
        for n in &base.notes {
            if !out.notes.iter().any(|m| m.id == n.id) {
                out.notes.push(n.clone());
            }
        }
        out.sort();
        out
    }
}

/// The package's timeline if built, else one estimated from the text (15 chars/s).
pub fn timeline_or_estimate(pkg: &Package) -> Timeline {
    if let Ok(Some(tl)) = pkg.timeline() {
        return tl;
    }
    let pace = pkg.manifest.voice.pace;
    let speech: std::collections::HashMap<&str, &str> = pkg
        .manifest
        .chapters
        .iter()
        .flat_map(|c| c.cues.iter())
        .map(|c| (c.id.as_str(), c.speech_text()))
        .collect();
    build_timeline(
        &pkg.manifest,
        "",
        None,
        |id| estimate_speech_seconds(speech.get(id).copied().unwrap_or(""), pace),
        |_| None,
    )
}

/// `(cue, chapter)` at time `t`: the cue whose `[start, end)` holds `t` (the last cue at or
/// after the end, the first before 0).
pub fn locate(tl: &Timeline, t: f64) -> (Option<String>, Option<String>) {
    let cue = tl
        .cues
        .iter()
        .find(|c| t >= c.start && t < c.end)
        .or_else(|| if t < 0.0 { tl.cues.first() } else { None })
        .or_else(|| tl.cues.last().filter(|c| t >= c.end));
    if let Some(c) = cue {
        return (Some(c.id.clone()), Some(c.chapter.clone()));
    }
    let ch = tl.chapters.iter().find(|c| t >= c.start && t < c.end).or_else(|| tl.chapters.last());
    (None, ch.map(|c| c.id.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locate_uses_estimated_timeline() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("s");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("explainer.json"),
            r#"{"format":"xp/1","slug":"s","title":"T","chapters":[
              {"id":"a","title":"A","cues":[{"id":"a-1","text":"hi"}]},
              {"id":"b","title":"B","cues":[{"id":"b-1","text":"bye"}]}]}"#,
        )
        .unwrap();
        let pkg = Package::load(&d).unwrap();
        let tl = timeline_or_estimate(&pkg);
        // Each cue: 1 s minimum speech + 0.35 gap.
        assert_eq!(locate(&tl, 0.5), (Some("a-1".into()), Some("a".into())));
        assert_eq!(locate(&tl, 1.5), (Some("b-1".into()), Some("b".into())));
        assert_eq!(locate(&tl, 99.0), (Some("b-1".into()), Some("b".into())));
    }

    #[test]
    fn merge_prefers_newer() {
        let n = |id: &str, text: &str, t: f64| Note {
            id: id.into(), t, cue: None, chapter: None, text: text.into(), created: 0, resolved: false,
        };
        let base = NotesFile { version: 1, notes: vec![n("n-1", "old", 1.0), n("n-2", "lib", 5.0)] };
        let newer = NotesFile { version: 1, notes: vec![n("n-1", "new", 1.0), n("n-3", "ws", 2.0)] };
        let m = NotesFile::merged(&base, &newer);
        let texts: Vec<_> = m.notes.iter().map(|n| n.text.as_str()).collect();
        assert_eq!(texts, vec!["new", "ws", "lib"]);
    }
}
