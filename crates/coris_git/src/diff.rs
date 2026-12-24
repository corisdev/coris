//! One file's diff, read with `git2` (it runs no external diff, textconv,
//! filter or hook), and one hunk turned back into a patch.

use std::ops::Range;
use std::path::{Path, PathBuf};

use git2::{Delta, DiffOptions, Patch};

use crate::repo::inside;
use crate::status::git_error;
use crate::{ChangeKind, DiffLine, DiffSide, FileDiff, Gap, GitError, Hunk, LineKind};

pub(crate) fn read(
    repo: &git2::Repository,
    root: &Path,
    path: &Path,
    side: DiffSide,
) -> Result<FileDiff, GitError> {
    inside(path)?;
    let mut options = DiffOptions::new();
    options.context_lines(3);
    let mut diff = match side {
        DiffSide::Unstaged => {
            options
                .include_untracked(true)
                .recurse_untracked_dirs(true)
                .show_untracked_content(true)
                .pathspec(path);
            repo.diff_index_to_workdir(None, Some(&mut options))
                .map_err(git_error)?
        }
        DiffSide::Staged => {
            // Without a pathspec, so a rename keeps both of its paths.
            let tree = match repo.head() {
                Ok(head) => Some(head.peel_to_tree().map_err(git_error)?),
                Err(_) => None,
            };
            let index = repo.index().map_err(git_error)?;
            repo.diff_tree_to_index(tree.as_ref(), Some(&index), Some(&mut options))
                .map_err(git_error)?
        }
        DiffSide::Commit | DiffSide::Proposed => {
            return Err(GitError::Command(
                "fatal: a commit's diff is read with commit_diffs".into(),
            ));
        }
    };
    if side == DiffSide::Staged {
        diff.find_similar(None).map_err(git_error)?;
    }

    let found = (0..diff.deltas().len()).find(|&i| {
        diff.get_delta(i)
            .is_some_and(|d| d.new_file().path() == Some(path) || d.old_file().path() == Some(path))
    });
    let Some(found) = found else {
        return Ok(empty(path, side));
    };
    convert(repo, root, &diff, found, path, side, None)
}

/// The working tree and the index against `rev`, every changed file, with
/// untracked ones (what an agent's "changes" mention sends). Read with
/// `git2`, like every other diff here.
pub(crate) fn to_rev(
    repo: &git2::Repository,
    root: &Path,
    rev: &str,
) -> Result<Vec<FileDiff>, GitError> {
    let tree = repo
        .revparse_single(rev)
        .and_then(|o| o.peel_to_tree())
        .map_err(git_error)?;
    let mut options = DiffOptions::new();
    options
        .context_lines(3)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true);
    let mut diff = repo
        .diff_tree_to_workdir_with_index(Some(&tree), Some(&mut options))
        .map_err(git_error)?;
    diff.find_similar(None).map_err(git_error)?;
    (0..diff.deltas().len())
        .map(|i| {
            let delta = diff.get_delta(i).expect("index from the same diff");
            let path = delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())
                .map(Path::to_path_buf)
                .unwrap_or_default();
            convert(repo, root, &diff, i, &path, DiffSide::Proposed, None)
        })
        .collect()
}

/// The trees a commit diff compares: the first parent's (none for a root
/// commit) and the commit's.
/// The changes of one commit against its first parent (research R6).
pub(crate) fn commit(
    repo: &git2::Repository,
    root: &Path,
    id: &crate::CommitId,
) -> Result<crate::CommitDiffs, GitError> {
    let oid = git2::Oid::from_str(&id.0).map_err(git_error)?;
    let commit = repo.find_commit(oid).map_err(git_error)?;
    let new = commit.tree().map_err(git_error)?;
    let old = match commit.parent(0) {
        Ok(parent) => Some(parent.tree().map_err(git_error)?),
        Err(_) => None,
    };
    let mut options = DiffOptions::new();
    options.context_lines(3);
    let mut diff = repo
        .diff_tree_to_tree(old.as_ref(), Some(&new), Some(&mut options))
        .map_err(git_error)?;
    diff.find_similar(None).map_err(git_error)?;
    let total_files = diff.deltas().len();
    let mut files = Vec::new();
    for i in 0..total_files.min(crate::COMMIT_DIFF_FILES) {
        let delta = diff.get_delta(i).expect("index from the same diff");
        let path = delta
            .new_file()
            .path()
            .or_else(|| delta.old_file().path())
            .map(Path::to_path_buf)
            .unwrap_or_default();
        files.push(convert(
            repo,
            root,
            &diff,
            i,
            &path,
            DiffSide::Commit,
            Some((old.as_ref(), &new)),
        )?);
    }
    Ok(crate::CommitDiffs { files, total_files })
}

