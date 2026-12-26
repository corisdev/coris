//! The shell's side of the tests (`specs/077-test-explorer`): when the
//! folders are listed, running what was chosen in the terminals of `033`,
//! and what the user is told. The rules are in `coris_project::testing`;
//! `tests_panel.rs` and `test_marks.rs` draw it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use coris_agent::{FailedTest, SessionId, task_failure_message, test_failures_message};
use coris_project::problems::Matcher;
use coris_project::tasks::{NewRun, RunId, RunState, TaskKey};
use coris_project::testing::{
    CannotRun, Event, FolderTests, Pick, Reader, Results, TestId, TestRun, TestRunId, Tool,
    commands, list_tests, write_reporters,
};
use coris_terminal::TerminalId;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, ClipboardItem, Context, Div, InteractiveElement as _, Stateful, Task, Window};

use crate::tasking::RunIn;
use crate::tasks_panel::folder_name;
use crate::terminals::TaskTerminal;
use crate::toast::{self, Toast};
use crate::{CenterTab, RightTab, Shell, dialog};

gpui_kit::actions!(
    tests,
    [
        RunAllTests,
        RunFailedTests,
        RunLastTests,
        RunTestAtCursor,
        RunTestsInFile
    ]
);

/// Files rest this long before they are read again, and at most
/// [`AT_MOST`] after the first of them changed.
const REST: Duration = Duration::from_millis(300);
const AT_MOST: Duration = Duration::from_secs(1);
/// How long the last output may take after the program ended: a program it
/// left behind may hold the terminal.
const LAST_OUTPUT: Duration = Duration::from_secs(2);
/// How often Run All Tests looks whether all folders are read.
const LISTING_CHECK: Duration = Duration::from_millis(50);
/// The files on disk are tested, not what is in the editor.
pub(crate) const UNSAVED: &str = "without unsaved changes";

/// What the tests need in one window.
pub(crate) struct Tests {
    /// Every folder and worktree of the workspace, in the order of the Tasks
    /// view.
    pub(crate) roots: Vec<PathBuf>,
    /// Those that were listed.
    folders: HashMap<PathBuf, Arc<FolderTests>>,
    pub(crate) results: Results,
    /// The Tests view was opened: all are listed.
    all: bool,
    wanted: HashSet<PathBuf>,
    listing: HashMap<PathBuf, Listing>,
    /// Changes in these are not told of.
    pub(crate) not_watched: HashSet<PathBuf>,
    running: Vec<Running>,
    launched: Vec<Launched>,
    /// The last run and those that went on when it began: the view counts
    /// these.
    shown: Vec<TestRunId>,
    /// For Run Last Test Again.
    last: Vec<Pick>,
    /// Where the reporters of Vitest and Jest are written.
    pub(crate) reporters: PathBuf,
    /// Counts what changes the rows of the view.
    pub(crate) version: u64,
    pub(crate) view: crate::tests_panel::View,
    pub(crate) marks: crate::test_marks::Marks,
}

/// A folder that is about to be read, or is being read.
struct Listing {
    first: Instant,
    reading: bool,
    /// Something changed since the reading began.
    again: bool,
    cancel: Arc<AtomicBool>,
    _task: Task<()>,
}

impl Drop for Listing {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// A run of tests that goes on.
struct Running {
    id: TestRunId,
    root: PathBuf,
    /// A row for each command.
    runs: Vec<RunId>,
    at: usize,
    /// The user pressed Stop: what still comes is not looked at.
    stopping: bool,
    /// What the end of the output told, once all of it was read.
    over: Option<Vec<Event>>,
    /// Whether the program that ended says that all went well.
    exited: Option<bool>,
}

/// What became of [`Shell::begin_tests`].
pub(crate) struct Begun {
    /// Or why it did not start, when `cannot` does not say it.
    pub(crate) run: Result<TestRunId, Option<String>>,
    /// Why some of the tests, or all, are not run.
    pub(crate) cannot: Option<CannotRun>,
    pub(crate) unsaved: bool,
}

impl Default for Begun {
    fn default() -> Self {
        Self {
            run: Err(None),
            cannot: None,
            unsaved: false,
        }
    }
}

/// What a row of the run list ran, and its terminal, for Show Output.
struct Launched {
    of: (TestRunId, usize),
    run: RunId,
    terminal: u64,
    picks: Vec<Pick>,
}

impl Tests {
    pub(crate) fn new(reporters: PathBuf, cx: &mut App) -> Self {
        Self {
            roots: Vec::new(),
            folders: HashMap::new(),
            results: Results::default(),
            all: false,
            wanted: HashSet::new(),
            listing: HashMap::new(),
            not_watched: HashSet::new(),
            running: Vec::new(),
            launched: Vec::new(),
            shown: Vec::new(),
            last: Vec::new(),
            reporters,
            version: 0,
            view: crate::tests_panel::View::new(cx),
            marks: Default::default(),
        }
    }

    pub(crate) fn folder(&self, root: &Path) -> Option<&Arc<FolderTests>> {
        self.folders.get(root)
    }

    /// The folder or worktree a file is in: the innermost.
    pub(crate) fn root_of(&self, file: &Path) -> Option<&PathBuf> {
        (self.roots.iter())
            .filter(|root| file.starts_with(root))
            .max_by_key(|root| root.components().count())
    }

    /// Whether some folder is read for the first time.
    pub(crate) fn is_listing(&self, root: &Path) -> bool {
        self.listing.contains_key(root) && !self.folders.contains_key(root)
    }

    /// Whether a row of the run list is a run of tests.
    pub(crate) fn is_test_run(&self, run: RunId) -> bool {
        self.launched.iter().any(|l| l.run == run)
    }

    /// The row in the run list of a command, while there is one.
    pub(crate) fn run_of(&self, of: (TestRunId, usize)) -> Option<RunId> {
        self.launched.iter().find(|l| l.of == of).map(|l| l.run)
    }

    /// The runs that the view counts, the last one at the end.
    pub(crate) fn shown(&self) -> impl Iterator<Item = &TestRun> {
        self.shown.iter().filter_map(|id| self.results.run(*id))
    }

    /// What failed in `picks`, which are of one folder.
    pub(crate) fn failed_in(&self, picks: &[Pick]) -> Vec<TestId> {
        let Some(folder) = picks.first().and_then(|p| self.folder(p.root())) else {
            return Vec::new();
        };
        let mut failed = self.results.failed(folder);
        failed.retain(|id| picks.iter().any(|pick| pick.holds(id)));
        failed
    }

    /// What failed in the runs that the view counts, by folder.
    pub(crate) fn failed_of_shown(&self) -> Vec<(PathBuf, Vec<TestId>)> {
        let failed = self.shown().filter_map(|run| {
            let mut failed = self.results.failed(self.folder(&run.root)?);
            failed.retain(|id| self.results.of(id).is_some_and(|r| r.run.0 == run.id));
            (!failed.is_empty()).then(|| (run.root.to_path_buf(), failed))
        });
        failed.collect()
    }

    /// Where a click on a test goes: to the line that failed, or to it.
    pub(crate) fn place_of(&self, id: &TestId) -> Option<(Arc<Path>, u32)> {
        let failed = self.results.of(id).and_then(|r| r.failure.as_ref());
        if let Some(place) = failed.and_then(|f| f.place.as_ref()) {
            return Some((place.file.clone(), place.line));
        }
        let folder = self.folder(&id.root)?;
        // A case that only a run told of stands at its test.
        let mut outer = id.clone();
        while !outer.path.is_empty() {
            if let Some(item) = folder.find(&outer).filter(|item| item.line > 0) {
                return Some((item.file.clone(), item.line));
            }
            outer.path.pop();
        }
        folder.target(id).map(|target| (target.file.clone(), 1))
    }

