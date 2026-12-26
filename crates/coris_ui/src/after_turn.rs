//! Tests after a turn of an agent (`specs/082-tests-after-turn`): turning it
//! on for a folder, what a turn that starts or ends means, and starting and
//! stopping the runs, one for all windows. Which tests and which run is next
//! is decided in `coris_project::testing`; `tests_line.rs` draws the line
//! under the turn.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use coris_agent::{SessionId, TestsLine, TestsState, TestsStopped, Tone, TurnOutcome, now_millis};
use coris_project::tasks::TaskKey;
use coris_project::testing::{
    CannotRun, Choice, Due, Next, Pick, RunEnd, TestRunId, Tool, Turns, WaitsFor, commands_after,
    package_names, picks_after,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, EntityId, Global, SharedString, Window,
};

use crate::tasks_panel::folder_name;
use crate::testing::{UNSAVED, read_tests};
use crate::windows::Windows;
use crate::{Shell, dialog};

gpui_kit::actions!(tests, [RunTestsAfterEachTurn]);

/// Tests that never end are stopped (spec, "Edge Cases").
const LONGEST: Duration = Duration::from_secs(10 * 60);
/// The rows of the palette, and what a row there runs.
const TITLE: &str = "Run Tests After Each Turn: ";
const COMMAND: &str = "tests.after_turn";
const SEP: char = '\u{1f}';

/// The turns of all windows.
#[derive(Default)]
struct AfterTurn {
    turns: Turns,
    /// Turns that ended and are not looked at yet.
    ended: Vec<Ended>,
    /// The runs that go on, with their working copies.
    runs: Vec<(PathBuf, (EntityId, TestRunId))>,
    lines: HashMap<u64, Live>,
    /// The id of the line made last.
    last: u64,
    /// [`look`] is about to run.
    looks: bool,
}

impl Global for AfterTurn {}

struct Ended {
    session: SessionId,
    root: PathBuf,
    turn: u32,
    normal: bool,
}

/// A line of this run of Coris, with what its actions need.
pub(crate) struct Live {
    session: SessionId,
    line: TestsLine,
    pub(crate) root: PathBuf,
    pub(crate) picks: Vec<Pick>,
    /// The window its tests ran in, and the run there.
    run: Option<(EntityId, TestRunId)>,
    /// The task that installs what is missing.
    pub(crate) install: Option<TaskKey>,
    /// Why it is being stopped, when the user did not.
    stopping: Option<TestsStopped>,
}

impl Live {
    pub(crate) fn has_run(&self) -> bool {
        self.run.is_some()
    }

    /// Its run, while it is the last in its working copy and ran in this
    /// window: its results are those that show (FR-008).
    pub(crate) fn run_in(&self, shell: &Entity<Shell>, cx: &App) -> Option<TestRunId> {
        let (window, run) = self.run?;
        let known = || shell.read(cx).tests.results.run(run).is_some();
        (window == shell.entity_id() && known()).then_some(run)
    }
}

fn state(cx: &mut App) -> &mut AfterTurn {
    cx.default_global::<AfterTurn>()
}

/// A line of this run of Coris.
pub(crate) fn live_line(line: u64, cx: &App) -> Option<&Live> {
    cx.try_global::<AfterTurn>()?.lines.get(&line)
}

/// Looks at the turns once the windows are not being updated.
fn look_soon(cx: &mut App) {
    if !cx.has_global::<AfterTurn>() || std::mem::replace(&mut state(cx).looks, true) {
        return;
    }
    cx.defer(look);
}

fn shell_of(session: &SessionId, cx: &App) -> Option<(AnyWindowHandle, Entity<Shell>)> {
    let has = |shell: &Entity<Shell>| {
        let agents = shell.read(cx).agents.read(cx);
        let session = agents.session(session);
        session.is_some_and(|s| !s.info.closed && !s.info.done && !s.info.state.is_ended())
    };
    Windows::shells(cx)
        .into_iter()
        .find(|(_, shell)| has(shell))
}

