//! Listing a folder's files for the command palette
//! (`specs/008-command-palette`).
//!
//! The walk uses the Search tab's rules: it reads directory entries and
//! nothing else, never enters `.git`, does not follow links, and skips
//! ignored files when asked.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use ignore::{WalkBuilder, WalkState};

/// Paths are handed over this many at a time.
const BATCH: usize = 512;

type Sink<'a> = &'a (dyn Fn(Vec<PathBuf>) + Sync);

/// One walker thread's paths not yet handed over; the rest goes on drop.
struct Batcher<'a> {
    paths: Vec<PathBuf>,
    batch: Sink<'a>,
    cancel: &'a AtomicBool,
}

impl Batcher<'_> {
    fn flush(&mut self) {
        if !self.paths.is_empty() && !self.cancel.load(Ordering::Relaxed) {
            (self.batch)(std::mem::take(&mut self.paths));
        }
    }
}

impl Drop for Batcher<'_> {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Walks `root` in parallel and calls `batch` with the paths of its files,
/// relative to `root`, in no particular order. Returns early once `cancel`
/// is set; nothing more is handed over after that.
pub fn list_files(root: &Path, hide_ignored: bool, cancel: &AtomicBool, batch: Sink<'_>) {
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .follow_links(false)
        .parents(false)
        .ignore(false)
        .git_ignore(hide_ignored)
        .git_exclude(hide_ignored)
        .git_global(hide_ignored)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build_parallel();
    walker.run(|| {
        let mut batcher = Batcher {
            paths: Vec::new(),
            batch,
            cancel,
        };
        Box::new(move |entry| {
            if cancel.load(Ordering::Relaxed) {
                return WalkState::Quit;
            }
            let Ok(entry) = entry else {
                return WalkState::Continue;
            };
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                return WalkState::Continue;
            }
            let path = entry.path().strip_prefix(root).unwrap_or(entry.path());
            batcher.paths.push(path.to_path_buf());
            if batcher.paths.len() >= BATCH {
                batcher.flush();
            }
            WalkState::Continue
        })
    });
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Mutex;

    use tempfile::tempdir;

    use super::*;

    fn put(root: &Path, rel: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    fn list(root: &Path, hide_ignored: bool) -> Vec<String> {
        let found = Mutex::new(Vec::new());
        list_files(root, hide_ignored, &AtomicBool::new(false), &|paths| {
            found.lock().unwrap().extend(paths);
        });
        let mut found: Vec<String> = found
            .into_inner()
            .unwrap()
            .iter()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect();
        found.sort();
        found
    }

    #[test]
    fn nested_files_are_listed_and_git_is_not() {
        let d = tempdir().unwrap();
        put(d.path(), "a.rs");
        put(d.path(), "src/routes/payments.rs");
        put(d.path(), ".env");
        put(d.path(), ".git/HEAD");
        assert_eq!(
            list(d.path(), true),
            [".env", "a.rs", "src/routes/payments.rs"]
        );
    }

    #[test]
    fn ignored_files_are_skipped_only_when_asked() {
        let d = tempdir().unwrap();
        fs::write(d.path().join(".gitignore"), b"target/\n").unwrap();
        put(d.path(), "src/a.rs");
        put(d.path(), "target/b.rs");
        assert_eq!(list(d.path(), true), [".gitignore", "src/a.rs"]);
        assert_eq!(
            list(d.path(), false),
            [".gitignore", "src/a.rs", "target/b.rs"]
        );
    }

    #[test]
    fn a_cancelled_walk_hands_over_nothing() {
        let d = tempdir().unwrap();
        put(d.path(), "a.rs");
        let calls = Mutex::new(0);
        list_files(d.path(), true, &AtomicBool::new(true), &|_| {
            *calls.lock().unwrap() += 1;
        });
        assert_eq!(*calls.lock().unwrap(), 0);
    }

    #[test]
    fn large_folders_arrive_in_batches() {
        let d = tempdir().unwrap();
        for i in 0..(BATCH * 2 + 10) {
            put(d.path(), &format!("d{}/f{i}", i % 3));
        }
        let sizes = Mutex::new(Vec::new());
        list_files(d.path(), true, &AtomicBool::new(false), &|paths| {
            sizes.lock().unwrap().push(paths.len());
        });
        let sizes = sizes.into_inner().unwrap();
        assert!(sizes.len() >= 2);
        assert_eq!(sizes.iter().sum::<usize>(), BATCH * 2 + 10);
        assert!(sizes.iter().all(|&n| n <= BATCH));
    }
}
