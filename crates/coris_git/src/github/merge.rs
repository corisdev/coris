//! The switch "Merge when ready" and "Merge Now" (`074` US7): what the row
//! shows, what a press asks, and when it has to be asked again. The only
//! way to a [`Change`] that merges is [`Question::press`] with a fresh read
//! (FR-016 to FR-018).

use serde_json::{Value, json};

use super::gh::Gh;
use super::{AutoMerge, Check, CheckState, Impossible, Method, PullRequest, Trouble, Wait};

/// A request that GitHub has not shown the end of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnderWay {
    TurningOn,
    TurningOff,
    Merging,
}

/// What stands at the foot of the popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Queued,
    UnderWay(UnderWay),
    /// GitHub merges once `waits` is empty.
    On {
        auto: AutoMerge,
        waits: Vec<Wait>,
    },
    /// Nothing is known since the last read.
    Trouble(Trouble),
    Impossible(Impossible),
    /// GitHub is still working out whether it can be merged.
    Unknown,
    /// Nothing is left to wait for: a button, no switch.
    Ready,
    Off,
}

/// The row of `pr`; none once it is merged or closed.
pub fn row(
    pr: &PullRequest,
    trouble: Option<&Trouble>,
    under_way: Option<UnderWay>,
) -> Option<Row> {
    let merge = &pr.merge;
    Some(if !pr.is_open() {
        return None;
    } else if merge.queued {
        Row::Queued
    } else if let Some(under_way) = under_way {
        Row::UnderWay(under_way)
    } else if let Some(auto) = &merge.on {
        Row::On {
            auto: auto.clone(),
            waits: merge.waits.clone(),
        }
    } else if let Some(trouble) = trouble {
        Row::Trouble(trouble.clone())
    } else if let Some(why) = merge.blocked {
        Row::Impossible(why)
    } else if merge.unknown {
        Row::Unknown
    } else if merge.ready {
        Row::Ready
    } else {
        Row::Off
    })
}

/// "2 checks and 1 approval": what GitHub waits for, in one line.
pub fn waits_for(waits: &[Wait], base: &str) -> String {
    let count = |n: u64, one: &str, many: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    };
    let checks: Vec<&str> = waits
        .iter()
        .filter_map(|w| match w {
            Wait::Check(name, _) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let mut parts = match checks[..] {
        [] => Vec::new(),
        // One that never starts is named here too.
        [one] => vec![one.to_owned()],
        _ => vec![format!("{} checks", checks.len())],
    };
    parts.extend(waits.iter().filter_map(|wait| {
        Some(match wait {
            Wait::Check(..) => return None,
            Wait::Approvals(n) => count(*n, "approval", "approvals"),
            Wait::Changes => "the requested changes".into(),
            Wait::Conversations(n) => count(*n as u64, "open comment", "open comments"),
            Wait::Conflict => format!("conflicts with {base}"),
            Wait::Behind => format!("an update from {base}"),
            Wait::Rules => format!("the rules of {base}"),
        })
    }));
    match parts.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => parts.concat(),
    }
}

/// Which of the two dialogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// "Merge #n once it is ready?"
    WhenReady,
    /// "Merge #n into main now?"
    Now,
}

/// What a dialog asks, for the pull request as it was read then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    kind: Kind,
    shown: PullRequest,
    method: Option<Method>,
    /// "Fix failing checks" is on: its fix can then be merged unseen.
    fixing: bool,
    /// It was asked before, for a state that is over.
    changed: bool,
}

/// What a press in the dialog leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    Go(Change),
    /// It is not what was shown any more.
    Again(Box<Question>),
    /// There is nothing left to ask; the row says why.
    Over,
}

/// The question for `pr`; none when there is nothing to switch on.
pub fn ask(pr: &PullRequest, fixing: bool) -> Option<Question> {
    let kind = match row(pr, None, None)? {
        Row::Ready => Kind::Now,
        Row::Off => Kind::WhenReady,
        _ => return None,
    };
    Some(Question {
        kind,
        shown: pr.clone(),
        method: pr.merge.method,
        fixing,
        changed: false,
    })
}

impl Question {
    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn shown(&self) -> &PullRequest {
        &self.shown
    }

    pub fn fixing(&self) -> bool {
        self.fixing
    }

    pub fn changed(&self) -> bool {
        self.changed
    }

    /// The methods to choose from: none when a merge queue chooses.
    pub fn methods(&self) -> &[Method] {
        match self.shown.merge.queue {
            true => &[],
            false => &self.shown.merge.methods,
        }
    }

    pub fn method(&self) -> Option<Method> {
        self.method.filter(|m| self.methods().contains(m))
    }

    pub fn choose(&mut self, method: Method) {
        if self.methods().contains(&method) {
            self.method = Some(method);
        }
    }

    /// Checks GitHub does not wait for when it merges now, since the base
    /// does not require them.
    pub fn not_waited(&self) -> impl Iterator<Item = &Check> {
        let now = self.kind == Kind::Now;
        let done = [CheckState::Passed, CheckState::Skipped];
        let checks = self.shown.checks.iter();
        checks.filter(move |c| now && !done.contains(&c.state))
    }

