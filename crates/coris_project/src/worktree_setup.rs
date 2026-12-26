//! Setting up a new worktree (`065` US1): the steps of a folder's
//! `[setup]`, their states, and the run of one command. The caller decides
//! whether commands may run (a trusted folder, approved commands); this
//! module runs what it is given.

use std::ffi::OsString;
use std::io::Read as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::worktree_config::{WorktreeConfig, copy_path};

/// The most of a step's output kept: its end.
pub const LOG_LIMIT: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepKind {
    /// All of `[setup].copy` at once.
    Copy(Vec<String>),
    Run(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepState {
    Pending,
    Running,
    Done,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    pub state: StepState,
    /// What the step printed or why it failed.
    pub log: String,
}

impl Step {
    /// "copied .env, web/.env.local", or the command.
    pub fn line(&self) -> String {
        match &self.kind {
            StepKind::Copy(paths) if self.state == StepState::Done => {
                format!("copied {}", paths.join(", "))
            }
            StepKind::Copy(paths) => format!("copy {}", paths.join(", ")),
            StepKind::Run(command) => command.clone(),
        }
    }
}

/// The setup of one worktree, step by step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    pub steps: Vec<Step>,
    /// The setup commands were left out: the folder is not trusted, or the
    /// user did not approve them (US1.5).
    pub commands_skipped: bool,
}

impl Setup {
    /// The steps of `config`; its commands only when `commands` allows.
    pub fn new(config: &WorktreeConfig, commands: bool) -> Self {
        let mut steps = Vec::new();
        if !config.copy.is_empty() {
            steps.push(StepKind::Copy(config.copy.clone()));
        }
        if commands {
            steps.extend(config.setup.iter().cloned().map(StepKind::Run));
        }
        Self {
            steps: steps
                .into_iter()
                .map(|kind| Step {
                    kind,
                    state: StepState::Pending,
                    log: String::new(),
                })
                .collect(),
            commands_skipped: !commands && !config.setup.is_empty(),
        }
    }

    /// The next step to run, now marked running; `None` while one runs or
    /// failed, or when all are through.
    pub fn start_next(&mut self) -> Option<(usize, StepKind)> {
        if self
            .steps
            .iter()
            .any(|s| matches!(s.state, StepState::Running | StepState::Failed))
        {
            return None;
        }
        let ix = self
            .steps
            .iter()
            .position(|s| s.state == StepState::Pending)?;
        self.steps[ix].state = StepState::Running;
        Some((ix, self.steps[ix].kind.clone()))
    }

    pub fn finish(&mut self, ix: usize, result: Result<String, String>) {
        if let Some(step) = self.steps.get_mut(ix) {
            (step.state, step.log) = match result {
                Ok(log) => (StepState::Done, log),
                Err(log) => (StepState::Failed, log),
            };
        }
    }

    /// Retry: the failed step runs again.
    pub fn retry(&mut self, ix: usize) {
        if let Some(step) = self
            .steps
            .get_mut(ix)
            .filter(|s| s.state == StepState::Failed)
        {
            step.state = StepState::Pending;
            step.log.clear();
        }
    }

    /// Skip: setup goes on without the failed step.
    pub fn skip(&mut self, ix: usize) {
        if let Some(step) = self
            .steps
            .get_mut(ix)
            .filter(|s| s.state == StepState::Failed)
        {
            step.state = StepState::Skipped;
        }
    }

    pub fn failed(&self) -> Option<usize> {
        self.steps.iter().position(|s| s.state == StepState::Failed)
    }

    /// Every step done or skipped: the first message may go.
    pub fn is_done(&self) -> bool {
        self.steps
            .iter()
            .all(|s| matches!(s.state, StepState::Done | StepState::Skipped))
    }

    /// Every step was done, and no command was left out.
    pub fn is_complete(&self) -> bool {
        !self.commands_skipped && self.steps.iter().all(|s| s.state == StepState::Done)
    }

    /// "step <i> of <n>": the step running or failed, else the last.
    pub fn position(&self) -> (usize, usize) {
        let at = self
            .steps
            .iter()
            .position(|s| matches!(s.state, StepState::Running | StepState::Failed))
            .unwrap_or(self.steps.len().saturating_sub(1));
        (at + 1, self.steps.len())
    }
}

/// Copies the paths into the worktree; the first refusal fails the step.
pub fn copy_step(main: &Path, worktree: &Path, paths: &[String]) -> Result<String, String> {
    let mut log = String::new();
    for path in paths {
        copy_path(main, worktree, path)?;
        log.push_str(&format!("copied {path}\n"));
    }
    Ok(log)
}

/// One command of a setup, running (research R4).
pub struct CommandRun {
    child: Arc<Mutex<Child>>,
    log: Arc<Mutex<String>>,
    readers: Vec<std::thread::JoinHandle<()>>,
}

/// Ends a [`CommandRun`] from another thread.
#[derive(Clone)]
pub struct Stopper(Arc<Mutex<Child>>);

impl Stopper {
    pub fn stop(&self) {
        if let Ok(mut child) = self.0.lock() {
            // The whole group: what the shell started holds the output open.
            kill_group(&mut child);
        }
    }
}

/// Ends a child that leads its own process group, with all of the group.
pub(crate) fn kill_group(child: &mut Child) {
    #[cfg(unix)]
    {
        use nix::sys::signal::{Signal, killpg};
        use nix::unistd::Pid;
        let _ = killpg(Pid::from_raw(child.id() as i32), Signal::SIGKILL);
    }
    let _ = child.kill();
}

impl CommandRun {
    /// Starts `command` through the platform's shell in `dir`, with `env`
    /// over the inherited environment and no input, in its own process
    /// group, so stopping it stops what it started.
    pub fn start(command: &str, dir: &Path, env: &[(OsString, OsString)]) -> std::io::Result<Self> {
        let mut shell = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.arg("/C");
            c
        } else {
            // By path: the login `PATH` given in `env` may not hold it.
            let mut c = Command::new("/bin/sh");
            c.arg("-c");
            c
        };
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            shell.process_group(0);
        }
        let mut child = shell
            .arg(command)
            .current_dir(dir)
            .envs(env.iter().cloned())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let log = Arc::new(Mutex::new(String::new()));
        let mut readers = Vec::new();
        let outputs: [Option<Box<dyn std::io::Read + Send>>; 2] = [
            child
                .stdout
                .take()
                .map(|o| Box::new(o) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|o| Box::new(o) as Box<dyn std::io::Read + Send>),
        ];
        for mut out in outputs.into_iter().flatten() {
            let log = log.clone();
            readers.push(std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = out.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    if let Ok(mut log) = log.lock() {
                        log.push_str(&String::from_utf8_lossy(&buf[..n]));
                        if log.len() > LOG_LIMIT {
                            let mut cut = log.len() - LOG_LIMIT;
                            while !log.is_char_boundary(cut) {
                                cut += 1;
                            }
                            log.drain(..cut);
                        }
                    }
                }
            }));
        }
        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            log,
            readers,
        })
    }

    pub fn stopper(&self) -> Stopper {
        Stopper(self.child.clone())
    }

    /// The output so far.
    pub fn log(&self) -> String {
        self.log.lock().map(|l| l.clone()).unwrap_or_default()
    }

    /// Waits for the end: the output, as an error unless it exited with 0.
    pub fn wait(self) -> Result<String, String> {
        let status = loop {
            let done = self.child.lock().map(|mut c| c.try_wait());
            match done {
                Ok(Ok(Some(status))) => break Some(status),
                Ok(Ok(None)) => std::thread::sleep(Duration::from_millis(30)),
                _ => break None,
            }
        };
        for reader in self.readers {
            let _ = reader.join();
        }
        let log = self.log.lock().map(|l| l.clone()).unwrap_or_default();
        match status {
            Some(status) if status.success() => Ok(log),
            Some(status) => Err(match status.code() {
                Some(code) => format!("{log}\nexited with code {code}"),
                None => format!("{log}\nstopped"),
            }),
            None => Err(format!("{log}\ncould not be waited for")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> WorktreeConfig {
        WorktreeConfig {
            copy: vec![".env".into()],
            setup: vec!["one".into(), "two".into()],
            run: Vec::new(),
        }
    }

    #[test]
    fn steps_run_in_order_and_a_failure_waits_for_retry_or_skip() {
        let mut setup = Setup::new(&config(), true);
        assert_eq!(setup.steps.len(), 3);
        let (ix, kind) = setup.start_next().unwrap();
        assert_eq!((ix, kind), (0, StepKind::Copy(vec![".env".into()])));
        assert_eq!(setup.start_next(), None, "one at a time");
        setup.finish(0, Ok(String::new()));
        assert_eq!(setup.steps[0].line(), "copied .env");
        let (ix, _) = setup.start_next().unwrap();
        assert_eq!(setup.position(), (2, 3));
        setup.finish(ix, Err("boom".into()));
        assert_eq!(setup.failed(), Some(1));
        assert_eq!(setup.start_next(), None, "a failure stops setup");
        setup.retry(1);
        assert_eq!(setup.start_next().map(|(i, _)| i), Some(1));
        setup.finish(1, Err("boom".into()));
        setup.skip(1);
        assert_eq!(setup.start_next().map(|(i, _)| i), Some(2));
        setup.finish(2, Ok(String::new()));
        assert!(setup.is_done());
        assert_eq!(setup.start_next(), None);
        assert!(!setup.is_complete(), "a step was skipped");
        for step in &mut setup.steps {
            step.state = StepState::Done;
        }
        assert!(setup.is_complete());
    }

    #[test]
    fn without_permission_only_the_copy_is_set_up() {
        let setup = Setup::new(&config(), false);
        assert_eq!(setup.steps.len(), 1);
        assert!(setup.commands_skipped);
        let none = Setup::new(&WorktreeConfig::default(), false);
        assert!(none.is_done() && !none.commands_skipped);
    }

    #[cfg(unix)]
    #[test]
    fn a_command_runs_in_the_worktree_with_the_environment() {
        let dir = tempfile::tempdir().unwrap();
        let env = [(OsString::from("CORIS_TEST"), OsString::from("yes"))];
        let run = CommandRun::start(
            "echo $CORIS_TEST > marker; echo out; echo err >&2",
            dir.path(),
            &env,
        )
        .unwrap();
        let log = run.wait().unwrap();
        assert!(log.contains("out") && log.contains("err"), "{log:?}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("marker")).unwrap(),
            "yes\n"
        );
        let failed = CommandRun::start("exit 3", dir.path(), &[]).unwrap().wait();
        assert!(failed.unwrap_err().contains("code 3"));
    }

    #[cfg(unix)]
    #[test]
    fn stop_ends_a_command_that_waits() {
        let dir = tempfile::tempdir().unwrap();
        let run = CommandRun::start("sleep 30", dir.path(), &[]).unwrap();
        let stop = run.stopper();
        let started = std::time::Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            stop.stop();
        });
        assert!(run.wait().is_err());
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// The shell waits for a process of its own, which holds the output open.
    #[cfg(unix)]
    #[test]
    fn stop_ends_what_the_command_started() {
        let dir = tempfile::tempdir().unwrap();
        let run = CommandRun::start("sleep 15; true", dir.path(), &[]).unwrap();
        let stop = run.stopper();
        let started = std::time::Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            stop.stop();
        });
        assert!(run.wait().is_err());
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn copy_step_logs_each_path() {
        let dir = tempfile::tempdir().unwrap();
        let (main, tree) = (dir.path().join("m"), dir.path().join("t"));
        std::fs::create_dir_all(&main).unwrap();
        std::fs::write(main.join(".env"), "x").unwrap();
        let log = copy_step(&main, &tree, &[".env".into()]).unwrap();
        assert_eq!(log, "copied .env\n");
        assert!(copy_step(&main, &tree, &["nope".into()]).is_err());
    }
}