pub(crate) type Trees<'a> = (Option<&'a git2::Tree<'a>>, &'a git2::Tree<'a>);

/// One delta of `diff` as our `FileDiff`, with the texts of both sides.
pub(crate) fn convert(
    repo: &git2::Repository,
    root: &Path,
    diff: &git2::Diff,
    found: usize,
    path: &Path,
    side: DiffSide,
    trees: Option<Trees>,
) -> Result<FileDiff, GitError> {
    let delta = diff.get_delta(found).expect("index from the same diff");
    let status = match delta.status() {
        Delta::Added | Delta::Copied => ChangeKind::Added,
        Delta::Deleted => ChangeKind::Deleted,
        Delta::Renamed => ChangeKind::Renamed,
        Delta::Untracked => ChangeKind::Untracked,
        Delta::Conflicted => ChangeKind::Conflicted,
        _ => ChangeKind::Modified,
    };
    let new_path = delta.new_file().path().unwrap_or(path).to_path_buf();
    let old_path_raw = delta.old_file().path().map(Path::to_path_buf);
    let old_path = match (&old_path_raw, status) {
        (Some(old), ChangeKind::Renamed) if *old != new_path => Some(old.clone()),
        _ => None,
    };
    let old_mode = u32::from(delta.old_file().mode());
    let new_mode = u32::from(delta.new_file().mode());
    let new_file = matches!(
        delta.status(),
        Delta::Added | Delta::Untracked | Delta::Copied
    );
    let deleted_file = delta.status() == Delta::Deleted;
    // Binary detection needs the content, which loading the patch does.
    let patch = Patch::from_diff(diff, found).map_err(git_error)?;
    let binary = patch
        .as_ref()
        .map_or(delta.flags().is_binary(), |p| p.delta().flags().is_binary());

    let old_name = old_path_raw.clone().unwrap_or_else(|| new_path.clone());
    let (old_text, new_text) = if binary {
        (None, None)
    } else {
        match side {
            DiffSide::Unstaged => (
                (!new_file).then(|| index_text(repo, &old_name)).flatten(),
                (!deleted_file)
                    .then(|| std::fs::read(root.join(&new_path)).ok())
                    .flatten()
                    .and_then(|b| String::from_utf8(b).ok()),
            ),
            DiffSide::Staged => (
                (!new_file).then(|| head_text(repo, &old_name)).flatten(),
                (!deleted_file)
                    .then(|| index_text(repo, &new_path))
                    .flatten(),
            ),
            DiffSide::Commit | DiffSide::Proposed => match trees {
                Some((old, new)) => (
                    (!new_file)
                        .then(|| old.and_then(|t| tree_text(repo, t, &old_name)))
                        .flatten(),
                    (!deleted_file)
                        .then(|| tree_text(repo, new, &new_path))
                        .flatten(),
                ),
                None => (None, None),
            },
        }
    };
    let old_offsets = old_text.as_deref().map(line_ranges).unwrap_or_default();
    let new_offsets = new_text.as_deref().map(line_ranges).unwrap_or_default();

    let (hunks, added, removed) = match patch {
        Some(patch) if !binary => hunks(&patch, &old_offsets, &new_offsets)?,
        _ => (Vec::new(), 0, 0),
    };

    Ok(FileDiff {
        path: new_path,
        old_path,
        side,
        status,
        binary,
        hunks,
        old_text,
        new_text,
        added,
        removed,
        new_file,
        deleted_file,
        old_mode,
        new_mode,
    })
}

