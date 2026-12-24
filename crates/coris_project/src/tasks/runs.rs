//! The runs of tasks in one window: what is running and how the recent ones
//! ended. Kept in memory only.

use std::path::{Path, PathBuf};
use std::time::Instant;

use super::TaskKey;

/// Finished runs kept in the list.
pub const RECENT_RUNS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RunId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    /// For a task it needs.
    Waiting,
    Running,
    Passed {
        secs: u64,
    },
    Failed {
        code: i32,
        secs: u64,
    },
    Stopped {
        secs: u64,
    },
    /// A task it needs failed; [`TaskRun::note`] says which.
    NotRun,
}

/// "8s", "1m 12s", "1h 2m".
pub fn duration_text(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m {}s", secs / 60, secs % 60),
        _ => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
    }
}

impl RunState {
    pub fn is_running(self) -> bool {
        self == Self::Running
    }

    /// It ran, and has ended.
    pub fn ended(self) -> bool {
        matches!(
            self,
            Self::Passed { .. } | Self::Failed { .. } | Self::Stopped { .. }
        )
    }

    /// The text at the right of the run's row; a running run shows the time
    /// since `started`.
    pub fn text(self, now: Instant, started: Instant) -> String {
        match self {
            Self::Running => duration_text(now.saturating_duration_since(started).as_secs()),
            Self::Passed { secs } => format!("\u{2713} {}", duration_text(secs)),
            Self::Failed { code, .. } => format!("exit {code}"),
            Self::Stopped { .. } => "stopped".into(),
            Self::Waiting => "waiting".into(),
            Self::NotRun => "not run".into(),
        }
    }

