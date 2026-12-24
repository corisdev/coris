//! What became of the tests: their results, the runs, and the rows of the
//! Tests view (`077` research R8, R9).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use regex::Regex;

use super::read::{Kind, Sums, Told};
use super::{Added, Event, Failure, FolderTests, Item, ItemKind, Pick, Target, TargetKind};
use super::{BETWEEN, Package, TestCommand, TestId, Tool};

/// In the order in which a group shows them: the first that a test in it
/// has. So a tick on a group means that all of it was run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum State {
    Running,
    Failed,
    #[default]
    NotRun,
    Passed,
    Skipped,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Failed => "failed",
            Self::NotRun => "not run",
            Self::Passed => "passed",
            Self::Skipped => "skipped",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TestRunId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestResult {
    pub state: State,
    pub time: Option<Duration>,
    pub failure: Option<Failure>,
    /// The run, and which of its commands.
    pub run: (TestRunId, usize),
    /// When the run started.
    pub at: SystemTime,
    /// A file of its package changed since.
    pub out_of_date: bool,
    /// Where the test began then, or what it is in; 0 when nobody knows. Its
    /// failure moves with it.
    pub line: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEnd {
    Done,
    Stopped,
    /// No test ran.
    DidNotBuild,
    /// A target ended before its tests did.
    ProgramEnded,
    /// The tool counted other results than were read.
    Incomplete {
        reported: usize,
        read: usize,
    },
}

#[derive(Debug)]
pub struct TestRun {
    pub id: TestRunId,
    pub root: Arc<Path>,
    pub picks: Vec<Pick>,
    pub commands: Vec<TestCommand>,
    /// Which command runs.
    pub at: usize,
    pub counts: Counts,
    pub end: Option<RunEnd>,
    pub started: Instant,
    /// How long it took, once it is over.
    pub took: Option<Duration>,
    since: SystemTime,
    /// What the tests it touches had before.
    before: HashMap<TestId, Option<TestResult>>,
    told: Sums,
    read: Sums,
    differs: bool,
    /// The command that runs told of a test, or that it does not build.
    began: bool,
    not_built: bool,
    /// What ended first that is not "done".
    trouble: Option<RunEnd>,
}

/// The results of a window: kept while it is open, never saved (FR-013).
#[derive(Debug, Default)]
pub struct Results {
    results: HashMap<TestId, TestResult>,
    /// The last run of each folder or worktree.
    runs: Vec<TestRun>,
    next: u64,
    /// Patterns of names that are made while running.
    patterns: HashMap<String, Option<Regex>>,
}

/// The state of a test, or of all that is in a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub state: State,
    pub out_of_date: bool,
}

impl Look {
    const NONE: Self = Self {
        state: State::NotRun,
        out_of_date: false,
    };

    /// Both together: that of a group.
    pub fn and(self, other: Self) -> Self {
        match self.state.cmp(&other.state) {
            std::cmp::Ordering::Less => self,
            std::cmp::Ordering::Greater => other,
            std::cmp::Ordering::Equal => Self {
                state: self.state,
                out_of_date: self.out_of_date || other.out_of_date,
            },
        }
    }
}

const ENDED: &str = "Ended the test program";

impl Results {
    pub fn runs(&self) -> &[TestRun] {
        &self.runs
    }

    pub fn run(&self, id: TestRunId) -> Option<&TestRun> {
        self.runs.iter().find(|r| r.id == id)
    }

    /// The last run in a folder or worktree.
    pub fn run_of(&self, root: &Path) -> Option<&TestRun> {
        self.runs.iter().find(|r| *r.root == *root)
    }

    /// Whether tests of the folder or worktree run: no others may start.
    pub fn is_running(&self, root: &Path) -> bool {
        self.run_of(root).is_some_and(|r| r.end.is_none())
    }

    /// The result of a test, or what a target itself has: its time, or why
    /// it ended.
    pub fn of(&self, id: &TestId) -> Option<&TestResult> {
        self.results.get(id)
    }

    pub fn any_failed(&self) -> bool {
        self.results.values().any(|r| r.state == State::Failed)
    }

