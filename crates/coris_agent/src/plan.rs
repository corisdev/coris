//! The plan an agent writes before it changes anything, and the user's
//! answer to it (`069`): how careful each way to approve is, which plans
//! belong together, the parts of a plan, what changed between two, and the
//! comments on one.

mod comments;
mod compare;
mod parts;

use serde::{Deserialize, Serialize};

pub use comments::{PlanComment, PlanComments};
pub use compare::{Mark, change_line, compare};
pub use parts::{Part, PartKind, drawn_lines, head, parts, plain_head};

use crate::conversation::{
    Entry, PermissionOption, PermissionOptionKind, PermissionRequest, PermissionState,
};
use crate::{ModeChoice, transcript};

/// A plan as the agent sent it, with its question if it asked one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanReview {
    /// Unix milliseconds it arrived, unique in the conversation: comments
    /// and tabs name the plan by it.
    pub at: u64,
    /// The agent's id for the plan sent as text.
    #[serde(default)]
    pub agent_id: Option<String>,
    /// The Markdown; never blank.
    pub text: String,
    /// `None` for a plan the agent only showed.
    #[serde(default)]
    pub request: Option<PermissionRequest>,
    /// Unix milliseconds the user answered.
    #[serde(default)]
    pub answered_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanState {
    /// Sent as text: there is nothing to answer.
    Shown,
    Waiting,
    Approved,
    /// Keep planning, with or without a message.
    ChangesAsked,
    /// The turn or the agent ended first.
    NotAnswered,
}

impl PlanReview {
    pub fn state(&self) -> PlanState {
        let Some(request) = &self.request else {
            return PlanState::Shown;
        };
        match &request.state {
            PermissionState::Pending => PlanState::Waiting,
            PermissionState::Decided { kind, .. } if kind.allows() => PlanState::Approved,
            PermissionState::Decided { .. } => PlanState::ChangesAsked,
            PermissionState::Cancelled if self.answered_at.is_some() => PlanState::ChangesAsked,
            PermissionState::Cancelled => PlanState::NotAnswered,
        }
    }

    /// The heading the plan starts with, without markup; else "Plan".
    pub fn title(&self) -> String {
        parts::leading_heading(&self.text)
            .map(|(title, _)| title)
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Plan".into())
    }

    /// The plan without the heading that is its title.
    pub fn body(&self) -> &str {
        let from = parts::leading_heading(&self.text).map_or(0, |(_, end)| end);
        self.text[from..].trim_start_matches(['\n', '\r'])
    }

    /// What was chosen, for "16:44 · asks for edits"; `None` unless it was
    /// approved, or when there was no other way to approve.
    pub fn chosen(&self) -> Option<String> {
        let request = self.request.as_ref()?;
        let PermissionState::Decided { option, kind } = &request.state else {
            return None;
        };
        let ways = request.options.iter().filter(|o| o.kind.allows()).count();
        let option = request.options.iter().find(|o| o.id == *option)?;
        (kind.allows() && ways > 1).then(|| match care(option) {
            Care::AsksEdits => "asks for edits".into(),
            Care::AcceptsEdits => "accepts edits".into(),
            Care::Alone => "uses Auto".into(),
            Care::AsksNothing => "bypasses permissions".into(),
            Care::Unknown => option.label.clone(),
        })
    }
}

/// What an agent still asks after a choice, most careful first (FR-004).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Care {
    AsksEdits,
    AcceptsEdits,
    /// Works by itself; risky actions may still ask.
    Alone,
    AsksNothing,
    Unknown,
}

/// One way to approve, in Coris's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The agent's id, sent back unchanged.
    pub option: String,
    pub care: Care,
    pub label: String,
    pub detail: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Choices {
    /// From most to least careful: the first is the main button.
    pub allow: Vec<Choice>,
    /// The agent's option for "Keep planning", if it has one.
    pub refuse: Option<String>,
}

