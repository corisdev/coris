//! The copy of a session Coris keeps, so a restored chat shows at once
//! without contacting the agent (research R7).
//!
//! It is stored in parts (`070`): a head, one row per entry and one per file
//! of the review. [`SaveState`] works out which parts a save needs. Sessions
//! saved before that are one JSON text ([`SavedSession::from_json`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::review::FileChange;
use crate::{
    AgentError, BackgroundTask, Comments, Conversation, Entry, Findings, PlanComments, ReviewStore,
    RunMode, SessionInfo, SessionState, TaskId, TaskList,
};

/// The newest version of a session in one text. Version 1 still loads.
const VERSION: u32 = 2;
/// The version of a head, for a session in parts.
const HEAD_VERSION: u32 = 3;

/// Parts that differ from the saved copy. They say nothing of what a store
/// holds, so any two are equal.
#[derive(Debug, Clone, Default)]
pub(crate) struct Marks<K>(pub(crate) BTreeSet<K>);

impl<K> PartialEq for Marks<K> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl<K> Eq for Marks<K> {}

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
    /// Comments on the agent's plans (`069`); the caller sets them.
    #[serde(default)]
    pub plan_comments: PlanComments,
    /// The user's part of the code reviews (`087`); the caller sets it.
    #[serde(default, skip_serializing_if = "Findings::is_empty")]
    pub findings: Findings,
    /// The background tasks (`073`), for [`TaskList::from_saved`].
    #[serde(default)]
    pub tasks: Vec<BackgroundTask>,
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
        SavedSession {
            version: VERSION,
            info: saved_info(info),
            entries: conversation.entries().iter().map(Entry::to_saved).collect(),
            review: review.clone(),
            comments: Comments::default(),
            plan_comments: PlanComments::default(),
            findings: Findings::default(),
            tasks: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a saved session serialises")
    }

    pub fn from_json(json: &str) -> Result<Self, AgentError> {
        let version = version(json)?;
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
        restore(&mut saved.info);
        drop_repeated_subagents(&mut saved.entries);
        Ok(saved)
    }

    /// A session stored in parts, and what its next save starts from.
    pub fn from_rows(rows: SavedRows) -> Result<(Self, SaveState), AgentError> {
        let unreadable = |e: serde_json::Error| AgentError::Protocol(e.to_string());
        let version = version(&rows.head)?;
        if version != HEAD_VERSION {
            return Err(AgentError::SavedVersion(version));
        }
        let head: Head = serde_json::from_str(&rows.head).map_err(unreadable)?;
        let missing = || AgentError::Protocol("its saved copy is not complete".into());
        if !rows.entries.iter().map(|(ix, _)| *ix).eq(0..head.entries) {
            return Err(missing());
        }
        let entries: Vec<Entry> = rows
            .entries
            .iter()
            .map(|(_, json)| serde_json::from_str(json))
            .collect::<Result<_, _>>()
            .map_err(unreadable)?;
        let files = rows
            .files
            .into_iter()
            .filter_map(|(turn, path, json)| Some((turn, path, json?)))
            .map(|(turn, path, json)| Ok((turn, path.into(), serde_json::from_str(&json)?)))
            .collect::<Result<_, _>>()
            .map_err(unreadable)?;
        let tasks = rows
            .tasks
            .iter()
            .filter_map(|(_, json)| json.as_deref())
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()
            .map_err(unreadable)?;
        let review = ReviewStore::from_files(head.turns, files).ok_or_else(missing)?;
        let mut saved = SavedSession {
            version: VERSION,
            info: head.info,
            entries,
            review,
            comments: head.comments,
            plan_comments: head.plan_comments,
            findings: head.findings,
            tasks,
        };
        restore(&mut saved.info);
        if let Some(turn) = interrupted_turn(&saved.entries, &saved.review) {
            saved.entries.push(Entry::TurnSummary { turn });
        }
        let state = SaveState {
            form: Form::Parts {
                entries: head.entries,
            },
            ..SaveState::default()
        };
        Ok((saved, state))
    }
}

/// Nothing of the session goes on by itself after a restart.
fn restore(info: &mut SessionInfo) {
    info.queue.restored();
    if let Some(split) = &mut info.split {
        split.restored();
    }
}

fn version(json: &str) -> Result<u32, AgentError> {
    #[derive(Deserialize)]
    struct Version {
        version: u32,
    }
    serde_json::from_str::<Version>(json)
        .map(|v| v.version)
        .map_err(|e| AgentError::Protocol(e.to_string()))
}

/// See [`SavedSession::from_live`].
fn saved_info(info: &SessionInfo) -> SessionInfo {
    let mut info = info.clone();
    if !info.state.is_ended() {
        info.state = match info.run_mode {
            RunMode::Chat => SessionState::Idle,
            RunMode::Terminal => SessionState::Done,
        };
    }
    info.connected = false;
    info.queue.restored();
    info
}

/// The turn that was running when the session was last saved, when it left
/// changes to decide on: it has no summary, where the chat offers Review,
/// Keep and Reject (`070` R10).
fn interrupted_turn(entries: &[Entry], review: &ReviewStore) -> Option<u32> {
    let asked = entries.iter().rposition(Entry::begins_turn)?;
    let ended = entries[asked..]
        .iter()
        .any(|e| matches!(e, Entry::TurnEnd { .. }));
    let turn = *review.turns().last()?;
    let summarised = entries.iter().any(|e| match e {
        Entry::TurnSummary { turn: t } => *t == turn,
        Entry::Restore(restore) => restore.turns().contains(&turn),
        _ => false,
    });
    (!ended && !summarised && review.pending(turn) > 0).then_some(turn)
}

