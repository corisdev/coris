//! Interactive rebase (`025-interactive-rebase`): the list the screen edits
//! and its rules, the todo Coris hands to git, and the progress git keeps in
//! `<gitdir>/rebase-merge`.
//!
//! The rules are pure. The todo uses only `pick`, `edit`, `fixup`, `drop`
//! and `exec`, so git never opens an editor (research R2): a `reword` is a
//! `pick` followed by an amend of its message, and a `squash` group is a
//! row of `fixup`s followed by an amend with the group's message.

use std::fs;
use std::path::{Path, PathBuf};

use crate::CommitId;

/// What happens to one commit of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RebaseAction {
    Pick,
    Reword,
    Edit,
    Squash,
    Fixup,
    Drop,
}

impl RebaseAction {
    /// The order a click on the action chip cycles through.
    pub const ORDER: [RebaseAction; 6] = [
        RebaseAction::Pick,
        RebaseAction::Reword,
        RebaseAction::Edit,
        RebaseAction::Squash,
        RebaseAction::Fixup,
        RebaseAction::Drop,
    ];

    /// The key that sets this action on the selected row.
    pub fn key(self) -> char {
        match self {
            Self::Pick => 'p',
            Self::Reword => 'r',
            Self::Edit => 'e',
            Self::Squash => 's',
            Self::Fixup => 'f',
            Self::Drop => 'd',
        }
    }

    /// The action for a key of the legend.
    pub fn from_key(key: char) -> Option<Self> {
        Self::ORDER.into_iter().find(|a| a.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pick => "pick",
            Self::Reword => "reword",
            Self::Edit => "edit",
            Self::Squash => "squash",
            Self::Fixup => "fixup",
            Self::Drop => "drop",
        }
    }

    /// The grey note after the summary; empty for `pick`.
    pub fn note(self) -> &'static str {
        match self {
            Self::Pick => "",
            Self::Reword => "uses the message below",
            Self::Edit => "stops here to amend",
            Self::Squash => "melds into the commit below, messages combined",
            Self::Fixup => "melds into the commit below, message discarded",
            Self::Drop => "removed",
        }
    }

    /// `squash` and `fixup`: the commit melds into the one before it, drawn
    /// below it on the screen.
    pub fn melds(self) -> bool {
        matches!(self, Self::Squash | Self::Fixup)
    }

    /// Every action but `drop` keeps the commit's changes.
    pub fn kept(self) -> bool {
        self != Self::Drop
    }

    fn next(self) -> Self {
        let i = Self::ORDER.iter().position(|a| *a == self).unwrap_or(0);
        Self::ORDER[(i + 1) % Self::ORDER.len()]
    }
}

/// One commit a rebase would replay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCommit {
    pub id: CommitId,
    /// The first 7 characters of the id.
    pub short_id: String,
    pub summary: String,
    /// The full message, without its trailing newline.
    pub message: String,
    /// Author time, seconds since the Unix epoch.
    pub time: i64,
    /// A remote branch already holds this commit.
    pub published: bool,
}

/// What a rebase onto a commit would replay, read before anything runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebasePlan {
    /// HEAD when the plan was read; Start checks it.
    pub head: CommitId,
    /// The branch, or `None` when HEAD is detached.
    pub head_name: Option<String>,
    /// The base commit (its `published` is unused).
    pub onto: PlannedCommit,
    /// Branch and tag names at the base.
    pub onto_labels: Vec<String>,
    /// Oldest first, merges left out.
    pub commits: Vec<PlannedCommit>,
    /// Merge commits in the range: git flattens them.
    pub merges_skipped: usize,
    /// The head branch's upstream, such as `origin/main`.
    pub upstream: Option<String>,
    /// Commits HEAD is ahead of the upstream.
    pub ahead: usize,
    /// Remote branches that hold any planned commit.
    pub published_on: Vec<String>,
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoEntry {
    /// Index into [`RebasePlan::commits`].
    pub commit: usize,
    pub action: RebaseAction,
    /// The user's message for the group this row heads.
    pub message: Option<String>,
}

/// A kept row and the `squash`/`fixup` rows that meld into it. Positions
/// are indices into [`RebaseTodo::entries`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub head: usize,
    pub members: Vec<usize>,
}

