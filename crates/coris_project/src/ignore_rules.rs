//! Git ignore rules for one folder, read lazily and cached per directory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

/// One directory's `.gitignore` as it was read.
struct Cached {
    stamp: Option<Stamp>,
    matcher: Option<Arc<Gitignore>>,
}

/// When a `.gitignore` was written, and its length; none without the file.
type Stamp = (Option<SystemTime>, u64);

fn stamp(dir: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(dir.join(".gitignore")).ok()?;
    meta.is_file().then(|| (meta.modified().ok(), meta.len()))
}

/// The rules that apply inside one project folder: every `.gitignore` on the
/// way down, `.git/info/exclude` and the user's global excludes file. They
/// apply whether or not the folder is a git repository.
pub struct IgnoreRules {
    root: PathBuf,
    /// Matcher of each directory's `.gitignore`, keyed by the directory
    /// relative to the root.
    cache: Mutex<HashMap<PathBuf, Cached>>,
    exclude: Gitignore,
    global: Gitignore,
}

impl IgnoreRules {
    /// Reads nothing but `.git/info/exclude` and the global excludes file;
    /// `.gitignore` files are read when an entry below them is asked about.
    pub fn new(root: &Path) -> Self {
        Self::with_exclude(root, &root.join(".git").join("info").join("exclude"))
    }

    /// The rules of a repository whose exclude file is `exclude`: a worktree's
    /// is in the main repository.
    pub fn with_exclude(root: &Path, exclude: &Path) -> Self {
        let mut builder = GitignoreBuilder::new(root);
        let _ = builder.add(exclude);
        Self {
            root: root.to_path_buf(),
            cache: Mutex::new(HashMap::new()),
            exclude: builder.build().unwrap_or_else(|_| Gitignore::empty()),
            global: Gitignore::global().0,
        }
    }

    /// Whether `rel` (relative to the root) is ignored: a rule matches it, or
    /// a directory above it. As in git, a `!` rule cannot bring back what is
    /// in an ignored directory.
    pub fn is_ignored(&self, rel: &Path, is_dir: bool) -> bool {
        self.matches(rel, is_dir)
            || rel
                .ancestors()
                .skip(1)
                .any(|dir| !dir.as_os_str().is_empty() && self.matches(dir, true))
    }

    /// Whether the rules match `rel` itself. The deepest `.gitignore` with an
    /// opinion decides, so a `!` rule below wins over a pattern above it.
    fn matches(&self, rel: &Path, is_dir: bool) -> bool {
        let abs = self.root.join(rel);
        for dir in rel.ancestors().skip(1) {
            if let Some(matcher) = self.matcher(dir) {
                match matcher.matched(&abs, is_dir) {
                    Match::Ignore(_) => return true,
                    Match::Whitelist(_) => return false,
                    Match::None => {}
                }
            }
        }
        // The global file has no root of its own, so it is asked by relative path.
        match self.exclude.matched(&abs, is_dir) {
            Match::Ignore(_) => true,
            Match::Whitelist(_) => false,
            Match::None => self.global.matched(rel, is_dir).is_ignore(),
        }
    }

    /// Forgets the cached `.gitignore` of `rel_dir`, after something there
    /// changed. True when that file did, so what is below is to be read again.
    pub fn invalidate(&self, rel_dir: &Path) -> bool {
        let old = self
            .cache
            .lock()
            .expect("ignore cache lock")
            .remove(rel_dir);
        old.is_some_and(|old| old.stamp != stamp(&self.root.join(rel_dir)))
    }

    fn matcher(&self, rel_dir: &Path) -> Option<Arc<Gitignore>> {
        let mut cache = self.cache.lock().expect("ignore cache lock");
        cache
            .entry(rel_dir.to_path_buf())
            .or_insert_with(|| {
                let dir = self.root.join(rel_dir);
                let stamp = stamp(&dir);
                let matcher = stamp.and_then(|_| {
                    let mut builder = GitignoreBuilder::new(&dir);
                    let _ = builder.add(dir.join(".gitignore"));
                    builder.build().ok().map(Arc::new)
                });
                Cached { stamp, matcher }
            })
            .matcher
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_directory_pattern_ignores_directories_only() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), ".gitignore", "target/\n");
        let rules = IgnoreRules::new(dir.path());
        assert!(rules.is_ignored(Path::new("target"), true));
        assert!(!rules.is_ignored(Path::new("target"), false));
        assert!(rules.is_ignored(Path::new("target/debug/app"), false));
        assert!(!rules.is_ignored(Path::new("src"), true));
    }

    #[test]
    fn a_nested_gitignore_applies_only_below_its_directory() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "web/.gitignore", "dist\n");
        let rules = IgnoreRules::new(dir.path());
        assert!(rules.is_ignored(Path::new("web/dist"), true));
        assert!(rules.is_ignored(Path::new("web/src/dist"), true));
        assert!(!rules.is_ignored(Path::new("dist"), true));
        assert!(!rules.is_ignored(Path::new("api/dist"), true));
    }

    #[test]
    fn a_deeper_whitelist_wins_over_a_parent_pattern() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), ".gitignore", "*.log\n");
        write(dir.path(), "logs/.gitignore", "!keep.log\n");
        let rules = IgnoreRules::new(dir.path());
        assert!(rules.is_ignored(Path::new("a.log"), false));
        assert!(rules.is_ignored(Path::new("logs/other.log"), false));
        assert!(!rules.is_ignored(Path::new("logs/keep.log"), false));
    }

    #[test]
    fn git_info_exclude_applies() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), ".git/info/exclude", "scratch.txt\n");
        let rules = IgnoreRules::new(dir.path());
        assert!(rules.is_ignored(Path::new("scratch.txt"), false));
        assert!(rules.is_ignored(Path::new("a/scratch.txt"), false));
    }

    #[test]
    fn rules_apply_in_a_folder_that_is_not_a_repository() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!dir.path().join(".git").exists());
        write(dir.path(), ".gitignore", "build/\n");
        assert!(IgnoreRules::new(dir.path()).is_ignored(Path::new("build"), true));
    }

    #[test]
    fn nothing_comes_back_from_an_ignored_directory() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), ".gitignore", "node_modules/\n");
        write(dir.path(), "node_modules/a/.gitignore", "!dist\n");
        let rules = IgnoreRules::new(dir.path());
        assert!(rules.is_ignored(Path::new("node_modules/a/dist"), true));
    }

    #[test]
    fn invalidate_picks_up_an_edited_gitignore() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), ".gitignore", "one\n");
        let rules = IgnoreRules::new(dir.path());
        assert!(rules.is_ignored(Path::new("one"), false));
        assert!(!rules.is_ignored(Path::new("two"), false));
        write(dir.path(), ".gitignore", "two\n");
        assert!(
            rules.is_ignored(Path::new("one"), false),
            "cached until invalidated"
        );
        assert!(rules.invalidate(Path::new("")));
        assert!(!rules.is_ignored(Path::new("one"), false));
        assert!(rules.is_ignored(Path::new("two"), false));
        assert!(!rules.invalidate(Path::new("")), "the file is the same");
        assert!(rules.is_ignored(Path::new("two"), false));
        std::fs::remove_file(dir.path().join(".gitignore")).unwrap();
        assert!(rules.invalidate(Path::new("")));
    }
}