/// Puts the line in its chat as it is now.
fn show(line: u64, cx: &mut App) {
    let Some(live) = cx
        .try_global::<AfterTurn>()
        .and_then(|s| s.lines.get(&line))
    else {
        return;
    };
    let (session, line) = (live.session.clone(), live.line.clone());
    for (_, shell) in Windows::shells(cx) {
        shell.update(cx, |shell, cx| {
            shell.agents.update(cx, |agents, cx| {
                if agents.session(&session).is_some() {
                    agents.show_tests(&session, line.clone());
                    cx.notify();
                }
            });
        });
    }
}

fn set(line: u64, to: TestsState, cx: &mut App) {
    if let Some(live) = state(cx).lines.get_mut(&line)
        && live.line.state != to
    {
        live.line.state = to;
        show(line, cx);
    }
}

fn stopped(why: TestsStopped) -> TestsState {
    TestsState::Stopped { why, passed: 0 }
}

/// Stops the run that a turn caused in `root`.
fn stop(root: &Path, why: TestsStopped, cx: &mut App) {
    let state = state(cx);
    let Some((_, run)) = state.runs.iter().find(|(of, _)| of == root).cloned() else {
        return;
    };
    for live in state.lines.values_mut().filter(|l| l.run == Some(run)) {
        live.stopping.get_or_insert(why);
    }
    for (_, shell) in Windows::shells(cx) {
        if shell.entity_id() == run.0 {
            shell.update(cx, |shell, cx| shell.stop_tests(root, cx));
        }
    }
}

/// Does what is due: turns whose sub-agents are done, runs that are over,
/// and the next run.
fn look(cx: &mut App) {
    state(cx).looks = false;
    // Sessions that were closed, or whose agent is gone.
    for session in state(cx).turns.sessions() {
        let id = SessionId(session.clone());
        if shell_of(&id, cx).is_some() {
            continue;
        }
        let state = state(cx);
        state.ended.retain(|e| e.session != id);
        let runs = state.turns.end_session(&session);
        for root in runs {
            stop(&root, TestsStopped::Closed, cx);
        }
        for line in open_lines(cx, |live| live.session == id) {
            set(line, stopped(TestsStopped::Closed), cx);
        }
    }
    for ended in std::mem::take(&mut state(cx).ended) {
        let Some((_, shell)) = shell_of(&ended.session, cx) else {
            continue;
        };
        let works = (shell.read(cx).agents.read(cx).session(&ended.session))
            .is_some_and(|s| !s.conversation.running_subagents().is_empty());
        if works {
            state(cx).ended.push(ended);
        } else {
            shell.update(cx, |shell, cx| shell.read_turn(ended, cx));
        }
    }
    for (root, run) in state(cx).runs.clone() {
        let Some(to) = result(run, cx) else {
            continue;
        };
        let state = state(cx);
        state.runs.retain(|(_, of)| *of != run);
        state.turns.run_over(&root);
        for line in open_lines(cx, |live| live.run == Some(run)) {
            set(line, to.clone(), cx);
        }
    }
    loop {
        let shells = Windows::shells(cx);
        let mut taken = state(cx).turns.order().to_vec();
        taken.retain(|root| {
            let runs = |shell: &Entity<Shell>| shell.read(cx).tests.results.is_running(root);
            shells.iter().any(|(_, shell)| runs(shell))
        });
        let next = (state(cx).turns).next(|root| taken.iter().any(|r| r == root));
        let Some(next) = next else { break };
        start(next, cx);
    }
    for (due, waits) in state(cx).turns.waiting() {
        let turn = waits == WaitsFor::Turn;
        set(due.line, TestsState::Waiting { turn }, cx);
    }
}

fn open_lines(cx: &App, of: impl Fn(&Live) -> bool) -> Vec<u64> {
    let state = cx.try_global::<AfterTurn>();
    let lines = state.into_iter().flat_map(|s| &s.lines);
    let open = lines.filter(|(_, live)| live.line.is_open() && of(live));
    open.map(|(id, _)| *id).collect()
}

