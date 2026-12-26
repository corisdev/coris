//! A session's transcript and the pure reducer that merges the agent's
//! updates into it (research R8).
//!
//! Each merge rule follows Zed's or Athas's: chunks join their message by id,
//! tool calls are upserts, the plan is replaced in place, and the agent's echo
//! of the user's prompt is dropped.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::between::{SessionCall, SessionStep, StepState, Why};
use crate::compose::{OutgoingMessage, prompt_text};
use crate::findings::{CodeReview, Report, ReviewEnd, review_command};
use crate::mcp::McpCall;
use crate::pictures::{self, LeftOut, ToolPicture};
use crate::plan::{PlanReview, PlanState};
use crate::pull_request::PrLine;
use crate::saved::Marks;
use crate::tests_line::TestsLine;
use crate::{RequestId, now_millis};

/// One entry of the transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Entry {
    /// The prompt as sent.
    User {
        message: OutgoingMessage,
        #[serde(default = "SendState::sent")]
        state: SendState,
        /// Unix milliseconds the user sent it.
        #[serde(default)]
        at: u64,
        /// The id the agent gave this message in its echo (research R2).
        #[serde(default)]
        message_id: Option<String>,
        /// A session cursor just before this message that the agent can
        /// fork at (research R5). Never saved: the agent announces it again.
        #[serde(skip)]
        fork_cursor: Option<String>,
        /// A session cursor just before this message that the agent can
        /// rewind the session to (`064` R1). Never saved.
        #[serde(skip)]
        rewind_cursor: Option<String>,
        /// The checkpoint of the working copy saved just before this
        /// message was sent (`064`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checkpoint: Option<CheckpointRef>,
        /// Sent into the running turn as a steer, not as a prompt (US1.7).
        #[serde(default)]
        steered: bool,
        /// Typed in another client of the session (Remote Control), shown as
        /// the agent reported it (040 R3).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        remote: bool,
    },
    /// Markdown, grown by chunks.
    Agent {
        text: String,
        message_id: Option<String>,
        /// Unix milliseconds of the first chunk.
        #[serde(default)]
        at: u64,
    },
    /// The agent's reasoning, collapsed in the UI (US1.8).
    Thought {
        text: String,
        message_id: Option<String>,
        /// Unix milliseconds of the first and the latest chunk.
        started_at: u64,
        ended_at: u64,
    },
    /// One per conversation, replaced in place.
    Plan {
        items: Vec<PlanItem>,
    },
    Tool(ToolCall),
    Permission(PermissionRequest),
    /// A question, form or link the agent or an MCP server asks (`040` R4).
    Question(crate::QuestionRequest),
    Notice(Notice),
    /// The agent began a turn no one asked for, such as when a background
    /// task ended (`073` US5): what follows is that turn.
    SelfStarted {
        /// Why, when the agent says it.
        #[serde(default)]
        reason: Option<String>,
        /// Unix milliseconds.
        #[serde(default)]
        at: u64,
    },
    /// The end of a turn that changed files; the UI draws Review, Keep all
    /// and Reject all from the session's review store.
    TurnSummary {
        turn: u32,
    },
    /// The end of a turn, however it ended: the UI shows when.
    TurnEnd {
        /// Unix milliseconds.
        at: u64,
        #[serde(default)]
        record: TurnRecord,
    },
    /// The agent compacted its context (research R9).
    Compaction {
        id: String,
        status: CompactionStatus,
        /// The summary the agent kept, as it reports it.
        summary: String,
        /// Context used just before and after, as the agent reported it.
        before: Option<u64>,
        after: Option<u64>,
    },
    /// A restore to a checkpoint (`064` US3.7): the divider with Undo, and
    /// the part of the conversation it dropped, if any.
    Restore(Box<Restore>),
    /// The plan the agent wrote, with its question if it asked one (`069`).
    /// [`Entry::Plan`] is the to-do list, another thing.
    PlanReview(Box<PlanReview>),
    /// The findings of a code review the agent handed over (`087`), in the
    /// place of the call that did.
    CodeReview(Box<CodeReview>),
    /// What the agent did, or asked to do, with another session (`089`).
    Session(Box<SessionStep>),
    /// What became of the branch's pull request (`074`).
    PullRequest(PrLine),
    /// The tests that ran after the turn (`082`).
    Tests(TestsLine),
}

impl Entry {
    /// A turn begins here: a message that was not sent into a running one,
    /// or the agent going on by itself.
    pub(crate) fn begins_turn(&self) -> bool {
        matches!(
            self,
            Entry::User { steered: false, .. } | Entry::SelfStarted { .. }
        )
    }
}

/// A checkpoint of the working copy, as a transcript holds it (`064`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointRef {
    /// The checkpoint commit's id in the session's repository.
    pub id: String,
    /// Unix milliseconds it was saved.
    pub at: u64,
}

/// A restore to a checkpoint and what it left behind (`064`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restore {
    /// Unix milliseconds of the restore.
    pub at: u64,
    /// The checkpoint restored to: the divider's time.
    pub to: Option<CheckpointRef>,
    /// The entries the cut dropped, read only: the Earlier attempt. Empty
    /// when only the code was restored.
    pub dropped: Vec<Entry>,
    /// The checkpoint of the code as it was just before the restore: what
    /// Undo brings back and Fork it starts from.
    pub code: Option<String>,
    /// The code was restored too, so Undo restores it back.
    pub code_restored: bool,
    /// The agent's conversation as it was before the cut, forked aside
    /// (research R6); `None` when the agent cannot fork.
    pub agent_session: Option<String>,
    /// Undo is offered: until the next message is sent.
    pub undo: bool,
}

impl Restore {
    /// The messages the Earlier attempt holds: the user's and the agent's.
    pub fn messages(&self) -> usize {
        self.dropped
            .iter()
            .filter(|e| matches!(e, Entry::User { .. } | Entry::Agent { .. }))
            .count()
    }

    /// The turns whose summaries the attempt holds, for its size.
    pub fn turns(&self) -> Vec<u32> {
        self.dropped
            .iter()
            .filter_map(|e| match e {
                Entry::TurnSummary { turn } => Some(*turn),
                _ => None,
            })
            .collect()
    }
}

/// Whether the agent has taken a sent message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SendState {
    /// Drawn at once, not yet accepted by the agent (US1.1).
    Sending,
    Sent,
    /// Stays in place with its reason and Retry (US1.3).
    Failed {
        reason: String,
    },
}

impl SendState {
    fn sent() -> Self {
        SendState::Sent
    }
}

/// What a finished turn shows in its header and footer (US2.4–5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnRecord {
    /// Unix milliseconds the user sent the message that began the turn.
    pub started_at: u64,
    pub ended_at: u64,
    /// Tool calls of the turn.
    pub steps: u32,
    /// The model the agent reported, if any.
    pub model: Option<String>,
    /// What the turn cost as the agent reported it: hundredths of the
    /// currency and the currency code.
    pub cost: Option<(u64, String)>,
}

impl TurnRecord {
    pub fn duration_ms(&self) -> u64 {
        self.ended_at.saturating_sub(self.started_at)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompactionStatus {
    InProgress,
    Completed,
    Failed,
    Cancelled,
}

/// Where a session cursor lies, in the entities the client holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CursorAnchor {
    /// Just before the user message with this id.
    BeforeUser(String),
    /// Just after this entity.
    After(EntityRef),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntityRef {
    Agent(String),
    Thought(String),
    Tool(String),
    Compaction(String),
}

/// One cursor the agent announced.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CursorRecord {
    id: String,
    anchor: CursorAnchor,
    fork: bool,
    rewind: bool,
}

impl Entry {
    /// The permission request of this entry, a plan's too.
    pub fn request(&self) -> Option<&PermissionRequest> {
        match self {
            Entry::Permission(p) => Some(p),
            Entry::PlanReview(p) => p.request.as_ref(),
            _ => None,
        }
    }

    fn request_mut(&mut self) -> Option<&mut PermissionRequest> {
        match self {
            Entry::Permission(p) => Some(p),
            Entry::PlanReview(p) => p.request.as_mut(),
            _ => None,
        }
    }

    pub fn pending_request(&self) -> Option<&PermissionRequest> {
        self.request()
            .filter(|p| p.state == PermissionState::Pending)
    }

    /// Ends what still waits or runs; false when nothing did.
    fn cancel(&mut self) -> bool {
        if self.pending_request().is_some() {
            if let Some(request) = self.request_mut() {
                request.state = PermissionState::Cancelled;
            }
            return true;
        }
        match self {
            Entry::Tool(t)
                if t.subagent_state().is_some_and(SubagentState::is_live)
                    || !t.status.is_finished() =>
            {
                // A sub-agent may still run in the agent: not known.
                if let Some(agent) = t
                    .subagent
                    .as_mut()
                    .filter(|a| a.state.is_none_or(SubagentState::is_live))
                {
                    agent.state = Some(SubagentState::Unknown);
                }
                if !t.status.is_finished() {
                    t.status = ToolStatus::Cancelled;
                }
            }
            Entry::Question(q)
                if matches!(
                    q.state,
                    crate::QuestionState::Pending | crate::QuestionState::Opened
                ) =>
            {
                q.state = crate::QuestionState::Withdrawn;
            }
            Entry::Session(step) if step.waits() => {
                step.state = StepState::NotDone(Why::TurnEnded);
            }
            Entry::Tests(line) if line.is_open() => line.close(),
            _ => return false,
        }
        true
    }

    /// The entry as it is saved. It depends on this entry alone, so each
    /// can be saved by itself (`070` R3): what waits or runs is cancelled,
    /// as nothing of it goes on after a restart.
    pub(crate) fn to_saved(&self) -> Entry {
        let mut entry = self.clone();
        entry.cancel();
        // The agent waited for the user, and then there was no Coris (`090`).
        if let (Entry::Session(step), Entry::Session(was)) = (&mut entry, self)
            && was.waits()
            && matches!(step.call, SessionCall::Split(_))
        {
            step.state = StepState::NotDone(Why::Closed);
        }
        // A message not yet taken by the agent did not go out.
        if let Entry::User { state, .. } = &mut entry
            && *state == SendState::Sending
        {
            *state = SendState::Failed {
                reason: "Coris was closed".into(),
            };
        }
        entry
    }

    /// The thought's duration in whole seconds.
    pub fn thought_secs(&self) -> Option<u64> {
        match self {
            Entry::Thought {
                started_at,
                ended_at,
                ..
            } => Some(ended_at.saturating_sub(*started_at).div_ceil(1000)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub text: String,
    pub priority: String,
    pub status: PlanStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanStatus {
    Pending,
    InProgress,
    Done,
}

/// The spec's verbs for tool calls (R8 mapping).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolKind {
    Read,
    Edit,
    Create,
    Delete,
    Move,
    Search,
    Run,
    Fetch,
    Think,
    Other,
}

impl ToolKind {
    pub fn verb(self) -> &'static str {
        match self {
            ToolKind::Read => "Read",
            ToolKind::Edit => "Edit",
            ToolKind::Create => "Create",
            ToolKind::Delete => "Delete",
            ToolKind::Move => "Move",
            ToolKind::Search => "Search",
            ToolKind::Run => "Run",
            ToolKind::Fetch => "Fetch",
            ToolKind::Think => "Think",
            ToolKind::Other => "Tool",
        }
    }

    /// The verb while the call runs: "Running cargo test…".
    pub fn verb_ing(self) -> &'static str {
        match self {
            ToolKind::Read => "Reading",
            ToolKind::Edit => "Editing",
            ToolKind::Create => "Creating",
            ToolKind::Delete => "Deleting",
            ToolKind::Move => "Moving",
            ToolKind::Search => "Searching",
            ToolKind::Run => "Running",
            ToolKind::Fetch => "Fetching",
            ToolKind::Think => "Thinking",
            ToolKind::Other => "Working",
        }
    }

    /// The past phrase for `n` calls: "read a file", "ran 2 commands".
    fn done_phrase(self, n: usize) -> String {
        let (verb, one, many) = match self {
            ToolKind::Read => ("read", "a file", "files"),
            ToolKind::Edit => ("edited", "a file", "files"),
            ToolKind::Create => ("created", "a file", "files"),
            ToolKind::Delete => ("deleted", "a file", "files"),
            ToolKind::Move => ("moved", "a file", "files"),
            ToolKind::Search => ("searched", "once", "times"),
            ToolKind::Run => ("ran", "a command", "commands"),
            ToolKind::Fetch => ("fetched", "a page", "pages"),
            ToolKind::Think => ("thought", "once", "times"),
            ToolKind::Other => ("used", "a tool", "tools"),
        };
        if n == 1 {
            format!("{verb} {one}")
        } else {
            format!("{verb} {n} {many}")
        }
    }

    /// The call changes files, so its targets are snapshotted (R5).
    pub fn changes_files(self) -> bool {
        matches!(
            self,
            ToolKind::Edit | ToolKind::Create | ToolKind::Delete | ToolKind::Move
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl ToolStatus {
    pub fn is_finished(self) -> bool {
        matches!(
            self,
            ToolStatus::Completed | ToolStatus::Failed | ToolStatus::Cancelled
        )
    }
}

/// An edit the agent proposes or made, as it sent it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedDiff {
    pub path: PathBuf,
    /// `None` for a new file.
    pub old_text: Option<String>,
    pub new_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub kind: ToolKind,
    pub title: String,
    pub status: ToolStatus,
    pub locations: Vec<PathBuf>,
    /// The 1-based line of the first location, when the agent gave one
    /// (`030` following).
    #[serde(default)]
    pub line: Option<u32>,
    pub command: Option<String>,
    /// Text contents, one string per block.
    pub output: Vec<String>,
    pub diffs: Vec<ProposedDiff>,
    pub added: usize,
    pub removed: usize,
    /// Unix milliseconds.
    pub started_at: u64,
    pub ended_at: Option<u64>,
    /// Set when the call runs a sub-agent (`037`).
    #[serde(default)]
    pub subagent: Option<Subagent>,
    /// The sub-agent call this call was made by, if any (`037`).
    #[serde(default)]
    pub parent: Option<String>,
    /// Set when the call is one of an MCP server's tools (`088`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<McpCall>,
    /// The pictures the tool returned (`088`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<ToolPicture>,
}

/// A sub-agent the agent started: from Claude Code's Agent (or Task) tool
/// call (`037`), or a child session the agent reported (`049`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subagent {
    /// Its type, as the agent names it (`general-purpose`, `Explore`, …);
    /// empty when not given.
    pub kind: String,
    pub prompt: String,
    /// The task, in a few words (the child session's title).
    #[serde(default)]
    pub task: String,
    /// The state the agent reported for the child; `None` follows the
    /// call's status.
    #[serde(default)]
    pub state: Option<SubagentState>,
    /// The agent can stop this one alone (`capabilities.cancel`).
    #[serde(default)]
    pub cancel: bool,
    /// What it returned to the main agent.
    #[serde(default)]
    pub returned: Option<String>,
    /// The error it ended with.
    #[serde(default)]
    pub error: Option<String>,
    /// Its own messages, in order.
    #[serde(default)]
    pub messages: Vec<SubagentMessage>,
}

/// One message of a sub-agent, grown by chunks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentMessage {
    pub id: Option<String>,
    pub text: String,
}

/// Where a sub-agent is (`049` US7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubagentState {
    Running,
    /// Waits for the user: a permission or a question.
    Waiting,
    Done,
    Stopped,
    Failed,
    /// Not known: after a reload, until the agent reports it again.
    Unknown,
}

impl SubagentState {
    /// Runs or waits.
    pub fn is_live(self) -> bool {
        matches!(self, SubagentState::Running | SubagentState::Waiting)
    }
}

/// What the agent reported of a child session (`subagent_update`): `None`
/// keeps what is known.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentPatch {
    /// The child session's id, also its tool call's.
    pub id: String,
    /// The sub-agent that started it, when not the main agent.
    pub parent: Option<String>,
    pub task: Option<String>,
    pub kind: Option<String>,
    pub state: Option<SubagentState>,
    pub error: Option<String>,
    pub cancel: Option<bool>,
}

