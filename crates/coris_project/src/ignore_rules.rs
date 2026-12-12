//! Git ignore rules for one folder, read lazily and cached per directory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

/// The rules that apply inside one project folder: every `.gitignore` on the
/// way down, `.git/info/exclude` and the user's global excludes file. They
/// apply whether or not the folder is a git repository.
pub struct IgnoreRules {
    root: PathBuf,
    /// Matcher of each directory's `.gitignore`, keyed by the directory
    /// relative to the root; `None` when it has no such file.
    cache: Mutex<HashMap<PathBuf, Option<Arc<Gitignore>>>>,
    exclude: Gitignore,
    global: Gitignore,
}

impl IgnoreRules {
    /// Reads nothing but `.git/info/exclude` and the global excludes file;
    /// `.gitignore` files are read when an entry below them is asked about.
    pub fn new(root: &Path) -> Self {
        let mut builder = GitignoreBuilder::new(root);
        let _ = builder.add(root.join(".git").join("info").join("exclude"));
        Self {
            root: root.to_path_buf(),
            cache: Mutex::new(HashMap::new()),
            exclude: builder.build().unwrap_or_else(|_| Gitignore::empty()),
            global: Gitignore::global().0,
        }
    }

    /// Whether `rel` (relative to the root) is ignored. The deepest
    /// `.gitignore` with an opinion decides, so a `!` rule below wins over a
    /// pattern above it.
    pub fn is_ignored(&self, rel: &Path, is_dir: bool) -> bool {
        let abs = self.root.join(rel);
        let mut dir = rel.parent();
        while let Some(d) = dir {
            if let Some(matcher) = self.matcher(d) {
                match matcher.matched_path_or_any_parents(&abs, is_dir) {
                    Match::Ignore(_) => return true,
                    Match::Whitelist(_) => return false,
                    Match::None => {}
                }
            }
            dir = if d.as_os_str().is_empty() {
                None
            } else {
                d.parent()
            };
        }
        // The global file has no root of its own, so it is asked by relative path.
        let matches = [
            self.exclude.matched_path_or_any_parents(&abs, is_dir),
            self.global.matched_path_or_any_parents(rel, is_dir),
        ];
        for m in matches {
            match m {
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => return false,
                Match::None => {}
            }
        }
        false
    }

    /// Forgets the cached `.gitignore` of `rel_dir`, after it changed.
    pub fn invalidate(&self, rel_dir: &Path) {
        self.cache
            .lock()
            .expect("ignore cache lock")
            .remove(rel_dir);
    }

    fn matcher(&self, rel_dir: &Path) -> Option<Arc<Gitignore>> {
        let mut cache = self.cache.lock().expect("ignore cache lock");
        cache
            .entry(rel_dir.to_path_buf())
            .or_insert_with(|| {
                let dir = self.root.join(rel_dir);
                let file = dir.join(".gitignore");
                if !file.is_file() {
                    return None;
                }
                let mut builder = GitignoreBuilder::new(&dir);
                let _ = builder.add(&file);
                builder.build().ok().map(Arc::new)
            })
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
        rules.invalidate(Path::new(""));
        assert!(!rules.is_ignored(Path::new("one"), false));
        assert!(rules.is_ignored(Path::new("two"), false));
    }
}