    /// Starts a run that `commands` were made for; they are run in order.
    pub fn begin(
        &mut self,
        root: &Path,
        picks: Vec<Pick>,
        commands: Vec<TestCommand>,
        since: SystemTime,
    ) -> TestRunId {
        self.next += 1;
        let id = TestRunId(self.next);
        let mut run = TestRun {
            id,
            root: root.into(),
            picks,
            commands: Vec::new(),
            at: 0,
            counts: Counts::default(),
            end: None,
            started: Instant::now(),
            took: None,
            since,
            before: HashMap::new(),
            told: Sums::default(),
            read: Sums::default(),
            differs: false,
            began: false,
            not_built: false,
            trouble: None,
        };
        for (at, command) in commands.iter().enumerate() {
            for test in &command.tests {
                run.set(&mut self.results, test, at, State::Running, None, None);
            }
        }
        run.commands = commands;
        self.runs.retain(|r| *r.root != *root);
        self.runs.push(run);
        id
    }

    pub fn apply(&mut self, id: TestRunId, folder: &mut FolderTests, event: Event) {
        let Some(run) = self.runs.iter_mut().find(|r| r.id == id && r.end.is_none()) else {
            return;
        };
        let results = &mut self.results;
        let at = run.at;
        match event.0 {
            Kind::Began(target) => run.begins(results, &target.target),
            Kind::Started(test) => {
                run.begins(results, &test.target);
                let test = folder.reported(&test, &mut self.patterns);
                if results.get(&test).is_none_or(|r| r.run.0 != id) {
                    run.set(results, &test, at, State::Running, None, None);
                }
            }
            Kind::Ended {
                test,
                state,
                time,
                failure,
            } => {
                run.begins(results, &test.target);
                // The tools tell of tests left out by name as skipped.
                let known = folder.resolve(&test, &mut self.patterns).0;
                let picked = run.picks.iter().any(|p| p.holds(&known));
                if state == State::Skipped && !picked {
                    return;
                }
                let test = folder.reported(&test, &mut self.patterns);
                run.set(results, &test, at, state, time, failure);
                if let Some(result) = results.get_mut(&test) {
                    result.line = folder.line_of(&test);
                }
                match state {
                    State::Passed => run.counts.passed += 1,
                    State::Failed => run.counts.failed += 1,
                    _ => run.counts.skipped += 1,
                }
            }
            Kind::Reason(test, failure) => {
                let test = folder.reported(&test, &mut self.patterns);
                if let Some(result) = results.get_mut(&test)
                    && result.run.0 == id
                    && result.state == State::Failed
                {
                    result.failure = Some(failure);
                }
            }
            Kind::Finished(target, time) => {
                folder.reported(&target, &mut self.patterns);
                // Another command may have ended it before.
                let ended = (results.get(&target.target))
                    .is_some_and(|r| r.run.0 == id && r.state == State::Failed);
                if !ended {
                    run.set(results, &target.target, at, State::Passed, Some(time), None);
                }
            }
            Kind::Sums { told, read } => {
                run.began = true;
                for (sum, one) in [(&mut run.told, told), (&mut run.read, read)] {
                    sum.passed += one.passed;
                    sum.failed += one.failed;
                    sum.skipped += one.skipped;
                }
                // Vitest and Jest each have their own idea of "skipped".
                run.differs |= match run.commands[at].tool {
                    Tool::Cargo => told != read,
                    _ => (told.passed, told.failed) != (read.passed, read.failed),
                };
            }
            Kind::DidNotBuild => {
                run.began = true;
                run.not_built = true;
            }
            Kind::ProgramEnded { target, test, left } => {
                run.trouble.get_or_insert(RunEnd::ProgramEnded);
                let failure = || {
                    Some(Failure {
                        message: ENDED.into(),
                        ..Failure::default()
                    })
                };
                let mut open = run.open(results, |id| id.is_in(&target.target));
                let blamed = match test {
                    Some(names) => {
                        let test = Told {
                            names,
                            ..target.clone()
                        };
                        Some(folder.reported(&test, &mut self.patterns))
                    }
                    None if left == 1 && open.len() == 1 => open.pop(),
                    None => None,
                };
                match blamed {
                    Some(test) => {
                        run.set(results, &test, at, State::Failed, None, failure());
                        run.counts.failed += 1;
                        open.retain(|id| *id != test);
                    }
                    None => {
                        folder.reported(&target, &mut self.patterns);
                        run.set(results, &target.target, at, State::Failed, None, failure());
                    }
                }
                run.put_back(results, open);
            }
            Kind::FileFailed(target, failure) => {
                run.begins(results, &target.target);
                folder.reported(&target, &mut self.patterns);
                let open = run.open(results, |id| id.is_in(&target.target));
                run.put_back(results, open);
                let failure = Some(failure);
                run.set(results, &target.target, at, State::Failed, None, failure);
            }
            Kind::Gap => run.differs = true,
        }
    }

