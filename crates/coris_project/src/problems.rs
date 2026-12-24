//! Problems in the output of a task (`specs/076-task-problems`): a
//! [`Reader`] takes the bytes the program wrote, reads them with
//! [`Matcher`]s, and says what to add to the list and what to replace.
//!
//! It runs beside the terminal, on a thread of its own, and never reads more
//! than the disk's list of names.

mod builtin;
mod filter;
pub(crate) mod lines;
mod matcher;

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

pub use filter::Filter;
pub use matcher::Matcher;

use lines::Lines;
use matcher::{Base, Parts, Progress};

/// Problems kept of one run.
pub const MAX_PROBLEMS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    Error,
    Warning,
    Information,
}

impl Severity {
    fn of(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "error" | "e" | "fatal" | "fatal error" => Some(Self::Error),
            "warning" | "warn" | "w" => Some(Self::Warning),
            "info" | "information" | "i" | "note" | "hint" => Some(Self::Information),
            _ => None,
        }
    }
}

/// A problem a line of output told. Lines and columns count from 1.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Problem {
    pub path: PathBuf,
    pub line: u32,
    pub column: Option<u32>,
    pub end: Option<(u32, u32)>,
    pub severity: Severity,
    pub message: String,
    pub code: Option<String>,
}

/// What changed in the run's list, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    Add(Vec<Problem>),
    /// A round ended: this is the whole list now.
    Replace(Vec<Problem>),
    /// There are more than [`MAX_PROBLEMS`]; the first are kept.
    More,
    /// A watcher finished a round: what waits for it may go on.
    Ready,
}

struct Reading {
    matcher: Matcher,
    progress: Progress,
    /// What the round under way found.
    round: Option<Vec<Problem>>,
}

/// Reads the output of one run.
pub struct Reader {
    lines: Lines,
    readings: Vec<Reading>,
    places: Places,
    /// What the list holds, each with the matcher that found it.
    listed: Vec<(usize, Problem)>,
    known: HashSet<Problem>,
    more: bool,
}

impl Reader {
    /// `root` is the folder, or the worktree, whose files count; `dir` is
    /// where the task runs.
    pub fn new(matchers: Vec<Matcher>, root: &Path, dir: &Path) -> Self {
        let reading = |matcher| Reading {
            matcher,
            progress: Progress::default(),
            round: None,
        };
        Self {
            lines: Lines::default(),
            readings: matchers.into_iter().map(reading).collect(),
            places: Places::new(root, dir),
            listed: Vec::new(),
            known: HashSet::new(),
            more: false,
        }
    }

