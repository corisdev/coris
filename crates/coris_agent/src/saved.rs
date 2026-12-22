//! The copy of a session Coris keeps, so a restored chat shows at once
//! without contacting the agent (research R7).

use serde::{Deserialize, Serialize};

use crate::{
    AgentError, Comments, Conversation, Entry, ReviewStore, RunMode, SendState, SessionInfo,
    SessionState,
};

/// The version written by this build. Version 1 files still load.
const VERSION: u32 = 2;

/// A saved session: no environment and no stderr, only what the user saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSession {
    pub version: u32,
    pub info: SessionInfo,
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub review: ReviewStore,
    /// Line comments on the agent's diff (`030`); the caller sets them.
    #[serde(default)]
    pub comments: Comments,
}

impl SavedSession {
    /// The copy of a live session: a chat session open with its agent is
    /// saved as Idle, to continue on its next message as after the idle
    /// stop (`027` FR-005a); a terminal session as Done, since its program
    /// does not come back. Pending permissions and running tool calls are
    /// saved as Cancelled.
    pub fn from_live(
        info: &SessionInfo,
        conversation: &Conversation,
        review: &ReviewStore,
    ) -> Self {
        let mut info = info.clone();
        if !info.state.is_ended() {
            info.state = match info.run_mode {
                RunMode::Chat => SessionState::Idle,
                RunMode::Terminal => SessionState::Done,
            };
        }
        info.connected = false;
        info.queue.restored();
        let mut conversation = conversation.clone();
        conversation.cancel_pending();
        let mut entries = conversation.entries().to_vec();
        // A message not yet taken by the agent did not go out.
        for entry in &mut entries {
            if let Entry::User { state, .. } = entry
                && *state == SendState::Sending
            {
                *state = SendState::Failed {
                    reason: "Coris was closed".into(),
                };
            }
        }
        SavedSession {
            version: VERSION,
            info,
            entries,
            review: review.clone(),
            comments: Comments::default(),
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
        if version == 0 || version > VERSION {
            return Err(AgentError::SavedVersion(version));
        }
        let mut value: serde_json::Value =
            serde_json::from_str(json).map_err(|e| AgentError::Protocol(e.to_string()))?;
        if version == 1 {
            upgrade_v1(&mut value);
        }
        let mut saved: SavedSession =
            serde_json::from_value(value).map_err(|e| AgentError::Protocol(e.to_string()))?;
        saved.version = VERSION;
        saved.info.queue.restored();
        drop_repeated_subagents(&mut saved.entries);
        Ok(saved)
    }
}

/// Sessions resumed before the fix kept a blank copy of each ended
/// sub-agent per resume: a sub-agent call with no title whose id an
/// earlier call already has. Those copies go.
fn drop_repeated_subagents(entries: &mut Vec<Entry>) {
    let mut seen = std::collections::HashSet::new();
    entries.retain(|e| match e {
        Entry::Tool(t) if t.subagent.is_some() => {
            let first = seen.insert(t.id.clone());
            first || !t.title.is_empty()
        }
        _ => true,
    });
}

/// Version 1 kept a user message as `{"User": {"text": "…"}}`.
fn upgrade_v1(saved: &mut serde_json::Value) {
    let Some(entries) = saved.get_mut("entries").and_then(|e| e.as_array_mut()) else {
        return;
    };
    for entry in entries {
        let Some(user) = entry.get_mut("User").and_then(|u| u.as_object_mut()) else {
            continue;
        };
        if let Some(text) = user.remove("text") {
            user.insert("message".into(), serde_json::json!({ "text": text }));
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        ChangeTally, PermissionKind, PermissionRequest, PermissionState, RequestId, SessionId,
        SessionWorkdir, Update,
    };

    pub(crate) fn info() -> SessionInfo {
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
            in_terminal: false,
            changes: ChangeTally::default(),
            modes: Default::default(),
            config: vec![],
            usage: crate::SessionUsage {
                context: Some((29_000, 200_000)),
                tokens: Some((184_000, 12_000)),
                cost: Some("$0.84".into()),
                spent: Some((84, "USD".into())),
                ..Default::default()
            },
            closed: true,
            last_turn_ended_at: None,
            commands: vec![crate::SlashCommand {
                name: "review".into(),
                description: "Review the changes".into(),
                hint: None,
            }],
            title_set_by_user: true,
            read_only: false,
            done: false,
            queue: Default::default(),
            follow: false,
            caps: Default::default(),
            mcp: Vec::new(),
            parent: Some(SessionId("s-0-0".into())),
            attempt: None,
        }
    }

    #[test]
    fn a_saved_session_round_trips_with_pending_requests_cancelled() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt(crate::OutgoingMessage::text("go")));
        c.apply(Update::Accepted);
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
        assert_eq!(back.info.state, SessionState::Idle);
        assert!(!back.info.connected);
        assert_eq!(back.info.agent_session_id.as_deref(), Some("abc"));
        assert!(
            matches!(&back.entries[1], Entry::Permission(p) if p.state == PermissionState::Cancelled)
        );
    }

    #[test]
    fn blank_copies_of_a_sub_agent_left_by_resumes_are_dropped() {
        let call = |id: &str, title: &str| {
            Entry::Tool(crate::ToolCall {
                id: id.into(),
                kind: crate::ToolKind::Other,
                title: title.into(),
                status: crate::ToolStatus::Completed,
                locations: vec![],
                line: None,
                command: None,
                output: vec![],
                diffs: vec![],
                added: 0,
                removed: 0,
                started_at: 0,
                ended_at: Some(0),
                subagent: Some(crate::Subagent::default()),
                parent: None,
            })
        };
        let saved = SavedSession {
            version: VERSION,
            info: info(),
            entries: vec![
                call("a", "Map code"),
                call("b", ""),
                call("a", ""),
                call("a", ""),
            ],
            review: Default::default(),
            comments: Default::default(),
        };
        let back = SavedSession::from_json(&saved.to_json()).unwrap();
        // The first of each stays, even without a title.
        assert_eq!(back.entries, vec![call("a", "Map code"), call("b", "")]);
    }

    /// `027` FR-005a: a chat session open with its agent comes back Idle,
    /// an ended one as it ended, and a terminal session Done.
    #[test]
    fn a_live_chat_session_is_saved_as_idle_and_a_terminal_session_as_done() {
        let saved = |state: SessionState, run_mode: RunMode| {
            let mut live = info();
            live.state = state;
            live.run_mode = run_mode;
            SavedSession::from_live(&live, &Conversation::default(), &ReviewStore::default())
                .info
                .state
        };
        for live in [
            SessionState::Starting,
            SessionState::Idle,
            SessionState::Running,
            SessionState::NeedsApproval,
        ] {
            assert_eq!(saved(live.clone(), RunMode::Chat), SessionState::Idle);
            assert_eq!(saved(live, RunMode::Terminal), SessionState::Done);
        }
        let failed = SessionState::Failed {
            reason: "no".into(),
        };
        assert_eq!(saved(SessionState::Done, RunMode::Chat), SessionState::Done);
        assert_eq!(saved(failed.clone(), RunMode::Chat), failed);
    }

    /// `027` FR-027: the Done flag is kept with the saved session, and
    /// sessions saved before it existed load as not done.
    #[test]
    fn the_done_flag_is_saved_and_old_files_load_without_it() {
        let mut marked = info();
        marked.done = true;
        let saved =
            SavedSession::from_live(&marked, &Conversation::default(), &ReviewStore::default());
        assert!(SavedSession::from_json(&saved.to_json()).unwrap().info.done);
        let old = saved.to_json().replace(",\"done\":true", "");
        assert!(!old.contains("\"done\""));
        assert!(!SavedSession::from_json(&old).unwrap().info.done);
    }

    /// `027` FR-030: the end of the last turn is kept with the saved
    /// session, and sessions saved before it existed load without one.
    #[test]
    fn the_end_of_the_last_turn_is_saved_and_old_files_load_without_it() {
        let mut live = info();
        live.last_turn_ended_at = Some(42);
        let saved =
            SavedSession::from_live(&live, &Conversation::default(), &ReviewStore::default());
        let back = SavedSession::from_json(&saved.to_json()).unwrap();
        assert_eq!(back.info.last_turn_ended_at, Some(42));
        let old = saved.to_json().replace(",\"last_turn_ended_at\":42", "");
        assert!(!old.contains("last_turn_ended_at"));
        let back = SavedSession::from_json(&old).unwrap();
        assert_eq!(back.info.last_turn_ended_at, None);
    }

    /// `030` R1: a tool call's line is saved, and transcripts saved before
    /// it existed load without one.
    #[test]
    fn a_tool_calls_line_is_saved_and_old_files_load_without_it() {
        let mut c = Conversation::default();
        c.apply(Update::ToolCall(crate::conversation::ToolCallFields {
            id: "t".into(),
            locations: Some(vec!["/w/a.rs".into()]),
            line: Some(7),
            ..Default::default()
        }));
        let saved = SavedSession::from_live(&info(), &c, &ReviewStore::default());
        let line = |s: &SavedSession| match &s.entries[0] {
            Entry::Tool(t) => t.line,
            _ => panic!("a tool call"),
        };
        assert_eq!(
            line(&SavedSession::from_json(&saved.to_json()).unwrap()),
            Some(7)
        );
        let old = saved.to_json().replace(",\"line\":7", "");
        assert!(!old.contains("\"line\""));
        assert_eq!(line(&SavedSession::from_json(&old).unwrap()), None);
    }

    /// `030` US2.9: comments are saved, and sessions saved before them load
    /// without any.
    #[test]
    fn comments_are_saved_and_old_files_load_without_them() {
        let mut saved =
            SavedSession::from_live(&info(), &Conversation::default(), &ReviewStore::default());
        let old = saved.to_json();
        saved.comments.add(
            "a.rs".into(),
            crate::CommentSide::New,
            1..=1,
            "x".into(),
            "Why?",
        );
        saved.comments.mark_sent();
        saved.comments.add(
            "a.rs".into(),
            crate::CommentSide::New,
            2..=2,
            "y".into(),
            "And this?",
        );
        assert_eq!(SavedSession::from_json(&saved.to_json()).unwrap(), saved);
        let old = old.replace(",\"comments\":{\"next\":0,\"list\":[]}", "");
        assert!(!old.contains("comments"));
        assert_eq!(
            SavedSession::from_json(&old).unwrap().comments,
            Comments::default()
        );
    }

    /// `030` FR-001: following is off for a new session, saved with it,
    /// and off for sessions saved before it existed.
    #[test]
    fn following_is_saved_and_old_files_load_with_it_off() {
        assert!(!info().follow);
        let mut on = info();
        on.follow = true;
        let saved = SavedSession::from_live(&on, &Conversation::default(), &ReviewStore::default());
        assert!(
            SavedSession::from_json(&saved.to_json())
                .unwrap()
                .info
                .follow
        );
        let old = saved.to_json().replace(",\"follow\":true", "");
        assert!(!old.contains("\"follow\""));
        assert!(!SavedSession::from_json(&old).unwrap().info.follow);
    }

    #[test]
    fn an_unknown_version_is_refused() {
        let json =
            SavedSession::from_live(&info(), &Conversation::default(), &ReviewStore::default())
                .to_json()
                .replace("\"version\":2", "\"version\":99");
        assert!(matches!(
            SavedSession::from_json(&json),
            Err(AgentError::SavedVersion(99))
        ));
    }

    #[test]
    fn a_version_1_file_still_loads() {
        let json = r#"{"version":1,"info":INFO,"entries":[{"User":{"text":"go"}},
            {"Agent":{"text":"ok","message_id":null}},{"TurnEnd":{"at":5}}]}"#
            .replace("INFO", &serde_json::to_string(&info()).unwrap());
        let saved = SavedSession::from_json(&json).unwrap();
        assert_eq!(saved.version, VERSION);
        assert!(matches!(&saved.entries[0],
            Entry::User { message, state: SendState::Sent, .. } if message.text == "go"));
        assert!(matches!(&saved.entries[2], Entry::TurnEnd { at: 5, .. }));
    }

    #[test]
    fn a_message_not_yet_taken_is_saved_as_not_sent_and_the_queue_comes_back_paused() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt(crate::OutgoingMessage::text("go")));
        let mut live = info();
        let id = live.queue.push(
            crate::OutgoingMessage::text("later"),
            crate::QueueKind::AfterTurn,
        );
        live.queue.after_turn(crate::TurnOutcome::Ended);
        assert!(live.queue.rows()[0].sending && live.queue.rows()[0].id == id);
        let back = SavedSession::from_json(
            &SavedSession::from_live(&live, &c, &ReviewStore::default()).to_json(),
        )
        .unwrap();
        assert!(matches!(&back.entries[0],
            Entry::User { state: SendState::Failed { reason }, .. } if reason == "Coris was closed"));
        assert!(back.info.queue.paused() && !back.info.queue.rows()[0].sending);
        assert!(back.info.title_set_by_user);
    }

    #[test]
    fn image_bytes_and_cursors_are_not_saved() {
        use crate::{Attachment, AttachmentSource, AttachmentState};
        use std::sync::Arc;
        let mut c = Conversation::default();
        let mut message = crate::OutgoingMessage::text("look");
        message.attachments.push(Attachment {
            id: 1,
            name: "a.png".into(),
            size: 3,
            source: AttachmentSource::Image {
                mime: "image/png".into(),
                bytes: Some(Arc::from(&[1u8, 2, 3][..])),
            },
            state: AttachmentState::Ok,
        });
        c.apply(Update::UserPrompt(message));
        let json = SavedSession::from_live(&info(), &c, &ReviewStore::default()).to_json();
        assert!(!json.contains("bytes"));
        assert!(!json.contains("fork_cursor"));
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
