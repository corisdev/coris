//! The findings of an agent's code review (`087`): the list it hands over,
//! what became of each finding, where its line is now, and the message that
//! asks for a fix.
//!
//! Only the agent's list, what the user dismissed and the turns that got
//! findings are kept. The state of a finding is worked out from these, the
//! queue and the review store ([`states`]).

mod place;

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use place::{Now, Place, place};
pub(crate) use place::{locate, resolve};

use crate::{Entry, HunkState, OutgoingMessage, Restore, ReviewStore};

/// The most entries of a list that are read.
const MAX_FINDINGS: usize = 200;
/// The most characters of a text and of a title.
const MAX_TEXT: usize = 4_000;
const MAX_TITLE: usize = 200;
/// The rows a card shows at first, more when more are important.
const FIRST_ROWS: usize = 6;
/// The command that starts a review.
const COMMAND: &str = "/code-review";

/// A review in the transcript, as the agent handed it over.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeReview {
    /// The call that handed the list over; made from `at` without one.
    pub call: String,
    /// Unix milliseconds.
    pub at: u64,
    /// The turn it was handed over in.
    #[serde(default)]
    pub turn: u32,
    /// The user's message, when it was the review command.
    #[serde(default)]
    pub command: Option<String>,
    /// The effort, as the agent says it.
    #[serde(default)]
    pub level: Option<String>,
    /// Most severe first.
    pub findings: Vec<Finding>,
    /// Entries of the list that could not be shown.
    #[serde(default)]
    pub unreadable: usize,
    /// Set when the turn ended before a list was handed over.
    #[serde(default)]
    pub ended: Option<ReviewEnd>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewEnd {
    Stopped { after_ms: u64 },
    Failed { reason: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Stable in its review.
    pub id: u32,
    /// The file as the agent wrote it.
    pub file: String,
    /// The file on disk; `None` when it is not in the session's folders.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// 1-based, when the list was handed over.
    #[serde(default)]
    pub line: Option<u32>,
    pub title: String,
    pub text: String,
    /// When it goes wrong.
    #[serde(default)]
    pub scenario: Option<String>,
    #[serde(default)]
    pub level: Option<Level>,
    #[serde(default)]
    pub outcome: Option<Outcome>,
    #[serde(default)]
    pub anchor: Option<Anchor>,
    /// The file's text when the list was handed over, as an id.
    #[serde(default)]
    pub blob: Option<String>,
}

/// Most severe first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level {
    Important,
    Minor,
    /// Older than the change under review.
    Older,
}

impl Level {
    pub fn word(self) -> &'static str {
        match self {
            Level::Important => "Important",
            Level::Minor => "Minor",
            Level::Older => "Older",
        }
    }
}

/// What the agent says it did with a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Fixed,
    Skipped,
    NoChangeNeeded,
}

/// The line of a finding with those around it, there once in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub before: Vec<String>,
    pub line: String,
    pub after: Vec<String>,
}

/// A finding of a card, by [`CodeReview::call`] and [`Finding::id`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FindingRef {
    pub review: String,
    pub finding: u32,
}

/// A finding a message asks to fix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToFix {
    pub finding: FindingRef,
    /// [`Finding::path`]: the driver sees whether the turn changed it.
    pub path: Option<PathBuf>,
}

/// A list as read from the agent's data.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub turn: u32,
    pub level: Option<String>,
    pub findings: Vec<Finding>,
    pub unreadable: usize,
}

/// Reads the input of a call that hands findings over; `None` when it holds
/// no list, or a list of which nothing can be read.
pub(crate) fn read(input: &Value) -> Option<Report> {
    let list = input.get("findings")?.as_array()?;
    let mut findings: Vec<Finding> = list.iter().take(MAX_FINDINGS).filter_map(finding).collect();
    let unreadable = list.len() - findings.len();
    if findings.is_empty() && unreadable > 0 {
        return None;
    }
    for (id, finding) in findings.iter_mut().enumerate() {
        finding.id = id as u32;
    }
    Some(Report {
        turn: 0,
        level: text(input, "level", MAX_TITLE),
        findings,
        unreadable,
    })
}