/// What a session in parts holds beside its entries and files.
#[derive(Serialize, Deserialize)]
struct Head {
    version: u32,
    info: SessionInfo,
    comments: Comments,
    #[serde(default)]
    plan_comments: PlanComments,
    #[serde(default, skip_serializing_if = "Findings::is_empty")]
    findings: Findings,
    /// How many entries there are: rows `0..entries`.
    entries: usize,
    /// The review's turns, in order, also one with no file left.
    turns: Vec<u32>,
}

/// The rows of a session, or those a save writes; JSON texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRows {
    /// Every part is here: nothing stored before is kept.
    pub whole: bool,
    pub head: String,
    /// Entries stored at or past it are gone.
    pub len: usize,
    pub entries: Vec<(usize, String)>,
    /// By turn and path; `None` is a file no longer in the review.
    pub files: Vec<(u32, String, Option<String>)>,
    /// By the task's id; `None` is a task no longer kept.
    pub tasks: Vec<(String, Option<String>)>,
}

/// The parts of one save, all as they were at one moment.
pub struct SessionSave {
    whole: bool,
    info: SessionInfo,
    comments: Comments,
    plan_comments: PlanComments,
    findings: Findings,
    turns: Vec<u32>,
    len: usize,
    parts: Parts,
    tasks: Vec<(TaskId, Option<BackgroundTask>)>,
}

impl SessionSave {
    /// The rows to write. Slow for a long session: not on the interface's
    /// thread.
    pub fn into_rows(self) -> Result<SavedRows, AgentError> {
        let unsavable = |e: serde_json::Error| AgentError::Protocol(e.to_string());
        let head = Head {
            version: HEAD_VERSION,
            info: self.info,
            comments: self.comments,
            plan_comments: self.plan_comments,
            findings: self.findings,
            entries: self.len,
            turns: self.turns,
        };
        let entries = self.parts.entries.iter();
        let files = self.parts.files.into_iter();
        Ok(SavedRows {
            whole: self.whole,
            head: serde_json::to_string(&head).map_err(unsavable)?,
            len: self.len,
            entries: entries
                .map(|(ix, entry)| Ok((*ix, serde_json::to_string(entry)?)))
                .collect::<Result<_, _>>()
                .map_err(unsavable)?,
            files: files
                .map(|((turn, path), change)| {
                    let path = path.into_os_string().into_string().map_err(|path| {
                        let path = PathBuf::from(path);
                        AgentError::Protocol(format!("{} is not UTF-8", path.display()))
                    })?;
                    let change = change.map(|c| serde_json::to_string(&c));
                    Ok((turn, path, change.transpose().map_err(unsavable)?))
                })
                .collect::<Result<_, AgentError>>()?,
            tasks: self
                .tasks
                .into_iter()
                .map(|(id, task)| {
                    let json = task.map(|t| serde_json::to_string(&t));
                    Ok((id.0, json.transpose()?))
                })
                .collect::<Result<_, _>>()
                .map_err(unsavable)?,
        })
    }
}

#[derive(Default)]
struct Parts {
    entries: BTreeMap<usize, Entry>,
    files: BTreeMap<(u32, PathBuf), Option<FileChange>>,
}

/// How a session is stored now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Form {
    #[default]
    New,
    /// One JSON text, from before `070`.
    Old,
    /// In parts, with rows for this many entries.
    Parts { entries: usize },
}

/// The parts of the save under way.
struct Writing {
    len: usize,
    entries: Vec<usize>,
    files: Vec<(u32, PathBuf)>,
    tasks: Vec<TaskId>,
}

/// What a step of [`SaveState::collect`] came to.
pub enum Collected {
    /// A save of this session is still under way.
    Busy,
    /// Call again, after giving the thread back.
    More,
    Ready(Box<SessionSave>),
}

/// Works out a session's saves; one for each live session. The default is
/// a session never saved.
#[derive(Default)]
pub struct SaveState {
    form: Form,
    /// The parts copied so far for the next save.
    taking: Option<Parts>,
    writing: Option<Writing>,
}

impl SaveState {
    /// A session loaded with [`SavedSession::from_json`].
    pub fn old() -> Self {
        SaveState {
            form: Form::Old,
            ..Self::default()
        }
    }

    /// Stored as an earlier Coris left it.
    pub fn is_old(&self) -> bool {
        self.form == Form::Old
    }

