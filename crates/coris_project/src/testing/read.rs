//! A run's output as events: the text of `cargo test` (`077` research R6),
//! and what Coris's reporters write from Vitest and Jest (R7).

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use regex::Regex;
use serde_json::Value;

use super::{FolderTests, State, TargetKind, TestCommand, TestId, Tool};
use crate::problems::lines::Lines;

const MAX_MESSAGE: usize = 8 * 1024;
const MAX_VALUE: usize = 4 * 1024;

/// A line of a file in the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub file: Arc<Path>,
    /// From 1.
    pub line: u32,
}

/// Why a test failed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    pub expected: Option<String>,
    pub actual: Option<String>,
    /// Where, when it is in the folder.
    pub place: Option<Place>,
}

impl Failure {
    /// In one line, for the end of a line of code.
    pub fn line(&self) -> String {
        let short = |v: &Option<String>| {
            v.as_ref()
                .filter(|v| v.len() <= 60 && !v.contains('\n'))
                .cloned()
        };
        if let (Some(expected), Some(actual)) = (short(&self.expected), short(&self.actual)) {
            return format!("expected {expected}, got {actual}");
        }
        let line = self.message.lines().find(|l| !l.trim().is_empty());
        line.unwrap_or("failed").trim().to_owned()
    }

    /// All of it, for the agent.
    pub fn reason(&self) -> String {
        let message = self.message.trim();
        let (Some(expected), Some(actual)) = (&self.expected, &self.actual) else {
            return message.to_owned();
        };
        let line = self.line();
        if !line.starts_with("expected ") {
            return format!("{message}\nexpected: {expected}\nactual: {actual}");
        }
        // What a tool says of any comparison adds nothing to the values.
        let plain = message == "assertion `left == right` failed"
            || (message.contains(expected.as_str()) && message.contains(actual.as_str()));
        if message.is_empty() || (plain && !message.contains('\n')) {
            line
        } else if message.contains('\n') {
            format!("{message}\n{line}")
        } else {
            format!("{message} \u{b7} {line}")
        }
    }
}

/// How many tests ended in each way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Sums {
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
}

impl Sums {
    pub fn all(self) -> usize {
        self.passed + self.failed + self.skipped
    }

    pub fn add(&mut self, state: State) {
        match state {
            State::Passed => self.passed += 1,
            State::Failed => self.failed += 1,
            State::Skipped => self.skipped += 1,
            State::NotRun | State::Running => {}
        }
    }
}

/// A program or file under test, and the names of a test in it, as the tool
/// gives them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Told {
    pub target: TestId,
    pub file: Arc<Path>,
    pub names: Vec<String>,
}

/// What a run told; for [`super::Results::apply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event(pub(super) Kind);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Kind {
    /// A target begins, all of whose tests end one after another.
    Began(Told),
    Started(Told),
    Ended {
        test: Told,
        state: State,
        time: Option<Duration>,
        failure: Option<Failure>,
    },
    /// Why a test that ended failed.
    Reason(Told, Failure),
    /// A target is over.
    Finished(Told, Duration),
    /// The tool's own sums, and those of the results read.
    Sums {
        told: Sums,
        read: Sums,
    },
    DidNotBuild,
    /// The target's program ended before its tests did; `test` when the tool
    /// says which ended it, `left` when only so many have no result.
    ProgramEnded {
        target: Told,
        test: Option<Vec<String>>,
        left: usize,
    },
    /// A file whose tests could not be loaded.
    FileFailed(Told, Failure),
    /// Some output is missing.
    Gap,
}

/// Reads the output of one command.
pub struct Reader {
    lines: Lines,
    reading: Reading,
}

enum Reading {
    Cargo(Box<Cargo>),
    Script(Box<Script>),
}

impl Reader {
    pub fn new(folder: &FolderTests, command: &TestCommand) -> Self {
        match command.tool {
            Tool::Cargo => Self {
                lines: Lines::default(),
                reading: Reading::Cargo(Box::new(Cargo::new(folder, command))),
            },
            Tool::Vitest | Tool::Jest => Self {
                lines: Lines::with_own(),
                reading: Reading::Script(Box::new(Script::new(folder, command))),
            },
        }
    }