fn finding(entry: &Value) -> Option<Finding> {
    let summary = text(entry, "summary", MAX_TEXT)?;
    let title = text(entry, "short_summary", MAX_TITLE)
        .unwrap_or_else(|| cut(first_sentence(&summary), MAX_TITLE));
    Some(Finding {
        file: text(entry, "file", MAX_TEXT)?,
        line: entry
            .get("line")
            .and_then(Value::as_u64)
            .and_then(|l| u32::try_from(l).ok())
            .filter(|l| *l > 0),
        title: title.split_whitespace().collect::<Vec<_>>().join(" "),
        scenario: text(entry, "failure_scenario", MAX_TEXT),
        level: match entry.get("severity").and_then(Value::as_str) {
            Some("important") => Some(Level::Important),
            Some("nit") => Some(Level::Minor),
            Some("pre_existing") => Some(Level::Older),
            _ => None,
        },
        outcome: match entry.get("outcome").and_then(Value::as_str) {
            Some("fixed") => Some(Outcome::Fixed),
            Some("skipped") => Some(Outcome::Skipped),
            Some("no_change_needed") => Some(Outcome::NoChangeNeeded),
            _ => None,
        },
        text: summary,
        ..Finding::default()
    })
}

/// A text of the entry that is not blank.
fn text(entry: &Value, key: &str, max: usize) -> Option<String> {
    let text = entry.get(key)?.as_str()?.trim();
    (!text.is_empty()).then(|| cut(text, max))
}

/// At most `max` characters, with "…" where it was cut.
pub(crate) fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn first_sentence(text: &str) -> &str {
    let line = text.lines().next().unwrap_or_default();
    match line.find(". ") {
        Some(end) => &line[..end],
        None => line.trim_end_matches('.'),
    }
}

