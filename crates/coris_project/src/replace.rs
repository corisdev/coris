//! Replacing the matches of a search in files (`specs/072-replace-in-files`).
//!
//! [`apply`] is the rule, over a text: only listed lines that still read as
//! they were found are changed, and in them only the bytes of the matches.
//! [`replace_file`] does it to a file on disk and [`undo_file`] takes it
//! back. Nothing here starts a process.

use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::doc::{
    BOM, DiskVersion, Eol, MAX_FILE_BYTES, SavedMark, disk_version, dominant_eol, is_binary,
    write_raw,
};
use crate::search::{LineMatch, Matcher};

/// What the matches become.
#[derive(Debug, Clone)]
pub struct Replacement {
    pub matcher: Matcher,
    pub with: String,
    pub preserve_case: bool,
}

/// A line of the result list to replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// Zero-based line number.
    pub line: u32,
    /// The whole line as it was found.
    pub mark: SavedMark,
    /// Its first matches, this many.
    pub count: usize,
}

impl From<&LineMatch> for Listed {
    fn from(found: &LineMatch) -> Self {
        Self {
            line: found.line,
            mark: found.mark,
            count: found.count,
        }
    }
}

/// One replaced match: its place in the new text, and the old one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub at: usize,
    pub len: usize,
    pub old: String,
}

/// What became of a listed line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineOutcome {
    /// `matches` changed, which made the line this many lines longer.
    Replaced { matches: usize, added: usize },
    /// The line is gone or reads otherwise now; it was left alone.
    Changed,
    /// Every match would become what it is.
    Same,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub text: String,
    pub pieces: Vec<Piece>,
    /// One for each listed line, in order.
    pub outcomes: Vec<LineOutcome>,
}

impl Applied {
    /// The changes by their ranges in the old text, in order.
    pub fn edits(&self) -> Vec<(Range<usize>, String)> {
        let (mut new, mut old) = (0, 0);
        self.pieces
            .iter()
            .map(|p| {
                let start = old + p.at - new;
                new = p.at + p.len;
                old = start + p.old.len();
                (start..old, self.text[p.at..new].to_owned())
            })
            .collect()
    }
}

/// Replaces the listed lines of `text`; `eol` is what a line break in the
/// new text becomes. `listed` is in line order.
pub fn apply(text: &str, listed: &[Listed], with: &Replacement, eol: &str) -> Applied {
    let mut out = String::with_capacity(text.len());
    let mut pieces = Vec::new();
    let mut outcomes = Vec::with_capacity(listed.len());
    let mut left = listed.iter().peekable();
    let body = text.strip_prefix(BOM).unwrap_or(text);
    let mut start = text.len() - body.len();
    // The text before this is in `out`.
    let mut copied = 0;
    for (number, raw) in body.split('\n').enumerate() {
        if left.peek().is_none() {
            break;
        }
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(listed) = left.next_if(|l| l.line as usize == number) {
            outcomes.push(if listed.mark.is_modified(line) {
                LineOutcome::Changed
            } else {
                let (mut matches, mut added) = (0, 0);
                for range in with.matcher.ranges(line).into_iter().take(listed.count) {
                    let new =
                        with.matcher
                            .replacement(line, &range, &with.with, with.preserve_case);
                    let old = &line[range.clone()];
                    if new == old {
                        continue;
                    }
                    matches += 1;
                    added += new.matches('\n').count();
                    let new = if eol == "\n" {
                        new
                    } else {
                        new.replace('\n', eol)
                    };
                    out.push_str(&text[copied..start + range.start]);
                    copied = start + range.end;
                    pieces.push(Piece {
                        at: out.len(),
                        len: new.len(),
                        old: old.to_owned(),
                    });
                    out.push_str(&new);
                }
                if matches == 0 {
                    LineOutcome::Same
                } else {
                    LineOutcome::Replaced { matches, added }
                }
            });
        }
        start += raw.len() + 1;
    }
    // Lines past the end of the text.
    outcomes.resize(listed.len(), LineOutcome::Changed);
    out.push_str(&text[copied..]);
    Applied {
        text: out,
        pieces,
        outcomes,
    }
}