    /// Reads more output, cut anywhere.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Event> {
        let mut out = Vec::new();
        match &mut self.reading {
            Reading::Cargo(cargo) => self.lines.feed(bytes, |line| cargo.line(line, &mut out)),
            Reading::Script(script) => {
                self.lines.feed(bytes, |_| {});
                for told in self.lines.take_own() {
                    script.told(&told, &mut out);
                }
            }
        }
        out.into_iter().map(Event).collect()
    }

    /// Some output is missing here.
    pub fn gap(&mut self) -> Vec<Event> {
        self.lines.gap();
        vec![Event(Kind::Gap)]
    }

    /// The output ended by itself.
    pub fn finish(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        match &mut self.reading {
            Reading::Cargo(cargo) => {
                self.lines.finish(|line| cargo.line(line, &mut out));
                cargo.target_over(&mut out);
            }
            Reading::Script(script) => {
                let read = script.read;
                out.extend((script.sums.take()).map(|told| Kind::Sums { told, read }));
            }
        }
        out.into_iter().map(Event).collect()
    }
}

fn cut(text: &mut String, max: usize) {
    if text.len() > max {
        let mut at = max;
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
        text.push('\u{2026}');
    }
}

impl Failure {
    fn tidy(mut self) -> Self {
        self.message = self.message.trim_end().to_owned();
        cut(&mut self.message, MAX_MESSAGE);
        for value in [&mut self.expected, &mut self.actual].into_iter().flatten() {
            value.truncate(value.trim_end().len());
            cut(value, MAX_VALUE);
        }
        self
    }
}

/// Finds the lines that a tool names, when they are in the folder.
struct Places {
    root: PathBuf,
    /// Tools print the real path where a folder is opened through a link.
    real: PathBuf,
    base: PathBuf,
}

impl Places {
    fn new(root: &Path, base: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            real: std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            base: base.to_path_buf(),
        }
    }

    /// `path` as the folder names it.
    fn file(&self, path: &str) -> Option<PathBuf> {
        let path = super::plain(&self.base.join(path));
        let path = match path.strip_prefix(&self.real) {
            Ok(inside) => self.root.join(inside),
            Err(_) => path,
        };
        path.starts_with(&self.root).then_some(path)
    }

    fn place(&self, path: &str, line: u32) -> Option<Place> {
        let file = self.file(path).filter(|f| line > 0 && f.is_file())?;
        Some(Place {
            file: file.into(),
            line,
        })
    }
}

fn expression(cell: &'static str) -> Regex {
    // Fixed text, and every one is used by the tests.
    Regex::new(cell).expect("a pattern of ours")
}

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| expression($text));
    };
}

pattern!(
    RUNNING,
    r"^\s*Running (?:unittests )?(.+?) \((?:.*[/\\])?([^/\\]+)-[0-9a-f]{16}(?:\.exe)?\)$"
);
pattern!(COUNT, r"^running (\d+) tests?$");
pattern!(
    RESULT,
    r"^test (.+?)(?: - should panic)? \.\.\.(?: (ok|FAILED|ignored)(?:, .*)?)?$"
);
pattern!(
    SUMMARY,
    r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; \d+ filtered out; finished in ([\d.]+)s$"
);
pattern!(
    OVERFLOW,
    r"^thread '(.+)'(?: \(\d+\))? has overflowed its stack$"
);
pattern!(HEADER, r"^---- (.+) std(?:out|err) ----$");
pattern!(
    PANIC,
    r"^thread '(.*)'(?: \(\d+\))? panicked at (.+):(\d+):\d+:$"
);
pattern!(
    NO_PANIC,
    r"^note: test did not panic as expected(?: at (.+):(\d+):\d+)?$"
);

/// A target of the command, as Cargo names it.
struct Candidate {
    id: TestId,
    package: String,
    program: String,
    /// From the package's directory.
    path: PathBuf,
    file: Arc<Path>,
    used: bool,
}

