//! The merge editor's model (`032-merge-editor`): the chunks of a three-way
//! merge of a conflicted file, one decision per conflict, and the Result
//! they give, with its own undo history and the text written by Save and
//! Complete Merge.
//!
//! Conflicts are computed as git computes them (research R1): two line
//! diffs from the base, changes that overlap or touch form a conflict,
//! changes alike on both sides are clean, a conflict is split where both
//! sides agree, and conflicts at most three lines apart are joined again.
//! So the boxes match the markers git wrote into the working file.

use std::ops::Range;
use std::path::{Path, PathBuf};

use git2::{BranchType, DiffOptions, Patch};

use crate::status::git_error;
use crate::{CommitId, GitError};

/// The three versions of a conflicted file and what produced it, read from
/// the index by [`crate::Repository::merge_file`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeFile {
    /// Relative to the repository root.
    pub path: PathBuf,
    pub base: String,
    pub current: String,
    pub incoming: String,
    /// The working file as on disk.
    pub working: String,
    pub current_name: String,
    pub incoming_name: String,
    pub current_id: Option<CommitId>,
    pub incoming_id: Option<CommitId>,
    pub operation: MergeOperation,
}

/// What left the file in conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOperation {
    Merge,
    /// A rebase stopped on a commit; `onto` is the branch or commit replayed onto.
    Rebase {
        onto: String,
    },
    CherryPick,
    Revert,
    StashApply,
}

impl MergeOperation {
    /// The right side of the path bar: "Merging main into agent/refund".
    pub fn describe(&self, current: &str, incoming: &str) -> String {
        match self {
            MergeOperation::Merge => format!("Merging {incoming} into {current}"),
            MergeOperation::Rebase { onto } => format!("Rebasing {incoming} onto {onto}"),
            MergeOperation::CherryPick => format!("Cherry-picking {incoming} onto {current}"),
            MergeOperation::Revert => format!("Reverting {incoming} on {current}"),
            MergeOperation::StashApply => format!("Applying the {incoming} onto {current}"),
        }
    }
}

/// Reads a conflicted file's stages, working text and names (R2).
pub(crate) fn read(
    repo: &git2::Repository,
    root: &std::path::Path,
    path: &std::path::Path,
) -> Result<MergeFile, GitError> {
    let index = repo.index().map_err(git_error)?;
    let conflict = index.conflict_get(path).map_err(git_error)?;
    let (Some(ours), Some(theirs)) = (conflict.our, conflict.their) else {
        return Err(GitError::Unmergeable(ConflictKind::DeletedOrRenamed));
    };
    let text = |id: git2::Oid| -> Result<String, GitError> {
        let blob = repo.find_blob(id).map_err(git_error)?;
        if blob.is_binary() {
            return Err(GitError::Unmergeable(ConflictKind::Binary));
        }
        String::from_utf8(blob.content().to_vec())
            .map_err(|_| GitError::Unmergeable(ConflictKind::NotUtf8))
    };
    let base = match conflict.ancestor {
        Some(entry) => text(entry.id)?,
        None => String::new(),
    };
    let (current, incoming) = (text(ours.id)?, text(theirs.id)?);
    let working = match std::fs::read(root.join(path)) {
        Ok(bytes) if bytes.contains(&0) => {
            return Err(GitError::Unmergeable(ConflictKind::Binary));
        }
        Ok(bytes) => {
            String::from_utf8(bytes).map_err(|_| GitError::Unmergeable(ConflictKind::NotUtf8))?
        }
        Err(_) => String::new(),
    };
    let git_dir = repo.path();
    let file = |name: &str| {
        std::fs::read_to_string(git_dir.join(name))
            .ok()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
    };
    let short = |id: &str| id.get(..7).unwrap_or(id).to_owned();
    let head_id = repo
        .head()
        .ok()
        .and_then(|h| h.target())
        .map(|oid| CommitId(oid.to_string()));
    let head_name = match crate::status::head(repo)? {
        crate::Head::Branch { name, .. } => name,
        crate::Head::Detached { short_id } => short_id,
    };
    // A branch whose tip is the commit, else its short id.
    let name_of = |id: &str| {
        repo.branches(Some(BranchType::Local))
            .ok()
            .and_then(|mut branches| {
                branches.find_map(|b| {
                    let (branch, _) = b.ok()?;
                    let tip = branch.get().target()?.to_string();
                    (tip == id).then(|| branch.name().ok().flatten().map(str::to_owned))?
                })
            })
            .unwrap_or_else(|| short(id))
    };
    let rebase = ["rebase-merge", "rebase-apply"]
        .into_iter()
        .find(|dir| git_dir.join(dir).is_dir());
    let (operation, incoming_id, incoming_name, current_name) = if let Some(dir) = rebase {
        let onto = file(&format!("{dir}/onto")).unwrap_or_default();
        let stopped = file("REBASE_HEAD")
            .or_else(|| file(&format!("{dir}/stopped-sha")))
            .unwrap_or_default();
        let current = head_id.as_ref().map_or_else(String::new, |id| short(&id.0));
        (
            MergeOperation::Rebase {
                onto: name_of(&onto),
            },
            Some(stopped.clone()),
            short(&stopped),
            current,
        )
    } else if let Some(id) = file("MERGE_HEAD") {
        let id = id.lines().next().unwrap_or_default().to_owned();
        // "Merge branch 'main' into …", "Merge remote-tracking branch 'origin/main'".
        let named = file("MERGE_MSG").and_then(|msg| {
            let first = msg.lines().next()?.to_owned();
            let quoted = first.split('\'').nth(1)?.to_owned();
            first.contains("branch").then_some(quoted)
        });
        (
            MergeOperation::Merge,
            Some(id.clone()),
            named.unwrap_or_else(|| name_of(&id)),
            head_name,
        )
    } else if let Some(id) = file("CHERRY_PICK_HEAD") {
        (
            MergeOperation::CherryPick,
            Some(id.clone()),
            short(&id),
            head_name,
        )
    } else if let Some(id) = file("REVERT_HEAD") {
        (
            MergeOperation::Revert,
            Some(id.clone()),
            short(&id),
            head_name,
        )
    } else {
        (
            MergeOperation::StashApply,
            None,
            "stash".to_owned(),
            head_name,
        )
    };
    Ok(MergeFile {
        path: path.to_path_buf(),
        base,
        current,
        incoming,
        working,
        current_name,
        incoming_name,
        current_id: head_id,
        incoming_id: incoming_id.map(CommitId),
        operation,
    })
}