/// The hunks of `patch`, with the line counts, the line numbers and the byte
/// ranges of each line in the texts the offsets come from.
fn hunks(
    patch: &Patch,
    old_offsets: &[Range<usize>],
    new_offsets: &[Range<usize>],
) -> Result<(Vec<Hunk>, usize, usize), GitError> {
    let mut hunks = Vec::new();
    let (mut added, mut removed) = (0, 0);
    for h in 0..patch.num_hunks() {
        let (info, count) = patch.hunk(h).map_err(git_error)?;
        let mut lines: Vec<DiffLine> = Vec::with_capacity(count);
        for l in 0..count {
            let line = patch.line_in_hunk(h, l).map_err(git_error)?;
            let origin = line.origin();
            if matches!(origin, '=' | '>' | '<') {
                if let Some(last) = lines.last_mut() {
                    last.no_newline = true;
                }
                continue;
            }
            let kind = match origin {
                '+' => LineKind::Added,
                '-' => LineKind::Removed,
                ' ' => LineKind::Context,
                _ => continue,
            };
            match kind {
                LineKind::Added => added += 1,
                LineKind::Removed => removed += 1,
                LineKind::Context => {}
            }
            let text = String::from_utf8_lossy(line.content());
            let text = text.strip_suffix('\n').unwrap_or(&text);
            let text = text.strip_suffix('\r').unwrap_or(text).to_owned();
            let old_no = line.old_lineno();
            let new_no = line.new_lineno();
            let range = |offsets: &[Range<usize>], no: Option<u32>| {
                no.and_then(|n| offsets.get(n as usize - 1).cloned())
            };
            lines.push(DiffLine {
                kind,
                old_no,
                new_no,
                text,
                no_newline: false,
                old_range: range(old_offsets, old_no),
                new_range: range(new_offsets, new_no),
            });
        }
        let header = String::from_utf8_lossy(info.header())
            .trim_end_matches(['\n', '\r'])
            .to_owned();
        hunks.push(Hunk {
            index: h,
            old_start: info.old_start(),
            old_lines: info.old_lines(),
            new_start: info.new_start(),
            new_lines: info.new_lines(),
            header,
            lines,
        });
    }
    Ok((hunks, added, removed))
}

/// The diff between two texts of one file, as an agent proposes or made it
/// (research R10). `None` is an absent file: a creation or a deletion.
pub fn diff_texts(path: &Path, old: Option<&str>, new: Option<&str>) -> FileDiff {
    let status = match (old, new) {
        (None, Some(_)) => ChangeKind::Added,
        (Some(_), None) => ChangeKind::Deleted,
        _ => ChangeKind::Modified,
    };
    let (hunks, added, removed) = text_hunks(path, old, new, false);
    FileDiff {
        path: path.to_path_buf(),
        old_path: None,
        side: DiffSide::Proposed,
        status,
        binary: false,
        hunks,
        old_text: old.map(str::to_owned),
        new_text: new.map(str::to_owned),
        added,
        removed,
        new_file: old.is_none(),
        deleted_file: new.is_none(),
        old_mode: if old.is_some() { 0o100644 } else { 0 },
        new_mode: if new.is_some() { 0o100644 } else { 0 },
    }
}

/// The hunks between two texts; with `ignore_whitespace`, a change of the
/// amount of whitespace or of whitespace at a line's end is no change
/// (`git diff -b`).
fn text_hunks(
    path: &Path,
    old: Option<&str>,
    new: Option<&str>,
    ignore_whitespace: bool,
) -> (Vec<Hunk>, usize, usize) {
    let mut options = DiffOptions::new();
    options
        .context_lines(3)
        .ignore_whitespace_change(ignore_whitespace)
        .ignore_whitespace_eol(ignore_whitespace);
    let patch = Patch::from_buffers(
        old.unwrap_or_default().as_bytes(),
        old.map(|_| path),
        new.unwrap_or_default().as_bytes(),
        new.map(|_| path),
        Some(&mut options),
    )
    .ok();
    let old_offsets = old.map(line_ranges).unwrap_or_default();
    let new_offsets = new.map(line_ranges).unwrap_or_default();
    patch
        .as_ref()
        .and_then(|p| hunks(p, &old_offsets, &new_offsets).ok())
        .unwrap_or_default()
}

/// Lines of a text that differ from an older one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowChange {
    /// `Added`, `Modified` or `Deleted`.
    pub kind: ChangeKind,
    /// Rows from 0; empty for `Deleted`, at the row after the removed lines.
    pub rows: Range<usize>,
}

