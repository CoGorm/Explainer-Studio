//! `explainer.json` types (format `xp/1` and `xp/legacy-html`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const FORMAT_V1: &str = "xp/1";
pub const FORMAT_LEGACY: &str = "xp/legacy-html";
pub const DEFAULT_GAP_AFTER: f64 = 0.35;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    /// `xp/1` for runtime packages, `xp/legacy-html` for wrapped single-file explainers.
    pub format: String,
    /// Scene runtime major version. Only "1" exists.
    #[serde(default = "default_runtime")]
    pub runtime: String,
    /// Lowercase id, `[a-z0-9-]+`, matching the folder name.
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub audience: String,
    #[serde(default)]
    pub voice: Voice,
    #[serde(default)]
    pub stage: Stage,
    #[serde(default)]
    pub chapters: Vec<Chapter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quiz: Vec<QuizItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy: Option<Legacy>,
}

fn default_runtime() -> String {
    "1".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Voice {
    #[serde(default = "default_engine")]
    pub engine: String,
    #[serde(default = "default_voice")]
    pub voice: String,
    #[serde(default = "default_pace")]
    pub pace: f64,
}

fn default_engine() -> String {
    "kokoro".into()
}
fn default_voice() -> String {
    "af_heart".into()
}
fn default_pace() -> f64 {
    1.0
}

impl Default for Voice {
    fn default() -> Self {
        Voice { engine: default_engine(), voice: default_voice(), pace: default_pace() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stage {
    #[serde(default = "default_aspect")]
    pub aspect: String,
    #[serde(default = "default_background")]
    pub background: String,
}

fn default_aspect() -> String {
    "16:9".into()
}
fn default_background() -> String {
    "theme".into()
}

impl Default for Stage {
    fn default() -> Self {
        Stage { aspect: default_aspect(), background: default_background() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    /// What the viewer should understand after this chapter (used by reviewers).
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub cues: Vec<Cue>,
    /// Optional pause at the end of the chapter: a quick question or a "try it" moment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<Checkpoint>,
}

/// An end-of-chapter checkpoint. The player pauses when playback reaches the
/// chapter's end and shows it; the viewer answers (or skips) and playback goes on.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Checkpoint {
    /// `quiz`: a multiple-choice question. `try`: the scene takes pointer input
    /// (the chapter module defines `tryIt`) and the viewer does the task.
    pub kind: CheckpointKind,
    /// The question (quiz) or the task (try), one or two short sentences.
    pub prompt: String,
    /// Quiz only: 2 to 5 answer choices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// Quiz only: index of the correct choice (from 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<usize>,
    /// Shown after the viewer answers or finishes: why the answer is right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explain: Option<String>,
    /// Try only: a hint the viewer can reveal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CheckpointKind {
    Quiz,
    Try,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cue {
    pub id: String,
    /// Caption text. Also the TTS text unless `say` is set.
    pub text: String,
    /// Optional TTS text (spelled-out acronyms etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub say: Option<String>,
    /// Silence after the speech, seconds. Default 0.35.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_after: Option<f64>,
    /// Minimum cue length in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_dur: Option<f64>,
    /// Note to the animator; not rendered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual: Option<String>,
}

impl Cue {
    pub fn speech_text(&self) -> &str {
        self.say.as_deref().unwrap_or(&self.text)
    }
    pub fn gap(&self) -> f64 {
        self.gap_after.unwrap_or(DEFAULT_GAP_AFTER)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct QuizItem {
    pub q: String,
    pub a: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Legacy {
    pub entry: String,
}

impl Manifest {
    pub fn is_legacy(&self) -> bool {
        self.format == FORMAT_LEGACY
    }

    pub fn cues(&self) -> impl Iterator<Item = (&Chapter, &Cue)> {
        self.chapters.iter().flat_map(|ch| ch.cues.iter().map(move |c| (ch, c)))
    }

    pub fn cue_count(&self) -> usize {
        self.chapters.iter().map(|c| c.cues.len()).sum()
    }
}

/// JSON Schema for `explainer.json`, generated from these types.
pub fn manifest_schema() -> serde_json::Value {
    let schema = schemars::schema_for!(Manifest);
    serde_json::to_value(schema).expect("schema serializes")
}

/// `[a-z0-9-]+`, not starting or ending with `-`.
pub fn is_valid_id(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