    /// The command that ran has ended: `ok` as a program says it. Gives the
    /// next one to start, or `None` when the run is over.
    pub fn command_ended(
        &mut self,
        id: TestRunId,
        stopped: bool,
        ok: bool,
    ) -> Option<&TestCommand> {
        let run = (self.runs.iter_mut()).find(|r| r.id == id && r.end.is_none())?;
        if run.not_built || (!run.began && !ok) {
            run.trouble.get_or_insert(RunEnd::DidNotBuild);
        }
        if !stopped && run.at + 1 < run.commands.len() {
            // Those that were not built, or that the tool passed over.
            let own: HashSet<&TestId> = run.commands[run.at].tests.iter().collect();
            let open = run.open(&self.results, |id| own.contains(id));
            drop(own);
            run.put_back(&mut self.results, open);
            run.at += 1;
            run.began = false;
            run.not_built = false;
            return run.commands.get(run.at);
        }
        let open = run.open(&self.results, |_| true);
        run.put_back(&mut self.results, open);
        run.took = Some(run.started.elapsed());
        run.end = Some(if stopped {
            RunEnd::Stopped
        } else if let Some(trouble) = run.trouble.take() {
            trouble
        } else if run.differs {
            RunEnd::Incomplete {
                reported: run.told.all(),
                read: run.read.all(),
            }
        } else {
            RunEnd::Done
        });
        run.before = HashMap::new();
        None
    }

    /// Marks what is out of date: `changed` has files of the folder, with
    /// the time each was written, or none for one that is gone.
    pub fn files_changed(
        &mut self,
        folder: &FolderTests,
        changed: &[(PathBuf, Option<SystemTime>)],
    ) {
        // The last change of each package, by the directory its ids have.
        let mut last: HashMap<&Path, Option<SystemTime>> = HashMap::new();
        for (file, written) in changed {
            let dirs = (folder.packages.iter())
                .map(|p| p.dir.as_path())
                .filter(|dir| file.starts_with(dir));
            let Some(dir) = dirs.max_by_key(|dir| dir.components().count()) else {
                continue;
            };
            let dir = dir.strip_prefix(&folder.root).unwrap_or(dir);
            let entry = last.entry(dir).or_insert(*written);
            // None, a file that is gone, counts as later than all.
            *entry = entry.zip(*written).map(|(a, b)| a.max(b));
        }
        for (id, result) in &mut self.results {
            if *id.root == *folder.root
                && let Some(written) = last.get(&*id.package)
                && written.is_none_or(|written| written > result.at)
            {
                result.out_of_date = true;
            }
        }
    }

    /// Drops the results of what a new listing does not have.
    pub fn listed(&mut self, folder: &FolderTests) {
        let mut known = HashSet::new();
        folder.each_test(|id, _| {
            known.insert(id.clone());
        });
        self.results.retain(|id, result| {
            *id.root != *folder.root
                || result.state == State::Running
                || known.contains(id)
                || (id.path.is_empty() && folder.target(id).is_some())
        });
    }

    /// Forgets a folder or worktree that is not open any more.
    pub fn forget(&mut self, root: &Path) {
        self.results.retain(|id, _| *id.root != *root);
        self.runs.retain(|r| *r.root != *root);
    }

    /// What failed in a folder, in its order: tests, and targets that ended.
    pub fn failed(&self, folder: &FolderTests) -> Vec<TestId> {
        let failed = |id: &TestId| self.of(id).is_some_and(|r| r.state == State::Failed);
        let mut out = Vec::new();
        for package in &folder.packages {
            for target in &package.targets {
                let id = folder.target_id(package, &target.kind);
                if failed(&id) {
                    out.push(id);
                }
            }
        }
        folder.each_test(|id, _| {
            if failed(id) {
                out.push(id.clone());
            }
        });
        out
    }

    /// The state of an item, with all that is in it.
    pub fn look(&self, id: &TestId, item: &Item) -> Look {
        if item.children.is_empty() {
            return match self.of(id) {
                Some(result) => Look {
                    state: result.state,
                    out_of_date: result.out_of_date,
                },
                None if item.skipped => Look {
                    state: State::Skipped,
                    out_of_date: false,
                },
                None => Look::NONE,
            };
        }
        let looks = item.children.iter().map(|child| {
            let mut path = id.path.clone();
            path.push(child.name.clone());
            self.look(&id.with(path), child)
        });
        looks.reduce(Look::and).unwrap_or(Look::NONE)
    }
}

