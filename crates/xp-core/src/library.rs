//! Library organisation: folders, stored in `<library>/.xp/library.json` (CONTRACT section 9).

use crate::util::write_json_atomic;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const LIBRARY_INDEX: &str = ".xp/library.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LibraryItem {
    #[serde(default)]
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryIndex {
    pub version: u32,
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub items: BTreeMap<String, LibraryItem>,
}

impl Default for LibraryIndex {
    fn default() -> Self {
        LibraryIndex { version: 1, folders: Vec::new(), items: BTreeMap::new() }
    }
}

/// Path of the index file for a library directory.
pub fn index_path(library: &Path) -> PathBuf {
    library.join(LIBRARY_INDEX)
}

/// Normalise a folder path: trims spaces and outer slashes; `""` is the root.
/// Rejects empty segments, `.`/`..`, backslashes and control characters.
pub fn normalize_folder(path: &str) -> Result<String> {
    let p = path.trim().trim_matches('/');
    if p.is_empty() {
        return Ok(String::new());
    }
    if p.chars().count() > 200 {
        bail!("folder path is too long");
    }
    let mut segs = Vec::new();
    for s in p.split('/') {
        let s = s.trim();
        if s.is_empty() || s == "." || s == ".." || s.contains('\\') || s.chars().any(char::is_control) {
            bail!("invalid folder path '{path}'");
        }
        segs.push(s);
    }
    Ok(segs.join("/"))
}

/// `"a/b/c"` -> `["a", "a/b", "a/b/c"]`.
fn with_parents(folder: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for s in folder.split('/').filter(|s| !s.is_empty()) {
        if !cur.is_empty() {
            cur.push('/');
        }
        cur.push_str(s);
        out.push(cur.clone());
    }
    out
}

fn parent_of(folder: &str) -> &str {
    folder.rsplit_once('/').map(|(p, _)| p).unwrap_or("")
}

/// Is `f` equal to `root` or inside it?
fn within(f: &str, root: &str) -> bool {
    f == root || f.strip_prefix(root).is_some_and(|rest| rest.starts_with('/'))
}

/// `f` (within `old`) moved under `new`.
fn reparent(f: &str, old: &str, new: &str) -> String {
    let rest = f[old.len()..].trim_start_matches('/');
    match (new.is_empty(), rest.is_empty()) {
        (true, _) => rest.to_string(),
        (false, true) => new.to_string(),
        (false, false) => format!("{new}/{rest}"),
    }
}

impl LibraryIndex {
    /// Load the index of `library` (an empty index if the file does not exist).
    pub fn load(library: &Path) -> Result<Self> {
        let p = index_path(library);
        match std::fs::read_to_string(&p) {
            Ok(text) => serde_json::from_str(&text).with_context(|| format!("parsing {}", p.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", p.display())),
        }
    }

    pub fn save(&self, library: &Path) -> Result<()> {
        write_json_atomic(&index_path(library), self)
    }

    /// The folder of `slug` (`""` = root).
    pub fn folder_of(&self, slug: &str) -> &str {
        self.items.get(slug).map(|i| i.folder.as_str()).unwrap_or("")
    }

    /// All folders, sorted, including implicit parents of stored and assigned folders.
    pub fn all_folders(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for f in self.folders.iter().chain(self.items.values().map(|i| &i.folder)) {
            set.extend(with_parents(f));
        }
        set.into_iter().collect()
    }

    /// Create an empty folder (and remember it so it persists while empty).
    pub fn create_folder(&mut self, path: &str) -> Result<String> {
        let f = normalize_folder(path)?;
        if f.is_empty() {
            bail!("folder path is empty");
        }
        if !self.folders.contains(&f) {
            self.folders.push(f.clone());
            self.folders.sort();
        }
        Ok(f)
    }

    /// Put `slug` in `folder` (`""` moves it to the root). Returns the normalised folder.
    pub fn set_folder(&mut self, slug: &str, folder: &str) -> Result<String> {
        let f = normalize_folder(folder)?;
        if f.is_empty() {
            self.items.remove(slug);
        } else {
            self.items.insert(slug.to_string(), LibraryItem { folder: f.clone() });
        }
        Ok(f)
    }

    /// Remove a folder: its items and subfolders move up to its parent.
    /// Returns the slugs that moved; errors if the folder does not exist.
    pub fn delete_folder(&mut self, path: &str) -> Result<Vec<String>> {
        let f = normalize_folder(path)?;
        if f.is_empty() {
            bail!("cannot delete the root folder");
        }
        if !self.all_folders().contains(&f) {
            bail!("no folder '{f}'");
        }
        let parent = parent_of(&f).to_string();
        let mut folders: BTreeSet<String> = BTreeSet::new();
        for g in &self.folders {
            if within(g, &f) {
                let r = reparent(g, &f, &parent);
                if !r.is_empty() {
                    folders.insert(r);
                }
            } else {
                folders.insert(g.clone());
            }
        }
        // Keep the parent visible even if it becomes empty.
        if !parent.is_empty() {
            folders.insert(parent.clone());
        }
        self.folders = folders.into_iter().collect();
        let mut moved = Vec::new();
        let slugs: Vec<String> = self.items.keys().cloned().collect();
        for slug in slugs {
            let cur = self.items[&slug].folder.clone();
            if within(&cur, &f) {
                let r = reparent(&cur, &f, &parent);
                moved.push(slug.clone());
                if r.is_empty() {
                    self.items.remove(&slug);
                } else {
                    self.items.insert(slug, LibraryItem { folder: r });
                }
            }
        }
        Ok(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(normalize_folder(" /Net / Protocols/ ").unwrap(), "Net/Protocols");
        assert_eq!(normalize_folder("").unwrap(), "");
        assert!(normalize_folder("a//b").is_err());
        assert!(normalize_folder("a/../b").is_err());
        assert!(normalize_folder("a\\b").is_err());
    }

    #[test]
    fn folders_and_items() {
        let t = tempfile::tempdir().unwrap();
        let mut ix = LibraryIndex::load(t.path()).unwrap();
        ix.create_folder("Hardware").unwrap();
        ix.set_folder("tcp", "Networking/Protocols").unwrap();
        assert_eq!(ix.all_folders(), vec!["Hardware", "Networking", "Networking/Protocols"]);
        ix.save(t.path()).unwrap();
        let mut ix = LibraryIndex::load(t.path()).unwrap();
        assert_eq!(ix.folder_of("tcp"), "Networking/Protocols");
        assert_eq!(ix.folder_of("other"), "");

        ix.create_folder("Networking/Protocols/Old").unwrap();
        let moved = ix.delete_folder("Networking/Protocols").unwrap();
        assert_eq!(moved, vec!["tcp"]);
        assert_eq!(ix.folder_of("tcp"), "Networking");
        assert_eq!(ix.all_folders(), vec!["Hardware", "Networking", "Networking/Old"]);
        ix.delete_folder("Networking").unwrap();
        assert_eq!(ix.folder_of("tcp"), "");
        assert_eq!(ix.all_folders(), vec!["Hardware", "Old"]);
        assert!(ix.delete_folder("Nope").is_err());
        ix.set_folder("tcp", "").unwrap();
        assert!(ix.items.is_empty());
    }
}
