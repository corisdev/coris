//! What the Files tab knows about one folder: which directories are open,
//! what has been read of them, and the rows to draw.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::{Entry, ProjectError};

/// What is known about one directory.
#[derive(Debug, Clone, PartialEq)]
pub enum DirState {
    /// Never read; its children are not shown.
    Unread,
    /// A read is in flight. The children from the previous read, if any,
    /// stay on screen until the new list arrives.
    Loading(Vec<Entry>),
    Loaded(Vec<Entry>),
    /// The read failed (for example no permission).
    Unreadable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Dir {
        expanded: bool,
        /// A symlink back to one of its own ancestors; it never expands.
        cycle: bool,
    },
    File,
    /// A line of text in place of children, for example "Cannot read".
    Message,
}

/// One visible row below the folder's root row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    /// Relative to the folder root.
    pub path: PathBuf,
    /// The first directory of the row, when directories that hold only one
    /// directory share it (`a/b/c`); else `path`.
    pub head: PathBuf,
    /// 1 for the children of the root.
    pub depth: u16,
    pub name: String,
    pub kind: RowKind,
    pub symlink: bool,
    pub ignored: bool,
}

impl TreeRow {
    /// Whether the row stands for `path`: its own, or that of a directory
    /// sharing the row.
    pub fn holds(&self, path: &Path) -> bool {
        path.starts_with(&self.head) && self.path.starts_with(path)
    }
}

/// The tree of one project folder.
///
/// Directory paths are relative to `root`; the empty path is the root. The
/// caller reads a directory when [`FileTree::expand`] or
/// [`FileTree::changed`] asks for it and hands the result to
/// [`FileTree::set_children`].
#[derive(Debug)]
pub struct FileTree {
    root: PathBuf,
    dirs: HashMap<PathBuf, DirState>,
    expanded: BTreeSet<PathBuf>,
    /// Canonical path of each directory read, to recognise symlink cycles.
    canonical: HashMap<PathBuf, PathBuf>,
    cycles: HashSet<PathBuf>,
}