/// The message starts a review.
pub(crate) fn review_command(text: &str) -> bool {
    text.trim_start()
        .strip_prefix(COMMAND)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

impl CodeReview {
    pub(crate) fn new(call: String, at: u64, command: Option<String>, report: Report) -> Self {
        let mut review = CodeReview {
            call,
            at,
            turn: report.turn,
            command,
            level: report.level,
            findings: report.findings,
            unreadable: report.unreadable,
            ended: None,
        };
        review.sort();
        review
    }

    /// The last list of a turn counts. A finding of the one before keeps its
    /// id and its place.
    pub(crate) fn replace(&mut self, report: Report) {
        let mut old = std::mem::take(&mut self.findings);
        let mut next = old.iter().map(|f| f.id + 1).max().unwrap_or(0);
        self.findings = report.findings;
        for new in &mut self.findings {
            let same = |f: &Finding| f.file == new.file && f.text == new.text;
            match old.iter().position(same) {
                Some(i) => {
                    let known = old.remove(i);
                    new.id = known.id;
                    new.path = known.path;
                    new.line = known.line;
                    new.anchor = known.anchor;
                    new.blob = known.blob;
                }
                None => {
                    new.id = next;
                    next += 1;
                }
            }
        }
        self.level = report.level;
        self.unreadable = report.unreadable;
        self.sort();
    }

    fn sort(&mut self) {
        self.findings.sort_by_key(|f| (f.level.is_none(), f.level));
    }

    pub fn finding(&self, id: u32) -> Option<&Finding> {
        self.findings.iter().find(|f| f.id == id)
    }

    pub fn reference(&self, finding: &Finding) -> FindingRef {
        FindingRef {
            review: self.call.clone(),
            finding: finding.id,
        }
    }

    /// What the user typed after the command.
    pub fn asked(&self) -> Option<&str> {
        let command = self.command.as_deref()?.trim_start();
        let asked = command.strip_prefix(COMMAND)?.trim();
        (!asked.is_empty()).then_some(asked)
    }
}

/// The user's part of a session's reviews, saved with the session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Findings {
    /// In the order dismissed.
    dismissed: Vec<FindingRef>,
    /// One for each turn that got findings to fix.
    runs: Vec<FixRun>,
    /// In a fork, the states from before it: what they rest on stays with
    /// the session it was forked from.
    #[serde(default)]
    settled: Vec<(FindingRef, State)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct FixRun {
    turn: u32,
    /// When the turn began, in unix milliseconds.
    at: u64,
    findings: Vec<FindingRef>,
    /// The files of the findings that differ since the turn began; `None`
    /// until it ends.
    differs: Option<Vec<PathBuf>>,
    /// The agent's last line, or why the turn ended.
    last: String,
}

impl Findings {
    pub fn is_empty(&self) -> bool {
        self.dismissed.is_empty() && self.runs.is_empty() && self.settled.is_empty()
    }

    pub fn dismiss(&mut self, refs: &[FindingRef]) {
        for one in refs {
            if !self.dismissed.contains(one) {
                self.dismissed.push(one.clone());
            }
        }
    }

    /// For a fork of the session: each of `reviews` with its states.
    pub fn settle<'a>(&self, reviews: impl Iterator<Item = (&'a CodeReview, Vec<State>)>) -> Self {
        let states = reviews.flat_map(|(review, states)| {
            let refs = review.findings.iter().map(|f| review.reference(f));
            refs.zip(states).collect::<Vec<_>>()
        });
        Self {
            dismissed: self.dismissed.clone(),
            runs: Vec::new(),
            // What waits or runs does so in the session it was forked from.
            settled: states
                .filter(|(_, s)| !matches!(s, State::Queued | State::Fixing | State::Dismissed))
                .collect(),
        }
    }

    /// Brings `only` back, or the one dismissed last.
    pub fn undo_dismiss(&mut self, only: Option<&FindingRef>) -> Option<FindingRef> {
        let ix = match only {
            Some(only) => self.dismissed.iter().position(|d| d == only)?,
            None => self.dismissed.len().checked_sub(1)?,
        };
        Some(self.dismissed.remove(ix))
    }

    /// The one of `review` dismissed last.
    pub fn last_dismissed(&self, review: &str) -> Option<&FindingRef> {
        self.dismissed.iter().rev().find(|d| d.review == review)
    }

    /// `turn`, which began at `at`, got these findings, then or while it ran.
    pub fn begin(&mut self, turn: u32, at: u64, refs: Vec<FindingRef>) {
        if refs.is_empty() {
            return;
        }
        match self.runs.iter_mut().find(|r| r.turn == turn) {
            Some(run) => run.findings.extend(refs),
            None => self.runs.push(FixRun {
                turn,
                at,
                findings: refs,
                differs: None,
                last: String::new(),
            }),
        }
    }

    /// Without the turns that were cut away with these restores (`064`).
    pub fn without_cut<'a>(&self, restores: impl Iterator<Item = &'a Restore>) -> Self {
        let mut left = self.clone();
        for restore in restores {
            let first = restore.dropped.iter().find_map(|e| match e {
                Entry::User { at, .. } => Some(*at),
                _ => None,
            });
            if let Some(from) = first {
                left.runs.retain(|r| r.at < from || r.at > restore.at);
            }
        }
        left
    }

    /// The message that asked `turn` for these did not go out.
    pub fn unsent(&mut self, turn: u32, refs: &[FindingRef]) {
        if let Some(run) = self.runs.iter_mut().find(|r| r.turn == turn) {
            run.findings.retain(|f| !refs.contains(f));
        }
        self.runs.retain(|r| !r.findings.is_empty());
    }

    /// The newest turn that got findings: its number is not used again.
    pub fn last_turn(&self) -> u32 {
        self.runs.iter().map(|r| r.turn).max().unwrap_or(0)
    }

    pub fn end(&mut self, turn: u32, differs: Vec<PathBuf>, last: String) {
        if let Some(run) = self.runs.iter_mut().find(|r| r.turn == turn) {
            run.differs = Some(differs);
            run.last = last;
        }
    }

    /// The turn that was to fix the finding: the newest that got it, or that
    /// of the review when the agent says it fixed it at once.
    pub fn turn_of(&self, review: &CodeReview, finding: &Finding) -> Option<u32> {
        let reference = review.reference(finding);
        if let Some(run) = self.run_of(&reference) {
            return Some(run.turn);
        }
        let settled = self.settled.iter().any(|(f, _)| *f == reference);
        (finding.outcome == Some(Outcome::Fixed) && !settled).then_some(review.turn)
    }

    /// The findings `turn` got.
    pub fn fixed_in(&self, turn: u32) -> &[FindingRef] {
        let run = self.runs.iter().find(|r| r.turn == turn);
        run.map_or(&[], |r| &r.findings)
    }

    fn run_of(&self, finding: &FindingRef) -> Option<&FixRun> {
        let mut newest = self.runs.iter().rev();
        newest.find(|r| r.findings.contains(finding))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpenWhy {
    FixRejected,
    /// These two are the agent's words.
    Skipped,
    NoChangeNeeded,
}

impl OpenWhy {
    fn text(self) -> &'static str {
        match self {
            OpenWhy::FixRejected => "its fix was rejected",
            OpenWhy::Skipped => "skipped by the agent",
            OpenWhy::NoChangeNeeded => "the agent says no change is needed",
        }
    }
}