/// Why a conflicted file cannot open in the merge editor (Edge Cases).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    /// Deleted on one side and changed on the other, or renamed on both.
    DeletedOrRenamed,
    Binary,
    NotUtf8,
}

impl ConflictKind {
    pub fn message(self) -> &'static str {
        match self {
            ConflictKind::DeletedOrRenamed => {
                "This file was deleted or renamed on one side. Resolve it outside the merge \
                 editor, for example in the terminal."
            }
            ConflictKind::Binary => {
                "This file is binary. Resolve it outside the merge editor, for example in the \
                 terminal."
            }
            ConflictKind::NotUtf8 => {
                "This file is not UTF-8 text. Resolve it outside the merge editor, for example \
                 in the terminal."
            }
        }
    }
}

/// Which version a non-conflicting chunk takes its text from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkKind {
    /// Unchanged on both sides.
    Same,
    /// Changed on the current side only.
    Current,
    /// Changed on the incoming side only.
    Incoming,
    /// Changed alike on both sides.
    Both,
    Conflict,
}

/// A run of lines, with its range in each version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub kind: ChunkKind,
    pub base: Range<usize>,
    pub current: Range<usize>,
    pub incoming: Range<usize>,
}

/// A side of the merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Incoming,
    Current,
}

impl Side {
    fn other(self) -> Side {
        match self {
            Side::Incoming => Side::Current,
            Side::Current => Side::Incoming,
        }
    }
}

/// How a conflict is resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    None,
    Incoming,
    Current,
    IncomingThenCurrent,
    CurrentThenIncoming,
    /// The base text is kept.
    Ignored,
    /// Typed in the Result, or proposed by an agent.
    ManuallyEdited,
}

impl Decision {
    /// The label above the conflict in the Result.
    pub fn label(self) -> &'static str {
        match self {
            Decision::None => "No Changes Accepted",
            Decision::Incoming => "Incoming Accepted",
            Decision::Current => "Current Accepted",
            Decision::IncomingThenCurrent => "Incoming and Current Accepted",
            Decision::CurrentThenIncoming => "Current and Incoming Accepted",
            Decision::Ignored => "Ignored \u{b7} base kept",
            Decision::ManuallyEdited => "Manually Edited",
        }
    }

    pub fn handled(self) -> bool {
        self != Decision::None
    }

    /// Whether the side's lines are in the Result.
    pub fn has(self, side: Side) -> bool {
        matches!(
            (self, side),
            (Decision::Incoming, Side::Incoming)
                | (Decision::Current, Side::Current)
                | (
                    Decision::IncomingThenCurrent | Decision::CurrentThenIncoming,
                    _
                )
        )
    }

    /// Accepted from one or both sides (tinted as accepted in the Result).
    pub fn accepted(self) -> bool {
        self.has(Side::Incoming) || self.has(Side::Current)
    }
}

/// One conflict: its lines in each version and its place in the Result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub base: Range<usize>,
    pub current: Range<usize>,
    pub incoming: Range<usize>,
    /// Both sides only add lines: Accept Combination is offered (FR-004).
    pub adds_only: bool,
    pub decision: Decision,
    /// Byte range of its text in the Result.
    pub result: Range<usize>,
}

/// A version's text split into lines, each with its line ending.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Lines {
    text: String,
    /// Byte offset of each line's start, plus the text's length.
    starts: Vec<usize>,
}

impl Lines {
    fn new(text: String) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        if *starts.last().unwrap_or(&0) != text.len() {
            starts.push(text.len());
        }
        Lines { text, starts }
    }

    fn len(&self) -> usize {
        self.starts.len() - 1
    }

    fn slice(&self, lines: &Range<usize>) -> &str {
        &self.text[self.starts[lines.start]..self.starts[lines.end]]
    }
}

/// A changed run: its lines in the old text and in the new one.
type Edit = (Range<usize>, Range<usize>);

/// The changed runs between two texts, from a diff with no context.
fn line_edits(old: &str, new: &str) -> Vec<Edit> {
    let mut options = DiffOptions::new();
    options.context_lines(0).interhunk_lines(0).force_text(true);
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
        .filter_map(|ix| patch.hunk(ix).ok())
        .map(|(hunk, _)| {
            let range = |start: u32, count: u32| {
                let (start, count) = (start as usize, count as usize);
                // An empty run is given as the line before it.
                let start = if count == 0 { start } else { start - 1 };
                start..start + count
            };
            (
                range(hunk.old_start(), hunk.old_lines()),
                range(hunk.new_start(), hunk.new_lines()),
            )
        })
        .collect()
}

/// A change in git's merge list: ranges in base, current and incoming.
#[derive(Debug, Clone)]
struct Change {
    kind: ChunkKind,
    base: Range<usize>,
    current: Range<usize>,
    incoming: Range<usize>,
}