#[derive(Default, PartialEq, Eq)]
enum Phase {
    /// Building, or between two targets.
    #[default]
    Between,
    /// From "running 3 tests" on.
    Results,
    /// The output of the tests that failed.
    Reasons,
    /// Their names, once more.
    Names,
}

struct Cargo {
    candidates: Vec<Candidate>,
    /// The packages of the command: directory and what its ids have.
    packages: Vec<(PathBuf, TestId)>,
    places: Places,
    phase: Phase,
    target: Option<Told>,
    began: bool,
    /// How many the target said it runs.
    count: usize,
    read: Sums,
    failed: Vec<String>,
    /// How many of them were named again.
    named: usize,
    /// Test programs that a test started and that write to the same output.
    inside: usize,
    /// A test whose line has no result yet.
    waits: Option<String>,
    overflowed: Option<String>,
    reason: Option<Reason>,
}

/// What a failed test wrote, as far as it says why.
struct Reason {
    test: String,
    /// The last panic of the test's own thread, and of any other.
    own: Option<Failure>,
    other: Option<Failure>,
    /// `Error: …`, of a test that returned one.
    error: Option<Failure>,
    open: Option<Open>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Own(Part),
    Other(Part),
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Message,
    Left,
    Right,
}

impl Cargo {
    fn new(folder: &FolderTests, command: &TestCommand) -> Self {
        let mut candidates = Vec::new();
        let mut packages: Vec<(PathBuf, TestId)> = Vec::new();
        for id in &command.targets {
            let (Some(package), Some(target)) = (folder.package(id), folder.target(id)) else {
                continue;
            };
            let path = target.file.strip_prefix(&package.dir);
            candidates.push(Candidate {
                id: id.clone(),
                package: package.name.clone(),
                program: target.program.clone(),
                path: path.unwrap_or(&target.file).to_path_buf(),
                file: target.file.clone(),
                used: false,
            });
            if !packages.iter().any(|(dir, _)| *dir == package.dir) {
                packages.push((package.dir.clone(), id.clone()));
            }
        }
        // The order in which Cargo runs them.
        candidates.sort_by(|a, b| a.package.cmp(&b.package));
        let base = (command.targets.first()).and_then(|id| folder.package(id));
        let base = base.map_or(command.dir.as_path(), |p| &p.base);
        Self {
            candidates,
            packages,
            places: Places::new(&folder.root, base),
            phase: Phase::Between,
            target: None,
            began: false,
            count: 0,
            read: Sums::default(),
            failed: Vec::new(),
            named: 0,
            inside: 0,
            waits: None,
            overflowed: None,
            reason: None,
        }
    }

    /// The target of "Running tests/refunds.rs (…/refunds-…)". Cargo does
    /// not name its package: of two that look the same, the next is meant.
    fn target(&mut self, path: &str, program: &str) -> Option<Told> {
        let path = Path::new(path);
        let same = |c: &&mut Candidate| c.program == program && c.path == path && !c.used;
        if let Some(found) = self.candidates.iter_mut().find(same) {
            found.used = true;
            return Some(Told {
                target: found.id.clone(),
                file: found.file.clone(),
                names: Vec::new(),
            });
        }
        // One nobody found.
        let (dir, id) = (self.packages.iter()).find(|(dir, _)| dir.join(path).is_file())?;
        let kind = match path.iter().next() {
            Some(first) if first == "tests" => TargetKind::Test(program.to_owned()),
            _ if path.ends_with("src/lib.rs") => TargetKind::Lib,
            _ => TargetKind::Bin(program.to_owned()),
        };
        Some(Told {
            target: TestId {
                target: kind,
                ..id.clone()
            },
            file: dir.join(path).into(),
            names: Vec::new(),
        })
    }

    fn told(&self, name: &str) -> Option<Told> {
        Some(Told {
            names: name.split("::").map(str::to_owned).collect(),
            ..self.target.clone()?
        })
    }