    /// The view counts run `id` from now on.
    fn show_run(&mut self, id: TestRunId) {
        let results = &self.results;
        (self.shown).retain(|id| results.run(*id).is_some_and(|run| run.end.is_none()));
        self.shown.push(id);
    }
}

/// A folder as it was read, off the UI thread.
pub(crate) struct ReadTests {
    pub(crate) folder: FolderTests,
    changed: Vec<(PathBuf, Option<SystemTime>)>,
    dirs: Vec<PathBuf>,
}

pub(crate) fn read_tests(
    root: &Path,
    before: Option<&FolderTests>,
    stop: &AtomicBool,
) -> ReadTests {
    let folder = list_tests(root, before, stop);
    let changed = before.map(|before| folder.changed_since(before));
    ReadTests {
        changed: changed.unwrap_or_default(),
        dirs: folder.dirs(),
        folder,
    }
}

/// Whether tests are looked for in a file.
fn may_hold_tests(file: &Path) -> bool {
    let kind = file.extension().and_then(|e| e.to_str());
    matches!(
        kind,
        Some("rs" | "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts")
    )
}

impl Shell {
    /// The commands of the tests, each only while it can act.
    pub(crate) fn test_handlers(&self, el: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        el.when(!self.tests.roots.is_empty(), |el| {
            el.on_action(
                cx.listener(|this, _: &RunAllTests, window, cx| this.run_all_tests(window, cx)),
            )
        })
        .when(!self.workspace.projects.is_empty(), |el| {
            el.on_action(cx.listener(
                |this, _: &crate::after_turn::RunTestsAfterEachTurn, window, cx| {
                    this.open_after_turn_commands(window, cx)
                },
            ))
        })
        .when(self.tests.results.any_failed(), |el| {
            el.on_action(
                cx.listener(|this, _: &RunFailedTests, window, cx| {
                    this.run_failed_tests(window, cx)
                }),
            )
        })
        .when(self.ran_tests(), |el| {
            el.on_action(
                cx.listener(|this, _: &RunLastTests, window, cx| this.run_last_tests(window, cx)),
            )
        })
        .when(self.file_has_tests(), |el| {
            el.on_action(cx.listener(|this, _: &RunTestAtCursor, window, cx| {
                this.run_test_at_cursor(window, cx)
            }))
            .on_action(cx.listener(|this, _: &RunTestsInFile, window, cx| {
                this.run_tests_in_file(window, cx)
            }))
        })
    }

    /// Whether Run Last Test Again has something to run.
    pub(crate) fn ran_tests(&self) -> bool {
        !self.tests.last.is_empty()
    }

    /// The folders and worktrees of the workspace are `places`.
    pub(crate) fn sync_tests(&mut self, places: Vec<PathBuf>, cx: &mut Context<Self>) {
        let gone: Vec<PathBuf> = (self.tests.wanted.iter())
            .filter(|root| !places.contains(root))
            .cloned()
            .collect();
        for root in gone {
            self.tests.wanted.remove(&root);
            self.tests.listing.remove(&root);
            self.tests.folders.remove(&root);
            self.tests.not_watched.remove(&root);
            self.tests.results.forget(&root);
            self.tests.last.retain(|pick| **pick.root() != *root);
            if let Some(watcher) = &self.watcher {
                watcher.borrow_mut().unwatch_tree(&root);
            }
        }
        self.tests.roots = places;
        self.tests.version += 1;
        if self.tests.all {
            self.want_all_tests(cx);
        }
        self.tests_docs_changed(cx);
    }

    /// The Tests view was opened.
    pub(crate) fn want_all_tests(&mut self, cx: &mut Context<Self>) {
        self.tests.all = true;
        for root in self.tests.roots.clone() {
            self.want_tests(root, cx);
        }
    }

    pub(crate) fn want_tests(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.tests.wanted.insert(root.clone()) {
            self.list_tests_soon(root, Duration::ZERO, cx);
        }
    }

    /// The open files changed: the folder of one that may hold tests is
    /// listed, for the marks beside its lines.
    pub(crate) fn tests_docs_changed(&mut self, cx: &mut Context<Self>) {
        let docs = self.editors.read(cx).docs();
        let roots: HashSet<PathBuf> = (docs.iter())
            .filter(|doc| may_hold_tests(&doc.path))
            .filter_map(|doc| self.tests.root_of(&doc.path).cloned())
            .collect();
        for root in roots {
            self.want_tests(root, cx);
        }
        self.test_marks_prune(cx);
    }

    /// Refresh: every folder is read again.
    pub(crate) fn refresh_tests(&mut self, cx: &mut Context<Self>) {
        self.sync_tasks(cx);
        for root in self.tests.wanted.clone() {
            self.list_tests_soon(root, Duration::ZERO, cx);
        }
    }

    /// Something in `dir` changed on disk (FR-004).
    pub(crate) fn tests_dir_changed(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let root = (self.tests.root_of(dir)).filter(|root| self.tests.wanted.contains(*root));
        if let Some(root) = root.cloned() {
            self.list_tests_soon(root, REST, cx);
        }
    }