/// The chunks of a three-way merge, in order, covering every line of the
/// three versions (R1).
pub fn chunks(base: &str, current: &str, incoming: &str) -> Vec<Chunk> {
    let (base, current, incoming) = (
        Lines::new(base.to_owned()),
        Lines::new(current.to_owned()),
        Lines::new(incoming.to_owned()),
    );
    fill(
        &changes(&base, &current, &incoming),
        &base,
        &current,
        &incoming,
    )
}

fn changes(base: &Lines, current: &Lines, incoming: &Lines) -> Vec<Change> {
    let ours = line_edits(&base.text, &current.text);
    let theirs = line_edits(&base.text, &incoming.text);
    // Every edit, by where it starts in the base; ties keep ours first.
    let mut edits: Vec<(Side, &Edit)> = ours
        .iter()
        .map(|e| (Side::Current, e))
        .chain(theirs.iter().map(|e| (Side::Incoming, e)))
        .collect();
    edits.sort_by_key(|(side, (b, _))| (b.start, *side == Side::Incoming));

    let mut list = Vec::new();
    let mut ix = 0;
    while ix < edits.len() {
        // A group: edits that overlap or touch in the base, either side.
        let mut end = edits[ix].1.0.end;
        let mut last = ix + 1;
        while last < edits.len() && edits[last].1.0.start <= end {
            end = end.max(edits[last].1.0.end);
            last += 1;
        }
        let group = &edits[ix..last];
        let start = group[0].1.0.start;
        let span = |side: Side, all: &[Edit]| {
            let before: isize = all
                .iter()
                .filter(|(b, _)| b.end <= start && b.start < start)
                .map(|(b, n)| n.len() as isize - b.len() as isize)
                .sum();
            let inside: isize = group
                .iter()
                .filter(|(s, _)| *s == side)
                .map(|(_, (b, n))| n.len() as isize - b.len() as isize)
                .sum();
            let from = (start as isize + before) as usize;
            from..(from as isize + (end - start) as isize + inside) as usize
        };
        let has = |side: Side| group.iter().any(|(s, _)| *s == side);
        let (cur, inc) = (span(Side::Current, &ours), span(Side::Incoming, &theirs));
        let kind = match (has(Side::Current), has(Side::Incoming)) {
            (true, false) => ChunkKind::Current,
            (false, true) => ChunkKind::Incoming,
            _ if current.slice(&cur) == incoming.slice(&inc) => ChunkKind::Both,
            _ => ChunkKind::Conflict,
        };
        let change = Change {
            kind,
            base: start..end,
            current: cur,
            incoming: inc,
        };
        if kind == ChunkKind::Conflict {
            refine(change, &ours, current, incoming, &mut list);
        } else {
            list.push(change);
        }
        ix = last;
    }
    simplify(list)
}

/// Splits a conflict where both sides have the same lines, as git's
/// zealous level does; each part's base lines are found through the
/// current side's edits.
fn refine(
    change: Change,
    ours: &[Edit],
    current: &Lines,
    incoming: &Lines,
    list: &mut Vec<Change>,
) {
    if change.current.is_empty() || change.incoming.is_empty() {
        list.push(change);
        return;
    }
    let parts = line_edits(
        current.slice(&change.current),
        incoming.slice(&change.incoming),
    );
    if parts.is_empty() {
        list.push(Change {
            kind: ChunkKind::Both,
            ..change
        });
        return;
    }
    // A current line position to the base, rounding down inside an edit.
    let to_base = |line: usize| -> usize {
        if line >= change.current.end {
            return change.base.end;
        }
        let mut delta: isize = 0;
        for (b, n) in ours {
            if n.end <= line && n.start < line {
                delta = b.end as isize - n.end as isize;
            } else if n.start < line {
                return b.start;
            }
        }
        (line as isize + delta) as usize
    };
    for (cur, inc) in parts {
        let current = change.current.start + cur.start..change.current.start + cur.end;
        let incoming = change.incoming.start + inc.start..change.incoming.start + inc.end;
        let base = to_base(current.start).max(change.base.start)
            ..to_base(current.end).min(change.base.end);
        let base = base.start..base.end.max(base.start);
        list.push(Change {
            kind: ChunkKind::Conflict,
            base,
            current,
            incoming,
        });
    }
}

/// Joins conflicts that follow each other with at most three lines
/// between them on the current side.
fn simplify(list: Vec<Change>) -> Vec<Change> {
    let mut out: Vec<Change> = Vec::with_capacity(list.len());
    for change in list {
        if let Some(prev) = out.last_mut()
            && prev.kind == ChunkKind::Conflict
            && change.kind == ChunkKind::Conflict
            && change.current.start.saturating_sub(prev.current.end) <= 3
        {
            prev.base = prev.base.start.min(change.base.start)..change.base.end.max(prev.base.end);
            prev.current = prev.current.start..change.current.end;
            prev.incoming = prev.incoming.start..change.incoming.end;
            continue;
        }
        out.push(change);
    }
    out
}

