//! Diagnostics in Coris's types, the store per file and server, shifting
//! through edits, and the PROBLEMS rows (research R2, R9; data-model.md
//! `Diagnostic`, "Problem row"). The store also keeps what the output of
//! tasks told (`076` R5), so one list feeds every view.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::ServerKey;
use crate::change::Raw;
use crate::document::Edit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// UTF-8 bytes of the document (or of the file on disk when not open).
    pub range: Range<usize>,
    /// 1-based line and column (characters) of the start, for lists.
    pub line: u32,
    pub column: u32,
    pub severity: Severity,
    pub message: String,
    pub source: Option<String>,
    pub code: Option<String>,
    /// `None` for a problem in a task's output.
    pub server: Option<ServerKey>,
    /// As the server sent it: asking for its fixes needs it back.
    pub raw: Raw,
}

/// A problem a task's output told, in lines and characters from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reported {
    pub path: PathBuf,
    pub line: u32,
    /// `None`: the whole line.
    pub column: Option<u32>,
    pub end: Option<(u32, u32)>,
    pub severity: Severity,
    pub message: String,
    pub code: Option<String>,
}

/// One run of a task and what it reported.
#[derive(Debug)]
struct Run {
    id: u64,
    /// Which task of `root`: its next run takes the place of this one.
    task: String,
    /// Shown as the source.
    name: String,
    /// The workspace folder it belongs to.
    folder: PathBuf,
    /// The folder or worktree it ran in, whose problems these are.
    root: PathBuf,
    items: BTreeMap<PathBuf, Vec<Item>>,
    more: bool,
}

/// A problem of a run. Its range is known only while the file is open.
#[derive(Debug)]
struct Item {
    shown: Diagnostic,
    whole_line: bool,
    end: Option<(u32, u32)>,
}

impl Item {
    fn new(from: &Reported, name: &str) -> Self {
        Self {
            whole_line: from.column.is_none(),
            end: from.end,
            shown: Diagnostic {
                range: 0..0,
                line: from.line,
                column: from.column.unwrap_or(1),
                severity: from.severity,
                message: from.message.clone(),
                source: Some(name.to_owned()),
                code: from.code.clone(),
                server: None,
                raw: Raw::default(),
            },
        }
    }

    /// Finds its range in the text of its file: to its end, else the word at
    /// its place.
    fn place(&mut self, text: &str) {
        let at = |line, column| offset_of(text, line, column);
        let start = at(self.shown.line, self.shown.column);
        let rest = text[start..].lines().next().unwrap_or("");
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let end = match self.end {
            Some((line, column)) => at(line, column).max(start),
            None if self.whole_line => start + rest.trim_end().len(),
            None => {
                let long = rest.find(|c| !word(c)).unwrap_or(rest.len());
                let one = rest.chars().next().map_or(0, char::len_utf8);
                start + long.max(one)
            }
        };
        let indent = if self.whole_line {
            rest.len() - rest.trim_start().len()
        } else {
            0
        };
        self.shown.range = (start + indent).min(end)..end;
    }

    /// The same as what a server says (`076` FR-004). Servers add notes
    /// under the first line of a message.
    fn is(&self, server: &Diagnostic) -> bool {
        let first = |d: &Diagnostic| d.message.lines().next().unwrap_or("").trim().to_owned();
        self.shown.line == server.line
            && self.shown.severity == server.severity
            && first(&self.shown) == first(server)
    }
}