/// The rows of `new` that differ from `old`, in order.
pub fn changed_rows(old: &str, new: &str) -> Vec<RowChange> {
    let mut options = DiffOptions::new();
    options.context_lines(0).interhunk_lines(0);
    let Ok(patch) = Patch::from_buffers(
        old.as_bytes(),
        None,
        new.as_bytes(),
        None,
        Some(&mut options),
    ) else {
        return Vec::new();
    };
    (0..patch.num_hunks())
        .filter_map(|i| patch.hunk(i).ok())
        .map(|(hunk, _)| {
            let (start, lines) = (hunk.new_start() as usize, hunk.new_lines() as usize);
            // A hunk without new lines names the line before it.
            let row = if lines == 0 { start } else { start - 1 };
            RowChange {
                kind: match (hunk.old_lines(), lines) {
                    (_, 0) => ChangeKind::Deleted,
                    (0, _) => ChangeKind::Added,
                    _ => ChangeKind::Modified,
                },
                rows: row..row + lines,
            }
        })
        .collect()
}

/// Where line `line` (from 0) of `then` is in `now`; `None` if it was changed
/// or removed. A `\r` at the end of a line makes no difference, nor does a
/// missing newline at the end of the text.
pub fn line_now(then: &str, now: &str, line: usize) -> Option<usize> {
    let whole = |text: &str| {
        let mut text = text.replace("\r\n", "\n");
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text
    };
    let (then, now) = (whole(then), whole(now));
    if line >= then.matches('\n').count() {
        return None;
    }
    let mut options = DiffOptions::new();
    options.context_lines(0).interhunk_lines(0);
    let (old, new) = (then.as_bytes(), now.as_bytes());
    let patch = Patch::from_buffers(old, None, new, None, Some(&mut options)).ok()?;
    let mut at = line;
    for (hunk, _) in (0..patch.num_hunks()).filter_map(|i| patch.hunk(i).ok()) {
        let (start, lines) = (hunk.old_start() as usize, hunk.old_lines() as usize);
        // A hunk without old lines names the line before it.
        let first = if lines == 0 { start } else { start - 1 };
        if line < first {
            break;
        }
        if line < first + lines {
            return None;
        }
        at = at + hunk.new_lines() as usize - lines;
    }
    Some(at)
}

/// Moves `changes` with an edit at `row` that added `delta` lines after it,
/// or removed them, until they are compared again.
pub fn shift_changes(changes: &mut [RowChange], row: usize, delta: isize) {
    let shift = |at: usize| {
        if at <= row {
            at
        } else {
            at.saturating_add_signed(delta).max(row + 1)
        }
    };
    for change in changes {
        change.rows = shift(change.rows.start)..shift(change.rows.end);
    }
}

/// The first row of the change after `row`, or before it: the one that holds
/// `row` is skipped. Wraps at both ends; `None` without changes.
pub fn next_change(changes: &[RowChange], row: usize, forward: bool) -> Option<usize> {
    let next = if forward {
        changes
            .iter()
            .find(|c| c.rows.start > row)
            .or(changes.first())
    } else {
        changes
            .iter()
            .rfind(|c| c.rows.start < row && c.rows.end <= row)
            .or(changes.last())
    };
    next.map(|c| c.rows.start)
}

impl FileDiff {
    /// The same diff read again from its texts with whitespace changes left
    /// out (`041`): VS Code's diff without "Show Leading/Trailing Whitespace
    /// Differences". A binary diff, or one without both texts read, stays.
    pub fn ignoring_whitespace(&self) -> FileDiff {
        if self.binary || (self.old_text.is_none() && self.new_text.is_none()) {
            return self.clone();
        }
        let (hunks, added, removed) = text_hunks(
            &self.path,
            self.old_text.as_deref(),
            self.new_text.as_deref(),
            true,
        );
        FileDiff {
            hunks,
            added,
            removed,
            ..self.clone()
        }
    }