/// The list with the lines between its changes as `Same` chunks.
fn fill(list: &[Change], base: &Lines, current: &Lines, incoming: &Lines) -> Vec<Chunk> {
    let mut out = Vec::with_capacity(list.len() * 2 + 1);
    let (mut b, mut c, mut i) = (0, 0, 0);
    let gap = |out: &mut Vec<Chunk>, to: (usize, usize, usize), b: usize, c: usize, i: usize| {
        if to.1 > c || to.0 > b || to.2 > i {
            out.push(Chunk {
                kind: ChunkKind::Same,
                base: b..to.0.max(b),
                current: c..to.1.max(c),
                incoming: i..to.2.max(i),
            });
        }
    };
    for change in list {
        gap(
            &mut out,
            (
                change.base.start,
                change.current.start,
                change.incoming.start,
            ),
            b,
            c,
            i,
        );
        out.push(Chunk {
            kind: change.kind,
            base: change.base.clone(),
            current: change.current.clone(),
            incoming: change.incoming.clone(),
        });
        b = b.max(change.base.end);
        c = change.current.end;
        i = change.incoming.end;
    }
    gap(
        &mut out,
        (base.len(), current.len(), incoming.len()),
        b,
        c,
        i,
    );
    out
}

/// Typed edits closer together than this join one undo step (R4).
const JOIN_MS: u64 = 1000;

/// What Undo restores.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    result: String,
    conflicts: Vec<(Range<usize>, Decision)>,
}

/// A conflicted file being resolved (data-model.md `MergeDoc`).
#[derive(Debug, Clone)]
pub struct MergeDoc {
    base: Lines,
    current: Lines,
    incoming: Lines,
    chunks: Vec<Chunk>,
    conflicts: Vec<Conflict>,
    result: String,
    current_name: String,
    incoming_name: String,
    /// Current's lines end with CR LF; the files written keep them.
    crlf: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// When the last typed edit came, if it was the last change.
    typed_at: Option<u64>,
}

/// Markers git and Coris write around a conflict.
const MARKERS: [&str; 4] = ["<<<<<<<", "|||||||", "=======", ">>>>>>>"];

fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn ensure_newline(text: &mut String) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
}

fn joined(first: &str, second: &str) -> String {
    let mut text = first.to_owned();
    if !second.is_empty() {
        ensure_newline(&mut text);
    }
    text.push_str(second);
    text
}

impl MergeDoc {
    /// The merge of `file` with no decisions: base text in every conflict.
    pub fn new(file: &MergeFile) -> Self {
        let (base, current, incoming) = (lf(&file.base), lf(&file.current), lf(&file.incoming));
        let chunks = chunks(&base, &current, &incoming);
        let mut doc = MergeDoc {
            base: Lines::new(base),
            current: Lines::new(current),
            incoming: Lines::new(incoming),
            chunks,
            conflicts: Vec::new(),
            result: String::new(),
            current_name: file.current_name.clone(),
            incoming_name: file.incoming_name.clone(),
            crlf: file.current.contains("\r\n"),
            undo: Vec::new(),
            redo: Vec::new(),
            typed_at: None,
        };
        for chunk in doc.chunks.clone() {
            let start = doc.result.len();
            match chunk.kind {
                ChunkKind::Conflict => {
                    doc.result.push_str(doc.base.slice(&chunk.base));
                    doc.conflicts.push(Conflict {
                        adds_only: chunk.base.is_empty(),
                        base: chunk.base,
                        current: chunk.current,
                        incoming: chunk.incoming,
                        decision: Decision::None,
                        result: start..doc.result.len(),
                    });
                }
                ChunkKind::Incoming => doc.result.push_str(doc.incoming.slice(&chunk.incoming)),
                _ => doc.result.push_str(doc.current.slice(&chunk.current)),
            }
        }
        doc
    }