/// Where `offset` goes when `edits`, in text order, are made.
pub fn moved(offset: usize, edits: &[(Range<usize>, String)]) -> usize {
    let (mut removed, mut added) = (0, 0);
    for (range, new) in edits {
        if range.end <= offset {
            removed += range.len();
            added += new.len();
        } else if range.start < offset {
            return range.start - removed + added + new.len();
        }
    }
    offset - removed + added
}

/// What it takes to put a text back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoText {
    pieces: Vec<Piece>,
    /// The text as the replacement left it.
    left: SavedMark,
}

impl UndoText {
    pub fn new(applied: &Applied) -> Self {
        Self {
            pieces: applied.pieces.clone(),
            left: SavedMark::new(&applied.text),
        }
    }

    /// The text before, or `None` when `text` is not as it was left.
    pub fn undo(&self, text: &str) -> Option<String> {
        if self.left.is_modified(text) {
            return None;
        }
        let mut out = String::with_capacity(text.len());
        let mut copied = 0;
        for piece in &self.pieces {
            out.push_str(&text[copied..piece.at]);
            out.push_str(&piece.old);
            copied = piece.at + piece.len;
        }
        out.push_str(&text[copied..]);
        Some(out)
    }
}

/// A file that was left as it is, and why.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{path}: {reason}", path = path.display())]
pub struct FileError {
    /// Relative to its folder.
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDone {
    /// Over the file as it is on disk: with its line endings and its byte
    /// order mark.
    pub applied: Applied,
    pub disk: DiskVersion,
}

fn io(e: std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "no longer there".to_owned(),
        _ => e.to_string(),
    }
}

/// The search follows no link, so neither the file nor a directory on the
/// way to it may have become one.
pub(crate) fn not_through_a_link(root: &Path, rel: &Path) -> Result<(), String> {
    let real = std::fs::canonicalize(root.join(rel)).map_err(io)?;
    if real != std::fs::canonicalize(root).map_err(io)?.join(rel) {
        return Err("reached through a link".into());
    }
    Ok(())
}

