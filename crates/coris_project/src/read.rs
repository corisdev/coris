//! Listing one directory.

use std::cmp::Ordering;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::{Entry, EntryKind, IgnoreRules, ProjectError};

/// Lists the direct children of `dir` (relative to `root`, empty for the root
/// itself): directories and symlinks to directories first, then the rest,
/// each group by name without regard to case. `.git` is left out.
///
/// A symlink is not followed beyond reading what it points to, and nothing is
/// run.
pub fn read_dir(root: &Path, dir: &Path, rules: &IgnoreRules) -> Result<Vec<Entry>, ProjectError> {
    if dir.is_absolute() || dir.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(ProjectError::OutsideProject(dir.to_path_buf()));
    }
    let abs = root.join(dir);
    let io = |source| ProjectError::Io {
        path: abs.clone(),
        source,
    };
    let mut entries = Vec::new();
    for item in std::fs::read_dir(&abs).map_err(io)? {
        let item = item.map_err(io)?;
        let name = item.file_name();
        if name == ".git" {
            continue;
        }
        let file_type = item.file_type().map_err(io)?;
        let (kind, target) = if file_type.is_symlink() {
            let target = std::fs::metadata(item.path()).ok().map(|m| {
                if m.is_dir() {
                    EntryKind::Directory
                } else {
                    EntryKind::File
                }
            });
            (EntryKind::Symlink, target)
        } else if file_type.is_dir() {
            (EntryKind::Directory, None)
        } else {
            (EntryKind::File, None)
        };
        let mut entry = Entry {
            name,
            kind,
            target,
            ignored: false,
        };
        entry.ignored = rules.is_ignored(&dir.join(&entry.name), entry.is_dir());
        entries.push(entry);
    }
    entries.sort_by(compare);
    Ok(entries)
}

/// The directories below `dir`, whose children are `entries`, that hold one
/// directory and nothing else, ancestors first: the Files tab shares one row
/// between each of them and its child. Symlinks are not followed.
pub fn lone_dirs(root: &Path, dir: &Path, entries: &[Entry]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in entries.iter().filter(|e| e.kind == EntryKind::Directory) {
        let mut path = dir.join(&entry.name);
        while let Some(child) = lone_child(&root.join(&path)) {
            let next = path.join(child);
            found.push(path);
            path = next;
        }
    }
    found
}

/// The name of the only child of `dir`, when that is a directory. Reads no
/// further than the second child.
fn lone_child(dir: &Path) -> Option<OsString> {
    let mut children = std::fs::read_dir(dir)
        .ok()?
        .filter(|c| !matches!(c, Ok(c) if c.file_name() == ".git"));
    let only = children.next()?.ok()?;
    let lone = children.next().is_none() && only.file_type().ok()?.is_dir();
    lone.then(|| only.file_name())
}

fn compare(a: &Entry, b: &Entry) -> Ordering {
    b.is_dir()
        .cmp(&a.is_dir())
        .then_with(|| {
            a.name
                .to_string_lossy()
                .to_lowercase()
                .cmp(&b.name.to_string_lossy().to_lowercase())
        })
        .then_with(|| a.name.cmp(&b.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .map(|e| e.name.to_string_lossy().into_owned())
            .collect()
    }

    fn list(root: &Path, dir: &str) -> Result<Vec<Entry>, ProjectError> {
        read_dir(root, Path::new(dir), &IgnoreRules::new(root))
    }

    #[test]
    fn directories_come_first_then_names_without_regard_to_case() {
        let dir = tempfile::tempdir().unwrap();
        for d in ["src", "Docs", "alpha"] {
            std::fs::create_dir(dir.path().join(d)).unwrap();
        }
        for f in ["b.rs", "A.rs", "Cargo.toml"] {
            std::fs::write(dir.path().join(f), "").unwrap();
        }
        let entries = list(dir.path(), "").unwrap();
        assert_eq!(
            names(&entries),
            ["alpha", "Docs", "src", "A.rs", "b.rs", "Cargo.toml"]
        );
    }

    #[test]
    fn lone_dirs_are_those_holding_one_directory_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        for d in ["a/b/c", "empty", "two/x", "two/y", "mixed/x"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        for f in ["a/b/c/file", "mixed/file"] {
            std::fs::write(dir.path().join(f), "").unwrap();
        }
        let entries = list(dir.path(), "").unwrap();
        assert_eq!(
            lone_dirs(dir.path(), Path::new(""), &entries),
            [Path::new("a"), Path::new("a/b")]
        );
    }

    #[test]
    fn git_is_never_listed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        std::fs::write(dir.path().join(".gitignore"), "").unwrap();
        assert_eq!(names(&list(dir.path(), "").unwrap()), [".gitignore"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_reports_what_it_points_to() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("real")).unwrap();
        std::fs::write(dir.path().join("file"), "").unwrap();
        symlink("real", dir.path().join("to_dir")).unwrap();
        symlink("file", dir.path().join("to_file")).unwrap();
        symlink("missing", dir.path().join("broken")).unwrap();
        let entries = list(dir.path(), "").unwrap();
        let by_name = |n: &str| entries.iter().find(|e| e.name == n).unwrap();
        assert_eq!(by_name("to_dir").kind, EntryKind::Symlink);
        assert_eq!(by_name("to_dir").target, Some(EntryKind::Directory));
        assert_eq!(by_name("to_file").target, Some(EntryKind::File));
        assert_eq!(by_name("broken").target, None);
        assert_eq!(by_name("real").target, None);
        // A symlink to a directory sorts with the directories.
        assert_eq!(names(&entries)[..2], ["real", "to_dir"]);
    }

    #[test]
    fn ignored_entries_are_flagged() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".gitignore"), "target/\n").unwrap();
        std::fs::create_dir(dir.path().join("target")).unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        let entries = list(dir.path(), "").unwrap();
        let ignored: Vec<_> = entries.iter().filter(|e| e.ignored).collect();
        assert_eq!(ignored.len(), 1);
        assert_eq!(ignored[0].name, "target");
    }

    #[test]
    fn a_path_outside_the_root_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            list(dir.path(), "../x"),
            Err(ProjectError::OutsideProject(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_directory_is_an_io_error() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let readable = std::fs::read_dir(&locked).is_ok(); // running as root
        let result = list(dir.path(), "locked");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        if !readable {
            assert!(matches!(result, Err(ProjectError::Io { .. })));
        }
    }

    /// SC-002: 10,000 entries in under 500 ms. Run with
    /// `cargo test --release -p coris_project -- --ignored`.
    #[test]
    #[ignore = "timing; run in release"]
    fn ten_thousand_entries_list_in_under_500_ms() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("big")).unwrap();
        for i in 0..10_000 {
            std::fs::write(dir.path().join(format!("big/f{i}")), "").unwrap();
        }
        let start = std::time::Instant::now();
        let entries = list(dir.path(), "big").unwrap();
        assert_eq!(entries.len(), 10_000);
        assert!(start.elapsed() < std::time::Duration::from_millis(500));
    }
}