/// What came of a run, once it is over.
fn result((window, id): (EntityId, TestRunId), cx: &App) -> Option<TestsState> {
    let shells = Windows::shells(cx);
    let shell = shells.iter().find(|(_, shell)| shell.entity_id() == window);
    let run = shell.and_then(|(_, shell)| shell.read(cx).tests.results.run(id));
    // Its window is closed, or its folder left the workspace.
    let Some(run) = run else {
        return Some(stopped(TestsStopped::Closed));
    };
    let (counts, end) = (run.counts, run.end.as_ref()?);
    let done = |failed| TestsState::Done {
        passed: counts.passed,
        failed,
        skipped: counts.skipped,
        ms: run.took.unwrap_or_default().as_millis() as u64,
        at: now_millis(),
    };
    let cargo = run.commands.iter().any(|c| c.tool == Tool::Cargo);
    Some(match end {
        RunEnd::Done | RunEnd::Incomplete { .. } => done(counts.failed),
        // No test may be to blame, but it did not pass.
        RunEnd::ProgramEnded => done(counts.failed.max(1)),
        RunEnd::DidNotBuild if cargo => TestsState::DidNotBuild,
        RunEnd::DidNotBuild => TestsState::DidNotStart,
        RunEnd::Stopped => {
            let state = cx.try_global::<AfterTurn>();
            let mut lines = state.into_iter().flat_map(|s| s.lines.values());
            let why =
                lines.find_map(|live| live.stopping.filter(|_| live.run == Some((window, id))));
            TestsState::Stopped {
                why: why.unwrap_or(TestsStopped::ByUser),
                passed: counts.passed,
            }
        }
    })
}

/// Starts a run in the window of the first of its sessions.
fn start(next: Next, cx: &mut App) {
    let Next { root, turns, picks } = next;
    let first = turns.first().map(|due| SessionId(due.session.clone()));
    let begun = first.and_then(|id| shell_of(&id, cx)).and_then(|at| {
        let (window, shell) = at;
        let begin = |window: &mut Window, cx: &mut App| {
            shell.update(cx, |shell, cx| {
                shell.begin_after_turn(&root, picks, window, cx)
            })
        };
        cx.update_window(window, |_, window, cx| begin(window, cx))
            .ok()
    });
    let (to, run, install) = begun.unwrap_or((stopped(TestsStopped::Closed), None, None));
    for Due { line, .. } in turns {
        if let Some(live) = state(cx).lines.get_mut(&line) {
            live.run = run.as_ref().map(|run| run.of);
            live.install = install.clone();
            if let Some(run) = &run {
                live.line.notes = run.notes.clone();
            }
        }
        set(line, to.clone(), cx);
    }
    let Some(run) = run.map(|run| run.of) else {
        state(cx).turns.run_over(&root);
        return;
    };
    state(cx).runs.push((root.clone(), run));
    // It may be over before this was told.
    look_soon(cx);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(LONGEST).await;
        cx.update(|cx| {
            if state(cx).runs.iter().any(|(_, of)| *of == run) {
                stop(&root, TestsStopped::TooLong, cx);
            }
        });
    })
    .detach();
}

/// A run that began, for its lines.
struct Run {
    of: (EntityId, TestRunId),
    notes: Vec<String>,
}

type Began = (TestsState, Option<Run>, Option<TaskKey>);

impl Shell {
    pub(crate) fn after_turn_look(&self, cx: &mut Context<Self>) {
        look_soon(cx);
    }

    /// What runs after each turn in the folder that `root` belongs to; off
    /// without its trust, whatever was chosen (FR-001).
    pub(crate) fn tests_after_turn(&self, root: &Path) -> Choice {
        let owner = self.task_owner(root);
        match self.state.is_trusted(&owner) {
            Ok(true) => {
                let key = self.state.tests_after_turn(&owner);
                key.map(|key| Choice::from_key(&key)).unwrap_or_default()
            }
            _ => Choice::Off,
        }
    }

    /// The user picked `choice` for `folder`. To turn it on takes the trust
    /// of the folder and a question of its own (US2.2, US2.3).
    pub(crate) fn choose_tests_after_turn(
        &mut self,
        folder: &Path,
        choice: Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.tests_after_turn(folder);
        if now == choice {
            return;
        }
        if now != Choice::Off || choice == Choice::Off {
            return self.set_tests_after_turn(folder, choice, window, cx);
        }
        let folder = folder.to_path_buf();
        self.when_trusted(
            &folder.clone(),
            dialog::trust_task,
            Rc::new(move |this, window, cx| {
                this.ask_tests_after_turn(folder.clone(), choice, window, cx)
            }),
            window,
            cx,
        );
    }

