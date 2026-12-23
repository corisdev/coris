//! The user's comments on plans (`069` US4), and the message that sends
//! them (contract `comment-message.md`).

use serde::{Deserialize, Serialize};

use crate::CommentState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanComment {
    pub id: u32,
    /// [`PlanReview::at`](super::PlanReview::at).
    pub plan: u64,
    /// The index of the part it is on.
    pub part: usize,
    /// The words it is about; never refreshed.
    pub quote: String,
    pub text: String,
    pub state: CommentState,
}

/// A session's comments on its plans, saved with it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanComments {
    next: u32,
    list: Vec<PlanComment>,
}

impl PlanComments {
    /// Adds a draft; `None` when the text is blank.
    pub fn add(&mut self, plan: u64, part: usize, quote: String, text: &str) -> Option<u32> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        self.next += 1;
        self.list.push(PlanComment {
            id: self.next,
            plan,
            part,
            quote: quote.trim().to_owned(),
            text: text.to_owned(),
            state: CommentState::Draft,
        });
        Some(self.next)
    }

    /// Changes a draft's text; false for a sent comment or blank text.
    pub fn edit(&mut self, id: u32, text: &str) -> bool {
        let text = text.trim();
        let draft = |c: &&mut PlanComment| c.id == id && c.state == CommentState::Draft;
        match self.list.iter_mut().find(draft) {
            Some(c) if !text.is_empty() => {
                c.text = text.to_owned();
                true
            }
            _ => false,
        }
    }

    /// Removes a draft; false for a sent comment.
    pub fn delete(&mut self, id: u32) -> bool {
        let before = self.list.len();
        self.list
            .retain(|c| c.id != id || c.state != CommentState::Draft);
        self.list.len() != before
    }

    /// Removes the drafts on `plan`.
    pub fn discard(&mut self, plan: u64) {
        self.list
            .retain(|c| c.plan != plan || c.state != CommentState::Draft);
    }

    pub fn get(&self, id: u32) -> Option<&PlanComment> {
        self.list.iter().find(|c| c.id == id)
    }

    /// The comments on `plan`, in its order.
    pub fn of(&self, plan: u64) -> Vec<&PlanComment> {
        let mut list: Vec<_> = self.list.iter().filter(|c| c.plan == plan).collect();
        list.sort_by_key(|c| (c.part, c.id));
        list
    }

    pub fn drafts(&self, plan: u64) -> usize {
        self.count(plan, CommentState::Draft)
    }

    pub fn sent(&self, plan: u64) -> usize {
        self.count(plan, CommentState::Sent)
    }

    fn count(&self, plan: u64, state: CommentState) -> usize {
        self.list
            .iter()
            .filter(|c| c.plan == plan && c.state == state)
            .count()
    }

    /// The drafts on `plan`: each quote and its comment, nothing else.
    pub fn message(&self, plan: u64) -> Option<String> {
        let blocks: Vec<String> = self
            .of(plan)
            .into_iter()
            .filter(|c| c.state == CommentState::Draft)
            .map(|c| {
                let quote: Vec<String> = c
                    .quote
                    .lines()
                    .map(|l| format!("> {l}").trim_end().to_owned())
                    .collect();
                format!("{}\n\n{}", quote.join("\n"), c.text)
            })
            .collect();
        (!blocks.is_empty()).then(|| blocks.join("\n\n"))
    }

    /// The drafts on `plan` are in a message Coris took.
    pub fn mark_sent(&mut self, plan: u64) {
        for c in self.list.iter_mut().filter(|c| c.plan == plan) {
            c.state = CommentState::Sent;
        }
    }
}