    fn line(&mut self, line: &str, out: &mut Vec<Kind>) {
        // What a failed test wrote may look like anything.
        if self.phase != Phase::Reasons {
            if let Some(found) = RUNNING.captures(line) {
                self.target_over(out);
                self.target = self.target(&found[1], &found[2]);
                self.began = true;
                return;
            }
            if line.starts_with("error: test failed") || line.contains("process didn't exit suc") {
                self.target_over(out);
                return;
            }
        }
        match self.phase {
            Phase::Between => {
                if let Some(count) = COUNT.captures(line) {
                    if self.target.is_some() {
                        self.phase = Phase::Results;
                        self.count = count[1].parse().unwrap_or_default();
                        out.extend(self.target.clone().map(Kind::Began));
                    }
                } else if line.starts_with("error: could not compile") && !self.began {
                    self.began = true;
                    out.push(Kind::DidNotBuild);
                }
            }
            Phase::Results => self.result(line, out),
            Phase::Reasons => self.reason_line(line, out),
            Phase::Names => {
                if self.named == self.failed.len() && self.summary(line, out) {
                    return;
                }
                let named = line
                    .strip_prefix("    ")
                    .is_some_and(|n| self.failed.iter().any(|f| f == n));
                self.named += usize::from(named);
                if !named && !line.is_empty() {
                    // It was a test that wrote "failures:".
                    self.phase = Phase::Reasons;
                    self.reason_line(line, out);
                }
            }
        }
    }

    fn result(&mut self, line: &str, out: &mut Vec<Kind>) {
        if COUNT.is_match(line) {
            self.inside += 1;
            return;
        }
        if self.inside > 0 {
            if SUMMARY.is_match(line) {
                self.inside -= 1;
            }
            return;
        }
        if self.summary(line, out) {
            return;
        }
        if line == "failures:" {
            self.phase = Phase::Reasons;
            return;
        }
        let (name, state) = if let Some(found) = RESULT.captures(line) {
            let Some(state) = found.get(2) else {
                self.waits = Some(found[1].to_owned());
                return;
            };
            (found[1].to_owned(), state.as_str().to_owned())
        } else if let Some(found) = OVERFLOW.captures(line) {
            self.overflowed = Some(found[1].to_owned());
            return;
        } else if ["ok", "FAILED", "ignored"].contains(&line)
            && let Some(name) = self.waits.take()
        {
            (name, line.to_owned())
        } else {
            return;
        };
        self.waits = None;
        let state = match state.as_str() {
            "ok" => State::Passed,
            "FAILED" => State::Failed,
            _ => State::Skipped,
        };
        self.read.add(state);
        if state == State::Failed {
            self.failed.push(name.clone());
        }
        out.extend(self.told(&name).map(|test| Kind::Ended {
            test,
            state,
            time: None,
            failure: None,
        }));
    }

    fn summary(&mut self, line: &str, out: &mut Vec<Kind>) -> bool {
        let Some(found) = SUMMARY.captures(line) else {
            return false;
        };
        let number = |at: usize| found[at].parse().unwrap_or_default();
        let told = Sums {
            passed: number(1),
            failed: number(2),
            skipped: number(3),
        };
        out.push(Kind::Sums {
            told,
            read: self.read,
        });
        let seconds: f64 = found[4].parse().unwrap_or_default();
        if let Some(target) = self.target.take() {
            let time = Duration::try_from_secs_f64(seconds).unwrap_or_default();
            out.push(Kind::Finished(target, time));
        }
        self.forget();
        true
    }

    fn forget(&mut self) {
        self.phase = Phase::Between;
        self.target = None;
        self.count = 0;
        self.read = Sums::default();
        self.failed.clear();
        self.named = 0;
        self.inside = 0;
        self.waits = None;
        self.overflowed = None;
        self.reason = None;
    }

    /// The target's program is not running any more.
    fn target_over(&mut self, out: &mut Vec<Kind>) {
        self.reason_over(out);
        if self.phase != Phase::Between
            && let Some(target) = self.target.take()
        {
            let named = self.overflowed.take().or_else(|| self.waits.take());
            out.push(Kind::ProgramEnded {
                target,
                test: named.map(|n| n.split("::").map(str::to_owned).collect()),
                left: self.count.saturating_sub(self.read.all()),
            });
        }
        self.forget();
    }