    fn list_tests_soon(&mut self, root: PathBuf, rest: Duration, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let first = match self.tests.listing.get_mut(&root) {
            Some(job) if job.reading => {
                job.again = true;
                return;
            }
            Some(job) => job.first,
            None => now,
        };
        let rest = rest.min((first + AT_MOST).saturating_duration_since(now));
        let cancel = Arc::new(AtomicBool::new(false));
        let (place, stop) = (root.clone(), cancel.clone());
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(rest).await;
            let before = this.update(cx, |this, _| {
                if let Some(job) = this.tests.listing.get_mut(&place) {
                    job.reading = true;
                }
                this.tests.folders.get(&place).cloned()
            });
            let Ok(before) = before else { return };
            let read = async move { read_tests(&place, before.as_deref(), &stop) };
            let read = cx.background_executor().spawn(read).await;
            this.update(cx, |this, cx| this.tests_listed(read, cx)).ok();
        });
        let job = Listing {
            first,
            reading: false,
            again: false,
            cancel,
            _task: task,
        };
        self.tests.listing.insert(root, job);
    }

    pub(crate) fn tests_listed(&mut self, read: ReadTests, cx: &mut Context<Self>) {
        let ReadTests {
            mut folder,
            changed,
            dirs,
        } = read;
        let root = folder.root.clone();
        let again = self.tests.listing.remove(&root).is_some_and(|j| j.again);
        if let Some(before) = self.tests.folders.get(&root) {
            folder.keep_found(before);
        }
        self.tests.results.files_changed(&folder, &changed);
        self.tests.results.listed(&folder);
        self.tests.folders.insert(root.clone(), Arc::new(folder));
        self.tests.version += 1;
        if let Some(watcher) = &self.watcher {
            match watcher.borrow_mut().watch_tree(&root, &dirs) {
                Ok(()) => self.tests.not_watched.remove(&root),
                Err(_) => self.tests.not_watched.insert(root.clone()),
            };
        }
        if again {
            self.list_tests_soon(root, REST, cx);
        }
        self.refresh_test_marks(None, Duration::ZERO, cx);
        cx.notify();
    }

    /// Runs `picks`, each folder or worktree by itself, once the folder it
    /// belongs to is trusted.
    pub(crate) fn run_tests(
        &mut self,
        picks: Vec<Pick>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if picks.is_empty() {
            return;
        }
        // A worktree goes by the trust of its folder, which is asked once.
        let mut owners: Vec<(PathBuf, Vec<Vec<Pick>>)> = Vec::new();
        for pick in &picks {
            let owner = self.task_owner(pick.root());
            let at = owners.iter().position(|(o, _)| *o == owner);
            let at = at.unwrap_or_else(|| {
                owners.push((owner, Vec::new()));
                owners.len() - 1
            });
            let roots = &mut owners[at].1;
            match roots.iter_mut().find(|of| of[0].root() == pick.root()) {
                Some(of) => of.push(pick.clone()),
                None => roots.push(vec![pick.clone()]),
            }
        }
        self.tests.last = picks;
        for (owner, roots) in owners {
            self.when_trusted(
                &owner,
                dialog::trust_task,
                Rc::new(move |this, window, cx| {
                    for picks in &roots {
                        this.start_tests(picks.clone(), window, cx);
                    }
                }),
                window,
                cx,
            );
        }
    }

    /// Run All Tests: those of every folder and worktree, once they are read.
    pub(crate) fn run_all_tests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_right(RightTab::Tests, cx);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let ready = this.update_in(cx, |this, window, cx| {
                    let tests = &this.tests;
                    if tests.roots.iter().any(|root| tests.is_listing(root)) {
                        return false;
                    }
                    let folders = tests.roots.iter().filter_map(|root| tests.folder(root));
                    let picks: Vec<Pick> = folders
                        .filter(|folder| !folder.is_empty())
                        .map(|folder| Pick::Folder(folder.root.as_path().into()))
                        .collect();
                    if picks.is_empty() {
                        toast::show(Toast::note("No tests found"), window, cx);
                    }
                    this.run_tests(picks, window, cx);
                    true
                });
                if !matches!(ready, Ok(false)) {
                    break;
                }
                cx.background_executor().timer(LISTING_CHECK).await;
            }
        })
        .detach();
    }

    /// Run Failed Tests, in every folder and worktree.
    pub(crate) fn run_failed_tests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tests = &self.tests;
        let folders = tests.roots.iter().filter_map(|root| tests.folder(root));
        let failed = folders.flat_map(|folder| tests.results.failed(folder));
        let picks: Vec<Pick> = failed.map(Pick::Item).collect();
        if picks.is_empty() {
            toast::show(Toast::note("No failed tests"), window, cx);
        }
        self.run_tests(picks, window, cx);
    }

    fn start_tests(&mut self, picks: Vec<Pick>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = picks.first().map(|pick| pick.root().to_path_buf()) else {
            return;
        };
        if self.tests.results.is_running(&root) {
            toast::show(Toast::note("Tests are already running"), window, cx);
            return;
        }
        let begun = self.begin_tests(&root, picks, false, window, cx);
        if let Some(why) = begun.cannot {
            self.tell_tests_cannot_run(&root, why, window, cx);
        }
        if let Err(Some(error)) = begun.run {
            let toast = Toast::error("Could not run the tests").detail(error);
            toast::show(toast, window, cx);
        }
    }

    /// Starts `picks`, all in `root`, where no other tests run. What is to be
    /// told is the caller's. `by_itself`: after a turn (`082`), so nothing is
    /// brought to the front.
    pub(crate) fn begin_tests(
        &mut self,
        root: &Path,
        picks: Vec<Pick>,
        by_itself: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Begun {
        let root = root.to_path_buf();
        let Some(folder) = self.tests.folders.get(&root).cloned() else {
            return Begun::default();
        };
        let (commands, cannot) = commands(&folder, &picks, &self.tests.reporters);
        let mut begun = Begun {
            cannot,
            ..Begun::default()
        };
        if commands.is_empty() {
            return begun;
        }
        if commands.iter().any(|c| c.tool != Tool::Cargo)
            && let Err(error) = write_reporters(&self.tests.reporters)
        {
            begun.run = Err(Some(error.to_string()));
            return begun;
        }

        let editors = self.editors.read(cx);
        let unsaved = (editors.modified_ids().into_iter())
            .filter_map(|id| editors.doc(id))
            .any(|doc| doc.path.starts_with(&root));
        let place = folder_name(self, &root);
        let runs = (commands.iter())
            .map(|command| {
                let run = self.tasks.runs.start(NewRun {
                    task: TaskKey {
                        folder: root.clone(),
                        file: PathBuf::new(),
                        name: "test".into(),
                    },
                    is_test: true,
                    name: "test".into(),
                    command: command.shown.clone(),
                    place: place.clone(),
                    dir: command.dir.clone(),
                    root: root.clone(),
                    terminal: None,
                    send_to: None,
                });
                let note = match (by_itself, unsaved) {
                    (false, false) => None,
                    (false, true) => Some(UNSAVED.to_owned()),
                    (true, false) => Some("after a turn".to_owned()),
                    (true, true) => Some(format!("after a turn, {UNSAVED}")),
                };
                if let Some(note) = note {
                    self.tasks.runs.noted(run, &note);
                }
                run
            })
            .collect();
        let id = (self.tests.results).begin(&root, picks, commands, SystemTime::now());
        self.tests.show_run(id);
        self.tests.version += 1;
        self.tests.running.push(Running {
            id,
            root,
            runs,
            at: 0,
            stopping: false,
            over: None,
            exited: None,
        });
        self.start_test_command(id, !by_itself, window, cx);
        cx.notify();
        begun.run = Ok(id);
        begun.unsaved = unsaved;
        begun
    }

    /// Why tests of `root` are not run, and what more there is to say.
    pub(crate) fn why_tests_cannot_run(&self, root: &Path, why: &CannotRun) -> (String, String) {
        match why {
            CannotRun::NotInstalled { tool, dir } => {
                let place = match dir.strip_prefix(root) {
                    Ok(inside) if !inside.as_os_str().is_empty() => inside.display().to_string(),
                    _ => folder_name(self, root),
                };
                (
                    format!("{} is not installed in {place}", tool.label()),
                    "Nothing was downloaded".into(),
                )
            }
            CannotRun::TooOld {
                tool,
                version,
                needed,
            } => {
                let tool = tool.label();
                (
                    format!("{tool} {version} is too old"),
                    format!("Running tests here needs {tool} {needed} or newer"),
                )
            }
            CannotRun::SkippedInCode => (
                "The test is skipped in the code".into(),
                "Nothing ran".into(),
            ),
        }
    }

    fn tell_tests_cannot_run(
        &mut self,
        root: &Path,
        why: CannotRun,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (text, detail) = self.why_tests_cannot_run(root, &why);
        let toast = match why {
            CannotRun::NotInstalled { dir, .. } => {
                let toast = Toast::warning(text).detail(detail);
                match self.install_task(root, &dir) {
                    Some(key) => {
                        let shell = cx.entity().downgrade();
                        toast.action(
                            "Run install",
                            Rc::new(move |window, cx| {
                                shell
                                    .update(cx, |this, cx| {
                                        this.run_task(&key, RunIn::NewTerminal, window, cx)
                                    })
                                    .ok();
                            }),
                        )
                    }
                    None => toast,
                }
            }
            CannotRun::TooOld { .. } => Toast::warning(text).detail(detail),
            CannotRun::SkippedInCode => Toast::note(text).detail(detail),
        };
        toast::show(toast, window, cx);
    }

    /// The install task of `033` for a package: its own, or that of a
    /// directory above it.
    pub(crate) fn install_task(&self, root: &Path, dir: &Path) -> Option<TaskKey> {
        let folder = self.tasks.folders.iter().find(|f| f.root == root)?;
        let source = (folder.sources.iter())
            .filter(|s| s.file.file_name().is_some_and(|n| n == "package.json"))
            .filter(|s| dir.starts_with(&s.dir))
            .max_by_key(|s| s.dir.components().count())?;
        let task = source.tasks.iter().rfind(|t| t.name == "install")?;
        Some(TaskKey::of(root, source, task))
    }

    /// Opens the terminal of the command that is next. `shown`: the user
    /// pressed Run just now.
    fn start_test_command(
        &mut self,
        id: TestRunId,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(running) = self.tests.running.iter().find(|r| r.id == id) else {
            return;
        };
        let (root, at) = (running.root.clone(), running.at);
        let (run, first) = (running.runs[at], running.runs[0]);
        let asked = self.tests.results.run(id);
        let picks = asked.map(|r| r.picks.clone()).unwrap_or_default();
        let command = asked.and_then(|r| r.commands.get(at).cloned());
        let (Some(command), Some(folder)) = (command, self.tests.folders.get(&root).cloned())
        else {
            return;
        };
        // Cargo names files from its workspace.
        let base = (folder.packages.iter())
            .find(|p| p.tool == Tool::Cargo && command.tool == p.tool && p.run_dir == command.dir)
            .map(|p| p.base.clone());
        let matchers = base
            .and_then(|base| Matcher::read(&"$rustc".into(), &base, &command.dir).ok())
            .unwrap_or_default();
        let owner = self.task_owner(&root);
        if at == 0
            && let Some(task) = self.tasks.runs.get(run).map(|run| run.task.clone())
        {
            self.begin_problems((run, &task), (&owner, &root), cx);
        }
        let tap = self.read_output_of(
            (run, first),
            (matchers, &root, &command.dir),
            Some(Reader::new(&folder, &command)),
            window,
            cx,
        );
        let read = tap.is_some();
        let terminal = TaskTerminal {
            command: command.script,
            dir: command.dir,
            env: command.env,
            tap,
            behind: !shown,
        };
        let pane = self.open_task_terminal(terminal, &owner, window, cx);
        let Some(running) = self.tests.running.iter_mut().find(|r| r.id == id) else {
            return;
        };
        let Some(pane) = pane else {
            let why = "its terminal could not start";
            self.tasks.runs.not_run(run, Some(why));
            running.stopping = true;
            running.over = Some(Vec::new());
            running.exited = Some(false);
            return self.follow_tests(id, window, cx);
        };
        if !read {
            running.over = Some(Vec::new());
        }
        let terminal = pane.read(cx).terminal.id().0;
        self.tasks.runs.started(run, Some(terminal));
        let runs = &self.tasks.runs;
        (self.tests.launched).retain(|l| runs.get(l.run).is_some());
        self.tests.launched.push(Launched {
            of: (id, at),
            run,
            terminal,
            picks,
        });
        cx.observe_in(&pane, window, move |this, pane, window, cx| {
            this.task_pane_changed(run, &pane, window, cx)
        })
        .detach();
        self.start_task_tick(cx);
    }

    fn running_tests(&mut self, run: RunId) -> Option<&mut Running> {
        (self.tests.running.iter_mut()).find(|r| r.runs.get(r.at) == Some(&run))
    }

    /// The output of `run` told `events`; `over` when all of it was read.
    pub(crate) fn tests_read(
        &mut self,
        run: RunId,
        events: Vec<Event>,
        over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(running) = self.running_tests(run) else {
            return;
        };
        let id = running.id;
        if over {
            running.over = Some(events);
            return self.follow_tests(id, window, cx);
        }
        if running.stopping {
            return;
        }
        self.apply_test_events(id, events);
        cx.notify();
    }

    fn apply_test_events(&mut self, id: TestRunId, events: Vec<Event>) {
        let tests = &mut self.tests;
        let Some(running) = tests.running.iter().find(|r| r.id == id) else {
            return;
        };
        let Some(folder) = tests.folders.get_mut(&running.root) else {
            return;
        };
        let folder = Arc::make_mut(folder);
        for event in events {
            tests.results.apply(id, folder, event);
        }
        tests.version += 1;
    }

    /// The program of `run` ended.
    pub(crate) fn tests_exited(
        &mut self,
        run: RunId,
        state: RunState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(running) = self.running_tests(run) else {
            return;
        };
        running.exited = Some(matches!(state, RunState::Passed { .. }));
        running.stopping |= matches!(state, RunState::Stopped { .. });
        let id = running.id;
        if running.over.is_none() {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(LAST_OUTPUT).await;
                this.update_in(cx, |this, window, cx| {
                    if let Some(running) = this.running_tests(run) {
                        running.over.get_or_insert_default();
                        this.follow_tests(id, window, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        self.follow_tests(id, window, cx);
    }

    /// Goes on with the next command once all is known of this one.
    fn follow_tests(&mut self, id: TestRunId, window: &mut Window, cx: &mut Context<Self>) {
        let running = self.tests.running.iter_mut().find(|r| r.id == id);
        let Some(running) = running.filter(|r| r.over.is_some() && r.exited.is_some()) else {
            return;
        };
        let events = running.over.take().unwrap_or_default();
        let ok = running.exited.take().unwrap_or_default();
        let stopped = running.stopping;
        if !stopped {
            self.apply_test_events(id, events);
        }
        let next = self.tests.results.command_ended(id, stopped, ok).is_some();
        self.tests.version += 1;
        if next {
            if let Some(running) = self.tests.running.iter_mut().find(|r| r.id == id) {
                running.at += 1;
            }
            self.start_test_command(id, false, window, cx);
        } else if let Some(at) = self.tests.running.iter().position(|r| r.id == id) {
            for run in self.tests.running.remove(at).runs {
                self.tasks.runs.not_run(run, None);
            }
            self.after_turn_look(cx);
        }
        cx.notify();
    }

    /// Stop on a run of tests, or its terminal was closed: no other command
    /// starts, and tests without a result go back to what they were.
    pub(crate) fn tests_stopping(&mut self, run: RunId) {
        if let Some(running) = self.running_tests(run) {
            running.stopping = true;
        }
    }

    /// The terminal of `run` was closed while it ran.
    pub(crate) fn tests_terminal_closed(&mut self, run: RunId, cx: &mut Context<Self>) {
        let Some(running) = self.running_tests(run) else {
            return;
        };
        let id = running.id;
        self.tests.running.retain_mut(|r| {
            if r.id == id {
                for run in &r.runs {
                    self.tasks.runs.not_run(*run, None);
                }
            }
            r.id != id
        });
        self.tests.results.command_ended(id, true, false);
        self.tests.version += 1;
        self.after_turn_look(cx);
        cx.notify();
    }

    /// Stops what runs in a folder or worktree.
    pub(crate) fn stop_tests(&mut self, root: &Path, cx: &mut Context<Self>) {
        let running = self.tests.running.iter_mut().find(|r| r.root == *root);
        if let Some(running) = running {
            running.stopping = true;
            let run = running.runs[running.at];
            self.stop_run(run, cx);
        }
    }

    /// Runs again what a row of the run list ran.
    pub(crate) fn run_tests_of(&mut self, run: RunId, window: &mut Window, cx: &mut Context<Self>) {
        let launched = self.tests.launched.iter().find(|l| l.run == run);
        if let Some(picks) = launched.map(|l| l.picks.clone()) {
            self.run_tests(picks, window, cx);
        }
    }

    pub(crate) fn run_last_tests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_tests(self.tests.last.clone(), window, cx);
    }

    /// The terminal that holds the output of a test or target, while it is
    /// open.
    pub(crate) fn test_terminal(&self, id: &TestId) -> Option<TerminalId> {
        let result = self.tests.results.of(id)?;
        self.command_terminal(result.run)
    }

    pub(crate) fn command_terminal(&self, of: (TestRunId, usize)) -> Option<TerminalId> {
        let launched = self.tests.launched.iter().find(|l| l.of == of)?;
        let open = |tab: &&crate::terminals::TerminalTab| tab.id.0 == launched.terminal;
        self.terminals.tabs.iter().find(open).map(|tab| tab.id)
    }

    /// The terminal of a run: of the command that failed, or of the last.
    pub(crate) fn test_run_terminal(&self, id: TestRunId) -> Option<TerminalId> {
        let failed = self.failed_command(id).and_then(|run| {
            let launched = self.tests.launched.iter().find(|l| l.run == run)?;
            self.command_terminal(launched.of)
        });
        let of_run = self.tests.launched.iter().rfind(|l| l.of.0 == id);
        failed.or_else(|| self.command_terminal(of_run?.of))
    }

    /// The first command of a run that failed, as a run of `033`.
    fn failed_command(&self, id: TestRunId) -> Option<RunId> {
        let failed = |run: &RunId| {
            let run = self.tasks.runs.get(*run);
            run.is_some_and(|run| matches!(run.state, RunState::Failed { .. }))
        };
        let mut of_run = self.tests.launched.iter().filter(|l| l.of.0 == id);
        of_run.find(|l| failed(&l.run)).map(|l| l.run)
    }

    pub(crate) fn show_test_terminal(
        &mut self,
        terminal: TerminalId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_center(CenterTab::Terminal, cx);
        self.select_terminal(terminal, window, cx);
    }

    /// Opens the file of a test: at the line that failed, or at the test.
    pub(crate) fn go_to_test(&mut self, id: &TestId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((file, line)) = self.tests.place_of(id) {
            self.open_problem(file.to_path_buf(), line, 1, window, cx);
        }
    }

    /// The commands that run `picks`, a line each.
    fn test_commands(&self, picks: &[Pick]) -> String {
        let folder = picks.first().and_then(|p| self.tests.folder(p.root()));
        let Some(folder) = folder else {
            return String::new();
        };
        let (commands, _) = commands(folder, picks, &self.tests.reporters);
        let shown: Vec<String> = commands.into_iter().map(|c| c.shown).collect();
        shown.join("\n")
    }

    pub(crate) fn copy_test_command(&mut self, picks: &[Pick], cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.test_commands(picks)));
    }

    /// The session that failures of a folder or worktree go to (`033`
    /// FR-011), or why there is none.
    pub(crate) fn send_target(&self, root: &Path, cx: &App) -> Result<SessionId, String> {
        match self.task_target(root, cx) {
            Some((session, _)) => Ok(session),
            None => Err(format!("No session for {}", folder_name(self, root))),
        }
    }

    /// "Send to agent" on failed tests of one folder: their reasons, and the
    /// command that runs them, go into the session's message box (R11).
    pub(crate) fn send_tests_to_agent(
        &mut self,
        root: &Path,
        ids: Vec<TestId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Ok(session) = self.send_target(root, cx) {
            self.send_tests_to(&session, root, ids, window, cx);
        }
    }

    /// The same to a session that is known.
    pub(crate) fn send_tests_to(
        &mut self,
        session: &SessionId,
        root: &Path,
        ids: Vec<TestId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let relative = |file: &Path| {
            let file = file.strip_prefix(root).unwrap_or(file);
            file.display().to_string()
        };
        let failed: Vec<FailedTest> = (ids.iter())
            .map(|id| {
                let place = self.tests.place_of(id);
                let place = place.map(|(file, line)| format!("{}:{line}", relative(&file)));
                let result = self.tests.results.of(id);
                let failure = result.and_then(|r| r.failure.as_ref());
                let target = || self.tests.folder(root)?.target(id);
                FailedTest {
                    // A target that ended has the name of its file.
                    name: match id.path.is_empty() {
                        true => target().map_or(String::new(), |t| relative(&t.file)),
                        false => id.name(),
                    },
                    place,
                    message: failure.map(|f| f.reason()).unwrap_or_default(),
                }
            })
            .collect();
        let picks: Vec<Pick> = ids.into_iter().map(Pick::Item).collect();
        let command = self.test_commands(&picks);
        let message = test_failures_message(&folder_name(self, root), &failed, &command);
        self.add_to_composer(session, message, window, cx);
    }

    /// The errors that kept a run from being built, each with its place.
    pub(crate) fn build_errors(&self, id: TestRunId, cx: &App) -> Vec<String> {
        let Some(run) = self.tests.run_of((id, 0)) else {
            return Vec::new();
        };
        let root = self.tests.results.run(id).map(|run| run.root.clone());
        let registry = &self.lsp.read(cx).registry;
        (registry.run_errors(run.0).into_iter())
            .map(|(file, error)| {
                let inside = root.as_ref().and_then(|root| file.strip_prefix(root).ok());
                let file = inside.unwrap_or(file).display();
                let (line, column) = (error.line, error.column);
                format!("{file}:{line}:{column}: {}", error.message)
            })
            .collect()
    }

    /// "Send to agent" on "Did not build": the errors, or without any the end
    /// of the output.
    pub(crate) fn send_build_to_agent(
        &mut self,
        id: TestRunId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.tests.results.run(id).map(|run| run.root.clone());
        if let Some(Ok(session)) = root.map(|root| self.send_target(&root, cx)) {
            self.send_build_to(&session, id, window, cx);
        }
    }

    /// The same to a session that is known.
    pub(crate) fn send_build_to(
        &mut self,
        session: &SessionId,
        id: TestRunId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = self.failed_command(id) else {
            return;
        };
        let errors = self.build_errors(id, cx);
        if errors.is_empty() {
            return self.send_run_to(session, run, window, cx);
        }
        let Some(of) = self.tasks.runs.get(run) else {
            return;
        };
        let RunState::Failed { code, .. } = of.state else {
            return;
        };
        let message = task_failure_message(&of.command, code, &of.place, &errors);
        self.add_to_composer(session, message, window, cx);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::rc::Rc;

    use coris_agent::testing::{Script, Step};
    use coris_agent::{SessionId, SessionWorkdir};
    use coris_project::FsEvent;
    use coris_project::testing::{Pick, RunEnd, State, TargetKind, TestId};
    use coris_terminal::Terminal;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use super::{RunAllTests, RunFailedTests, RunLastTests};
    use crate::agent_sessions::window_tests as agent;
    use crate::edit_commands::tests::{act, can, open, run, type_in};
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::task_problems::tests::{listed, show_list};
    use crate::tasks_panel::tests::{states, trust, wait_ended, wait_until};
    use crate::tests::deliver;

    /// A package with a test at line 4 of its library, and those of a module
    /// in a file of its own.
    pub(crate) fn api(proj: &Path) {
        write(proj, "Cargo.toml", "[package]\nname = \"api\"\n");
        write(
            proj,
            "src/lib.rs",
            "pub mod orders;\n\n#[test]\nfn lives() {}\n",
        );
        write(
            proj,
            "src/orders.rs",
            "pub fn refund() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    \
             fn refunds_in_full() {\n        assert_eq!(1, 1);\n    }\n\n    #[test]\n    \
             fn rejects_too_much() {\n        let status = 400;\n        \
             assert_eq!(status, 422);\n    }\n\n    #[test]\n    #[ignore]\n    \
             fn refunds_twice() {}\n}\n",
        );
        write(
            proj,
            "tests/more.rs",
            "#[test]\nfn extra() {}\n#[test]\nfn lives() {}\n",
        );
        write(proj, "notes.txt", "no tests\n");
    }

    pub(crate) const PASSES: &str = "orders::tests::refunds_in_full";
    pub(crate) const FAILS: &str = "orders::tests::rejects_too_much";
    pub(crate) const IGNORED: &str = "orders::tests::refunds_twice";

    /// What the test program of `file` prints; [`FAILS`] fails where its
    /// file has the assertion.
    pub(crate) fn program(file: &str, tests: &[(&str, &str)]) -> String {
        let count = |end: &str| tests.iter().filter(|(_, e)| *e == end).count();
        let name = file
            .strip_prefix("tests/")
            .map_or("api", |f| f.trim_end_matches(".rs"));
        let mut out = format!(
            "     Running {file} (target/debug/deps/{name}-0a1b2c3d4e5f6071)\n\nrunning {} tests\n",
            tests.len()
        );
        for (name, end) in tests {
            out += &format!("test {name} ... {end}\n");
        }
        let failed: Vec<_> = tests.iter().filter(|(_, end)| *end == "FAILED").collect();
        if !failed.is_empty() {
            out += "\nfailures:\n";
            for (name, _) in &failed {
                out += &format!(
                    "\n---- {name} stdout ----\n\nthread '{name}' (7) panicked at \
                     src/orders.rs:13:9:\nassertion `left == right` failed\n  left: 400\n \
                     right: 422\n"
                );
            }
            out += "\n\nfailures:\n";
            for (name, _) in &failed {
                out += &format!("    {name}\n");
            }
        }
        out + &format!(
            "\ntest result: {}. {} passed; {} failed; {} ignored; 0 measured; 0 filtered out; \
             finished in 0.03s\n\n",
            if failed.is_empty() { "ok" } else { "FAILED" },
            count("ok"),
            failed.len(),
            count("ignored"),
        )
    }

    /// The three tests of `src/orders.rs`, as a run of them ends.
    pub(crate) fn orders() -> String {
        program(
            "unittests src/lib.rs",
            &[(PASSES, "ok"), (IGNORED, "ignored"), (FAILS, "FAILED")],
        )
    }

    /// The next `cargo` prints `out` and does `more`; `$*` has its arguments.
    pub(crate) fn cargo(o: &Opened, out: &str, more: &str) {
        let bin = o.dir.path().join("bin");
        write(&bin, "out", out);
        // Logged after `cat`: a shell that is interrupted while a command ends
        // by itself goes on, and a test stops it once the line is there.
        let script = format!("#!/bin/sh\ncat \"$0/../out\"\necho \"$*\" >> \"$0.log\"\n{more}\n")
            .replace("\"$0/../out\"", &format!("'{}'", bin.join("out").display()));
        program_file(&bin.join("cargo"), &script);
    }

    fn program_file(path: &Path, script: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        write(path.parent().unwrap(), "new", script);
        let new = path.with_file_name("new");
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::rename(new, path).unwrap();
    }

    /// The arguments of each `cargo` that ran.
    pub(crate) fn asked(o: &Opened) -> Vec<String> {
        let log = std::fs::read_to_string(o.dir.path().join("bin/cargo.log"));
        let log = log.unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }

    /// Runs commands with `/bin/sh`, which finds the `cargo` of [`cargo`].
    pub(crate) fn use_cargo(cx: &mut TestAppContext, o: &Opened) {
        let bin = o.dir.path().join("bin").display().to_string();
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.terminals.factory = Rc::new(move |mut command, size, palette, notify| {
                    let script = command.args.last().cloned().unwrap_or_default();
                    command.program = Some("/bin/sh".into());
                    let script = format!("PATH='{bin}':\"$PATH\"; {script}");
                    command.args = vec!["-c".into(), script];
                    Terminal::spawn(command, size, palette, notify)
                })
            })
        });
    }

    /// A trusted folder as `setup` makes it, whose `cargo` ends at once as
    /// [`orders`].
    pub(crate) fn open_tests(cx: &mut TestAppContext, setup: impl FnOnce(&Path)) -> Opened {
        let o = open_proj(cx, setup);
        ready(cx, &o);
        o
    }

    fn ready(cx: &mut TestAppContext, o: &Opened) {
        cargo(o, &orders(), "exit 101");
        use_cargo(cx, o);
        trust(cx, o);
        cx.run_until_parked();
    }

    /// The Tests view of [`open_tests`], once its folder is read.
    pub(crate) fn open_view(cx: &mut TestAppContext, setup: impl FnOnce(&Path)) -> Opened {
        let o = open_tests(cx, setup);
        click(cx, o.window, "right-tab-Tests");
        cx.run_until_parked();
        o
    }

    pub(crate) fn id(o: &Opened, target: TargetKind, name: &str) -> TestId {
        TestId {
            root: o.proj().as_path().into(),
            package: Path::new("").into(),
            target,
            path: name.split("::").map(str::to_owned).collect(),
        }
    }

    pub(crate) fn lib(o: &Opened, name: &str) -> TestId {
        id(o, TargetKind::Lib, name)
    }

    pub(crate) fn state(cx: &mut TestAppContext, o: &Opened, id: &TestId) -> State {
        cx.update(|cx| {
            let results = &o.shell.read(cx).tests.results;
            results.of(id).map_or(State::NotRun, |r| r.state)
        })
    }

    pub(crate) fn pick(cx: &mut TestAppContext, o: &Opened, ids: &[TestId]) {
        let picks = ids.iter().cloned().map(Pick::Item).collect();
        act(cx, o, |s, w, cx| s.run_tests(picks, w, cx));
    }

    /// Waits until no tests run, and gives how the last run of `proj` ended.
    pub(crate) fn wait_tests(cx: &mut TestAppContext, o: &Opened) -> RunEnd {
        let shell = o.shell.clone();
        wait_until(cx, "the tests to end", move |cx| {
            cx.update(|cx| shell.read(cx).tests.running.is_empty())
        });
        with(cx, o.window, |_, _| {});
        let root = o.proj();
        cx.update(|cx| {
            let run = o.shell.read(cx).tests.results.run_of(&root);
            run.expect("a run").end.clone().expect("it ended")
        })
    }

    fn is_listed(cx: &mut TestAppContext, o: &Opened) -> bool {
        let root = o.proj();
        cx.update(|cx| o.shell.read(cx).tests.folder(&root).is_some())
    }

    pub(crate) fn toasts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, cx| crate::toast::texts(w, cx))
    }

    /// FR-001, FR-004, SC-004: read when a file that may hold tests opens.
    #[gpui_kit::test]
    fn a_folder_is_read_when_it_is_needed_and_followed(cx: &mut TestAppContext) {
        let o = open_tests(cx, api);
        open(cx, &o, "notes.txt");
        assert!(!is_listed(cx, &o));
        open(cx, &o, "src/lib.rs");
        assert!(is_listed(cx, &o));
        let find = |cx: &mut TestAppContext, name: &str| {
            let id = lib(&o, name);
            cx.update(|cx| {
                let tests = &o.shell.read(cx).tests;
                tests.folder(&id.root).unwrap().find(&id).is_some()
            })
        };
        assert!(find(cx, PASSES) && !find(cx, "later"));

        write(&o.proj(), "src/lib.rs", "#[test]\nfn later() {}\n");
        deliver(
            cx,
            o.window,
            &o.shell,
            FsEvent::DirChanged(o.proj().join("src")),
        );
        assert!(!find(cx, "later"), "it rests first");
        cx.executor().advance_clock(super::REST);
        cx.run_until_parked();
        assert!(find(cx, "later") && !find(cx, PASSES));
        assert!(asked(&o).is_empty() && states(cx, &o).is_empty());
    }

    /// A folder that never rests is read all the same.
    #[gpui_kit::test]
    fn changes_that_go_on_are_read_within_two_seconds(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        write(&o.proj(), "src/lib.rs", "#[test]\nfn later() {}\n");
        for _ in 0..8 {
            let changed = FsEvent::DirChanged(o.proj().join("src"));
            deliver(cx, o.window, &o.shell, changed);
            cx.executor().advance_clock(super::REST / 2);
        }
        cx.run_until_parked();
        assert!(present(cx, o.window, "tests-tree"));
        let id = lib(&o, "later");
        let shell = o.shell.read_with(cx, |s, _| {
            s.tests.folder(&id.root).unwrap().find(&id).is_some()
        });
        assert!(shell);
    }

    /// FR-005: trust is asked as for a task, and Cancel runs nothing.
    #[gpui_kit::test]
    fn a_folder_that_is_not_trusted_asks_first(cx: &mut TestAppContext) {
        let o = open_proj(cx, api);
        cargo(&o, &orders(), "exit 101");
        use_cargo(cx, &o);
        click(cx, o.window, "right-tab-Tests");
        cx.run_until_parked();
        pick(cx, &o, &[lib(&o, FAILS)]);
        assert!(present(cx, o.window, "dialog"));
        click(cx, o.window, "dialog-cancel");
        assert!(states(cx, &o).is_empty() && asked(&o).is_empty());

        pick(cx, &o, &[lib(&o, FAILS)]);
        click(cx, o.window, "dialog-confirm");
        assert_eq!(wait_tests(cx, &o), RunEnd::Done);
        assert_eq!(state(cx, &o, &lib(&o, FAILS)), State::Failed);
        assert_eq!(
            asked(&o),
            [format!(
                "test -p api --lib --no-fail-fast -- --exact {FAILS}"
            )]
        );
        // In Tasks it is a run like any other.
        click(cx, o.window, "right-tab-Tasks");
        assert!(label(cx, o.window, "run-1").starts_with("test proj"));
        assert!(!can(cx, &o, &crate::menus::RunLastTask), "it is no task");
    }

    /// FR-006, US2.7, US2.8.
    #[gpui_kit::test]
    fn commands_follow_each_other_and_stop_ends_them_all(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        let extra = id(&o, TargetKind::Test("more".into()), "extra");
        // The other target has a test of that name too, which nobody chose.
        let both = [lib(&o, "lives"), extra.clone()];
        let more = program("tests/more.rs", &[("extra", "ok")]);
        write(&o.dir.path().join("bin"), "more", &more);
        let more = o.dir.path().join("bin/more");
        let by_target = format!("case \"$*\" in *more*) cat '{}';; esac", more.display());
        cargo(
            &o,
            "",
            &format!("{by_target}\ncase \"$*\" in *--lib*) exit 101;; esac"),
        );
        pick(cx, &o, &both);
        let two = states(cx, &o);
        assert_eq!(two.len(), 2, "a row for each command");
        // Only the first shows its terminal.
        assert_eq!(cx.update(|cx| o.shell.read(cx).terminals.tabs.len()), 1);
        wait_tests(cx, &o);
        assert_eq!(asked(&o).len(), 2);
        assert!(asked(&o)[1].contains("--test more"), "{:?}", asked(&o));
        assert_eq!(state(cx, &o, &extra), State::Passed);

        // Stop in the first starts no second, and puts back what was there.
        cargo(&o, "", "sleep 30");
        pick(cx, &o, &both);
        assert_eq!(state(cx, &o, &extra), State::Running);
        pick(cx, &o, &both[1..]);
        assert_eq!(toasts(cx, &o), ["Tests are already running"]);
        wait_until(cx, "cargo", |_| asked(&o).len() == 3);
        let root = o.proj();
        act(cx, &o, |s, _, cx| s.stop_tests(&root, cx));
        assert_eq!(wait_tests(cx, &o), RunEnd::Stopped);
        assert_eq!(asked(&o).len(), 3);
        assert_eq!(state(cx, &o, &extra), State::Passed);
        assert_eq!(state(cx, &o, &both[0]), State::NotRun);
        assert_eq!(states(cx, &o).len(), 4);
        wait_ended(cx, &o);
    }

    #[gpui_kit::test]
    fn a_closed_terminal_ends_the_run(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        cargo(&o, "", "sleep 30");
        pick(cx, &o, &[lib(&o, FAILS)]);
        wait_until(cx, "cargo", |_| asked(&o).len() == 1);
        act(cx, &o, |s, w, cx| {
            let tab = s.terminals.tabs[0].id;
            s.request_close_terminal(tab, w, cx)
        });
        if present(cx, o.window, "dialog-confirm") {
            click(cx, o.window, "dialog-confirm");
        }
        assert_eq!(wait_tests(cx, &o), RunEnd::Stopped);
        assert_eq!(state(cx, &o, &lib(&o, FAILS)), State::NotRun);
        // Its row runs the same again.
        cargo(&o, &orders(), "exit 101");
        click(cx, o.window, "right-tab-Tasks");
        click(cx, o.window, "run-again-1");
        assert_eq!(wait_tests(cx, &o), RunEnd::Done);
        assert_eq!(asked(&o).len(), 2);
        assert_eq!(asked(&o)[0], asked(&o)[1]);
    }

    /// The run uses the files on disk, and its row says so.
    #[gpui_kit::test]
    fn unsaved_edits_are_told_on_the_row_of_the_run(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        open(cx, &o, "notes.txt");
        type_in(cx, &o, "x");
        pick(cx, &o, &[lib(&o, FAILS)]);
        wait_tests(cx, &o);
        let note = cx.update(|cx| o.shell.read(cx).tasks.runs.runs()[0].note.clone());
        assert_eq!(note.as_deref(), Some("without unsaved changes"));
    }

    const NO_BUILD: &str = "   Compiling api v0.1.0\nerror[E0308]: mismatched types\n \
        --> src/orders.rs:1:5\n  |\n1 | pub fn refund() {}\n  |     ^^\n\nerror: could not \
        compile `api` (lib test) due to 1 previous error\n";

    /// US1.7, card 5: the errors are in PROBLEMS, and no test has a result.
    #[gpui_kit::test]
    fn an_error_of_the_build_is_a_problem_and_no_result(cx: &mut TestAppContext) {
        let (o, session) = open_with_session(cx);
        cargo(&o, NO_BUILD, "exit 101");
        pick(cx, &o, &[lib(&o, FAILS)]);
        assert_eq!(wait_tests(cx, &o), RunEnd::DidNotBuild);
        assert_eq!(state(cx, &o, &lib(&o, FAILS)), State::NotRun);
        let window = o.window;
        wait_until(cx, "the problem", move |cx| {
            present(cx, window, "tests-problems-1")
        });
        assert_eq!(
            label(cx, o.window, "tests-card-1"),
            "Did not build: 1 error \u{b7} no test ran"
        );
        click(cx, o.window, "tests-problems-1");
        assert_eq!(listed(cx, &o), ["mismatched types"]);

        // US3.4: only the errors go.
        click(cx, o.window, "tests-send-1");
        let text = composer_text(cx, &o, &session);
        assert!(
            text.contains("failed with exit code 101 in proj:"),
            "{text}"
        );
        assert!(
            text.contains("src/orders.rs:1:5: mismatched types"),
            "{text}"
        );
        assert!(!text.contains("Compiling"), "{text}");
    }

    /// FR-011: what a test prints is no problem of the code.
    #[gpui_kit::test]
    fn a_failure_is_not_counted_in_problems(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        pick(cx, &o, &[lib(&o, FAILS)]);
        wait_tests(cx, &o);
        show_list(cx, &o);
        assert!(listed(cx, &o).is_empty());
    }

    /// FR-008: what the tool counted and what was read differ.
    #[gpui_kit::test]
    fn sums_that_differ_are_told(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        let out = orders().replace("1 passed;", "2 passed;");
        cargo(&o, &out, "exit 101");
        pick(cx, &o, &[lib(&o, "orders::tests")]);
        let end = wait_tests(cx, &o);
        assert_eq!(
            end,
            RunEnd::Incomplete {
                reported: 4,
                read: 3
            }
        );
        assert_eq!(
            label(cx, o.window, "tests-card-1"),
            "Results may be incomplete: cargo reports 4 tests, 3 were read"
        );
        assert!(present(cx, o.window, "tests-output-1"));
    }

    #[gpui_kit::test]
    fn the_commands_run_all_failed_and_the_last_again(cx: &mut TestAppContext) {
        let o = open_tests(cx, api);
        assert!(can(cx, &o, &RunAllTests));
        assert!(!can(cx, &o, &RunFailedTests) && !can(cx, &o, &RunLastTests));
        // The view opens, and the folder is read first.
        run(cx, &o, RunAllTests);
        let shell = o.shell.clone();
        wait_until(cx, "the run", move |cx| {
            cx.update(|cx| !shell.read(cx).tests.running.is_empty())
        });
        wait_tests(cx, &o);
        assert!(present(cx, o.window, "tests-view"));
        assert_eq!(asked(&o), ["test -p api --tests --no-fail-fast"]);
        run(cx, &o, RunFailedTests);
        wait_tests(cx, &o);
        let failed = format!("test -p api --lib --no-fail-fast -- --exact {FAILS}");
        assert_eq!(asked(&o)[1..], [failed.as_str()]);
        run(cx, &o, RunLastTests);
        wait_tests(cx, &o);
        assert_eq!(asked(&o)[2..], [failed]);
    }

    /// The Tests view of a folder with an idle session of the fake agent.
    fn open_with_session(cx: &mut TestAppContext) -> (Opened, SessionId) {
        let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = agent::open_with(cx, script, "", api);
        ready(cx, &o);
        let session = agent::start(cx, &o, "");
        agent::wait_idle(cx, &o, &session);
        click(cx, o.window, "right-tab-Tests");
        (o, session)
    }

    fn composer_text(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
        let agents = agent::agents(cx, o);
        cx.update(|cx| {
            let composer = &agents.read(cx).session(id).unwrap().composer;
            composer.read(cx).value().to_string()
        })
    }

    /// US3.1, US3.2, FR-014: into the message box, after what is there.
    #[gpui_kit::test]
    fn failures_go_into_the_message_box_and_are_not_sent(cx: &mut TestAppContext) {
        let (o, session) = open_with_session(cx);
        let agents = agent::agents(cx, &o);
        let composer = cx.update(|cx| agents.read(cx).session(&session).unwrap().composer.clone());
        with(cx, o.window, |w, cx| {
            composer.update(cx, |c, cx| c.set_value("look at this", w, cx))
        });
        assert!(!present(cx, o.window, "tests-send"));
        pick(cx, &o, &[lib(&o, "orders::tests")]);
        wait_tests(cx, &o);
        let before = agent::entries(cx, &o, &session).len();
        click(cx, o.window, "tests-send");
        assert_eq!(
            composer_text(cx, &o, &session),
            format!(
                "look at this\n\n1 test fails in proj:\n\n`{FAILS}`\nsrc/orders.rs:13 \u{b7} \
                 expected 422, got 400\n\nRun it: `cargo test -p api --lib --no-fail-fast -- \
                 --exact {FAILS}`"
            )
        );
        assert_eq!(agent::entries(cx, &o, &session).len(), before);
    }

    /// US3.3.
    #[gpui_kit::test]
    fn without_a_session_nothing_can_be_sent(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        pick(cx, &o, &[lib(&o, FAILS)]);
        wait_tests(cx, &o);
        let center = cx.update(|cx| o.shell.read(cx).center);
        let why = with(cx, o.window, |w, _| {
            w.find("tests-send").description().map(|d| d.to_string())
        });
        assert_eq!(why.as_deref(), Some("No session for proj"));
        click(cx, o.window, "tests-send");
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), center);
    }

    /// FR-014: the session that works in the worktree gets its failures.
    #[gpui_kit::test]
    fn a_worktrees_failures_go_to_its_session(cx: &mut TestAppContext) {
        let (o, session) = open_with_session(cx);
        let tree = o.dir.path().join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        let agents = agent::agents(cx, &o);
        let worktree = SessionWorkdir::Worktree {
            project: o.proj(),
            worktree: tree.clone(),
            branch: "agent/fix".into(),
            base: "main".into(),
        };
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.session_mut(&session).unwrap().info.workdir = worktree
            })
        });
        let target = |cx: &mut TestAppContext, root: &Path| {
            cx.update(|cx| o.shell.read(cx).send_target(root, cx))
        };
        assert_eq!(target(cx, &tree), Ok(session));
    }

    /// FR-015.
    #[gpui_kit::test]
    fn what_tests_print_is_in_no_file_of_coris(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        let out = orders().replace("left: 400", "left: s3cret-of-the-test");
        cargo(&o, &out, "exit 101");
        pick(cx, &o, &[lib(&o, FAILS)]);
        wait_tests(cx, &o);
        act(cx, &o, |s, _, cx| s.save_layout(cx));
        // What the fake Cargo prints is Coris's to read, not to keep.
        std::fs::remove_dir_all(o.dir.path().join("bin")).unwrap();
        let mut dirs = vec![o.dir.path().to_path_buf()];
        let mut files = 0;
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    let text = String::from_utf8_lossy(&bytes);
                    assert!(!text.contains("s3cret-of-the-test"), "{}", path.display());
                    files += 1;
                }
            }
        }
        assert!(files > 0);
    }

    const CART: &str = "import { describe, it } from 'vitest';\ndescribe('total', () => {\n  \
        describe('with tax', () => {\n    it('adds', () => {});\n    it('rounds', () => {});\n    \
        it.each([1, 2])('takes %i', () => {});\n    it.skip('waits', () => {});\n  });\n});\n";

    /// A folder with one Vitest file, and the tool when `version` is given,
    /// which writes `events`.
    fn web(proj: &Path, version: Option<&str>, events: &[&str]) {
        let package = r#"{ "name": "web", "devDependencies": { "vitest": "*" } }"#;
        write(proj, "package.json", package);
        write(proj, "tsconfig.json", "{}");
        write(proj, "src/cart.test.ts", CART);
        let Some(version) = version else { return };
        let manifest = format!(r#"{{ "version": "{version}" }}"#);
        write(proj, "node_modules/vitest/package.json", &manifest);
        write(proj, ".gitignore", "node_modules\n");
        let log = proj.parent().unwrap().join("vitest.log");
        let mut script = format!("#!/bin/sh\necho \"$*\" >> '{}'\n", log.display());
        for event in events {
            script += &format!(
                "printf '\\033]7077;%s;%s\\007' \"$CORIS_TEST_RUN\" '{}'\n",
                event.replace("FILE", &format!("\"file\":\"{}\"", proj_file(proj)))
            );
        }
        program_file(&proj.join("node_modules/.bin/vitest"), &script);
    }

    fn proj_file(proj: &Path) -> String {
        let proj = std::fs::canonicalize(proj).unwrap();
        proj.join("src/cart.test.ts").display().to_string()
    }

    fn cart(o: &Opened, path: &[&str]) -> TestId {
        TestId {
            path: path.iter().map(|p| (*p).to_owned()).collect(),
            ..id(o, TargetKind::File("src/cart.test.ts".into()), "x")
        }
    }

    /// US4.1, US4.2: one test in two groups, and names made while running.
    #[gpui_kit::test]
    fn a_vitest_test_runs_alone_and_shows_its_result(cx: &mut TestAppContext) {
        let o = open_view(cx, |proj| {
            web(
                proj,
                Some("3.2.0"),
                &[
                    r#"{"event":"start",FILE,"names":["total","with tax","takes 1"]}"#,
                    r#"{"event":"end",FILE,"names":["total","with tax","takes 1"],"state":"passed","ms":2}"#,
                    r#"{"event":"end",FILE,"names":["total","with tax","takes 2"],"state":"failed","ms":3,"errors":[{"message":"no","expected":"1","actual":"2","file":"x","line":1}]}"#,
                    r#"{"event":"end",FILE,"names":["total","with tax","adds"],"state":"skipped"}"#,
                    r#"{"event":"done","passed":1,"failed":1,"skipped":0}"#,
                ],
            )
        });
        assert_eq!(label(cx, o.window, "test-row-0"), "proj TypeScript not run");
        let each = cart(&o, &["total", "with tax", "takes %i"]);
        pick(cx, &o, std::slice::from_ref(&each));
        assert_eq!(wait_tests(cx, &o), RunEnd::Done);
        let ran = std::fs::read_to_string(o.dir.path().join("vitest.log")).unwrap();
        assert!(ran.starts_with("run src/cart.test.ts -t "), "{ran}");
        let case = |n: &str| cart(&o, &["total", "with tax", "takes %i", n]);
        assert_eq!(state(cx, &o, &case("takes 1")), State::Passed);
        assert_eq!(state(cx, &o, &case("takes 2")), State::Failed);
        // Told as skipped, but nobody asked for it.
        let adds = cart(&o, &["total", "with tax", "adds"]);
        assert_eq!(state(cx, &o, &adds), State::NotRun);

        // The file has its marks as Rust has.
        open(cx, &o, "src/cart.test.ts");
        cx.run_until_parked();
        for (line, name) in [
            (2, "total, failed"),
            (4, "adds, not run"),
            (6, "takes %i, failed"),
            (7, "waits, skipped"),
        ] {
            assert_eq!(label(cx, o.window, &format!("test-mark-{line}")), name);
        }
        // Skipped in the code: a click cannot change that.
        let runs = states(cx, &o).len();
        click(cx, o.window, "test-mark-7");
        assert_eq!(states(cx, &o).len(), runs);

        // It ends before it reads a test, as with an error in its config.
        write(&o.proj(), "node_modules/.bin/vitest", "#!/bin/sh\nexit 1\n");
        pick(cx, &o, &[each]);
        assert_eq!(wait_tests(cx, &o), RunEnd::DidNotBuild);
        let run = states(cx, &o).len();
        assert_eq!(
            label(cx, o.window, &format!("tests-card-{run}")),
            "Did not start: no test ran"
        );
    }

    /// US4.3, US4.4: nothing starts, and nothing is downloaded.
    #[gpui_kit::test]
    fn a_tool_that_is_missing_or_too_old_is_told(cx: &mut TestAppContext) {
        for (version, told) in [
            (None, "Vitest is not installed in proj"),
            (Some("2.1.9"), "Vitest 2.1.9 is too old"),
        ] {
            let o = open_view(cx, |proj| web(proj, version, &[]));
            pick(cx, &o, &[cart(&o, &["total"])]);
            assert_eq!(toasts(cx, &o), [told]);
            assert!(states(cx, &o).is_empty());
            assert!(!o.dir.path().join("vitest.log").exists());
        }
    }
}
