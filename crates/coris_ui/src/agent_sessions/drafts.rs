//! Drafts (`031`): hidden read-only sessions that write a commit message or
//! a pull request. The session's rules live in `coris_agent`
//! (`AgentProcess::open_draft`, `drafts`); this module runs them apart from
//! the session list and reports the reply by tag.

use std::path::{Path, PathBuf};

use coris_agent::{
    Conversation, Entry, OutgoingMessage, SessionEvent, SessionId, SessionState, TurnOutcome,
};
use gpui_kit::Context;

use super::{AgentSessions, AgentSessionsEvent};

/// Who asked for a draft.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DraftTag {
    /// The commit box of the repository at this root.
    Commit(PathBuf),
    /// A pull request dialog, by its id.
    PullRequest(u64),
}

/// One running draft: never listed, saved or counted.
pub struct DraftRun {
    pub tag: DraftTag,
    /// The agent whose process runs it.
    pub process: String,
    pub session: SessionId,
    pub agent_session: Option<String>,
    conversation: Conversation,
    /// The reply so far: the agent's latest message.
    pub text: String,
}

impl AgentSessions {
    /// Starts a draft by `agent` in `workdir` (`031` R1), replacing the one
    /// `tag` may already run. Its text comes as `DraftText`, its end as
    /// `DraftEnded`.
    pub fn start_draft(
        &mut self,
        agent: &str,
        workdir: &Path,
        prompt: String,
        tag: DraftTag,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.stop_draft(&tag, cx);
        self.ensure_process(agent, workdir, cx)?;
        let (process, _) = self.processes.get(agent).ok_or("The agent did not start")?;
        let session = SessionId::new();
        process.open_draft(session.clone(), workdir.to_path_buf());
        process.prompt(&session, OutgoingMessage::text(prompt));
        self.drafts.push(DraftRun {
            tag,
            process: agent.to_owned(),
            session,
            agent_session: None,
            conversation: Conversation::default(),
            text: String::new(),
        });
        Ok(())
    }

    /// Stops `tag`'s draft, if one runs; it reports nothing more.
    pub fn stop_draft(&mut self, tag: &DraftTag, cx: &mut Context<Self>) {
        if let Some(at) = self.drafts.iter().position(|d| d.tag == *tag) {
            self.end_draft(at, cx);
        }
    }

    /// Whether any draft runs on `agent`'s process.
    pub(super) fn drafts_on(&self, agent: &str) -> bool {
        self.drafts.iter().any(|d| d.process == agent)
    }

    /// A draft's session event: consumed whole, never seen by the list.
    pub(super) fn draft_event(
        &mut self,
        id: &SessionId,
        event: &SessionEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(at) = self.drafts.iter().position(|d| d.session == *id) else {
            return false;
        };
        let draft = &mut self.drafts[at];
        let outcome = match event {
            SessionEvent::AgentSessionId(acp) => {
                draft.agent_session = Some(acp.clone());
                return true;
            }
            SessionEvent::Conversation(changes) => {
                for (change, entry) in changes {
                    draft.conversation.mirror(*change, entry.clone());
                }
                let text = draft
                    .conversation
                    .entries()
                    .iter()
                    .rev()
                    .find_map(|e| match e {
                        Entry::Agent { text, .. } => Some(text.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                if text != draft.text {
                    draft.text = text.clone();
                    cx.emit(AgentSessionsEvent::DraftText {
                        tag: draft.tag.clone(),
                        text,
                    });
                }
                return true;
            }
            SessionEvent::TurnEnded(TurnOutcome::Ended) => Ok(draft.text.clone()),
            SessionEvent::TurnEnded(_) => Err("The agent could not answer".to_owned()),
            SessionEvent::State(SessionState::Failed { reason }) => Err(reason.clone()),
            SessionEvent::State(state) if state.is_ended() => {
                Err("The agent stopped before answering".to_owned())
            }
            _ => return true,
        };
        let tag = draft.tag.clone();
        self.end_draft(at, cx);
        cx.emit(AgentSessionsEvent::DraftEnded { tag, outcome });
        true
    }

    /// Closes and deletes the draft's session with the agent (`031` R1) and
    /// keeps it out of the agent's history.
    fn end_draft(&mut self, at: usize, cx: &mut Context<Self>) {
        let draft = self.drafts.remove(at);
        if let Some((process, _)) = self.processes.get(&draft.process) {
            process.close_side(&draft.session);
        }
        if let Some(acp) = draft.agent_session {
            self.hidden_forks.insert(acp);
        }
        cx.notify();
    }
}