/// The file's text and version, if it is one that may be written.
pub(crate) fn read(root: &Path, rel: &Path) -> Result<(String, DiskVersion), String> {
    not_through_a_link(root, rel)?;
    let path = root.join(rel);
    let meta = std::fs::metadata(&path).map_err(io)?;
    if !meta.is_file() {
        return Err("not a file".into());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err("larger than 5 MiB".into());
    }
    if meta.permissions().readonly() {
        return Err("read-only".into());
    }
    let disk = disk_version(&path).ok_or("no longer there")?;
    let bytes = std::fs::read(&path).map_err(io)?;
    if is_binary(&bytes) {
        return Err("a binary file".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "not UTF-8 text")?;
    Ok((text, disk))
}

/// Writes `text` over the file that was read as `known`.
fn write(path: &Path, text: &str, known: DiskVersion, sync: bool) -> Result<DiskVersion, String> {
    if disk_version(path) != Some(known) {
        return Err("changed while it was being replaced".into());
    }
    write_raw(path, text.as_bytes(), sync).map_err(|e| e.reason)
}

/// Replaces the listed lines in the file `root/rel`, by rename, so it is
/// never half written; `sync` waits for the disk. Not written when nothing
/// changed.
pub fn replace_file(
    root: &Path,
    rel: &Path,
    listed: &[Listed],
    with: &Replacement,
    sync: bool,
) -> Result<FileDone, FileError> {
    let run = || {
        let (text, known) = read(root, rel)?;
        let eol = match dominant_eol(&text) {
            Eol::Lf => "\n",
            Eol::Crlf => "\r\n",
        };
        let applied = apply(&text, listed, with, eol);
        let disk = if applied.pieces.is_empty() {
            known
        } else {
            write(&root.join(rel), &applied.text, known, sync)?
        };
        Ok(FileDone { applied, disk })
    };
    run().map_err(|reason| FileError {
        path: rel.to_owned(),
        reason,
    })
}

/// Puts the file `root/rel` back. `None`: it is gone or changed since, and
/// was left alone.
pub fn undo_file(
    root: &Path,
    rel: &Path,
    undo: &UndoText,
    sync: bool,
) -> Result<Option<(String, DiskVersion)>, FileError> {
    let run = || {
        if !root.join(rel).exists() {
            return Ok(None);
        }
        let (text, known) = read(root, rel)?;
        let Some(before) = undo.undo(&text) else {
            return Ok(None);
        };
        let disk = write(&root.join(rel), &before, known, sync)?;
        Ok(Some((before, disk)))
    };
    run().map_err(|reason| FileError {
        path: rel.to_owned(),
        reason,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;
    use crate::search::Query;

    fn to(query: Query, with: &str) -> Replacement {
        Replacement {
            matcher: query.matcher().unwrap(),
            with: with.into(),
            preserve_case: false,
        }
    }

    fn plain(text: &str, with: &str) -> Replacement {
        to(
            Query {
                text: text.into(),
                ..Query::default()
            },
            with,
        )
    }

    fn regex(text: &str, with: &str) -> Replacement {
        to(
            Query {
                text: text.into(),
                regex: true,
                ..Query::default()
            },
            with,
        )
    }

    fn listed(with: &Replacement, text: &str) -> Vec<Listed> {
        let text = text.strip_prefix(BOM).unwrap_or(text);
        with.matcher.lines(text).iter().map(Listed::from).collect()
    }

    fn all(text: &str, with: &Replacement, eol: &str) -> Applied {
        apply(text, &listed(with, text), with, eol)
    }

    const TEXTS: &[(&str, &str)] = &[
        ("foo\nb foo foo\n", "quux\nb quux quux\n"),
        ("foo\r\nb foo\r\n", "quux\r\nb quux\r\n"),
        ("foo\r\nb\nfoo\n\r\n", "quux\r\nb\nquux\n\r\n"),
        ("\u{feff}foo\nfoo", "\u{feff}quux\nquux"),
        ("a\nno end foo", "a\nno end quux"),
        ("ệ foo ệ\n日本foo\n", "ệ quux ệ\n日本quux\n"),
    ];

    #[test]
    fn only_the_bytes_of_the_matches_change_and_undo_gives_them_back() {
        let with = plain("foo", "quux");
        for (before, after) in TEXTS {
            let applied = all(before, &with, "\n");
            assert_eq!(applied.text, *after);
            let undo = UndoText::new(&applied);
            assert_eq!(undo.undo(after).as_deref(), Some(*before));
            assert_eq!(undo.undo("something else"), None);
            // The same through a file.
            let d = tempdir().unwrap();
            let (root, rel) = (d.path(), Path::new("f"));
            fs::write(root.join(rel), before).unwrap();
            let lines = listed(&with, before);
            let done = replace_file(root, rel, &lines, &with, false).unwrap();
            assert_eq!(fs::read(root.join(rel)).unwrap(), after.as_bytes());
            assert_eq!(disk_version(&root.join(rel)), Some(done.disk));
            let undo = UndoText::new(&done.applied);
            assert!(undo_file(root, rel, &undo, true).unwrap().is_some());
            assert_eq!(fs::read(root.join(rel)).unwrap(), before.as_bytes());
        }
    }

    #[test]
    fn the_edits_name_the_old_ranges() {
        let applied = all("foo a foo\nfoo", &plain("foo", "x"), "\n");
        let x = || "x".to_owned();
        let edits = applied.edits();
        assert_eq!(edits, [(0..3, x()), (6..9, x()), (10..13, x())]);
        assert_eq!(moved(5, &edits), 3);
        assert_eq!(moved(7, &edits), 5, "in a match: after it");
        assert_eq!(moved(13, &edits), applied.text.len());
    }

    #[test]
    fn a_line_that_changed_moved_or_went_is_left_alone() {
        let with = plain("foo", "bar");
        let lines = listed(&with, "foo 1\nfoo 2\nfoo 3\nfoo 4");
        let now = "foo 1\nfoo two\nfoo 3";
        let applied = apply(now, &lines, &with, "\n");
        assert_eq!(applied.text, "bar 1\nfoo two\nbar 3");
        let done = LineOutcome::Replaced {
            matches: 1,
            added: 0,
        };
        assert_eq!(
            applied.outcomes,
            [done, LineOutcome::Changed, done, LineOutcome::Changed]
        );
        // One line more above: every line stands elsewhere.
        let applied = apply("new\nfoo 1\nfoo 2", &lines[..2], &with, "\n");
        assert!(applied.pieces.is_empty());
    }

    #[test]
    fn a_change_past_the_cut_of_a_long_line_is_seen() {
        let long = format!("foo {} foo", "a".repeat(1000));
        let with = plain("foo", "bar");
        let lines = listed(&with, &long);
        assert_eq!(lines[0].count, 2);
        assert_eq!(all(&long, &with, "\n").pieces.len(), 2);
        let applied = apply(&format!("{long}!"), &lines, &with, "\n");
        assert_eq!(applied.outcomes, [LineOutcome::Changed]);
    }

    #[test]
    fn only_the_listed_matches_once_each() {
        let with = plain("a", "aa");
        let mut lines = listed(&with, "a a a");
        assert_eq!(apply("a a a", &lines, &with, "\n").text, "aa aa aa");
        lines[0].count = 2;
        assert_eq!(apply("a a a", &lines, &with, "\n").text, "aa aa a");
        assert_eq!(apply("a a a", &[], &with, "\n").text, "a a a");
    }

    #[test]
    fn a_match_that_stays_the_same_is_not_a_change() {
        let applied = all("foo\nFoo foo", &plain("foo", "foo"), "\n");
        assert_eq!(applied.text, "foo\nfoo foo");
        assert_eq!(
            applied.outcomes,
            [
                LineOutcome::Same,
                LineOutcome::Replaced {
                    matches: 1,
                    added: 0
                }
            ]
        );
    }

    #[test]
    fn a_line_break_in_the_new_text_takes_the_ending_of_the_file() {
        let with = regex("(b)(c)", r"$1\n$2");
        let applied = all("abc\r\nbc", &with, "\r\n");
        assert_eq!(applied.text, "ab\r\nc\r\nb\r\nc");
        assert_eq!(
            applied.outcomes[0],
            LineOutcome::Replaced {
                matches: 1,
                added: 1
            }
        );
        let d = tempdir().unwrap();
        fs::write(d.path().join("f"), "bc\r\nx\r\n").unwrap();
        let lines = listed(&with, "bc");
        replace_file(d.path(), Path::new("f"), &lines, &with, false).unwrap();
        assert_eq!(fs::read(d.path().join("f")).unwrap(), b"b\r\nc\r\nx\r\n");
    }

    /// SC-005: what the list shows is what is written.
    #[test]
    fn the_preview_is_what_is_written() {
        let short = "getName() user User USER my_user-name $5 \u{1ec7}";
        let long = format!("{short} {}", "z".repeat(400));
        let cases = [
            (r"get(\w+)\(\)", r"$1()"),
            (r"get(\w+)\(\)", r"$0 $& $$ $2 $10 \n \t \\"),
            (r"(x)?user", "[$1]client"),
            (r"^get", "Set"),
            (r"\buser\b", "client"),
            (r"(\w+)_(\w+)-(\w+)", "$3_$2-$1"),
            ("user", "client"),
            ("my_user-name", "one_two-three"),
        ];
        for (query, new) in cases {
            for (is_regex, case) in [(true, false), (true, true), (false, true), (false, false)] {
                for text in [short, long.as_str()] {
                    let mut with = if is_regex {
                        regex(query, new)
                    } else {
                        plain(query, new)
                    };
                    with.preserve_case = case;
                    let Some(line) = with.matcher.lines(text).pop() else {
                        continue;
                    };
                    let shown: Vec<String> = (0..line.ranges.len())
                        .map(|i| with.matcher.preview(&line, i, new, case).unwrap())
                        .collect();
                    // Every match, also those that stay the same.
                    let written: Vec<String> = with
                        .matcher
                        .ranges(text)
                        .iter()
                        .map(|r| with.matcher.replacement(text, r, new, case))
                        .collect();
                    assert_eq!(shown, written, "{query} -> {new} in {text}");
                    let mut expected = text.to_owned();
                    let ranges = with.matcher.ranges(text);
                    for (range, new) in ranges.into_iter().zip(&shown).rev() {
                        expected.replace_range(range, new);
                    }
                    assert_eq!(all(text, &with, "\n").text, expected);
                }
            }
        }
    }

    #[test]
    fn a_file_that_may_not_be_written_says_why() {
        let d = tempdir().unwrap();
        let root = d.path();
        let with = plain("foo", "bar");
        let lines = listed(&with, "foo");
        let why = |rel: &str| {
            replace_file(root, Path::new(rel), &lines, &with, false)
                .unwrap_err()
                .reason
        };
        assert_eq!(why("gone"), "no longer there");
        fs::create_dir(root.join("dir")).unwrap();
        assert_eq!(why("dir"), "not a file");
        fs::write(root.join("latin"), b"foo\n\xff").unwrap();
        assert_eq!(why("latin"), "not UTF-8 text");
        fs::write(root.join("bin"), b"foo\n\0").unwrap();
        assert_eq!(why("bin"), "a binary file");
        fs::write(root.join("big"), vec![b'a'; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert_eq!(why("big"), "larger than 5 MiB");
        fs::write(root.join("locked"), "foo").unwrap();
        let mut permissions = fs::metadata(root.join("locked")).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(root.join("locked"), permissions).unwrap();
        assert_eq!(why("locked"), "read-only");
        assert_eq!(fs::read(root.join("latin")).unwrap(), b"foo\n\xff");
    }

    #[test]
    fn a_file_changed_after_it_was_read_is_not_written() {
        let d = tempdir().unwrap();
        fs::write(d.path().join("f"), "foo").unwrap();
        let (_, known) = read(d.path(), Path::new("f")).unwrap();
        fs::write(d.path().join("f"), "longer").unwrap();
        let why = write(&d.path().join("f"), "bar", known, false).unwrap_err();
        assert_eq!(why, "changed while it was being replaced");
        assert_eq!(fs::read_to_string(d.path().join("f")).unwrap(), "longer");
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_that_became_a_link_is_not_followed() {
        let (d, out) = (tempdir().unwrap(), tempdir().unwrap());
        fs::write(out.path().join("f"), "foo").unwrap();
        std::os::unix::fs::symlink(out.path(), d.path().join("dir")).unwrap();
        let with = plain("foo", "bar");
        let lines = listed(&with, "foo");
        let e = replace_file(d.path(), Path::new("dir/f"), &lines, &with, false).unwrap_err();
        assert_eq!(e.reason, "reached through a link");
        assert_eq!(fs::read_to_string(out.path().join("f")).unwrap(), "foo");
    }

    #[test]
    fn nothing_is_written_when_nothing_changes() {
        let d = tempdir().unwrap();
        fs::write(d.path().join("f"), "foo").unwrap();
        let before = disk_version(&d.path().join("f"));
        let with = plain("foo", "foo");
        let lines = listed(&with, "foo");
        let done = replace_file(d.path(), Path::new("f"), &lines, &with, true).unwrap();
        assert_eq!((Some(done.disk), done.applied.pieces.len()), (before, 0));
        assert_eq!(disk_version(&d.path().join("f")), before);
    }

    #[test]
    fn undo_leaves_a_file_that_changed_or_went() {
        let d = tempdir().unwrap();
        let (root, rel) = (d.path(), Path::new("f"));
        fs::write(root.join(rel), "foo").unwrap();
        let with = plain("foo", "bar");
        let done = replace_file(root, rel, &listed(&with, "foo"), &with, false).unwrap();
        let undo = UndoText::new(&done.applied);
        fs::write(root.join(rel), "bar!").unwrap();
        assert_eq!(undo_file(root, rel, &undo, false), Ok(None));
        assert_eq!(fs::read_to_string(root.join(rel)).unwrap(), "bar!");
        fs::remove_file(root.join(rel)).unwrap();
        assert_eq!(undo_file(root, rel, &undo, false), Ok(None));
    }

    #[test]
    #[ignore = "timing; run with --release -- --ignored"]
    fn ten_thousand_matches_in_a_thousand_files_are_fast() {
        let d = tempdir().unwrap();
        let body = "let colour = 1;\n".repeat(10) + &"fill fill fill fill\n".repeat(400);
        for i in 0..1000 {
            fs::write(d.path().join(format!("f{i}")), &body).unwrap();
        }
        let with = plain("colour", "color");
        let lines = listed(&with, &body);
        let start = std::time::Instant::now();
        for i in 0..1000 {
            let rel = PathBuf::from(format!("f{i}"));
            let done = replace_file(d.path(), &rel, &lines, &with, false).unwrap();
            assert_eq!(done.applied.pieces.len(), 10);
        }
        println!("replaced in {:?}", start.elapsed());
        assert!(start.elapsed().as_secs() < 3);
    }
}
