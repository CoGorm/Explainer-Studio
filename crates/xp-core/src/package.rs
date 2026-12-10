//! A package on disk, and where packages live.

use crate::lexicon::Lexicon;
use crate::manifest::Manifest;
use crate::timeline::{narration_hash, Timeline};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MANIFEST_FILE: &str = "explainer.json";
pub const TIMELINE_FILE: &str = "timeline.json";
pub const LEXICON_FILE: &str = "lexicon.json";
pub const BUILD_FILE: &str = "build.json";

#[derive(Debug, Clone)]
pub struct Package {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

impl Package {
    pub fn load(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        let manifest = read_manifest(&dir)?;
        Ok(Package { dir, manifest })
    }

    pub fn slug(&self) -> &str {
        &self.manifest.slug
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    pub fn timeline(&self) -> Result<Option<Timeline>> {
        let p = self.path(TIMELINE_FILE);
        if !p.is_file() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&p)?;
        Ok(Some(serde_json::from_str(&text).with_context(|| format!("parsing {}", p.display()))?))
    }

    /// Package lexicon merged over a shared one (e.g. `tts/lexicon.json`), resolved for the
    /// manifest's engine.
    pub fn lexicon(&self, shared: Option<&Path>) -> Result<Lexicon> {
        self.lexicon_for(shared, &self.manifest.voice.engine)
    }

    /// Package lexicon merged over a shared one, resolved for `engine`.
    pub fn lexicon_for(&self, shared: Option<&Path>, engine: &str) -> Result<Lexicon> {
        let own = self.path(LEXICON_FILE);
        let mut paths: Vec<&Path> = Vec::new();
        if let Some(s) = shared {
            paths.push(s);
        }
        paths.push(&own);
        Lexicon::load_for(&paths, Some(engine))
    }

    /// Is `timeline.json` present and built from the current text and voice?
    pub fn timeline_fresh(&self, shared_lex: Option<&Path>) -> Result<bool> {
        let Some(tl) = self.timeline()? else { return Ok(false) };
        // The build may override the voice (e.g. --draft); build.json records the voice used.
        let voice = self.built_voice().unwrap_or_else(|| self.manifest.voice.clone());
        let lex = self.lexicon_for(shared_lex, &voice.engine)?;
        Ok(tl.hash == narration_hash(&self.manifest, &voice, &lex))
    }

    pub fn built_voice(&self) -> Option<crate::manifest::Voice> {
        let text = std::fs::read_to_string(self.path(BUILD_FILE)).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        serde_json::from_value(v.get("voice")?.clone()).ok()
    }

    pub fn summary(&self, source: &str) -> PackageSummary {
        let tl = self.timeline().ok().flatten();
        let updated = newest_mtime(&self.dir);
        PackageSummary {
            slug: self.manifest.slug.clone(),
            title: self.manifest.title.clone(),
            summary: self.manifest.summary.clone(),
            format: self.manifest.format.clone(),
            duration: tl.map(|t| t.duration),
            chapters: self.manifest.chapters.len(),
            updated,
            source: source.to_string(),
            folder: String::new(),
        }
    }
}

pub fn read_manifest(dir: &Path) -> Result<Manifest> {
    let p = dir.join(MANIFEST_FILE);
    let text = std::fs::read_to_string(&p).with_context(|| format!("reading {}", p.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", p.display()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageSummary {
    pub slug: String,
    pub title: String,
    pub summary: String,
    pub format: String,
    pub duration: Option<f64>,
    pub chapters: usize,
    pub updated: u64,
    pub source: String,
    /// Library folder (`""` = root), from `<library>/.xp/library.json`.
    #[serde(default)]
    pub folder: String,
}

fn newest_mtime(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .filter_map(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .max()
        .unwrap_or(0)
}

/// Where things live on this machine.
#[derive(Debug, Clone)]
pub struct Locations {
    pub library: PathBuf,
    pub workspace: PathBuf,
    /// Repo root holding `tts/engines`, if found.
    pub root: Option<PathBuf>,
}

impl Locations {
    pub fn from_env() -> Self {
        let library = std::env::var_os("XP_LIBRARY").map(PathBuf::from).unwrap_or_else(|| {
            dirs::data_local_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("explainers")
                .join("library")
        });
        let root = std::env::var_os("XP_ROOT").map(PathBuf::from).or_else(find_root);
        let workspace = std::env::var_os("XP_WORKSPACE").map(PathBuf::from).unwrap_or_else(|| {
            match &root {
                Some(r) => r.join("workspace"),
                None => PathBuf::from("workspace"),
            }
        });
        Locations { library, workspace, root }
    }

    pub fn engines_dir(&self) -> Option<PathBuf> {
        self.root.as_ref().map(|r| r.join("tts").join("engines"))
    }

    pub fn shared_lexicon(&self) -> Option<PathBuf> {
        self.root.as_ref().map(|r| r.join("tts").join("lexicon.json")).filter(|p| p.is_file())
    }

    /// Resolve a CLI package argument: an existing directory path, else a slug in the
    /// workspace, else a slug in the library.
    pub fn resolve(&self, arg: &str) -> Result<Package> {
        let p = Path::new(arg);
        if p.join(MANIFEST_FILE).is_file() {
            return Package::load(p);
        }
        for base in [&self.workspace, &self.library] {
            let d = base.join(arg);
            if d.join(MANIFEST_FILE).is_file() {
                return Package::load(d);
            }
        }
        bail!(
            "no package '{arg}' (looked for a path, then {} and {})",
            self.workspace.display(),
            self.library.display()
        )
    }
}

fn find_root() -> Option<PathBuf> {
    let mut starts = vec![];
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            starts.push(p.to_path_buf());
        }
    }
    for s in starts {
        let mut cur: Option<&Path> = Some(&s);
        while let Some(d) = cur {
            if d.join("tts").join("engines").is_dir() {
                return Some(d.to_path_buf());
            }
            cur = d.parent();
        }
    }
    None
}

/// List packages directly under `dir`.
pub fn list_packages(dir: &Path) -> Vec<Package> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.join(MANIFEST_FILE).is_file() {
            if let Ok(pkg) = Package::load(&p) {
                out.push(pkg);
            }
        }
    }
    out.sort_by(|a, b| a.manifest.slug.cmp(&b.manifest.slug));
    out
}

/// Recursively copy a directory, skipping dot-folders like `.xp` (scratch) at the top level.
pub fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in walkdir::WalkDir::new(src).min_depth(1) {
        let e = e?;
        let rel = e.path().strip_prefix(src)?;
        if rel.components().next().map_or(false, |c| c.as_os_str().to_string_lossy().starts_with('.'))
        {
            continue;
        }
        let target = dst.join(rel);
        if e.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if e.file_type().is_file() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(e.path(), &target)?;
        }
    }
    Ok(())
}

/// Replace `dst` with a copy of `src` atomically enough for a watcher: copy to a
/// sibling temp dir, then swap.
pub fn install_dir(src: &Path, dst: &Path) -> Result<()> {
    let parent = dst.parent().context("destination has no parent")?;
    std::fs::create_dir_all(parent)?;
    let name = dst.file_name().context("destination has no name")?.to_string_lossy();
    let tmp = parent.join(format!(".{name}.tmp-{}", std::process::id()));
    let old = parent.join(format!(".{name}.old-{}", std::process::id()));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp)?;
    }
    copy_dir(src, &tmp)?;
    if dst.exists() {
        std::fs::rename(dst, &old)?;
    }
    std::fs::rename(&tmp, dst)?;
    if old.exists() {
        std::fs::remove_dir_all(&old)?;
    }
    Ok(())
}