    /// The Result as the working file leaves it (R5): conflicts whose
    /// markers are still there are unhandled, the others are Manually
    /// Edited with the file's text.
    pub fn open(file: &MergeFile) -> Self {
        let mut doc = Self::new(file);
        let working = lf(&file.working);
        let reference = doc.file_text_lf();
        let (ref_norm, _) = normalized(&reference);
        let (work_norm, work_orig) = normalized(&working);
        let work_lines = Lines::new(working.clone());
        let edits = line_edits(&ref_norm.text, &work_norm.text);
        // Where each conflict's marker block sits in the reference.
        let mut blocks = Vec::new();
        let mut line = 0;
        for chunk in &doc.chunks {
            match chunk.kind {
                ChunkKind::Conflict => {
                    let len = chunk.current.len() + chunk.incoming.len() + 3;
                    blocks.push(line..line + len);
                    line += len;
                }
                ChunkKind::Incoming => line += chunk.incoming.len(),
                _ => line += chunk.current.len(),
            }
        }
        // A reference line position in the working file's normalized lines.
        let map = |pos: usize| -> usize {
            let mut delta: isize = 0;
            for (old, new) in &edits {
                if old.end <= pos && old.start < pos {
                    delta = new.end as isize - old.end as isize;
                } else if old.start < pos {
                    return new.start;
                }
            }
            (pos as isize + delta) as usize
        };
        // A normalized line position in the working file's own lines.
        let orig = |pos: usize| work_orig.get(pos).copied().unwrap_or(work_lines.len());
        let mut result = String::new();
        let mut at = 0;
        let mut conflicts = doc.conflicts.clone();
        for (conflict, block) in conflicts.iter_mut().zip(&blocks) {
            let touched = edits.iter().any(|(old, _)| {
                (old.start < block.end && old.end > block.start)
                    || (old.is_empty() && old.start > block.start && old.start < block.end)
            });
            let (from, to) = if touched {
                let mut from = map(block.start);
                let mut to = map(block.end);
                for (old, new) in &edits {
                    if old.start < block.end && old.end > block.start {
                        from = from.min(new.start);
                        to = to.max(new.end);
                    }
                }
                (orig(from), orig(to))
            } else {
                (orig(map(block.start)), orig(map(block.end)))
            };
            let from = from.max(at);
            result.push_str(work_lines.slice(&(at..from)));
            let start = result.len();
            if touched {
                result.push_str(work_lines.slice(&(from..to.max(from))));
                conflict.decision = Decision::ManuallyEdited;
            } else {
                result.push_str(doc.base.slice(&conflict.base));
            }
            conflict.result = start..result.len();
            at = to.max(from);
        }
        result.push_str(work_lines.slice(&(at..work_lines.len())));
        doc.result = result;
        doc.conflicts = conflicts;
        doc
    }

    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }

    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    pub fn result(&self) -> &str {
        &self.result
    }

    pub fn base(&self) -> &str {
        &self.base.text
    }

    pub fn current(&self) -> &str {
        &self.current.text
    }

    pub fn incoming(&self) -> &str {
        &self.incoming.text
    }

    /// Conflicts with no decision.
    pub fn remaining(&self) -> usize {
        self.conflicts
            .iter()
            .filter(|c| !c.decision.handled())
            .count()
    }

    /// Accept Incoming or Accept Current (US1 scenarios 6 and 7).
    pub fn accept(&mut self, ix: usize, side: Side) {
        let Some(conflict) = self.conflicts.get(ix) else {
            return;
        };
        let decision = match (conflict.decision, side) {
            (d, s) if d.has(s) => return,
            (Decision::Incoming, Side::Current) if conflict.adds_only => {
                Decision::IncomingThenCurrent
            }
            (Decision::Current, Side::Incoming) if conflict.adds_only => {
                Decision::CurrentThenIncoming
            }
            (_, Side::Incoming) => Decision::Incoming,
            (_, Side::Current) => Decision::Current,
        };
        self.decide(ix, decision);
    }

    /// Accept Combination on a conflict with no decision: both sides, `first` first.
    pub fn combine(&mut self, ix: usize, first: Side) {
        if self.conflicts.get(ix).is_some_and(|c| c.adds_only) {
            self.decide(
                ix,
                match first {
                    Side::Incoming => Decision::IncomingThenCurrent,
                    Side::Current => Decision::CurrentThenIncoming,
                },
            );
        }
    }

    /// Remove Incoming or Remove Current (US1 scenario 8).
    pub fn remove(&mut self, ix: usize, side: Side) {
        let Some(conflict) = self.conflicts.get(ix) else {
            return;
        };
        let decision = match conflict.decision {
            Decision::IncomingThenCurrent | Decision::CurrentThenIncoming => match side.other() {
                Side::Incoming => Decision::Incoming,
                Side::Current => Decision::Current,
            },
            d if d.has(side) => Decision::None,
            _ => return,
        };
        self.decide(ix, decision);
    }

    pub fn ignore(&mut self, ix: usize) {
        self.decide(ix, Decision::Ignored);
    }

    /// Reset to base on one conflict.
    pub fn reset(&mut self, ix: usize) {
        self.decide(ix, Decision::None);
    }

    /// The header's Reset to base: every conflict back to no decision.
    pub fn reset_all(&mut self) {
        if self.conflicts.iter().all(|c| c.decision == Decision::None) {
            return;
        }
        self.push_undo();
        for ix in 0..self.conflicts.len() {
            self.set(ix, Decision::None, None);
        }
    }

    /// Accept all changes from one side; conflicts where only the other
    /// side was accepted keep it (US4 scenario 1).
    pub fn accept_all(&mut self, side: Side) {
        let lone_other = match side {
            Side::Incoming => Decision::Current,
            Side::Current => Decision::Incoming,
        };
        let target = match side {
            Side::Incoming => Decision::Incoming,
            Side::Current => Decision::Current,
        };
        let ixs: Vec<usize> = (0..self.conflicts.len())
            .filter(|&ix| {
                let d = self.conflicts[ix].decision;
                d != lone_other && d != target
            })
            .collect();
        if ixs.is_empty() {
            return;
        }
        self.push_undo();
        for ix in ixs {
            self.set(ix, target, None);
        }
    }

    /// An agent's proposal for one conflict: Manually Edited.
    pub fn set_text(&mut self, ix: usize, text: &str) {
        if ix >= self.conflicts.len() {
            return;
        }
        self.push_undo();
        self.set(ix, Decision::ManuallyEdited, Some(text.to_owned()));
    }

    /// What "Resolve with the session's agent" asks (R10): every unhandled
    /// conflict, numbered from 1 in file order, with three Result lines around
    /// it and its base, current and incoming text, and how to answer.
    pub fn agent_prompt(&self, path: &Path) -> String {
        const AROUND: usize = 3;
        let mut out = format!(
            "Resolve the merge conflicts in `{}` ({} into {}). For each conflict \
             below, answer with one fenced block headed `conflict <n>` holding the \
             lines that should replace it, and nothing else. Do not edit any file.\n",
            path.display(),
            self.incoming_name,
            self.current_name,
        );
        for (ix, c) in self.conflicts.iter().enumerate() {
            if c.decision.handled() {
                continue;
            }
            let before = &self.result[..c.result.start];
            let after = &self.result[c.result.end..];
            let start = before
                .rmatch_indices('\n')
                .nth(AROUND)
                .map_or(0, |(i, _)| i + 1);
            let end = after
                .match_indices('\n')
                .nth(AROUND - 1)
                .map_or(after.len(), |(i, _)| i + 1);
            out.push_str(&format!(
                "\n## conflict {}\n\nBefore:\n```\n{}```\n\nBase:\n```\n{}```\n\n\
                 Current ({}):\n```\n{}```\n\nIncoming ({}):\n```\n{}```\n\nAfter:\n```\n{}```\n",
                ix + 1,
                &before[start..],
                self.base.slice(&c.base),
                self.current_name,
                self.current.slice(&c.current),
                self.incoming_name,
                self.incoming.slice(&c.incoming),
                &after[..end],
            ));
        }
        out
    }

    /// Fills the conflicts the agent answered as Manually Edited, in one undo
    /// step (US5.2); returns how many unhandled ones it left (US5.4).
    pub fn apply_agent_reply(&mut self, reply: &str) -> usize {
        let mut answers: Vec<(usize, String)> = Vec::new();
        let mut open: Option<(usize, String)> = None;
        for line in reply.split_inclusive('\n') {
            let bare = line.trim_end();
            match open.take() {
                Some((n, text)) if bare == "```" => answers.push((n, text)),
                Some((n, mut text)) => {
                    text.push_str(line);
                    open = Some((n, text));
                }
                None => {
                    open = bare
                        .strip_prefix("```")
                        .and_then(|head| head.trim().strip_prefix("conflict"))
                        .and_then(|n| n.trim().parse::<usize>().ok())
                        .map(|n| (n, String::new()));
                }
            }
        }
        let wanted: Vec<usize> = (0..self.conflicts.len())
            .filter(|ix| !self.conflicts[*ix].decision.handled())
            .collect();
        let found: Vec<(usize, String)> = answers
            .into_iter()
            .filter_map(|(n, text)| Some((n.checked_sub(1)?, text)))
            .filter(|(ix, _)| wanted.contains(ix))
            .collect();
        if !found.is_empty() {
            self.push_undo();
            for (ix, text) in &found {
                self.set(*ix, Decision::ManuallyEdited, Some(text.clone()));
            }
        }
        wanted
            .iter()
            .filter(|ix| !found.iter().any(|(f, _)| f == *ix))
            .count()
    }

    /// A typed edit in the Result: `range` (bytes, before the edit) became
    /// `text`. `at_ms` is when, so close edits join one undo step. Returns
    /// whether a conflict was touched.
    pub fn edit(&mut self, range: Range<usize>, text: &str, at_ms: u64) -> bool {
        let range = range.start.min(self.result.len())..range.end.min(self.result.len());
        if range.is_empty() && text.is_empty() {
            return false;
        }
        let joins = self
            .typed_at
            .is_some_and(|last| at_ms.saturating_sub(last) < JOIN_MS);
        if !joins {
            self.push_undo();
        }
        self.typed_at = Some(at_ms);
        let delta = text.len() as isize - range.len() as isize;
        self.result.replace_range(range.clone(), text);
        let mut touched = false;
        for conflict in &mut self.conflicts {
            let c = conflict.result.clone();
            let inside = if range.is_empty() {
                c.start <= range.start
                    && (range.start < c.end || (c.is_empty() && range.start == c.start))
            } else if c.is_empty() {
                range.start < c.start && c.start < range.end
            } else {
                range.start < c.end && range.end > c.start
            };
            if inside {
                let start = c.start.min(range.start);
                let end = (c.end.max(range.end) as isize + delta) as usize;
                conflict.result = start..end.max(start);
                conflict.decision = Decision::ManuallyEdited;
                touched = true;
            } else if c.start >= range.end {
                conflict.result = shift(&c, delta);
            }
        }
        touched
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Steps back through decisions and typing alike (R4).
    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.snapshot());
        self.restore(snapshot);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.snapshot());
        self.restore(snapshot);
        true
    }

    /// Save and Save with Conflicts: every unhandled conflict as markers,
    /// in Current's line endings (R7).
    pub fn file_text(&self) -> String {
        self.endings(self.file_text_lf())
    }

    /// Complete Merge: base text where no decision was made.
    pub fn complete_text(&self) -> String {
        self.endings(self.result.clone())
    }

    fn file_text_lf(&self) -> String {
        let mut out = String::with_capacity(self.result.len());
        let mut at = 0;
        for conflict in &self.conflicts {
            out.push_str(&self.result[at..conflict.result.start]);
            if conflict.decision.handled() {
                out.push_str(&self.result[conflict.result.clone()]);
            } else {
                let mut current = self.current.slice(&conflict.current).to_owned();
                let mut incoming = self.incoming.slice(&conflict.incoming).to_owned();
                ensure_newline(&mut current);
                ensure_newline(&mut incoming);
                out.push_str(&format!(
                    "{} {}\n{current}{}\n{incoming}{} {}\n",
                    MARKERS[0], self.current_name, MARKERS[2], MARKERS[3], self.incoming_name
                ));
            }
            at = conflict.result.end;
        }
        out.push_str(&self.result[at..]);
        out
    }

    fn endings(&self, text: String) -> String {
        if self.crlf {
            text.replace('\n', "\r\n")
        } else {
            text
        }
    }

    fn decide(&mut self, ix: usize, decision: Decision) {
        if self
            .conflicts
            .get(ix)
            .is_none_or(|c| c.decision == decision)
        {
            return;
        }
        self.push_undo();
        self.set(ix, decision, None);
    }

    /// Puts the text of `decision` (or `text`) in the conflict's place and
    /// shifts the ones after it.
    fn set(&mut self, ix: usize, decision: Decision, text: Option<String>) {
        let conflict = &self.conflicts[ix];
        let text = text.unwrap_or_else(|| {
            let current = self.current.slice(&conflict.current);
            let incoming = self.incoming.slice(&conflict.incoming);
            match decision {
                Decision::None | Decision::Ignored => self.base.slice(&conflict.base).to_owned(),
                Decision::Incoming => incoming.to_owned(),
                Decision::Current => current.to_owned(),
                Decision::IncomingThenCurrent => joined(incoming, current),
                Decision::CurrentThenIncoming => joined(current, incoming),
                Decision::ManuallyEdited => self.result[conflict.result.clone()].to_owned(),
            }
        });
        let range = conflict.result.clone();
        let delta = text.len() as isize - range.len() as isize;
        self.result.replace_range(range.clone(), &text);
        self.conflicts[ix].result = range.start..range.start + text.len();
        self.conflicts[ix].decision = decision;
        for later in &mut self.conflicts[ix + 1..] {
            later.result = shift(&later.result, delta);
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            result: self.result.clone(),
            conflicts: self
                .conflicts
                .iter()
                .map(|c| (c.result.clone(), c.decision))
                .collect(),
        }
    }

    fn push_undo(&mut self) {
        self.undo.push(self.snapshot());
        self.redo.clear();
        self.typed_at = None;
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.result = snapshot.result;
        for (conflict, (range, decision)) in self.conflicts.iter_mut().zip(snapshot.conflicts) {
            conflict.result = range;
            conflict.decision = decision;
        }
        self.typed_at = None;
    }
}

