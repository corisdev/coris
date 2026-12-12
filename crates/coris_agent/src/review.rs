//! Review after the write (research R5): the agent's writes land at once,
//! and the user keeps or rejects them per hunk, file or turn.
//!
//! The store is pure. For each turn and file it holds the text before the
//! turn's first change and the agent's latest text, with one state per hunk
//! of `coris_git::diff_texts`. Reject reverses hunks against the file's
//! current text, only where they still apply.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use std::ops::Range;

use coris_git::{FileDiff, Hunk, LineKind, diff_texts};
use serde::{Deserialize, Serialize};

use crate::ChangeTally;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HunkState {
    Pending,
    Kept,
    Rejected,
}

/// How a change reached Coris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeSource {
    /// Through `fs/write_text_file`.
    FsWrite,
    /// Written by the agent itself, seen by snapshot.
    Snapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct FileChange {
    /// `None`: the turn created the file.
    before: Option<String>,
    /// `None`: the turn deleted the file.
    after: Option<String>,
    hunks: Vec<HunkState>,
    source: ChangeSource,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct TurnChanges {
    turn: u32,
    files: BTreeMap<PathBuf, FileChange>,
}

/// One file of a turn, as the review tab shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReview {
    pub path: PathBuf,
    pub diff: FileDiff,
    pub states: Vec<HunkState>,
    pub source: ChangeSource,
}

/// A pending hunk as the editor marks it: the zero-based rows of the
/// agent's text it covers (one row where it only removed lines).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingHunk {
    pub turn: u32,
    pub hunk: usize,
    pub rows: Range<usize>,
}

/// The file changed since the agent's write, so the hunk no longer applies
/// (US3a.6).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{} changed since; this hunk no longer applies", .path.display())]
pub struct NoLongerApplies {
    pub path: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewStore {
    turns: Vec<TurnChanges>,
}

impl ReviewStore {
    /// Records a change of `path` in `turn`. A later change of the same file
    /// in the same turn keeps the first `before`.
    pub fn record(
        &mut self,
        turn: u32,
        path: &Path,
        before: Option<&str>,
        after: Option<&str>,
        source: ChangeSource,
    ) {
        let index = match self.turns.iter().position(|t| t.turn == turn) {
            Some(i) => i,
            None => {
                self.turns.push(TurnChanges {
                    turn,
                    files: BTreeMap::new(),
                });
                self.turns.len() - 1
            }
        };
        let files = &mut self.turns[index].files;
        let change = files.entry(path.to_path_buf()).or_insert(FileChange {
            before: before.map(str::to_owned),
            after: None,
            hunks: Vec::new(),
            source,
        });
        change.after = after.map(str::to_owned);
        let count = diff_texts(path, change.before.as_deref(), change.after.as_deref())
            .hunks
            .len();
        change.hunks = vec![HunkState::Pending; count];
        if change.hunks.is_empty() {
            files.remove(path);
        }
    }

    /// The turns that changed files, oldest first.
    pub fn turns(&self) -> Vec<u32> {
        self.turns.iter().map(|t| t.turn).collect()
    }

    pub fn files(&self, turn: u32) -> Vec<FileReview> {
        let Some(t) = self.turn(turn) else {
            return Vec::new();
        };
        t.files
            .iter()
            .map(|(path, change)| FileReview {
                path: path.clone(),
                diff: diff_texts(path, change.before.as_deref(), change.after.as_deref()),
                states: change.hunks.clone(),
                source: change.source,
            })
            .collect()
    }

    /// Marks one hunk, or every pending hunk of the file, as kept.
    pub fn keep(&mut self, turn: u32, path: &Path, hunk: Option<usize>) {
        if let Some(change) = self.change_mut(turn, path) {
            for (i, state) in change.hunks.iter_mut().enumerate() {
                if *state == HunkState::Pending && hunk.is_none_or(|h| h == i) {
                    *state = HunkState::Kept;
                }
            }
        }
    }

    /// Reverses one hunk, or every pending hunk of the file, against its
    /// `current` text (`None`: the file is absent). Returns the text to
    /// write, `None` meaning delete the file; or `NoLongerApplies`, leaving
    /// the states as they were.
    pub fn reject(
        &mut self,
        turn: u32,
        path: &Path,
        hunk: Option<usize>,
        current: Option<&str>,
    ) -> Result<Option<String>, NoLongerApplies> {
        let no = || NoLongerApplies {
            path: path.to_path_buf(),
        };
        let change = self.change_mut(turn, path).ok_or_else(no)?;
        let chosen: Vec<usize> = (0..change.hunks.len())
            .filter(|&i| change.hunks[i] == HunkState::Pending && hunk.is_none_or(|h| h == i))
            .collect();
        if chosen.is_empty() {
            return Err(no());
        }
        let all_pending = change.hunks.iter().all(|s| *s == HunkState::Pending);
        let whole = chosen.len() == change.hunks.len() && all_pending;
        let result = if whole && current == change.after.as_deref() {
            // Nothing changed since the agent's write: back to before.
            change.before.clone()
        } else {
            let current = current.ok_or_else(no)?;
            let diff = diff_texts(path, change.before.as_deref(), change.after.as_deref());
            let mut text = current.to_owned();
            // Newest position first, so earlier offsets stay valid.
            for &i in chosen.iter().rev() {
                text = reverse_hunk(&text, &diff, &diff.hunks[i]).ok_or_else(no)?;
            }
            Some(text)
        };
        for i in chosen {
            change.hunks[i] = HunkState::Rejected;
        }
        Ok(result)
    }

