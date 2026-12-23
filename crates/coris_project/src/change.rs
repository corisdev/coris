//! One change over several files, made in all of them or in none
//! (`specs/075-lsp-code-edits` R2).
//!
//! [`check_place`] says whether a file may be changed at all, [`prepare`]
//! checks it and makes its new text, [`write_all`] writes, and puts back what
//! it wrote when one fails. Undo is that of [`replace`](crate::replace).
//! Nothing here starts a process.

use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use crate::doc::{BOM, DiskVersion, Eol, disk_version, dominant_eol, write_raw};
use crate::files::list_files;
use crate::replace::{Applied, FileError, Piece, UndoText, not_through_a_link, read, undo_file};

/// The reason when a file is not as it was when its edits were made.
pub const CHANGED: &str = "changed since";
/// The reason of a file in no folder of the workspace.
pub const OUTSIDE: &str = "outside this workspace";

/// The edits of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: PathBuf,
    /// In bytes of the file as it is on disk, in text order.
    pub edits: Vec<(Range<usize>, String)>,
    /// The file the edits were made for.
    pub disk: DiskVersion,
}

/// A checked file and its new text. Only [`prepare`] makes one.
#[derive(Debug, Clone)]
pub struct Prepared {
    root: PathBuf,
    rel: PathBuf,
    applied: Applied,
    disk: DiskVersion,
}

/// A file that was written.
#[derive(Debug, Clone)]
pub struct Written {
    pub root: PathBuf,
    pub rel: PathBuf,
    /// Over the file as it is on disk: with its line endings and its byte
    /// order mark.
    pub applied: Applied,
    pub disk: DiskVersion,
}

impl Written {
    pub fn path(&self) -> PathBuf {
        self.root.join(&self.rel)
    }
}

/// Why nothing was written, and the files that could not be put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub error: FileError,
    pub left: Vec<FileError>,
}

impl From<FileError> for Failed {
    fn from(error: FileError) -> Self {
        Self {
            error,
            left: Vec::new(),
        }
    }
}

fn error(path: &Path, reason: impl Into<String>) -> FileError {
    FileError {
        path: path.to_owned(),
        reason: reason.into(),
    }
}

/// The folder of `roots` that `path` is in, and its path there; or why it may
/// not be changed: outside, under `.git`, or through a link.
pub fn check_place(roots: &[PathBuf], path: &Path) -> Result<(PathBuf, PathBuf), FileError> {
    // `..` could lead out of a folder it seems to be in.
    let plain = path.components().all(|c| c != Component::ParentDir);
    let within = roots
        .iter()
        .filter_map(|root| Some((root, path.strip_prefix(root).ok()?)))
        .min_by_key(|(_, rel)| rel.as_os_str().len());
    let Some((root, rel)) = within.filter(|(_, rel)| plain && !rel.as_os_str().is_empty()) else {
        return Err(error(path, OUTSIDE));
    };
    if rel.components().any(|c| c.as_os_str() == ".git") {
        return Err(error(rel, "inside .git"));
    }
    not_through_a_link(root, rel).map_err(|reason| error(rel, reason))?;
    Ok((root.clone(), rel.to_owned()))
}

/// Makes `edits`, in text order, in `text`; `eol` is what a line break in the
/// new text becomes. `None` when they are not places of it.
pub fn apply(text: &str, edits: &[(Range<usize>, String)], eol: &str) -> Option<Applied> {
    let mut out = String::with_capacity(text.len());
    let mut pieces = Vec::with_capacity(edits.len());
    let mut copied = 0;
    for (range, new) in edits {
        out.push_str(text.get(copied..range.start)?);
        let old = text.get(range.clone())?.to_owned();
        let new = new.replace("\r\n", "\n");
        let new = if eol == "\n" {
            new
        } else {
            new.replace('\n', eol)
        };
        pieces.push(Piece {
            at: out.len(),
            len: new.len(),
            old,
        });
        out.push_str(&new);
        copied = range.end;
    }
    out.push_str(text.get(copied..)?);
    Some(Applied {
        text: out,
        pieces,
        outcomes: Vec::new(),
    })
}