/// A pane of the merge editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pane {
    Incoming,
    Current,
    Result,
    Base,
}

impl Pane {
    /// Its place in the per-pane arrays of [`Unit::lines`] and [`MergeDoc::hidden`].
    pub fn ix(self) -> usize {
        self as usize
    }
}

/// A run of aligned rows: the lines between two conflicts, or a conflict
/// with its action row. Every pane gives it the same number of rows, so
/// the panes scroll in step (R6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub conflict: Option<usize>,
    /// Lines in each pane, by [`Pane`] order.
    pub lines: [Range<usize>; 4],
    pub rows: usize,
}

/// Where each pane's lines sit on the shared rows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layout {
    pub units: Vec<Unit>,
}

/// Blank rows the editor shows beside a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Padding {
    pub line: usize,
    pub above: bool,
    pub rows: usize,
}

impl Layout {
    /// The shared rows of three versions only shown beside each other
    /// (`066` R6): every chunk takes the same rows in each pane, with no
    /// action rows. The Result has no lines.
    pub fn of_chunks(chunks: &[Chunk]) -> Self {
        let units = chunks
            .iter()
            .map(|c| Unit {
                conflict: None,
                lines: [c.incoming.clone(), c.current.clone(), 0..0, c.base.clone()],
                rows: c.incoming.len().max(c.current.len()).max(c.base.len()),
            })
            .collect();
        Self { units }
    }

