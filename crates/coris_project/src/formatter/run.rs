//! One short run of the project's formatter: the text on its input, the
//! result on its output. Whatever it does, the run ends in time and leaves
//! nothing of its process group behind (research R2, R3, R5).

use std::ffi::OsString;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use super::program::{self, Missing, Program};
use super::{Approved, Formatter, Target};
use crate::IgnoreRules;
use crate::doc::normalize;
use crate::worktree_setup::kill_group;

/// The most output taken; a file for the editor has 5 MiB at most.
const OUTPUT_LIMIT: u64 = 20 * 1024 * 1024;
const ERROR_LIMIT: u64 = 64 * 1024;
/// The most characters of a reason shown.
const REASON_LIMIT: usize = 200;
/// How often a run looks whether it is over or stopped.
const TICK: Duration = Duration::from_millis(3);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Formatted(String),
    /// Formatted already, or ignored by the project.
    Unchanged,
    /// Not a kind of file it formats, or turned off for it.
    NotHandled,
    /// Why, to show as it is.
    Failed(String),
    Stopped,
}

/// Ends a run from another thread.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// A run that may be made: its formatter was approved, and it and the file
/// are inside the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    formatter: Formatter,
    program: Program,
    dir: PathBuf,
    file: PathBuf,
    /// The project ignores the file, which the program would not notice.
    ignored: bool,
    ignore_files: Vec<PathBuf>,
}

/// The run of an approved formatter for `target`, or why there is none.
pub fn prepare(target: &Target, approved: &Approved) -> Result<Job, String> {
    let formatter = approved.config().formatter;
    let name = formatter.name();
    let program = program::find(target, formatter).map_err(|missing| match missing {
        Missing::NotInstalled => format!("{name} is not installed in this project"),
        Missing::Outside => format!("{name} is installed outside this folder"),
    })?;
    let dir = target.base.join(approved.config().dir());
    let up = || dir.ancestors().take_while(|d| d.starts_with(&target.base));
    let existing = |names: &[&str]| -> Vec<PathBuf> {
        up().flat_map(|d| names.iter().map(move |name| d.join(name)))
            .filter(|path| path.is_file())
            .collect()
    };
    let ignore_files = match formatter {
        Formatter::Prettier if program.major() < 3 => {
            let mut nearest = existing(&[".prettierignore"]);
            nearest.truncate(1);
            nearest
        }
        Formatter::Prettier => existing(&[".gitignore", ".prettierignore"]),
        Formatter::Oxfmt => existing(&[".prettierignore"]),
        Formatter::Biome => Vec::new(),
    };
    let ignored = formatter == Formatter::Oxfmt
        && target
            .file
            .strip_prefix(&target.base)
            .is_ok_and(|rel| IgnoreRules::new(&target.base).is_ignored(rel, false));
    Ok(Job {
        formatter,
        program,
        file: target.file.clone(),
        ignored,
        ignore_files,
        dir,
    })
}

/// `--flag=path`, for paths that are not UTF-8 as well.
fn joined(flag: &str, path: &Path) -> OsString {
    let mut arg = OsString::from(flag);
    arg.push("=");
    arg.push(path);
    arg
}

impl Job {
    fn args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![self.program.script.clone().into()];
        match self.formatter {
            Formatter::Prettier => {
                args.push("--ignore-unknown".into());
                for file in &self.ignore_files {
                    args.extend(["--ignore-path".into(), file.into()]);
                }
                args.extend(["--stdin-filepath".into(), self.file.clone().into()]);
            }
            Formatter::Biome => args.extend([
                "format".into(),
                "--colors=off".into(),
                joined("--stdin-file-path", &self.file),
            ]),
            Formatter::Oxfmt => {
                let ignore = self.ignore_files.iter();
                args.extend(ignore.map(|file| joined("--ignore-path", file)));
                args.push(joined("--stdin-filepath", &self.file));
            }
        }
        args
    }

    /// Formats `text`, as the editor holds it. Blocks until the program is
    /// done, `limit` is over or `stop` is set.
    pub fn run(
        &self,
        text: &str,
        env: &[(OsString, OsString)],
        limit: Duration,
        stop: &Stop,
    ) -> Outcome {
        if self.ignored || text.trim().is_empty() {
            return Outcome::Unchanged;
        }
        let name = self.formatter.name();
        let mut command = Command::new("node");
        command
            .args(self.args())
            .current_dir(&self.dir)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k, v)))
            .env("NO_COLOR", "1")
            .env_remove("FORCE_COLOR")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            command.process_group(0);
        }
        let deadline = Instant::now() + limit;
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Outcome::Failed(format!("{name} needs Node.js, which was not found"));
            }
            Err(e) => return Outcome::Failed(format!("{name} could not start: {e}")),
        };
        if let Some(mut stdin) = child.stdin.take() {
            let text = text.to_owned();
            // A program that ends early closes its input: not a failure.
            std::thread::spawn(move || stdin.write_all(text.as_bytes()));
        }
        let out = read(child.stdout.take(), OUTPUT_LIMIT);
        let errors = read(child.stderr.take(), ERROR_LIMIT);
        let ended = wait(&mut child, &out, &errors, deadline, stop);
        // Also after a normal end: what it started goes with it.
        kill_group(&mut child);
        let _ = child.wait();
        match ended {
            Ended::Done { code, out, errors } => self.outcome(text, code, &out, &errors),
            Ended::Late => Outcome::Failed(format!("{name} did not answer in time")),
            Ended::TooMuch => Outcome::Failed(format!("{name} printed too much")),
            Ended::Stopped => Outcome::Stopped,
        }
    }

    /// Reads the answer by exit code and output (research R3).
    fn outcome(&self, text: &str, code: Option<i32>, out: &[u8], errors: &[u8]) -> Outcome {
        let errors = String::from_utf8_lossy(errors);
        let failed = || {
            let name = self.formatter.name();
            Outcome::Failed(match reason(self.formatter, &errors, &self.file) {
                Some(reason) => format!("{name}: {reason}"),
                None => format!("{name} failed"),
            })
        };
        let Ok(out) = std::str::from_utf8(out) else {
            return failed();
        };
        let (new, _) = normalize(out);
        match (self.formatter, code) {
            (Formatter::Prettier, Some(0)) if new.is_empty() => Outcome::NotHandled,
            (_, Some(0)) if new.is_empty() => failed(),
            (_, Some(0)) if new == text => Outcome::Unchanged,
            (_, Some(0)) => Outcome::Formatted(new),
            // Biome 1 says the same for an ignored file: one of its own kinds
            // is taken as that, so an ignored file is never changed.
            (Formatter::Biome, Some(1)) if new == text => {
                match self.program.major() < 2 && self.formatter.handles(&self.file) {
                    true => Outcome::Unchanged,
                    false => Outcome::NotHandled,
                }
            }
            (Formatter::Oxfmt, Some(1)) if errors.contains("Unsupported file type") => {
                Outcome::NotHandled
            }
            _ => failed(),
        }
    }
}

