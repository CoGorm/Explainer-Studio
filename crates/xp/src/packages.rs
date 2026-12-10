//! Package management commands: publish, list, info, pack, import, import-legacy.

use crate::report;
use anyhow::{bail, Context, Result};
use serde_json::json;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use xp_core::library::LibraryIndex;
use xp_core::notes::{NotesFile, NOTES_FILE};
use xp_core::progress::Progress;
use xp_core::{list_packages, Locations, Package, MANIFEST_FILE};
use xp_validate::{validate_dir, ValidateOptions};

/// Package file extension for `xp pack`.
const PACK_EXT: &str = "xpkg";

/// Resolve a package argument to a directory without parsing the manifest, so validation
/// can report a broken explainer.json instead of failing to load it.
pub fn resolve_dir(locs: &Locations, arg: &str) -> Result<PathBuf> {
    let p = Path::new(arg);
    if p.join(MANIFEST_FILE).is_file() {
        return Ok(p.to_path_buf());
    }
    for base in [&locs.workspace, &locs.library] {
        let d = base.join(arg);
        if d.join(MANIFEST_FILE).is_file() {
            return Ok(d);
        }
    }
    bail!(
        "no package '{arg}' (looked for a path, then {} and {})",
        locs.workspace.display(),
        locs.library.display()
    )
}

fn validate_opts(locs: &Locations, require_build: bool) -> ValidateOptions {
    ValidateOptions { chapter: None, shared_lexicon: locs.shared_lexicon(), require_build }
}

/// Validate `dir` and print the report when there is something to say. Returns whether to proceed.
fn gate(name: &str, dir: &Path, opts: &ValidateOptions, force: bool) -> bool {
    let rep = validate_dir(dir, opts);
    if !rep.errors.is_empty() || !rep.warnings.is_empty() {
        report::print_validation(name, &rep);
    }
    if !rep.ok && !force {
        eprintln!("refusing because validation failed (use --force to override)");
        return false;
    }
    true
}

pub fn publish(locs: &Locations, arg: &str, force: bool) -> Result<ExitCode> {
    let dir = resolve_dir(locs, arg)?;
    let legacy = Package::load(&dir).map(|p| p.manifest.is_legacy()).unwrap_or(false);
    if !gate(arg, &dir, &validate_opts(locs, !legacy), force) {
        return Ok(ExitCode::FAILURE);
    }
    let pkg = Package::load(&dir)?;
    let dst = locs.library.join(pkg.slug());
    if same_dir(&dir, &dst) {
        println!("{} is already the library copy", dst.display());
        return Ok(ExitCode::SUCCESS);
    }
    // notes.json is review feedback, not authored content: keep the library copy's notes
    // (merged with any the workspace copy has; the workspace version wins per note id).
    let lib_notes = if dst.join(NOTES_FILE).is_file() { Some(NotesFile::load(&dst)?) } else { None };
    xp_core::install_dir(&dir, &dst)?;
    if let Some(lib) = lib_notes {
        let own = NotesFile::load(&dst).unwrap_or_default();
        NotesFile::merged(&lib, &own).save(&dst)?;
    }
    println!("published {} -> {}", pkg.slug(), dst.display());
    Ok(ExitCode::SUCCESS)
}

fn same_dir(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
}

pub fn list(locs: &Locations, json: bool) -> Result<()> {
    let mut all = Vec::new();
    let index = LibraryIndex::load(&locs.library).unwrap_or_default();
    for (base, source) in [(&locs.library, "library"), (&locs.workspace, "workspace")] {
        all.extend(list_packages(base).iter().map(|p| {
            let mut s = p.summary(source);
            s.folder = index.folder_of(&s.slug).to_string();
            s
        }));
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&all)?);
        return Ok(());
    }
    if all.is_empty() {
        println!("no packages in {} or {}", locs.library.display(), locs.workspace.display());
    }
    for s in all {
        let dur = s.duration.map_or_else(|| "not built".to_string(), format_duration);
        let folder = if s.folder.is_empty() { "/".to_string() } else { s.folder.clone() };
        println!("{:<28} {:<10} {:>9}  {:<20} {}", s.slug, s.source, dur, folder, s.title);
    }
    Ok(())
}