/// The one line consecutive tool calls are drawn as (`Main.dc.html` @
/// `33b7fe5`): "Read 2 files, created a file", the lines they added and
/// removed, how many failed, and the latest call still running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolGroup {
    pub summary: String,
    pub added: usize,
    pub removed: usize,
    pub failed: usize,
    /// Index in the group of the latest call not finished.
    pub running: Option<usize>,
}

impl ToolGroup {
    /// Kinds in the order they first appear, each with its count.
    pub fn of(calls: &[&ToolCall]) -> ToolGroup {
        let mut kinds: Vec<(ToolKind, usize)> = Vec::new();
        for call in calls {
            match kinds.iter_mut().find(|(k, _)| *k == call.kind) {
                Some((_, n)) => *n += 1,
                None => kinds.push((call.kind, 1)),
            }
        }
        let mut summary = kinds
            .iter()
            .map(|(k, n)| k.done_phrase(*n))
            .collect::<Vec<_>>()
            .join(", ");
        if let Some(first) = summary.get(..1) {
            summary = first.to_uppercase() + &summary[1..];
        }
        ToolGroup {
            summary,
            added: calls.iter().map(|c| c.added).sum(),
            removed: calls.iter().map(|c| c.removed).sum(),
            failed: calls
                .iter()
                .filter(|c| c.status == ToolStatus::Failed)
                .count(),
            running: calls.iter().rposition(|c| !c.status.is_finished()),
        }
    }
}

impl ToolCall {
    /// A tool for screenshots ended well and handed none over (`088`
    /// US3.4).
    pub fn lost_picture(&self) -> bool {
        self.status == ToolStatus::Completed
            && self.pictures.is_empty()
            && self.mcp.as_ref().is_some_and(McpCall::is_screenshot)
    }

    /// A sub-agent's state as reported, else as its call's status; `None`
    /// for a call that runs no sub-agent. Waiting comes from the
    /// conversation ([`Conversation::subagent_state`]).
    pub fn subagent_state(&self) -> Option<SubagentState> {
        let agent = self.subagent.as_ref()?;
        Some(agent.state.unwrap_or(match self.status {
            ToolStatus::Pending | ToolStatus::Running => SubagentState::Running,
            ToolStatus::Completed => SubagentState::Done,
            ToolStatus::Cancelled => SubagentState::Stopped,
            ToolStatus::Failed => SubagentState::Failed,
        }))
    }

    /// What a finished sub-agent returned: the reported answer, else its
    /// Agent call's output.
    pub fn subagent_returned(&self) -> Option<String> {
        let agent = self.subagent.as_ref()?;
        agent
            .returned
            .clone()
            .or_else(|| {
                (self.status.is_finished() && agent.state.is_none()).then(|| self.output.join("\n"))
            })
            .filter(|t| !t.trim().is_empty())
    }

    /// The paths the call reads or changes: its locations and diff paths.
    pub fn targets(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self.locations.clone();
        for d in &self.diffs {
            if !out.contains(&d.path) {
                out.push(d.path.clone());
            }
        }
        out
    }
}

/// The fields of a `tool_call` or `tool_call_update`: `None` leaves a field
/// as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallFields {
    pub id: String,
    pub kind: Option<ToolKind>,
    pub title: Option<String>,
    pub status: Option<ToolStatus>,
    pub locations: Option<Vec<PathBuf>>,
    /// The line of the first location; set together with `locations`.
    #[serde(default)]
    pub line: Option<u32>,
    pub command: Option<String>,
    pub output: Option<Vec<String>>,
    /// The pictures among its output, set together with `output` (`088`).
    #[serde(default)]
    pub pictures: Option<Vec<ToolPicture>>,
    pub diffs: Option<Vec<ProposedDiff>>,
    /// The call is one of an MCP server's tools (`088`).
    #[serde(default)]
    pub mcp: Option<McpCall>,
    /// What its input says in a few words; kept only for such a call.
    #[serde(default)]
    pub detail: Option<String>,
    /// The call runs a sub-agent; an empty kind or prompt keeps the one known.
    pub subagent: Option<Subagent>,
    pub parent: Option<String>,
    /// The call hands over the findings of a code review (`087`). Not every
    /// message of the call says so.
    #[serde(default)]
    pub findings_call: bool,
    /// The list its input holds.
    #[serde(default)]
    pub report: Option<Report>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionKind {
    Read,
    Edit,
    Command,
    /// Fetching from the network.
    Fetch,
    Other,
    /// Leaving or entering the agent's plan mode (`069`): only the user
    /// allows it, never a setting, a stray key or a notification.
    Plan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionOptionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
}

impl PermissionOptionKind {
    pub fn allows(self) -> bool {
        matches!(
            self,
            PermissionOptionKind::AllowOnce | PermissionOptionKind::AllowAlways
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionOption {
    pub id: String,
    pub kind: PermissionOptionKind,
    /// The agent's own label.
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionState {
    Pending,
    Decided {
        option: String,
        kind: PermissionOptionKind,
    },
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub id: RequestId,
    pub tool_call: String,
    pub title: String,
    pub kind: PermissionKind,
    pub command: Option<String>,
    pub diffs: Vec<ProposedDiff>,
    pub options: Vec<PermissionOption>,
    pub state: PermissionState,
    /// Why Coris answered it from the user's settings, without asking
    /// (`015` R11); `None` for a request the user answers.
    #[serde(default)]
    pub reason: Option<String>,
}

/// A login method the agent offers (R9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginMethod {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// For a terminal method: the arguments to add to the agent's command.
    pub terminal_args: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Notice {
    /// "Stopped by you".
    Stopped,
    Failed {
        reason: String,
        stderr_hint: Option<String>,
    },
    Disconnected {
        stderr_hint: Option<String>,
    },
    StillStarting,
    LoginNeeded {
        message: String,
        methods: Vec<LoginMethod>,
        /// The user has logged in since (`085`).
        #[serde(default)]
        done: bool,
    },
    CannotResume,
    ContextLost,
    /// A divider: the agent starts a new conversation from here.
    NewConversation,
    /// Something about the folders the session works in (`085`), in words.
    Folders(String),
    /// A turn ended for a reason other than the end of the turn or a stop.
    TurnEnded {
        reason: String,
    },
    /// Content Coris does not draw, as a one-line placeholder.
    Unsupported {
        kind: String,
        name: String,
    },
}

/// Coris's own form of what changes a transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Update {
    /// The prompt Coris sent. A failed message sent again flips back to
    /// `Sending` in place (Retry).
    UserPrompt(OutgoingMessage),
    /// A message steered into the running turn.
    UserSteer(OutgoingMessage),
    /// The agent took the newest `Sending` message.
    Accepted,
    /// The newest `Sending` message could not be sent.
    SendFailed {
        reason: String,
    },
    /// The newest `Sending` message goes back to the user (`085`).
    Unsent,
    /// A user message chunk sent by the agent (its echo of the prompt).
    UserChunk {
        text: String,
        message_id: Option<String>,
    },
    AgentChunk {
        text: String,
        message_id: Option<String>,
    },
    ThoughtChunk {
        text: String,
        message_id: Option<String>,
    },
    /// A `tool_call`: an upsert.
    ToolCall(ToolCallFields),
    /// A `tool_call_update`: a patch.
    ToolCallUpdate(ToolCallFields),
    Plan(Vec<PlanItem>),
    /// The agent took back a plan: the to-do list, or a text.
    PlanRemoved {
        id: String,
    },
    /// The plan as text (`069`), without a question.
    PlanText {
        id: String,
        text: String,
    },
    Permission(PermissionRequest),
    /// The agent asks whether it may start on this plan.
    PlanRequest {
        request: PermissionRequest,
        text: String,
    },
    PermissionState {
        id: RequestId,
        state: PermissionState,
    },
    /// The user refused where the agent offered no option for it.
    PermissionDismissed {
        id: RequestId,
    },
    Question(crate::QuestionRequest),
    QuestionState {
        id: RequestId,
        state: crate::QuestionState,
    },
    Notice(Notice),
    /// A call about other sessions (`089`): an upsert while it waits, else
    /// a new entry.
    Session(Box<SessionStep>),
    /// What became of the pull request (`074`).
    PullRequest(PrLine),
    /// The tests after a turn (`082`): a new line, or the one with its id
    /// as it is now.
    Tests(TestsLine),
    /// Stamped with the time it is applied.
    SelfStarted {
        reason: Option<String>,
    },
    TurnSummary {
        turn: u32,
    },
    /// The turn ended; stamped with the time it is applied. The record's
    /// start and steps come from the conversation itself.
    TurnEnd {
        model: Option<String>,
        cost: Option<(u64, String)>,
    },
    /// A session cursor the agent announced (research R5).
    Cursor {
        id: String,
        /// Required the first time; never changes after.
        anchor: Option<CursorAnchor>,
        /// `None` leaves what the agent said before.
        fork: Option<bool>,
        /// The same for `session/rewind` (`064` R1).
        rewind: Option<bool>,
    },
    /// The checkpoint saved before the newest message (`064`).
    Checkpoint(CheckpointRef),
    /// A compaction: an upsert by id. A `Some` field replaces, `None` keeps.
    Compaction {
        id: String,
        status: CompactionStatus,
        summary: Option<String>,
        before: Option<u64>,
        after: Option<u64>,
    },
    /// More of a compaction's summary.
    CompactionChunk {
        id: String,
        text: String,
    },
    /// A child session the agent reported (`049`): an upsert of its call.
    Subagent(Box<SubagentPatch>),
    /// The task the main agent gave a sub-agent.
    SubagentPrompt {
        id: String,
        text: String,
    },
    /// What a sub-agent returned to the main agent.
    SubagentReturned {
        id: String,
        text: String,
    },
    /// A chunk of a sub-agent's own message.
    SubagentChunk {
        id: String,
        text: String,
        message_id: Option<String>,
    },
}

fn user_entry(message: OutgoingMessage, now: u64, steered: bool) -> Entry {
    Entry::User {
        message,
        state: SendState::Sending,
        at: now,
        message_id: None,
        fork_cursor: None,
        rewind_cursor: None,
        checkpoint: None,
        steered,
        remote: false,
    }
}

fn entity_is(entry: &Entry, entity: &EntityRef) -> bool {
    match (entry, entity) {
        (
            Entry::Agent {
                message_id: Some(id),
                ..
            },
            EntityRef::Agent(want),
        )
        | (
            Entry::Thought {
                message_id: Some(id),
                ..
            },
            EntityRef::Thought(want),
        ) => id == want,
        (Entry::Tool(t), EntityRef::Tool(want)) => &t.id == want,
        (Entry::CodeReview(r), EntityRef::Tool(want)) => &r.call == want,
        (Entry::Compaction { id, .. }, EntityRef::Compaction(want)) => id == want,
        _ => false,
    }
}

/// What [`Conversation::apply`] changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    Appended(usize),
    Changed(usize),
    /// Every entry from this index on was removed (a rewind, `064`). The
    /// entry that goes with it in a batch is not used.
    Truncated(usize),
}

impl Change {
    pub fn index(self) -> usize {
        match self {
            Change::Appended(i) | Change::Changed(i) | Change::Truncated(i) => i,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    entries: Vec<Entry>,
    /// Not saved: the agent announces them again.
    #[serde(skip)]
    cursors: Vec<CursorRecord>,
    /// The calls that hand over findings (`087`).
    #[serde(skip)]
    findings_calls: HashMap<String, FindingsCall>,
    /// The entries [`mirror`](Self::mirror) changed since they were last
    /// taken for saving (`070`).
    #[serde(skip)]
    unsaved: Marks<usize>,
}

/// What is known of a call that hands over findings.
#[derive(Debug, Clone, PartialEq, Eq)]
enum FindingsCall {
    /// With the list its input held so far.
    Runs(Option<Report>),
    /// Its list is in the transcript: what still comes changes nothing.
    Done,
}

impl Conversation {
    pub fn from_entries(entries: Vec<Entry>) -> Self {
        Conversation {
            entries,
            ..Self::default()
        }
    }

    /// Removes every entry, as Clear does.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn mark_unsaved(&mut self, entries: impl IntoIterator<Item = usize>) {
        self.unsaved.0.extend(entries);
    }

    /// The next entry to save, with its index; its mark goes.
    pub(crate) fn take_unsaved(&mut self) -> Option<(usize, Entry)> {
        while let Some(ix) = self.unsaved.0.pop_first() {
            if let Some(entry) = self.entries.get(ix) {
                return Some((ix, entry.to_saved()));
            }
        }
        None
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// When `turn` ended, in Unix milliseconds: the `TurnEnd` after its
    /// `TurnSummary`. `None` while it runs or when it changed no file.
    pub fn turn_ended_at(&self, turn: u32) -> Option<i64> {
        let summary = self
            .entries
            .iter()
            .position(|e| matches!(e, Entry::TurnSummary { turn: t } if *t == turn))?;
        self.entries[summary..].iter().find_map(|e| match e {
            Entry::TurnEnd { at, .. } => Some(*at as i64),
            _ => None,
        })
    }

    /// The text of a message the user sent, `back` messages from the newest
    /// (0 is the latest), for recalling it into the composer with Up.
    /// Messages with no text are skipped.
    pub fn sent_text(&self, back: usize) -> Option<&str> {
        self.entries
            .iter()
            .rev()
            .filter_map(|e| match e {
                Entry::User { message, .. }
                    if !message.text.trim().is_empty() && message.is_users() =>
                {
                    Some(message.text.as_str())
                }
                _ => None,
            })
            .nth(back)
    }

    pub fn pending_permissions(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.pending_request().is_some())
            .count()
    }

    pub fn pending_questions(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| matches!(e, Entry::Question(q) if q.state == crate::QuestionState::Pending))
            .count()
    }

    /// The calls about other sessions that wait for the user (`089`).
    pub fn waiting_steps(&self) -> impl Iterator<Item = &SessionStep> {
        self.entries.iter().filter_map(|e| match e {
            Entry::Session(step) if step.waits() => Some(step.as_ref()),
            _ => None,
        })
    }

    /// The entry of the line [`TestsLine::id`] names (`082`).
    pub fn tests_at(&self, id: u64) -> Option<usize> {
        self.entries
            .iter()
            .rposition(|e| matches!(e, Entry::Tests(line) if line.id == id))
    }

    /// The last line about tests, until another turn begins (`082` US1.5).
    pub fn tests_line(&self) -> Option<&TestsLine> {
        let of_turn = self.entries.iter().rev().take_while(|e| !e.begins_turn());
        of_turn.into_iter().find_map(|e| match e {
            Entry::Tests(line) => Some(line),
            _ => None,
        })
    }

    /// The step [`SessionStep::at`] names, with its entry index.
    pub fn step_at(&self, at: u64) -> Option<(usize, &SessionStep)> {
        self.entries.iter().enumerate().find_map(|(i, e)| match e {
            Entry::Session(step) if step.at == at => Some((i, step.as_ref())),
            _ => None,
        })
    }

    /// Changes the step [`SessionStep::at`] names, after its call ended: what
    /// the user did with it. The index of its entry.
    pub fn change_step(&mut self, at: u64, change: impl FnOnce(&mut SessionStep)) -> Option<usize> {
        let (i, step) = self.step_at(at)?;
        let mut step = step.clone();
        change(&mut step);
        self.mirror(Change::Changed(i), Entry::Session(Box::new(step)));
        Some(i)
    }

    /// Whether the agent's own report of call `id` is one of these steps.
    pub fn is_step(&self, id: &str) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(e, Entry::Session(s) if s.tool_call.as_deref() == Some(id)))
    }

    /// The question request with this id.
    pub fn question(&self, id: RequestId) -> Option<&crate::QuestionRequest> {
        self.entries.iter().find_map(|e| match e {
            Entry::Question(q) if q.id == id => Some(q),
            _ => None,
        })
    }