    /// The unchanged lines before, between and after the hunks, read from
    /// the texts; none when the diff has no hunks or a text is missing
    /// (binary, added or deleted files).
    pub fn gaps(&self) -> Vec<Gap> {
        let (Some(old), Some(new)) = (self.old_text.as_deref(), self.new_text.as_deref()) else {
            return Vec::new();
        };
        if self.hunks.is_empty() {
            return Vec::new();
        }
        let (old_lines, new_lines) = (line_ranges(old), line_ranges(new));
        // The first old and new line after what each hunk covers.
        let mut next = (1u32, 1u32);
        let mut out = Vec::new();
        let mut push = |before: usize, from: (u32, u32), count: u32| {
            let lines: Vec<DiffLine> = (0..count)
                .filter_map(|i| {
                    let (old_no, new_no) = (from.0 + i, from.1 + i);
                    let old_range = old_lines.get(old_no as usize - 1)?.clone();
                    let new_range = new_lines.get(new_no as usize - 1)?.clone();
                    Some(DiffLine {
                        kind: LineKind::Context,
                        old_no: Some(old_no),
                        new_no: Some(new_no),
                        text: new[new_range.clone()].to_owned(),
                        no_newline: false,
                        old_range: Some(old_range),
                        new_range: Some(new_range),
                    })
                })
                .collect();
            if !lines.is_empty() {
                out.push(Gap { before, lines });
            }
        };
        // A hunk of 0 lines on a side starts after the line its header names.
        let first = |start: u32, len: u32| if len == 0 { start + 1 } else { start };
        for (ix, hunk) in self.hunks.iter().enumerate() {
            let start = (
                first(hunk.old_start, hunk.old_lines),
                first(hunk.new_start, hunk.new_lines),
            );
            push(ix, next, start.0.saturating_sub(next.0));
            next = (start.0 + hunk.old_lines, start.1 + hunk.new_lines);
        }
        let rest = (old_lines.len() as u32 + 1).saturating_sub(next.0);
        push(self.hunks.len(), next, rest);
        out
    }
}

fn empty(path: &Path, side: DiffSide) -> FileDiff {
    FileDiff {
        path: path.to_path_buf(),
        old_path: None,
        side,
        status: ChangeKind::Modified,
        binary: false,
        hunks: Vec::new(),
        old_text: None,
        new_text: None,
        added: 0,
        removed: 0,
        new_file: false,
        deleted_file: false,
        old_mode: 0,
        new_mode: 0,
    }
}

fn index_text(repo: &git2::Repository, path: &Path) -> Option<String> {
    let index = repo.index().ok()?;
    let entry = index.get_path(path, 0)?;
    let blob = repo.find_blob(entry.id).ok()?;
    String::from_utf8(blob.content().to_vec()).ok()
}

fn tree_text(repo: &git2::Repository, tree: &git2::Tree, path: &Path) -> Option<String> {
    let entry = tree.get_path(path).ok()?;
    let blob = repo.find_blob(entry.id()).ok()?;
    String::from_utf8(blob.content().to_vec()).ok()
}

fn head_text(repo: &git2::Repository, path: &Path) -> Option<String> {
    let tree = repo.head().ok()?.peel_to_tree().ok()?;
    let entry = tree.get_path(path).ok()?;
    let blob = repo.find_blob(entry.id()).ok()?;
    String::from_utf8(blob.content().to_vec()).ok()
}

/// The byte range of each line of `text`, without its `\n` or `\r\n`.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            let end = if i > start && text.as_bytes()[i - 1] == b'\r' {
                i - 1
            } else {
                i
            };
            out.push(start..end);
            start = i + 1;
        }
    }
    if start < text.len() {
        out.push(start..text.len());
    }
    out
}

/// One hunk as a minimal unified patch that `git apply` accepts.
pub fn hunk_patch(diff: &FileDiff, hunk: usize) -> String {
    let Some(h) = diff.hunks.get(hunk) else {
        return String::new();
    };
    let mut out = file_header(diff);
    push_hunk(&mut out, diff, h);
    out
}

/// The files' diffs as one unified patch, each file's header once, cut at
/// about `limit` bytes with a line that says so.
pub fn patch_text(diffs: &[FileDiff], limit: usize) -> String {
    let mut out = String::new();
    for diff in diffs {
        out.push_str(&file_header(diff));
        if diff.binary {
            out.push_str("Binary file\n");
        }
        for h in &diff.hunks {
            push_hunk(&mut out, diff, h);
        }
        if out.len() > limit {
            let mut cut = limit;
            while !out.is_char_boundary(cut) {
                cut -= 1;
            }
            out.truncate(cut);
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str("[diff cut here]\n");
            break;
        }
    }
    out
}

