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
use crate::saved::Marks;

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
pub(crate) struct FileChange {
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

/// One turn's change of one file, as the Timeline view lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEdit {
    pub turn: u32,
    /// `None`: the turn created the file.
    pub before: Option<String>,
    /// `None`: the turn deleted it.
    pub after: Option<String>,
    pub added: usize,
    pub removed: usize,
    /// Every hunk was rejected.
    pub rejected: bool,
}

/// A pending hunk as the editor marks it: the zero-based rows of the
/// agent's text it covers (one row where it only removed lines).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingHunk {
    pub turn: u32,
    pub hunk: usize,
    pub rows: Range<usize>,
}

/// Names one change of a session: a hunk of one file in one turn.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChangeRef {
    pub turn: u32,
    pub path: PathBuf,
    pub hunk: usize,
}

/// One change as the Review diff lists it (`030`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewChange {
    pub at: ChangeRef,
    pub hunk: Hunk,
    pub state: HunkState,
    pub source: ChangeSource,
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
    #[serde(skip)]
    revision: Revision,
    /// The files changed or decided on since they were last taken for
    /// saving, by turn (`070`).
    #[serde(skip)]
    unsaved: Marks<(u32, PathBuf)>,
}

/// Counts the store's changes, so a view can tell when to look again; not
/// part of what the store holds, so equal stores stay equal.
#[derive(Debug, Clone, Copy, Default)]
struct Revision(u64);

impl PartialEq for Revision {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Revision {}

impl ReviewStore {
    /// The store with these files, its turns in the order of `turns`;
    /// `None` when a file is of another turn.
    pub(crate) fn from_files(
        turns: Vec<u32>,
        files: Vec<(u32, PathBuf, FileChange)>,
    ) -> Option<Self> {
        let mut store = ReviewStore::default();
        store
            .turns
            .extend(turns.into_iter().map(|turn| TurnChanges {
                turn,
                files: BTreeMap::new(),
            }));
        for (turn, path, change) in files {
            let turn = store.turns.iter_mut().find(|t| t.turn == turn)?;
            turn.files.insert(path, change);
        }
        Some(store)
    }

    pub(crate) fn mark_unsaved(&mut self, files: impl IntoIterator<Item = (u32, PathBuf)>) {
        self.unsaved.0.extend(files);
    }

    pub(crate) fn mark_all_unsaved(&mut self) {
        let files = self.turns.iter().flat_map(|t| {
            let turn = t.turn;
            t.files.keys().map(move |path| (turn, path.clone()))
        });
        self.unsaved.0.extend(files);
    }

    /// The next file to save, `None` when it is no longer in the review; its
    /// mark goes.
    pub(crate) fn take_unsaved(&mut self) -> Option<((u32, PathBuf), Option<FileChange>)> {
        let (turn, path) = self.unsaved.0.pop_first()?;
        let change = self.turn(turn).and_then(|t| t.files.get(&path)).cloned();
        Some(((turn, path), change))
    }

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
        self.revision.0 += 1;
        self.unsaved.0.insert((turn, path.to_path_buf()));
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
        // A second write in the turn keeps the decision of a kept hunk whose
        // lines are the same as before (`030` R18). A hunk in the new diff
        // is on disk, so it cannot stay rejected.
        let old = diff_texts(path, change.before.as_deref(), change.after.as_deref());
        let mut kept: Vec<Vec<(LineKind, &str)>> = old
            .hunks
            .iter()
            .zip(&change.hunks)
            .filter(|(_, s)| **s == HunkState::Kept)
            .map(|(h, _)| changed_lines(h))
            .collect();
        change.after = after.map(str::to_owned);
        let new = diff_texts(path, change.before.as_deref(), change.after.as_deref());
        change.hunks = new
            .hunks
            .iter()
            .map(|h| {
                let lines = changed_lines(h);
                match kept.iter().position(|k| *k == lines) {
                    Some(i) => {
                        kept.remove(i);
                        HunkState::Kept
                    }
                    None => HunkState::Pending,
                }
            })
            .collect();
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
        self.revision.0 += 1;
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
        self.revision.0 += 1;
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