/// Moves `ranges` through `edits` (each against the text before it): text
/// inserted before a range shifts it, an edit inside it grows or shrinks
/// it. A range whose text was deleted entirely becomes `None` (US2 s4).
pub fn shift_ranges(ranges: &mut [Option<Range<usize>>], edits: &[Edit]) {
    for edit in edits {
        let (start, end) = (edit.range.start, edit.range.end.max(edit.range.start));
        let inserted = edit.text.len();
        let delta = inserted as isize - (end - start) as isize;
        let moved = |x: usize| (x as isize + delta).max(0) as usize;
        for slot in ranges.iter_mut() {
            let Some(r) = slot.as_mut() else { continue };
            if end <= r.start {
                // Entirely before the range, or typed at its very start:
                // the new text is not the text it was about.
                r.start = moved(r.start);
                r.end = moved(r.end);
            } else if start >= r.end && !(start == r.end && r.start == r.end) {
                // Entirely after: nothing moves.
            } else if start <= r.start && end >= r.end && r.start < r.end && start < end {
                // The range's text is gone.
                *slot = None;
            } else {
                // Overlapping: keep what is left, covering the new text.
                r.start = r.start.min(start);
                r.end = if end >= r.end {
                    start + inserted
                } else {
                    moved(r.end)
                };
            }
        }
    }
}

/// Diagnostics of every file, per server, with a generation per file so a
/// view redraws only the files that changed.
#[derive(Debug, Default)]
pub struct Store {
    by_path: BTreeMap<PathBuf, BTreeMap<ServerKey, Vec<Diagnostic>>>,
    runs: Vec<Run>,
    generation: BTreeMap<PathBuf, u64>,
    next: u64,
}

impl Store {
    pub fn set(&mut self, path: &Path, server: &ServerKey, items: Vec<Diagnostic>) {
        let per = self.by_path.entry(path.to_path_buf()).or_default();
        if items.is_empty() {
            per.remove(server);
        } else {
            per.insert(server.clone(), items);
        }
        if per.is_empty() {
            self.by_path.remove(path);
        }
        self.bump(path);
    }

    /// Drops every diagnostic of `server` (it stopped or crashed).
    pub fn clear_server(&mut self, server: &ServerKey) {
        let paths: Vec<PathBuf> = self
            .by_path
            .iter()
            .filter(|(_, per)| per.contains_key(server))
            .map(|(p, _)| p.clone())
            .collect();
        for path in paths {
            self.set(&path, server, Vec::new());
        }
    }

    /// A run of `task` starts in `root`: what its last run there reported
    /// goes (`076` FR-005).
    pub fn begin_run(&mut self, id: u64, task: &str, name: &str, folder: &Path, root: &Path) {
        self.drop_runs(|r| r.task == task && r.root == root);
        self.runs.push(Run {
            id,
            task: task.to_owned(),
            name: name.to_owned(),
            folder: folder.to_path_buf(),
            root: root.to_path_buf(),
            items: BTreeMap::new(),
            more: false,
        });
    }

    /// Adds to what run `id` reported, or with `replace` takes the place of
    /// it. `text` is that of an open file. Nothing happens for a run that is
    /// no longer kept.
    pub fn report(
        &mut self,
        id: u64,
        found: &[Reported],
        replace: bool,
        text: impl Fn(&Path) -> Option<String>,
    ) {
        let Some(run) = self.runs.iter_mut().find(|r| r.id == id) else {
            return;
        };
        let mut changed: Vec<PathBuf> = Vec::new();
        if replace {
            changed.extend(std::mem::take(&mut run.items).into_keys());
            run.more = false;
        }
        let mut texts: BTreeMap<&Path, Option<String>> = BTreeMap::new();
        for from in found {
            let mut item = Item::new(from, &run.name);
            let text = texts.entry(&from.path).or_insert_with(|| text(&from.path));
            if let Some(text) = text {
                item.place(text);
            }
            run.items.entry(from.path.clone()).or_default().push(item);
        }
        changed.extend(texts.into_keys().map(Path::to_path_buf));
        for path in changed {
            self.bump(&path);
        }
    }

    /// Run `id` reported more than is kept.
    pub fn report_more(&mut self, id: u64) {
        if let Some(run) = self.runs.iter_mut().find(|r| r.id == id) {
            run.more = true;
        }
    }

