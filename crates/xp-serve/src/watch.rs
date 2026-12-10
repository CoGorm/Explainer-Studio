//! File watcher: maps changes under the library/workspace roots to package slugs.

use notify::{RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};

/// How long to wait for more changes before announcing a batch.
pub const DEBOUNCE: Duration = Duration::from_millis(300);

/// Keeps the OS watcher alive; dropping it stops watching (the debounce task then ends).
pub struct WatchHandle {
    _watcher: notify::RecommendedWatcher,
}

/// The slug a changed path belongs to, if any.
pub fn slug_for(path: &Path, roots: &[(PathBuf, Option<PathBuf>)]) -> Option<String> {
    for (root, canon) in roots {
        let rel = path
            .strip_prefix(root)
            .ok()
            .or_else(|| canon.as_ref().and_then(|c| path.strip_prefix(c).ok()));
        let Some(rel) = rel else { continue };
        let mut comps = rel.components();
        let first = match comps.next() {
            Some(Component::Normal(s)) => s.to_string_lossy().to_string(),
            _ => return None,
        };
        // Ignore dot entries anywhere below the root: `.xp` scratch, `.slug.tmp-123`, editor temp files.
        let rest: Vec<String> = comps.map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
        let hidden = first.starts_with('.') || rest.iter().any(|c| c.starts_with('.'));
        // notes.json changes are announced by the API as `event: notes`.
        let notes = rest.len() == 1 && rest[0] == xp_core::notes::NOTES_FILE;
        if hidden || notes || !xp_core::is_valid_id(&first) {
            return None;
        }
        return Some(first);
    }
    None
}

/// Is `path` a root's library index (`<root>/.xp/library.json`)?
fn is_library_index(path: &Path, roots: &[(PathBuf, Option<PathBuf>)]) -> bool {
    roots.iter().any(|(root, canon)| {
        let ix = root.join(xp_core::library::LIBRARY_INDEX);
        path == ix || canon.as_ref().is_some_and(|c| path == c.join(xp_core::library::LIBRARY_INDEX))
    })
}

/// Watch `roots` recursively (creating them if missing) and broadcast debounced, sorted slug
/// lists on `tx`. Must be called inside a tokio runtime.
pub fn start(roots: &[PathBuf], tx: broadcast::Sender<Vec<String>>) -> anyhow::Result<WatchHandle> {
    let (raw_tx, mut raw_rx) = mpsc::unbounded_channel::<Vec<PathBuf>>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            if !ev.kind.is_access() {
                let _ = raw_tx.send(ev.paths);
            }
        }
    })?;
    let mut keyed = Vec::new();
    for r in roots {
        std::fs::create_dir_all(r)?;
        watcher.watch(r, RecursiveMode::Recursive)?;
        let canon = std::fs::canonicalize(r).ok().filter(|c| c != r);
        keyed.push((r.clone(), canon));
    }
    tokio::spawn(async move {
        while let Some(paths) = raw_rx.recv().await {
            let mut slugs = BTreeSet::new();
            slugs.extend(paths.iter().filter_map(|p| slug_for(p, &keyed)));
            // A folder change (e.g. `xp move`) is announced with an empty slug list.
            let mut index = paths.iter().any(|p| is_library_index(p, &keyed));
            // Collect everything that arrives within the debounce window.
            let deadline = tokio::time::Instant::now() + DEBOUNCE;
            loop {
                match tokio::time::timeout_at(deadline, raw_rx.recv()).await {
                    Ok(Some(paths)) => {
                        slugs.extend(paths.iter().filter_map(|p| slug_for(p, &keyed)));
                        index |= paths.iter().any(|p| is_library_index(p, &keyed));
                    }
                    Ok(None) => return,
                    Err(_) => break,
                }
            }
            if !slugs.is_empty() || index {
                let _ = tx.send(slugs.into_iter().collect());
            }
        }
    });
    Ok(WatchHandle { _watcher: watcher })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_paths() {
        let roots = vec![(PathBuf::from("/lib"), None)];
        assert_eq!(slug_for(Path::new("/lib/demo/scene/a.js"), &roots), Some("demo".into()));
        assert_eq!(slug_for(Path::new("/lib/demo"), &roots), Some("demo".into()));
        assert_eq!(slug_for(Path::new("/lib/demo/.xp/x"), &roots), None);
        assert_eq!(slug_for(Path::new("/lib/demo/notes.json"), &roots), None);
        assert_eq!(slug_for(Path::new("/lib/demo/scene/notes.json"), &roots), Some("demo".into()));
        assert!(is_library_index(Path::new("/lib/.xp/library.json"), &roots));
        assert!(!is_library_index(Path::new("/lib/demo/.xp/library.json"), &roots));
        assert_eq!(slug_for(Path::new("/lib/.demo.tmp-1/x"), &roots), None);
        assert_eq!(slug_for(Path::new("/lib"), &roots), None);
        assert_eq!(slug_for(Path::new("/other/demo"), &roots), None);
    }
}