    /// The oldest question still waiting, with its entry index.
    pub fn oldest_question(&self) -> Option<(usize, &crate::QuestionRequest)> {
        self.entries.iter().enumerate().find_map(|(i, e)| match e {
            Entry::Question(q) if q.state == crate::QuestionState::Pending => Some((i, q)),
            _ => None,
        })
    }

    /// Applies a change made elsewhere (the driver's copy), so a mirror stays
    /// in step: an append pushes, a change replaces. What it changes is
    /// marked for the next save.
    pub fn mirror(&mut self, change: Change, entry: Entry) {
        match change {
            Change::Truncated(i) => {
                self.entries.truncate(i);
                self.unsaved.0.split_off(&i);
            }
            Change::Appended(i) if i >= self.entries.len() => {
                self.unsaved.0.insert(self.entries.len());
                self.entries.push(entry);
            }
            Change::Appended(i) | Change::Changed(i) => {
                if let Some(slot) = self.entries.get_mut(i) {
                    *slot = entry;
                    self.unsaved.0.insert(i);
                }
            }
        }
        // The session may be older than what the change comes from.
        if let Some(Entry::Tool(call)) = self.entries.get(change.index())
            && !call.pictures.is_empty()
        {
            let dropped = self.drop_old_pictures();
            self.unsaved.0.extend(dropped);
        }
    }

    /// The agent is logged in: its "Login needed" notices are done with
    /// (`085`). Whether there was one.
    pub fn logged_in(&mut self) -> bool {
        let mut found = false;
        for (i, entry) in self.entries.iter_mut().enumerate() {
            if let Entry::Notice(Notice::LoginNeeded { done, .. }) = entry
                && !*done
            {
                *done = true;
                self.unsaved.0.insert(i);
                found = true;
            }
        }
        found
    }

    pub fn apply(&mut self, update: Update) -> Vec<Change> {
        self.apply_at(update, now_millis())
    }

    /// [`apply`](Self::apply) with the time given, for tests.
    pub fn apply_at(&mut self, update: Update, now: u64) -> Vec<Change> {
        match update {
            Update::UserPrompt(message) => {
                // Retry: the same message, failed, goes back to Sending.
                let failed = self
                    .entries
                    .iter()
                    .rposition(|e| matches!(e, Entry::User { .. }));
                if let Some(i) = failed
                    && let Entry::User {
                        message: old,
                        state,
                        ..
                    } = &mut self.entries[i]
                    && matches!(state, SendState::Failed { .. })
                    && *old == message
                {
                    *state = SendState::Sending;
                    return vec![Change::Changed(i)];
                }
                let mut changes = self.end_undo();
                changes.extend(self.push(user_entry(message, now, false)));
                self.resolve_cursors();
                changes
            }
            Update::UserSteer(message) => {
                let changes = self.push(user_entry(message, now, true));
                self.resolve_cursors();
                changes
            }
            Update::Accepted => self.set_newest_user_state(SendState::Sending, SendState::Sent),
            Update::SendFailed { reason } => {
                self.set_newest_user_state(SendState::Sending, SendState::Failed { reason })
            }
            Update::Unsent => {
                let sending = self.entries.iter().rposition(
                    |e| matches!(e, Entry::User { state, .. } if *state == SendState::Sending),
                );
                let Some(ix) = sending else {
                    return Vec::new();
                };
                let after = self.entries.split_off(ix).into_iter().skip(1);
                let mut changes = vec![Change::Truncated(ix)];
                for entry in after {
                    changes.extend(self.push(entry));
                }
                changes
            }
            Update::UserChunk { text, message_id } => {
                let newest = self
                    .entries
                    .iter()
                    .rposition(|e| matches!(e, Entry::User { .. }));
                // A message typed in another client (Remote Control) comes
                // in chunks too: the next chunk of the same message (same
                // id; with no ids, the entry just before it) is more of it
                // (040 R3).
                let continues = newest.filter(|&i| match &self.entries[i] {
                    Entry::User {
                        remote: true,
                        message_id: known,
                        ..
                    } => match (known, &message_id) {
                        (Some(known), Some(id)) => known == id,
                        (None, None) => i + 1 == self.entries.len(),
                        _ => false,
                    },
                    _ => false,
                });
                if let Some(i) = continues {
                    if let Entry::User { message, .. } = &mut self.entries[i] {
                        message.text.push_str(&text);
                    }
                    return vec![Change::Changed(i)];
                }
                // The agent's echo of the prompt just sent is dropped (Zed);
                // its id is kept (research R2). Only a message of ours whose
                // turn has not ended can be echoed: after that, the same
                // words come from another client.
                let echo_of = newest.filter(|&i| match &self.entries[i] {
                    Entry::User {
                        message,
                        message_id: known,
                        remote: false,
                        ..
                    } => match (known, &message_id) {
                        (Some(known), Some(id)) => known == id,
                        _ => {
                            !self.entries[i..]
                                .iter()
                                .any(|e| matches!(e, Entry::TurnEnd { .. }))
                                && prompt_text(message).contains(text.trim())
                        }
                    },
                    _ => false,
                });
                match echo_of {
                    Some(i) => {
                        let mut changes = Vec::new();
                        if let Entry::User {
                            message_id: known, ..
                        } = &mut self.entries[i]
                            && known.is_none()
                            && message_id.is_some()
                        {
                            *known = message_id;
                            changes.push(Change::Changed(i));
                        }
                        self.resolve_cursors();
                        changes
                    }
                    None => {
                        // Not ours: a message of another client, or an
                        // unexpected one. Shown as the agent reported it.
                        let mut entry = user_entry(
                            OutgoingMessage {
                                text,
                                ..Default::default()
                            },
                            now,
                            false,
                        );
                        if let Entry::User {
                            message_id: id,
                            state,
                            remote,
                            ..
                        } = &mut entry
                        {
                            *id = message_id;
                            *state = SendState::Sent;
                            *remote = true;
                        }
                        let changes = self.push(entry);
                        self.resolve_cursors();
                        changes
                    }
                }
            }
            Update::AgentChunk { text, message_id } => self.chunk(false, text, message_id, now),
            Update::ThoughtChunk { text, message_id } => self.chunk(true, text, message_id, now),
            Update::ToolCall(fields) => self.tool(fields, true, now),
            Update::ToolCallUpdate(fields) => self.tool(fields, false, now),
            Update::Subagent(patch) => self.subagent(*patch, now),
            Update::SubagentPrompt { id, text } => {
                self.with_subagent(&id, |agent| agent.prompt = text)
            }
            Update::SubagentReturned { id, text } => {
                self.with_subagent(&id, |agent| agent.returned = Some(text))
            }
            Update::SubagentChunk {
                id,
                text,
                message_id,
            } => self.with_subagent(&id, |agent| match agent.messages.last_mut() {
                Some(last) if last.id == message_id => last.text.push_str(&text),
                _ => agent.messages.push(SubagentMessage {
                    id: message_id,
                    text,
                }),
            }),
            Update::Plan(items) => self.plan(items),
            Update::PlanRemoved { id } => {
                // The user may still want to read a plan the agent wrote.
                let text = self
                    .entries
                    .iter()
                    .any(|e| matches!(e, Entry::PlanReview(p) if p.agent_id.as_ref() == Some(&id)));
                if text {
                    Vec::new()
                } else {
                    self.plan(Vec::new())
                }
            }
            Update::PlanText { id, text } => self.plan_text(id, text, now),
            Update::PlanRequest { request, text } => self.plan_request(request, text, now),
            Update::Permission(request) => {
                let mut changes = Vec::new();
                // A new request on the same tool call replaces the pending one.
                for (i, e) in self.entries.iter_mut().enumerate() {
                    if e.pending_request()
                        .is_some_and(|p| p.tool_call == request.tool_call)
                        && e.cancel()
                    {
                        changes.push(Change::Changed(i));
                    }
                }
                changes.extend(self.push(Entry::Permission(request)));
                changes
            }
            Update::PermissionState { id, state } => {
                let answered = matches!(state, PermissionState::Decided { .. });
                self.answer(id, state, answered.then_some(now))
            }
            Update::PermissionDismissed { id } => {
                self.answer(id, PermissionState::Cancelled, Some(now))
            }
            Update::Question(request) => self.push(Entry::Question(request)),
            Update::QuestionState { id, state } => {
                let found = self
                    .entries
                    .iter_mut()
                    .enumerate()
                    .find_map(|(i, e)| match e {
                        Entry::Question(q) if q.id == id => Some((i, q)),
                        _ => None,
                    });
                match found {
                    Some((i, q))
                        if matches!(
                            q.state,
                            crate::QuestionState::Pending | crate::QuestionState::Opened
                        ) =>
                    {
                        q.state = state;
                        vec![Change::Changed(i)]
                    }
                    _ => Vec::new(),
                }
            }
            Update::Notice(notice) => {
                // The agent is gone: no end of the turn follows.
                let gone = matches!(notice, Notice::Disconnected { .. });
                let mut changes = self.push(Entry::Notice(notice));
                if gone {
                    changes.extend(self.end_review(0, now));
                }
                changes
            }
            Update::Session(step) => {
                // The same call goes on, or it is a new one.
                let waiting = self
                    .entries
                    .iter()
                    .position(|e| matches!(e, Entry::Session(s) if s.waits() && s.id == step.id));
                if let Some(i) = waiting {
                    self.entries[i] = Entry::Session(step);
                    return vec![Change::Changed(i)];
                }
                self.push(Entry::Session(step))
            }
            Update::PullRequest(line) => self.push(Entry::PullRequest(line)),
            Update::Tests(line) => match self.tests_at(line.id) {
                Some(i) => {
                    self.entries[i] = Entry::Tests(line);
                    vec![Change::Changed(i)]
                }
                None => self.push(Entry::Tests(line)),
            },
            Update::SelfStarted { reason } => self.push(Entry::SelfStarted { reason, at: now }),
            Update::TurnSummary { turn } => self.push(Entry::TurnSummary { turn }),
            Update::TurnEnd { model, cost } => {
                let record = self.turn_record(now, model, cost);
                let mut changes = self.end_review(record.duration_ms(), now);
                changes.extend(self.push(Entry::TurnEnd { at: now, record }));
                changes
            }
            Update::Checkpoint(checkpoint) => {
                let newest = self
                    .entries
                    .iter()
                    .rposition(|e| matches!(e, Entry::User { .. }));
                match newest {
                    Some(i) => {
                        if let Entry::User { checkpoint: c, .. } = &mut self.entries[i] {
                            *c = Some(checkpoint);
                        }
                        vec![Change::Changed(i)]
                    }
                    None => Vec::new(),
                }
            }
            Update::Cursor {
                id,
                anchor,
                fork,
                rewind,
            } => {
                match self.cursors.iter_mut().find(|c| c.id == id) {
                    Some(known) => {
                        if let Some(fork) = fork {
                            known.fork = fork;
                        }
                        if let Some(rewind) = rewind {
                            known.rewind = rewind;
                        }
                    }
                    // A cursor Coris cannot place is ignored (research R5).
                    None => match anchor {
                        Some(anchor) => self.cursors.push(CursorRecord {
                            id,
                            anchor,
                            fork: fork.unwrap_or(false),
                            rewind: rewind.unwrap_or(false),
                        }),
                        None => return Vec::new(),
                    },
                }
                self.resolve_cursors()
            }
            Update::Compaction {
                id,
                status,
                summary,
                before,
                after,
            } => self.compaction(id, status, summary, before, after),
            Update::CompactionChunk { id, text } => {
                match self
                    .entries
                    .iter()
                    .position(|e| matches!(e, Entry::Compaction { id: known, .. } if *known == id))
                {
                    Some(i) => {
                        if let Entry::Compaction { summary, .. } = &mut self.entries[i] {
                            summary.push_str(&text);
                        }
                        vec![Change::Changed(i)]
                    }
                    None => self.push(Entry::Compaction {
                        id,
                        status: CompactionStatus::InProgress,
                        summary: text,
                        before: None,
                        after: None,
                    }),
                }
            }
        }
    }

    /// The newest user entry in state `from` takes state `to`.
    fn set_newest_user_state(&mut self, from: SendState, to: SendState) -> Vec<Change> {
        let found = self
            .entries
            .iter()
            .rposition(|e| matches!(e, Entry::User { state, .. } if *state == from));
        match found {
            Some(i) => {
                if let Entry::User { state, .. } = &mut self.entries[i] {
                    *state = to;
                }
                vec![Change::Changed(i)]
            }
            None => Vec::new(),
        }
    }

    /// Unix milliseconds when what began the newest turn was sent.
    pub fn turn_began_at(&self) -> Option<u64> {
        self.entries.iter().rev().find_map(|entry| match entry {
            Entry::User { at, .. } | Entry::SelfStarted { at, .. } if entry.begins_turn() => {
                Some(*at)
            }
            _ => None,
        })
    }

    /// Start, steps and the rest of the record of the turn ending now.
    fn turn_record(
        &self,
        now: u64,
        model: Option<String>,
        cost: Option<(u64, String)>,
    ) -> TurnRecord {
        let began = self.entries.iter().rposition(Entry::begins_turn);
        let (started_at, steps) = match began {
            Some(i) => {
                let at = match &self.entries[i] {
                    Entry::User { at, .. } | Entry::SelfStarted { at, .. } => *at,
                    _ => now,
                };
                let steps = self.entries[i..]
                    .iter()
                    .filter(|e| matches!(e, Entry::Tool(_)))
                    .count();
                (at, steps as u32)
            }
            None => (now, 0),
        };
        TurnRecord {
            started_at,
            ended_at: now,
            steps,
            model,
            cost,
        }
    }

    fn compaction(
        &mut self,
        id: String,
        status: CompactionStatus,
        summary: Option<String>,
        before: Option<u64>,
        after: Option<u64>,
    ) -> Vec<Change> {
        let found = self
            .entries
            .iter()
            .position(|e| matches!(e, Entry::Compaction { id: known, .. } if *known == id));
        match found {
            Some(i) => {
                if let Entry::Compaction {
                    status: s,
                    summary: text,
                    before: b,
                    after: a,
                    ..
                } = &mut self.entries[i]
                {
                    *s = status;
                    if let Some(summary) = summary {
                        *text = summary;
                    }
                    if before.is_some() {
                        *b = before;
                    }
                    if after.is_some() {
                        *a = after;
                    }
                }
                self.resolve_cursors();
                vec![Change::Changed(i)]
            }
            None => {
                let changes = self.push(Entry::Compaction {
                    id,
                    status,
                    summary: summary.unwrap_or_default(),
                    before,
                    after,
                });
                self.resolve_cursors();
                changes
            }
        }
    }

    /// Sets each user entry's fork cursor from the cursors announced: one
    /// before its message id, or one after an entity that the user entry
    /// directly follows (research R5). Returns the entries that changed.
    fn resolve_cursors(&mut self) -> Vec<Change> {
        let mut fork: Vec<Option<String>> = vec![None; self.entries.len()];
        let mut rewind: Vec<Option<String>> = vec![None; self.entries.len()];
        for cursor in self.cursors.iter().filter(|c| c.fork || c.rewind) {
            if let Some(t) = self.cursor_target(&cursor.anchor) {
                if cursor.fork {
                    fork[t] = Some(cursor.id.clone());
                }
                if cursor.rewind {
                    rewind[t] = Some(cursor.id.clone());
                }
            }
        }
        let mut changes = Vec::new();
        for (i, entry) in self.entries.iter_mut().enumerate() {
            if let Entry::User {
                fork_cursor,
                rewind_cursor,
                ..
            } = entry
                && (*fork_cursor != fork[i] || *rewind_cursor != rewind[i])
            {
                *fork_cursor = fork[i].take();
                *rewind_cursor = rewind[i].take();
                changes.push(Change::Changed(i));
            }
        }
        changes
    }