    /// The blank rows `pane` needs so its lines sit on the shared rows.
    pub fn padding(&self, pane: Pane) -> Vec<Padding> {
        let mut out = Vec::new();
        let mut pending = 0;
        let mut last = None;
        for unit in &self.units {
            let lines = &unit.lines[pane.ix()];
            let above = usize::from(unit.conflict.is_some());
            if lines.is_empty() {
                pending += unit.rows;
                continue;
            }
            if pending + above > 0 {
                out.push(Padding {
                    line: lines.start,
                    above: true,
                    rows: pending + above,
                });
            }
            pending = unit.rows - above - lines.len();
            last = Some(lines.end - 1);
        }
        if pending > 0 {
            out.push(Padding {
                line: last.unwrap_or(0),
                above: last.is_none(),
                rows: pending,
            });
        }
        out
    }

    /// The shared row of a pane's line.
    pub fn row_of(&self, pane: Pane, line: usize) -> usize {
        let mut row = 0;
        for unit in &self.units {
            let lines = &unit.lines[pane.ix()];
            if lines.contains(&line) {
                return row + usize::from(unit.conflict.is_some()) + line - lines.start;
            }
            row += unit.rows;
        }
        row
    }

    /// The first shared row of a conflict (its action row) and how many it takes.
    pub fn conflict_rows(&self, ix: usize) -> Option<Range<usize>> {
        let mut row = 0;
        for unit in &self.units {
            if unit.conflict == Some(ix) {
                return Some(row..row + unit.rows);
            }
            row += unit.rows;
        }
        None
    }

    pub fn total_rows(&self) -> usize {
        self.units.iter().map(|u| u.rows).sum()
    }
}

impl MergeDoc {
    /// The shared rows of `panes` (R6).
    pub fn layout(&self, panes: &[Pane]) -> Layout {
        let result = Lines::new(self.result.clone());
        let line_of = |byte: usize| match result.starts.binary_search(&byte) {
            Ok(ix) => ix,
            Err(ix) => ix - 1,
        };
        let result_lines: Vec<Range<usize>> = self
            .conflicts
            .iter()
            .map(|c| {
                let start = line_of(c.result.start);
                let end = if c.result.is_empty() {
                    start
                } else {
                    line_of(c.result.end - 1) + 1
                };
                start..end
            })
            .collect();
        let totals = [
            self.incoming.len(),
            self.current.len(),
            result.len(),
            self.base.len(),
        ];
        let conflict_lines = |c: &Conflict, ix: usize| -> [Range<usize>; 4] {
            [
                c.incoming.clone(),
                c.current.clone(),
                result_lines[ix].clone(),
                c.base.clone(),
            ]
        };
        let rows = |lines: &[Range<usize>; 4], extra: usize| {
            extra + panes.iter().map(|p| lines[p.ix()].len()).max().unwrap_or(0)
        };
        let mut units = Vec::with_capacity(self.conflicts.len() * 2 + 1);
        let mut at = [0usize; 4];
        for (ix, conflict) in self.conflicts.iter().enumerate() {
            let lines = conflict_lines(conflict, ix);
            let before: [Range<usize>; 4] =
                std::array::from_fn(|p| at[p]..lines[p].start.max(at[p]));
            units.push(Unit {
                conflict: None,
                rows: rows(&before, 0),
                lines: before,
            });
            let lines: [Range<usize>; 4] =
                std::array::from_fn(|p| lines[p].start.max(at[p])..lines[p].end.max(at[p]));
            at = std::array::from_fn(|p| lines[p].end);
            units.push(Unit {
                conflict: Some(ix),
                rows: rows(&lines, 1),
                lines,
            });
        }
        let after: [Range<usize>; 4] = std::array::from_fn(|p| at[p]..totals[p].max(at[p]));
        units.push(Unit {
            conflict: None,
            rows: rows(&after, 0),
            lines: after,
        });
        Layout { units }
    }