    /// Undoes the decision on one hunk (`030` FR-010). A kept hunk becomes
    /// pending and nothing is written (`Ok(None)`). A rejected hunk is put
    /// back against `current` (`None`: the file is absent) and becomes
    /// pending; the result is the text to write, `None` meaning delete the
    /// file. `NoLongerApplies` leaves the states as they were.
    #[allow(clippy::type_complexity)]
    pub fn undo(
        &mut self,
        turn: u32,
        path: &Path,
        hunk: usize,
        current: Option<&str>,
    ) -> Result<Option<Option<String>>, NoLongerApplies> {
        self.revision.0 += 1;
        let no = || NoLongerApplies {
            path: path.to_path_buf(),
        };
        let change = self.change_mut(turn, path).ok_or_else(no)?;
        match change.hunks.get(hunk) {
            Some(HunkState::Kept) => {
                change.hunks[hunk] = HunkState::Pending;
                return Ok(None);
            }
            Some(HunkState::Rejected) => {}
            _ => return Ok(None),
        }
        let result = match (current, &change.before, &change.after) {
            // The agent created the file and Reject deleted it.
            (None, None, after) => after.clone(),
            (None, Some(_), _) | (Some(_), None, _) => return Err(no()),
            // The agent deleted the file and Reject brought it back.
            (Some(now), Some(before), None) if now == before => None,
            (Some(now), _, _) => {
                let diff = diff_texts(path, change.before.as_deref(), change.after.as_deref());
                let h = diff.hunks.get(hunk).ok_or_else(no)?;
                Some(apply_hunk(now, &diff, h).ok_or_else(no)?)
            }
        };
        if current.is_none() || result.is_none() {
            // The whole file came back or went: every rejected hunk with it.
            for state in &mut change.hunks {
                if *state == HunkState::Rejected {
                    *state = HunkState::Pending;
                }
            }
        } else {
            change.hunks[hunk] = HunkState::Pending;
        }
        Ok(Some(result))
    }

    /// Every hunk of the session with its decision, by path, then the
    /// line in the agent's text, then turn: what the Review diff lists.
    pub fn changes(&self) -> Vec<ReviewChange> {
        let mut out: Vec<ReviewChange> = Vec::new();
        for t in &self.turns {
            for (path, change) in &t.files {
                let diff = diff_texts(path, change.before.as_deref(), change.after.as_deref());
                for (i, (hunk, state)) in diff.hunks.into_iter().zip(&change.hunks).enumerate() {
                    out.push(ReviewChange {
                        at: ChangeRef {
                            turn: t.turn,
                            path: path.clone(),
                            hunk: i,
                        },
                        hunk,
                        state: *state,
                        source: change.source,
                    });
                }
            }
        }
        out.sort_by(|a, b| {
            (&a.at.path, a.hunk.new_start, a.at.turn).cmp(&(
                &b.at.path,
                b.hunk.new_start,
                b.at.turn,
            ))
        });
        out
    }

    /// The files and lines of the changes not yet decided (`030` FR-013).
    pub fn undecided(&self) -> ChangeTally {
        let mut tally = ChangeTally::default();
        for change in self.changes() {
            if change.state != HunkState::Pending {
                continue;
            }
            for line in &change.hunk.lines {
                match line.kind {
                    LineKind::Added => tally.added += 1,
                    LineKind::Removed => tally.removed += 1,
                    LineKind::Context => {}
                }
            }
            tally.files.insert(change.at.path);
        }
        tally
    }

    /// The undecided change after (or before) `from` in [`Self::changes`]
    /// order; from the start (or end) when `from` is `None`.
    pub fn next_undecided(&self, from: Option<&ChangeRef>, forward: bool) -> Option<ChangeRef> {
        let mut changes = self.changes();
        if !forward {
            changes.reverse();
        }
        let start = from
            .and_then(|f| changes.iter().position(|c| &c.at == f))
            .map_or(0, |i| i + 1);
        changes
            .into_iter()
            .skip(start)
            .find(|c| c.state == HunkState::Pending)
            .map(|c| c.at)
    }