/// What became of a finding. None of them says that it is solved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// With why, if it was not open all along.
    Open(Option<OpenWhy>),
    Queued,
    Fixing,
    /// The turn that got it edited its file.
    Changed {
        added: usize,
        removed: usize,
    },
    /// Its file differs, but Coris recorded no edit of it.
    FileChanged,
    /// Only other files were edited.
    NoEdit,
    /// With the agent's last line.
    CouldNotFix(String),
    Dismissed,
}

impl State {
    /// It can be ticked and sent to the agent.
    pub fn can_fix(&self) -> bool {
        matches!(
            self,
            State::Open(_) | State::NoEdit | State::CouldNotFix(_) | State::FileChanged
        )
    }

    pub fn can_dismiss(&self) -> bool {
        !matches!(self, State::Queued | State::Fixing | State::Dismissed)
    }

    /// The state in words; none for one that was open all along.
    pub fn text(&self) -> Option<String> {
        Some(match self {
            State::Open(None) => return None,
            State::Open(Some(why)) => format!("Open · {}", why.text()),
            State::Queued => "Queued".into(),
            State::Fixing => "Fixing".into(),
            State::Changed { added, removed } => format!("Changed +{added} −{removed}"),
            State::FileChanged => {
                "The file changed in this turn. Coris did not see who changed it".into()
            }
            State::NoEdit => "No edit to this file".into(),
            State::CouldNotFix(last) if last.is_empty() => "Could not fix".into(),
            State::CouldNotFix(last) => format!("Could not fix · “{last}”"),
            State::Dismissed => "Dismissed".into(),
        })
    }

    /// Its place and word in the card's counts.
    fn counted(&self) -> (usize, &'static str) {
        match self {
            State::Open(_) => (0, "open"),
            State::Queued => (1, "queued"),
            State::Fixing => (2, "fixing"),
            State::Changed { .. } => (3, "changed"),
            State::FileChanged => (4, "file changed"),
            State::NoEdit => (5, "no edit"),
            State::CouldNotFix(_) => (6, "could not fix"),
            State::Dismissed => (7, "dismissed"),
        }
    }
}

/// The state of each finding of `review`, in its order. `waiting` are the
/// findings of messages that have not gone out, `live_turn` the turn that
/// runs.
pub fn states(
    review: &CodeReview,
    findings: &Findings,
    waiting: &[FindingRef],
    changes: &ReviewStore,
    live_turn: Option<u32>,
) -> Vec<State> {
    let mut edits = Edits {
        changes,
        turns: BTreeMap::new(),
    };
    review
        .findings
        .iter()
        .map(|finding| {
            let reference = review.reference(finding);
            if findings.dismissed.contains(&reference) {
                return State::Dismissed;
            }
            if waiting.contains(&reference) {
                return State::Queued;
            }
            if let Some(run) = findings.run_of(&reference) {
                if live_turn == Some(run.turn) {
                    return State::Fixing;
                }
                return edits
                    .state(run.turn, finding, run.differs.as_deref())
                    .unwrap_or_else(|| State::CouldNotFix(run.last.clone()));
            }
            if let Some((_, state)) = findings.settled.iter().find(|(f, _)| *f == reference) {
                return state.clone();
            }
            match finding.outcome {
                Some(Outcome::Fixed) => edits
                    .state(review.turn, finding, None)
                    .unwrap_or(State::NoEdit),
                Some(Outcome::Skipped) => State::Open(Some(OpenWhy::Skipped)),
                Some(Outcome::NoChangeNeeded) => State::Open(Some(OpenWhy::NoChangeNeeded)),
                None => State::Open(None),
            }
        })
        .collect()
}

/// The recorded edits of the turns asked about: comparing texts is not free.
struct Edits<'a> {
    changes: &'a ReviewStore,
    turns: BTreeMap<u32, Vec<crate::FileReview>>,
}

impl Edits<'_> {
    /// What `turn` did for `finding`; `None` when it changed nothing.
    fn state(
        &mut self,
        turn: u32,
        finding: &Finding,
        differs: Option<&[PathBuf]>,
    ) -> Option<State> {
        let changes = self.changes;
        let files = self
            .turns
            .entry(turn)
            .or_insert_with(|| changes.files(turn));
        let path = finding.path.as_ref();
        if let Some(file) = files.iter().find(|f| Some(&f.path) == path) {
            let mut stands = false;
            let (mut added, mut removed) = (0, 0);
            for (hunk, state) in file.diff.hunks.iter().zip(&file.states) {
                if *state == HunkState::Rejected {
                    continue;
                }
                stands = true;
                for line in &hunk.lines {
                    match line.kind {
                        coris_git::LineKind::Added => added += 1,
                        coris_git::LineKind::Removed => removed += 1,
                        coris_git::LineKind::Context => {}
                    }
                }
            }
            return Some(match stands {
                true => State::Changed { added, removed },
                false => State::Open(Some(OpenWhy::FixRejected)),
            });
        }
        if path.is_some_and(|p| differs.is_some_and(|d| d.contains(p))) {
            return Some(State::FileChanged);
        }
        (!files.is_empty()).then_some(State::NoEdit)
    }
}