    /// Whether a run in `root` reported more than is kept.
    pub fn has_more(&self, root: &Path) -> bool {
        self.runs.iter().any(|r| r.root == root && r.more)
    }

    /// The problems kept of run `id`.
    pub fn run_count(&self, id: u64) -> usize {
        let run = self.runs.iter().find(|r| r.id == id);
        run.map_or(0, |r| r.items.values().map(Vec::len).sum())
    }

    /// The errors kept of run `id`, each with its file.
    pub fn run_errors(&self, id: u64) -> Vec<(&Path, &Diagnostic)> {
        let run = self.runs.iter().find(|r| r.id == id);
        (run.into_iter().flat_map(|r| &r.items))
            .flat_map(|(path, items)| items.iter().map(|i| (path.as_path(), &i.shown)))
            .filter(|(_, d)| d.severity == Severity::Error)
            .collect()
    }

    /// The problems kept of all runs in `root`.
    pub fn task_count(&self, root: &Path) -> usize {
        let runs = self.runs.iter().filter(|r| r.root == root);
        runs.flat_map(|r| r.items.values()).map(Vec::len).sum()
    }

    /// Clears what the runs in `root` reported. A run that goes on may
    /// report again.
    pub fn clear_reported(&mut self, root: &Path) {
        let mut changed = Vec::new();
        for run in self.runs.iter_mut().filter(|r| r.root == root) {
            changed.extend(std::mem::take(&mut run.items).into_keys());
            run.more = false;
        }
        for path in changed {
            self.bump(&path);
        }
    }

    /// Forgets the runs of folders that left the workspace.
    pub fn keep_folders(&mut self, keep: impl Fn(&Path) -> bool) {
        self.drop_runs(|r| !keep(&r.folder));
    }

    fn drop_runs(&mut self, goes: impl Fn(&Run) -> bool) {
        let (gone, kept) = std::mem::take(&mut self.runs).into_iter().partition(goes);
        self.runs = kept;
        let gone: Vec<Run> = gone;
        for path in gone.into_iter().flat_map(|r| r.items.into_keys()) {
            self.bump(&path);
        }
    }

    /// Where the run was that reported a problem in `path`: a worktree's
    /// file, or one of a dependency, is in no workspace folder.
    pub fn root_of(&self, path: &Path) -> Option<&Path> {
        let of = |r: &&Run| path.starts_with(&r.root) || r.items.contains_key(path);
        // A worktree may lie inside its folder.
        let root = (self.runs.iter().filter(of)).max_by_key(|r| r.root.components().count());
        root.map(|r| r.root.as_path())
    }

    /// The reported problems of `path` that no server tells.
    fn reported<'a>(&'a self, path: &'a Path) -> impl Iterator<Item = &'a Diagnostic> {
        let servers = self.by_path.get(path);
        (self.runs.iter())
            .filter_map(|r| r.items.get(path))
            .flatten()
            .filter(move |item| {
                !servers.is_some_and(|per| per.values().flatten().any(|d| item.is(d)))
            })
            .map(|item| &item.shown)
    }

    /// `path` opened with `text`: its reported problems find their ranges.
    pub fn opened(&mut self, path: &Path, text: &str) {
        let mut any = false;
        for item in (self.runs.iter_mut())
            .filter_map(|r| r.items.get_mut(path))
            .flatten()
        {
            item.place(text);
            any = true;
        }
        if any {
            self.bump(path);
        }
    }

    fn edit_reported(&mut self, path: &Path, edits: &[Edit], text: &str) {
        for run in &mut self.runs {
            let Some(items) = run.items.get_mut(path) else {
                continue;
            };
            let mut ranges: Vec<_> = items.iter().map(|i| Some(i.shown.range.clone())).collect();
            shift_ranges(&mut ranges, edits);
            let mut ranges = ranges.into_iter();
            items.retain_mut(|item| {
                let Some(range) = ranges.next().flatten() else {
                    return false;
                };
                (item.shown.line, item.shown.column) = line_column(text, range.start);
                item.end = Some(line_column(text, range.end));
                item.shown.range = range;
                true
            });
            if items.is_empty() {
                run.items.remove(path);
            }
        }
    }