fn format_duration(secs: f64) -> String {
    let s = secs.round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn info(locs: &Locations, arg: &str, json: bool) -> Result<()> {
    let pkg = locs.resolve(arg)?;
    let source = if pkg.dir.starts_with(&locs.library) { "library" } else { "workspace" };
    let summary = pkg.summary(source);
    let tl = pkg.timeline()?;
    let fresh = pkg.timeline_fresh(locs.shared_lexicon().as_deref()).unwrap_or(false);
    let m = &pkg.manifest;
    let chapters: Vec<_> = m
        .chapters
        .iter()
        .map(|ch| {
            let t = tl.as_ref().and_then(|t| t.chapters.iter().find(|c| c.id == ch.id));
            json!({ "id": ch.id, "title": ch.title, "cues": ch.cues.len(),
                    "start": t.map(|t| t.start), "end": t.map(|t| t.end) })
        })
        .collect();
    if json {
        let v = json!({
            "summary": summary, "dir": pkg.dir, "audience": m.audience, "voice": m.voice,
            "cues": m.cue_count(), "built": tl.is_some(), "fresh": fresh, "chapters": chapters,
        });
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    println!("{} ({})", m.title, m.slug);
    println!("  format:   {}", m.format);
    println!("  dir:      {}", pkg.dir.display());
    if !m.summary.is_empty() {
        println!("  summary:  {}", m.summary);
    }
    println!("  voice:    {} / {} (pace {})", m.voice.engine, m.voice.voice, m.voice.pace);
    let built = match (&tl, fresh) {
        (None, _) => "not built".to_string(),
        (Some(t), true) => format!("{} (fresh)", format_duration(t.duration)),
        (Some(t), false) => format!("{} (stale, rebuild)", format_duration(t.duration)),
    };
    println!("  timeline: {built}");
    println!("  chapters: {}, cues: {}", m.chapters.len(), m.cue_count());
    for ch in &m.chapters {
        println!("    {:<20} {:>3} cues  {}", ch.id, ch.cues.len(), ch.title);
    }
    Ok(())
}

/// `xp move <slug> <folder>`: assign a library folder (`""` = root).
pub fn move_to_folder(locs: &Locations, slug: &str, folder: &str) -> Result<()> {
    if !xp_core::is_valid_id(slug) {
        bail!("slug must match [a-z0-9-]+ (got '{slug}')");
    }
    let exists = [&locs.library, &locs.workspace].iter().any(|b| b.join(slug).join(MANIFEST_FILE).is_file());
    if !exists {
        bail!("no package '{slug}' in {} or {}", locs.library.display(), locs.workspace.display());
    }
    let mut ix = LibraryIndex::load(&locs.library)?;
    let f = ix.set_folder(slug, folder)?;
    ix.save(&locs.library)?;
    if f.is_empty() {
        println!("moved {slug} to the top level");
    } else {
        println!("moved {slug} to {f}");
    }
    Ok(())
}

/// `xp progress`: print `slug:` and `XP-PROGRESS` lines and log the step in the run log.
pub fn progress(
    locs: &Locations,
    slug: &str,
    stage: &str,
    done: Option<u64>,
    total: Option<u64>,
    message: Option<String>,
) -> Result<()> {
    if !xp_core::is_valid_id(slug) {
        bail!("slug must match [a-z0-9-]+ (got '{slug}')");
    }
    if done.is_some() != total.is_some() {
        bail!("--done and --total go together");
    }
    let p = Progress { stage: Some(stage.to_string()), done, total, message: message.clone() };
    println!("slug: {slug}");
    println!("{}", p.line());
    // Log into the run log only when the package exists (so `xp new` can still create it).
    let pkg = locs.workspace.join(slug);
    if pkg.is_dir() {
        let log = pkg.join(".xp").join("run.md");
        std::fs::create_dir_all(log.parent().context("run log dir")?)?;
        let mut line = format!("- progress {}: {stage}", xp_core::util::now_secs());
        if let (Some(d), Some(t)) = (done, total) {
            line.push_str(&format!(" ({d}/{t})"));
        }
        if let Some(m) = message {
            line.push_str(&format!(" - {m}"));
        }
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&log)?;
        writeln!(f, "{line}")?;
    }
    Ok(())
}

/// Package-relative files to pack: everything except top-level dot entries and notes.json.
fn pack_entries(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    let walk = walkdir::WalkDir::new(dir).min_depth(1).sort_by_file_name().into_iter();
    for e in walk.filter_entry(|e| e.depth() != 1 || !e.file_name().to_string_lossy().starts_with('.')) {
        let e = e?;
        if e.file_type().is_file() {
            let rel = e.path().strip_prefix(dir)?.to_string_lossy().replace('\\', "/");
            if rel == NOTES_FILE {
                continue;
            }
            out.push((rel, e.path().to_path_buf()));
        }
    }
    Ok(out)
}

pub fn pack(locs: &Locations, arg: &str, output: Option<PathBuf>) -> Result<()> {
    let pkg = locs.resolve(arg)?;
    let out = output.unwrap_or_else(|| PathBuf::from(format!("{}.{PACK_EXT}", pkg.slug())));
    let file = File::create(&out).with_context(|| format!("creating {}", out.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let entries = pack_entries(&pkg.dir)?;
    for (rel, path) in &entries {
        zip.start_file(rel.as_str(), opts)?;
        let mut buf = Vec::new();
        File::open(path)?.read_to_end(&mut buf)?;
        zip.write_all(&buf)?;
    }
    zip.finish()?;
    println!("packed {} files -> {}", entries.len(), out.display());
    Ok(())
}

/// Extract a zip into `dest`, rejecting entries that would escape it.
fn unzip(file: &Path, dest: &Path) -> Result<()> {
    let f = File::open(file).with_context(|| format!("opening {}", file.display()))?;
    let mut zip = zip::ZipArchive::new(f).with_context(|| format!("{} is not a zip file", file.display()))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            bail!("unsafe path in archive: {}", entry.name());
        };
        let target = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&target)?;
        } else {
            if let Some(p) = target.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::io::copy(&mut entry, &mut File::create(&target)?)?;
        }
    }
    Ok(())
}

