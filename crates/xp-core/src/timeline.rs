//! `timeline.json`: real cue timings computed from measured speech lengths.

use crate::manifest::{Manifest, Voice};
use crate::lexicon::Lexicon;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    pub version: u32,
    pub duration: f64,
    pub hash: String,
    pub narration: Option<String>,
    pub cues: Vec<TimelineCue>,
    pub chapters: Vec<TimelineChapter>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineCue {
    pub id: String,
    pub chapter: String,
    pub start: f64,
    pub speech_end: f64,
    pub end: f64,
    pub audio: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineChapter {
    pub id: String,
    pub title: String,
    pub start: f64,
    pub end: f64,
}

/// Estimated speech length when no TTS is used (15 chars/second, min 1 s).
pub fn estimate_speech_seconds(text: &str, pace: f64) -> f64 {
    let chars = text.chars().count() as f64;
    let pace = if pace > 0.0 { pace } else { 1.0 };
    (chars / 15.0 / pace).max(1.0)
}

/// Total cue length given its speech length.
pub fn cue_length(speech: f64, gap_after: f64, min_dur: Option<f64>) -> f64 {
    let base = speech + gap_after;
    match min_dur {
        Some(m) if m > base => m,
        _ => base,
    }
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Build a timeline. `speech(cue_id)` returns the measured speech seconds;
/// `audio(cue_id)` returns the package-relative audio path, if any.
pub fn build_timeline(
    m: &Manifest,
    hash: &str,
    narration: Option<String>,
    mut speech: impl FnMut(&str) -> f64,
    mut audio: impl FnMut(&str) -> Option<String>,
) -> Timeline {
    let mut t = 0.0f64;
    let mut cues = Vec::new();
    let mut chapters = Vec::new();
    for ch in &m.chapters {
        let ch_start = t;
        for c in &ch.cues {
            let s = speech(&c.id).max(0.0);
            let len = cue_length(s, c.gap(), c.min_dur);
            cues.push(TimelineCue {
                id: c.id.clone(),
                chapter: ch.id.clone(),
                start: round3(t),
                speech_end: round3(t + s),
                end: round3(t + len),
                audio: audio(&c.id),
                text: c.text.clone(),
            });
            t = round3(t + len);
        }
        chapters.push(TimelineChapter {
            id: ch.id.clone(),
            title: ch.title.clone(),
            start: round3(ch_start),
            end: round3(t),
        });
    }
    Timeline { version: 1, duration: round3(t), hash: hash.to_string(), narration, cues, chapters }
}

/// Hash of everything that affects narration and timing. If this changes,
/// `timeline.json` is stale.
pub fn narration_hash(m: &Manifest, voice: &Voice, lex: &Lexicon) -> String {
    let mut h = Sha256::new();
    h.update(format!("{}|{}|{:.3}\n", voice.engine, voice.voice, voice.pace));
    for ch in &m.chapters {
        h.update(format!("ch:{}\n", ch.id));
        for c in &ch.cues {
            h.update(format!(
                "cue:{}|{}|{:.3}|{:?}\n",
                c.id,
                lex.apply(c.speech_text()),
                c.gap(),
                c.min_dur
            ));
        }
    }
    hex::encode(h.finalize())
}

/// Cache key for one clip: engine, voice, pace and the final TTS text.
pub fn clip_key(engine: &str, voice: &str, pace: f64, text: &str) -> String {
    let mut h = Sha256::new();
    h.update(format!("{engine}\0{voice}\0{pace:.3}\0{text}"));
    hex::encode(h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::*;

    fn sample() -> Manifest {
        serde_json::from_str(
            r#"{"format":"xp/1","slug":"s","title":"T","chapters":[
              {"id":"a","title":"A","cues":[{"id":"a-1","text":"hello"},{"id":"a-2","text":"x","minDur":5}]},
              {"id":"b","title":"B","cues":[{"id":"b-1","text":"bye","gapAfter":0}]}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn timeline_accumulates() {
        let m = sample();
        let tl = build_timeline(&m, "h", None, |_| 2.0, |_| None);
        assert_eq!(tl.cues[0].start, 0.0);
        assert_eq!(tl.cues[0].speech_end, 2.0);
        assert_eq!(tl.cues[0].end, 2.35);
        assert_eq!(tl.cues[1].start, 2.35);
        assert_eq!(tl.cues[1].end, 7.35); // minDur 5 wins over 2.35
        assert_eq!(tl.cues[2].end, 9.35);
        assert_eq!(tl.chapters[0].end, 7.35);
        assert_eq!(tl.chapters[1].start, 7.35);
        assert_eq!(tl.duration, 9.35);
    }

    #[test]
    fn hash_changes_with_text() {
        let mut m = sample();
        let lex = Lexicon::default();
        let h1 = narration_hash(&m, &m.voice.clone(), &lex);
        m.chapters[0].cues[0].text = "changed".into();
        let h2 = narration_hash(&m, &m.voice.clone(), &lex);
        assert_ne!(h1, h2);
    }

    #[test]
    fn estimate_is_sane() {
        assert_eq!(estimate_speech_seconds("", 1.0), 1.0);
        assert!((estimate_speech_seconds(&"a".repeat(30), 1.0) - 2.0).abs() < 1e-9);
    }
}