    /// The user entry a cursor lies just before.
    fn cursor_target(&self, anchor: &CursorAnchor) -> Option<usize> {
        match anchor {
            CursorAnchor::BeforeUser(mid) => self
                .entries
                .iter()
                .position(|e| matches!(e, Entry::User { message_id: Some(id), .. } if id == mid)),
            CursorAnchor::After(entity) => {
                let after = self.entries.iter().position(|e| entity_is(e, entity))?;
                self.entries[after + 1..]
                    .iter()
                    .position(|e| matches!(e, Entry::User { .. }))
                    .map(|n| after + 1 + n)
            }
        }
    }

    /// Where the agent's rewind to `cursor` cuts: the first entry it
    /// removes (`064`). `None` for a cursor Coris cannot place.
    pub fn rewind_point(&self, cursor: &str) -> Option<usize> {
        let record = self.cursors.iter().find(|c| c.id == cursor)?;
        match &record.anchor {
            CursorAnchor::BeforeUser(_) => self.cursor_target(&record.anchor),
            CursorAnchor::After(entity) => self
                .entries
                .iter()
                .position(|e| entity_is(e, entity))
                .map(|i| i + 1),
        }
    }

    /// Removes the entries from `ix` on into `restore.dropped` and puts the
    /// restore in their place (`064` US2.3, US3.4). Cursors the cut
    /// invalidates are forgotten: `cursor`, and those anchored to a removed
    /// entry.
    pub fn cut(&mut self, ix: usize, cursor: Option<&str>, mut restore: Restore) -> Vec<Change> {
        let ix = ix.min(self.entries.len());
        let mut changes = self.end_undo();
        changes.retain(|c| c.index() < ix);
        restore.dropped = self.entries.split_off(ix);
        restore.undo = true;
        let kept = &self.entries;
        self.cursors.retain(|c| {
            Some(c.id.as_str()) != cursor
                && match &c.anchor {
                    CursorAnchor::BeforeUser(_) => true,
                    CursorAnchor::After(entity) => kept.iter().any(|e| entity_is(e, entity)),
                }
        });
        changes.push(Change::Truncated(ix));
        changes.extend(self.push(Entry::Restore(Box::new(restore))));
        changes.extend(self.resolve_cursors());
        changes
    }

    /// Records a restore of the code alone: the divider at the end.
    pub fn mark_restored(&mut self, mut restore: Restore) -> Vec<Change> {
        let mut changes = self.end_undo();
        restore.undo = true;
        changes.extend(self.push(Entry::Restore(Box::new(restore))));
        changes
    }

    /// Undo of the restore at `ix`: the entries it dropped go back in its
    /// place. `None` when `ix` holds no restore that can be undone.
    pub fn uncut(&mut self, ix: usize) -> Option<(Restore, Vec<Change>)> {
        let Some(Entry::Restore(restore)) = self.entries.get(ix) else {
            return None;
        };
        if !restore.undo {
            return None;
        }
        let Some(Entry::Restore(restore)) = self.entries.drain(ix..).next() else {
            return None;
        };
        let restore = *restore;
        let mut changes = vec![Change::Truncated(ix)];
        for entry in restore.dropped.iter().cloned() {
            changes.extend(self.push(entry));
        }
        changes.extend(self.resolve_cursors());
        Some((restore, changes))
    }

    /// Drops every cursor: the session now continues another agent session,
    /// whose cursors the agent announces anew.
    pub fn forget_cursors(&mut self) -> Vec<Change> {
        self.cursors.clear();
        self.resolve_cursors()
    }

    /// Undo is no longer offered on any restore.
    fn end_undo(&mut self) -> Vec<Change> {
        let mut changes = Vec::new();
        for (i, entry) in self.entries.iter_mut().enumerate() {
            if let Entry::Restore(restore) = entry
                && restore.undo
            {
                restore.undo = false;
                changes.push(Change::Changed(i));
            }
        }
        changes
    }

    fn push(&mut self, entry: Entry) -> Vec<Change> {
        self.entries.push(entry);
        vec![Change::Appended(self.entries.len() - 1)]
    }

    /// Agent and thought chunks (Athas thread.rs:836-879): a chunk joins the
    /// message with its id, even across tool calls, but never across a user
    /// prompt. Without an id it joins the last entry when that is of its kind.
    fn chunk(&mut self, thought: bool, text: String, id: Option<String>, now: u64) -> Vec<Change> {
        let same_kind = |e: &Entry| match e {
            Entry::Agent { .. } => !thought,
            Entry::Thought { .. } => thought,
            _ => false,
        };
        let entry_id = |e: &Entry| match e {
            Entry::Agent { message_id, .. } | Entry::Thought { message_id, .. } => {
                message_id.clone()
            }
            _ => None,
        };
        let target = match &id {
            Some(id) => self
                .entries
                .iter()
                .enumerate()
                .rev()
                .take_while(|(_, e)| !matches!(e, Entry::User { .. }))
                .find(|(_, e)| same_kind(e) && entry_id(e).as_ref() == Some(id))
                .map(|(i, _)| i),
            None => self
                .entries
                .last()
                .filter(|e| same_kind(e))
                .map(|_| self.entries.len() - 1),
        };
        match target {
            Some(i) => {
                match &mut self.entries[i] {
                    Entry::Agent { text: t, .. } => t.push_str(&text),
                    Entry::Thought {
                        text: t, ended_at, ..
                    } => {
                        t.push_str(&text);
                        *ended_at = now;
                    }
                    _ => unreachable!("the target is a chunk entry"),
                }
                vec![Change::Changed(i)]
            }
            None if thought => self.push(Entry::Thought {
                text,
                message_id: id,
                started_at: now,
                ended_at: now,
            }),
            None => self.push(Entry::Agent {
                text,
                message_id: id,
                at: now,
            }),
        }
    }

    /// Joins what the messages of a call say of its findings (`087`): only
    /// the first names the tool, a later one holds the list. False when the
    /// call is done and the update changes nothing.
    fn note_findings(&mut self, fields: &mut ToolCallFields) -> bool {
        if fields.findings_call {
            self.findings_calls
                .entry(fields.id.clone())
                .or_insert(FindingsCall::Runs(None));
        }
        match self.findings_calls.get_mut(&fields.id) {
            Some(FindingsCall::Runs(report)) => {
                if fields.report.is_some() {
                    *report = fields.report.take();
                }
                true
            }
            Some(FindingsCall::Done) => false,
            None => true,
        }
    }

    /// The call hands over findings, as this update or an earlier one says.
    pub(crate) fn hands_findings(&self, fields: &ToolCallFields) -> bool {
        fields.findings_call || self.findings_calls.contains_key(&fields.id)
    }

    /// The last line the agent said in the running turn, cut short.
    pub(crate) fn last_line(&self) -> Option<String> {
        self.entries[self.turn_begin()..]
            .iter()
            .rev()
            .find_map(|e| match e {
                Entry::Agent { text, .. } => text.lines().rev().find(|l| !l.trim().is_empty()),
                _ => None,
            })
            .map(|line| crate::findings::cut(line.trim(), 200))
    }

    /// The entry the running turn began with.
    fn turn_begin(&self) -> usize {
        self.entries
            .iter()
            .rposition(Entry::begins_turn)
            .unwrap_or(0)
    }

    /// The review command the running turn began with.
    fn review_command(&self) -> Option<String> {
        match self.entries.get(self.turn_begin()) {
            Some(Entry::User { message, .. }) if review_command(&message.text) => {
                Some(message.text.clone())
            }
            _ => None,
        }
    }

    /// The index of the running turn's list.
    fn review_of_turn(&self) -> Option<usize> {
        let begin = self.turn_begin();
        (begin..self.entries.len())
            .rev()
            .find(|i| matches!(self.entries[*i], Entry::CodeReview(_)))
    }

    /// The completed call at `ix` handed over findings: the card takes its
    /// place, or replaces the list the turn had before.
    fn hand_over(&mut self, ix: usize, now: u64) -> Option<Vec<Change>> {
        let Entry::Tool(call) = &self.entries[ix] else {
            return None;
        };
        if call.status != ToolStatus::Completed {
            return None;
        }
        let id = call.id.clone();
        let Some(FindingsCall::Runs(report)) = self.findings_calls.get_mut(&id) else {
            return None;
        };
        let report = report.take()?;
        self.findings_calls.insert(id.clone(), FindingsCall::Done);
        let Some(first) = self.review_of_turn() else {
            let review = CodeReview::new(id, now, self.review_command(), report);
            self.entries[ix] = Entry::CodeReview(Box::new(review));
            return Some(vec![Change::Changed(ix)]);
        };
        if let Entry::CodeReview(review) = &mut self.entries[first] {
            review.replace(report);
        }
        // The call of the second list leaves the transcript.
        let after = self.entries.split_off(ix).into_iter().skip(1);
        let mut changes = vec![Change::Changed(first), Change::Truncated(ix)];
        for entry in after {
            changes.extend(self.push(entry));
        }
        Some(changes)
    }

    /// A review that was stopped or failed before it handed a list over gets
    /// a card that says so (`087` R7).
    fn end_review(&mut self, after_ms: u64, now: u64) -> Vec<Change> {
        let begin = self.turn_begin();
        let ended = self.entries[begin..].iter().rev().find_map(|e| match e {
            Entry::Notice(Notice::Stopped) => Some(ReviewEnd::Stopped { after_ms }),
            Entry::Notice(Notice::Failed { reason, .. } | Notice::TurnEnded { reason }) => {
                Some(ReviewEnd::Failed {
                    reason: reason.clone(),
                })
            }
            Entry::Notice(Notice::Disconnected { .. }) => Some(ReviewEnd::Failed {
                reason: "the agent stopped working".into(),
            }),
            _ => None,
        });
        let (Some(ended), None, Some(command)) =
            (ended, self.review_of_turn(), self.review_command())
        else {
            return Vec::new();
        };
        let mut review = CodeReview::new(
            format!("review-{now}"),
            now,
            Some(command),
            Report::default(),
        );
        review.ended = Some(ended);
        self.push(Entry::CodeReview(Box::new(review)))
    }

    /// `tool_call` is an upsert that keeps the output gathered so far;
    /// `tool_call_update` patches and creates a placeholder for an unknown id
    /// (Zed 6524, Athas 892-934).
    fn tool(&mut self, mut fields: ToolCallFields, upsert: bool, now: u64) -> Vec<Change> {
        if !self.note_findings(&mut fields) {
            return Vec::new();
        }
        let found = self
            .entries
            .iter()
            .position(|e| matches!(e, Entry::Tool(t) if t.id == fields.id));
        let (index, change) = match found {
            Some(i) => (i, Change::Changed(i)),
            None => {
                self.entries.push(Entry::Tool(ToolCall {
                    id: fields.id.clone(),
                    kind: ToolKind::Other,
                    title: String::new(),
                    status: ToolStatus::Pending,
                    locations: Vec::new(),
                    line: None,
                    command: None,
                    output: Vec::new(),
                    diffs: Vec::new(),
                    added: 0,
                    removed: 0,
                    started_at: now,
                    ended_at: None,
                    subagent: None,
                    parent: None,
                    mcp: None,
                    pictures: Vec::new(),
                }));
                let i = self.entries.len() - 1;
                (i, Change::Appended(i))
            }
        };
        let Entry::Tool(call) = &mut self.entries[index] else {
            unreachable!("found a tool entry");
        };
        if let Some(kind) = fields.kind {
            call.kind = kind;
        }
        if let Some(title) = fields.title {
            call.title = title;
        }
        if let Some(status) = fields.status {
            if status.is_finished() && call.ended_at.is_none() {
                call.ended_at = Some(now);
            }
            // A finished call ends a sub-agent still reported live: its
            // status decides.
            if status.is_finished()
                && let Some(agent) = &mut call.subagent
                && agent.state.is_some_and(SubagentState::is_live)
            {
                agent.state = None;
            }
            call.status = status;
        }
        if let Some(locations) = fields.locations {
            call.locations = locations;
            call.line = fields.line;
        }
        if fields.command.is_some() {
            call.command = fields.command;
        }
        if let Some(new) = fields.subagent {
            let known = call.subagent.get_or_insert_with(Subagent::default);
            if !new.kind.is_empty() {
                known.kind = new.kind;
            }
            if !new.prompt.is_empty() {
                known.prompt = new.prompt;
            }
            if !new.task.is_empty() {
                known.task = new.task;
            }
        }
        if fields.parent.is_some() {
            call.parent = fields.parent;
        }
        if let Some(output) = fields.output
            && !(upsert && output.is_empty())
        {
            call.output = output;
        }
        if let Some(new) = fields.pictures
            && !(upsert && new.is_empty())
        {
            call.pictures = new;
        }
        if let Some(mcp) = fields.mcp {
            let detail = call.mcp.take().map(|m| m.detail);
            call.mcp = Some(McpCall {
                detail: detail.unwrap_or_default(),
                ..mcp
            });
        }
        // The input of a screenshot is how to take it.
        if let Some(mcp) = &mut call.mcp
            && let Some(detail) = fields.detail
            && !mcp.is_screenshot()
        {
            mcp.detail = detail;
        }
        if let Some(diffs) = fields.diffs
            && !(upsert && diffs.is_empty())
        {
            let (added, removed) = diffs.iter().fold((0, 0), |(a, r), d| {
                let diff = coris_git::diff_texts(&d.path, d.old_text.as_deref(), Some(&d.new_text));
                (a + diff.added, r + diff.removed)
            });
            call.added = added;
            call.removed = removed;
            call.diffs = diffs;
        }
        // An edit with only new files is a creation (R8).
        if call.kind == ToolKind::Edit
            && !call.diffs.is_empty()
            && call.diffs.iter().all(|d| d.old_text.is_none())
        {
            call.kind = ToolKind::Create;
        }
        let mut changes = match self.hand_over(index, now) {
            // A call that came all at once was never drawn.
            Some(changes) if changes[..] == [Change::Changed(index)] => vec![change],
            Some(changes) => changes,
            None => vec![change],
        };
        changes.extend(self.drop_old_pictures().into_iter().map(Change::Changed));
        changes
    }

    /// Takes the data of the oldest pictures past what a session keeps
    /// (`088` R6); the entries that changed.
    fn drop_old_pictures(&mut self) -> Vec<usize> {
        let (mut kept, mut bytes, mut changed) = (0, 0, Vec::new());
        for (i, entry) in self.entries.iter_mut().enumerate().rev() {
            let Entry::Tool(call) = entry else { continue };
            for picture in call.pictures.iter_mut().rev() {
                if picture.data.is_none() {
                    continue;
                }
                kept += 1;
                bytes += picture.bytes;
                if kept > pictures::MAX_IN_SESSION || bytes > pictures::MAX_SESSION_BYTES {
                    picture.leave_out(LeftOut::Old);
                    if changed.last() != Some(&i) {
                        changed.push(i);
                    }
                }
            }
        }
        changed
    }

    /// A child session's report: creates its call the first time, then
    /// patches it; its state also moves the call's status.
    fn subagent(&mut self, patch: SubagentPatch, now: u64) -> Vec<Change> {
        let status = patch.state.and_then(|state| match state {
            SubagentState::Running | SubagentState::Waiting => Some(ToolStatus::Running),
            SubagentState::Done => Some(ToolStatus::Completed),
            SubagentState::Stopped => Some(ToolStatus::Cancelled),
            SubagentState::Failed => Some(ToolStatus::Failed),
            SubagentState::Unknown => None,
        });
        let known = self.tool_call(&patch.id).is_some();
        let mut changes = self.tool(
            ToolCallFields {
                id: patch.id.clone(),
                title: patch.task.clone(),
                status: status.or((!known).then_some(ToolStatus::Running)),
                subagent: Some(Subagent::default()),
                parent: patch.parent,
                ..ToolCallFields::default()
            },
            false,
            now,
        );
        let Some(Change::Appended(i) | Change::Changed(i)) = changes.first().copied() else {
            return changes;
        };
        if let Entry::Tool(call) = &mut self.entries[i] {
            // Running again (a message sent to it later): no end yet.
            if !call.status.is_finished() {
                call.ended_at = None;
            }
            let agent = call.subagent.get_or_insert_with(Subagent::default);
            if let Some(task) = patch.task {
                agent.task = task;
            }
            if let Some(kind) = patch.kind {
                agent.kind = kind;
            }
            if let Some(state) = patch.state {
                agent.state = Some(state);
                if state != SubagentState::Failed {
                    agent.error = None;
                }
            }
            if patch.error.is_some() {
                agent.error = patch.error;
            }
            if let Some(cancel) = patch.cancel {
                agent.cancel = cancel;
            }
        }
        changes.truncate(1);
        changes
    }