    /// Rejects every pending hunk of a turn. `current` gives each file's
    /// text now. Returns, per file, the text to write or the failure.
    #[allow(clippy::type_complexity)]
    pub fn reject_turn(
        &mut self,
        turn: u32,
        current: impl Fn(&Path) -> Option<String>,
    ) -> Vec<(PathBuf, Result<Option<String>, NoLongerApplies>)> {
        let paths: Vec<PathBuf> = self
            .turn(turn)
            .map(|t| {
                t.files
                    .iter()
                    .filter(|(_, c)| c.hunks.contains(&HunkState::Pending))
                    .map(|(p, _)| p.clone())
                    .collect()
            })
            .unwrap_or_default();
        paths
            .into_iter()
            .map(|path| {
                let result = self.reject(turn, &path, None, current(&path).as_deref());
                (path, result)
            })
            .collect()
    }

    /// Unreviewed hunks count as kept (US3a.7).
    pub fn close_turn(&mut self, turn: u32) {
        let paths: Vec<PathBuf> = self
            .turn(turn)
            .map(|t| t.files.keys().cloned().collect())
            .unwrap_or_default();
        for path in paths {
            self.keep(turn, &path, None);
        }
    }

    /// Pending hunks of `turn`.
    pub fn pending(&self, turn: u32) -> usize {
        self.turn(turn).map_or(0, |t| {
            t.files
                .values()
                .flat_map(|c| &c.hunks)
                .filter(|s| **s == HunkState::Pending)
                .count()
        })
    }

    /// Pending hunks of `path` in any turn, with their turn: what the editor
    /// gutter marks.
    pub fn pending_in(&self, path: &Path) -> Vec<(u32, FileReview)> {
        self.turns
            .iter()
            .filter(|t| {
                t.files
                    .get(path)
                    .is_some_and(|c| c.hunks.contains(&HunkState::Pending))
            })
            .flat_map(|t| {
                self.files(t.turn)
                    .into_iter()
                    .filter(|f| f.path == path)
                    .map(move |f| (t.turn, f))
            })
            .collect()
    }