    /// Every chunk but the conflicts: its index, its lines in each pane by
    /// [`Pane`] order, and whether the Result still lines up there (a stretch
    /// between conflicts typed into so that it no longer does is `false`).
    fn placed(&self) -> Vec<(usize, [Range<usize>; 4], bool)> {
        let layout = self.layout(&[Pane::Result]);
        let conflicts: Vec<&[Range<usize>; 4]> = layout
            .units
            .iter()
            .filter(|u| u.conflict.is_some())
            .map(|u| &u.lines)
            .collect();
        let mut out = Vec::new();
        let mut from = 0;
        let mut at = [0usize; 4];
        let mut next = 0;
        let mut close = |out: &mut Vec<(usize, [Range<usize>; 4], bool)>, at: usize, want| {
            for item in &mut out[from..] {
                item.2 = at == want;
            }
            from = out.len();
        };
        for (ix, chunk) in self.chunks.iter().enumerate() {
            if chunk.kind == ChunkKind::Conflict {
                let Some(lines) = conflicts.get(next) else {
                    return Vec::new();
                };
                close(&mut out, at[2], lines[2].start);
                at = std::array::from_fn(|p| lines[p].end);
                next += 1;
                continue;
            }
            let result_len = match chunk.kind {
                ChunkKind::Incoming => chunk.incoming.len(),
                ChunkKind::Same => chunk.base.len(),
                _ => chunk.current.len(),
            };
            let lens = [
                chunk.incoming.len(),
                chunk.current.len(),
                result_len,
                chunk.base.len(),
            ];
            out.push((ix, std::array::from_fn(|p| at[p]..at[p] + lens[p]), false));
            for (p, len) in lens.into_iter().enumerate() {
                at[p] += len;
            }
        }
        let total = Lines::new(self.result.clone()).len();
        close(&mut out, at[2], total);
        out
    }

    /// The lines "Collapse Unchanged Regions" hides (US3.4), by [`Pane`]
    /// order: unchanged runs more than 3 lines from any change, the same
    /// length in every pane so the conflicts stay level. A stretch of the
    /// Result typed into so that it no longer lines up is left shown.
    pub fn hidden(&self) -> Vec<[Range<usize>; 4]> {
        const CONTEXT: usize = 3;
        let last = self.chunks.len().saturating_sub(1);
        self.placed()
            .into_iter()
            .filter(|(ix, _, lines_up)| *lines_up && self.chunks[*ix].kind == ChunkKind::Same)
            .filter_map(|(ix, lines, _)| {
                let skip = if ix == 0 { 0 } else { CONTEXT };
                let keep = if ix == last { 0 } else { CONTEXT };
                let n = lines[3].len().checked_sub(skip + keep).filter(|n| *n > 0)?;
                Some(std::array::from_fn(|p| {
                    lines[p].start + skip..lines[p].start + skip + n
                }))
            })
            .collect()
    }

    /// The changes git merged without a conflict (US4.3), by [`Pane`] order:
    /// each side's own changes in its pane, all of them in the Result where it
    /// still lines up, none in Base.
    pub fn clean(&self) -> Vec<[Range<usize>; 4]> {
        self.placed()
            .into_iter()
            .filter_map(|(ix, lines, lines_up)| {
                let kind = self.chunks[ix].kind;
                if kind == ChunkKind::Same {
                    return None;
                }
                let keep = |pane: Pane| match pane {
                    Pane::Incoming => kind != ChunkKind::Current,
                    Pane::Current => kind != ChunkKind::Incoming,
                    Pane::Result => lines_up,
                    Pane::Base => false,
                };
                let panes = [Pane::Incoming, Pane::Current, Pane::Result, Pane::Base];
                Some(std::array::from_fn(|p| {
                    if keep(panes[p]) {
                        lines[p].clone()
                    } else {
                        lines[p].start..lines[p].start
                    }
                }))
            })
            .collect()
    }
}

fn shift(range: &Range<usize>, delta: isize) -> Range<usize> {
    let move_by = |at: usize| (at as isize + delta).max(0) as usize;
    move_by(range.start)..move_by(range.end)
}

/// The text with every marker line cut to its marker and base sections
/// dropped, and for each line kept, its line in the original (R5).
fn normalized(text: &str) -> (Lines, Vec<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut orig = Vec::new();
    let mut in_base = false;
    for (ix, line) in text.split_inclusive('\n').enumerate() {
        let marker = MARKERS.iter().find(|m| line.starts_with(**m));
        match marker {
            Some(&m) if m == MARKERS[1] => {
                in_base = true;
                continue;
            }
            Some(&m) => {
                in_base = false;
                out.push_str(m);
                out.push('\n');
            }
            None if in_base => continue,
            None => out.push_str(line),
        }
        orig.push(ix);
    }
    (Lines::new(out), orig)
}

#[cfg(test)]
mod tests;