enum Ended {
    Done {
        code: Option<i32>,
        out: Vec<u8>,
        errors: Vec<u8>,
    },
    Late,
    TooMuch,
    Stopped,
}

/// Reads one output in a thread, up to a byte more than `limit`.
fn read(from: Option<impl Read + Send + 'static>, limit: u64) -> Receiver<Vec<u8>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut from) = from {
            let _ = from.by_ref().take(limit + 1).read_to_end(&mut bytes);
            // The rest is dropped, so the program is not held up by it.
            let _ = std::io::copy(&mut from, &mut std::io::sink());
        }
        let _ = tx.send(bytes);
    });
    rx
}

/// Waits for the end of the program and of its output, which something it
/// started may hold open.
fn wait(
    child: &mut Child,
    out: &Receiver<Vec<u8>>,
    errors: &Receiver<Vec<u8>>,
    deadline: Instant,
    stop: &Stop,
) -> Ended {
    let (mut status, mut out_read, mut errors_read) = (None, None, None);
    loop {
        if stop.is_set() {
            return Ended::Stopped;
        }
        if Instant::now() >= deadline {
            return Ended::Late;
        }
        if status.is_none() {
            status = child.try_wait().ok().flatten();
        }
        let mut waited = false;
        for (from, to) in [(out, &mut out_read), (errors, &mut errors_read)] {
            if to.is_none() && !waited {
                waited = true;
                match from.recv_timeout(TICK) {
                    Ok(bytes) => *to = Some(bytes),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => *to = Some(Vec::new()),
                }
            }
        }
        match (status, &out_read, &errors_read) {
            (Some(_), Some(out), Some(_)) if out.len() as u64 > OUTPUT_LIMIT => {
                return Ended::TooMuch;
            }
            (Some(status), Some(_), Some(_)) => {
                return Ended::Done {
                    code: status.code(),
                    out: out_read.unwrap_or_default(),
                    errors: errors_read.unwrap_or_default(),
                };
            }
            (None, Some(_), Some(_)) => std::thread::sleep(TICK),
            _ => {}
        }
    }
}

/// The first line that says something, as plain text.
fn reason(formatter: Formatter, errors: &str, file: &Path) -> Option<String> {
    let file = file.to_string_lossy();
    let mut lines = errors.lines().map(str::trim).filter(|l| !l.is_empty());
    let (message, place) = match formatter {
        Formatter::Prettier => {
            let line = lines.next()?;
            let line = line.strip_prefix("[error]").unwrap_or(line).trim_start();
            let line = line
                .strip_prefix(&*file)
                .map_or(line, |l| l.trim_start_matches(':').trim_start());
            let line = ["SyntaxError: ", "Error: "]
                .iter()
                .find_map(|kind| line.strip_prefix(kind))
                .unwrap_or(line);
            (line.to_owned(), None)
        }
        Formatter::Biome | Formatter::Oxfmt => {
            let marked = |line: &str| {
                let rest = line.strip_prefix('×').or(line.strip_prefix("x "));
                rest.map(|rest| rest.trim_start().to_owned())
            };
            let all: Vec<&str> = lines.collect();
            let message = all.iter().find_map(|line| marked(line));
            // oxfmt gives the path from the folder it runs in.
            let name = file.rsplit(std::path::MAIN_SEPARATOR).next()?;
            let place = all.iter().find_map(|line| {
                let after = line.split_once(name)?.1.strip_prefix(':')?;
                position(after)
            });
            (message.or_else(|| Some((*all.first()?).to_owned()))?, place)
        }
    };
    let plain: String = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut plain: String = plain.trim().to_owned();
    if plain.chars().count() > REASON_LIMIT {
        plain = plain.chars().take(REASON_LIMIT - 1).collect::<String>() + "\u{2026}";
    }
    if let Some((line, column)) = place {
        plain = format!("{plain} ({line}:{column})");
    }
    (!plain.is_empty()).then_some(plain)
}

/// `2:1` at the start of what follows a path.
fn position(text: &str) -> Option<(u32, u32)> {
    let mut numbers = text.split(|c: char| !c.is_ascii_digit());
    let line = numbers.next()?.parse().ok()?;
    let column = numbers.next()?.parse().ok()?;
    Some((line, column))
}

#[cfg(test)]
mod tests;
