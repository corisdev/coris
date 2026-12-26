//! The queue of messages waiting for a turn to end (research R3).
//!
//! The queue is Coris's own, not the adapter's, so its rows can be edited,
//! reordered, paused and saved. Coris never sends a second prompt during a
//! turn: [`MessageQueue::after_turn`] hands out one row per finished turn.

use serde::{Deserialize, Serialize};

use crate::compose::OutgoingMessage;

/// When a queued message goes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueueKind {
    /// After the running turn (the default).
    AfterTurn,
    /// Into the running turn, at the agent's next step. Offered only when the
    /// agent advertises steering (FR-003); the UI checks.
    Steer,
}

/// How a turn ended, as far as the queue is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnOutcome {
    Ended,
    Stopped,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedMessage {
    pub id: u32,
    pub message: OutgoingMessage,
    pub kind: QueueKind,
    /// Being sent now: it can no longer be edited.
    #[serde(default)]
    pub sending: bool,
    /// The changes asked for a plan (`069`): the next message the agent
    /// gets, however its turn ends.
    #[serde(default)]
    pub next: bool,
    /// Why it waits for the user to start it: a message of a session that
    /// could not be delivered (`089`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<crate::between::KeptWhy>,
}

/// A row that is being sent cannot be edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("The message is being sent")]
pub struct Busy;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageQueue {
    #[serde(default)]
    rows: Vec<QueuedMessage>,
    #[serde(default)]
    paused: bool,
    #[serde(default)]
    next_id: u32,
}

impl MessageQueue {
    pub fn rows(&self) -> &[QueuedMessage] {
        &self.rows
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The findings its messages ask to fix (`087`).
    pub fn findings(&self) -> Vec<crate::FindingRef> {
        let findings = self.rows.iter().flat_map(|r| &r.message.findings);
        findings.map(|f| f.finding.clone()).collect()
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Adds a row at the end and returns its id.
    pub fn push(&mut self, message: OutgoingMessage, kind: QueueKind) -> u32 {
        self.next_id += 1;
        let id = self.next_id;
        self.rows.push(QueuedMessage {
            id,
            message,
            kind,
            sending: false,
            next: false,
            kept: None,
        });
        id
    }

    /// Adds a message of a session that could not be delivered: it waits
    /// until the user starts it, and with it what comes after (`089`).
    pub fn keep(&mut self, message: OutgoingMessage, why: crate::between::KeptWhy) -> u32 {
        let id = self.push(message, QueueKind::AfterTurn);
        self.rows.last_mut().expect("just added").kept = Some(why);
        self.paused = true;
        id
    }

    /// Adds a row that goes out when the turn ends, however it ends and even
    /// from a paused queue, before every other row (`069` FR-009).
    pub fn push_next(&mut self, message: OutgoingMessage) -> u32 {
        let id = self.push(message, QueueKind::AfterTurn);
        let row = self.rows.last_mut().expect("just added");
        row.next = true;
        let at = self
            .rows
            .iter()
            .take_while(|r| r.next && r.id != id)
            .count();
        self.move_to(id, at);
        id
    }

    pub fn remove(&mut self, id: u32) {
        self.rows.retain(|r| r.id != id);
        self.settle();
    }

    /// Moves a row to `index` (clamped to the end).
    pub fn move_to(&mut self, id: u32, index: usize) {
        let Some(from) = self.rows.iter().position(|r| r.id == id) else {
            return;
        };
        let row = self.rows.remove(from);
        self.rows.insert(index.min(self.rows.len()), row);
    }

    /// Replaces the text of a row. Refused while the row is being sent.
    pub fn edit(&mut self, id: u32, text: String) -> Result<(), Busy> {
        match self.rows.iter_mut().find(|r| r.id == id) {
            // The words of a session or of Coris are not the user's to change (`089`).
            Some(row) if row.sending || !row.message.is_users() => Err(Busy),
            Some(row) => {
                row.message.text = text;
                Ok(())
            }
            None => Ok(()),
        }
    }

    pub fn set_kind(&mut self, id: u32, kind: QueueKind) {
        let mut rows = self.rows.iter_mut();
        // A message of a session never goes into a running turn (`089`), nor
        // do the results of a split (`090`).
        if let Some(row) = rows.find(|r| r.id == id && !r.sending)
            && (kind == QueueKind::AfterTurn
                || (row.message.from.is_none() && row.message.results.is_none()))
        {
            row.kind = kind;
        }
    }

    /// What to send when a turn ends: one row after a normal end, none
    /// otherwise, and the queue pauses (FR-002). A paused queue stays paused.
    pub fn after_turn(&mut self, outcome: TurnOutcome) -> Option<QueuedMessage> {
        if outcome != TurnOutcome::Ended {
            self.paused = self.rows.iter().any(|r| !r.next);
        }
        if let Some(row) = self.rows.iter_mut().find(|r| r.next && !r.sending) {
            row.sending = true;
            return Some(row.clone());
        }
        if self.paused {
            return None;
        }
        self.take_next()
    }

    /// "Resume queue" on an idle session: unpauses and hands out the first row.
    pub fn resume(&mut self) -> Option<QueuedMessage> {
        self.paused = false;
        self.take_next()
    }

    /// "Resume queue" while a turn runs: the first row goes out when it ends.
    pub fn unpause(&mut self) {
        self.paused = false;
    }

    /// The row was accepted by the agent: it leaves the queue.
    pub fn sent(&mut self, id: u32) {
        self.rows.retain(|r| r.id != id);
        self.settle();
    }

    /// The row could not be sent: it goes back to waiting, paused.
    pub fn send_failed(&mut self, id: u32) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.id == id) {
            row.sending = false;
            // Not handed out again by itself: the turn that failed ends too.
            row.next = false;
            self.paused = true;
        }
    }