    fn reason_told(&self, out: &mut Vec<Kind>) {
        let Some(reason) = &self.reason else {
            return;
        };
        let failure = (reason.own.as_ref())
            .or(reason.other.as_ref())
            .or(reason.error.as_ref());
        if let (Some(failure), Some(test)) = (failure, self.told(&reason.test)) {
            out.push(Kind::Reason(test, failure.clone().tidy()));
        }
    }

    fn reason_over(&mut self, out: &mut Vec<Kind>) {
        self.reason_told(out);
        self.reason = None;
    }

    fn reason_line(&mut self, line: &str, out: &mut Vec<Kind>) {
        if let Some(found) = HEADER.captures(line)
            && self.failed.iter().any(|f| *f == found[1])
        {
            self.reason_over(out);
            self.reason = Some(Reason {
                test: found[1].to_owned(),
                own: None,
                other: None,
                error: None,
                open: None,
            });
            return;
        }
        if line == "failures:" {
            self.phase = Phase::Names;
            self.named = 0;
            // Kept: it may have been only a test's own word.
            self.reason_told(out);
            if let Some(reason) = &mut self.reason {
                reason.open = None;
            }
            return;
        }
        let Some(reason) = &mut self.reason else {
            return;
        };
        if let Some(found) = PANIC.captures(line) {
            let place = found[3].parse().ok();
            let failure = Failure {
                place: place.and_then(|line| self.places.place(&found[2], line)),
                ..Failure::default()
            };
            // The test's own thread has its name, or that of the main one
            // when tests run one at a time.
            if found[1] == reason.test || &found[1] == "main" {
                reason.own = Some(failure);
                reason.open = Some(Open::Own(Part::Message));
            } else {
                reason.other = Some(failure);
                reason.open = Some(Open::Other(Part::Message));
            }
            return;
        }
        if let Some(found) = NO_PANIC.captures(line) {
            let place = (found.get(1).zip(found.get(2))).and_then(|(file, line)| {
                self.places
                    .place(file.as_str(), line.as_str().parse().ok()?)
            });
            reason.own = Some(Failure {
                message: "test did not panic as expected".into(),
                place,
                ..Failure::default()
            });
            reason.open = None;
            return;
        }
        if let Some(text) = line.strip_prefix("note: panic did not contain") {
            // What it panicked with follows, and what was expected.
            let failure = reason.own.get_or_insert_default();
            failure.message = format!("panic did not contain{text}");
            reason.open = Some(Open::Own(Part::Message));
            return;
        }
        if line.starts_with("note: run with `RUST_BACKTRACE") || line == "stack backtrace:" {
            reason.open = None;
            return;
        }
        if line.starts_with("Error: ") && reason.open.is_none() {
            reason.error = Some(Failure::default());
            reason.open = Some(Open::Error);
        }
        let (failure, part) = match &mut reason.open {
            Some(Open::Own(part)) => (&mut reason.own, Some(part)),
            Some(Open::Other(part)) => (&mut reason.other, Some(part)),
            Some(Open::Error) => (&mut reason.error, None),
            None => return,
        };
        let Some(failure) = failure else { return };
        let compares = failure
            .message
            .starts_with("assertion `left == right` failed");
        if let Some(part) = part
            && compares
        {
            if let Some(left) = line.strip_prefix("  left: ")
                && *part == Part::Message
            {
                *part = Part::Left;
                failure.actual = Some(left.to_owned());
                return;
            }
            if let Some(right) = line.strip_prefix(" right: ")
                && *part == Part::Left
            {
                *part = Part::Right;
                failure.expected = Some(right.to_owned());
                return;
            }
            let value = match part {
                Part::Message => None,
                Part::Left => failure.actual.as_mut(),
                Part::Right => failure.expected.as_mut(),
            };
            if let Some(value) = value {
                push(value, line, MAX_VALUE);
                return;
            }
        }
        push(&mut failure.message, line, MAX_MESSAGE);
    }
}