impl TestRun {
    /// Gives a test a result of this run, and keeps the one it had.
    fn set(
        &mut self,
        results: &mut HashMap<TestId, TestResult>,
        id: &TestId,
        command: usize,
        state: State,
        time: Option<Duration>,
        failure: Option<Failure>,
    ) {
        let result = TestResult {
            state,
            time,
            failure,
            run: (self.id, command),
            at: self.since,
            out_of_date: false,
            line: 0,
        };
        let old = results.insert(id.clone(), result);
        self.before.entry(id.clone()).or_insert(old);
    }

    /// Tests of a target run: what it had itself is of an older run.
    fn begins(&mut self, results: &mut HashMap<TestId, TestResult>, target: &TestId) {
        self.began = true;
        if results.get(target).is_some_and(|r| r.run.0 != self.id) {
            let old = results.remove(target);
            self.before.entry(target.clone()).or_insert(old);
        }
    }

    /// Its tests without a result.
    fn open(
        &self,
        results: &HashMap<TestId, TestResult>,
        of: impl Fn(&TestId) -> bool,
    ) -> Vec<TestId> {
        (self.before.keys())
            .filter(|id| of(id))
            .filter(|id| results.get(*id).is_some_and(|r| r.state == State::Running))
            .cloned()
            .collect()
    }

    fn put_back(&mut self, results: &mut HashMap<TestId, TestResult>, tests: Vec<TestId>) {
        for id in tests {
            match self.before.get(&id).cloned().flatten() {
                Some(old) => results.insert(id, old),
                None => results.remove(&id),
            };
        }
    }
}

impl FolderTests {
    /// The line of an item, or of the innermost around it that has one.
    fn line_of(&self, id: &TestId) -> u32 {
        let mut items = self
            .target(id)
            .map(|t| t.items.as_slice())
            .unwrap_or_default();
        let mut line = 0;
        for name in &id.path {
            let Some(item) = items.iter().find(|i| i.name == *name) else {
                break;
            };
            if item.line > 0 {
                line = item.line;
            }
            items = &item.children;
        }
        line
    }

    /// The id of what a run told of, and whether it is a case of the test
    /// that the rest of its path names.
    fn resolve(
        &self,
        told: &Told,
        patterns: &mut HashMap<String, Option<Regex>>,
    ) -> (TestId, bool) {
        let mut path: Vec<String> = Vec::new();
        let script = matches!(told.target.target, TargetKind::File(_));
        let target = self.target(&told.target);
        let mut items = target.map(|t| t.items.as_slice()).unwrap_or_default();
        // The first name that was made while running.
        let mut made = None;
        for (at, name) in told.names.iter().enumerate() {
            let last = at + 1 == told.names.len();
            let fits = |i: &&Item| i.is_test() == last;
            let mut found = (items.iter().find(|i| i.name == *name && fits(i)))
                .or_else(|| items.iter().find(|i| i.name == *name));
            if found.is_none_or(|i| i.pattern.is_some()) && script {
                let matching = items.iter().filter(fits).find(|item| {
                    item.pattern.as_ref().is_some_and(|text| {
                        let pattern = patterns
                            .entry(text.clone())
                            .or_insert_with(|| Regex::new(&format!("^(?:{text})$")).ok());
                        pattern.as_ref().is_some_and(|p| p.is_match(name))
                    })
                });
                if let Some(item) = matching {
                    made.get_or_insert(at);
                    found = Some(item);
                }
            }
            let Some(item) = found else {
                // Nobody found it.
                path.extend_from_slice(&told.names[at..]);
                return (told.target.with(path), false);
            };
            path.push(item.name.clone());
            if item.is_test() {
                let between = if script { BETWEEN } else { "::" };
                let from = if last { made } else { Some(at + 1) };
                let case = from.map(|from| told.names[from..].join(between));
                let is_case = case.is_some();
                path.extend(case);
                return (told.target.with(path), is_case);
            }
            items = &item.children;
        }
        (told.target.with(path), false)
    }

    /// The id of what a run told of, which is added when nobody found it.
    fn reported(&mut self, told: &Told, patterns: &mut HashMap<String, Option<Regex>>) -> TestId {
        let (id, case) = self.resolve(told, patterns);
        let known = match id.path.is_empty() {
            true => self.target(&id).is_some(),
            false => self.find(&id).is_some(),
        };
        if !known {
            self.add(Added {
                id: id.clone(),
                file: told.file.clone(),
                case,
            });
        }
        id
    }
}