    /// Pending hunks of `path` with the rows they cover, in row order: what
    /// the editor marks and ⌘Y / ⌘N act on (US3a.4).
    pub fn pending_hunks(&self, path: &Path) -> Vec<PendingHunk> {
        let mut out: Vec<PendingHunk> = self
            .pending_in(path)
            .into_iter()
            .flat_map(|(turn, file)| {
                file.diff
                    .hunks
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| file.states.get(*i) == Some(&HunkState::Pending))
                    .map(|(i, h)| PendingHunk {
                        turn,
                        hunk: i,
                        rows: hunk_rows(h),
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        out.sort_by_key(|h| (h.rows.start, h.turn));
        out
    }

    /// What the agent changed and the user did not reject.
    pub fn tally(&self) -> ChangeTally {
        let mut tally = ChangeTally::default();
        for t in &self.turns {
            for (path, change) in &t.files {
                let diff = diff_texts(path, change.before.as_deref(), change.after.as_deref());
                let mut counted = false;
                for (hunk, state) in diff.hunks.iter().zip(&change.hunks) {
                    if *state == HunkState::Rejected {
                        continue;
                    }
                    counted = true;
                    for line in &hunk.lines {
                        match line.kind {
                            coris_git::LineKind::Added => tally.added += 1,
                            coris_git::LineKind::Removed => tally.removed += 1,
                            coris_git::LineKind::Context => {}
                        }
                    }
                }
                if counted {
                    tally.files.insert(path.clone());
                }
            }
        }
        tally
    }

    fn turn(&self, turn: u32) -> Option<&TurnChanges> {
        self.turns.iter().find(|t| t.turn == turn)
    }

    fn change_mut(&mut self, turn: u32, path: &Path) -> Option<&mut FileChange> {
        self.turns
            .iter_mut()
            .find(|t| t.turn == turn)?
            .files
            .get_mut(path)
    }
}

/// `current` with `hunk` (of before → after) reversed: the hunk's new-side
/// lines, found in `current` nearest to where the agent wrote them, replaced
/// by its old-side lines. `None` when they are not there any more.
fn reverse_hunk(current: &str, diff: &FileDiff, hunk: &Hunk) -> Option<String> {
    let after = diff.new_text.as_deref().unwrap_or_default();
    let before = diff.old_text.as_deref().unwrap_or_default();
    let new_lines: Vec<&str> = hunk
        .lines
        .iter()
        .filter(|l| l.kind != coris_git::LineKind::Removed)
        .filter_map(|l| l.new_range.clone().map(|r| line_with_end(after, r)))
        .collect();
    let old_lines: Vec<&str> = hunk
        .lines
        .iter()
        .filter(|l| l.kind != coris_git::LineKind::Added)
        .filter_map(|l| l.old_range.clone().map(|r| line_with_end(before, r)))
        .collect();
    let lines: Vec<&str> = current.split_inclusive('\n').collect();
    // Where the agent's text starts, 0-based.
    let expected = (hunk.new_start as usize).saturating_sub(1);
    let at = if new_lines.is_empty() {
        (expected <= lines.len()).then_some(expected)?
    } else {
        let fits = |start: usize| {
            start + new_lines.len() <= lines.len()
                && lines[start..start + new_lines.len()]
                    .iter()
                    .zip(&new_lines)
                    .all(|(a, b)| {
                        a.trim_end_matches(['\n', '\r']) == b.trim_end_matches(['\n', '\r'])
                    })
        };
        (0..=lines.len())
            .filter(|&s| fits(s))
            .min_by_key(|&s| s.abs_diff(expected))?
    };
    let mut out = String::with_capacity(current.len());
    for l in &lines[..at] {
        out.push_str(l);
    }
    for l in &old_lines {
        out.push_str(l);
    }
    for l in &lines[at + new_lines.len()..] {
        out.push_str(l);
    }
    Some(out)
}

/// The line at `range` with its line ending, as the file has it.
fn line_with_end(text: &str, range: std::ops::Range<usize>) -> &str {
    let bytes = text.as_bytes();
    let mut end = range.end;
    if bytes.get(end) == Some(&b'\r') {
        end += 1;
    }
    if bytes.get(end) == Some(&b'\n') {
        end += 1;
    }
    &text[range.start..end]
}

/// The rows of the agent's text a hunk covers: its added lines, or the row
/// after the last kept line where it only removed lines.
fn hunk_rows(hunk: &Hunk) -> Range<usize> {
    let added: Vec<usize> = hunk
        .lines
        .iter()
        .filter(|l| l.kind == LineKind::Added)
        .filter_map(|l| l.new_no)
        .map(|n| n as usize - 1)
        .collect();
    match (added.iter().min(), added.iter().max()) {
        (Some(&first), Some(&last)) => first..last + 1,
        _ => {
            let row = hunk
                .lines
                .iter()
                .take_while(|l| l.kind != LineKind::Removed)
                .filter_map(|l| l.new_no)
                .last()
                .map_or(0, |n| n as usize);
            row..row + 1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn before() -> String {
        (1..=30).map(|n| format!("{n}\n")).collect()
    }

    /// Changes lines 2, 14 and 26: three hunks apart.
    fn three_hunks() -> String {
        before()
            .replacen("\n2\n", "\ntwo\n", 1)
            .replacen("\n14\n", "\nfourteen\n", 1)
            .replacen("\n26\n", "\ntwenty-six\n", 1)
    }

    fn store(before: Option<&str>, after: Option<&str>) -> ReviewStore {
        let mut s = ReviewStore::default();
        s.record(1, Path::new("/w/f"), before, after, ChangeSource::FsWrite);
        s
    }

    #[test]
    fn pending_hunks_give_the_rows_of_the_agent_text_in_order() {
        let mut s = store(Some(&before()), Some(&three_hunks()));
        let path = Path::new("/w/f");
        let rows: Vec<_> = s.pending_hunks(path).into_iter().map(|h| h.rows).collect();
        assert_eq!(rows, vec![1..2, 13..14, 25..26]);
        s.keep(1, path, Some(1));
        let left: Vec<_> = s.pending_hunks(path).into_iter().map(|h| h.hunk).collect();
        assert_eq!(left, vec![0, 2]);
        // A hunk that only removes lines marks the row after the last kept one.
        let s = store(Some(&before()), Some(&before().replacen("\n14\n", "\n", 1)));
        assert_eq!(s.pending_hunks(path)[0].rows, 13..14);
    }

    #[test]
    fn rejecting_a_created_file_deletes_it() {
        let mut s = store(None, Some("new\n"));
        let r = s.reject(1, Path::new("/w/f"), None, Some("new\n"));
        assert_eq!(r, Ok(None));
    }

    #[test]
    fn rejecting_a_deleted_file_restores_it() {
        let mut s = store(Some("old\n"), None);
        assert_eq!(
            s.reject(1, Path::new("/w/f"), None, None),
            Ok(Some("old\n".into()))
        );
    }

    #[test]
    fn rejecting_a_modified_file_restores_before() {
        let mut s = store(Some("a\nb\n"), Some("a\nB\n"));
        assert_eq!(
            s.reject(1, Path::new("/w/f"), None, Some("a\nB\n")),
            Ok(Some("a\nb\n".into()))
        );
        assert_eq!(s.tally(), ChangeTally::default());
    }

    #[test]
    fn rejecting_one_hunk_of_three_reverts_only_that_hunk() {
        let after = three_hunks();
        let mut s = store(Some(&before()), Some(&after));
        let review = &s.files(1)[0];
        assert_eq!(review.states.len(), 3);
        let text = s
            .reject(1, Path::new("/w/f"), Some(1), Some(&after))
            .unwrap()
            .unwrap();
        assert!(text.contains("\n14\n"));
        assert!(text.contains("two\n") && text.contains("twenty-six\n"));
        assert_eq!(
            s.files(1)[0].states,
            [HunkState::Pending, HunkState::Rejected, HunkState::Pending]
        );
        assert_eq!(s.tally().added, 2);
    }

    #[test]
    fn a_hunk_the_user_edited_no_longer_applies() {
        let after = three_hunks();
        let mut s = store(Some(&before()), Some(&after));
        let edited = after.replace("fourteen\n", "FOURTEEN by the user\n");
        let r = s.reject(1, Path::new("/w/f"), Some(1), Some(&edited));
        assert!(r.is_err());
        assert_eq!(s.pending(1), 3);
    }

    #[test]
    fn a_hunk_still_applies_when_the_user_edited_other_lines() {
        let after = three_hunks();
        let mut s = store(Some(&before()), Some(&after));
        // The user adds lines at the top, shifting everything down.
        let edited = format!("// header\n// more\n{after}");
        let text = s
            .reject(1, Path::new("/w/f"), Some(2), Some(&edited))
            .unwrap()
            .unwrap();
        assert!(text.starts_with("// header\n"));
        assert!(text.contains("\n26\n") && text.contains("fourteen\n"));
    }

    #[test]
    fn rejecting_the_whole_file_after_user_edits_reverses_each_hunk() {
        let after = three_hunks();
        let mut s = store(Some(&before()), Some(&after));
        let edited = after.replace("\n20\n", "\n20 (user)\n");
        let text = s
            .reject(1, Path::new("/w/f"), None, Some(&edited))
            .unwrap()
            .unwrap();
        assert_eq!(text, before().replace("\n20\n", "\n20 (user)\n"));
    }

    #[test]
    fn close_turn_keeps_pending_hunks() {
        let after = three_hunks();
        let mut s = store(Some(&before()), Some(&after));
        s.keep(1, Path::new("/w/f"), Some(0));
        s.close_turn(1);
        assert_eq!(s.pending(1), 0);
        assert!(s.files(1)[0].states.iter().all(|h| *h == HunkState::Kept));
        assert!(s.reject(1, Path::new("/w/f"), None, Some(&after)).is_err());
    }

    #[test]
    fn a_second_write_in_a_turn_keeps_the_first_before() {
        let mut s = store(Some("a\n"), Some("b\n"));
        s.record(
            1,
            Path::new("/w/f"),
            Some("b\n"),
            Some("c\n"),
            ChangeSource::Snapshot,
        );
        let f = &s.files(1)[0];
        assert_eq!(f.diff.old_text.as_deref(), Some("a\n"));
        assert_eq!(f.diff.new_text.as_deref(), Some("c\n"));
        assert_eq!(f.source, ChangeSource::FsWrite);
        // Writing the text back drops the file from the turn.
        s.record(
            1,
            Path::new("/w/f"),
            Some("c\n"),
            Some("a\n"),
            ChangeSource::FsWrite,
        );
        assert!(s.files(1).is_empty());
    }

    #[test]
    fn reject_turn_covers_every_file() {
        let mut s = ReviewStore::default();
        s.record(
            2,
            Path::new("/w/a"),
            Some("a\n"),
            Some("A\n"),
            ChangeSource::FsWrite,
        );
        s.record(
            2,
            Path::new("/w/b"),
            None,
            Some("b\n"),
            ChangeSource::Snapshot,
        );
        let out = s.reject_turn(2, |p| {
            Some(if p.ends_with("a") { "A\n" } else { "b\n" }.to_owned())
        });
        assert_eq!(
            out,
            [
                (PathBuf::from("/w/a"), Ok(Some("a\n".to_owned()))),
                (PathBuf::from("/w/b"), Ok(None)),
            ]
        );
    }
}