/// Checks a file, its place too, and makes its new text. Writes nothing.
pub fn prepare(roots: &[PathBuf], file: &FileChange) -> Result<Prepared, FileError> {
    let (root, rel) = check_place(roots, &file.path)?;
    let (text, disk) = read(&root, &rel).map_err(|reason| error(&rel, reason))?;
    if disk != file.disk {
        return Err(error(&rel, CHANGED));
    }
    let eol = match dominant_eol(&text) {
        Eol::Lf => "\n",
        Eol::Crlf => "\r\n",
    };
    let applied = apply(&text, &file.edits, eol).ok_or_else(|| error(&rel, CHANGED))?;
    Ok(Prepared {
        root,
        rel,
        applied,
        disk,
    })
}

/// Writes every file, each by rename, or none: at the first that fails the
/// others are put back. `sync` waits for the disk.
pub fn write_all(files: Vec<Prepared>, sync: bool) -> Result<Vec<Written>, Failed> {
    let mut written: Vec<Written> = Vec::with_capacity(files.len());
    for file in files {
        let path = file.root.join(&file.rel);
        let result = if disk_version(&path) == Some(file.disk) {
            write_raw(&path, file.applied.text.as_bytes(), sync).map_err(|e| e.reason)
        } else {
            Err(CHANGED.into())
        };
        match result {
            Ok(disk) => written.push(Written {
                root: file.root,
                rel: file.rel,
                applied: file.applied,
                disk,
            }),
            Err(reason) => {
                return Err(Failed {
                    error: error(&file.rel, reason),
                    left: put_back(written),
                });
            }
        }
    }
    Ok(written)
}

/// Puts back what was written; returns the files that could not be. One that
/// something else changed since is left alone, and among them.
pub fn put_back(files: Vec<Written>) -> Vec<FileError> {
    files
        .iter()
        .rev()
        .filter_map(|file| {
            if disk_version(&file.path()) != Some(file.disk) {
                return Some(error(&file.rel, CHANGED));
            }
            let undo = UndoText::new(&file.applied);
            match undo_file(&file.root, &file.rel, &undo, false) {
                Ok(Some(_)) => None,
                Ok(None) => Some(error(&file.rel, CHANGED)),
                Err(e) => Some(e),
            }
        })
        .collect()
}

/// `edits` of an editor's text, which has only `\n` and no byte order mark,
/// by their places in the `raw` text of its file.
pub fn to_raw(raw: &str, edits: &[(Range<usize>, String)]) -> Vec<(Range<usize>, String)> {
    let start = if raw.starts_with(BOM) { BOM.len() } else { 0 };
    let mut breaks = raw.match_indices("\r\n").map(|(at, _)| at).peekable();
    // `\r`s dropped before the place looked at.
    let mut dropped = 0;
    let mut place = |offset: usize| {
        while breaks.next_if(|at| at - start - dropped < offset).is_some() {
            dropped += 1;
        }
        offset + start + dropped
    };
    edits
        .iter()
        .map(|(range, new)| (place(range.start)..place(range.end), new.clone()))
        .collect()
}