/// Adds a line, unless there is more than is kept already.
fn push(text: &mut String, line: &str, max: usize) {
    if text.len() <= max {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(line);
    }
}

/// Reads the events of the reporters (contracts/reporter.md).
struct Script {
    token: String,
    places: Places,
    /// What ids of its files begin with.
    packages: Vec<(PathBuf, TestId)>,
    read: Sums,
    /// The tool's own sums.
    sums: Option<Sums>,
}

impl Script {
    fn new(folder: &FolderTests, command: &TestCommand) -> Self {
        let mut packages: Vec<(PathBuf, TestId)> = (folder.packages.iter())
            .filter(|p| p.tool == command.tool && p.run_dir == command.dir)
            .map(|p| {
                let kind = TargetKind::File(PathBuf::new());
                (p.dir.clone(), folder.target_id(p, &kind))
            })
            .collect();
        // The innermost first.
        packages.sort_by_key(|(dir, _)| std::cmp::Reverse(dir.components().count()));
        Self {
            token: command.token.clone(),
            places: Places::new(&folder.root, &command.dir),
            packages,
            read: Sums::default(),
            sums: None,
        }
    }

    fn told(&mut self, told: &str, out: &mut Vec<Kind>) {
        let Some((token, json)) = told.split_once(';') else {
            return;
        };
        if token != self.token || token.is_empty() {
            return;
        }
        let Ok(json) = serde_json::from_str::<Value>(json) else {
            return;
        };
        out.extend(self.event(&json));
    }

    fn test(&self, json: &Value) -> Option<Told> {
        let file = self.places.file(json["file"].as_str()?)?;
        let (_, id) = (self.packages.iter())
            .find(|(dir, _)| file.starts_with(dir))
            .or(self.packages.last())?;
        let inside = file.strip_prefix(&self.places.root).ok()?;
        let names = json["names"].as_array();
        Some(Told {
            target: TestId {
                target: TargetKind::File(inside.to_path_buf()),
                ..id.clone()
            },
            file: file.into(),
            names: (names.into_iter().flatten())
                .filter_map(|n| n.as_str().map(str::to_owned))
                .collect(),
        })
    }

    fn event(&mut self, json: &Value) -> Option<Kind> {
        let number = |key: &str| json[key].as_u64().unwrap_or_default() as usize;
        match json["event"].as_str()? {
            "start" => Some(Kind::Started(self.test(json)?)),
            "end" => {
                let state = match json["state"].as_str()? {
                    "passed" => State::Passed,
                    "failed" => State::Failed,
                    _ => State::Skipped,
                };
                let test = self.test(json).filter(|t| !t.names.is_empty())?;
                self.read.add(state);
                let failure = (state == State::Failed).then(|| self.failure(&json["errors"][0]));
                Some(Kind::Ended {
                    test,
                    state,
                    time: json["ms"]
                        .as_f64()
                        .and_then(|ms| Duration::try_from_secs_f64(ms / 1000.0).ok()),
                    failure,
                })
            }
            "file" => {
                let failure = Failure {
                    message: json["message"].as_str().unwrap_or_default().to_owned(),
                    ..Failure::default()
                };
                Some(Kind::FileFailed(self.test(json)?, failure.tidy()))
            }
            // Compared once all is read.
            "done" => {
                self.sums = Some(Sums {
                    passed: number("passed"),
                    failed: number("failed"),
                    skipped: number("skipped"),
                });
                None
            }
            _ => None,
        }
    }

    fn failure(&self, json: &Value) -> Failure {
        let text = |key: &str| json[key].as_str().map(str::to_owned);
        let place = (json["file"].as_str().zip(json["line"].as_u64()))
            .and_then(|(file, line)| self.places.place(file, line.try_into().ok()?));
        Failure {
            message: text("message").unwrap_or_default(),
            expected: text("expected"),
            actual: text("actual"),
            place,
        }
        .tidy()
    }
}

#[cfg(test)]
mod tests;