    /// The user pressed the button; `fresh` was read after that.
    pub fn press(&self, fresh: &PullRequest, fixing: bool) -> Press {
        let Some(mut now) = ask(fresh, fixing) else {
            return Press::Over;
        };
        let failed = |pr: &PullRequest| {
            let names = pr.failed().map(|c| (c.name.clone(), c.workflow.clone()));
            names.collect::<Vec<_>>()
        };
        let (was, is) = (&self.shown, fresh);
        let same = self.kind == now.kind
            && was.id == is.id
            && was.head.commit == is.head.commit
            && was.base == is.base
            && was.merge.queue == is.merge.queue
            && was.merge.methods == is.merge.methods
            && (self.fixing || !fixing)
            && match self.kind {
                Kind::WhenReady => was.merge.waits == is.merge.waits,
                Kind::Now => failed(was) == failed(is),
            };
        if same {
            return Press::Go(self.change());
        }
        now.changed = true;
        if let Some(method) = self.method {
            now.choose(method);
        }
        Press::Again(Box::new(now))
    }

    fn change(&self) -> Change {
        let head = self.shown.head.commit.clone();
        let what = match self.kind {
            Kind::WhenReady => What::TurnOn(self.method()),
            Kind::Now if self.shown.merge.queue => What::Queue,
            Kind::Now => What::Merge(self.method()),
        };
        Change {
            host: self.shown.host.clone(),
            id: self.shown.id.clone(),
            what,
            head,
        }
    }
}

/// The one thing Coris changes on GitHub. It can only come from a press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    host: String,
    id: String,
    what: What,
    /// The commit that was shown: GitHub refuses any other.
    head: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    TurnOn(Option<Method>),
    TurnOff,
    Merge(Option<Method>),
    Queue,
}

impl Change {
    /// Turning it off asks nothing.
    pub fn turn_off(pr: &PullRequest) -> Change {
        Change {
            host: pr.host.clone(),
            id: pr.id.clone(),
            what: What::TurnOff,
            head: pr.head.commit.clone(),
        }
    }

    pub fn under_way(&self) -> UnderWay {
        match self.what {
            What::TurnOn(_) => UnderWay::TurningOn,
            What::TurnOff => UnderWay::TurningOff,
            What::Merge(_) | What::Queue => UnderWay::Merging,
        }
    }

    /// GitHub's name of the request, and what goes in.
    fn request(&self) -> (&'static str, &'static str, Value) {
        let mut input = json!({ "pullRequestId": self.id });
        let (query, field, method) = match self.what {
            What::TurnOn(method) => (TURN_ON, "enablePullRequestAutoMerge", method),
            What::Merge(method) => (MERGE, "mergePullRequest", method),
            What::Queue => (QUEUE, "enqueuePullRequest", None),
            What::TurnOff => {
                return (TURN_OFF, "disablePullRequestAutoMerge", input);
            }
        };
        input["expectedHeadOid"] = json!(self.head);
        if let Some(method) = method {
            input["mergeMethod"] = json!(match method {
                Method::Squash => "SQUASH",
                Method::Merge => "MERGE",
                Method::Rebase => "REBASE",
            });
        }
        (query, field, input)
    }
}

const TURN_ON: &str = "mutation TurnOn($input:EnablePullRequestAutoMergeInput!){\
    enablePullRequestAutoMerge(input:$input){clientMutationId}}";
const TURN_OFF: &str = "mutation TurnOff($input:DisablePullRequestAutoMergeInput!){\
    disablePullRequestAutoMerge(input:$input){clientMutationId}}";
const MERGE: &str = "mutation Merge($input:MergePullRequestInput!){\
    mergePullRequest(input:$input){clientMutationId}}";
const QUEUE: &str = "mutation Queue($input:EnqueuePullRequestInput!){\
    enqueuePullRequest(input:$input){clientMutationId}}";

/// How a change ended that did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Nothing was changed.
    No(Trouble),
    /// No answer came: the next read says what happened.
    Lost(Trouble),
}

impl Gh {
    /// Makes the change, once. What it brought is for the next read to say
    /// (FR-019).
    pub fn change(&self, change: &Change) -> Result<(), Refused> {
        let (query, field, input) = change.request();
        self.mutate(&change.host, query, field, json!({ "input": input }))
    }
}

/// Who or what turned it off last: "By you", "By reviewer-a on GitHub", or
/// GitHub's own reason.
pub fn who_turned_off(pr: &PullRequest) -> Option<String> {
    let off = pr.merge.turned_off.as_ref()?;
    Some(match (&off.by, &off.reason) {
        _ if off.by_you => "By you".into(),
        (Some(by), _) => format!("By {by} on GitHub"),
        (None, Some(reason)) => reason.clone(),
        (None, None) => "GitHub gave no reason".into(),
    })
}

#[cfg(test)]
mod tests;