    /// Copies the parts that changed since the last save, for about
    /// `budget`, at least one part a call. Parts that change between two
    /// calls are copied again, so a save holds them all as they are when
    /// it is [`Collected::Ready`].
    pub fn collect(
        &mut self,
        info: &SessionInfo,
        conversation: &mut Conversation,
        review: &mut ReviewStore,
        (comments, plan_comments, findings): (&Comments, &PlanComments, &Findings),
        tasks: &mut TaskList,
        budget: Duration,
    ) -> Collected {
        if self.writing.is_some() {
            return Collected::Busy;
        }
        let begun = Instant::now();
        if self.taking.is_none() {
            let stored = match self.form {
                Form::Parts { entries } => entries,
                Form::New | Form::Old => {
                    review.mark_all_unsaved();
                    tasks.mark_all_unsaved();
                    0
                }
            };
            conversation.mark_unsaved(stored..conversation.entries().len());
        }
        let parts = self.taking.get_or_insert_default();
        loop {
            if let Some((ix, entry)) = conversation.take_unsaved() {
                parts.entries.insert(ix, entry);
            } else if let Some((file, change)) = review.take_unsaved() {
                parts.files.insert(file, change);
            } else {
                break;
            }
            if begun.elapsed() >= budget {
                return Collected::More;
            }
        }
        let mut parts = self.taking.take().unwrap_or_default();
        let len = conversation.entries().len();
        // Copied before a cut.
        parts.entries.split_off(&len);
        let tasks = tasks.take_unsaved();
        self.writing = Some(Writing {
            len,
            entries: parts.entries.keys().copied().collect(),
            files: parts.files.keys().cloned().collect(),
            tasks: tasks.iter().map(|(id, _)| id.clone()).collect(),
        });
        Collected::Ready(Box::new(SessionSave {
            whole: !matches!(self.form, Form::Parts { .. }),
            info: saved_info(info),
            comments: comments.clone(),
            plan_comments: plan_comments.clone(),
            findings: findings.clone(),
            turns: review.turns(),
            len,
            parts,
            tasks,
        }))
    }

    /// The save under way was written.
    pub fn saved(&mut self) {
        if let Some(writing) = self.writing.take() {
            self.form = Form::Parts {
                entries: writing.len,
            };
        }
    }

    /// The save under way failed: its parts are for the next one. `missing`:
    /// nothing is stored of the session, so the next save is whole.
    pub fn failed(
        &mut self,
        missing: bool,
        conversation: &mut Conversation,
        review: &mut ReviewStore,
        tasks: &mut TaskList,
    ) {
        if let Some(writing) = self.writing.take() {
            conversation.mark_unsaved(writing.entries);
            review.mark_unsaved(writing.files);
            tasks.mark_unsaved(writing.tasks);
            if missing {
                self.form = Form::New;
            }
        }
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
        ChangeTally, PermissionKind, PermissionRequest, PermissionState, RequestId, SendState,
        SessionId, SessionWorkdir, Update,
    };