/// What keeps Start from running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TodoProblem {
    /// Every row is `drop`.
    NothingKept,
    /// The first kept row (at this position) is `squash` or `fixup`.
    NoCommitAbove(usize),
    /// The group headed at this position needs a message and has a blank one.
    EmptyMessage(usize),
}

impl TodoProblem {
    pub fn text(&self) -> String {
        match self {
            Self::NothingKept => {
                "Every commit is dropped. Use Reset current branch instead.".to_owned()
            }
            Self::NoCommitAbove(_) => {
                "The oldest commit has nothing below to meld into.".to_owned()
            }
            Self::EmptyMessage(_) => "Write a message for the commit.".to_owned(),
        }
    }
}

/// The list the screen edits, oldest first (the screen draws it newest
/// first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebaseTodo {
    entries: Vec<TodoEntry>,
}

impl RebaseTodo {
    /// Every commit `pick`, in plan order.
    pub fn new(plan: &RebasePlan) -> Self {
        Self {
            entries: (0..plan.commits.len())
                .map(|commit| TodoEntry {
                    commit,
                    action: RebaseAction::Pick,
                    message: None,
                })
                .collect(),
        }
    }

    pub fn entries(&self) -> &[TodoEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Back to [`RebaseTodo::new`] (the Reset chip).
    pub fn reset(&mut self, plan: &RebasePlan) {
        *self = Self::new(plan);
    }

    /// Sets the action of the row at `i`. A message survives a member's
    /// change; it is dropped from a row that no longer heads a group that
    /// needs one.
    pub fn set_action(&mut self, i: usize, action: RebaseAction) {
        if let Some(entry) = self.entries.get_mut(i) {
            entry.action = action;
            self.forget_stale_messages(None);
        }
    }

    /// The next action in [`RebaseAction::ORDER`]. On the first kept row,
    /// `squash` and `fixup` are skipped to `drop`: there is nothing before it.
    pub fn cycle(&mut self, i: usize) {
        let Some(entry) = self.entries.get(i) else {
            return;
        };
        let mut next = entry.action.next();
        let first = self.entries[..i].iter().all(|e| !e.action.kept());
        if first && next.melds() {
            next = RebaseAction::Drop;
        }
        self.set_action(i, next);
    }

    /// Moves the row at `from` to `to` (clamped); returns where it is now.
    /// Messages of groups whose rows changed are reset to their default.
    pub fn move_to(&mut self, from: usize, to: usize) -> usize {
        if from >= self.entries.len() {
            return from;
        }
        let to = to.min(self.entries.len() - 1);
        if from == to {
            return to;
        }
        let before = self.group_commits();
        let entry = self.entries.remove(from);
        self.entries.insert(to, entry);
        self.forget_stale_messages(Some(&before));
        to
    }

    pub fn move_up(&mut self, i: usize) -> usize {
        if i == 0 { 0 } else { self.move_to(i, i - 1) }
    }

    pub fn move_down(&mut self, i: usize) -> usize {
        self.move_to(i, i + 1)
    }

    /// The groups over kept rows, in list order. A melding row with no kept
    /// row above it belongs to no group (see [`TodoProblem::NoCommitAbove`]).
    pub fn groups(&self) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        for (i, entry) in self.entries.iter().enumerate() {
            if !entry.action.kept() {
                continue;
            }
            if entry.action.melds() {
                if let Some(group) = groups.last_mut() {
                    group.members.push(i);
                }
            } else {
                groups.push(Group {
                    head: i,
                    members: Vec::new(),
                });
            }
        }
        groups
    }

    fn group_at(&self, head: usize) -> Option<Group> {
        self.groups().into_iter().find(|g| g.head == head)
    }

    /// Whether the group headed at `head` takes a message from the screen:
    /// its head is `reword`, or one of its members is `squash`.
    pub fn needs_message(&self, head: usize) -> bool {
        self.group_at(head)
            .is_some_and(|g| self.group_needs_message(&g))
    }

    fn group_needs_message(&self, group: &Group) -> bool {
        self.entries[group.head].action == RebaseAction::Reword
            || group
                .members
                .iter()
                .any(|&m| self.entries[m].action == RebaseAction::Squash)
    }