/// Which rows the view shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub text: String,
    /// Only tests that failed, with what they are in.
    pub failed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Folder,
    Package,
    Target,
    Group,
    Test,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestRow {
    pub pick: Pick,
    pub kind: RowKind,
    pub depth: usize,
    pub label: String,
    /// The language or the tool, dimmed after the label.
    pub detail: &'static str,
    pub look: Look,
    pub time: Option<Duration>,
    /// Whether it has rows of its own, and whether they are hidden.
    pub expandable: bool,
    pub collapsed: bool,
    /// Vitest and Jest skip it whoever asks.
    pub skipped_in_code: bool,
    /// Where it is, unless only a run told of it.
    pub place: Option<(Arc<Path>, u32)>,
}

/// The rows of a folder, or worktree, and its tests: how many there are and
/// how many failed, whatever the filter hides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rows {
    pub rows: Vec<TestRow>,
    pub tests: usize,
    pub failed: usize,
}

/// The rows of the view for one folder, whose own row has `label`.
pub fn rows(
    folder: &FolderTests,
    label: &str,
    results: &Results,
    collapsed: &HashSet<Pick>,
    filter: &Filter,
) -> Rows {
    let mut making = Making {
        folder,
        results,
        collapsed,
        text: filter.text.trim().to_lowercase(),
        failed_only: filter.failed,
        out: Rows::default(),
    };
    let root: Arc<Path> = folder.root.as_path().into();
    let row = TestRow {
        pick: Pick::Folder(root),
        kind: RowKind::Folder,
        depth: 0,
        label: label.to_owned(),
        detail: folder.language.unwrap_or_default(),
        look: Look::NONE,
        time: None,
        expandable: true,
        collapsed: false,
        skipped_in_code: false,
        place: None,
    };
    let filtered = making.filters();
    making.group(row, false, false, |making, hidden, all| {
        let with_tests: Vec<&Package> = (folder.packages.iter())
            .filter(|p| p.targets.iter().any(|t| making.has_row(p, t)))
            .collect();
        let mut look = None;
        for package in &with_tests {
            // The files of a folder that is one npm package follow it.
            let own_row =
                package.tool == Tool::Cargo || package.dir != folder.root || with_tests.len() > 1;
            let found = making.package(package, own_row, hidden, all);
            look = merge(look, found);
        }
        look
    });
    if filtered && making.out.rows.len() == 1 {
        making.out.rows.clear();
    }
    making.out
}

fn merge(a: Option<Look>, b: Option<Look>) -> Option<Look> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.and(b)),
        (a, b) => a.or(b),
    }
}

struct Making<'a> {
    folder: &'a FolderTests,
    results: &'a Results,
    collapsed: &'a HashSet<Pick>,
    text: String,
    failed_only: bool,
    out: Rows,
}

