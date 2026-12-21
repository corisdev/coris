//! The Timeline view's model (`034-timeline`): one file's history merged from
//! Git commits, agent edits and local saves, newest first.
//!
//! Entries are built from plain fields, so this module knows neither Git nor
//! agents; the view fills them from `coris_git` and `coris_agent`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Entries shown at first and added by each "Load more".
pub const PAGE: usize = 50;

/// A commit that changed the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitFields {
    pub id: String,
    pub short_id: String,
    pub summary: String,
    pub author: String,
    /// The author is the repository's `user.email`.
    pub you: bool,
    /// The file's path, relative to the repository, at this commit.
    pub path: PathBuf,
}

/// One turn's edit of the file by an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFields {
    pub session: String,
    pub session_title: String,
    pub agent: String,
    pub turn: u32,
    pub added: usize,
    pub removed: usize,
    pub rejected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    Commit(CommitFields),
    AgentEdit(EditFields),
    /// A save kept in local history, by its id there.
    Save(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineEntry {
    pub kind: EntryKind,
    /// Unix milliseconds.
    pub at: i64,
}

impl TimelineEntry {
    pub fn commit(fields: CommitFields, at: i64) -> Self {
        Self {
            kind: EntryKind::Commit(fields),
            at,
        }
    }

    pub fn agent_edit(fields: EditFields, at: i64) -> Self {
        Self {
            kind: EntryKind::AgentEdit(fields),
            at,
        }
    }

    pub fn save(id: i64, at: i64) -> Self {
        Self {
            kind: EntryKind::Save(id),
            at,
        }
    }

    pub fn title(&self) -> String {
        match &self.kind {
            EntryKind::Commit(c) => c.summary.clone(),
            EntryKind::AgentEdit(e) => format!("Edited by {}", e.agent),
            EntryKind::Save(_) => "File Saved".into(),
        }
    }

    /// The muted text after the title; `folder` is the workspace folder
    /// holding the file.
    pub fn detail(&self, folder: &str) -> String {
        match &self.kind {
            EntryKind::Commit(c) => {
                let author = if c.you { "You" } else { c.author.as_str() };
                if folder.is_empty() {
                    author.to_owned()
                } else {
                    format!("{folder} · {author}")
                }
            }
            EntryKind::AgentEdit(e) => {
                let mut parts = vec![e.session_title.clone()];
                let counts: Vec<String> = [(e.added, '+'), (e.removed, '−')]
                    .into_iter()
                    .filter(|(n, _)| *n > 0)
                    .map(|(n, sign)| format!("{sign}{n}"))
                    .collect();
                if !counts.is_empty() {
                    parts.push(counts.join(" "));
                }
                if e.rejected {
                    parts.push("rejected".into());
                }
                parts.join(" · ")
            }
            EntryKind::Save(_) => "local history".into(),
        }
    }

    /// The full commit id, for Copy Commit ID.
    pub fn commit_id(&self) -> Option<&str> {
        match &self.kind {
            EntryKind::Commit(c) => Some(&c.id),
            _ => None,
        }
    }

    /// The session and turn of an agent edit, for Open Session.
    pub fn session(&self) -> Option<(&str, u32)> {
        match &self.kind {
            EntryKind::AgentEdit(e) => Some((&e.session, e.turn)),
            _ => None,
        }
    }

    /// How a diff title names this version.
    pub fn side_label(&self, now: i64) -> String {
        match &self.kind {
            EntryKind::Commit(c) => c.short_id.clone(),
            EntryKind::AgentEdit(e) => e.agent.clone(),
            EntryKind::Save(_) => format!("Saved {}", relative_time(self.at, now)),
        }
    }

    /// Equal times list commits, then agent edits, then saves.
    fn rank(&self) -> u8 {
        match self.kind {
            EntryKind::Commit(_) => 0,
            EntryKind::AgentEdit(_) => 1,
            EntryKind::Save(_) => 2,
        }
    }
}

/// "now", "5 mins", "1 hr", "3 days", "2 wks", "4 mos", "1 yr".
pub fn relative_time(at: i64, now: i64) -> String {
    let s = (now - at).max(0) / 1000;
    let (n, unit) = match s {
        0..60 => return "now".into(),
        60..3_600 => (s / 60, "min"),
        3_600..86_400 => (s / 3_600, "hr"),
        86_400..604_800 => (s / 86_400, "day"),
        604_800..2_592_000 => (s / 604_800, "wk"),
        2_592_000..31_536_000 => (s / 2_592_000, "mo"),
        _ => (s / 31_536_000, "yr"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// Which sources the view shows; saved with the workspace layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub git: bool,
    pub agent: bool,
    pub local: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            git: true,
            agent: true,
            local: true,
        }
    }
}

/// The history of one file as the view shows it.
#[derive(Debug, Clone)]
pub struct Timeline {
    file: Option<PathBuf>,
    pinned: bool,
    filter: Filter,
    commits: Vec<TimelineEntry>,
    commits_done: bool,
    edits: Vec<TimelineEntry>,
    saves: Vec<TimelineEntry>,
    limit: usize,
}

impl Default for Timeline {
    fn default() -> Self {
        Self::new(Filter::default())
    }
}

impl Timeline {
    pub fn new(filter: Filter) -> Self {
        Self {
            file: None,
            pinned: false,
            filter,
            commits: Vec::new(),
            commits_done: false,
            edits: Vec::new(),
            saves: Vec::new(),
            limit: PAGE,
        }
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn pinned(&self) -> bool {
        self.pinned
    }

    pub fn filter(&self) -> Filter {
        self.filter
    }

    /// Follows the active file; ignored while pinned. True when the file
    /// changed, so its history must be read.
    pub fn follow(&mut self, file: Option<&Path>) -> bool {
        if self.pinned || self.file.as_deref() == file {
            return false;
        }
        self.file = file.map(Path::to_path_buf);
        self.commits.clear();
        self.commits_done = false;
        self.edits.clear();
        self.saves.clear();
        self.limit = PAGE;
        true
    }

    /// Pins or unpins; unpinning follows `active` again. True when the file
    /// changed.
    pub fn set_pinned(&mut self, pinned: bool, active: Option<&Path>) -> bool {
        self.pinned = pinned;
        !pinned && self.follow(active)
    }

    pub fn set_filter(&mut self, filter: Filter) {
        self.filter = filter;
    }

    /// A page of commits, newest first; `done` when the log has no more.
    pub fn set_commits(&mut self, page: Vec<TimelineEntry>, done: bool, append: bool) {
        if !append {
            self.commits.clear();
        }
        self.commits.extend(page);
        self.commits_done = done;
    }

    pub fn commit_count(&self) -> usize {
        self.commits.len()
    }

    pub fn set_edits(&mut self, edits: Vec<TimelineEntry>) {
        self.edits = edits;
    }

    pub fn set_saves(&mut self, saves: Vec<TimelineEntry>) {
        self.saves = saves;
    }

    pub fn load_more(&mut self) {
        self.limit += PAGE;
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Every entry of the shown sources, newest first.
    fn merged(&self) -> Vec<&TimelineEntry> {
        let f = self.filter;
        let mut all: Vec<&TimelineEntry> = [
            (f.git, &self.commits),
            (f.agent, &self.edits),
            (f.local, &self.saves),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .flat_map(|(_, list)| list.iter())
        .collect();
        all.sort_by(|a, b| b.at.cmp(&a.at).then(a.rank().cmp(&b.rank())));
        all
    }

    /// The merged entries up to the oldest loaded commit while the log has
    /// more, so commits read later cannot land above shown entries.
    fn bounded(&self) -> Vec<&TimelineEntry> {
        let mut all = self.merged();
        if self.filter.git && !self.commits_done {
            match self.commits.last() {
                Some(oldest) => {
                    let end = all
                        .iter()
                        .position(|e| std::ptr::eq(*e, oldest))
                        .map_or(0, |i| i + 1);
                    all.truncate(end);
                }
                None => all.clear(),
            }
        }
        all
    }

    /// What the view lists.
    pub fn shown(&self) -> Vec<&TimelineEntry> {
        let mut all = self.bounded();
        all.truncate(self.limit);
        all
    }

    /// "Load more" is offered.
    pub fn has_more(&self) -> bool {
        (self.filter.git && !self.commits_done) || self.merged().len() > self.limit
    }

    /// The commit boundary, not the limit, cuts the list: read the next page.
    pub fn needs_commits(&self) -> bool {
        self.filter.git && !self.commits_done && self.bounded().len() < self.limit
    }

    /// Commits are still being read and nothing can be listed yet.
    pub fn loading(&self) -> bool {
        self.filter.git && !self.commits_done && self.commits.is_empty()
    }

    /// The entry a click compares with: the next older shown one.
    pub fn before(&self, index: usize) -> Option<&TimelineEntry> {
        self.shown().get(index + 1).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;

    fn commit(n: usize, at: i64) -> TimelineEntry {
        TimelineEntry::commit(
            CommitFields {
                id: format!("{n:040}"),
                short_id: format!("{n:07}"),
                summary: format!("commit {n}"),
                author: "Teammate".into(),
                you: false,
                path: "src/orders.rs".into(),
            },
            at,
        )
    }

    fn edit(turn: u32, at: i64) -> TimelineEntry {
        TimelineEntry::agent_edit(
            EditFields {
                session: "s1".into(),
                session_title: "Add refund endpoint".into(),
                agent: "Claude Code".into(),
                turn,
                added: 12,
                removed: 3,
                rejected: false,
            },
            at,
        )
    }

    fn titles(t: &Timeline) -> Vec<String> {
        t.shown().iter().map(|e| e.title()).collect()
    }

    fn following() -> Timeline {
        let mut t = Timeline::default();
        t.follow(Some(Path::new("/r/src/orders.rs")));
        t
    }

    #[test]
    fn titles_and_details() {
        let mut c = commit(1, 0);
        assert_eq!(c.title(), "commit 1");
        assert_eq!(c.detail("api"), "api · Teammate");
        if let EntryKind::Commit(f) = &mut c.kind {
            f.you = true;
        }
        assert_eq!(c.detail("api"), "api · You");
        assert_eq!(c.commit_id(), Some(format!("{:040}", 1).as_str()));
        assert_eq!(c.session(), None);
        assert_eq!(c.side_label(0), "0000001");

        let mut e = edit(3, 0);
        assert_eq!(e.title(), "Edited by Claude Code");
        assert_eq!(e.detail("api"), "Add refund endpoint · +12 −3");
        assert_eq!(e.session(), Some(("s1", 3)));
        assert_eq!(e.commit_id(), None);
        if let EntryKind::AgentEdit(f) = &mut e.kind {
            f.removed = 0;
        }
        assert_eq!(e.detail("api"), "Add refund endpoint · +12");
        if let EntryKind::AgentEdit(f) = &mut e.kind {
            f.added = 0;
            f.rejected = true;
        }
        assert_eq!(e.detail("api"), "Add refund endpoint · rejected");

        let s = TimelineEntry::save(7, 0);
        assert_eq!(s.title(), "File Saved");
        assert_eq!(s.detail("api"), "local history");
        assert_eq!(s.side_label(5 * MIN), "Saved 5 mins");
        assert_eq!((s.commit_id(), s.session()), (None, None));
    }

    #[test]
    fn relative_times() {
        let cases = [
            (0, "now"),
            (59_000, "now"),
            (MIN, "1 min"),
            (5 * MIN, "5 mins"),
            (60 * MIN, "1 hr"),
            (17 * 60 * MIN, "17 hrs"),
            (24 * 60 * MIN, "1 day"),
            (6 * 24 * 60 * MIN, "6 days"),
            (7 * 24 * 60 * MIN, "1 wk"),
            (21 * 24 * 60 * MIN, "3 wks"),
            (30 * 24 * 60 * MIN, "1 mo"),
            (60 * 24 * 60 * MIN, "2 mos"),
            (365 * 24 * 60 * MIN, "1 yr"),
            (3 * 365 * 24 * 60 * MIN, "3 yrs"),
        ];
        for (ago, text) in cases {
            assert_eq!(
                relative_time(1_000_000_000_000 - ago, 1_000_000_000_000),
                text
            );
        }
        assert_eq!(relative_time(10, 0), "now");
    }

    #[test]
    fn merges_newest_first_with_ties_ordered() {
        let mut t = following();
        t.set_commits(vec![commit(1, 10 * MIN), commit(2, 5 * MIN)], true, false);
        t.set_edits(vec![edit(1, 10 * MIN), edit(2, 7 * MIN)]);
        t.set_saves(vec![
            TimelineEntry::save(1, 10 * MIN),
            TimelineEntry::save(2, MIN),
        ]);
        assert_eq!(
            titles(&t),
            [
                "commit 1",
                "Edited by Claude Code",
                "File Saved",
                "Edited by Claude Code",
                "commit 2",
                "File Saved"
            ]
        );
        assert!(!t.has_more());
    }

    #[test]
    fn filter_hides_a_source_and_before_skips_it() {
        let mut t = following();
        t.set_commits(vec![commit(1, 10 * MIN), commit(2, 5 * MIN)], true, false);
        t.set_saves(vec![TimelineEntry::save(1, 7 * MIN)]);
        assert_eq!(
            t.before(0).map(TimelineEntry::title).as_deref(),
            Some("File Saved")
        );
        t.set_filter(Filter {
            local: false,
            ..Filter::default()
        });
        assert_eq!(titles(&t), ["commit 1", "commit 2"]);
        assert_eq!(
            t.before(0).map(TimelineEntry::title).as_deref(),
            Some("commit 2")
        );
        assert_eq!(t.before(1), None);
    }

    #[test]
    fn pages_by_fifty() {
        let mut t = following();
        let page = |from: usize| {
            (from..from + 50)
                .map(|n| commit(n, -(n as i64) * MIN))
                .collect()
        };
        t.set_commits(page(0), false, false);
        assert_eq!(t.shown().len(), 50);
        assert!(t.has_more());
        assert!(!t.needs_commits());
        t.load_more();
        assert!(t.needs_commits());
        assert_eq!(t.shown().len(), 50);
        t.set_commits(
            (50..60).map(|n| commit(n, -(n as i64) * MIN)).collect(),
            true,
            true,
        );
        assert_eq!(t.shown().len(), 60);
        assert!(!t.has_more() && !t.needs_commits());
    }

    #[test]
    fn nothing_older_than_the_last_loaded_commit_while_more_remain() {
        let mut t = following();
        assert!(t.loading());
        t.set_saves(vec![TimelineEntry::save(1, 0)]);
        assert!(t.shown().is_empty());
        t.set_commits(vec![commit(1, 10 * MIN)], false, false);
        assert_eq!(titles(&t), ["commit 1"]);
        assert!(t.needs_commits());
        t.set_commits(vec![], true, true);
        assert_eq!(titles(&t), ["commit 1", "File Saved"]);
        t.set_filter(Filter {
            git: false,
            ..Filter::default()
        });
        assert_eq!(titles(&t), ["File Saved"]);
    }

    #[test]
    fn saves_alone_pass_the_limit_with_load_more() {
        let mut t = following();
        t.set_commits(vec![], true, false);
        t.set_saves((0..60).map(|n| TimelineEntry::save(n, -n * MIN)).collect());
        assert_eq!(t.shown().len(), 50);
        assert!(t.has_more() && !t.needs_commits());
        t.load_more();
        assert_eq!(t.shown().len(), 60);
        assert!(!t.has_more());
    }

    #[test]
    fn follow_and_pin() {
        let (a, b) = (Path::new("/r/a.rs"), Path::new("/r/b.rs"));
        let mut t = Timeline::default();
        assert!(t.follow(Some(a)));
        assert!(!t.follow(Some(a)));
        t.set_commits(vec![commit(1, 0)], true, false);
        t.load_more();
        assert!(!t.set_pinned(true, Some(a)));
        assert!(!t.follow(Some(b)));
        assert!(!t.follow(None));
        assert_eq!(t.file(), Some(a));
        assert!(t.set_pinned(false, Some(b)));
        assert_eq!(t.file(), Some(b));
        assert_eq!((t.commit_count(), t.limit()), (0, PAGE));
        assert!(t.follow(None));
        assert_eq!(t.file(), None);
    }

    #[test]
    fn filter_reads_older_layouts_as_all_on() {
        let f: Filter = serde_json::from_str("{}").unwrap();
        assert_eq!(f, Filter::default());
        let f: Filter = serde_json::from_str(r#"{"git":false}"#).unwrap();
        assert!(!f.git && f.agent && f.local);
    }
}