    /// The message a group gets unless the user writes one: the head's, and
    /// with `squash` members, theirs after it, a blank line between. `fixup`
    /// members add nothing.
    pub fn default_message(&self, head: usize, plan: &RebasePlan) -> String {
        let text = |i: usize| {
            plan.commits
                .get(self.entries[i].commit)
                .map(|c| c.message.trim_end().to_owned())
                .unwrap_or_default()
        };
        let Some(group) = self.group_at(head) else {
            return self
                .entries
                .get(head)
                .map(|_| text(head))
                .unwrap_or_default();
        };
        let mut parts = vec![text(group.head)];
        for &m in &group.members {
            if self.entries[m].action == RebaseAction::Squash {
                parts.push(text(m));
            }
        }
        parts.join("\n\n")
    }

    /// The user's message for the group, or its default.
    pub fn message(&self, head: usize, plan: &RebasePlan) -> String {
        match self.entries.get(head).and_then(|e| e.message.clone()) {
            Some(message) => message,
            None => self.default_message(head, plan),
        }
    }

    pub fn set_message(&mut self, head: usize, text: impl Into<String>) {
        if let Some(entry) = self.entries.get_mut(head) {
            entry.message = Some(text.into());
        }
    }

    /// The number of commits on the branch after the rebase.
    pub fn commits_after(&self) -> usize {
        self.groups().len()
    }

    /// What keeps Start from running, if anything.
    pub fn problem(&self, plan: &RebasePlan) -> Option<TodoProblem> {
        let first = self.entries.iter().position(|e| e.action.kept());
        let Some(first) = first else {
            return (!self.entries.is_empty()).then_some(TodoProblem::NothingKept);
        };
        if self.entries[first].action.melds() {
            return Some(TodoProblem::NoCommitAbove(first));
        }
        self.groups()
            .into_iter()
            .find(|g| self.group_needs_message(g) && self.message(g.head, plan).trim().is_empty())
            .map(|g| TodoProblem::EmptyMessage(g.head))
    }

    /// Whether the rows are each commit of the plan exactly once.
    pub fn is_permutation_of(&self, plan: &RebasePlan) -> bool {
        let mut seen: Vec<usize> = self.entries.iter().map(|e| e.commit).collect();
        seen.sort_unstable();
        seen.len() == plan.commits.len() && seen.iter().enumerate().all(|(i, &c)| i == c)
    }

    /// Each group as the commits it holds, head first.
    fn group_commits(&self) -> Vec<Vec<usize>> {
        self.groups()
            .iter()
            .map(|g| {
                std::iter::once(g.head)
                    .chain(g.members.iter().copied())
                    .map(|i| self.entries[i].commit)
                    .collect()
            })
            .collect()
    }

    /// Drops a message from a row that no longer heads a group needing one,
    /// and, after a move (`before` given), from a group whose commits changed.
    fn forget_stale_messages(&mut self, before: Option<&Vec<Vec<usize>>>) {
        let groups = self.groups();
        let keep: Vec<usize> = groups
            .iter()
            .filter(|g| self.group_needs_message(g))
            .filter(|g| {
                let Some(before) = before else {
                    return true;
                };
                let now: Vec<usize> = std::iter::once(g.head)
                    .chain(g.members.iter().copied())
                    .map(|i| self.entries[i].commit)
                    .collect();
                before.contains(&now)
            })
            .map(|g| g.head)
            .collect();
        for (i, entry) in self.entries.iter_mut().enumerate() {
            if !keep.contains(&i) {
                entry.message = None;
            }
        }
    }
}

/// The folder under the git dir where Coris writes its todo and messages.
pub(crate) const WORK_DIR: &str = "coris-rebase";