    /// Reads more output, cut anywhere.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Update> {
        let mut lines = std::mem::take(&mut self.lines);
        let mut updates = Vec::new();
        lines.feed(bytes, |line| self.line(line, &mut updates));
        self.lines = lines;
        updates
    }

    /// The output ended.
    pub fn finish(&mut self) -> Vec<Update> {
        let mut lines = std::mem::take(&mut self.lines);
        let mut updates = Vec::new();
        lines.finish(|line| self.line(line, &mut updates));
        updates
    }

    /// Some output is missing here.
    pub fn gap(&mut self) {
        self.lines.gap();
        for reading in &mut self.readings {
            reading.progress = Progress::default();
        }
    }

    fn line(&mut self, line: &str, updates: &mut Vec<Update>) {
        for at in 0..self.readings.len() {
            let reading = &mut self.readings[at];
            if reading.matcher.begins(line) {
                reading.round = Some(Vec::new());
                reading.progress = Progress::default();
                return;
            }
            if reading.matcher.ends(line) {
                if let Some(round) = reading.round.take() {
                    self.replace(at, round, updates);
                }
                updates.push(Update::Ready);
                return;
            }
            let Some(parts) = reading.matcher.line(&mut reading.progress, line) else {
                continue;
            };
            let Some(problem) = self.places.problem(parts, &reading.matcher.base) else {
                continue;
            };
            self.found(at, problem, updates);
            // The line is told: the others start anew.
            for (other, reading) in self.readings.iter_mut().enumerate() {
                if other != at {
                    reading.progress = Progress::default();
                }
            }
            return;
        }
    }

    fn found(&mut self, at: usize, problem: Problem, updates: &mut Vec<Update>) {
        if let Some(round) = &mut self.readings[at].round
            && round.len() <= MAX_PROBLEMS
            && !round.contains(&problem)
        {
            round.push(problem.clone());
        }
        if self.known.contains(&problem) {
            return;
        }
        if self.listed.len() >= MAX_PROBLEMS {
            if !std::mem::replace(&mut self.more, true) {
                updates.push(Update::More);
            }
            return;
        }
        self.known.insert(problem.clone());
        self.listed.push((at, problem.clone()));
        match updates.last_mut() {
            Some(Update::Add(added)) => added.push(problem),
            _ => updates.push(Update::Add(vec![problem])),
        }
    }

    /// The round of matcher `at` ended: what it did not find again goes.
    fn replace(&mut self, at: usize, round: Vec<Problem>, updates: &mut Vec<Update>) {
        self.listed.retain(|(by, _)| *by != at);
        self.listed.extend(round.into_iter().map(|p| (at, p)));
        self.more = self.listed.len() > MAX_PROBLEMS;
        self.listed.truncate(MAX_PROBLEMS);
        self.known = self.listed.iter().map(|(_, p)| p.clone()).collect();
        let all = self.listed.iter().map(|(_, p)| p.clone()).collect();
        updates.push(Update::Replace(all));
        if self.more {
            updates.push(Update::More);
        }
    }
}

/// Finds the files that a tool names.
struct Places {
    root: PathBuf,
    /// The folder's real path: tools print it where the folder is opened
    /// through a link.
    real: PathBuf,
    dir: PathBuf,
    found: HashMap<(String, Base), PathBuf>,
}

/// Folders outside the workspace where tools keep the code of dependencies.
const DEPENDENCIES: [[&str; 2]; 4] = [
    [".cargo", "registry"],
    [".cargo", "git"],
    [".rustup", "toolchains"],
    ["pkg", "mod"],
];

impl Places {
    fn new(root: &Path, dir: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            real: std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            dir: dir.to_path_buf(),
            found: HashMap::new(),
        }
    }

    fn problem(&mut self, parts: Parts, base: &Base) -> Option<Problem> {
        let (file, line) = (parts.file?, parts.line.filter(|l| *l > 0)?);
        Some(Problem {
            path: self.file(file, base)?,
            line,
            column: parts.column.filter(|c| *c > 0),
            end: parts
                .end
                .filter(|end| *end > (line, parts.column.unwrap_or(1))),
            severity: parts.severity.unwrap_or(Severity::Error),
            message: parts.message?,
            code: parts.code,
        })
    }

    fn file(&mut self, name: String, base: &Base) -> Option<PathBuf> {
        let key = (name, base.clone());
        if let Some(path) = self.found.get(&key) {
            return Some(path.clone());
        }
        let name = Path::new(&key.0);
        let path = match base {
            _ if name.is_absolute() => self.counts(name),
            Base::Near => (self.dir.ancestors()).find_map(|dir| self.counts(&dir.join(name))),
            Base::Absolute => None,
            Base::Folder(folder) => self.counts(&folder.join(name)),
        }?;
        self.found.insert(key, path.clone());
        Some(path)
    }

    /// `path` as the folder names it, when it is a file that counts.
    fn counts(&self, path: &Path) -> Option<PathBuf> {
        let path = plain(path);
        let path = match path.strip_prefix(&self.real) {
            Ok(inside) => self.root.join(inside),
            Err(_) => path,
        };
        let parts: Vec<_> = path.iter().collect();
        let dependency = || {
            parts.windows(2).any(|two| {
                DEPENDENCIES
                    .iter()
                    .any(|d| two[0] == d[0] && two[1] == d[1])
            })
        };
        ((path.starts_with(&self.root) || dependency()) && path.is_file()).then_some(path)
    }
}

/// `path` without `.` and `..`.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

#[cfg(test)]
mod tests;