impl Making<'_> {
    fn filters(&self) -> bool {
        self.failed_only || !self.text.is_empty()
    }

    fn matches(&self, label: &str) -> bool {
        !self.text.is_empty() && label.to_lowercase().contains(&self.text)
    }

    /// A row and those in it. `hidden`: in a row that is collapsed. `all`:
    /// the text of the filter matches what it is in.
    fn group(
        &mut self,
        mut row: TestRow,
        hidden: bool,
        all: bool,
        inside: impl FnOnce(&mut Self, bool, bool) -> Option<Look>,
    ) -> Option<Look> {
        let at = self.out.rows.len();
        // What a filter shows is not hidden again.
        row.collapsed = !self.filters() && self.collapsed.contains(&row.pick);
        let hide = hidden || row.collapsed;
        let all = all || (row.kind != RowKind::Folder && self.matches(&row.label));
        let own = match &row.pick {
            Pick::Item(id) if id.path.is_empty() => self.results.of(id),
            _ => None,
        };
        row.time = own.and_then(|r| r.time);
        let own = own.filter(|r| r.state == State::Failed).map(|r| Look {
            state: r.state,
            out_of_date: r.out_of_date,
        });
        let keep = own.is_some() && (all || self.text.is_empty());
        if !hidden {
            self.out.rows.push(row);
        }
        let look = merge(own, inside(self, hide, all));
        if !hidden {
            let empty = self.out.rows.len() == at + 1;
            if empty && self.filters() && !keep && at > 0 {
                self.out.rows.truncate(at);
            } else {
                self.out.rows[at].look = look.unwrap_or(Look::NONE);
            }
        }
        look
    }

    /// Whether a target has something to show.
    fn has_row(&self, package: &Package, target: &Target) -> bool {
        !target.items.is_empty() || {
            let own = self
                .results
                .of(&self.folder.target_id(package, &target.kind));
            own.is_some_and(|r| r.state == State::Failed)
        }
    }

    fn package(
        &mut self,
        package: &Package,
        own_row: bool,
        hidden: bool,
        all: bool,
    ) -> Option<Look> {
        let id = self.folder.target_id(package, &TargetKind::Lib);
        let depth = 1 + usize::from(own_row);
        let targets: Vec<&Target> = (package.targets.iter())
            .filter(|t| self.has_row(package, t))
            .collect();
        let inside = |making: &mut Self, hidden: bool, all: bool| {
            let mut look = None;
            for target in targets {
                look = merge(
                    look,
                    making.target(package, target, depth, own_row, hidden, all),
                );
            }
            look
        };
        if !own_row {
            return inside(self, hidden, all);
        }
        let row = TestRow {
            pick: Pick::Package(id.root, id.package, package.tool),
            kind: RowKind::Package,
            depth: 1,
            label: package.name.clone(),
            detail: package.tool.label(),
            look: Look::NONE,
            time: None,
            expandable: true,
            collapsed: false,
            skipped_in_code: false,
            place: None,
        };
        self.group(row, hidden, all, inside)
    }

    fn target(
        &mut self,
        package: &Package,
        target: &Target,
        depth: usize,
        in_package: bool,
        hidden: bool,
        all: bool,
    ) -> Option<Look> {
        let id = self.folder.target_id(package, &target.kind);
        let relative = target.file.strip_prefix(&package.dir);
        let file = relative.unwrap_or(&target.file).display().to_string();
        let row = TestRow {
            pick: Pick::Item(id.clone()),
            kind: RowKind::Target,
            depth,
            label: file,
            detail: match in_package {
                true => "",
                false => package.tool.label(),
            },
            look: Look::NONE,
            time: None,
            expandable: !target.items.is_empty(),
            collapsed: false,
            skipped_in_code: false,
            place: Some((target.file.clone(), 1)),
        };
        self.group(row, hidden, all, |making, hidden, all| {
            making.items(&id, &target.items, depth + 1, hidden, all)
        })
    }

    fn items(
        &mut self,
        id: &TestId,
        items: &[Item],
        depth: usize,
        hidden: bool,
        all: bool,
    ) -> Option<Look> {
        let mut look = None;
        for item in items {
            let mut path = id.path.clone();
            path.push(item.name.clone());
            let id = id.with(path);
            look = merge(look, self.item(id, item, depth, hidden, all));
        }
        look
    }

    fn item(
        &mut self,
        mut id: TestId,
        mut item: &Item,
        depth: usize,
        hidden: bool,
        all: bool,
    ) -> Option<Look> {
        let script = matches!(id.target, TargetKind::File(_));
        let from = id.path.len() - 1;
        // A module with nothing but a module is one row with it.
        while !script
            && !item.is_test()
            && let [only] = item.children.as_slice()
            && !only.is_test()
        {
            id.path.push(only.name.clone());
            item = only;
        }
        let mut names = &id.path[from..];
        if !script && !item.is_test() && names.len() > 1 && names[names.len() - 1] == "tests" {
            names = &names[..names.len() - 1];
        }
        let label = names.join("::");
        let place = (item.line > 0).then(|| (item.file.clone(), item.line));
        let row = TestRow {
            pick: Pick::Item(id.clone()),
            kind: match item.kind {
                ItemKind::Test => RowKind::Test,
                _ => RowKind::Group,
            },
            depth,
            label,
            detail: "",
            look: Look::NONE,
            time: None,
            expandable: !item.children.is_empty(),
            collapsed: false,
            skipped_in_code: script && item.skipped,
            place,
        };
        if !item.children.is_empty() {
            return self.group(row, hidden, all, |making, hidden, all| {
                making.items(&id, &item.children, depth + 1, hidden, all)
            });
        }
        let look = self.results.look(&id, item);
        self.out.tests += 1;
        let failed = look.state == State::Failed;
        self.out.failed += usize::from(failed);
        let shown = !hidden
            && (failed || !self.failed_only)
            && (self.text.is_empty() || all || self.matches(&row.label));
        if shown {
            let time = self.results.of(&id).and_then(|r| r.time);
            self.out.rows.push(TestRow { look, time, ..row });
        }
        Some(look)
    }
}

#[cfg(test)]
mod tests;