/// Quotes `text` for `sh`: inside single quotes, `'` becomes `'\''`.
pub(crate) fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The todo for git and the message files to write first (research R2).
/// `git` is the program the `exec` lines run; `dir` is where the message
/// files go.
pub(crate) fn script(
    plan: &RebasePlan,
    todo: &RebaseTodo,
    git: &Path,
    dir: &Path,
) -> (String, Vec<(PathBuf, String)>) {
    let mut text = String::from("# Written by Coris (interactive rebase).\n");
    let mut files = Vec::new();
    let groups = todo.groups();
    for (i, entry) in todo.entries.iter().enumerate() {
        let commit = &plan.commits[entry.commit];
        let command = match entry.action {
            RebaseAction::Pick | RebaseAction::Reword => "pick",
            RebaseAction::Edit => "edit",
            RebaseAction::Squash | RebaseAction::Fixup => "fixup",
            RebaseAction::Drop => "drop",
        };
        text.push_str(&format!("{command} {} {}\n", commit.id.0, commit.summary));
        let ends = groups
            .iter()
            .find(|g| g.members.last().copied().unwrap_or(g.head) == i);
        if let Some(group) = ends
            && todo.group_needs_message(group)
        {
            let path = dir.join(format!("msg-{}", files.len()));
            text.push_str(&format!(
                "exec {} commit --amend --only --allow-empty -q -F {}\n",
                sh_quote(&git.to_string_lossy()),
                sh_quote(&path.to_string_lossy()),
            ));
            let mut message = todo.message(group.head, plan).trim_end().to_owned();
            message.push('\n');
            files.push((path, message));
        }
    }
    (text, files)
}

/// How far a rebase in progress got and why it stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebaseProgress {
    pub onto: CommitId,
    /// The branch being rebased; `None` when it started detached.
    pub head_name: Option<String>,
    pub orig_head: CommitId,
    /// Commit lines done.
    pub step: usize,
    /// Commit lines in all.
    pub total: usize,
    pub stopped_at: Option<StoppedCommit>,
    pub reason: StopReason,
}

/// The commit a rebase stopped at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoppedCommit {
    pub id: CommitId,
    /// The first 7 characters of the id.
    pub short_id: String,
    /// The first line of its message.
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    /// The index has conflicts.
    Conflict,
    /// Stopped at an `edit` row.
    Edit,
    /// The amend that sets a message failed; git's output.
    Message(String),
    /// Anything else, such as untracked files in the way; git's output.
    Other(String),
}

/// How a start or continue ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RebaseOutcome {
    Done,
    Stopped(RebaseProgress),
}

const COMMIT_COMMANDS: [&str; 12] = [
    "pick", "p", "reword", "r", "edit", "e", "squash", "s", "fixup", "f", "drop", "d",
];

/// The id of a commit line (`pick <id> …`, `fixup -C <id> …`), or `None`
/// for any other line.
fn commit_line(line: &str) -> Option<&str> {
    let mut words = line.split_whitespace();
    let command = words.next()?;
    if !COMMIT_COMMANDS.contains(&command) {
        return None;
    }
    words.find(|w| !w.starts_with('-'))
}

fn lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

