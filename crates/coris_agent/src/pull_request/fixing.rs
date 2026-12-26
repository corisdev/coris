//! "Fix failing checks" (`074` US5): when a try is due, when it waits and
//! when it is over. It lives in memory only, so it is off after a start of
//! Coris (US5.7), and only the user's press makes one (FR-010).

use coris_git::github::{Check, CheckState, Log, PullRequest};
use serde::{Deserialize, Serialize};

use super::{PrLineKind, check_message, line};
use crate::OutgoingMessage;

/// How often it tries.
pub const TRIES: u32 = 3;
/// How many lines of a log's end tell two errors apart (research R11).
const COMPARED: usize = 50;

/// The message was sent by "Fix failing checks".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixOf {
    pub number: u64,
    /// From 1 to [`TRIES`].
    pub try_no: u32,
    pub checks: Vec<String>,
}

impl FixOf {
    /// Stands where the time of a message stands.
    pub fn text(&self) -> String {
        format!(
            "Sent by Fix failing checks \u{b7} {} of {TRIES}",
            self.try_no
        )
    }
}

/// Why it switched itself off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    /// Merged, closed, or not the session's any more.
    Gone,
    /// The user stopped the turn of a try.
    Stopped,
    /// A try brought no new commit on the pull request.
    NoCommit,
    SameError,
    UsedUp,
}

impl Why {
    pub fn text(self) -> &'static str {
        match self {
            Why::Gone => "the pull request is over, or no longer this session\u{2019}s",
            Why::Stopped => "you stopped it",
            Why::NoCommit => "the agent pushed no new commit",
            Why::SameError => "the same checks failed again in the same way",
            Why::UsedUp => "a check still fails after 3 tries",
        }
    }

    /// The user has to go on themselves.
    pub fn needs_you(self) -> bool {
        !matches!(self, Why::Gone | Why::Stopped)
    }
}

/// How each failed check failed: its name, the step, and the end of its log
/// without what differs from run to run.
type Errors = Vec<(String, Option<String>, Vec<String>)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    /// No try was made, or a later turn has nothing to do with it.
    None,
    Runs,
    Stopped,
    Ended,
}

/// The switch while it is on, for one pull request in one session.
#[derive(Debug, Clone)]
pub struct Fixing {
    id: String,
    tries: u32,
    last: Option<Errors>,
    /// The commit whose checks the last try was about.
    sent_for: Option<String>,
    turn: Turn,
    /// The commit whose checks the chat was told of.
    ran_for: Option<String>,
}

/// What it looks at.
pub struct Seen<'a> {
    /// The pull request of the session's branch, as it was read last.
    pub pr: Option<&'a PullRequest>,
    /// It was read after the turn of the last try had ended.
    pub read_since: bool,
    /// The logs of [`Fixing::failed`], once they were read.
    pub logs: Option<&'a [Option<Log>]>,
    /// The agent works, something waits for the user, a message is queued or
    /// written, or the session cannot take one.
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    Wait,
    /// No check failed.
    Nothing,
    /// The logs of the failed checks are needed first.
    ReadLogs,
    Send(Box<Try>),
    Over(Why),
}

/// A message that is due.
#[derive(Debug, Clone, PartialEq)]
pub struct Try {
    pub message: OutgoingMessage,
    commit: String,
    errors: Errors,
}

impl Fixing {
    pub fn new(pr: &PullRequest) -> Fixing {
        Fixing {
            id: pr.id.clone(),
            tries: 0,
            last: None,
            sent_for: None,
            turn: Turn::None,
            ran_for: None,
        }
    }

    pub fn is_for(&self, pr: &PullRequest) -> bool {
        self.id == pr.id
    }