    pub(crate) fn info() -> SessionInfo {
        SessionInfo {
            id: SessionId("s-1-0".into()),
            agent_id: "claude-code".into(),
            agent_name: "Claude Code".into(),
            folder: "/w".into(),
            workdir: SessionWorkdir::Project("/w".into()),
            extra_folders: vec!["/web".into()],
            run_mode: RunMode::Chat,
            title: "Fix the bug".into(),
            created_at: 1,
            state: SessionState::NeedsApproval,
            connected: true,
            agent_session_id: Some("abc".into()),
            in_terminal: false,
            remote_control: None,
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
            pull_request: None,
            split: None,
            part: None,
            mode: None,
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
                mcp: None,
                pictures: vec![],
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
            plan_comments: Default::default(),
            findings: Default::default(),
            tasks: Vec::new(),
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
        let old = old
            .replace(",\"comments\":{\"next\":0,\"list\":[]}", "")
            .replace(",\"plan_comments\":{\"next\":0,\"list\":[]}", "");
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

    /// `089`: calls about other sessions, and the messages of one, come back
    /// as they were; one that waited for the user has ended.
    #[test]
    fn what_went_between_sessions_is_saved_and_a_waiting_call_as_ended() {
        use crate::between::{
            By, FromSession, How, KeptWhy, Peer, SessionCall, SessionStep, StepState, Why,
        };
        let peer = Peer {
            id: SessionId("s-2-0".into()),
            title: "API".into(),
            agent: "Codex".into(),
        };
        let step = |id: u64, state| SessionStep {
            id: RequestId(id),
            at: id,
            tool_call: Some(format!("t{id}")),
            call: SessionCall::Message { text: "hi".into() },
            with: Some(peer.clone()),
            state,
        };
        let from = || crate::OutgoingMessage {
            from: Some(FromSession {
                peer: peer.clone(),
                step: 7,
            }),
            ..crate::OutgoingMessage::text("/clear")
        };
        let done = StepState::Done {
            by: By::Pair,
            how: How::Kept(KeptWhy::NoStart("no npx".into())),
        };
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt(from()));
        c.apply(Update::Session(Box::new(step(1, StepState::Waiting))));
        c.apply(Update::Session(Box::new(step(1, done.clone()))));
        c.apply(Update::Session(Box::new(step(2, StepState::Held))));
        assert_eq!(
            c.entries().len(),
            3,
            "a call that waited goes on in its place"
        );
        assert_eq!(c.waiting_steps().count(), 1);
        assert!(c.is_step("t1") && !c.is_step("t3"));
        assert_eq!(c.sent_text(0), None);
        let mut live = info();
        live.queue.keep(from(), KeptWhy::Closed);
        let saved = SavedSession::from_live(&live, &c, &ReviewStore::default());
        let back = SavedSession::from_json(&saved.to_json()).unwrap();
        assert_eq!(back, saved);
        assert!(matches!(&back.entries[0], Entry::User { message, .. } if *message == from()));
        assert!(matches!(&back.entries[1], Entry::Session(s) if s.state == done));
        assert!(matches!(&back.entries[2],
            Entry::Session(s) if s.state == StepState::NotDone(Why::TurnEnded)));
        assert_eq!(back.info.queue.rows()[0].kept, Some(KeptWhy::Closed));
    }

    /// `082` FR-008: the line stays as text; what ran when Coris was closed
    /// was stopped.
    #[test]
    fn the_tests_after_a_turn_are_saved_and_do_not_go_on() {
        use crate::{TestsLine, TestsState, TestsStopped};
        let line = |id, state| TestsLine {
            id,
            what: vec!["api".into()],
            state,
            notes: vec!["without unsaved changes".into()],
        };
        let done = TestsState::Done {
            passed: 41,
            failed: 2,
            skipped: 0,
            ms: 12_000,
            at: 5,
        };
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("fix it".into()));
        c.apply(Update::Tests(line(1, TestsState::Running { since: 1 })));
        c.apply(Update::Tests(line(1, done.clone())));
        assert_eq!(c.tests_line(), Some(&line(1, done.clone())));
        c.apply(Update::UserPrompt("and that".into()));
        assert_eq!(c.tests_line(), None, "another turn began");
        c.apply(Update::Tests(line(2, TestsState::Running { since: 9 })));
        assert_eq!(c.entries().len(), 4);
        let saved = SavedSession::from_live(&info(), &c, &ReviewStore::default());
        let back = SavedSession::from_json(&saved.to_json()).unwrap();
        assert_eq!(back.entries[1], Entry::Tests(line(1, done)));
        let stopped = TestsState::Stopped {
            why: TestsStopped::Closed,
            passed: 0,
        };
        assert_eq!(back.entries[3], Entry::Tests(line(2, stopped)));
        let copy = crate::transcript::session_context(&back);
        assert!(!copy.contains("Tests of api") && !copy.contains("failed"));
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

    /// `069` FR-012: in both forms, and sessions saved before load without.
    #[test]
    fn plans_answers_and_their_comments_are_saved() {
        use crate::PermissionOptionKind;
        use crate::testing::claude_plan_options;
        let mut live = Live::new();
        let request = |id: u64| PermissionRequest {
            id: RequestId(id),
            tool_call: format!("t{id}"),
            title: "Approve Plan".into(),
            kind: PermissionKind::Plan,
            command: None,
            diffs: vec![],
            options: claude_plan_options()
                .into_iter()
                .map(|(id, label, kind)| crate::PermissionOption {
                    id: id.into(),
                    kind,
                    label: label.into(),
                })
                .collect(),
            state: PermissionState::Pending,
            reason: None,
        };
        let decided = |id: u64, option: &str, kind| Update::PermissionState {
            id: RequestId(id),
            state: PermissionState::Decided {
                option: option.into(),
                kind,
            },
        };
        let ask = |id: u64| Update::PlanRequest {
            request: request(id),
            text: format!("# Plan {id}\n\n1. a step"),
        };
        for update in [
            Update::PlanText {
                id: "p".into(),
                text: "only shown".into(),
            },
            ask(1),
            decided(1, "reject", PermissionOptionKind::RejectOnce),
            ask(2),
            decided(2, "exit-plan-default", PermissionOptionKind::AllowOnce),
            ask(3),
            Update::PermissionDismissed { id: RequestId(3) },
            ask(4),
        ] {
            for change in live.conversation.clone().apply(update.clone()) {
                let mut next = live.conversation.clone();
                next.apply(update.clone());
                live.conversation
                    .mirror(change, next.entries()[change.index()].clone());
            }
        }
        let plan = live.conversation.newest_plan().unwrap().1.at;
        live.plan_comments.add(plan, 0, "a step".into(), "why?");
        live.save();
        let states = |s: &SavedSession| -> Vec<crate::PlanState> {
            s.entries
                .iter()
                .filter_map(|e| match e {
                    Entry::PlanReview(p) => Some(p.state()),
                    _ => None,
                })
                .collect()
        };
        use crate::PlanState::*;
        let parts = live.load();
        assert_eq!(
            states(&parts),
            [Shown, ChangesAsked, Approved, ChangesAsked, NotAnswered],
            "the one still waiting was not answered"
        );
        assert_eq!(parts.plan_comments.drafts(plan), 1);

        let mut whole =
            SavedSession::from_live(&info(), &live.conversation, &ReviewStore::default());
        whole.plan_comments = live.plan_comments.clone();
        let json = whole.to_json();
        let back = SavedSession::from_json(&json).unwrap();
        assert_eq!(states(&back), states(&parts));
        assert_eq!(back.plan_comments, live.plan_comments);

        let mut old = live.stored.clone().unwrap();
        let mut head: serde_json::Value = serde_json::from_str(&old.head).unwrap();
        head.as_object_mut()
            .unwrap()
            .remove("plan_comments")
            .unwrap();
        old.head = head.to_string();
        let (old, _) = SavedSession::from_rows(old).unwrap();
        assert_eq!(old.plan_comments, PlanComments::default());
    }

    /// `087` FR-009: the card, and what the user did with it.
    #[test]
    fn a_code_review_comes_back_with_its_states() {
        let list = serde_json::json!({ "findings": [
            { "file": "a.rs", "summary": "One.", "line": 3 },
            { "file": "b.rs", "summary": "Two." },
        ] });
        let report = crate::findings::read(&list).unwrap();
        let review = crate::CodeReview::new("r".into(), 7, Some("/code-review".into()), report);
        let refs: Vec<_> = review
            .findings
            .iter()
            .map(|f| review.reference(f))
            .collect();
        let card = Entry::CodeReview(Box::new(review));
        let mut live = Live::new();
        live.push(card.clone());
        live.findings.dismiss(&refs[..1]);
        live.findings.begin(4, 40, refs[1..].to_vec());
        live.findings.end(4, vec!["/w/b.rs".into()], "Done.".into());
        live.save();
        let parts = live.load();
        assert_eq!(parts.entries, [card]);
        assert_eq!(parts.findings, live.findings);
        let back = SavedSession::from_json(&parts.to_json()).unwrap();
        assert_eq!(
            (back.entries, back.findings),
            (parts.entries, parts.findings)
        );

        let mut old = live.stored.clone().unwrap();
        let mut head: serde_json::Value = serde_json::from_str(&old.head).unwrap();
        head.as_object_mut().unwrap().remove("findings").unwrap();
        old.head = head.to_string();
        let (old, _) = SavedSession::from_rows(old).unwrap();
        assert!(old.findings.is_empty());
    }

    // Sessions in parts (`070`).

    /// A live session and what is stored of it.
    #[derive(Default)]
    struct Live {
        info: Option<SessionInfo>,
        conversation: Conversation,
        review: ReviewStore,
        comments: Comments,
        plan_comments: PlanComments,
        findings: Findings,
        tasks: TaskList,
        state: SaveState,
        stored: Option<SavedRows>,
    }

    impl Live {
        fn new() -> Self {
            Live {
                info: Some(info()),
                ..Live::default()
            }
        }

        fn step(&mut self, budget: Duration) -> Collected {
            self.state.collect(
                self.info.as_ref().unwrap(),
                &mut self.conversation,
                &mut self.review,
                (&self.comments, &self.plan_comments, &self.findings),
                &mut self.tasks,
                budget,
            )
        }

        fn rows(&mut self) -> SavedRows {
            loop {
                match self.step(Duration::MAX) {
                    Collected::Ready(save) => return save.into_rows().unwrap(),
                    Collected::More => {}
                    Collected::Busy => panic!("a save is under way"),
                }
            }
        }

        /// Stores `rows` as the database does.
        fn store(&mut self, rows: SavedRows) {
            let mut entries = BTreeMap::new();
            let mut files = BTreeMap::new();
            let mut tasks = BTreeMap::new();
            if !rows.whole {
                let stored = self.stored.take().expect("a session to add to");
                entries.extend(stored.entries);
                files.extend(stored.files.into_iter().map(|(t, p, j)| ((t, p), j)));
                tasks.extend(stored.tasks);
            }
            tasks.extend(rows.tasks);
            tasks.retain(|_, json| json.is_some());
            entries.extend(rows.entries);
            entries.split_off(&rows.len);
            files.extend(rows.files.into_iter().map(|(t, p, j)| ((t, p), j)));
            files.retain(|_, json| json.is_some());
            self.stored = Some(SavedRows {
                whole: true,
                entries: entries.into_iter().collect(),
                files: files.into_iter().map(|((t, p), j)| (t, p, j)).collect(),
                tasks: tasks.into_iter().collect(),
                ..rows
            });
        }

        fn save(&mut self) -> SavedRows {
            let rows = self.rows();
            self.store(rows.clone());
            self.state.saved();
            rows
        }

        fn load(&self) -> SavedSession {
            SavedSession::from_rows(self.stored.clone().unwrap())
                .unwrap()
                .0
        }

        /// The same session saved whole.
        fn whole(&self) -> SavedSession {
            let mut other = Live {
                info: self.info.clone(),
                conversation: self.conversation.clone(),
                review: self.review.clone(),
                comments: self.comments.clone(),
                plan_comments: self.plan_comments.clone(),
                findings: self.findings.clone(),
                tasks: self.tasks.clone(),
                ..Live::default()
            };
            other.save();
            other.load()
        }

        fn push(&mut self, entry: Entry) {
            let at = self.conversation.entries().len();
            self.conversation.mirror(Change::Appended(at), entry);
        }
    }

    use crate::{Change, ChangeSource, ToolCall, ToolKind, ToolStatus};
    use std::path::Path;

    fn said(text: &str) -> Entry {
        Entry::Agent {
            text: text.into(),
            message_id: None,
            at: 1,
        }
    }

    fn asked(text: &str) -> Entry {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt(crate::OutgoingMessage::text(text)));
        c.apply(Update::Accepted);
        c.entries()[0].clone()
    }