fn read_trimmed(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// Reads `<gitdir>/rebase-merge` (research R4). `conflicts` says whether
/// the index has conflicts; `resolve` turns a (possibly short) id into the
/// full id and the summary. `None` when `dir` does not exist.
pub(crate) fn read_progress(
    dir: &Path,
    conflicts: bool,
    resolve: impl Fn(&str) -> Option<(CommitId, String)>,
) -> Option<RebaseProgress> {
    if !dir.is_dir() {
        return None;
    }
    let done = lines(&dir.join("done"));
    let rest = lines(&dir.join("git-rebase-todo"));
    let step = done.iter().filter(|l| commit_line(l).is_some()).count();
    let total = step + rest.iter().filter(|l| commit_line(l).is_some()).count();
    let head_name = read_trimmed(&dir.join("head-name"));
    let head_name = head_name.strip_prefix("refs/heads/").map(str::to_owned);
    let stopped = read_trimmed(&dir.join("stopped-sha"));
    let stopped = if stopped.is_empty() {
        done.iter()
            .rev()
            .find_map(|l| commit_line(l))
            .map(str::to_owned)
    } else {
        Some(stopped)
    };
    let stopped_at = stopped.and_then(|id| {
        let (id, summary) = resolve(&id)?;
        Some(StoppedCommit {
            short_id: id.0.chars().take(7).collect(),
            id,
            summary,
        })
    });
    let last = done.last().map(String::as_str).unwrap_or_default();
    let reason = if conflicts {
        StopReason::Conflict
    } else if last.starts_with("exec ") && last.contains(WORK_DIR) {
        StopReason::Message(String::new())
    } else if matches!(last.split_whitespace().next(), Some("edit" | "e")) {
        StopReason::Edit
    } else {
        StopReason::Other(String::new())
    };
    Some(RebaseProgress {
        onto: CommitId(read_trimmed(&dir.join("onto"))),
        head_name,
        orig_head: CommitId(read_trimmed(&dir.join("orig-head"))),
        step,
        total,
        stopped_at,
        reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use RebaseAction::*;

    fn commit(n: usize) -> PlannedCommit {
        PlannedCommit {
            id: CommitId(format!("{n:0>40}")),
            short_id: format!("{n:0>7}"),
            summary: format!("c{n}"),
            message: format!("c{n}\n\nbody {n}\n"),
            time: 0,
            published: false,
        }
    }

    fn plan(n: usize) -> RebasePlan {
        RebasePlan {
            head: CommitId("h".into()),
            head_name: Some("topic".into()),
            onto: commit(99),
            onto_labels: Vec::new(),
            commits: (0..n).map(commit).collect(),
            merges_skipped: 0,
            upstream: None,
            ahead: 0,
            published_on: Vec::new(),
        }
    }

    fn actions(todo: &RebaseTodo) -> Vec<RebaseAction> {
        todo.entries().iter().map(|e| e.action).collect()
    }

    fn order(todo: &RebaseTodo) -> Vec<usize> {
        todo.entries().iter().map(|e| e.commit).collect()
    }

    fn with(plan: &RebasePlan, acts: &[RebaseAction]) -> RebaseTodo {
        let mut todo = RebaseTodo::new(plan);
        for (i, a) in acts.iter().enumerate() {
            todo.set_action(i, *a);
        }
        todo
    }

    #[test]
    fn new_picks_everything_in_plan_order_and_reset_returns_to_it() {
        let p = plan(3);
        let mut todo = RebaseTodo::new(&p);
        assert_eq!(actions(&todo), [Pick, Pick, Pick]);
        assert_eq!(order(&todo), [0, 1, 2]);
        todo.set_action(1, Drop);
        todo.move_to(2, 0);
        todo.reset(&p);
        assert_eq!(todo, RebaseTodo::new(&p));
    }

    #[test]
    fn keys_and_labels() {
        for a in RebaseAction::ORDER {
            assert_eq!(RebaseAction::from_key(a.key()), Some(a));
        }
        assert_eq!(RebaseAction::from_key('x'), None);
        assert_eq!(Squash.label(), "squash");
        assert_eq!(Pick.note(), "");
        assert!(Fixup.melds() && !Edit.melds());
        assert!(!Drop.kept() && Squash.kept());
    }

    #[test]
    fn cycle_skips_melding_on_the_first_kept_row() {
        let p = plan(3);
        let mut todo = RebaseTodo::new(&p);
        let mut seen = Vec::new();
        for _ in 0..4 {
            todo.cycle(0);
            seen.push(todo.entries()[0].action);
        }
        assert_eq!(seen, [Reword, Edit, Drop, Pick]);
        let mut seen = Vec::new();
        for _ in 0..6 {
            todo.cycle(1);
            seen.push(todo.entries()[1].action);
        }
        assert_eq!(seen, [Reword, Edit, Squash, Fixup, Drop, Pick]);
        // With the first row dropped, the second is the first kept one.
        todo.set_action(0, Drop);
        todo.set_action(1, Edit);
        todo.cycle(1);
        assert_eq!(todo.entries()[1].action, Drop);
    }

    #[test]
    fn moves_keep_a_permutation_and_stop_at_the_ends() {
        let p = plan(4);
        let mut todo = RebaseTodo::new(&p);
        assert_eq!(todo.move_to(3, 0), 0);
        assert_eq!(order(&todo), [3, 0, 1, 2]);
        assert_eq!(todo.move_up(0), 0);
        assert_eq!(todo.move_down(3), 3);
        assert_eq!(todo.move_down(0), 1);
        assert_eq!(order(&todo), [0, 3, 1, 2]);
        assert_eq!(todo.move_to(1, 99), 3);
        assert_eq!(order(&todo), [0, 1, 2, 3]);
        assert!(todo.is_permutation_of(&p));
        assert!(!todo.is_permutation_of(&plan(5)));
    }

    #[test]
    fn groups_skip_drops_between_members() {
        let p = plan(5);
        let todo = with(&p, &[Pick, Squash, Drop, Fixup, Edit]);
        assert_eq!(
            todo.groups(),
            [
                Group {
                    head: 0,
                    members: vec![1, 3]
                },
                Group {
                    head: 4,
                    members: vec![]
                },
            ]
        );
        assert_eq!(todo.commits_after(), 2);
    }

    #[test]
    fn messages_by_group() {
        let p = plan(4);
        let todo = with(&p, &[Reword, Pick, Fixup, Pick]);
        assert!(todo.needs_message(0));
        assert_eq!(todo.default_message(0, &p), "c0\n\nbody 0");
        assert!(
            !todo.needs_message(1),
            "fixup only keeps the head's message"
        );
        assert!(!todo.needs_message(2), "a member is no head");

        let todo = with(&p, &[Pick, Squash, Fixup, Squash]);
        assert!(todo.needs_message(0));
        assert_eq!(
            todo.default_message(0, &p),
            "c0\n\nbody 0\n\nc1\n\nbody 1\n\nc3\n\nbody 3"
        );

        let todo = with(&p, &[Reword, Squash, Pick, Pick]);
        assert_eq!(todo.default_message(0, &p), "c0\n\nbody 0\n\nc1\n\nbody 1");
    }

    #[test]
    fn a_message_survives_member_changes_and_not_broken_groups() {
        let p = plan(4);
        let mut todo = with(&p, &[Pick, Squash, Squash, Pick]);
        todo.set_message(0, "mine");
        todo.set_action(2, Fixup);
        assert_eq!(todo.message(0, &p), "mine");
        // A move that changes the group's rows resets it.
        todo.move_to(3, 1);
        assert_eq!(todo.message(0, &p), p.commits[0].message.trim_end());

        let mut todo = with(&p, &[Reword, Pick, Pick, Pick]);
        todo.set_message(0, "mine");
        // Moving another group around keeps it.
        todo.move_to(3, 2);
        assert_eq!(todo.message(0, &p), "mine");
        // The head turning into something with no message drops it.
        todo.set_action(0, Pick);
        todo.set_action(0, Reword);
        assert_eq!(todo.message(0, &p), "c0\n\nbody 0");
    }

    #[test]
    fn problems() {
        let p = plan(3);
        assert_eq!(RebaseTodo::new(&p).problem(&p), None);
        assert_eq!(
            with(&p, &[Drop, Drop, Drop]).problem(&p),
            Some(TodoProblem::NothingKept)
        );
        assert_eq!(
            with(&p, &[Squash, Pick, Pick]).problem(&p),
            Some(TodoProblem::NoCommitAbove(0))
        );
        assert_eq!(
            with(&p, &[Drop, Fixup, Pick]).problem(&p),
            Some(TodoProblem::NoCommitAbove(1))
        );
        let mut todo = with(&p, &[Pick, Reword, Pick]);
        todo.set_message(1, "  \n");
        assert_eq!(todo.problem(&p), Some(TodoProblem::EmptyMessage(1)));
        assert!(!TodoProblem::NothingKept.text().is_empty());
        assert_eq!(RebaseTodo::new(&plan(0)).problem(&plan(0)), None);
    }

    #[test]
    fn the_script_uses_no_editor_commands() {
        let p = plan(4);
        let mut todo = with(&p, &[Pick, Squash, Drop, Fixup]);
        todo.set_message(0, "joined\n");
        let (text, files) = script(&p, &todo, Path::new("git"), Path::new("/g/coris-rebase"));
        let id = |n: usize| p.commits[n].id.0.clone();
        assert_eq!(
            text,
            format!(
                "# Written by Coris (interactive rebase).\n\
                 pick {} c0\nfixup {} c1\ndrop {} c2\nfixup {} c3\n\
                 exec 'git' commit --amend --only --allow-empty -q -F '/g/coris-rebase/msg-0'\n",
                id(0),
                id(1),
                id(2),
                id(3)
            )
        );
        assert_eq!(
            files,
            [(
                PathBuf::from("/g/coris-rebase/msg-0"),
                "joined\n".to_owned()
            )]
        );

        let todo = with(&p, &[Reword, Edit, Pick, Reword]);
        let (text, files) = script(&p, &todo, Path::new("git"), Path::new("/d"));
        let lines: Vec<&str> = text.lines().skip(1).collect();
        assert!(lines[0].starts_with("pick "));
        assert!(lines[1].ends_with("-F '/d/msg-0'"));
        assert!(lines[2].starts_with("edit "));
        assert!(lines[3].starts_with("pick "));
        assert!(lines[4].starts_with("pick "));
        assert!(lines[5].ends_with("-F '/d/msg-1'"));
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].1, "c0\n\nbody 0\n");
        for line in text.lines() {
            let command = line.split_whitespace().next().unwrap();
            assert!(
                ["#", "pick", "edit", "fixup", "drop", "exec"].contains(&command),
                "{line}"
            );
        }
    }

    #[test]
    fn quoting_survives_spaces_and_quotes() {
        assert_eq!(sh_quote("/a b/c"), "'/a b/c'");
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
        let p = plan(1);
        let todo = with(&p, &[Reword]);
        let (text, _) = script(&p, &todo, Path::new("/opt/my git"), Path::new("/x'y"));
        assert!(text.contains("exec '/opt/my git' commit"));
        assert!(text.contains("-F '/x'\\''y/msg-0'"));
    }

    fn progress_dir(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, content) in files {
            fs::write(dir.path().join(name), content).unwrap();
        }
        dir
    }

    fn resolve(id: &str) -> Option<(CommitId, String)> {
        Some((CommitId(format!("{id:0<40}")), format!("summary of {id}")))
    }

    #[test]
    fn progress_counts_commit_lines_only() {
        let dir = progress_dir(&[
            ("onto", "aaaa\n"),
            ("orig-head", "bbbb\n"),
            ("head-name", "refs/heads/topic\n"),
            (
                "done",
                "pick 1111111 one\nexec 'git' commit --amend -F '/g/coris-rebase/msg-0'\nedit 2222222 two\n",
            ),
            (
                "git-rebase-todo",
                "fixup -C 3333333 three\ndrop 4444444 four\n# comment\n\n",
            ),
        ]);
        let p = read_progress(dir.path(), false, resolve).unwrap();
        assert_eq!((p.step, p.total), (2, 4));
        assert_eq!(p.head_name.as_deref(), Some("topic"));
        assert_eq!(p.onto, CommitId("aaaa".into()));
        assert_eq!(p.orig_head, CommitId("bbbb".into()));
        assert_eq!(p.reason, StopReason::Edit);
        let stopped = p.stopped_at.unwrap();
        assert_eq!(stopped.short_id, "2222222");
        assert_eq!(stopped.summary, "summary of 2222222");
    }

    #[test]
    fn progress_reasons() {
        let base = [
            ("head-name", "detached HEAD"),
            ("onto", "a"),
            ("orig-head", "b"),
        ];
        let with_done = |done: &'static str, extra: Option<(&'static str, &'static str)>| {
            let mut files = base.to_vec();
            files.push(("done", done));
            files.extend(extra);
            progress_dir(&files)
        };
        let dir = with_done("pick 1111111 one\n", None);
        let p = read_progress(dir.path(), true, resolve).unwrap();
        assert_eq!(p.reason, StopReason::Conflict);
        assert_eq!(p.head_name, None);

        let dir = with_done(
            "pick 1111111 one\nexec 'git' commit --amend -F '/g/coris-rebase/msg-0'\n",
            None,
        );
        let p = read_progress(dir.path(), false, resolve).unwrap();
        assert_eq!(p.reason, StopReason::Message(String::new()));
        assert_eq!(p.stopped_at.unwrap().short_id, "1111111");

        let dir = with_done("pick 1111111 one\n", Some(("stopped-sha", "99999\n")));
        let p = read_progress(dir.path(), false, resolve).unwrap();
        assert_eq!(p.reason, StopReason::Other(String::new()));
        assert_eq!(p.stopped_at.unwrap().short_id, "9999900");

        let dir = with_done("e 1111111 one\n", None);
        let p = read_progress(dir.path(), false, resolve).unwrap();
        assert_eq!(p.reason, StopReason::Edit);

        assert_eq!(
            read_progress(&dir.path().join("none"), false, resolve),
            None
        );
    }
}