    /// The question before it is turned on, once the folder's tests are
    /// known: it names what will run.
    fn ask_tests_after_turn(
        &mut self,
        folder: PathBuf,
        choice: Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tests) = self.tests.folder(&folder).cloned() else {
            let place = folder.clone();
            let read = async move { read_tests(&place, None, &AtomicBool::new(false)) };
            let read = cx.background_executor().spawn(read);
            cx.spawn_in(window, async move |this, cx| {
                let read = read.await;
                this.update_in(cx, |this, window, cx| {
                    this.want_tests(folder.clone(), cx);
                    this.tests_listed(read, cx);
                    this.ask_tests_after_turn(folder, choice, window, cx);
                })
                .ok();
            })
            .detach();
            return;
        };
        let commands = commands_after(&tests, choice, &self.tests.reporters);
        let commands: Vec<SharedString> = commands.into_iter().map(Into::into).collect();
        let name = folder_name(self, &folder);
        let shell = cx.entity().downgrade();
        let turn_on = Rc::new(move |window: &mut Window, cx: &mut App| {
            shell
                .update(cx, |this, cx| {
                    this.set_tests_after_turn(&folder, choice, window, cx)
                })
                .ok();
        });
        dialog::tests_after_turn(name.into(), commands, turn_on, window, cx);
    }

    fn set_tests_after_turn(
        &mut self,
        folder: &Path,
        choice: Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was = self.tests_after_turn(folder);
        if let Err(e) = self.state.save_tests_after_turn(folder, choice.key()) {
            let text = format!("Could not save what runs after a turn: {e}");
            return crate::toast::show(crate::toast::Toast::error(text), window, cx);
        }
        cx.notify();
        if was != Choice::Off && choice != Choice::Off {
            return;
        }
        let roots = self.tests.roots.clone();
        for root in roots.iter().filter(|root| self.task_owner(root) == folder) {
            let waited = state(cx).turns.forget(root);
            cx.defer(move |cx| {
                for due in waited {
                    set(due.line, stopped(TestsStopped::ByUser), cx);
                }
            });
        }
        // Turns that go on already count from here on.
        let agents = self.agents.read(cx);
        let going: Vec<(SessionId, u32)> = (agents.sessions().iter())
            .filter(|s| s.info.state.is_live_turn())
            .map(|s| (s.info.id.clone(), s.turn))
            .collect();
        for (session, turn) in going {
            self.tests_turn_started(&session, turn, SystemTime::now(), cx);
        }
    }

    /// The rows of the palette: each folder with each choice.
    pub(crate) fn after_turn_commands(&self) -> Vec<(String, String)> {
        let folders = self.workspace.projects.iter().map(|p| &p.root);
        let rows = folders.flat_map(|folder| {
            let (name, now) = (folder_name(self, folder), self.tests_after_turn(folder));
            Choice::ALL.into_iter().map(move |choice| {
                let label = choice.label();
                let used = if choice == now { " \u{b7} in use" } else { "" };
                let key = choice.key().unwrap_or_default();
                (
                    format!("{COMMAND}{SEP}{}{SEP}{key}", folder.display()),
                    format!("{TITLE}{name} \u{203a} {label}{used}"),
                )
            })
        });
        rows.collect()
    }

    /// Runs one of [`after_turn_commands`](Self::after_turn_commands).
    pub(crate) fn run_after_turn_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut parts = id.split(SEP);
        let (Some(COMMAND), Some(folder), Some(key)) = (parts.next(), parts.next(), parts.next())
        else {
            return false;
        };
        self.choose_tests_after_turn(Path::new(folder), Choice::from_key(key), window, cx);
        true
    }

    pub(crate) fn open_after_turn_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = coris_workspace::palette::Mode::Commands;
        self.open_quick_pick(mode, &format!(">{TITLE}"), window, cx);
    }

    /// The working copy of a session, when tests run there after each turn.
    fn tested_root(&self, session: &SessionId, cx: &App) -> Option<PathBuf> {
        let agents = self.agents.read(cx);
        let dir = agents.session(session)?.info.workdir.dir();
        let root = self.tests.roots.iter().find(|root| *root == dir)?;
        (self.tests_after_turn(root) != Choice::Off).then(|| root.clone())
    }

    /// A turn starts, `at` that time: its files are not those that wait to be tested, or are
    /// being tested, any more (US3.2).
    pub(crate) fn tests_turn_started(
        &mut self,
        session: &SessionId,
        turn: u32,
        at: SystemTime,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.tested_root(session, cx) else {
            return;
        };
        let turns = &mut state(cx).turns;
        let started = turns.start_turn(&root, &session.0, turn, at);
        if started.read {
            let (place, before) = (root.clone(), self.tests.folder(&root).cloned());
            let read =
                async move { read_tests(&place, before.as_deref(), &AtomicBool::new(false)) };
            let read = cx.background_executor().spawn(read);
            let root = root.clone();
            cx.spawn(async move |this, cx| {
                let read = read.await;
                this.update(cx, |this, cx| {
                    let folder = Arc::new(read.folder.clone());
                    state(cx).turns.base_read(&root, folder);
                    this.want_tests(root, cx);
                    this.tests_listed(read, cx);
                })
                .ok();
            })
            .detach();
        }
        if started.stop || !started.dropped.is_empty() {
            cx.defer(move |cx| {
                if started.stop {
                    stop(&root, TestsStopped::NewTurn, cx);
                }
                for due in started.dropped {
                    set(due.line, stopped(TestsStopped::NewTurn), cx);
                }
            });
        }
    }

    /// A turn ended, and no message of the queue follows it at once.
    pub(crate) fn tests_turn_ended(
        &mut self,
        session: &SessionId,
        turn: u32,
        outcome: TurnOutcome,
        cx: &mut Context<Self>,
    ) {
        if let Some(root) = self.tested_root(session, cx) {
            state(cx).ended.push(Ended {
                session: session.clone(),
                root,
                turn,
                normal: outcome == TurnOutcome::Ended,
            });
            look_soon(cx);
        }
    }

    /// Reads what the turn changed, and lets its tests wait for their turn.
    fn read_turn(&mut self, ended: Ended, cx: &mut Context<Self>) {
        let (root, before) = (ended.root.clone(), self.tests.folder(&ended.root).cloned());
        let Some(base) = state(cx).turns.base(&root) else {
            return;
        };
        let read = async move {
            let read = read_tests(&root, before.as_deref(), &AtomicBool::new(false));
            let changed = base.changed(&read.folder);
            (read, changed)
        };
        let read = cx.background_executor().spawn(read);
        cx.spawn(async move |this, cx| {
            let (read, changed) = read.await;
            this.update(cx, |this, cx| {
                this.tests_listed(read, cx);
                this.turn_read(ended, &changed, cx);
            })
            .ok();
        })
        .detach();
    }

    fn turn_read(&mut self, ended: Ended, changed: &[PathBuf], cx: &mut Context<Self>) {
        let Ended {
            session,
            root,
            turn,
            normal,
        } = ended;
        // It may have been turned off meanwhile.
        let choice = self.tests_after_turn(&root);
        let folder = self.tests.folder(&root).cloned();
        let picks = folder.as_ref().map(|f| picks_after(f, changed, choice));
        let picks = picks.unwrap_or_default();
        let what = match choice {
            Choice::AllTests => vec![folder_name(self, &root)],
            _ => folder.map_or(Vec::new(), |f| package_names(&f, &picks)),
        };
        let ready = (self.agents.read(cx).session(&session))
            .is_none_or(|s| s.setup.is_none() && !s.not_set_up);

        let state = state(cx);
        let last = state.turns.is_last(&root, &session.0, turn);
        state.last = now_millis().max(state.last + 1);
        let due = Due {
            session: session.0.clone(),
            line: state.last,
        };
        let tell = last && normal && !picks.is_empty();
        let line = TestsLine {
            id: due.line,
            what,
            state: match ready {
                true => TestsState::Waiting { turn: false },
                false => TestsState::NotRun("Tests did not run: the worktree is not set up".into()),
            },
            notes: Vec::new(),
        };
        if tell {
            let live = Live {
                session,
                line: line.clone(),
                root: root.clone(),
                picks: picks.clone(),
                run: None,
                install: None,
                stopping: None,
            };
            state.lines.insert(line.id, live);
        }
        (state.turns).end_turn(&root, due, turn, normal && ready, picks);
        cx.defer(move |cx| {
            if tell {
                show(line.id, cx);
            }
            look_soon(cx);
        });
    }

    /// Starts the tests of turns. Trust and choice hold until now.
    fn begin_after_turn(
        &mut self,
        root: &Path,
        picks: Vec<Pick>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Began {
        if self.tests_after_turn(root) == Choice::Off {
            return (stopped(TestsStopped::ByUser), None, None);
        }
        let begun = self.begin_tests(root, picks, true, window, cx);
        let why = begun.cannot.as_ref();
        let words = why.map(|why| self.why_tests_cannot_run(root, why).0);
        let install = why.and_then(|why| match why {
            CannotRun::NotInstalled { dir, .. } => self.install_task(root, dir),
            _ => None,
        });
        match begun.run {
            Ok(id) => {
                let unsaved = begun.unsaved.then(|| UNSAVED.to_owned());
                let run = Run {
                    of: (cx.entity_id(), id),
                    notes: words.into_iter().chain(unsaved).collect(),
                };
                let since = now_millis();
                (TestsState::Running { since }, Some(run), install)
            }
            Err(error) => {
                let error = error.map(|e| format!("Could not run the tests: {e}"));
                let why = words.or(error);
                let why = why.unwrap_or_else(|| "Tests did not run".into());
                (TestsState::NotRun(why), None, install)
            }
        }
    }

    /// "Run Now" on a line that waits.
    pub(crate) fn run_line_now(&mut self, line: u64, cx: &mut Context<Self>) {
        cx.defer(move |cx| {
            if let Some(next) = state(cx).turns.run_now(line) {
                start(next, cx);
            }
        });
    }

    /// "Cancel" on a line that waits.
    pub(crate) fn cancel_line(&mut self, line: u64, cx: &mut Context<Self>) {
        cx.defer(move |cx| {
            state(cx).turns.cancel(line);
            set(line, stopped(TestsStopped::ByUser), cx);
        });
    }

    /// "Stop" on a line whose tests run.
    pub(crate) fn stop_line(&mut self, line: u64, cx: &mut Context<Self>) {
        if let Some(root) = live_line(line, cx).map(|live| live.root.clone()) {
            cx.defer(move |cx| stop(&root, TestsStopped::ByUser, cx));
        }
    }

    /// What the row of a session says of its tests, until another turn
    /// begins or a later run passes them (US1.5).
    pub(crate) fn tests_note(
        &self,
        session: &crate::agent_sessions::SessionView,
        cx: &App,
    ) -> Option<(String, Tone)> {
        let line = session.conversation.tests_line()?;
        let note = line.row_note()?;
        if note.1 != Tone::Bad {
            return Some(note);
        }
        // What this window knows better: a run of the same tests since.
        let live = live_line(line.id, cx);
        let root = session.info.workdir.dir();
        let later = self.tests.results.run_of(root).filter(|run| {
            let own = live.and_then(|live| live.run).map(|(_, id)| id);
            run.end.is_some() && run.end != Some(RunEnd::Stopped) && own != Some(run.id)
        });
        let Some(later) = later else {
            return Some(note);
        };
        if later.end == Some(RunEnd::DidNotBuild) {
            return Some(note);
        }
        let all = [Pick::Folder(root.into())];
        let picks = live.map_or(&all[..], |live| &live.picks);
        match self.tests.failed_in(picks).len() {
            0 => None,
            1 => Some(("1 test failed".into(), Tone::Bad)),
            n => Some((format!("{n} tests failed"), Tone::Bad)),
        }
    }
}

#[cfg(test)]
mod tests;