impl FileTree {
    /// A tree with the root expanded and unread: call `expand("")` to learn
    /// that it must be read.
    pub fn new(root: PathBuf) -> Self {
        let mut tree = Self {
            root,
            dirs: HashMap::new(),
            expanded: BTreeSet::new(),
            canonical: HashMap::new(),
            cycles: HashSet::new(),
        };
        tree.expanded.insert(PathBuf::new());
        tree.dirs.insert(PathBuf::new(), DirState::Unread);
        tree
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn state(&self, dir: &Path) -> Option<&DirState> {
        self.dirs.get(dir)
    }

    pub fn is_expanded(&self, dir: &Path) -> bool {
        self.expanded.contains(dir)
    }

    /// Marks `dir` expanded. True when its children must be read now.
    pub fn expand(&mut self, dir: &Path) -> bool {
        if self.cycles.contains(dir) {
            return false;
        }
        self.expanded.insert(dir.to_path_buf());
        let state = self
            .dirs
            .entry(dir.to_path_buf())
            .or_insert(DirState::Unread);
        if *state == DirState::Unread {
            *state = DirState::Loading(Vec::new());
            true
        } else {
            false
        }
    }

    pub fn collapse(&mut self, dir: &Path) {
        self.forget(dir);
        // The directory itself stays known but unread: it is no longer
        // watched, so what was read of it may go stale.
        self.expanded.remove(dir);
        self.dirs.insert(dir.to_path_buf(), DirState::Unread);
    }

    pub fn toggle(&mut self, dir: &Path) -> bool {
        if self.is_expanded(dir) {
            self.collapse(dir);
            false
        } else {
            self.expand(dir)
        }
    }

    /// Drops everything known about `dir` and below it.
    fn forget(&mut self, dir: &Path) {
        let below = |p: &PathBuf| p != dir && p.starts_with(dir);
        self.dirs.retain(|p, _| !below(p));
        self.expanded.retain(|p| !below(p));
        self.canonical.retain(|p, _| !below(p));
        self.cycles.retain(|p| !below(p));
    }

    /// Stores the result of reading `dir`. The expansion and subtree of
    /// entries that are still there are kept; entries that are gone leave
    /// with their subtree. A result for a directory that was collapsed in
    /// the meantime is dropped.
    pub fn set_children(&mut self, dir: &Path, result: Result<Vec<Entry>, ProjectError>) {
        if !self.expanded.contains(dir) {
            return;
        }
        let previous = match self.dirs.get(dir) {
            Some(DirState::Loaded(e) | DirState::Loading(e)) => e.clone(),
            _ => Vec::new(),
        };
        let entries = match result {
            Ok(entries) => entries,
            Err(_) => {
                self.forget(dir);
                self.dirs.insert(dir.to_path_buf(), DirState::Unreadable);
                return;
            }
        };
        for old in &previous {
            let kept = entries
                .iter()
                .any(|e| e.name == old.name && e.is_dir() == old.is_dir());
            if !kept {
                let gone = dir.join(&old.name);
                self.forget(&gone);
                self.expanded.remove(&gone);
                self.dirs.remove(&gone);
                self.canonical.remove(&gone);
                self.cycles.remove(&gone);
            }
        }
        if let Ok(canon) = std::fs::canonicalize(self.root.join(dir)) {
            self.canonical.insert(dir.to_path_buf(), canon);
        }
        for entry in entries.iter().filter(|e| e.is_dir()) {
            let path = dir.join(&entry.name);
            if entry.kind != crate::EntryKind::Symlink {
                continue;
            }
            let target = std::fs::canonicalize(self.root.join(&path)).ok();
            let cycle = target.is_some_and(|target| {
                dir.ancestors()
                    .any(|a| self.canonical.get(a).is_some_and(|c| *c == target))
            });
            if cycle {
                self.cycles.insert(path);
            } else {
                self.cycles.remove(&path);
            }
        }
        self.dirs
            .insert(dir.to_path_buf(), DirState::Loaded(entries));
    }

    /// The watcher reported a change in `abs_dir`. Returns the directory
    /// (relative) to read again, when it is one that is expanded.
    pub fn changed(&mut self, abs_dir: &Path) -> Option<PathBuf> {
        let rel = abs_dir.strip_prefix(&self.root).ok()?.to_path_buf();
        if !self.expanded.contains(&rel) {
            return None;
        }
        let state = self.dirs.get_mut(&rel)?;
        match state {
            DirState::Unread => return None,
            DirState::Loaded(entries) => *state = DirState::Loading(std::mem::take(entries)),
            DirState::Unreadable => *state = DirState::Loading(Vec::new()),
            DirState::Loading(_) => {}
        }
        Some(rel)
    }

    /// Every expanded directory, ancestors before descendants.
    pub fn expanded_dirs(&self) -> impl Iterator<Item = &Path> {
        self.expanded.iter().map(PathBuf::as_path)
    }

    /// The only child of `dir`, when it is open and holds one directory and
    /// nothing else.
    fn lone_dir(&self, dir: &Path) -> Option<&Entry> {
        if !self.expanded.contains(dir) {
            return None;
        }
        match self.dirs.get(dir)? {
            DirState::Loaded(entries) | DirState::Loading(entries) => match &entries[..] {
                [only] if only.kind == crate::EntryKind::Directory => Some(only),
                _ => None,
            },
            _ => None,
        }
    }

    /// The rows below the root row, depth first. Ignored entries are left
    /// out when `hide_ignored`. An open directory that holds only one
    /// directory shares its row with it, as VS Code's compact folders.
    pub fn rows(&self, hide_ignored: bool) -> Vec<TreeRow> {
        let mut rows = Vec::new();
        self.push_rows(Path::new(""), 1, hide_ignored, &mut rows);
        rows
    }

    fn push_rows(&self, dir: &Path, depth: u16, hide_ignored: bool, rows: &mut Vec<TreeRow>) {
        if !self.expanded.contains(dir) {
            return;
        }
        match self.dirs.get(dir) {
            Some(DirState::Loaded(entries) | DirState::Loading(entries)) => {
                for entry in entries {
                    if hide_ignored && entry.ignored {
                        continue;
                    }
                    let head = dir.join(&entry.name);
                    let mut path = head.clone();
                    let mut ignored = entry.ignored;
                    let symlink = entry.kind == crate::EntryKind::Symlink;
                    if entry.is_dir() {
                        while !symlink
                            && let Some(only) = self.lone_dir(&path)
                            && !(hide_ignored && only.ignored)
                        {
                            path.push(&only.name);
                            ignored = only.ignored;
                        }
                        let name = path.strip_prefix(dir).unwrap_or(&path);
                        let expanded = self.expanded.contains(&path);
                        rows.push(TreeRow {
                            path: path.clone(),
                            head,
                            depth,
                            name: name.to_string_lossy().into_owned(),
                            kind: RowKind::Dir {
                                expanded,
                                cycle: self.cycles.contains(&path),
                            },
                            symlink,
                            ignored,
                        });
                        self.push_rows(&path, depth + 1, hide_ignored, rows);
                    } else {
                        rows.push(TreeRow {
                            path,
                            head,
                            depth,
                            name: entry.name.to_string_lossy().into_owned(),
                            kind: RowKind::File,
                            symlink,
                            ignored,
                        });
                    }
                }
            }
            Some(DirState::Unreadable) => rows.push(TreeRow {
                path: dir.join("."),
                head: dir.join("."),
                depth,
                name: "Cannot read".into(),
                kind: RowKind::Message,
                symlink: false,
                ignored: false,
            }),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;
    use crate::{EntryKind, IgnoreRules, read_dir};

    fn entry(name: &str, kind: EntryKind, ignored: bool) -> Entry {
        Entry {
            name: OsString::from(name),
            kind,
            target: None,
            ignored,
        }
    }

    fn dir(name: &str) -> Entry {
        entry(name, EntryKind::Directory, false)
    }

    fn file(name: &str) -> Entry {
        entry(name, EntryKind::File, false)
    }

    fn tree() -> FileTree {
        FileTree::new(PathBuf::from("/nowhere"))
    }

    fn names(tree: &FileTree, hide: bool) -> Vec<(u16, String)> {
        tree.rows(hide)
            .into_iter()
            .map(|r| (r.depth, r.name))
            .collect()
    }

    #[test]
    fn a_new_tree_has_the_root_expanded_and_unread() {
        let mut t = tree();
        assert!(t.is_expanded(Path::new("")));
        assert_eq!(t.state(Path::new("")), Some(&DirState::Unread));
        assert!(t.rows(false).is_empty());
        assert!(t.expand(Path::new("")), "the root must be read");
        assert!(!t.expand(Path::new("")), "only once");
        assert!(matches!(t.state(Path::new("")), Some(DirState::Loading(_))));
    }

    #[test]
    fn rows_are_depth_first_below_expanded_directories_only() {
        let mut t = tree();
        t.expand(Path::new(""));
        t.set_children(
            Path::new(""),
            Ok(vec![dir("src"), dir("tests"), file("Cargo.toml")]),
        );
        assert_eq!(
            names(&t, false),
            [
                (1, "src".into()),
                (1, "tests".into()),
                (1, "Cargo.toml".into())
            ]
        );
        assert!(t.expand(Path::new("src")));
        t.set_children(Path::new("src"), Ok(vec![dir("routes"), file("main.rs")]));
        assert_eq!(
            names(&t, false),
            [
                (1, "src".into()),
                (2, "routes".into()),
                (2, "main.rs".into()),
                (1, "tests".into()),
                (1, "Cargo.toml".into())
            ]
        );
        let src = &t.rows(false)[0];
        assert_eq!(
            src.kind,
            RowKind::Dir {
                expanded: true,
                cycle: false
            }
        );
    }

    #[test]
    fn directories_holding_only_one_directory_share_its_row() {
        let mut t = tree();
        let load = |t: &mut FileTree, d: &str, children| {
            t.expand(Path::new(d));
            t.set_children(Path::new(d), Ok(children));
        };
        load(&mut t, "", vec![dir("a"), file("x")]);
        load(&mut t, "a", vec![dir("b")]);
        load(&mut t, "a/b", vec![dir("c")]);
        let row = t.rows(false).remove(0);
        assert_eq!(row.path, Path::new("a/b/c"));
        assert_eq!(row.name, Path::new("a/b/c").display().to_string());
        assert!(matches!(
            row.kind,
            RowKind::Dir {
                expanded: false,
                ..
            }
        ));
        for held in ["a", "a/b", "a/b/c"] {
            assert!(row.holds(Path::new(held)), "{held}");
        }
        assert!(!row.holds(Path::new("")) && !row.holds(Path::new("a/b/c/d")));

        // Its files are one level below the shared row.
        load(&mut t, "a/b/c", vec![file("f")]);
        assert_eq!(names(&t, false)[1], (2, "f".into()));
        t.collapse(Path::new("a/b/c"));
        assert_eq!(t.rows(false).len(), 2);

        // A second child splits the row where it is.
        load(&mut t, "a", vec![dir("b"), file("g")]);
        assert_eq!(
            names(&t, false),
            [
                (1, "a".into()),
                (2, Path::new("b/c").display().to_string()),
                (2, "g".into()),
                (1, "x".into())
            ]
        );
    }

    #[test]
    fn a_hidden_only_child_does_not_join_the_row() {
        let mut t = tree();
        t.expand(Path::new(""));
        t.set_children(Path::new(""), Ok(vec![dir("a")]));
        t.expand(Path::new("a"));
        let out = entry("out", EntryKind::Directory, true);
        t.set_children(Path::new("a"), Ok(vec![out]));
        assert_eq!(names(&t, true), [(1, "a".into())]);
        assert!(t.rows(false)[0].ignored);
    }

    #[test]
    fn collapsing_hides_children_and_reading_happens_again_on_expand() {
        let mut t = tree();
        t.expand(Path::new(""));
        t.set_children(Path::new(""), Ok(vec![dir("src")]));
        t.expand(Path::new("src"));
        t.set_children(Path::new("src"), Ok(vec![dir("routes"), file("main.rs")]));
        t.expand(Path::new("src/routes"));
        t.set_children(Path::new("src/routes"), Ok(vec![file("a.rs")]));
        assert_eq!(t.rows(false).len(), 4);
        t.collapse(Path::new("src"));
        assert_eq!(names(&t, false), [(1, "src".into())]);
        assert!(
            !t.is_expanded(Path::new("src/routes")),
            "nested expansion is dropped"
        );
        assert!(t.expand(Path::new("src")), "stale children are read again");
    }

    #[test]
    fn ignored_entries_are_left_out_or_flagged() {
        let mut t = tree();
        t.expand(Path::new(""));
        t.set_children(
            Path::new(""),
            Ok(vec![
                dir("src"),
                entry("target", EntryKind::Directory, true),
            ]),
        );
        assert_eq!(names(&t, true), [(1, "src".into())]);
        let rows = t.rows(false);
        assert_eq!(rows.len(), 2);
        assert!(rows[1].ignored && !rows[0].ignored);
    }

    #[test]
    fn a_failed_read_gives_one_message_row() {
        let mut t = tree();
        t.expand(Path::new(""));
        t.set_children(Path::new(""), Ok(vec![dir("locked")]));
        t.expand(Path::new("locked"));
        t.set_children(
            Path::new("locked"),
            Err(ProjectError::OutsideProject(PathBuf::from("locked"))),
        );
        let rows = t.rows(false);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].kind, RowKind::Message);
        assert_eq!((rows[1].depth, rows[1].name.as_str()), (2, "Cannot read"));
    }

    #[test]
    fn reading_again_keeps_what_is_still_there_and_drops_what_is_gone() {
        let mut t = tree();
        t.expand(Path::new(""));
        t.set_children(Path::new(""), Ok(vec![dir("a"), dir("b")]));
        for d in ["a", "b"] {
            t.expand(Path::new(d));
            t.set_children(Path::new(d), Ok(vec![file("x")]));
        }
        assert_eq!(t.rows(false).len(), 4);
        // `b` is deleted and `c` appears; `a` stays open.
        t.set_children(Path::new(""), Ok(vec![dir("a"), dir("c")]));
        assert_eq!(
            names(&t, false),
            [(1, "a".into()), (2, "x".into()), (1, "c".into())]
        );
        assert!(!t.is_expanded(Path::new("b")));
        assert!(t.is_expanded(Path::new("a")));
    }

    #[test]
    fn a_result_for_a_collapsed_directory_is_dropped() {
        let mut t = tree();
        t.expand(Path::new(""));
        t.set_children(Path::new(""), Ok(vec![dir("a")]));
        t.expand(Path::new("a"));
        t.collapse(Path::new("a"));
        t.set_children(Path::new("a"), Ok(vec![file("x")]));
        assert_eq!(t.state(Path::new("a")), Some(&DirState::Unread));
    }

    #[test]
    fn changed_names_only_expanded_directories_and_keeps_rows_while_reading() {
        let mut t = FileTree::new(PathBuf::from("/p"));
        t.expand(Path::new(""));
        t.set_children(Path::new(""), Ok(vec![dir("a"), dir("b")]));
        t.expand(Path::new("a"));
        t.set_children(Path::new("a"), Ok(vec![file("x")]));
        assert_eq!(t.changed(Path::new("/p/b")), None, "b is not expanded");
        assert_eq!(t.changed(Path::new("/elsewhere")), None);
        assert_eq!(t.changed(Path::new("/p/a")), Some(PathBuf::from("a")));
        assert_eq!(
            t.rows(false).len(),
            3,
            "rows stay while the read is in flight"
        );
        assert_eq!(t.changed(Path::new("/p")), Some(PathBuf::new()));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_back_to_an_ancestor_never_expands() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::os::unix::fs::symlink("..", dir.path().join("sub/up")).unwrap();
        std::os::unix::fs::symlink("sub", dir.path().join("alias")).unwrap();
        let rules = IgnoreRules::new(dir.path());
        let mut t = FileTree::new(dir.path().to_path_buf());
        let read = |t: &mut FileTree, d: &str| {
            let d = Path::new(d);
            if t.expand(d) {
                t.set_children(d, read_dir(dir.path(), d, &rules));
            }
        };
        read(&mut t, "");
        read(&mut t, "sub");
        let rows = t.rows(false);
        let up = rows.iter().find(|r| r.name == "up").unwrap();
        assert_eq!(
            up.kind,
            RowKind::Dir {
                expanded: false,
                cycle: true
            }
        );
        assert!(up.symlink);
        assert!(!t.expand(Path::new("sub/up")));
        // A symlink to a sibling directory is not a cycle and expands.
        let alias = rows.iter().find(|r| r.name == "alias").unwrap();
        assert_eq!(
            alias.kind,
            RowKind::Dir {
                expanded: false,
                cycle: false
            }
        );
        assert!(t.expand(Path::new("alias")));
    }
}
