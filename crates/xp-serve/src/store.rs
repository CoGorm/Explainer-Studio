//! Shared on-disk state used by the handlers and the job runner: package lookup, the library
//! index (folders), notes, settings, and the typed event channels.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio::sync::broadcast;
use xp_core::library::LibraryIndex;
use xp_core::notes::NotesFile;
use xp_core::MANIFEST_FILE;

/// Events other than `library` (which keeps its own `Vec<String>` channel for the watcher).
#[derive(Debug, Clone)]
pub enum ServerEvent {
    /// `event: notes`, `data: {"slug": ...}`
    Notes { slug: String },
    /// `event: job`, `data: <job object>`
    Job(serde_json::Value),
}

impl ServerEvent {
    pub fn name(&self) -> &'static str {
        match self {
            ServerEvent::Notes { .. } => "notes",
            ServerEvent::Job(_) => "job",
        }
    }

    pub fn data(&self) -> String {
        match self {
            ServerEvent::Notes { slug } => serde_json::json!({ "slug": slug }).to_string(),
            ServerEvent::Job(v) => v.to_string(),
        }
    }
}

pub(crate) struct Store {
    pub library: PathBuf,
    pub workspace: Option<PathBuf>,
    pub root: Option<PathBuf>,
    pub config_dir: PathBuf,
    pub library_events: broadcast::Sender<Vec<String>>,
    pub app_events: broadcast::Sender<ServerEvent>,
    /// Serialises read-modify-write of `<library>/.xp/library.json`.
    pub index_lock: Mutex<()>,
    /// Serialises read-modify-write of `notes.json` files.
    pub notes_lock: Mutex<()>,
    /// Serialises read-modify-write of `gui.json`.
    pub settings_lock: Mutex<()>,
}

impl Store {
    /// Package roots in lookup order (workspace first).
    pub fn roots(&self) -> Vec<(PathBuf, &'static str)> {
        let mut v = Vec::new();
        if let Some(w) = &self.workspace {
            v.push((w.clone(), "workspace"));
        }
        v.push((self.library.clone(), "library"));
        v
    }

    pub fn find_package_dir(&self, slug: &str) -> Option<(PathBuf, &'static str)> {
        if !xp_core::is_valid_id(slug) {
            return None;
        }
        self.roots()
            .into_iter()
            .map(|(r, src)| (r.join(slug), src))
            .find(|(d, _)| d.join(MANIFEST_FILE).is_file())
    }

    pub fn shared_lexicon(&self) -> Option<PathBuf> {
        self.root.as_ref().map(|r| r.join("tts").join("lexicon.json")).filter(|p| p.is_file())
    }

    /// Where jobs.json and job logs live: `<workspace>/.xp`, or `<library>/.xp` without a workspace.
    pub fn state_dir(&self) -> PathBuf {
        self.workspace.as_ref().unwrap_or(&self.library).join(".xp")
    }

    pub fn library_changed(&self, slugs: Vec<String>) {
        let _ = self.library_events.send(slugs);
    }

    pub fn emit(&self, ev: ServerEvent) {
        let _ = self.app_events.send(ev);
    }

    /// Read-modify-write the library index under its lock.
    pub fn with_index<T>(
        &self,
        f: impl FnOnce(&mut LibraryIndex) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let _g = self.index_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut ix = LibraryIndex::load(&self.library)?;
        let out = f(&mut ix)?;
        ix.save(&self.library)?;
        Ok(out)
    }

    pub fn index(&self) -> LibraryIndex {
        let _g = self.index_lock.lock().unwrap_or_else(|e| e.into_inner());
        LibraryIndex::load(&self.library).unwrap_or_default()
    }

    /// Read-modify-write a package's notes under the notes lock.
    pub fn with_notes<T>(
        &self,
        dir: &Path,
        f: impl FnOnce(&mut NotesFile) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let _g = self.notes_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut notes = NotesFile::load(dir)?;
        let out = f(&mut notes)?;
        notes.save(dir)?;
        Ok(out)
    }

    pub fn settings_path(&self) -> PathBuf {
        self.config_dir.join("gui.json")
    }
}

/// JSON value of anything serialisable (Null on failure).
pub(crate) fn to_value<T: Serialize>(v: &T) -> serde_json::Value {
    serde_json::to_value(v).unwrap_or(serde_json::Value::Null)
}