    /// The pull request it is on for.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn tries(&self) -> u32 {
        self.tries
    }

    /// The turn of a try ended, and no read has told yet what it brought.
    pub fn turn_ended(&self) -> bool {
        self.turn == Turn::Ended
    }

    /// The failed checks a message is about. One that was stopped did not
    /// fail by itself.
    pub fn failed(pr: &PullRequest) -> Vec<Check> {
        pr.failed().filter(|c| !c.cancelled).cloned().collect()
    }

    /// The table of `data-model.md`; the first that applies.
    pub fn next(&self, seen: &Seen) -> Next {
        let Some(pr) = seen.pr.filter(|pr| pr.is_open() && self.is_for(pr)) else {
            return Next::Over(Why::Gone);
        };
        match self.turn {
            Turn::Stopped => return Next::Over(Why::Stopped),
            Turn::Runs => return Next::Wait,
            Turn::Ended if self.sent_for.as_ref() == Some(&pr.head.commit) => {
                return match seen.read_since {
                    true => Next::Over(Why::NoCommit),
                    false => Next::Wait,
                };
            }
            Turn::Ended | Turn::None => {}
        }
        if pr.running() {
            return Next::Wait;
        }
        let failed = Self::failed(pr);
        if failed.is_empty() {
            return Next::Nothing;
        }
        let Some(logs) = seen.logs else {
            return Next::ReadLogs;
        };
        let errors = errors(&failed, logs);
        if self.last.as_ref() == Some(&errors) {
            return Next::Over(Why::SameError);
        }
        if self.tries >= TRIES {
            return Next::Over(Why::UsedUp);
        }
        if seen.busy {
            return Next::Wait;
        }
        Next::Send(Box::new(Try {
            message: fix_message(pr, &failed, logs, self.tries + 1),
            commit: pr.head.commit.clone(),
            errors,
        }))
    }

    /// The message of `sent` is on its way to the agent.
    pub fn sent(&mut self, sent: Try) {
        self.tries += 1;
        self.sent_for = Some(sent.commit);
        self.last = Some(sent.errors);
        self.turn = Turn::Runs;
    }

    /// A turn of the session ended.
    pub fn end_turn(&mut self, stopped: bool) {
        if self.turn == Turn::Runs {
            self.turn = match stopped {
                true => Turn::Stopped,
                false => Turn::Ended,
            };
        }
    }

    /// The checks ended for a commit that came after a try: what the chat
    /// says of it, once.
    pub fn ran_again(&mut self, pr: &PullRequest) -> Option<PrLineKind> {
        let commit = &pr.head.commit;
        let tried = self.sent_for.as_ref()?;
        if !self.is_for(pr)
            || tried == commit
            || self.ran_for.as_ref() == Some(commit)
            || !pr.checks_ended()
        {
            return None;
        }
        self.ran_for = Some(commit.clone());
        let (failed, passed) = (pr.count(CheckState::Failed), pr.count(CheckState::Passed));
        (failed + passed > 0).then_some(PrLineKind::Checks { failed, passed })
    }
}

/// What a try sends: the message the user could have sent for these checks,
/// and that the fix is to be pushed. No words of people on GitHub are in it
/// (FR-011).
fn fix_message(
    pr: &PullRequest,
    failed: &[Check],
    logs: &[Option<Log>],
    try_no: u32,
) -> OutgoingMessage {
    let of: Vec<(&Check, Option<&Log>)> = failed
        .iter()
        .enumerate()
        .map(|(i, check)| (check, logs.get(i).and_then(Option::as_ref)))
        .collect();
    let (mut text, mut attachments) = check_message(pr.number, &of);
    text.push_str(&format!(
        "\n\nCommit the fix and push it to {}.",
        pr.head.branch
    ));
    for (id, attachment) in (1..).zip(&mut attachments) {
        attachment.id = id;
    }
    OutgoingMessage {
        attachments,
        fixing: Some(FixOf {
            number: pr.number,
            try_no,
            checks: failed.iter().map(|c| line(&c.name)).collect(),
        }),
        ..OutgoingMessage::text(text)
    }
}

fn errors(failed: &[Check], logs: &[Option<Log>]) -> Errors {
    let mut errors: Errors = failed
        .iter()
        .enumerate()
        .map(|(i, check)| {
            let log = logs.get(i).and_then(Option::as_ref);
            let lines = log.map(|l| &l.lines[l.lines.len().saturating_sub(COMPARED)..]);
            (
                check.name.clone(),
                log.and_then(|l| l.step.clone()),
                lines.unwrap_or_default().iter().map(|l| plain(l)).collect(),
            )
        })
        .collect();
    errors.sort();
    errors
}

/// A line without its numbers and hexadecimal names: times, addresses,
/// commits and temporary folders differ from run to run.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let end = |word: &mut String, out: &mut String| {
        let digits = word.chars().any(|c| c.is_ascii_digit());
        let hex = word.strip_prefix("0x").unwrap_or(word);
        if digits && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            out.push('#');
        } else {
            let mut last = ' ';
            for c in word.chars() {
                let c = if c.is_ascii_digit() { '#' } else { c };
                if c != '#' || last != '#' {
                    out.push(c);
                }
                last = c;
            }
        }
        word.clear();
    };
    for c in line.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else {
            end(&mut word, &mut out);
            out.push(c);
        }
    }
    end(&mut word, &mut out);
    out
}

#[cfg(test)]
mod tests;
