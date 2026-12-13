//! The copy of a session Coris keeps, so a restored chat shows at once
//! without contacting the agent (research R7).

use serde::{Deserialize, Serialize};

use crate::{AgentError, Conversation, Entry, ReviewStore, SessionInfo, SessionState};

/// The version written by this build.
const VERSION: u32 = 1;

/// A saved session: no environment and no stderr, only what the user saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSession {
    pub version: u32,
    pub info: SessionInfo,
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub review: ReviewStore,
}

impl SavedSession {
    /// The copy of a live session: a live state is saved as Done, and
    /// pending permissions and running tool calls as Cancelled.
    pub fn from_live(
        info: &SessionInfo,
        conversation: &Conversation,
        review: &ReviewStore,
    ) -> Self {
        let mut info = info.clone();
        if !info.state.is_ended() {
            info.state = SessionState::Done;
        }
        info.connected = false;
        let mut conversation = conversation.clone();
        conversation.cancel_pending();
        SavedSession {
            version: VERSION,
            info,
            entries: conversation.entries().to_vec(),
            review: review.clone(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a saved session serialises")
    }

    pub fn from_json(json: &str) -> Result<Self, AgentError> {
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        let version = serde_json::from_str::<Version>(json)
            .map_err(|e| AgentError::Protocol(e.to_string()))?
            .version;
        if version != VERSION {
            return Err(AgentError::SavedVersion(version));
        }
        serde_json::from_str(json).map_err(|e| AgentError::Protocol(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ChangeTally, PermissionKind, PermissionRequest, PermissionState, RequestId, RunMode,
        SessionId, SessionWorkdir, Update,
    };

    fn info() -> SessionInfo {
        SessionInfo {
            id: SessionId("s-1-0".into()),
            agent_id: "claude-code".into(),
            agent_name: "Claude Code".into(),
            folder: "/w".into(),
            workdir: SessionWorkdir::Project("/w".into()),
            run_mode: RunMode::Chat,
            title: "Fix the bug".into(),
            created_at: 1,
            state: SessionState::NeedsApproval,
            connected: true,
            agent_session_id: Some("abc".into()),
            changes: ChangeTally::default(),
            modes: Default::default(),
            config: vec![],
            usage: crate::SessionUsage {
                context: Some((29_000, 200_000)),
                tokens: Some((184_000, 12_000)),
                cost: Some("$0.84".into()),
                spent: Some((84, "USD".into())),
            },
            closed: true,
            commands: vec![crate::SlashCommand {
                name: "review".into(),
                description: "Review the changes".into(),
                hint: None,
            }],
        }
    }

    #[test]
    fn a_saved_session_round_trips_with_pending_requests_cancelled() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("go".into()));
        c.apply(Update::Permission(PermissionRequest {
            id: RequestId(1),
            tool_call: "t".into(),
            title: "Run".into(),
            kind: PermissionKind::Command,
            command: None,
            diffs: vec![],
            options: vec![],
            state: PermissionState::Pending,
            reason: None,
        }));
        let saved = SavedSession::from_live(&info(), &c, &ReviewStore::default());
        let back = SavedSession::from_json(&saved.to_json()).unwrap();
        assert_eq!(back, saved);
        // Sessions saved before `reason` existed still load.
        let old = saved.to_json().replace(",\"reason\":null", "");
        assert!(!old.contains("reason"));
        assert_eq!(SavedSession::from_json(&old).unwrap(), saved);
        assert_eq!(back.info.state, SessionState::Done);
        assert!(!back.info.connected);
        assert_eq!(back.info.agent_session_id.as_deref(), Some("abc"));
        assert!(
            matches!(&back.entries[1], Entry::Permission(p) if p.state == PermissionState::Cancelled)
        );
    }

    #[test]
    fn an_unknown_version_is_refused() {
        let json =
            SavedSession::from_live(&info(), &Conversation::default(), &ReviewStore::default())
                .to_json()
                .replace("\"version\":1", "\"version\":99");
        assert!(matches!(
            SavedSession::from_json(&json),
            Err(AgentError::SavedVersion(99))
        ));
    }

    #[test]
    fn no_environment_is_saved() {
        let json =
            SavedSession::from_live(&info(), &Conversation::default(), &ReviewStore::default())
                .to_json();
        assert!(!json.contains("env"));
        assert!(!json.contains("stderr"));
    }
}