    pub fn clear(&mut self) {
        self.rows.clear();
        self.paused = false;
    }

    /// After a restore nothing is being sent and steers in flight are gone:
    /// the rows come back paused (spec Edge Cases).
    pub fn restored(&mut self) {
        for row in &mut self.rows {
            row.sending = false;
            row.next = false;
        }
        self.paused = !self.rows.is_empty();
    }

    fn take_next(&mut self) -> Option<QueuedMessage> {
        let row = self.rows.iter_mut().find(|r| !r.sending)?;
        row.sending = true;
        row.kept = None;
        Some(row.clone())
    }

    /// An empty queue is never paused.
    fn settle(&mut self) {
        if self.rows.is_empty() {
            self.paused = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(text: &str) -> OutgoingMessage {
        OutgoingMessage {
            text: text.into(),
            ..Default::default()
        }
    }

    fn queue(texts: &[&str]) -> (MessageQueue, Vec<u32>) {
        let mut q = MessageQueue::default();
        let ids = texts
            .iter()
            .map(|t| q.push(message(t), QueueKind::AfterTurn))
            .collect();
        (q, ids)
    }

    fn texts(q: &MessageQueue) -> Vec<&str> {
        q.rows().iter().map(|r| r.message.text.as_str()).collect()
    }

    /// `069` FR-009: whatever the outcome, before the others.
    #[test]
    fn a_next_row_goes_first_however_the_turn_ends() {
        for outcome in [
            TurnOutcome::Ended,
            TurnOutcome::Stopped,
            TurnOutcome::Cancelled,
            TurnOutcome::Failed,
        ] {
            let (mut q, _) = queue(&["a", "b"]);
            let first = q.push_next(message("x"));
            q.push_next(message("y"));
            assert_eq!(texts(&q), ["x", "y", "a", "b"]);
            assert_eq!(q.after_turn(outcome).unwrap().id, first);
            assert_eq!(q.paused(), outcome != TurnOutcome::Ended);
            q.sent(first);
            let second = q.after_turn(TurnOutcome::Ended).unwrap();
            assert_eq!(second.message.text, "y", "one row a turn, also paused");
            q.sent(second.id);
            let third = q.after_turn(TurnOutcome::Ended);
            assert_eq!(third.is_some(), outcome == TurnOutcome::Ended);
        }
    }

    #[test]
    fn a_lone_next_row_leaves_no_pause_and_is_an_ordinary_row_after_a_restart() {
        let mut q = MessageQueue::default();
        let id = q.push_next(message("x"));
        assert!(q.after_turn(TurnOutcome::Stopped).is_some());
        assert!(!q.paused());
        q.send_failed(id);
        assert!(q.paused());
        for outcome in [TurnOutcome::Failed, TurnOutcome::Ended] {
            assert!(q.after_turn(outcome).is_none(), "never sent in a loop");
        }

        q.push(message("a"), QueueKind::AfterTurn);
        q.restored();
        assert_eq!(texts(&q), ["x", "a"]);
        assert!(q.after_turn(TurnOutcome::Ended).is_none());
        assert_eq!(q.resume().unwrap().id, id);
    }

    #[test]
    fn one_row_is_sent_per_finished_turn_in_order() {
        let (mut q, _) = queue(&["a", "b"]);
        let first = q.after_turn(TurnOutcome::Ended).unwrap();
        assert_eq!(first.message.text, "a");
        q.sent(first.id);
        let second = q.after_turn(TurnOutcome::Ended).unwrap();
        assert_eq!(second.message.text, "b");
        q.sent(second.id);
        assert!(q.after_turn(TurnOutcome::Ended).is_none());
        assert!(q.is_empty());
    }

    #[test]
    fn a_row_being_sent_is_not_handed_out_again() {
        let (mut q, _) = queue(&["a", "b"]);
        let first = q.after_turn(TurnOutcome::Ended).unwrap();
        let again = q.after_turn(TurnOutcome::Ended).unwrap();
        assert_ne!(first.id, again.id);
        assert!(q.after_turn(TurnOutcome::Ended).is_none());
    }

    #[test]
    fn stop_cancel_and_failure_pause_the_queue() {
        for outcome in [
            TurnOutcome::Stopped,
            TurnOutcome::Cancelled,
            TurnOutcome::Failed,
        ] {
            let (mut q, _) = queue(&["a"]);
            assert!(q.after_turn(outcome).is_none());
            assert!(q.paused());
            // A later normal end does not resume it (US1.9).
            assert!(q.after_turn(TurnOutcome::Ended).is_none());
            assert_eq!(q.rows().len(), 1);
        }
    }

    #[test]
    fn an_empty_queue_is_never_paused() {
        let mut q = MessageQueue::default();
        assert!(q.after_turn(TurnOutcome::Stopped).is_none());
        assert!(!q.paused());
    }

    #[test]
    fn resume_unpauses_and_hands_out_the_first_row() {
        let (mut q, _) = queue(&["a", "b"]);
        q.after_turn(TurnOutcome::Stopped);
        let row = q.resume().unwrap();
        assert_eq!(row.message.text, "a");
        assert!(!q.paused());
    }

    #[test]
    fn unpause_waits_for_the_next_turn_end() {
        let (mut q, _) = queue(&["a"]);
        q.after_turn(TurnOutcome::Stopped);
        q.unpause();
        assert!(!q.paused());
        assert_eq!(q.after_turn(TurnOutcome::Ended).unwrap().message.text, "a");
    }

    #[test]
    fn removing_the_last_row_clears_the_pause() {
        let (mut q, ids) = queue(&["a"]);
        q.after_turn(TurnOutcome::Stopped);
        q.remove(ids[0]);
        assert!(!q.paused());
    }

    #[test]
    fn rows_are_reordered_edited_and_removed() {
        let (mut q, ids) = queue(&["a", "b", "c"]);
        q.move_to(ids[2], 0);
        assert_eq!(texts(&q), ["c", "a", "b"]);
        q.move_to(ids[2], 99);
        assert_eq!(texts(&q), ["a", "b", "c"]);
        q.edit(ids[1], "B".into()).unwrap();
        q.remove(ids[0]);
        assert_eq!(texts(&q), ["B", "c"]);
    }

    #[test]
    fn a_row_being_sent_cannot_be_edited() {
        let (mut q, _) = queue(&["a"]);
        let row = q.after_turn(TurnOutcome::Ended).unwrap();
        assert_eq!(q.edit(row.id, "x".into()), Err(Busy));
        assert_eq!(texts(&q), ["a"]);
    }

    #[test]
    fn kind_can_be_changed() {
        let (mut q, ids) = queue(&["a"]);
        q.set_kind(ids[0], QueueKind::Steer);
        assert_eq!(q.rows()[0].kind, QueueKind::Steer);
    }

    #[test]
    fn a_failed_send_returns_the_row_and_pauses() {
        let (mut q, _) = queue(&["a"]);
        let row = q.after_turn(TurnOutcome::Ended).unwrap();
        q.send_failed(row.id);
        assert!(q.paused());
        assert!(!q.rows()[0].sending);
    }

    #[test]
    fn restored_rows_are_paused_and_not_sending() {
        let (mut q, _) = queue(&["a"]);
        q.after_turn(TurnOutcome::Ended);
        let json = serde_json::to_string(&q).unwrap();
        let mut back: MessageQueue = serde_json::from_str(&json).unwrap();
        back.restored();
        assert!(back.paused());
        assert!(!back.rows()[0].sending);
    }

    #[test]
    fn ids_are_not_reused() {
        let (mut q, ids) = queue(&["a"]);
        q.remove(ids[0]);
        let id = q.push(message("b"), QueueKind::AfterTurn);
        assert_ne!(id, ids[0]);
    }

    #[test]
    fn clear_empties_and_unpauses() {
        let (mut q, _) = queue(&["a"]);
        q.after_turn(TurnOutcome::Stopped);
        q.clear();
        assert!(q.is_empty() && !q.paused());
    }

    /// `089`: what another session's agent wrote is not the user's to
    /// change, never joins a turn, and may wait for the user to start it.
    #[test]
    fn a_message_of_a_session_keeps_its_words_and_its_turn() {
        let from = |text: &str| OutgoingMessage {
            from: Some(crate::between::FromSession {
                peer: crate::between::Peer {
                    id: crate::SessionId("a".into()),
                    title: "API".into(),
                    agent: "Claude Code".into(),
                },
                step: 1,
            }),
            ..message(text)
        };
        let mut q = MessageQueue::default();
        let row = q.push(from("hi"), QueueKind::AfterTurn);
        assert!(q.edit(row, "other".into()).is_err());
        q.set_kind(row, QueueKind::Steer);
        assert_eq!(q.rows()[0].kind, QueueKind::AfterTurn);
        assert_eq!(texts(&q), ["hi"]);
        q.remove(row);

        let why = crate::between::KeptWhy::Closed;
        let kept = q.keep(from("wait"), why.clone());
        assert!(q.paused());
        assert_eq!(q.rows()[0].kept, Some(why));
        let json = serde_json::to_string(&q).unwrap();
        assert_eq!(serde_json::from_str::<MessageQueue>(&json).unwrap(), q);
        assert_eq!(q.rows()[0].id, kept);
    }
}