    /// Shifts `path`'s diagnostics through edits made to its open document.
    pub fn edit(&mut self, path: &Path, edits: &[Edit], text: &str) {
        let reported = self.runs.iter().any(|r| r.items.contains_key(path));
        if !reported && !self.by_path.contains_key(path) {
            return;
        }
        self.edit_reported(path, edits, text);
        for items in self
            .by_path
            .get_mut(path)
            .into_iter()
            .flat_map(|per| per.values_mut())
        {
            let mut ranges: Vec<_> = items.iter().map(|d| Some(d.range.clone())).collect();
            shift_ranges(&mut ranges, edits);
            let mut kept = Vec::with_capacity(items.len());
            for (mut d, r) in items.drain(..).zip(ranges) {
                if let Some(r) = r {
                    let (line, column) = line_column(text, r.start);
                    d.range = r;
                    d.line = line;
                    d.column = column;
                    kept.push(d);
                }
            }
            *items = kept;
        }
        self.bump(path);
    }

    fn bump(&mut self, path: &Path) {
        self.next += 1;
        self.generation.insert(path.to_path_buf(), self.next);
    }

    /// Changes each time `path`'s diagnostics change.
    pub fn generation(&self, path: &Path) -> u64 {
        self.generation.get(path).copied().unwrap_or(0)
    }

    /// Every diagnostic for `path`, of servers and tasks, most severe first, then by
    /// position.
    pub fn for_path(&self, path: &Path) -> Vec<Diagnostic> {
        let mut all: Vec<Diagnostic> = self
            .by_path
            .get(path)
            .map(|per| per.values().flatten().cloned().collect())
            .unwrap_or_default();
        all.extend(self.reported(path).cloned());
        all.sort_by(|a, b| {
            (a.range.start, a.severity, &a.message).cmp(&(b.range.start, b.severity, &b.message))
        });
        all
    }

    /// The reported problems of the runs in `root`, those of a server left
    /// out.
    fn reported_in<'a>(
        &'a self,
        root: &'a Path,
    ) -> impl Iterator<Item = (&'a PathBuf, &'a Diagnostic)> {
        (self.runs.iter())
            .filter(move |r| r.root == root)
            .flat_map(|r| &r.items)
            .flat_map(|(path, items)| items.iter().map(move |item| (path, item)))
            .filter(|(path, item)| {
                let per = self.by_path.get(*path);
                !per.is_some_and(|per| per.values().flatten().any(|d| item.is(d)))
            })
            .map(|(path, item)| (path, &item.shown))
    }

    /// The PROBLEMS rows of `folder`: errors first, then path, then
    /// position.
    pub fn rows(&self, folder: &Path) -> Vec<(PathBuf, Diagnostic)> {
        let mut rows: Vec<(PathBuf, Diagnostic)> = self
            .by_path
            .iter()
            .filter(|(p, _)| p.starts_with(folder))
            .flat_map(|(p, per)| per.values().flatten().map(|d| (p.clone(), d.clone())))
            .collect();
        let reported = self.reported_in(folder);
        rows.extend(reported.map(|(p, d)| (p.clone(), d.clone())));
        // A reported problem has no range until its file is open.
        rows.sort_by(|(pa, a), (pb, b)| {
            (a.severity, pa, a.line, a.column).cmp(&(b.severity, pb, b.line, b.column))
        });
        rows
    }

    /// Errors and warnings in `folder`.
    pub fn counts(&self, folder: &Path) -> (usize, usize) {
        let servers = (self.by_path.iter())
            .filter(|(p, _)| p.starts_with(folder))
            .flat_map(|(_, per)| per.values().flatten());
        let mut counts = (0, 0);
        for d in servers.chain(self.reported_in(folder).map(|(_, d)| d)) {
            match d.severity {
                Severity::Error => counts.0 += 1,
                Severity::Warning => counts.1 += 1,
                _ => {}
            }
        }
        counts
    }
}