/// The files under `root` modified at or after `since`, but for ignored ones.
pub fn changed_since(root: &Path, since: SystemTime) -> Vec<PathBuf> {
    let found = Mutex::new(Vec::new());
    let newer = |path: &Path| {
        let modified = std::fs::metadata(path).and_then(|m| m.modified());
        modified.is_ok_and(|m| m >= since)
    };
    list_files(root, true, &AtomicBool::new(false), &|batch| {
        let batch = batch.into_iter().map(|rel| root.join(rel));
        let batch: Vec<PathBuf> = batch.filter(|p| newer(p)).collect();
        found.lock().expect("found files lock").extend(batch);
    });
    let mut found = found.into_inner().expect("found files lock");
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use tempfile::{TempDir, tempdir};

    use super::*;

    /// A workspace of two folders, `one` and `two`, beside `outside`.
    struct Fixture {
        dir: TempDir,
        roots: Vec<PathBuf>,
    }

    fn fixture(files: &[(&str, &str)]) -> Fixture {
        let dir = tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let roots = ["one", "two"].map(|r| dir.path().join(r)).to_vec();
        Fixture { dir, roots }
    }

    impl Fixture {
        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn text(&self, name: &str) -> String {
            fs::read_to_string(self.path(name)).unwrap()
        }

        fn change(&self, name: &str, range: Range<usize>, new: &str) -> FileChange {
            FileChange {
                path: self.path(name),
                edits: vec![(range, new.into())],
                disk: disk_version(&self.path(name)).unwrap_or(DiskVersion {
                    modified: None,
                    len: 0,
                }),
            }
        }

        fn prepare(&self, name: &str, range: Range<usize>, new: &str) -> Prepared {
            prepare(&self.roots, &self.change(name, range, new)).unwrap()
        }

        fn refused(&self, name: &str) -> String {
            let place = check_place(&self.roots, &self.path(name));
            let whole = prepare(&self.roots, &self.change(name, 0..0, "x")).unwrap_err();
            if let Err(place) = place {
                assert_eq!(place, whole, "the place alone says the same");
            }
            whole.reason
        }
    }

    #[test]
    fn only_files_of_the_workspace_may_be_changed() {
        let f = fixture(&[
            ("one/a.rs", "a"),
            ("two/b.rs", "b"),
            ("outside/c.rs", "c"),
            ("one/.git/config", "x"),
            ("one/sub/.git/hooks/pre-commit", "x"),
        ]);
        let ok = |name: &str| check_place(&f.roots, &f.path(name));
        assert_eq!(ok("one/a.rs"), Ok((f.path("one"), "a.rs".into())));
        assert_eq!(ok("two/b.rs"), Ok((f.path("two"), "b.rs".into())));
        assert_eq!(f.refused("outside/c.rs"), "outside this workspace");
        assert_eq!(f.refused("one/../outside/c.rs"), "outside this workspace");
        assert_eq!(f.refused("one/.git/config"), "inside .git");
        assert_eq!(f.refused("one/sub/.git/hooks/pre-commit"), "inside .git");
        assert_eq!(f.refused("one/gone.rs"), "no longer there");
        // A folder inside another: the inner one.
        let mut roots = f.roots.clone();
        roots.push(f.path("one/sub"));
        fs::write(f.path("one/sub/d.rs"), "d").unwrap();
        let place = check_place(&roots, &f.path("one/sub/d.rs"));
        assert_eq!(place, Ok((f.path("one/sub"), "d.rs".into())));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_folder_is_refused() {
        let f = fixture(&[("one/a.rs", "a"), ("outside/c.rs", "c")]);
        std::os::unix::fs::symlink(f.path("outside"), f.path("one/dir")).unwrap();
        std::os::unix::fs::symlink(f.path("outside/c.rs"), f.path("one/l.rs")).unwrap();
        assert_eq!(f.refused("one/dir/c.rs"), "reached through a link");
        assert_eq!(f.refused("one/l.rs"), "reached through a link");
    }

    #[test]
    fn files_that_cannot_be_written_or_changed_since_are_refused() {
        let f = fixture(&[("one/a.rs", "abc"), ("one/ro.rs", "a"), ("one/bin", "a\0b")]);
        assert_eq!(f.refused("one/bin"), "a binary file");
        fs::write(f.path("one/latin"), [b'a', 0xe9]).unwrap();
        assert_eq!(f.refused("one/latin"), "not UTF-8 text");
        fs::write(f.path("one/big"), vec![b'a'; 5 * 1024 * 1024 + 1]).unwrap();
        assert_eq!(f.refused("one/big"), "larger than 5 MiB");
        let mut mode = fs::metadata(f.path("one/ro.rs")).unwrap().permissions();
        mode.set_readonly(true);
        fs::set_permissions(f.path("one/ro.rs"), mode).unwrap();
        assert_eq!(f.refused("one/ro.rs"), "read-only");
        let mut old = f.change("one/a.rs", 0..1, "x");
        old.disk.len = 9;
        assert_eq!(prepare(&f.roots, &old).unwrap_err().reason, "changed since");
        // Edits past the end are of another text.
        let past = f.change("one/a.rs", 2..9, "x");
        assert_eq!(
            prepare(&f.roots, &past).unwrap_err().reason,
            "changed since"
        );
    }

    #[test]
    fn a_change_keeps_every_other_byte_and_undoes_to_the_same() {
        for text in [
            "one two\nthree\n",
            "one two\r\nthree\r\n",
            "one two\r\nthree\nfour\r\n",
            "\u{feff}one two\r\nthree",
            "é😀 two\nthree",
        ] {
            let f = fixture(&[("one/a.rs", text)]);
            let editor = crate::doc::normalize(text).0;
            let (two, three) = (editor.find("two").unwrap(), editor.find("three").unwrap());
            let edits = [
                (0..0, "x\n".to_owned()),
                (two..two + 3, "2".to_owned()),
                (three..three + 5, "3\n3".to_owned()),
            ];
            let mut change = f.change("one/a.rs", 0..0, "");
            change.edits = to_raw(text, &edits);
            let file = prepare(&f.roots, &change).unwrap();
            let written = write_all(vec![file], false).unwrap();
            let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
            let (bom, body) = match text.strip_prefix(BOM) {
                Some(body) => (BOM, body),
                None => ("", text),
            };
            let expected = body
                .replace("two", "2")
                .replace("three", &format!("3{eol}3"));
            assert_eq!(f.text("one/a.rs"), format!("{bom}x{eol}{expected}"));
            let undo = UndoText::new(&written[0].applied);
            undo_file(&f.path("one"), Path::new("a.rs"), &undo, false).unwrap();
            assert_eq!(f.text("one/a.rs"), text);
        }
    }

    #[test]
    fn a_failure_anywhere_leaves_every_file_as_it_was() {
        let names = ["one/a.rs", "one/b.rs", "two/c.rs"];
        for failing in 0..names.len() {
            let f = fixture(&names.map(|n| (n, "text\r\n")));
            let files: Vec<_> = names.iter().map(|n| f.prepare(n, 0..4, "new")).collect();
            // Written by something else once every file was checked.
            fs::write(f.path(names[failing]), "theirs").unwrap();
            let failed = write_all(files, false).unwrap_err();
            assert_eq!(failed.error.reason, "changed since");
            assert_eq!(
                f.path(names[failing]).file_name(),
                failed.error.path.file_name()
            );
            assert!(failed.left.is_empty());
            for (n, name) in names.iter().enumerate() {
                let text = if n == failing { "theirs" } else { "text\r\n" };
                assert_eq!(f.text(name), text);
            }
        }
    }

    #[test]
    fn what_something_else_wrote_since_is_not_put_back() {
        let f = fixture(&[("one/a.rs", "a"), ("one/b.rs", "b")]);
        let files = vec![
            f.prepare("one/a.rs", 0..1, "x"),
            f.prepare("one/b.rs", 0..1, "y"),
        ];
        let written = write_all(files, false).unwrap();
        fs::write(f.path("one/a.rs"), "theirs").unwrap();
        let left = put_back(written);
        assert_eq!(left, [error(Path::new("a.rs"), "changed since")]);
        assert_eq!(f.text("one/a.rs"), "theirs");
        assert_eq!(f.text("one/b.rs"), "b");
    }

    #[test]
    fn files_written_lately_are_found_but_for_ignored_ones() {
        let f = fixture(&[
            ("one/old.rs", ""),
            ("one/sub/new.rs", ""),
            ("one/target/x.rs", ""),
            ("one/.git/index", ""),
            ("one/.gitignore", "target\n"),
        ]);
        let now = SystemTime::now();
        let set = |name: &str, at: SystemTime| {
            let file = fs::File::options().append(true).open(f.path(name)).unwrap();
            file.set_modified(at).unwrap();
        };
        let before = now - Duration::from_secs(60);
        set("one/old.rs", before);
        set("one/.gitignore", before);
        set("one/sub/new.rs", now);
        assert_eq!(
            changed_since(&f.path("one"), now),
            [f.path("one/sub/new.rs")]
        );
        assert_eq!(changed_since(&f.path("one"), before).len(), 3);
        assert!(changed_since(&f.path("one"), now + Duration::from_secs(9)).is_empty());
    }
}