    fn tool(id: &str, status: ToolStatus) -> Entry {
        Entry::Tool(ToolCall {
            id: id.into(),
            kind: ToolKind::Run,
            title: "Run".into(),
            status,
            locations: vec![],
            line: None,
            command: None,
            output: vec![],
            diffs: vec![],
            added: 0,
            removed: 0,
            started_at: 0,
            ended_at: None,
            subagent: None,
            parent: None,
            mcp: None,
            pictures: vec![],
        })
    }

    fn indexes(rows: &SavedRows) -> Vec<usize> {
        rows.entries.iter().map(|(ix, _)| *ix).collect()
    }

    const TEXT: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\n";

    fn write(review: &mut ReviewStore, turn: u32, path: &str, after: &str) {
        let source = ChangeSource::FsWrite;
        review.record(turn, Path::new(path), Some(TEXT), Some(after), source);
    }

    #[test]
    fn a_save_holds_only_the_parts_that_changed() {
        let mut live = Live::new();
        for i in 0..5 {
            live.push(said(&format!("{i}")));
        }
        write(&mut live.review, 1, "/w/a.rs", "ONE\n");
        write(&mut live.review, 1, "/w/b.rs", "ONE\n");
        let first = live.save();
        assert!(first.whole);
        assert_eq!(indexes(&first), [0, 1, 2, 3, 4]);
        // US1.2: a new name writes no entry and no file.
        live.info.as_mut().unwrap().title = "Another".into();
        let renamed = live.save();
        assert!(!renamed.whole && renamed.entries.is_empty() && renamed.files.is_empty());
        // US1.3: a new entry; then an early one that changes late.
        live.push(said("5"));
        assert_eq!(indexes(&live.save()), [5]);
        live.conversation.mirror(Change::Changed(1), said("late"));
        assert_eq!(indexes(&live.save()), [1]);
        // A decision writes its file only; a file whose changes are gone is
        // deleted.
        live.review.keep(1, Path::new("/w/b.rs"), None);
        let kept = live.save();
        assert_eq!(kept.files.len(), 1);
        assert_eq!(kept.files[0].1, "/w/b.rs");
        write(&mut live.review, 1, "/w/a.rs", TEXT);
        assert_eq!(live.save().files, [(1, "/w/a.rs".to_owned(), None)]);
        let last = live.save();
        assert!(last.entries.is_empty() && last.files.is_empty());
        assert_eq!(live.load(), live.whole());
        assert_eq!(live.load().info.title, "Another");
    }