/// The agent's options as Coris offers them (research R4). Every option that
/// allows is there.
pub fn choices(options: &[PermissionOption]) -> Choices {
    let allowing: Vec<(&PermissionOption, Care)> = options
        .iter()
        .filter(|o| o.kind.allows())
        .map(|o| (o, care(o)))
        .collect();
    let mut allow: Vec<Choice> = allowing
        .iter()
        .map(|(option, care)| {
            // Two choices with one label could not be told apart.
            let alone = allowing.iter().filter(|(_, c)| c == care).count() == 1;
            let known = match care {
                _ if allowing.len() == 1 => Some(("Approve", None)),
                _ if !alone => None,
                Care::AsksEdits => Some((
                    "Approve, ask for edits",
                    Some("Every edit and command asks first"),
                )),
                Care::AcceptsEdits => Some((
                    "Approve, accept edits",
                    Some("Edits go ahead; commands still ask"),
                )),
                Care::Alone => Some((
                    "Approve and use Auto",
                    Some("Works alone; risky actions still ask"),
                )),
                Care::AsksNothing => {
                    Some(("Approve and bypass permissions…", Some("Nothing asks")))
                }
                Care::Unknown => None,
            };
            let (label, detail) = match known {
                Some((label, detail)) => (label.to_owned(), detail),
                None => (option.label.clone(), None),
            };
            Choice {
                option: option.id.clone(),
                care: *care,
                label,
                detail,
            }
        })
        .collect();
    allow.sort_by_key(|c| c.care);
    let refuse = [
        PermissionOptionKind::RejectOnce,
        PermissionOptionKind::RejectAlways,
    ]
    .iter()
    .find_map(|k| options.iter().find(|o| o.kind == *k))
    .map(|o| o.id.clone());
    Choices { allow, refuse }
}

/// How careful a choice is, from the words of its id and label: the protocol
/// has no field for it. A wrong guess errs towards less careful.
fn care(option: &PermissionOption) -> Care {
    let text = format!("{} {}", option.id, option.label)
        .to_lowercase()
        .replace('\u{2019}', "'");
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if ModeChoice::skips(&option.id, &option.label)
        || has(&["dangerously"])
        || (has(&["full"]) && has(&["access"]))
    {
        Care::AsksNothing
    } else if has(&["accept", "accepts"]) && has(&["edit", "edits"]) {
        Care::AcceptsEdits
    } else if has(&["auto"]) {
        Care::Alone
    } else if option.kind == PermissionOptionKind::AllowOnce
        && (has(&["manually"]) || (has(&["ask", "asks"]) && has(&["for", "before", "each"])))
        && !has(&["don't", "dont", "never", "without", "no", "not"])
    {
        Care::AsksEdits
    } else {
        Care::Unknown
    }
}

/// Where a plan stands among the plans since the last approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Round {
    /// From 1.
    pub number: u32,
    /// The index of the plan before it.
    pub previous: Option<usize>,
}

/// The round of the plan at `ix`; `None` for another entry, and for a plan
/// that was only shown.
pub fn round(entries: &[Entry], ix: usize) -> Option<Round> {
    let asked = |i: &usize| match &entries[*i] {
        Entry::PlanReview(p) if p.request.is_some() => Some(p.state()),
        _ => None,
    };
    (ix < entries.len()).then_some(())?;
    asked(&ix)?;
    let earlier: Vec<usize> = (0..ix)
        .rev()
        .filter(|i| asked(i).is_some())
        .take_while(|i| asked(i) != Some(PlanState::Approved))
        .collect();
    Some(Round {
        number: earlier.len() as u32 + 1,
        previous: earlier.first().copied(),
    })
}

/// The tool calls that ask about a plan: drawn with the plan, not as calls.
pub fn plan_calls(entries: &[Entry]) -> Vec<&str> {
    entries
        .iter()
        .filter(|e| matches!(e, Entry::PlanReview(_)))
        .filter_map(|e| Some(e.request()?.tool_call.as_str()))
        .collect()
}

/// The lines a text takes when it is drawn `columns` characters wide.
fn wrapped(text: &str, columns: usize) -> usize {
    transcript::wrap(text, columns.max(1)).len()
}

/// White space collapsed, so that a new line break is no change.
fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;