fn file_header(diff: &FileDiff) -> String {
    let old = diff.old_path.clone().unwrap_or_else(|| diff.path.clone());
    let show = |p: &PathBuf| p.display().to_string();
    let mut out = format!("diff --git a/{} b/{}\n", show(&old), show(&diff.path));
    if diff.new_file {
        out.push_str(&format!("new file mode {:06o}\n", diff.new_mode));
    } else if diff.deleted_file {
        out.push_str(&format!("deleted file mode {:06o}\n", diff.old_mode));
    }
    if diff.new_file {
        out.push_str("--- /dev/null\n");
    } else {
        out.push_str(&format!("--- a/{}\n", show(&old)));
    }
    if diff.deleted_file {
        out.push_str("+++ /dev/null\n");
    } else {
        out.push_str(&format!("+++ b/{}\n", show(&diff.path)));
    }
    out
}

fn push_hunk(out: &mut String, diff: &FileDiff, h: &Hunk) {
    out.push_str(&h.header);
    out.push('\n');
    for line in &h.lines {
        out.push(match line.kind {
            LineKind::Context => ' ',
            LineKind::Added => '+',
            LineKind::Removed => '-',
        });
        out.push_str(&line.text);
        if has_cr(diff, line) {
            out.push('\r');
        }
        out.push('\n');
        if line.no_newline {
            out.push_str("\\ No newline at end of file\n");
        }
    }
}