    #[test]
    fn a_cut_or_cleared_conversation_brings_nothing_back() {
        let mut live = Live::new();
        for i in 0..6 {
            live.push(said(&format!("{i}")));
        }
        live.save();
        live.conversation.mirror(Change::Changed(5), said("x"));
        live.conversation.mirror(Change::Truncated(3), said(""));
        assert!(live.save().entries.is_empty());
        assert_eq!(live.load().entries.len(), 3);
        live.push(said("new"));
        live.save();
        assert_eq!(live.load().entries[3], said("new"));
        // Cut below what is stored and grown again before the save.
        live.conversation.mirror(Change::Truncated(1), said(""));
        live.push(said("again"));
        assert_eq!(indexes(&live.save()), [1]);
        assert_eq!(live.load().entries, [said("0"), said("again")]);
        live.conversation.clear();
        live.save();
        assert!(live.load().entries.is_empty());
        live.push(said("after"));
        live.save();
        assert_eq!(live.load(), live.whole());
    }

    #[test]
    fn a_save_taken_in_steps_is_of_its_last_moment() {
        let mut live = Live::new();
        for i in 0..6 {
            live.push(said(&format!("{i}")));
        }
        assert!(matches!(live.step(Duration::ZERO), Collected::More));
        assert!(matches!(live.step(Duration::ZERO), Collected::More));
        // An entry already copied changes, and the last two go.
        live.conversation.mirror(Change::Changed(0), said("zero"));
        live.conversation.mirror(Change::Truncated(4), said(""));
        live.info.as_mut().unwrap().title = "Late".into();
        let mut steps = 0;
        let rows = loop {
            match live.step(Duration::ZERO) {
                Collected::Ready(save) => break save.into_rows().unwrap(),
                _ => steps += 1,
            }
        };
        assert!(steps <= 4, "{steps}");
        live.store(rows);
        assert_eq!(live.load(), live.whole());
        // One save at a time.
        live.push(said("next"));
        assert!(matches!(live.step(Duration::MAX), Collected::Busy));
        live.state.saved();
        assert_eq!(indexes(&live.save()), [4]);
    }

    #[test]
    fn a_failed_save_leaves_its_parts_to_the_next() {
        let mut live = Live::new();
        live.push(said("0"));
        live.save();
        live.push(said("1"));
        write(&mut live.review, 1, "/w/a.rs", "ONE\n");
        live.rows();
        live.push(said("2"));
        live.state.failed(
            false,
            &mut live.conversation,
            &mut live.review,
            &mut live.tasks,
        );
        let next = live.save();
        assert_eq!((indexes(&next), next.files.len()), (vec![1, 2], 1));
        assert_eq!(live.load(), live.whole());
        // Nothing stored any more: the next save is whole.
        live.rows();
        live.state.failed(
            true,
            &mut live.conversation,
            &mut live.review,
            &mut live.tasks,
        );
        let whole = live.save();
        assert!(whole.whole && whole.entries.len() == 3 && whole.files.len() == 1);
    }

    fn started(id: &str) -> crate::TaskChange {
        crate::TaskChange::Started(BackgroundTask {
            id: TaskId(id.into()),
            owner: None,
            name: "pnpm dev".into(),
            kind: crate::TaskKind::Command,
            call: Some(id.into()),
            can_stop: true,
            state: crate::TaskState::Running,
            started_at: 5,
            ended_at: None,
            reason: None,
            stop_failed: false,
            output: crate::TaskOutput::default(),
        })
    }