    /// The last line of the task's terminal once it has ended.
    pub fn end_line(self) -> Option<String> {
        match self {
            Self::Waiting | Self::Running | Self::NotRun => None,
            Self::Passed { secs } => Some(format!("Task finished in {}", duration_text(secs))),
            Self::Failed { code, secs } => Some(format!(
                "Task failed with exit code {code} after {}",
                duration_text(secs)
            )),
            Self::Stopped { .. } => Some("Task stopped".into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRun {
    pub id: RunId,
    pub task: TaskKey,
    /// Of a run of tests (`077`), which is no task: `task` has its folder.
    pub is_test: bool,
    /// Copied from the task, so the row outlives a new listing.
    pub name: String,
    pub command: String,
    /// The folder's name, or the branch of the worktree it ran in.
    pub place: String,
    pub dir: PathBuf,
    /// The folder or worktree it ran for, whose files its problems are in.
    pub root: PathBuf,
    /// The terminal it ran in, until that terminal is closed.
    pub terminal: Option<u64>,
    pub started: Instant,
    pub state: RunState,
    /// The session a failure goes to ("Run and send failures").
    pub send_to: Option<String>,
    /// The end of the output of a failed run.
    pub output: Option<String>,
    /// More about its state: "Not run: db failed".
    pub note: Option<String>,
    stop_requested: bool,
}

/// What [`RunList::start`] needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRun {
    pub task: TaskKey,
    pub is_test: bool,
    pub name: String,
    pub command: String,
    pub place: String,
    pub dir: PathBuf,
    pub root: PathBuf,
    /// `None` for a run that waits for others.
    pub terminal: Option<u64>,
    pub send_to: Option<String>,
}

#[derive(Debug, Default)]
pub struct RunList {
    /// Newest first.
    runs: Vec<TaskRun>,
    last: Option<TaskKey>,
    next: u64,
}

impl RunList {
    pub fn runs(&self) -> &[TaskRun] {
        &self.runs
    }

    pub fn get(&self, id: RunId) -> Option<&TaskRun> {
        self.runs.iter().find(|r| r.id == id)
    }

    /// The run in a terminal.
    pub fn of_terminal(&self, terminal: u64) -> Option<&TaskRun> {
        self.runs.iter().find(|r| r.terminal == Some(terminal))
    }

    pub fn running(&self) -> impl Iterator<Item = &TaskRun> {
        self.runs.iter().filter(|r| r.state.is_running())
    }

    /// The task that ran last, for Run Last Task.
    pub fn last(&self) -> Option<&TaskKey> {
        self.last.as_ref()
    }

    pub fn start(&mut self, run: NewRun) -> RunId {
        self.next += 1;
        let id = RunId(self.next);
        if !run.is_test {
            self.last = Some(run.task.clone());
        }
        self.runs.insert(
            0,
            TaskRun {
                id,
                task: run.task,
                is_test: run.is_test,
                name: run.name,
                command: run.command,
                place: run.place,
                dir: run.dir,
                root: run.root,
                terminal: run.terminal,
                started: Instant::now(),
                state: match run.terminal {
                    Some(_) => RunState::Running,
                    None => RunState::Waiting,
                },
                send_to: run.send_to,
                output: None,
                note: None,
                stop_requested: false,
            },
        );
        id
    }

    /// A run that waited starts, in `terminal` when it has a command.
    pub fn started(&mut self, id: RunId, terminal: Option<u64>) {
        if let Some(run) = self.waiting(id) {
            run.terminal = terminal;
            run.started = Instant::now();
            run.state = RunState::Running;
        }
    }

    /// A run that waited will not start: `why`, or the user stopped it.
    pub fn not_run(&mut self, id: RunId, why: Option<&str>) {
        if let Some(run) = self.waiting(id) {
            run.note = why.map(|why| format!("Not run: {why}"));
            run.state = match why {
                Some(_) => RunState::NotRun,
                None => RunState::Stopped { secs: 0 },
            };
            self.trim();
        }
    }

    /// Something its row should say beside its state.
    pub fn noted(&mut self, id: RunId, note: &str) {
        if let Some(run) = self.runs.iter_mut().find(|r| r.id == id) {
            run.note = Some(note.to_owned());
        }
    }

    fn waiting(&mut self, id: RunId) -> Option<&mut TaskRun> {
        (self.runs.iter_mut()).find(|r| r.id == id && r.state == RunState::Waiting)
    }

    /// The user pressed Stop: however the run ends, it was stopped.
    pub fn stop_requested(&mut self, id: RunId) {
        if let Some(run) = self.runs.iter_mut().find(|r| r.id == id) {
            run.stop_requested = true;
        }
    }

    /// The run's program ended with `code` (`None`: by a signal). `output`
    /// is kept for a failed run only. Returns how it ended; `None` when the
    /// run is unknown or had already ended.
    pub fn finish(
        &mut self,
        id: RunId,
        code: Option<i32>,
        output: Option<String>,
    ) -> Option<RunState> {
        let run = self
            .runs
            .iter_mut()
            .find(|r| r.id == id && r.state.is_running())?;
        let secs = run.started.elapsed().as_secs();
        run.state = if run.stop_requested {
            RunState::Stopped { secs }
        } else {
            match code {
                Some(0) => RunState::Passed { secs },
                Some(code) => RunState::Failed { code, secs },
                None => RunState::Failed { code: -1, secs },
            }
        };
        if matches!(run.state, RunState::Failed { .. }) {
            run.output = output;
        }
        let state = run.state;
        self.trim();
        Some(state)
    }

    /// The terminal was closed: its run loses it, and stops if it ran.
    pub fn terminal_closed(&mut self, terminal: u64) {
        for run in &mut self.runs {
            if run.terminal == Some(terminal) {
                run.terminal = None;
                if run.state.is_running() {
                    run.state = RunState::Stopped {
                        secs: run.started.elapsed().as_secs(),
                    };
                }
            }
        }
        self.trim();
    }

    /// Drops the oldest finished runs beyond [`RECENT_RUNS`].
    fn trim(&mut self) {
        let mut finished = 0;
        self.runs.retain(|run| {
            if matches!(run.state, RunState::Running | RunState::Waiting) {
                return true;
            }
            finished += 1;
            finished <= RECENT_RUNS
        });
    }
}

/// Where a task of `source_dir` runs in a session's worktree of `folder`:
/// the same directory relative to the root. `None` when the source is not in
/// the folder or the worktree lacks that directory.
pub fn dir_in_worktree(folder: &Path, source_dir: &Path, worktree: &Path) -> Option<PathBuf> {
    let relative = source_dir.strip_prefix(folder).ok()?;
    let dir = worktree.join(relative);
    dir.is_dir().then_some(dir)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn new_run(name: &str, terminal: u64) -> NewRun {
        NewRun {
            task: TaskKey {
                folder: "/w/api".into(),
                file: "Cargo.toml".into(),
                name: name.into(),
            },
            is_test: false,
            name: name.into(),
            command: format!("cargo {name}"),
            place: "api".into(),
            dir: "/w/api".into(),
            root: "/w/api".into(),
            terminal: Some(terminal),
            send_to: None,
        }
    }

    #[test]
    fn runs_are_newest_first_and_the_last_task_is_remembered() {
        let mut list = RunList::default();
        assert!(list.last().is_none());
        let a = list.start(new_run("build", 1));
        let b = list.start(new_run("test", 2));
        assert_eq!(list.runs().iter().map(|r| r.id).collect::<Vec<_>>(), [b, a]);
        assert_eq!(list.last().unwrap().name, "test");
        assert_eq!(list.running().count(), 2);
        assert_eq!(list.of_terminal(1).unwrap().id, a);
        assert_eq!(list.get(b).unwrap().terminal, Some(2));
    }

    #[test]
    fn a_run_of_tests_is_not_the_last_task() {
        let mut list = RunList::default();
        list.start(new_run("build", 1));
        let test = list.start(NewRun {
            is_test: true,
            ..new_run("test", 2)
        });
        assert_eq!(list.last().unwrap().name, "build");
        assert_eq!(list.runs()[0].id, test);
    }

    #[test]
    fn a_run_ends_passed_failed_or_stopped() {
        let mut list = RunList::default();
        let pass = list.start(new_run("a", 1));
        let fail = list.start(new_run("b", 2));
        let signal = list.start(new_run("c", 3));
        let stop = list.start(new_run("d", 4));
        assert!(matches!(
            list.finish(pass, Some(0), Some("out".into())),
            Some(RunState::Passed { .. })
        ));
        assert_eq!(list.get(pass).unwrap().output, None);
        assert!(matches!(
            list.finish(fail, Some(101), Some("out".into())),
            Some(RunState::Failed { code: 101, .. })
        ));
        assert_eq!(list.get(fail).unwrap().output.as_deref(), Some("out"));
        assert!(matches!(
            list.finish(signal, None, None),
            Some(RunState::Failed { code: -1, .. })
        ));
        list.stop_requested(stop);
        assert!(matches!(
            list.finish(stop, Some(130), Some("out".into())),
            Some(RunState::Stopped { .. })
        ));
        assert_eq!(list.get(stop).unwrap().output, None);
        // A second end changes nothing.
        assert_eq!(list.finish(pass, Some(1), None), None);
        assert_eq!(list.running().count(), 0);
    }

    #[test]
    fn ten_finished_runs_are_kept_and_running_ones_always() {
        let mut list = RunList::default();
        let running = list.start(new_run("dev", 0));
        let ids: Vec<RunId> = (1..=12).map(|n| list.start(new_run("t", n))).collect();
        for id in &ids {
            list.finish(*id, Some(0), None);
        }
        assert_eq!(list.runs().len(), RECENT_RUNS + 1);
        assert!(list.get(running).is_some());
        // The two oldest finished runs went.
        assert!(list.get(ids[0]).is_none() && list.get(ids[1]).is_none());
        assert!(list.get(ids[2]).is_some());
    }

    #[test]
    fn closing_the_terminal_stops_a_running_run_and_unlinks_a_finished_one() {
        let mut list = RunList::default();
        let done = list.start(new_run("a", 1));
        let busy = list.start(new_run("b", 2));
        list.finish(done, Some(3), None);
        list.terminal_closed(1);
        list.terminal_closed(2);
        assert_eq!(list.get(done).unwrap().terminal, None);
        assert!(matches!(
            list.get(done).unwrap().state,
            RunState::Failed { code: 3, .. }
        ));
        assert!(matches!(
            list.get(busy).unwrap().state,
            RunState::Stopped { .. }
        ));
        assert!(list.of_terminal(2).is_none());
    }

    #[test]
    fn a_run_that_waits_starts_later_or_says_why_not() {
        let mut list = RunList::default();
        let wait = |list: &mut RunList, name: &str| {
            let mut run = new_run(name, 0);
            run.terminal = None;
            list.start(run)
        };
        let (a, b, c) = (
            wait(&mut list, "a"),
            wait(&mut list, "b"),
            wait(&mut list, "c"),
        );
        assert_eq!(list.running().count(), 0);
        // Not ended by an exit that is not its own.
        assert_eq!(list.finish(a, Some(0), None), None);
        list.started(a, Some(4));
        assert_eq!(list.of_terminal(4).unwrap().id, a);
        assert!(list.finish(a, Some(1), None).is_some());
        list.not_run(b, Some("a failed"));
        assert_eq!(list.get(b).unwrap().state, RunState::NotRun);
        assert_eq!(
            list.get(b).unwrap().note.as_deref(),
            Some("Not run: a failed")
        );
        list.not_run(c, None);
        assert_eq!(list.get(c).unwrap().state, RunState::Stopped { secs: 0 });
        list.started(c, Some(5));
        assert!(list.of_terminal(5).is_none());
    }

    #[test]
    fn the_texts_of_a_row_and_of_the_terminals_last_line() {
        let start = Instant::now();
        let later = start + Duration::from_secs(72);
        assert_eq!(RunState::Running.text(later, start), "1m 12s");
        assert_eq!(
            RunState::Passed { secs: 8 }.text(later, start),
            "\u{2713} 8s"
        );
        assert_eq!(
            RunState::Failed { code: 101, secs: 8 }.text(later, start),
            "exit 101"
        );
        assert_eq!(RunState::Stopped { secs: 1 }.text(later, start), "stopped");
        assert_eq!(duration_text(3720), "1h 2m");
        assert_eq!(RunState::Running.end_line(), None);
        assert_eq!(
            RunState::Passed { secs: 8 }.end_line().unwrap(),
            "Task finished in 8s"
        );
        assert_eq!(
            RunState::Failed { code: 2, secs: 61 }.end_line().unwrap(),
            "Task failed with exit code 2 after 1m 1s"
        );
        assert_eq!(
            RunState::Stopped { secs: 1 }.end_line().unwrap(),
            "Task stopped"
        );
    }

    #[test]
    fn a_worktree_run_uses_the_same_relative_directory() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("api");
        let tree = dir.path().join("tree");
        std::fs::create_dir_all(folder.join("envs/dev")).unwrap();
        std::fs::create_dir_all(tree.join("envs")).unwrap();
        assert_eq!(dir_in_worktree(&folder, &folder, &tree), Some(tree.clone()));
        assert_eq!(
            dir_in_worktree(&folder, &folder.join("envs"), &tree),
            Some(tree.join("envs"))
        );
        // Added to the folder after the worktree was made.
        assert_eq!(
            dir_in_worktree(&folder, &folder.join("envs/dev"), &tree),
            None
        );
        // Not in the folder at all.
        assert_eq!(dir_in_worktree(&folder, dir.path(), &tree), None);
    }
}