/// The byte of a line and a character, both from 1; the nearest there is.
fn offset_of(text: &str, line: u32, column: u32) -> usize {
    let mut start = 0;
    for _ in 1..line {
        match text[start..].find('\n') {
            Some(at) => start += at + 1,
            None => return text.len(),
        }
    }
    let line = text[start..].split(['\r', '\n']).next().unwrap_or("");
    let mut chars = line.char_indices().skip(column.saturating_sub(1) as usize);
    start + chars.next().map_or(line.len(), |(at, _)| at)
}

fn line_column(text: &str, offset: usize) -> (u32, u32) {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &text[..offset];
    let line = before.matches('\n').count() as u32 + 1;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, before[start..].chars().count() as u32 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(range: Range<usize>, text: &str) -> Edit {
        Edit {
            range,
            text: text.into(),
        }
    }

    fn shifted(range: Range<usize>, edits: &[Edit]) -> Option<Range<usize>> {
        let mut ranges = [Some(range)];
        shift_ranges(&mut ranges, edits);
        ranges[0].clone()
    }

    #[test]
    fn insertions_before_move_the_range() {
        assert_eq!(shifted(10..14, &[edit(2..2, "abc")]), Some(13..17));
        assert_eq!(shifted(10..14, &[edit(2..5, "")]), Some(7..11));
    }

    #[test]
    fn edits_after_change_nothing() {
        assert_eq!(shifted(10..14, &[edit(20..22, "x")]), Some(10..14));
        assert_eq!(shifted(10..14, &[edit(14..14, "x")]), Some(10..14));
    }

    #[test]
    fn edits_inside_grow_or_shrink_the_range() {
        assert_eq!(shifted(10..14, &[edit(12..12, "xx")]), Some(10..16));
        assert_eq!(shifted(10..14, &[edit(11..13, "")]), Some(10..12));
        // Typing at the very start of the range moves it.
        assert_eq!(shifted(10..14, &[edit(10..10, "x")]), Some(11..15));
    }

    #[test]
    fn deleting_the_text_drops_the_range() {
        assert_eq!(shifted(10..14, &[edit(8..16, "")]), None);
        assert_eq!(shifted(10..14, &[edit(10..14, "")]), None);
    }

    #[test]
    fn overlapping_edits_keep_what_is_left() {
        assert_eq!(shifted(10..14, &[edit(8..12, "y")]), Some(8..11));
        assert_eq!(shifted(10..14, &[edit(12..20, "z")]), Some(10..13));
    }

    fn diag(server: &str, severity: Severity, start: usize) -> Diagnostic {
        Diagnostic {
            range: start..start + 1,
            line: 1,
            column: start as u32 + 1,
            severity,
            message: format!("m{start}"),
            source: None,
            code: None,
            server: Some(ServerKey {
                project_root: "/api".into(),
                server: server.into(),
            }),
            raw: Raw(serde_json::Value::Null),
        }
    }

    #[test]
    fn the_store_merges_servers_sorts_rows_and_counts() {
        let mut store = Store::default();
        let ra = diag("ra", Severity::Warning, 5).server.unwrap();
        let taplo = diag("taplo", Severity::Error, 0).server.unwrap();
        store.set(
            Path::new("/api/b.rs"),
            &ra,
            vec![diag("ra", Severity::Warning, 5)],
        );
        store.set(
            Path::new("/api/a.rs"),
            &ra,
            vec![
                diag("ra", Severity::Warning, 3),
                diag("ra", Severity::Error, 9),
            ],
        );
        store.set(
            Path::new("/api/a.rs"),
            &taplo,
            vec![diag("taplo", Severity::Error, 0)],
        );
        store.set(
            Path::new("/web/c.rs"),
            &ra,
            vec![diag("ra", Severity::Error, 0)],
        );
        assert_eq!(store.counts(Path::new("/api")), (2, 2));
        let rows: Vec<_> = store
            .rows(Path::new("/api"))
            .iter()
            .map(|(p, d)| {
                (
                    p.file_name().unwrap().to_str().unwrap().to_owned(),
                    d.range.start,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("a.rs".into(), 0),
                ("a.rs".into(), 9),
                ("a.rs".into(), 3),
                ("b.rs".into(), 5)
            ]
        );
        assert_eq!(store.for_path(Path::new("/api/a.rs")).len(), 3);
        let before = store.generation(Path::new("/api/a.rs"));
        store.clear_server(&taplo);
        assert!(store.generation(Path::new("/api/a.rs")) > before);
        assert_eq!(store.counts(Path::new("/api")), (1, 2));
        assert_eq!(store.generation(Path::new("/nothing")), 0);
    }

    #[test]
    fn editing_shifts_and_updates_line_and_column() {
        let mut store = Store::default();
        let ra = diag("ra", Severity::Error, 0).server.unwrap();
        let mut d = diag("ra", Severity::Error, 4);
        d.range = 4..6;
        store.set(Path::new("/api/a.rs"), &ra, vec![d]);
        store.edit(Path::new("/api/a.rs"), &[edit(0..0, "x\n")], "x\nabc de\n");
        let d = &store.for_path(Path::new("/api/a.rs"))[0];
        assert_eq!(d.range, 6..8);
        assert_eq!((d.line, d.column), (2, 5));
        store.edit(Path::new("/api/a.rs"), &[edit(5..9, "")], "x\nabc\n");
        assert!(store.for_path(Path::new("/api/a.rs")).is_empty());
    }

    fn reported(path: &str, line: u32, column: Option<u32>, message: &str) -> Reported {
        Reported {
            path: path.into(),
            line,
            column,
            end: None,
            severity: Severity::Error,
            message: message.into(),
            code: None,
        }
    }

    const API: &str = "/api";

    fn begin(store: &mut Store, id: u64, task: &str) {
        store.begin_run(id, task, task, Path::new(API), Path::new(API));
    }

    fn messages(store: &Store) -> Vec<String> {
        let rows = store.rows(Path::new(API));
        rows.into_iter().map(|(_, d)| d.message).collect()
    }

    #[test]
    fn a_tasks_problems_stand_beside_the_servers_and_a_double_is_the_servers() {
        let mut store = Store::default();
        let mut told = diag("ra", Severity::Error, 0);
        told.message = "bad\nwith a note".into();
        let ra = told.server.clone().unwrap();
        begin(&mut store, 1, "build");
        let found = [
            reported("/api/a.rs", 1, Some(4), "bad"),
            reported("/api/b.rs", 2, None, "worse"),
        ];
        store.report(1, &found, false, |_| None);
        assert_eq!(store.counts(Path::new(API)), (2, 0));
        let first = &store.rows(Path::new(API))[0].1;
        assert_eq!(
            (first.source.as_deref(), first.server.as_ref()),
            (Some("build"), None)
        );

        let before = store.generation(Path::new("/api/a.rs"));
        store.set(Path::new("/api/a.rs"), &ra, vec![told]);
        assert!(store.generation(Path::new("/api/a.rs")) > before);
        assert_eq!(messages(&store), ["bad\nwith a note", "worse"]);
        assert_eq!(store.for_path(Path::new("/api/a.rs")).len(), 1);
        assert_eq!(store.counts(Path::new(API)), (2, 0));
        // The server stops: the task's is still there.
        store.clear_server(&ra);
        assert_eq!(messages(&store), ["bad", "worse"]);
    }

    #[test]
    fn a_run_goes_with_the_next_one_of_its_task_or_when_cleared() {
        let mut store = Store::default();
        let one = |message| [reported("/api/a.rs", 1, None, message)];
        begin(&mut store, 1, "build");
        begin(&mut store, 2, "lint");
        store.report(1, &one("b1"), false, |_| None);
        store.report(2, &one("l1"), false, |_| None);
        // The same task in a worktree is another list.
        store.begin_run(3, "build", "build", Path::new(API), Path::new("/tree"));
        store.report(3, &[reported("/tree/a.rs", 1, None, "t1")], false, |_| None);
        assert_eq!(messages(&store), ["b1", "l1"]);
        assert_eq!(
            store.root_of(Path::new("/tree/a.rs")),
            Some(Path::new("/tree"))
        );

        begin(&mut store, 4, "build");
        assert_eq!(messages(&store), ["l1"]);
        // The old run still writes: nobody listens.
        store.report(1, &one("late"), false, |_| None);
        assert_eq!((store.run_count(1), store.run_count(2)), (0, 1));
        let errors = store.run_errors(2);
        assert_eq!(errors[0].0, Path::new("/api/a.rs"));
        assert_eq!((errors.len(), &*errors[0].1.message), (1, "l1"));

        // A round of a watcher takes the place of what was there.
        store.report(4, &one("b2"), false, |_| None);
        store.report_more(4);
        assert!(store.has_more(Path::new(API)));
        store.report(4, &one("b3"), true, |_| None);
        assert_eq!(messages(&store), ["l1", "b3"]);
        assert!(!store.has_more(Path::new(API)));

        assert_eq!(store.task_count(Path::new(API)), 2);
        store.clear_reported(Path::new(API));
        assert_eq!((messages(&store).len(), store.run_count(3)), (0, 1));
        store.report(4, &one("again"), false, |_| None);
        assert_eq!(messages(&store), ["again"]);
        store.keep_folders(|f| f != Path::new(API));
        assert_eq!((store.run_count(3), store.run_count(4)), (0, 0));
    }

    #[test]
    fn a_reported_problem_finds_its_range_and_follows_edits() {
        let path = Path::new("/api/a.rs");
        let text = "fn é() {\n    foo_bar(1);\n    x\n}\n";
        let mut store = Store::default();
        begin(&mut store, 1, "build");
        let mut span = reported("/api/a.rs", 2, Some(5), "span");
        span.end = Some((2, 15));
        let found = [
            reported("/api/a.rs", 1, Some(4), "letter"),
            reported("/api/a.rs", 2, Some(5), "word"),
            span,
            reported("/api/a.rs", 3, None, "line"),
            reported("/api/a.rs", 90, Some(3), "past the end"),
        ];
        store.report(1, &found, false, |_| None);
        store.opened(path, text);
        let texts = |store: &Store, text: &str| -> Vec<String> {
            let all = store.for_path(path);
            all.iter()
                .map(|d| text[d.range.clone()].to_owned())
                .collect()
        };
        assert_eq!(texts(&store, text), ["é", "foo_bar(1)", "foo_bar", "x", ""]);

        let edited = format!("// new\n{text}");
        store.edit(path, &[edit(0..0, "// new\n")], &edited);
        assert_eq!(
            texts(&store, &edited),
            ["é", "foo_bar(1)", "foo_bar", "x", ""]
        );
        assert_eq!(store.for_path(path)[2].line, 3);
        // Its line goes, and so does it.
        let at = edited.find("    foo_bar").unwrap();
        let line = at..at + "    foo_bar(1);\n".len();
        let mut without = edited.clone();
        without.replace_range(line.clone(), "");
        store.edit(path, &[edit(line, "")], &without);
        assert_eq!(store.for_path(path).len(), 3);
        // Closed and opened again, it is where it was.
        store.opened(path, &without);
        assert_eq!(texts(&store, &without), ["é", "x", ""]);
    }
}