    #[test]
    fn only_the_tasks_that_changed_are_saved() {
        let mut live = Live::new();
        live.tasks.apply(started("a"));
        live.tasks.apply(started("b"));
        assert_eq!(live.save().tasks.len(), 2);
        assert!(live.save().tasks.is_empty());
        let ended = |id: &str| crate::TaskChange::Ended {
            id: TaskId(id.into()),
            state: crate::TaskState::Finished,
            reason: None,
            at: 9,
        };
        live.tasks.apply(ended("a"));
        // The save fails: the next one has the task again.
        assert_eq!(live.rows().tasks.len(), 1);
        live.state.failed(
            false,
            &mut live.conversation,
            &mut live.review,
            &mut live.tasks,
        );
        assert_eq!(live.save().tasks[0].0, "a");
        let loaded = TaskList::from_saved(live.load().tasks);
        let state = |id: &str| loaded.get(&TaskId(id.into())).unwrap().state;
        assert_eq!(state("a"), crate::TaskState::Finished);
        let closed = crate::TaskState::Stopped(crate::StoppedBy::CorisClosed);
        assert_eq!(state("b"), closed);
        // One that is gone is deleted.
        live.tasks.clear();
        let gone = live.save();
        assert!(gone.tasks.len() == 2 && gone.tasks.iter().all(|(_, json)| json.is_none()));
        assert!(live.load().tasks.is_empty());
    }