    /// Changes the sub-agent of call `id`, if there is one.
    fn with_subagent(&mut self, id: &str, f: impl FnOnce(&mut Subagent)) -> Vec<Change> {
        let found = self
            .entries
            .iter_mut()
            .enumerate()
            .find_map(|(i, e)| match e {
                Entry::Tool(t) if t.id == id => t.subagent.as_mut().map(|a| (i, a)),
                _ => None,
            });
        match found {
            Some((i, agent)) => {
                f(agent);
                vec![Change::Changed(i)]
            }
            None => Vec::new(),
        }
    }

    /// Ends the pending request `id`; `at` when the user answered it.
    fn answer(&mut self, id: RequestId, state: PermissionState, at: Option<u64>) -> Vec<Change> {
        let Some(i) = self
            .entries
            .iter()
            .position(|e| e.pending_request().is_some_and(|p| p.id == id))
        else {
            return Vec::new();
        };
        if let Some(request) = self.entries[i].request_mut() {
            request.state = state;
        }
        if let Entry::PlanReview(plan) = &mut self.entries[i] {
            plan.answered_at = at;
        }
        vec![Change::Changed(i)]
    }

    /// The newest plan, with its entry index.
    pub fn newest_plan(&self) -> Option<(usize, &PlanReview)> {
        self.entries
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, e)| match e {
                Entry::PlanReview(p) => Some((i, &**p)),
                _ => None,
            })
    }

    /// The plan that waits for the user's answer: one at most.
    pub fn waiting_plan(&self) -> Option<(usize, &PlanReview)> {
        self.entries.iter().enumerate().find_map(|(i, e)| match e {
            Entry::PlanReview(p) if p.state() == PlanState::Waiting => Some((i, &**p)),
            _ => None,
        })
    }

    /// The plan that arrived at `at`, which names it.
    pub fn plan_at(&self, at: u64) -> Option<(usize, &PlanReview)> {
        self.entries.iter().enumerate().find_map(|(i, e)| match e {
            Entry::PlanReview(p) if p.at == at => Some((i, &**p)),
            _ => None,
        })
    }

    fn push_plan(
        &mut self,
        agent_id: Option<String>,
        text: String,
        request: Option<PermissionRequest>,
        now: u64,
    ) -> Vec<Change> {
        let newest = self.newest_plan().map_or(0, |(_, p)| p.at);
        self.push(Entry::PlanReview(Box::new(PlanReview {
            at: now.max(newest + 1),
            agent_id,
            text,
            request,
            answered_at: None,
        })))
    }

    /// A plan as text (`069` R3): the newest plan again, a new text for one
    /// nobody was asked about, or a new plan.
    fn plan_text(&mut self, id: String, text: String, now: u64) -> Vec<Change> {
        if text.trim().is_empty() {
            return Vec::new();
        }
        if let Some((i, newest)) = self.newest_plan()
            && newest.text.trim() == text.trim()
        {
            if newest.agent_id.as_ref() == Some(&id) {
                return Vec::new();
            }
            if let Entry::PlanReview(plan) = &mut self.entries[i] {
                plan.agent_id = Some(id);
            }
            return vec![Change::Changed(i)];
        }
        let shown = self.entries.iter().rposition(|e| {
            matches!(e, Entry::PlanReview(p)
                if p.request.is_none() && p.agent_id.as_ref() == Some(&id))
        });
        match shown {
            Some(i) => {
                if let Entry::PlanReview(plan) = &mut self.entries[i] {
                    plan.text = text;
                }
                vec![Change::Changed(i)]
            }
            None => self.push_plan(Some(id), text, None, now),
        }
    }

    /// The agent asks about a plan: the one it just sent as text, or a new
    /// one. A plan still waiting ends unanswered.
    fn plan_request(&mut self, request: PermissionRequest, text: String, now: u64) -> Vec<Change> {
        let mut changes: Vec<Change> = self
            .entries
            .iter_mut()
            .enumerate()
            .filter(|(_, e)| {
                matches!(e, Entry::PlanReview(_))
                    || e.request()
                        .is_some_and(|p| p.tool_call == request.tool_call)
            })
            .filter_map(|(i, e)| e.cancel().then_some(Change::Changed(i)))
            .collect();
        let joined = self
            .newest_plan()
            .filter(|(_, p)| p.request.is_none() && p.text.trim() == text.trim())
            .map(|(i, _)| i);
        match joined {
            Some(i) => {
                if let Entry::PlanReview(plan) = &mut self.entries[i] {
                    plan.request = Some(request);
                }
                changes.push(Change::Changed(i));
            }
            None => changes.extend(self.push_plan(None, text, Some(request), now)),
        }
        changes
    }

    fn plan(&mut self, items: Vec<PlanItem>) -> Vec<Change> {
        match self
            .entries
            .iter()
            .position(|e| matches!(e, Entry::Plan { .. }))
        {
            Some(i) => {
                self.entries[i] = Entry::Plan { items };
                vec![Change::Changed(i)]
            }
            None if items.is_empty() => Vec::new(),
            None => self.push(Entry::Plan { items }),
        }
    }

    /// The tool call with this id.
    pub fn tool_call(&self, id: &str) -> Option<&ToolCall> {
        self.entries.iter().find_map(|e| match e {
            Entry::Tool(t) if t.id == id => Some(t),
            _ => None,
        })
    }

    /// The sub-agents still running or waiting, in the order they started.
    pub fn running_subagents(&self) -> Vec<&ToolCall> {
        self.subagents()
            .into_iter()
            .filter(|t| self.subagent_state(t).is_some_and(SubagentState::is_live))
            .collect()
    }

    /// Every sub-agent, in the order they started (`049`).
    pub fn subagents(&self) -> Vec<&ToolCall> {
        self.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Tool(t) if t.subagent.is_some() => Some(t),
                _ => None,
            })
            .collect()
    }

    /// A sub-agent's state: Waiting while a request from it or one of its
    /// calls is pending, else as [`ToolCall::subagent_state`].
    pub fn subagent_state(&self, call: &ToolCall) -> Option<SubagentState> {
        let state = call.subagent_state()?;
        if state.is_live() && self.subagent_request(&call.id).is_some() {
            return Some(SubagentState::Waiting);
        }
        Some(state)
    }

    /// The pending permission request of sub-agent `id`: on its call or on
    /// one of the calls it made.
    pub fn subagent_request(&self, id: &str) -> Option<&PermissionRequest> {
        self.entries
            .iter()
            .filter_map(Entry::pending_request)
            .find(|p| {
                p.tool_call == id
                    || self
                        .tool_call(&p.tool_call)
                        .is_some_and(|t| t.parent.as_deref() == Some(id))
            })
    }

    /// The tool calls the sub-agent of call `parent` made, in order.
    pub fn calls_of(&self, parent: &str) -> Vec<&ToolCall> {
        self.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Tool(t) if t.parent.as_deref() == Some(parent) => Some(t),
                _ => None,
            })
            .collect()
    }

    /// The permission request with this id.
    pub fn permission(&self, id: RequestId) -> Option<&PermissionRequest> {
        self.entries
            .iter()
            .filter_map(Entry::request)
            .find(|p| p.id == id)
    }

    /// The oldest pending permission request (US3.8).
    pub fn oldest_pending(&self) -> Option<&PermissionRequest> {
        self.entries.iter().find_map(Entry::pending_request)
    }

    /// Saved copies keep no pending request: each becomes Cancelled (R7).
    pub fn cancel_pending(&mut self) -> Vec<Change> {
        let entries = self.entries.iter_mut().enumerate();
        entries
            .filter_map(|(i, e)| e.cancel().then_some(Change::Changed(i)))
            .collect()
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    fn call(kind: ToolKind, status: ToolStatus, added: usize) -> ToolCall {
        ToolCall {
            id: String::new(),
            kind,
            title: String::new(),
            status,
            locations: Vec::new(),
            line: None,
            command: None,
            output: Vec::new(),
            diffs: Vec::new(),
            added,
            removed: 0,
            started_at: 0,
            ended_at: None,
            subagent: None,
            parent: None,
            mcp: None,
            pictures: vec![],
        }
    }

    #[test]
    fn a_group_reads_as_in_the_design() {
        let done = ToolStatus::Completed;
        let calls = [
            call(ToolKind::Read, done, 0),
            call(ToolKind::Read, done, 0),
            call(ToolKind::Create, done, 42),
            call(ToolKind::Edit, done, 9),
        ];
        let group = ToolGroup::of(&calls.iter().collect::<Vec<_>>());
        assert_eq!(group.summary, "Read 2 files, created a file, edited a file");
        assert_eq!((group.added, group.failed, group.running), (51, 0, None));

        let calls = [
            call(ToolKind::Create, done, 58),
            call(ToolKind::Run, done, 0),
            call(ToolKind::Run, ToolStatus::Failed, 0),
            call(ToolKind::Run, ToolStatus::Running, 0),
        ];
        let group = ToolGroup::of(&calls.iter().collect::<Vec<_>>());
        assert_eq!(group.summary, "Created a file, ran 3 commands");
        assert_eq!((group.failed, group.running), (1, Some(3)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(text: &str, id: Option<&str>) -> Update {
        Update::AgentChunk {
            text: text.into(),
            message_id: id.map(str::to_owned),
        }
    }

    /// A list as the agent sends it; `(file, line, summary, severity)`.
    fn list(entries: &[(&str, u32, &str, &str)]) -> Report {
        let list: Vec<serde_json::Value> = entries
            .iter()
            .map(|(file, line, summary, severity)| {
                serde_json::json!({ "file": file, "line": line, "summary": summary,
                                    "severity": severity })
            })
            .collect();
        crate::findings::read(&serde_json::json!({ "findings": list })).unwrap()
    }

    fn call_update(id: &str, status: Option<ToolStatus>, report: Option<Report>) -> Update {
        Update::ToolCallUpdate(ToolCallFields {
            id: id.into(),
            status,
            report,
            ..Default::default()
        })
    }

    /// The first message of a call that hands over findings.
    fn findings_begin(id: &str) -> Update {
        Update::ToolCall(ToolCallFields {
            id: id.into(),
            title: Some("Report findings: none found".into()),
            status: Some(ToolStatus::Pending),
            findings_call: true,
            ..Default::default()
        })
    }

    fn reviews(c: &Conversation) -> Vec<&CodeReview> {
        let entries = c.entries().iter();
        entries
            .filter_map(|e| match e {
                Entry::CodeReview(r) => Some(&**r),
                _ => None,
            })
            .collect()
    }

    fn asked(text: &str) -> Conversation {
        let mut c = Conversation::default();
        c.apply_at(Update::UserPrompt(text.into()), 1_000);
        c
    }

    /// `087`: the card stands in the call's place when the call completes,
    /// not before, and what comes later of the call changes nothing.
    #[test]
    fn findings_take_the_calls_place_when_it_completes() {
        let mut c = asked("/code-review the refunds");
        c.apply_at(findings_begin("f"), 2_000);
        c.apply_at(agent("meanwhile", Some("m")), 2_100);
        let entries = [
            ("a.rs", 3, "Small.", "nit"),
            ("b.rs", 9, "Big.", "important"),
        ];
        c.apply_at(call_update("f", None, Some(list(&entries))), 2_200);
        assert!(reviews(&c).is_empty());
        let done = call_update("f", Some(ToolStatus::Completed), None);
        assert_eq!(c.apply_at(done.clone(), 3_000), [Change::Changed(1)]);
        let [review] = reviews(&c)[..] else {
            panic!("one card: {:#?}", c.entries())
        };
        assert_eq!((review.call.as_str(), review.at), ("f", 3_000));
        assert_eq!(review.asked(), Some("the refunds"));
        let titles: Vec<&str> = review.findings.iter().map(|f| f.title.as_str()).collect();
        assert_eq!(titles, ["Big", "Small"]);
        let before = c.entries().to_vec();
        assert!(c.apply_at(done, 4_000).is_empty());
        assert!(c.apply_at(findings_begin("f"), 4_000).is_empty());
        assert_eq!(c.entries(), before);
    }

    /// An empty input is no list: only a list that is there is "no findings".
    #[test]
    fn a_call_without_a_list_or_that_failed_stays_a_tool_call() {
        let mut c = asked("/code-review");
        c.apply_at(findings_begin("f"), 0);
        c.apply_at(call_update("f", Some(ToolStatus::Completed), None), 0);
        c.apply_at(findings_begin("g"), 0);
        let failed = call_update("g", Some(ToolStatus::Failed), Some(list(&[])));
        c.apply_at(failed, 0);
        // Another tool whose input has a list.
        c.apply_at(
            call_update("h", Some(ToolStatus::Completed), Some(list(&[]))),
            0,
        );
        assert!(reviews(&c).is_empty());
        assert_eq!(c.entries().len(), 4);
        c.apply_at(findings_begin("i"), 0);
        c.apply_at(call_update("i", None, Some(list(&[]))), 0);
        c.apply_at(call_update("i", Some(ToolStatus::Completed), None), 0);
        assert!(reviews(&c)[0].findings.is_empty());
    }

    #[test]
    fn a_second_list_in_a_turn_replaces_the_first() {
        let mut c = asked("/code-review --fix");
        let hand = |c: &mut Conversation, id: &str, report: Report| {
            c.apply_at(findings_begin(id), 0);
            c.apply_at(call_update(id, None, Some(report)), 0);
            c.apply_at(call_update(id, Some(ToolStatus::Completed), None), 0)
        };
        let mut first = list(&[("a.rs", 3, "One.", "nit"), ("b.rs", 9, "Two.", "nit")]);
        first.findings[1].path = Some("/w/b.rs".into());
        hand(&mut c, "f", first);
        c.apply_at(agent("fixing", Some("m")), 0);
        let mut second = list(&[("b.rs", 7, "Two.", "nit"), ("c.rs", 1, "Three.", "nit")]);
        second.findings[0].outcome = Some(crate::findings::Outcome::Fixed);
        let mut mirror = Conversation::from_entries(c.entries().to_vec());
        c.apply_at(findings_begin("g"), 0);
        mirror.mirror(Change::Appended(3), c.entries()[3].clone());
        c.apply_at(agent("after", Some("n")), 0);
        mirror.mirror(Change::Appended(4), c.entries()[4].clone());
        c.apply_at(call_update("g", None, Some(second)), 0);
        for change in c.apply_at(call_update("g", Some(ToolStatus::Completed), None), 0) {
            let entry = c.entries().get(change.index()).cloned();
            mirror.mirror(change, entry.unwrap_or(Entry::TurnSummary { turn: 0 }));
        }
        let [review] = reviews(&c)[..] else {
            panic!("one card: {:#?}", c.entries())
        };
        assert_eq!(review.call, "f");
        let ids: Vec<u32> = review.findings.iter().map(|f| f.id).collect();
        assert_eq!(ids, [1, 2]);
        let known = &review.findings[0];
        assert_eq!((known.line, known.path.is_some()), (Some(9), true));
        assert_eq!(known.outcome, Some(crate::findings::Outcome::Fixed));
        // The second call is gone, and a copy follows.
        assert_eq!(c.entries().len(), 4);
        assert_eq!(mirror.entries(), c.entries());
        // The next turn's list is another review.
        c.apply_at(Update::UserPrompt("again".into()), 0);
        hand(&mut c, "h", list(&[("b.rs", 7, "Two.", "nit")]));
        assert_eq!(reviews(&c).len(), 2);
        assert_eq!(reviews(&c)[1].command, None);
    }

    /// US6.1: words are words, whatever they name.
    #[test]
    fn prose_gives_no_card() {
        let mut c = asked("/code-review");
        let text = "a.rs:3 — important — wrong\n```json\n{\"findings\": \
                    [{\"file\": \"a.rs\", \"summary\": \"wrong\"}]}\n```";
        c.apply_at(agent(text, Some("m")), 0);
        c.apply_at(end(), 1);
        assert!(reviews(&c).is_empty());
    }

    fn end() -> Update {
        Update::TurnEnd {
            model: None,
            cost: None,
        }
    }

    /// US1.7: stopped and failed, with and without a list.
    #[test]
    fn a_review_that_did_not_end_by_itself_says_so() {
        let failed = Notice::Failed {
            reason: "no more tokens".into(),
            stderr_hint: None,
        };
        for (notice, want) in [
            (Notice::Stopped, ReviewEnd::Stopped { after_ms: 5_000 }),
            (
                failed,
                ReviewEnd::Failed {
                    reason: "no more tokens".into(),
                },
            ),
        ] {
            for with_list in [false, true] {
                let mut c = asked("/code-review");
                if with_list {
                    c.apply_at(findings_begin("f"), 0);
                    c.apply_at(
                        call_update("f", None, Some(list(&[("a.rs", 1, "One.", "nit")]))),
                        0,
                    );
                    c.apply_at(call_update("f", Some(ToolStatus::Completed), None), 0);
                }
                c.apply_at(Update::Notice(notice.clone()), 6_000);
                c.apply_at(end(), 6_000);
                let [review] = reviews(&c)[..] else {
                    panic!("one card: {:#?}", c.entries())
                };
                assert_eq!(review.ended.as_ref(), (!with_list).then_some(&want));
                assert_eq!(review.findings.len(), usize::from(with_list));
                assert_eq!(review.command.as_deref(), Some("/code-review"));
            }
            // A turn that is no review.
            let mut c = asked("/code-reviewer");
            c.apply_at(Update::Notice(notice), 0);
            c.apply_at(end(), 0);
            assert!(reviews(&c).is_empty());
        }
        let mut c = asked("/code-review");
        c.apply_at(
            Update::Notice(Notice::Disconnected { stderr_hint: None }),
            0,
        );
        assert!(matches!(
            reviews(&c)[0].ended,
            Some(ReviewEnd::Failed { .. })
        ));
    }

    #[test]
    fn turn_ended_at_is_the_end_after_the_turns_summary() {
        let end = |at| Entry::TurnEnd {
            at,
            record: TurnRecord::default(),
        };
        let c = Conversation::from_entries(vec![
            Entry::TurnSummary { turn: 1 },
            end(1_000),
            Entry::TurnSummary { turn: 2 },
        ]);
        assert_eq!(c.turn_ended_at(1), Some(1_000));
        assert_eq!(c.turn_ended_at(2), None, "still running");
        assert_eq!(c.turn_ended_at(3), None);
    }

    #[test]
    fn sent_text_counts_back_from_the_newest_message() {
        let user = |text: &str| Entry::User {
            message: OutgoingMessage {
                text: text.into(),
                ..Default::default()
            },
            state: SendState::sent(),
            at: 0,
            message_id: None,
            fork_cursor: None,
            rewind_cursor: None,
            checkpoint: None,
            steered: false,
            remote: false,
        };
        let c = Conversation::from_entries(vec![
            user("first"),
            Entry::Agent {
                text: "reply".into(),
                message_id: None,
                at: 0,
            },
            user(""),
            user("second"),
        ]);
        assert_eq!(c.sent_text(0), Some("second"));
        assert_eq!(c.sent_text(1), Some("first"));
        assert_eq!(c.sent_text(2), None);
        assert_eq!(Conversation::default().sent_text(0), None);
    }

    fn texts(c: &Conversation) -> Vec<String> {
        c.entries()
            .iter()
            .map(|e| match e {
                Entry::User { message, .. } => format!("U:{}", message.text),
                Entry::Agent { text, .. } => format!("A:{text}"),
                Entry::Thought { text, .. } => format!("T:{text}"),
                Entry::Tool(t) => format!("tool:{}", t.id),
                Entry::Plan { items } => format!("plan:{}", items.len()),
                _ => "other".into(),
            })
            .collect()
    }

    fn echo(text: &str, id: &str) -> Update {
        Update::UserChunk {
            text: text.into(),
            message_id: Some(id.into()),
        }
    }

    fn user(c: &Conversation, i: usize) -> (&SendState, Option<&str>, Option<&str>) {
        match &c.entries()[i] {
            Entry::User {
                state,
                message_id,
                fork_cursor,
                ..
            } => (state, message_id.as_deref(), fork_cursor.as_deref()),
            other => panic!("not a user entry: {other:?}"),
        }
    }

    #[test]
    fn a_sent_message_is_sending_then_sent_or_failed() {
        let mut c = Conversation::default();
        assert_eq!(
            c.apply(Update::UserPrompt("hi".into())),
            [Change::Appended(0)]
        );
        assert_eq!(user(&c, 0).0, &SendState::Sending);
        assert_eq!(c.apply(Update::Accepted), [Change::Changed(0)]);
        assert_eq!(user(&c, 0).0, &SendState::Sent);
        // Nothing is sending now.
        assert!(c.apply(Update::Accepted).is_empty());
        assert!(
            c.apply(Update::SendFailed { reason: "x".into() })
                .is_empty()
        );
    }

    #[test]
    fn a_failed_message_goes_back_to_sending_when_sent_again() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("hi".into()));
        c.apply(Update::SendFailed {
            reason: "not connected".into(),
        });
        assert!(matches!(user(&c, 0).0, SendState::Failed { reason } if reason == "not connected"));
        // The same message again is Retry: in place, not a second entry.
        assert_eq!(
            c.apply(Update::UserPrompt("hi".into())),
            [Change::Changed(0)]
        );
        assert_eq!(c.entries().len(), 1);
        assert_eq!(user(&c, 0).0, &SendState::Sending);
        // Another message is a new entry.
        c.apply(Update::SendFailed { reason: "x".into() });
        c.apply(Update::UserPrompt("other".into()));
        assert_eq!(c.entries().len(), 2);
    }

    #[test]
    fn an_unsent_message_leaves_what_came_after_it() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("first".into()));
        c.apply(Update::Accepted);
        c.apply(Update::UserPrompt("second".into()));
        c.apply(Update::Notice(Notice::NewConversation));
        let changes = c.apply(Update::Unsent);
        assert_eq!(changes, [Change::Truncated(1), Change::Appended(1)]);
        assert!(matches!(c.entries()[1], Entry::Notice(_)));
        assert!(c.apply(Update::Unsent).is_empty());
    }

    #[test]
    fn the_echo_is_dropped_and_its_id_kept() {
        let mut c = Conversation::default();
        let mut message = OutgoingMessage::text("Use 422.");
        message.quotes.push(crate::Quote { text: "a".into() });
        c.apply(Update::UserPrompt(message));
        // The echo carries the quote too, and may come in chunks.
        assert_eq!(c.apply(echo("> a\n\nUse 422.", "m1")), [Change::Changed(0)]);
        assert!(c.apply(echo("Use 422.", "m1")).is_empty());
        assert_eq!(c.entries().len(), 1);
        assert_eq!(user(&c, 0).1, Some("m1"));
    }

    #[test]
    fn a_user_chunk_that_is_no_echo_is_a_new_entry() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("hi".into()));
        c.apply(echo("something else entirely", "m9"));
        assert_eq!(c.entries().len(), 2);
        assert_eq!(user(&c, 1).1, Some("m9"));
    }

    /// 040 R3: a message typed in another client arrives in chunks with one
    /// id; every chunk is kept.
    #[test]
    fn a_remote_message_in_two_chunks_is_one_entry_with_all_its_text() {
        let mut c = Conversation::default();
        c.apply(echo("Fix the", "r1"));
        c.apply(echo(" tests", "r1"));
        // A chunk equal to text already there is still text.
        c.apply(echo(" tests", "r1"));
        assert_eq!(c.entries().len(), 1);
        assert_eq!(texts(&c), ["U:Fix the tests tests"]);
        assert!(matches!(
            &c.entries()[0],
            Entry::User {
                remote: true,
                state: SendState::Sent,
                ..
            }
        ));
        // The next remote message is its own entry.
        c.apply(echo("Next", "r2"));
        assert_eq!(texts(&c), ["U:Fix the tests tests", "U:Next"]);
    }

    /// 040 R3: without ids, a remote text that happens to sit inside the
    /// last local message is still a message of its own.
    #[test]
    fn a_remote_text_inside_the_last_local_message_is_shown() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("/remote-control".into()));
        c.apply(Update::Accepted);
        c.apply(Update::TurnEnd {
            model: None,
            cost: None,
        });
        c.apply(Update::UserChunk {
            text: "remote".into(),
            message_id: None,
        });
        assert_eq!(texts(&c)[0], "U:/remote-control");
        assert_eq!(texts(&c).last().unwrap(), "U:remote");
    }

    /// The echo of a local message is still merged, and still only once.
    #[test]
    fn a_local_echo_is_still_merged_after_a_remote_message() {
        let mut c = Conversation::default();
        c.apply(echo("from the phone", "r1"));
        c.apply(Update::UserPrompt("local".into()));
        assert_eq!(c.apply(echo("local", "m2")), [Change::Changed(1)]);
        assert!(c.apply(echo("local", "m2")).is_empty());
        assert_eq!(texts(&c), ["U:from the phone", "U:local"]);
    }

    #[test]
    fn a_steered_message_sits_where_it_was_sent() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("go".into()));
        c.apply(agent("working", Some("a1")));
        c.apply(Update::UserSteer("also this".into()));
        c.apply(agent(" more", Some("a2")));
        assert_eq!(texts(&c), ["U:go", "A:working", "U:also this", "A: more"]);
        assert!(matches!(&c.entries()[2], Entry::User { steered: true, .. }));
    }

    #[test]
    fn a_cursor_before_a_user_message_lands_on_it_whenever_it_arrives() {
        let before = |id: &str, mid: &str| Update::Cursor {
            id: id.into(),
            anchor: Some(CursorAnchor::BeforeUser(mid.into())),
            fork: Some(true),
            rewind: None,
        };
        // The cursor first, the echo after.
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("one".into()));
        c.apply(before("before:m1", "m1"));
        assert_eq!(user(&c, 0).2, None);
        c.apply(echo("one", "m1"));
        assert_eq!(user(&c, 0).2, Some("before:m1"));
        // The echo first, the cursor after.
        c.apply(Update::UserPrompt("two".into()));
        c.apply(echo("two", "m2"));
        assert_eq!(user(&c, 1).2, None);
        assert_eq!(c.apply(before("before:m2", "m2")), [Change::Changed(1)]);
        assert_eq!(user(&c, 1).2, Some("before:m2"));
    }

    #[test]
    fn a_cursor_that_stops_offering_fork_is_cleared() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("one".into()));
        c.apply(echo("one", "m1"));
        let cursor = |fork| Update::Cursor {
            id: "before:m1".into(),
            anchor: Some(CursorAnchor::BeforeUser("m1".into())),
            fork,
            rewind: None,
        };
        c.apply(cursor(Some(true)));
        assert_eq!(user(&c, 0).2, Some("before:m1"));
        // An update that says nothing about capabilities changes nothing.
        c.apply(cursor(None));
        assert_eq!(user(&c, 0).2, Some("before:m1"));
        c.apply(cursor(Some(false)));
        assert_eq!(user(&c, 0).2, None);
    }

    #[test]
    fn a_cursor_after_an_entity_lands_on_the_next_user_message() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("one".into()));
        c.apply(agent("done", Some("a1")));
        c.apply(Update::UserPrompt("two".into()));
        c.apply(Update::Cursor {
            id: "after:e".into(),
            anchor: Some(CursorAnchor::After(EntityRef::Agent("a1".into()))),
            fork: Some(true),
            rewind: None,
        });
        assert_eq!(user(&c, 0).2, None);
        assert_eq!(user(&c, 2).2, Some("after:e"));
    }

    #[test]
    fn a_cursor_without_a_known_anchor_is_ignored() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("one".into()));
        assert!(
            c.apply(Update::Cursor {
                id: "x".into(),
                anchor: None,
                fork: Some(true),
                rewind: None,
            })
            .is_empty()
        );
    }

    #[test]
    fn cursors_are_not_saved() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("one".into()));
        c.apply(echo("one", "m1"));
        c.apply(Update::Cursor {
            id: "before:m1".into(),
            anchor: Some(CursorAnchor::BeforeUser("m1".into())),
            fork: Some(true),
            rewind: None,
        });
        let json = serde_json::to_string(&c).unwrap();
        let back: Conversation = serde_json::from_str(&json).unwrap();
        assert_eq!(user(&back, 0).2, None);
        assert_eq!(user(&back, 0).1, Some("m1"));
    }

    #[test]
    fn a_compaction_is_an_upsert_with_its_summary_and_counts() {
        let mut c = Conversation::default();
        let up = |status, summary: Option<&str>, before, after| Update::Compaction {
            id: "c1".into(),
            status,
            summary: summary.map(str::to_owned),
            before,
            after,
        };
        assert_eq!(
            c.apply(up(CompactionStatus::InProgress, None, Some(180_000), None)),
            [Change::Appended(0)]
        );
        c.apply(Update::CompactionChunk {
            id: "c1".into(),
            text: "Kept: the plan.".into(),
        });
        assert_eq!(
            c.apply(up(CompactionStatus::Completed, None, None, Some(21_000))),
            [Change::Changed(0)]
        );
        assert_eq!(c.entries().len(), 1);
        assert!(matches!(
            &c.entries()[0],
            Entry::Compaction {
                status: CompactionStatus::Completed,
                summary,
                before: Some(180_000),
                after: Some(21_000),
                ..
            } if summary == "Kept: the plan."
        ));
    }

    #[test]
    fn a_summary_chunk_before_its_compaction_creates_it() {
        let mut c = Conversation::default();
        c.apply(Update::CompactionChunk {
            id: "c2".into(),
            text: "s".into(),
        });
        assert!(matches!(&c.entries()[0],
            Entry::Compaction { status: CompactionStatus::InProgress, summary, .. } if summary == "s"));
    }

    #[test]
    fn a_turn_record_counts_steps_since_the_message_and_keeps_model_and_cost() {
        let mut c = Conversation::default();
        c.apply_at(Update::UserPrompt("first".into()), 1_000);
        c.apply_at(Update::ToolCall(tool("old")), 1_100);
        c.apply_at(
            Update::TurnEnd {
                model: None,
                cost: None,
            },
            2_000,
        );
        c.apply_at(Update::UserPrompt("second".into()), 10_000);
        c.apply_at(Update::ToolCall(tool("t1")), 10_100);
        assert_eq!(c.turn_began_at(), Some(10_000));
        c.apply_at(Update::ToolCall(tool("t2")), 10_200);
        c.apply_at(Update::ToolCall(tool("t3")), 10_300);
        c.apply_at(
            Update::TurnEnd {
                model: Some("Opus".into()),
                cost: Some((12, "USD".into())),
            },
            82_000,
        );
        let Some(Entry::TurnEnd { at, record }) = c.entries().last() else {
            panic!("no turn end");
        };
        assert_eq!(*at, 82_000);
        assert_eq!(record.steps, 3);
        assert_eq!((record.started_at, record.ended_at), (10_000, 82_000));
        assert_eq!(record.duration_ms(), 72_000);
        assert_eq!(record.model.as_deref(), Some("Opus"));
        assert_eq!(record.cost, Some((12, "USD".into())));
    }

    /// `073` US5: the turn the agent began by itself is counted from its line.
    #[test]
    fn a_turn_the_agent_began_has_its_own_record() {
        let mut c = Conversation::default();
        c.apply_at(Update::UserPrompt("first".into()), 1_000);
        c.apply_at(Update::ToolCall(tool("old")), 1_100);
        c.apply_at(Update::SelfStarted { reason: None }, 10_000);
        c.apply_at(Update::ToolCall(tool("t1")), 10_100);
        c.apply_at(
            Update::TurnEnd {
                model: None,
                cost: None,
            },
            12_000,
        );
        let Some(Entry::TurnEnd { record, .. }) = c.entries().last() else {
            panic!("no turn end");
        };
        assert_eq!((record.started_at, record.steps), (10_000, 1));
    }

    #[test]
    fn an_agent_message_carries_the_time_of_its_first_chunk() {
        let mut c = Conversation::default();
        c.apply_at(agent("a", Some("m")), 5_000);
        c.apply_at(agent("b", Some("m")), 6_000);
        assert!(matches!(&c.entries()[0], Entry::Agent { at: 5_000, .. }));
    }

    #[test]
    fn a_turn_end_is_stamped_with_the_time_it_is_applied() {
        let mut c = Conversation::default();
        assert_eq!(
            c.apply_at(
                Update::TurnEnd {
                    model: None,
                    cost: None
                },
                1_700_000_000_000
            ),
            [Change::Appended(0)]
        );
        assert!(matches!(
            c.entries(),
            [Entry::TurnEnd {
                at: 1_700_000_000_000,
                ..
            }]
        ));
    }

    fn tool(id: &str) -> ToolCallFields {
        ToolCallFields {
            id: id.into(),
            kind: Some(ToolKind::Read),
            title: Some("Read a.rs".into()),
            status: Some(ToolStatus::Running),
            locations: Some(vec!["/w/a.rs".into()]),
            line: None,
            command: None,
            output: Some(vec![]),
            diffs: Some(vec![]),
            ..ToolCallFields::default()
        }
    }

    /// The line comes and goes with the locations (`030` R1).
    #[test]
    fn a_tool_calls_line_follows_its_locations() {
        let mut c = Conversation::default();
        c.apply_at(Update::ToolCall(tool("t")), 0);
        let line = |c: &Conversation| match &c.entries()[0] {
            Entry::Tool(t) => t.line,
            _ => panic!("a tool call"),
        };
        assert_eq!(line(&c), None);
        let mut update = ToolCallFields {
            id: "t".into(),
            locations: Some(vec!["/w/a.rs".into()]),
            line: Some(42),
            ..ToolCallFields::default()
        };
        c.apply_at(Update::ToolCallUpdate(update.clone()), 1);
        assert_eq!(line(&c), Some(42));
        update.locations = None;
        update.line = None;
        c.apply_at(Update::ToolCallUpdate(update), 2);
        assert_eq!(
            line(&c),
            Some(42),
            "an update without locations keeps the line"
        );
    }

    /// `bytes` is what the picture says it has; the limits go by that.
    fn picture(at: u64, bytes: u64) -> ToolPicture {
        ToolPicture {
            mime: "image/png".into(),
            bytes,
            size: Some((1, 1)),
            at,
            data: Some(crate::pictures::PictureData([1u8].into())),
            left_out: None,
        }
    }

    fn with_pictures(id: &str, pictures: Vec<ToolPicture>) -> Update {
        Update::ToolCallUpdate(ToolCallFields {
            id: id.into(),
            pictures: Some(pictures),
            ..ToolCallFields::default()
        })
    }

    fn call(c: &Conversation, i: usize) -> &ToolCall {
        match &c.entries()[i] {
            Entry::Tool(t) => t,
            _ => panic!("a tool call"),
        }
    }

    /// `088` contracts/wire.md: an update without the fields changes
    /// nothing, and neither does an empty input.
    #[test]
    fn a_servers_call_keeps_its_name_its_detail_and_its_pictures() {
        let mut c = Conversation::default();
        c.apply(Update::ToolCall(ToolCallFields {
            id: "t".into(),
            mcp: McpCall::read(Some("mcp__browser__browser_navigate"), None),
            ..ToolCallFields::default()
        }));
        for detail in [Some("localhost:5173"), None] {
            c.apply(Update::ToolCallUpdate(ToolCallFields {
                id: "t".into(),
                detail: detail.map(str::to_owned),
                ..ToolCallFields::default()
            }));
        }
        c.apply(Update::ToolCallUpdate(ToolCallFields {
            id: "t".into(),
            mcp: McpCall::read(Some("mcp__browser__browser_navigate"), None),
            ..ToolCallFields::default()
        }));
        let mcp = call(&c, 0).mcp.clone().unwrap();
        assert_eq!(
            (mcp.label().as_str(), mcp.detail.as_str()),
            ("browser · navigate", "localhost:5173")
        );
        c.apply(with_pictures("t", vec![picture(1, 1)]));
        c.apply(Update::ToolCallUpdate(ToolCallFields {
            id: "t".into(),
            status: Some(ToolStatus::Completed),
            ..ToolCallFields::default()
        }));
        assert_eq!(call(&c, 0).pictures.len(), 1);
        // Another tool's input is not a detail of anything.
        c.apply(Update::ToolCallUpdate(ToolCallFields {
            detail: Some("x".into()),
            ..tool("other")
        }));
        assert_eq!(call(&c, 1).mcp, None);
    }

    #[test]
    fn a_screenshot_without_a_picture_is_lost() {
        let mut c = Conversation::default();
        let name = "mcp__browser__browser_take_screenshot";
        c.apply(Update::ToolCall(ToolCallFields {
            mcp: McpCall::read(Some(name), None),
            ..tool("t")
        }));
        assert!(!call(&c, 0).lost_picture(), "it still runs");
        c.apply(Update::ToolCallUpdate(ToolCallFields {
            id: "t".into(),
            status: Some(ToolStatus::Completed),
            ..ToolCallFields::default()
        }));
        assert!(call(&c, 0).lost_picture());
        c.apply(with_pictures("t", vec![picture(1, 1)]));
        assert!(!call(&c, 0).lost_picture());
    }

    /// `088` R6: the newest 100 pictures and 50 MB; the entries that lose
    /// one are saved again, and a mirror ends the same.
    #[test]
    fn the_oldest_pictures_make_room() {
        let kept = |c: &Conversation| -> Vec<usize> {
            (0..c.entries().len())
                .map(|i| {
                    (call(c, i).pictures.iter())
                        .filter(|p| p.data.is_some())
                        .count()
                })
                .collect()
        };
        let mut c = Conversation::default();
        let mut mirror = Conversation::default();
        let add = |c: &mut Conversation, mirror: &mut Conversation, id: &str, new| {
            c.apply(Update::ToolCall(tool(id)));
            let changes = c.apply(with_pictures(id, new));
            for i in 0..c.entries().len() {
                let change = match i < mirror.entries().len() {
                    true => Change::Changed(i),
                    false => Change::Appended(i),
                };
                mirror.mirror(change, c.entries()[i].clone());
            }
            changes
        };
        add(&mut c, &mut mirror, "a", vec![picture(1, 1), picture(2, 1)]);
        add(
            &mut c,
            &mut mirror,
            "b",
            (0..98).map(|n| picture(n, 1)).collect(),
        );
        assert_eq!(kept(&c), [2, 98]);
        let changes = add(&mut c, &mut mirror, "c", vec![picture(9, 1)]);
        assert_eq!(kept(&c), [1, 98, 1]);
        assert_eq!(changes, [Change::Changed(2), Change::Changed(0)]);
        assert_eq!(call(&c, 0).pictures[0].left_out, Some(LeftOut::Old));
        assert_eq!(kept(&mirror), kept(&c));

        add(&mut c, &mut mirror, "d", vec![picture(9, 49_999_998)]);
        assert_eq!(kept(&c), [0, 1, 1, 1], "50 MB with the two before it");
        assert_eq!(kept(&mirror), kept(&c));
    }

    #[test]
    fn consecutive_chunks_join() {
        let mut c = Conversation::default();
        assert_eq!(c.apply(agent("Hel", None)), [Change::Appended(0)]);
        assert_eq!(c.apply(agent("lo", None)), [Change::Changed(0)]);
        assert_eq!(texts(&c), ["A:Hello"]);
    }

    #[test]
    fn a_chunk_resumes_its_message_across_a_tool_call() {
        let mut c = Conversation::default();
        c.apply(agent("I will ", Some("m1")));
        c.apply(Update::ToolCall(tool("t1")));
        assert_eq!(c.apply(agent("read it.", Some("m1"))), [Change::Changed(0)]);
        assert_eq!(texts(&c), ["A:I will read it.", "tool:t1"]);
        // Without an id, a chunk after a tool call starts a new message.
        c.apply(agent("Done", None));
        assert_eq!(texts(&c).len(), 3);
    }

    #[test]
    fn a_chunk_never_resumes_across_a_user_prompt() {
        let mut c = Conversation::default();
        c.apply(agent("first", Some("m1")));
        c.apply(Update::UserPrompt("next".into()));
        c.apply(agent("second", Some("m1")));
        assert_eq!(texts(&c), ["A:first", "U:next", "A:second"]);
    }

    #[test]
    fn thoughts_and_text_are_separate_and_thoughts_time_themselves() {
        let mut c = Conversation::default();
        c.apply_at(
            Update::ThoughtChunk {
                text: "hmm".into(),
                message_id: None,
            },
            1_000,
        );
        c.apply_at(
            Update::ThoughtChunk {
                text: "…".into(),
                message_id: None,
            },
            4_200,
        );
        c.apply(agent("Answer", None));
        assert_eq!(texts(&c), ["T:hmm…", "A:Answer"]);
        assert_eq!(c.entries()[0].thought_secs(), Some(4));
    }

    #[test]
    fn the_prompt_echo_is_dropped() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt("fix the bug".into()));
        let echo = Update::UserChunk {
            text: "fix the bug".into(),
            message_id: None,
        };
        assert!(c.apply(echo).is_empty());
        assert_eq!(texts(&c), ["U:fix the bug"]);
    }

    #[test]
    fn the_plan_is_replaced_and_removed_in_place() {
        let item = |t: &str, s| PlanItem {
            text: t.into(),
            priority: "medium".into(),
            status: s,
        };
        let mut c = Conversation::default();
        c.apply(Update::Plan(vec![item("a", PlanStatus::Pending)]));
        c.apply(agent("working", None));
        let changes = c.apply(Update::Plan(vec![
            item("a", PlanStatus::Done),
            item("b", PlanStatus::InProgress),
        ]));
        assert_eq!(changes, [Change::Changed(0)]);
        assert_eq!(texts(&c), ["plan:2", "A:working"]);
        c.apply(Update::PlanRemoved { id: "plan".into() });
        assert_eq!(texts(&c), ["plan:0", "A:working"]);
    }

    #[test]
    fn a_tool_call_upsert_keeps_its_output() {
        let mut c = Conversation::default();
        c.apply(Update::ToolCall(tool("t1")));
        c.apply(Update::ToolCallUpdate(ToolCallFields {
            id: "t1".into(),
            output: Some(vec!["line 1".into()]),
            ..Default::default()
        }));
        // The agent re-sends the call without content.
        let again = ToolCallFields {
            title: Some("Read a.rs (1 line)".into()),
            ..tool("t1")
        };
        assert_eq!(c.apply(Update::ToolCall(again)), [Change::Changed(0)]);
        let t = c.tool_call("t1").unwrap();
        assert_eq!(t.output, ["line 1"]);
        assert_eq!(t.title, "Read a.rs (1 line)");
    }

    #[test]
    fn running_sub_agents_and_the_calls_they_made_are_listed() {
        let mut c = Conversation::default();
        c.apply(Update::ToolCall(ToolCallFields {
            id: "a".into(),
            title: Some("Map the code".into()),
            status: Some(ToolStatus::Running),
            subagent: Some(Subagent {
                kind: "Explore".into(),
                prompt: "Find the parser".into(),
                ..Subagent::default()
            }),
            ..Default::default()
        }));
        c.apply(Update::ToolCall(ToolCallFields {
            parent: Some("a".into()),
            status: Some(ToolStatus::Running),
            ..tool("r")
        }));
        c.apply(Update::ToolCall(tool("other")));
        // A later update without the input keeps what is known.
        c.apply(Update::ToolCallUpdate(ToolCallFields {
            id: "a".into(),
            subagent: Some(Subagent::default()),
            ..Default::default()
        }));
        let running = c.running_subagents();
        assert_eq!(running.len(), 1);
        let agent = running[0].subagent.as_ref().unwrap();
        assert_eq!(
            (agent.kind.as_str(), agent.prompt.as_str()),
            ("Explore", "Find the parser")
        );
        let calls: Vec<_> = c.calls_of("a").iter().map(|t| t.id.as_str()).collect();
        assert_eq!(calls, ["r"]);
        c.apply(Update::ToolCallUpdate(ToolCallFields {
            id: "a".into(),
            status: Some(ToolStatus::Completed),
            ..Default::default()
        }));
        assert!(c.running_subagents().is_empty());
    }

    fn child(id: &str, state: Option<SubagentState>) -> Update {
        Update::Subagent(Box::new(SubagentPatch {
            id: id.into(),
            task: Some("Find every caller".into()),
            kind: Some("Explore".into()),
            state,
            cancel: Some(true),
            ..SubagentPatch::default()
        }))
    }

    #[test]
    fn a_reported_child_is_one_call_with_its_task_prompt_messages_and_answer() {
        let mut c = Conversation::default();
        assert_eq!(
            c.apply_at(child("s1", Some(SubagentState::Running)), 1_000),
            [Change::Appended(0)]
        );
        c.apply(Update::SubagentPrompt {
            id: "s1".into(),
            text: "List every caller".into(),
        });
        for (text, id) in [("Look", "m1"), ("ing.", "m1"), ("Found 7.", "m2")] {
            c.apply(Update::SubagentChunk {
                id: "s1".into(),
                text: text.into(),
                message_id: Some(id.into()),
            });
        }
        c.apply(Update::ToolCall(ToolCallFields {
            parent: Some("s1".into()),
            ..tool("r")
        }));
        let call = c.tool_call("s1").unwrap();
        let agent = call.subagent.as_ref().unwrap();
        assert_eq!(call.title, "Find every caller");
        assert_eq!(call.status, ToolStatus::Running);
        assert_eq!(
            (agent.kind.as_str(), agent.prompt.as_str(), agent.cancel),
            ("Explore", "List every caller", true)
        );
        let texts: Vec<_> = agent.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["Looking.", "Found 7."]);
        assert_eq!(c.running_subagents().len(), 1);
        assert_eq!(c.calls_of("s1").len(), 1);

        // Ends: the state, the call's status and its end, and the answer.
        c.apply(Update::SubagentReturned {
            id: "s1".into(),
            text: "7 callers".into(),
        });
        let changes = c.apply_at(child("s1", Some(SubagentState::Done)), 5_000);
        assert_eq!(changes, [Change::Changed(0)]);
        let call = c.tool_call("s1").unwrap();
        assert_eq!(c.subagent_state(call), Some(SubagentState::Done));
        assert_eq!(call.status, ToolStatus::Completed);
        assert_eq!(call.ended_at, Some(5_000));
        assert_eq!(call.subagent_returned().as_deref(), Some("7 callers"));
        assert!(c.running_subagents().is_empty());

        // A message sent to it later runs it again.
        c.apply(child("s1", Some(SubagentState::Running)));
        let call = c.tool_call("s1").unwrap();
        assert_eq!(call.status, ToolStatus::Running);
        assert_eq!(call.ended_at, None);
    }

    #[test]
    fn a_child_ends_stopped_or_failed_with_its_error() {
        let mut c = Conversation::default();
        c.apply(child("s1", None));
        c.apply(child("s2", None));
        c.apply(child("s1", Some(SubagentState::Stopped)));
        c.apply(Update::Subagent(Box::new(SubagentPatch {
            id: "s2".into(),
            state: Some(SubagentState::Failed),
            error: Some("Rate limited".into()),
            ..SubagentPatch::default()
        })));
        let s1 = c.tool_call("s1").unwrap();
        let s2 = c.tool_call("s2").unwrap();
        assert_eq!(s1.status, ToolStatus::Cancelled);
        assert_eq!(c.subagent_state(s1), Some(SubagentState::Stopped));
        assert_eq!(c.subagent_state(s2), Some(SubagentState::Failed));
        assert_eq!(
            s2.subagent.as_ref().unwrap().error.as_deref(),
            Some("Rate limited")
        );
        // A report with no state keeps the one known.
        c.apply(Update::Subagent(Box::new(SubagentPatch {
            id: "s1".into(),
            cancel: Some(false),
            ..SubagentPatch::default()
        })));
        let s1 = c.tool_call("s1").unwrap();
        assert_eq!(c.subagent_state(s1), Some(SubagentState::Stopped));
        assert!(!s1.subagent.as_ref().unwrap().cancel);
    }

    #[test]
    fn a_finished_call_ends_a_child_reported_running() {
        let mut c = Conversation::default();
        c.apply(child("s1", Some(SubagentState::Running)));
        c.apply(child("s2", Some(SubagentState::Running)));
        for (id, status) in [("s1", ToolStatus::Completed), ("s2", ToolStatus::Failed)] {
            c.apply(Update::ToolCallUpdate(ToolCallFields {
                id: id.into(),
                status: Some(status),
                ..Default::default()
            }));
        }
        let state = |c: &Conversation, id| c.subagent_state(c.tool_call(id).unwrap());
        assert_eq!(state(&c, "s1"), Some(SubagentState::Done));
        assert_eq!(state(&c, "s2"), Some(SubagentState::Failed));
        assert!(c.running_subagents().is_empty());
    }

    #[test]
    fn a_pending_request_of_a_sub_agents_call_makes_it_wait() {
        let mut c = Conversation::default();
        c.apply(child("s1", Some(SubagentState::Running)));
        c.apply(Update::ToolCall(ToolCallFields {
            parent: Some("s1".into()),
            ..tool("run")
        }));
        c.apply(Update::Permission(request(1, "run")));
        let call = c.tool_call("s1").unwrap();
        assert_eq!(c.subagent_state(call), Some(SubagentState::Waiting));
        assert_eq!(c.subagent_request("s1").map(|p| p.id), Some(RequestId(1)));
        assert_eq!(c.running_subagents().len(), 1);
        c.apply(Update::PermissionState {
            id: RequestId(1),
            state: PermissionState::Cancelled,
        });
        let call = c.tool_call("s1").unwrap();
        assert_eq!(c.subagent_state(call), Some(SubagentState::Running));
    }

    #[test]
    fn an_agent_calls_state_follows_its_status() {
        let mut c = Conversation::default();
        c.apply(Update::ToolCall(ToolCallFields {
            id: "a".into(),
            status: Some(ToolStatus::Running),
            subagent: Some(Subagent::default()),
            ..Default::default()
        }));
        let state = |c: &Conversation| c.subagent_state(c.tool_call("a").unwrap());
        assert_eq!(state(&c), Some(SubagentState::Running));
        c.apply(Update::ToolCallUpdate(ToolCallFields {
            id: "a".into(),
            status: Some(ToolStatus::Completed),
            output: Some(vec!["Found it".into()]),
            ..Default::default()
        }));
        assert_eq!(state(&c), Some(SubagentState::Done));
        assert_eq!(
            c.tool_call("a").unwrap().subagent_returned().as_deref(),
            Some("Found it")
        );
    }

    #[test]
    fn a_saved_copy_does_not_know_whether_a_sub_agent_still_runs() {
        let mut c = Conversation::default();
        c.apply(child("live", Some(SubagentState::Running)));
        c.apply(child("done", Some(SubagentState::Done)));
        c.cancel_pending();
        let state = |id: &str| c.subagent_state(c.tool_call(id).unwrap());
        assert_eq!(state("live"), Some(SubagentState::Unknown));
        assert_eq!(state("done"), Some(SubagentState::Done));
        assert!(c.running_subagents().is_empty());
    }

    #[test]
    fn an_update_patches_and_creates_a_placeholder_for_an_unknown_id() {
        let mut c = Conversation::default();
        let changes = c.apply(Update::ToolCallUpdate(ToolCallFields {
            id: "late".into(),
            status: Some(ToolStatus::Completed),
            ..Default::default()
        }));
        assert_eq!(changes, [Change::Appended(0)]);
        let t = c.tool_call("late").unwrap();
        assert_eq!(t.status, ToolStatus::Completed);
        assert_eq!(t.kind, ToolKind::Other);
        assert!(t.ended_at.is_some());
    }

    #[test]
    fn edit_diffs_give_line_counts_and_new_files_read_create() {
        let mut c = Conversation::default();
        c.apply(Update::ToolCall(ToolCallFields {
            id: "e".into(),
            kind: Some(ToolKind::Edit),
            diffs: Some(vec![ProposedDiff {
                path: "/w/a".into(),
                old_text: Some("a\nb\n".into()),
                new_text: "a\nB\nc\n".into(),
            }]),
            ..Default::default()
        }));
        let t = c.tool_call("e").unwrap();
        assert_eq!((t.kind, t.added, t.removed), (ToolKind::Edit, 2, 1));
        c.apply(Update::ToolCall(ToolCallFields {
            id: "n".into(),
            kind: Some(ToolKind::Edit),
            diffs: Some(vec![ProposedDiff {
                path: "/w/new".into(),
                old_text: None,
                new_text: "x\n".into(),
            }]),
            ..Default::default()
        }));
        assert_eq!(c.tool_call("n").unwrap().kind, ToolKind::Create);
    }

    fn request(id: u64, tool_call: &str) -> PermissionRequest {
        PermissionRequest {
            id: RequestId(id),
            tool_call: tool_call.into(),
            title: "Run cargo test".into(),
            kind: PermissionKind::Command,
            command: Some("cargo test".into()),
            diffs: vec![],
            options: vec![PermissionOption {
                id: "allow".into(),
                kind: PermissionOptionKind::AllowOnce,
                label: "Allow".into(),
            }],
            state: PermissionState::Pending,
            reason: None,
        }
    }

    #[test]
    fn a_new_request_on_the_same_tool_call_cancels_the_pending_one() {
        let mut c = Conversation::default();
        c.apply(Update::Permission(request(1, "t1")));
        assert_eq!(c.pending_permissions(), 1);
        let changes = c.apply(Update::Permission(request(2, "t1")));
        assert_eq!(changes, [Change::Changed(0), Change::Appended(1)]);
        assert_eq!(
            c.permission(RequestId(1)).unwrap().state,
            PermissionState::Cancelled
        );
        assert_eq!(c.pending_permissions(), 1);
        assert_eq!(c.oldest_pending().unwrap().id, RequestId(2));
    }

    fn plan_request(id: u64, text: &str) -> Update {
        Update::PlanRequest {
            request: PermissionRequest {
                kind: PermissionKind::Plan,
                command: None,
                ..request(id, &format!("t{id}"))
            },
            text: text.into(),
        }
    }

    fn plan_text(id: &str, text: &str) -> Update {
        Update::PlanText {
            id: id.into(),
            text: text.into(),
        }
    }

    fn plans(c: &Conversation) -> Vec<(PlanState, String)> {
        c.entries()
            .iter()
            .filter_map(|e| match e {
                Entry::PlanReview(p) => Some((p.state(), p.text.clone())),
                _ => None,
            })
            .collect()
    }

    /// `069` US6.2, US6.3: one plan, whichever comes first, also when the
    /// agent sends the approved text again.
    #[test]
    fn a_plan_sent_as_text_and_asked_about_is_one_entry() {
        let mut c = Conversation::default();
        c.apply(plan_text("p1", "one"));
        assert_eq!(plans(&c), [(PlanState::Shown, "one".into())]);
        assert_eq!(c.pending_permissions(), 0);
        assert_eq!(c.apply(plan_text("p1", "one, two\n")), [Change::Changed(0)]);
        assert_eq!(c.apply(plan_request(1, "one, two")), [Change::Changed(0)]);
        assert_eq!(plans(&c), [(PlanState::Waiting, "one, two\n".into())]);
        assert_eq!(crate::plan::plan_calls(c.entries()), ["t1"]);
        assert_eq!(c.oldest_pending().unwrap().id, RequestId(1));
        c.apply(Update::PermissionState {
            id: RequestId(1),
            state: PermissionState::Decided {
                option: "allow".into(),
                kind: PermissionOptionKind::AllowOnce,
            },
        });
        c.apply(plan_text("plan-mode", "one, two"));
        assert_eq!(plans(&c), [(PlanState::Approved, "one, two\n".into())]);
        // The same words again are another plan once the agent asks anew.
        c.apply(plan_request(2, "one, two"));
        assert_eq!(c.entries().len(), 2);
        assert_eq!(c.waiting_plan().unwrap().0, 1);
        // An asked plan is never rewritten.
        c.apply(plan_text("plan-mode", "three"));
        assert_eq!(c.entries().len(), 3);
    }

    #[test]
    fn a_new_plan_request_ends_the_waiting_one_unanswered() {
        let mut c = Conversation::default();
        c.apply_at(plan_request(1, "a"), 5);
        c.apply_at(plan_request(2, "b"), 5);
        assert_eq!(
            plans(&c),
            [
                (PlanState::NotAnswered, "a".into()),
                (PlanState::Waiting, "b".into())
            ]
        );
        assert_eq!(c.pending_permissions(), 1);
        assert_eq!(c.newest_plan().unwrap().1.at, 6, "a plan is named by it");
        c.apply_at(Update::PermissionDismissed { id: RequestId(2) }, 9);
        let (_, plan) = c.newest_plan().unwrap();
        assert_eq!(
            (plan.state(), plan.answered_at),
            (PlanState::ChangesAsked, Some(9))
        );
        assert!(
            c.cancel_pending().is_empty(),
            "an answered plan never changes"
        );
    }

    /// `069` FR-013.
    #[test]
    fn the_to_do_list_and_the_plan_are_apart() {
        let mut c = Conversation::default();
        c.apply(Update::Plan(vec![PlanItem {
            text: "do it".into(),
            priority: "medium".into(),
            status: PlanStatus::Pending,
        }]));
        c.apply(plan_text("text", "a plan"));
        assert!(
            c.apply(Update::PlanRemoved { id: "text".into() })
                .is_empty()
        );
        assert_eq!(plans(&c).len(), 1);
        c.apply(Update::PlanRemoved { id: "plan".into() });
        assert_eq!(c.entries()[0], Entry::Plan { items: vec![] });
        assert_eq!(plans(&c).len(), 1);
    }

    #[test]
    fn a_decided_request_is_not_decided_again() {
        let mut c = Conversation::default();
        c.apply(Update::Permission(request(1, "t1")));
        let decided = PermissionState::Decided {
            option: "allow".into(),
            kind: PermissionOptionKind::AllowOnce,
        };
        assert_eq!(
            c.apply(Update::PermissionState {
                id: RequestId(1),
                state: decided.clone()
            })
            .len(),
            1
        );
        assert!(
            c.apply(Update::PermissionState {
                id: RequestId(1),
                state: PermissionState::Cancelled
            })
            .is_empty()
        );
        assert_eq!(c.permission(RequestId(1)).unwrap().state, decided);
    }

    #[test]
    fn mirroring_follows_the_original() {
        let mut original = Conversation::default();
        let mut mirror = Conversation::default();
        for u in [
            agent("a", None),
            agent("b", None),
            Update::UserPrompt("x".into()),
        ] {
            for change in original.apply(u) {
                mirror.mirror(change, original.entries()[change.index()].clone());
            }
        }
        assert_eq!(original, mirror);
    }

    /// Two turns with rewind cursors before each message (`064`).
    fn two_turns() -> Conversation {
        let mut c = Conversation::default();
        for (text, mid, reply) in [("one", "m1", "a1"), ("two", "m2", "a2")] {
            c.apply(Update::UserPrompt(text.into()));
            c.apply(echo(text, mid));
            c.apply(Update::Cursor {
                id: format!("before:{mid}"),
                anchor: Some(CursorAnchor::BeforeUser(mid.into())),
                fork: Some(true),
                rewind: Some(true),
            });
            c.apply(Update::AgentChunk {
                text: "ok".into(),
                message_id: Some(reply.into()),
            });
            c.apply(Update::TurnEnd {
                model: None,
                cost: None,
            });
        }
        c
    }

    fn rewind_cursor(c: &Conversation, ix: usize) -> Option<String> {
        match &c.entries()[ix] {
            Entry::User { rewind_cursor, .. } => rewind_cursor.clone(),
            _ => None,
        }
    }

    #[test]
    fn a_cursor_carries_rewind_apart_from_fork() {
        let mut c = two_turns();
        assert_eq!(rewind_cursor(&c, 0).as_deref(), Some("before:m1"));
        c.apply(Update::Cursor {
            id: "before:m1".into(),
            anchor: None,
            fork: None,
            rewind: Some(false),
        });
        assert_eq!(rewind_cursor(&c, 0), None);
        assert_eq!(user(&c, 0).2, Some("before:m1"));
    }

    #[test]
    fn a_checkpoint_lands_on_the_newest_message_and_is_saved() {
        let mut c = two_turns();
        let at = CheckpointRef {
            id: "c0ffee".into(),
            at: 7,
        };
        c.apply(Update::Checkpoint(at.clone()));
        let json = serde_json::to_string(&c).unwrap();
        let back: Conversation = serde_json::from_str(&json).unwrap();
        let checkpoints: Vec<Option<CheckpointRef>> = back
            .entries()
            .iter()
            .filter_map(|e| match e {
                Entry::User { checkpoint, .. } => Some(checkpoint.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(checkpoints, [None, Some(at)]);
    }

    #[test]
    fn a_cut_folds_the_rest_into_one_restore_and_uncut_puts_it_back() {
        let mut c = two_turns();
        let before = c.entries().to_vec();
        let second = c.rewind_point("before:m2").unwrap();
        assert!(matches!(c.entries()[second], Entry::User { .. }));
        let mut mirror = c.clone();
        let changes = c.cut(second, Some("before:m2"), Restore::default());
        for change in &changes {
            let entry = c
                .entries()
                .get(change.index())
                .cloned()
                .unwrap_or(Entry::TurnSummary { turn: 0 });
            mirror.mirror(*change, entry);
        }
        assert_eq!(mirror.entries(), c.entries());
        assert_eq!(c.entries().len(), second + 1);
        let Entry::Restore(restore) = &c.entries()[second] else {
            panic!("a restore in place of the message");
        };
        assert!(restore.undo);
        assert_eq!(restore.messages(), 2);
        // The cursor the rewind named is gone; the one before m1 stays.
        assert_eq!(rewind_cursor(&c, 0).as_deref(), Some("before:m1"));

        let (_, changes) = c.uncut(second).unwrap();
        assert_eq!(changes[0], Change::Truncated(second));
        let restored: Vec<Entry> = c
            .entries()
            .iter()
            .cloned()
            .map(|mut e| {
                if let Entry::User {
                    rewind_cursor,
                    fork_cursor,
                    ..
                } = &mut e
                {
                    *rewind_cursor = None;
                    *fork_cursor = None;
                }
                e
            })
            .collect();
        let expected: Vec<Entry> = before
            .into_iter()
            .map(|mut e| {
                if let Entry::User {
                    rewind_cursor,
                    fork_cursor,
                    ..
                } = &mut e
                {
                    *rewind_cursor = None;
                    *fork_cursor = None;
                }
                e
            })
            .collect();
        assert_eq!(restored, expected);
    }

    #[test]
    fn the_next_message_ends_undo_and_a_spent_restore_cannot_be_undone() {
        let mut c = two_turns();
        c.mark_restored(Restore::default());
        let ix = c.entries().len() - 1;
        c.apply(Update::UserPrompt("three".into()));
        let Entry::Restore(restore) = &c.entries()[ix] else {
            panic!("the divider stays");
        };
        assert!(!restore.undo);
        assert!(c.uncut(ix).is_none());
    }
}