    /// Rejects every pending hunk of a turn. `current` gives each file's
    /// text now. Returns, per file, the text to write or the failure.
    #[allow(clippy::type_complexity)]
    pub fn reject_turn(
        &mut self,
        turn: u32,
        current: impl Fn(&Path) -> Option<String>,
    ) -> Vec<(PathBuf, Result<Option<String>, NoLongerApplies>)> {
        self.revision.0 += 1;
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
        self.revision.0 += 1;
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

    /// The turns that changed `path`, oldest first: each turn's first
    /// `before` and last `after`, its added and removed lines, and whether
    /// the user rejected all of it (`034` Timeline).
    pub fn file_edits(&self, path: &Path) -> Vec<FileEdit> {
        self.turns
            .iter()
            .filter_map(|t| {
                let change = t.files.get(path)?;
                let diff = diff_texts(path, change.before.as_deref(), change.after.as_deref());
                let lines = diff.hunks.iter().flat_map(|h| &h.lines);
                let count = |kind| lines.clone().filter(|l| l.kind == kind).count();
                Some(FileEdit {
                    turn: t.turn,
                    before: change.before.clone(),
                    after: change.after.clone(),
                    added: count(LineKind::Added),
                    removed: count(LineKind::Removed),
                    rejected: !change.hunks.is_empty()
                        && change.hunks.iter().all(|s| *s == HunkState::Rejected),
                })
            })
            .collect()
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

    /// The zero-based rows of `current`, the file's text now, that the
    /// agent added or rewrote and nobody changed since (`012` FR-006), in
    /// order. Rows of rejected hunks are left out. Only the session's own
    /// record is read, never git (FR-008).
    pub fn agent_lines(&self, path: &Path, current: &str) -> Vec<Range<usize>> {
        // Marks over the rows of `text`, carried from turn to turn.
        let mut text = String::new();
        let mut marks: Vec<bool> = Vec::new();
        for turn in &self.turns {
            let Some(change) = turn.files.get(path) else {
                continue;
            };
            let before = change.before.as_deref().unwrap_or_default();
            marks = carry(path, &text, before, &marks);
            let Some(after) = change.after.as_deref() else {
                text.clear();
                marks.clear();
                continue;
            };
            let diff = diff_texts(path, change.before.as_deref(), Some(after));
            let mut next = carry(path, before, after, &marks);
            for (hunk, state) in diff.hunks.iter().zip(&change.hunks) {
                if *state == HunkState::Rejected {
                    continue;
                }
                for line in hunk.lines.iter().filter(|l| l.kind == LineKind::Added) {
                    if let Some(slot) = line.new_no.and_then(|n| next.get_mut(n as usize - 1)) {
                        *slot = true;
                    }
                }
            }
            marks = std::mem::take(&mut next);
            text = after.to_owned();
        }
        let marks = carry(path, &text, current, &marks);
        let mut rows: Vec<Range<usize>> = Vec::new();
        for (row, _) in marks.iter().enumerate().filter(|(_, m)| **m) {
            match rows.last_mut() {
                Some(last) if last.end == row => last.end = row + 1,
                _ => rows.push(row..row + 1),
            }
        }
        rows
    }

    /// Changes on every recording and review action.
    pub fn revision(&self) -> u64 {
        self.revision.0
    }

    fn turn(&self, turn: u32) -> Option<&TurnChanges> {
        self.turns.iter().find(|t| t.turn == turn)
    }

    /// A file of a turn, to decide on its hunks: marked for the next save.
    fn change_mut(&mut self, turn: u32, path: &Path) -> Option<&mut FileChange> {
        let change = self
            .turns
            .iter_mut()
            .find(|t| t.turn == turn)?
            .files
            .get_mut(path)?;
        self.unsaved.0.insert((turn, path.to_path_buf()));
        Some(change)
    }
}

/// The added and removed lines of a hunk, which name it across rewrites.
fn changed_lines(hunk: &Hunk) -> Vec<(LineKind, &str)> {
    hunk.lines
        .iter()
        .filter(|l| l.kind != LineKind::Context)
        .map(|l| (l.kind, l.text.as_str()))
        .collect()
}

/// `current` with `hunk` (of before → after) reversed: the hunk's new-side
/// lines, found in `current` nearest to where the agent wrote them, replaced
/// by its old-side lines. `None` when they are not there any more.
fn reverse_hunk(current: &str, diff: &FileDiff, hunk: &Hunk) -> Option<String> {
    let (old_lines, new_lines) = sides(diff, hunk);
    swap(current, &new_lines, &old_lines, hunk.new_start)
}

/// `current` with a reversed `hunk` put back: its old-side lines, found
/// nearest to where the agent wrote, replaced by its new-side lines (`030`
/// Undo). `None` when they are not there any more.
fn apply_hunk(current: &str, diff: &FileDiff, hunk: &Hunk) -> Option<String> {
    let (old_lines, new_lines) = sides(diff, hunk);
    swap(current, &old_lines, &new_lines, hunk.new_start)
}

/// A hunk's old-side and new-side lines, with their line endings.
fn sides<'a>(diff: &'a FileDiff, hunk: &Hunk) -> (Vec<&'a str>, Vec<&'a str>) {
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
    (old_lines, new_lines)
}

/// `current` with the lines `find`, nearest to the 1-based line `near`,
/// replaced by `put`. `None` when `find` is not there.
fn swap(current: &str, find: &[&str], put: &[&str], near: u32) -> Option<String> {
    let lines: Vec<&str> = current.split_inclusive('\n').collect();
    // Where the agent's text starts, 0-based.
    let expected = (near as usize).saturating_sub(1);
    let at = if find.is_empty() {
        (expected <= lines.len()).then_some(expected)?
    } else {
        let fits = |start: usize| {
            start + find.len() <= lines.len()
                && lines[start..start + find.len()]
                    .iter()
                    .zip(find)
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
    for l in put {
        out.push_str(l);
    }
    for l in &lines[at + find.len()..] {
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

/// `marks` over the rows of `old`, moved to the rows of `new` that the
/// diff leaves unchanged; changed and new rows are unmarked.
fn carry(path: &Path, old: &str, new: &str, marks: &[bool]) -> Vec<bool> {
    let mut out = vec![false; new.lines().count()];
    if !marks.iter().any(|m| *m) {
        return out;
    }
    let diff = diff_texts(path, Some(old), Some(new));
    let mut set = |old_row: usize, new_row: usize| {
        if marks.get(old_row).copied().unwrap_or(false)
            && let Some(slot) = out.get_mut(new_row)
        {
            *slot = true;
        }
    };
    // Rows outside the hunks move by the hunks' offset so far.
    let (mut old_row, mut new_row) = (0usize, 0usize);
    // A side with no lines names the row it comes after (unified diff).
    let first = |start: u32, lines: u32| {
        if lines == 0 {
            start as usize
        } else {
            (start as usize).saturating_sub(1)
        }
    };
    for hunk in &diff.hunks {
        let first_old = first(hunk.old_start, hunk.old_lines);
        while old_row < first_old {
            set(old_row, new_row);
            old_row += 1;
            new_row += 1;
        }
        for line in &hunk.lines {
            if let (LineKind::Context, Some(o), Some(n)) = (line.kind, line.old_no, line.new_no) {
                set(o as usize - 1, n as usize - 1);
            }
        }
        old_row = first_old + hunk.old_lines as usize;
        new_row = first(hunk.new_start, hunk.new_lines) + hunk.new_lines as usize;
    }
    while old_row < marks.len() {
        set(old_row, new_row);
        old_row += 1;
        new_row += 1;
    }
    out
}

#[cfg(test)]
// Expected rows are written as one range among others.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn before() -> String {
        (1..=30).map(|n| format!("{n}\n")).collect()
    }

    fn lines(store: &ReviewStore, current: &str) -> Vec<Range<usize>> {
        store.agent_lines(Path::new("a.rs"), current)
    }

    fn record(store: &mut ReviewStore, turn: u32, before: Option<&str>, after: Option<&str>) {
        store.record(
            turn,
            Path::new("a.rs"),
            before,
            after,
            ChangeSource::FsWrite,
        );
    }

    #[test]
    fn file_edits_give_one_edit_per_turn_with_counts_and_rejection() {
        let mut store = ReviewStore::default();
        record(&mut store, 1, Some("a\nb\n"), Some("a\nB\nc\n"));
        record(&mut store, 1, Some("a\nB\nc\n"), Some("a\nB\nc\nd\n"));
        record(&mut store, 2, Some("a\nB\nc\nd\n"), Some("x\nB\nc\nd\n"));
        store.record(
            3,
            Path::new("b.rs"),
            None,
            Some("new\n"),
            ChangeSource::FsWrite,
        );
        let edits = store.file_edits(Path::new("a.rs"));
        let got: Vec<_> = edits
            .iter()
            .map(|e| {
                (
                    e.turn,
                    e.before.as_deref(),
                    e.after.as_deref(),
                    e.added,
                    e.removed,
                    e.rejected,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (1, Some("a\nb\n"), Some("a\nB\nc\nd\n"), 3, 1, false),
                (2, Some("a\nB\nc\nd\n"), Some("x\nB\nc\nd\n"), 1, 1, false),
            ]
        );
        let created = store.file_edits(Path::new("b.rs"));
        assert_eq!((created[0].before.as_deref(), created[0].added), (None, 1));

        store
            .reject(2, Path::new("a.rs"), None, Some("x\nB\nc\nd\n"))
            .unwrap();
        assert!(store.file_edits(Path::new("a.rs"))[1].rejected);
    }

    #[test]
    fn a_partly_rejected_edit_is_not_marked_rejected() {
        let after = three_hunks();
        let mut s = store(Some(&before()), Some(&after));
        s.reject(1, Path::new("/w/f"), Some(0), Some(&after))
            .unwrap();
        assert!(!s.file_edits(Path::new("/w/f"))[0].rejected);
    }

    #[test]
    fn agent_lines_mark_what_one_turn_added() {
        let mut store = ReviewStore::default();
        let after = "a\nnew 1\nnew 2\nb\n";
        record(&mut store, 1, Some("a\nb\n"), Some(after));
        assert_eq!(lines(&store, after), [1..3]);
        // Another file, or no record: nothing.
        assert!(store.agent_lines(Path::new("b.rs"), after).is_empty());
    }

    #[test]
    fn agent_lines_follow_lines_inserted_above_and_drop_edited_ones() {
        let mut store = ReviewStore::default();
        record(&mut store, 1, Some("a\nb\n"), Some("a\nx\ny\nb\n"));
        assert_eq!(lines(&store, "top\nmore\na\nx\ny\nb\n"), [3..5]);
        assert_eq!(lines(&store, "a\nx changed\ny\nb\n"), [2..3]);
        assert!(lines(&store, "a\nb\n").is_empty());
    }

    #[test]
    fn agent_lines_add_up_over_turns_and_a_rewrite_keeps_the_mark() {
        let mut store = ReviewStore::default();
        record(&mut store, 1, Some("a\n"), Some("a\nx\n"));
        record(&mut store, 2, Some("a\nx\nmine\n"), Some("a\nx\nmine\nz\n"));
        // `mine` came from the user between the turns.
        assert_eq!(lines(&store, "a\nx\nmine\nz\n"), [1..2, 3..4]);
        // A line the user changed and the agent then rewrote is the agent's.
        let mut store = ReviewStore::default();
        record(&mut store, 1, Some("a\n"), Some("a\nx\n"));
        record(&mut store, 2, Some("a\nx edited\n"), Some("a\nx again\n"));
        assert_eq!(lines(&store, "a\nx again\n"), [1..2]);
    }

    #[test]
    fn agent_lines_leave_out_rejected_hunks() {
        let mut store = ReviewStore::default();
        let path = Path::new("a.rs");
        store.record(
            1,
            path,
            Some(&before()),
            Some(&three_hunks()),
            ChangeSource::FsWrite,
        );
        store
            .reject(1, path, Some(1), Some(&three_hunks()))
            .unwrap();
        let current =
            before()
                .replacen("\n2\n", "\ntwo\n", 1)
                .replacen("\n26\n", "\ntwenty-six\n", 1);
        assert_eq!(store.agent_lines(path, &current), [1..2, 25..26]);
    }

    #[test]
    fn agent_lines_of_created_and_deleted_files() {
        let mut store = ReviewStore::default();
        record(&mut store, 1, None, Some("x\ny\n"));
        assert_eq!(lines(&store, "x\ny\n"), [0..2]);
        record(&mut store, 2, Some("x\ny\n"), None);
        assert!(lines(&store, "").is_empty());
        record(&mut store, 3, None, Some("z\n"));
        assert_eq!(lines(&store, "z\n"), [0..1]);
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

    fn f() -> &'static Path {
        Path::new("/w/f")
    }

    fn at(turn: u32, path: &str, hunk: usize) -> ChangeRef {
        ChangeRef {
            turn,
            path: path.into(),
            hunk,
        }
    }

    /// `030` SC-004: Reject then Undo leaves every byte as before.
    #[test]
    fn undo_of_a_reject_restores_the_agents_text_byte_for_byte() {
        // Modified, one hunk of three.
        let after = three_hunks();
        let mut s = store(Some(&before()), Some(&after));
        let rejected = s.reject(1, f(), Some(1), Some(&after)).unwrap().unwrap();
        assert!(!rejected.contains("fourteen"));
        let back = s.undo(1, f(), 1, Some(&rejected)).unwrap();
        assert_eq!(back, Some(Some(after.clone())));
        assert_eq!(s.files(1)[0].states, [HunkState::Pending; 3]);

        // Created: Reject deletes, Undo creates it again.
        let mut s = store(None, Some("new\nfile\n"));
        assert_eq!(s.reject(1, f(), None, Some("new\nfile\n")), Ok(None));
        assert_eq!(
            s.undo(1, f(), 0, None),
            Ok(Some(Some("new\nfile\n".into())))
        );
        assert_eq!(s.files(1)[0].states, [HunkState::Pending]);

        // Deleted: Reject restores, Undo deletes again.
        let mut s = store(Some("old\n"), None);
        assert_eq!(s.reject(1, f(), None, None), Ok(Some("old\n".into())));
        assert_eq!(s.undo(1, f(), 0, Some("old\n")), Ok(Some(None)));
        assert_eq!(s.files(1)[0].states, [HunkState::Pending]);

        // Line endings are kept.
        let mut s = store(Some("a\r\nb\r\n"), Some("a\r\nB\r\n"));
        let rejected = s
            .reject(1, f(), Some(0), Some("a\r\nB\r\n"))
            .unwrap()
            .unwrap();
        assert_eq!(rejected, "a\r\nb\r\n");
        assert_eq!(
            s.undo(1, f(), 0, Some(&rejected)),
            Ok(Some(Some("a\r\nB\r\n".into())))
        );
    }

    /// `030` US3.5 and US3.6.
    #[test]
    fn undo_of_a_keep_writes_nothing_and_edited_lines_no_longer_apply() {
        let after = three_hunks();
        let mut s = store(Some(&before()), Some(&after));
        s.keep(1, f(), Some(0));
        assert_eq!(s.undo(1, f(), 0, Some(&after)), Ok(None));
        assert_eq!(s.files(1)[0].states[0], HunkState::Pending);

        let rejected = s.reject(1, f(), Some(2), Some(&after)).unwrap().unwrap();
        let edited = rejected.replace("\n26\n", "\nmine\n");
        assert!(s.undo(1, f(), 2, Some(&edited)).is_err());
        assert_eq!(s.files(1)[0].states[2], HunkState::Rejected);
        // A created file the user made again is left alone.
        let mut s = store(None, Some("new\n"));
        s.reject(1, f(), None, Some("new\n")).unwrap();
        assert!(s.undo(1, f(), 0, Some("mine\n")).is_err());
    }

    /// `030` R18: a second write keeps a kept hunk whose lines are the same.
    #[test]
    fn a_second_write_keeps_the_decisions_of_unchanged_hunks() {
        let first = three_hunks();
        let mut s = store(Some(&before()), Some(&first));
        s.keep(1, f(), Some(0));
        s.keep(1, f(), Some(1));
        let rejected = s.reject(1, f(), Some(2), Some(&first)).unwrap().unwrap();
        // The agent writes again over the file: hunk 1 changed, the
        // rejected hunk is gone, hunk 0 is the same.
        let second = rejected.replacen("\nfourteen\n", "\nFOURTEEN\n", 1);
        s.record(1, f(), Some(&first), Some(&second), ChangeSource::FsWrite);
        assert_eq!(s.files(1)[0].states, [HunkState::Kept, HunkState::Pending]);
        // A hunk that is back on disk is pending, never rejected.
        let mut s = store(Some(&before()), Some(&first));
        s.reject(1, f(), Some(0), Some(&first)).unwrap();
        s.record(1, f(), Some(&first), Some(&first), ChangeSource::FsWrite);
        assert_eq!(s.files(1)[0].states, [HunkState::Pending; 3]);
    }

    /// `030` R7: every change of the session, by path, line, then turn.
    #[test]
    fn changes_list_the_session_by_path_line_and_turn() {
        let mut s = ReviewStore::default();
        s.record(
            1,
            Path::new("/w/b"),
            Some("x\n"),
            Some("X\n"),
            ChangeSource::FsWrite,
        );
        s.record(
            1,
            f(),
            Some(&before()),
            Some(&three_hunks()),
            ChangeSource::FsWrite,
        );
        let mut later = three_hunks();
        later = later.replacen("\n8\n", "\neight\n", 1);
        s.record(
            2,
            f(),
            Some(&three_hunks()),
            Some(&later),
            ChangeSource::Snapshot,
        );
        s.keep(1, f(), Some(2));
        let got: Vec<_> = s
            .changes()
            .into_iter()
            .map(|c| (c.at, c.state, c.hunk.new_start))
            .collect();
        let starts: Vec<_> = got.iter().map(|(a, _, n)| (a.clone(), *n)).collect();
        assert_eq!(starts.len(), 5);
        assert_eq!(starts[0].0, at(1, "/w/b", 0));
        assert_eq!(
            starts[1..]
                .iter()
                .map(|(a, _)| (a.turn, a.hunk))
                .collect::<Vec<_>>(),
            [(1, 0), (2, 0), (1, 1), (1, 2)]
        );
        assert_eq!(got[4].1, HunkState::Kept);
    }

    /// `030` FR-013 and R11: counts and moves skip decided changes.
    #[test]
    fn undecided_counts_and_moves_skip_decided_changes() {
        let after = three_hunks();
        let mut s = store(Some(&before()), Some(&after));
        assert_eq!(
            (
                s.undecided().files.len(),
                s.undecided().added,
                s.undecided().removed
            ),
            (1, 3, 3)
        );
        s.keep(1, f(), Some(1));
        assert_eq!((s.undecided().added, s.undecided().removed), (2, 2));
        let next = |s: &ReviewStore, from: Option<usize>, forward| {
            s.next_undecided(from.map(|h| at(1, "/w/f", h)).as_ref(), forward)
                .map(|c| c.hunk)
        };
        assert_eq!(next(&s, None, true), Some(0));
        assert_eq!(next(&s, Some(0), true), Some(2));
        assert_eq!(next(&s, Some(2), true), None);
        assert_eq!(next(&s, None, false), Some(2));
        assert_eq!(next(&s, Some(2), false), Some(0));
        assert_eq!(next(&s, Some(0), false), None);
        s.keep(1, f(), None);
        assert!(s.undecided().files.is_empty());
        assert_eq!(next(&s, None, true), None);
    }
}