/// The card's counts: per level while every finding is open, else per state.
pub fn summary(review: &CodeReview, states: &[State]) -> String {
    let total = match review.findings.len() {
        1 => "1 finding".to_owned(),
        n => format!("{n} findings"),
    };
    let mut counts: BTreeMap<(usize, &str), usize> = BTreeMap::new();
    if states.iter().all(|s| matches!(s, State::Open(_))) {
        for finding in &review.findings {
            let word = match finding.level {
                Some(Level::Important) => (0, "important"),
                Some(Level::Minor) => (1, "minor"),
                Some(Level::Older) => (2, "older"),
                None => (3, "without a level"),
            };
            *counts.entry(word).or_default() += 1;
        }
    } else {
        for state in states {
            *counts.entry(state.counted()).or_default() += 1;
        }
    }
    if counts.is_empty() || counts.keys().all(|(_, word)| *word == "without a level") {
        return total;
    }
    let counts: Vec<String> = counts
        .into_iter()
        .map(|((_, word), n)| format!("{n} {word}"))
        .collect();
    format!("{total} · {}", counts.join(", "))
}

/// The rows of a card as indexes of its findings: dismissed ones go last.
pub fn rows(states: &[State]) -> Vec<usize> {
    let mut rows: Vec<usize> = (0..states.len()).collect();
    rows.sort_by_key(|i| states[*i] == State::Dismissed);
    rows
}

/// How many rows show at first: every important one, and at least six.
pub fn first_rows(review: &CodeReview, states: &[State]) -> usize {
    let important = review
        .findings
        .iter()
        .zip(states)
        .filter(|(f, s)| f.level == Some(Level::Important) && **s != State::Dismissed)
        .count();
    important.max(FIRST_ROWS).min(review.findings.len())
}

/// The findings a walk goes through, in the card's order: those in a diff
/// that are not dismissed.
pub fn walk(review: &CodeReview, states: &[State], in_diff: impl Fn(u32) -> bool) -> Vec<u32> {
    review
        .findings
        .iter()
        .zip(states)
        .filter(|(f, s)| **s != State::Dismissed && in_diff(f.id))
        .map(|(f, _)| f.id)
        .collect()
}

/// The message that asks the agent to fix the chosen findings and no other.
pub fn message(chosen: &[(&CodeReview, &Finding, Now)]) -> OutgoingMessage {
    let blocks: Vec<String> = chosen
        .iter()
        .enumerate()
        .map(|(i, (_, finding, now))| {
            let place = match (now.place, finding.line) {
                (Place::Same, Some(line)) => format!("{}:{line}", finding.file),
                (Place::Moved { line }, _) => format!("{}:{line}", finding.file),
                (Place::LineGone | Place::Unclear, Some(line)) => {
                    format!("{} (was line {line})", finding.file)
                }
                _ => finding.file.clone(),
            };
            let number = match chosen.len() {
                1 => String::new(),
                _ => format!("{}. ", i + 1),
            };
            let mut block = format!("{number}{place} — {}\n\n{}", finding.title, finding.text);
            if let Some(scenario) = &finding.scenario {
                block.push_str(&format!("\n\nWhen it goes wrong: {scenario}"));
            }
            if now.changed {
                block.push_str("\n\nThe code has changed since the review.");
            }
            block
        })
        .collect();
    let head = match chosen.len() {
        1 => "Fix this finding of the code review.".to_owned(),
        n => format!("Fix these {n} findings of the code review."),
    };
    OutgoingMessage {
        text: format!("{head}\n\n{}", blocks.join("\n\n")),
        findings: chosen
            .iter()
            .map(|(review, finding, _)| ToFix {
                finding: review.reference(finding),
                path: finding.path.clone(),
            })
            .collect(),
        ..OutgoingMessage::default()
    }
}

#[cfg(test)]
mod tests;