    /// FR-011: after any series of changes, what is stored reads as the
    /// session saved whole.
    #[test]
    fn any_series_of_changes_and_saves_reads_as_a_whole_save() {
        for seed in 1..=60u64 {
            let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut random = |n: usize| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state % n as u64) as usize
            };
            let mut live = Live::new();
            for step in 0..150 {
                let len = live.conversation.entries().len();
                let path = PathBuf::from(format!("/w/{}.rs", random(3)));
                let turn = random(4) as u32 + 1;
                match random(16) {
                    0..=3 => live.push(said(&format!("{step}"))),
                    4 => live.push(asked(&format!("{step}"))),
                    5 => live.push(tool(&format!("{step}"), ToolStatus::Running)),
                    6 if len > 0 => {
                        let entry = tool(&format!("{step}"), ToolStatus::Completed);
                        live.conversation
                            .mirror(Change::Changed(random(len)), entry);
                    }
                    7 if len > 0 && random(3) == 0 => {
                        let cut = Change::Truncated(random(len));
                        live.conversation.mirror(cut, said(""));
                    }
                    8 if random(6) == 0 => live.conversation.clear(),
                    9 | 10 => {
                        let mut lines: Vec<String> = TEXT.lines().map(str::to_owned).collect();
                        for _ in 0..random(3) {
                            let at = random(lines.len());
                            lines[at] = format!("{step}");
                        }
                        let after = lines.join("\n") + "\n";
                        write(&mut live.review, turn, path.to_str().unwrap(), &after);
                    }
                    11 => live.review.keep(turn, &path, Some(random(2))),
                    12 => {
                        let text = live.review.file_edits(&path).last().cloned();
                        let after = text.and_then(|e| e.after);
                        let _ = live
                            .review
                            .reject(turn, &path, Some(random(2)), after.as_deref());
                    }
                    13 => {
                        let _ = live.review.undo(turn, &path, random(2), Some(TEXT));
                    }
                    14 => {
                        live.comments.add(
                            path,
                            crate::CommentSide::New,
                            1..=1,
                            "x".into(),
                            &format!("{step}"),
                        );
                    }
                    _ => live.info.as_mut().unwrap().title = format!("{step}"),
                }
                match random(8) {
                    0 => {
                        live.save();
                        assert_eq!(live.load(), live.whole(), "seed {seed}, step {step}");
                    }
                    // A few parts are copied and the changes go on.
                    1 => {
                        if let Collected::Ready(save) = live.step(Duration::ZERO) {
                            live.store(save.into_rows().unwrap());
                            live.state.saved();
                        }
                    }
                    2 => {
                        live.rows();
                        live.state.failed(
                            false,
                            &mut live.conversation,
                            &mut live.review,
                            &mut live.tasks,
                        );
                    }
                    _ => {}
                }
            }
            live.save();
            assert_eq!(live.load(), live.whole(), "seed {seed}");
        }
    }

    #[test]
    fn a_session_loaded_from_parts_goes_on_in_parts() {
        let mut live = Live::new();
        live.push(said("0"));
        write(&mut live.review, 1, "/w/a.rs", "ONE\n");
        live.save();
        let (saved, state) = SavedSession::from_rows(live.stored.clone().unwrap()).unwrap();
        assert!(!state.is_old());
        live.conversation = Conversation::from_entries(saved.entries);
        live.review = saved.review;
        live.state = state;
        live.push(said("1"));
        let rows = live.save();
        assert!(!rows.whole && rows.files.is_empty());
        assert_eq!(indexes(&rows), [1]);
        assert_eq!(live.load(), live.whole());
    }

    #[test]
    fn incomplete_or_newer_parts_are_refused() {
        let mut live = Live::new();
        live.push(said("0"));
        live.push(said("1"));
        write(&mut live.review, 1, "/w/a.rs", "ONE\n");
        live.save();
        let good = live.stored.unwrap();
        let mut gap = good.clone();
        gap.entries.remove(0);
        assert!(SavedSession::from_rows(gap).is_err());
        let mut stray = good.clone();
        stray.files[0].0 = 7;
        assert!(SavedSession::from_rows(stray).is_err());
        let mut newer = good.clone();
        newer.head = newer.head.replace("\"version\":3", "\"version\":4");
        assert!(matches!(
            SavedSession::from_rows(newer),
            Err(AgentError::SavedVersion(4))
        ));
        assert!(SavedSession::from_rows(good).is_ok());
    }

    /// `070` US2.2, US2.3: a turn cut by a crash reads as cancelled and its
    /// changes can be decided on.
    #[test]
    fn an_interrupted_turn_with_changes_gets_its_summary() {
        let summary = |s: &SavedSession| {
            s.entries
                .iter()
                .filter(|e| matches!(e, Entry::TurnSummary { .. }))
                .count()
        };
        let mut live = Live::new();
        live.push(asked("go"));
        live.push(tool("t", ToolStatus::Running));
        live.save();
        assert_eq!(summary(&live.load()), 0, "nothing changed");
        write(&mut live.review, 1, "/w/a.rs", "ONE\n");
        live.save();
        let back = live.load();
        assert!(matches!(&back.entries[1], Entry::Tool(t) if t.status == ToolStatus::Cancelled));
        assert_eq!(back.entries[2], Entry::TurnSummary { turn: 1 });
        // The added entry is stored with the next save.
        let (saved, state) = SavedSession::from_rows(live.stored.clone().unwrap()).unwrap();
        let mut next = Live {
            info: Some(saved.info),
            conversation: Conversation::from_entries(saved.entries),
            review: saved.review,
            state,
            stored: live.stored.clone(),
            ..Live::default()
        };
        assert_eq!(indexes(&next.save()), [2]);
        assert_eq!(summary(&next.load()), 1);
        // A turn that ended has its own, also one a restore dropped.
        live.push(Entry::TurnSummary { turn: 1 });
        live.push(Entry::TurnEnd {
            at: 1,
            record: Default::default(),
        });
        live.push(asked("more"));
        live.save();
        assert_eq!(summary(&live.load()), 1);
        live.conversation.mirror(Change::Truncated(0), said(""));
        live.push(Entry::Restore(Box::new(crate::Restore {
            dropped: vec![Entry::TurnSummary { turn: 1 }],
            ..Default::default()
        })));
        live.push(asked("again"));
        live.save();
        assert_eq!(summary(&live.load()), 0);
    }

    /// `073` US5: the line of a turn the agent began, and one cut by a crash.
    #[test]
    fn a_turn_the_agent_began_is_saved() {
        let line = |reason: Option<&str>| Entry::SelfStarted {
            reason: reason.map(str::to_owned),
            at: 5,
        };
        let end = Entry::TurnEnd {
            at: 9,
            record: Default::default(),
        };
        let mut live = Live::new();
        live.push(asked("go"));
        live.push(end);
        live.push(line(Some("a command ended")));
        live.push(line(None));
        write(&mut live.review, 2, "/w/a.rs", "ONE\n");
        live.save();
        let back = live.load().entries;
        assert_eq!(
            back[2..],
            [
                line(Some("a command ended")),
                line(None),
                Entry::TurnSummary { turn: 2 }
            ]
        );
        // Neither field is needed to read one.
        assert_eq!(
            serde_json::from_str::<Entry>(r#"{"SelfStarted":{}}"#).unwrap(),
            Entry::SelfStarted {
                reason: None,
                at: 0
            }
        );
    }

    /// FR-010 for the parts: what `no_environment_is_saved` and
    /// `image_bytes_and_cursors_are_not_saved` hold for one text.
    #[test]
    fn parts_hold_no_environment_image_bytes_or_cursors() {
        use crate::{Attachment, AttachmentSource, AttachmentState};
        let mut message = crate::OutgoingMessage::text("look");
        message.attachments.push(Attachment {
            id: 1,
            name: "a.png".into(),
            size: 3,
            source: AttachmentSource::Image {
                mime: "image/png".into(),
                bytes: Some(std::sync::Arc::from(&[1u8, 2, 3][..])),
            },
            state: AttachmentState::Ok,
        });
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt(message));
        let mut live = Live::new();
        live.push(c.entries()[0].clone());
        let rows = live.save();
        assert!(!rows.head.contains("env") && !rows.head.contains("stderr"));
        for word in ["bytes", "fork_cursor", "rewind_cursor"] {
            assert!(!rows.entries[0].1.contains(word), "{word}");
        }
        assert!(rows.entries[0].1.contains("Coris was closed"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_path_that_is_not_utf_8_is_an_error() {
        use std::os::unix::ffi::OsStringExt as _;
        let mut live = Live::new();
        let path = PathBuf::from(std::ffi::OsString::from_vec(vec![b'/', 0xff]));
        live.review
            .record(1, &path, Some("a\n"), Some("b\n"), ChangeSource::FsWrite);
        let Collected::Ready(save) = live.step(Duration::MAX) else {
            panic!("a save");
        };
        assert!(save.into_rows().is_err());
    }
}