/// The package root inside an extracted archive: the top level, or its single subfolder.
fn find_root(dir: &Path) -> Result<PathBuf> {
    if dir.join(MANIFEST_FILE).is_file() {
        return Ok(dir.to_path_buf());
    }
    let subdirs: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join(MANIFEST_FILE).is_file())
        .collect();
    match subdirs.as_slice() {
        [one] => Ok(one.clone()),
        _ => bail!("no {MANIFEST_FILE} found in the archive"),
    }
}

pub fn import(locs: &Locations, source: &Path, force: bool) -> Result<ExitCode> {
    let tmp;
    let dir = if source.is_dir() {
        source.to_path_buf()
    } else {
        tmp = tempfile::tempdir()?;
        let extracted = tmp.path().join("extracted");
        unzip(source, &extracted)?;
        let root = find_root(&extracted)?;
        // The archive's folder name is arbitrary: rename it after the slug so the
        // slug/folder check is meaningful.
        match Package::load(&root) {
            Ok(p) if xp_core::is_valid_id(p.slug()) => {
                let named = tmp.path().join(p.slug());
                std::fs::rename(&root, &named)?;
                named
            }
            _ => root,
        }
    };
    let opts = validate_opts(locs, false);
    let name = source.display().to_string();
    if !gate(&name, &dir, &opts, force) {
        return Ok(ExitCode::FAILURE);
    }
    let pkg = Package::load(&dir)?;
    if !xp_core::is_valid_id(pkg.slug()) {
        bail!("invalid slug '{}'", pkg.slug());
    }
    let dst = locs.library.join(pkg.slug());
    xp_core::install_dir(&dir, &dst)?;
    println!("imported {} -> {}", pkg.slug(), dst.display());
    Ok(ExitCode::SUCCESS)
}

pub fn import_legacy(locs: &Locations, html: &Path, slug: &str, title: &str, force: bool) -> Result<()> {
    if !xp_core::is_valid_id(slug) {
        bail!("slug must match [a-z0-9-]+ (got '{slug}')");
    }
    if !html.is_file() {
        bail!("{} is not a file", html.display());
    }
    let dst = locs.library.join(slug);
    if dst.exists() && !force {
        bail!("{} already exists (use --force to replace it)", dst.display());
    }
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join(slug);
    std::fs::create_dir_all(&dir)?;
    let manifest = json!({
        "format": xp_core::FORMAT_LEGACY,
        "runtime": "1",
        "slug": slug,
        "title": title,
        "summary": "",
        "chapters": [],
        "legacy": { "entry": "index.html" }
    });
    std::fs::write(dir.join(MANIFEST_FILE), serde_json::to_string_pretty(&manifest)? + "\n")?;
    std::fs::copy(html, dir.join("index.html")).with_context(|| format!("copying {}", html.display()))?;
    let rep = validate_dir(&dir, &validate_opts(locs, false));
    if !rep.ok {
        report::print_validation(slug, &rep);
        bail!("the generated legacy package does not validate");
    }
    xp_core::install_dir(&dir, &dst)?;
    println!("imported legacy explainer {slug} -> {}", dst.display());
    Ok(())
}