/// Whether the line ended in `\r\n` in its file (the text drops the `\r`).
fn has_cr(diff: &FileDiff, line: &DiffLine) -> bool {
    let (text, range) = match line.kind {
        LineKind::Added => (&diff.new_text, &line.new_range),
        _ => (&diff.old_text, &line.old_range),
    };
    match (text, range) {
        (Some(text), Some(range)) => text.as_bytes().get(range.end) == Some(&b'\r'),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        RowChange, changed_rows, diff_texts, line_now, line_ranges, next_change, patch_text,
        shift_changes,
    };
    use crate::{ChangeKind, DiffSide, LineKind};
    use std::ops::Range;
    use std::path::Path;

    #[test]
    fn changed_rows_are_exact() {
        let old: String = (1..=20).map(|i| format!("{i}\n")).collect();
        let changed_rows = |old: &str, new: &str| -> Vec<Range<usize>> {
            let changes = changed_rows(old, new);
            changes.into_iter().map(|c| c.rows).collect()
        };
        let rows = |new: &str| changed_rows(&old, new);
        assert!(rows(&old).is_empty());
        // Three lines apart: two changes. Side by side: one.
        assert_eq!(
            rows(&old.replace("\n5\n", "\nx\n").replace("\n9\n", "\ny\n")),
            [4..5, 8..9]
        );
        assert_eq!(
            rows(&old.replace("\n5\n6\n", "\nx\ny\nz\n")),
            [Range { start: 4, end: 7 }]
        );
        // Removed lines: the row after them, at the end the row past the last.
        let removed = |from: usize, to: usize| {
            let kept = (1..=20).filter(|i| !(from..=to).contains(i));
            rows(&kept.map(|i| format!("{i}\n")).collect::<String>())
        };
        assert_eq!(removed(5, 7), [Range { start: 4, end: 4 }]);
        assert_eq!(removed(1, 2), [Range { start: 0, end: 0 }]);
        assert_eq!(removed(19, 20), [Range { start: 18, end: 18 }]);
        // Only the final newline went.
        assert_eq!(rows(old.trim_end()), [Range { start: 19, end: 20 }]);
        assert_eq!(changed_rows("", "a\nb"), [Range { start: 0, end: 2 }]);
        assert_eq!(changed_rows("a\n", ""), [Range { start: 0, end: 0 }]);
    }

    #[test]
    fn a_line_is_found_in_the_text_as_it_is_now() {
        let then = "a\nb\nc\nd\n";
        let all = |now: &str| {
            (0..4)
                .map(|line| line_now(then, now, line))
                .collect::<Vec<_>>()
        };
        assert_eq!(all(then), [Some(0), Some(1), Some(2), Some(3)]);
        // Added above, removed above, changed, removed.
        assert_eq!(
            all("x\ny\na\nb\nc\nd\n"),
            [Some(2), Some(3), Some(4), Some(5)]
        );
        assert_eq!(all("c\nd\n"), [None, None, Some(0), Some(1)]);
        assert_eq!(all("a\nB\nc\nx\nd\n"), [Some(0), None, Some(2), Some(4)]);
        assert_eq!(all(""), [None; 4]);
        // Line endings, and none at the end.
        assert_eq!(all("a\r\nb\r\nx\r\nc\r\nd\r\n")[2..], [Some(3), Some(4)]);
        assert_eq!(all("a\nb\nc\nd"), all(then));
        assert_eq!(line_now("a\nb", "a\nb\nc\n", 1), Some(1));
        // Of equal lines, the one in the same place.
        assert_eq!(line_now("x\nx\nx\n", "x\nx\nx\nx\n", 1), Some(1));
        assert_eq!(line_now("", "a\n", 0), None);
        assert_eq!(line_now(then, then, 4), None);
    }

    fn change(kind: ChangeKind, rows: Range<usize>) -> RowChange {
        RowChange { kind, rows }
    }

    #[test]
    fn changed_rows_say_what_changed() {
        assert_eq!(
            changed_rows("a\nb\nc\nd\ne\n", "new\na\nB\nc\ne\n"),
            [
                change(ChangeKind::Added, 0..1),
                change(ChangeKind::Modified, 2..3),
                change(ChangeKind::Deleted, 4..4),
            ]
        );
    }

    #[test]
    fn changes_move_with_the_lines_typed_above_them() {
        let shifted = |row, delta| {
            let mut changes = [2..4, 6..6, 8..9].map(|r| change(ChangeKind::Modified, r));
            shift_changes(&mut changes, row, delta);
            changes.map(|c| c.rows)
        };
        assert_eq!(shifted(0, 2), [4..6, 8..8, 10..11]);
        // Inside a change it grows or shrinks; those above stay.
        assert_eq!(shifted(3, 1), [2..5, 7..7, 9..10]);
        assert_eq!(shifted(2, -1), [2..3, 5..5, 7..8]);
        // A change whose lines are all gone is empty.
        assert_eq!(shifted(4, -5), [2..4, 5..5, 5..5]);
    }

    #[test]
    fn the_next_change_wraps_and_the_previous_skips_its_own() {
        let rows = [2..5, 9..9, 20..21].map(|r| change(ChangeKind::Modified, r));
        let next = |row| next_change(&rows, row, true);
        let previous = |row| next_change(&rows, row, false);
        assert_eq!(
            [next(0), next(2), next(9), next(20)].map(Option::unwrap),
            [2, 9, 20, 2]
        );
        assert_eq!(
            [
                previous(30),
                previous(20),
                previous(9),
                previous(3),
                previous(0)
            ]
            .map(Option::unwrap),
            [20, 9, 2, 20, 20]
        );
        assert_eq!(next_change(&[], 3, true), None);
    }

    #[test]
    fn gaps_hold_the_unchanged_lines_around_the_hunks() {
        let old: String = (1..=20).map(|i| format!("{i}\n")).collect();
        let new = old
            .replace("\n5\n", "\nfive\n")
            .replace("\n15\n", "\n15\nnew\n");
        let diff = diff_texts(Path::new("a.txt"), Some(&old), Some(&new));
        assert_eq!(diff.hunks.len(), 2);
        let gaps = diff.gaps();
        let shape: Vec<(usize, u32, u32, usize)> = gaps
            .iter()
            .map(|g| {
                let first = &g.lines[0];
                (
                    g.before,
                    first.old_no.unwrap(),
                    first.new_no.unwrap(),
                    g.lines.len(),
                )
            })
            .collect();
        // Hunk 1 covers 2–8, hunk 2 covers 13–18 (13–19 new): lines 1,
        // 9–12 and 19–20 (20–21 new) are left out.
        assert_eq!(shape, [(0, 1, 1, 1), (1, 9, 9, 4), (2, 19, 20, 2)]);
        let last = &gaps[2].lines[1];
        assert_eq!(last.text, "20");
        assert_eq!(&new[last.new_range.clone().unwrap()], "20");
        assert_eq!(&old[last.old_range.clone().unwrap()], "20");
        assert!(
            gaps.iter()
                .flat_map(|g| &g.lines)
                .all(|l| l.kind == LineKind::Context)
        );

        // A new file is one hunk with nothing around it.
        assert!(
            diff_texts(Path::new("b.txt"), None, Some("x\n"))
                .gaps()
                .is_empty()
        );
        // So is a file whose every line changed.
        assert!(
            diff_texts(Path::new("c.txt"), Some("a\n"), Some("b\n"))
                .gaps()
                .is_empty()
        );
    }

    #[test]
    fn patch_text_names_each_file_once() {
        let a = diff_texts(
            Path::new("a.txt"),
            Some("1\n2\n3\n4\n5\n6\n7\n8\n9\n"),
            Some("x\n2\n3\n4\n5\n6\n7\n8\ny\n"),
        );
        let b = diff_texts(Path::new("b.txt"), None, Some("new\n"));
        let text = patch_text(&[a, b], 10_000);
        assert_eq!(text.matches("diff --git a/a.txt b/a.txt").count(), 1);
        assert_eq!(
            text.matches("@@").count(),
            6,
            "two hunks in a.txt, one in b.txt"
        );
        assert!(text.contains("-1\n+x\n"));
        assert!(text.contains("--- /dev/null\n+++ b/b.txt\n"));
        assert!(!text.contains("[diff cut here]"));
    }

    #[test]
    fn patch_text_is_cut_at_the_limit() {
        let big = "é line\n".repeat(1000);
        let a = diff_texts(Path::new("a.txt"), None, Some(&big));
        let b = diff_texts(Path::new("b.txt"), None, Some("new\n"));
        let text = patch_text(&[a, b], 101);
        assert!(text.ends_with("\n[diff cut here]\n"));
        assert!(text.len() <= 101 + "\n[diff cut here]\n".len());
        assert!(!text.contains("b.txt"));
    }

    #[test]
    fn diff_texts_of_a_created_file() {
        let d = diff_texts(Path::new("/w/a.txt"), None, Some("one\ntwo\n"));
        assert_eq!(d.side, DiffSide::Proposed);
        assert_eq!(d.status, ChangeKind::Added);
        assert!(d.new_file);
        assert_eq!((d.added, d.removed), (2, 0));
        assert_eq!(d.hunks.len(), 1);
    }

    #[test]
    fn diff_texts_of_a_deleted_file() {
        let d = diff_texts(Path::new("a.txt"), Some("one\n"), None);
        assert_eq!(d.status, ChangeKind::Deleted);
        assert!(d.deleted_file);
        assert_eq!((d.added, d.removed), (0, 1));
    }

    #[test]
    fn diff_texts_of_a_modified_file_keeps_ranges() {
        let old = "a\nb\nc\n";
        let new = "a\nB\nc\n";
        let d = diff_texts(Path::new("f"), Some(old), Some(new));
        assert_eq!((d.added, d.removed), (1, 1));
        let added = d.hunks[0]
            .lines
            .iter()
            .find(|l| l.kind == LineKind::Added)
            .unwrap();
        assert_eq!(&new[added.new_range.clone().unwrap()], "B");
    }

    #[test]
    fn diff_texts_of_equal_texts_is_empty() {
        let d = diff_texts(Path::new("f"), Some("same\n"), Some("same\n"));
        assert!(d.hunks.is_empty());
        assert_eq!((d.added, d.removed), (0, 0));
    }

    #[test]
    fn diff_texts_with_crlf_drops_the_cr_from_lines() {
        let d = diff_texts(Path::new("f"), Some("a\r\nb\r\n"), Some("a\r\nc\r\n"));
        let texts: Vec<&str> = d.hunks[0].lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["a", "b", "c"]);
    }

    #[test]
    fn line_ranges_skip_line_endings() {
        let text = "a\r\nbc\nd";
        let ranges = line_ranges(text);
        let lines: Vec<&str> = ranges.iter().map(|r| &text[r.clone()]).collect();
        assert_eq!(lines, ["a", "bc", "d"]);
    }
}
