//! A session's transcript and the pure reducer that merges the agent's
//! updates into it (research R8).
//!
//! Each merge rule follows Zed's or Athas's: chunks join their message by id,
//! tool calls are upserts, the plan is replaced in place, and the agent's echo
//! of the user's prompt is dropped.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{RequestId, now_millis};

/// One entry of the transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Entry {
    /// The prompt as sent.
    User {
        text: String,
    },
    /// Markdown, grown by chunks.
    Agent {
        text: String,
        message_id: Option<String>,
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
    Notice(Notice),
    /// The end of a turn that changed files; the UI draws Review, Keep all
    /// and Reject all from the session's review store.
    TurnSummary {
        turn: u32,
    },
    /// The end of a turn, however it ended: the UI shows when.
    TurnEnd {
        /// Unix milliseconds.
        at: u64,
    },
}

impl Entry {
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
    pub command: Option<String>,
    /// Text contents, one string per block.
    pub output: Vec<String>,
    pub diffs: Vec<ProposedDiff>,
    pub added: usize,
    pub removed: usize,
    /// Unix milliseconds.
    pub started_at: u64,
    pub ended_at: Option<u64>,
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
    pub command: Option<String>,
    pub output: Option<Vec<String>>,
    pub diffs: Option<Vec<ProposedDiff>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionKind {
    Read,
    Edit,
    Command,
    /// Fetching from the network.
    Fetch,
    Other,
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
    },
    CannotResume,
    ContextLost,
    /// A divider: the agent starts a new conversation from here.
    NewConversation,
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
    /// The prompt Coris sent.
    UserPrompt(String),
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
    PlanRemoved,
    Permission(PermissionRequest),
    PermissionState {
        id: RequestId,
        state: PermissionState,
    },
    Notice(Notice),
    TurnSummary {
        turn: u32,
    },
    /// The turn ended; stamped with the time it is applied.
    TurnEnd,
}

/// What [`Conversation::apply`] changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    Appended(usize),
    Changed(usize),
}

impl Change {
    pub fn index(self) -> usize {
        match self {
            Change::Appended(i) | Change::Changed(i) => i,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    entries: Vec<Entry>,
}

impl Conversation {
    pub fn from_entries(entries: Vec<Entry>) -> Self {
        Conversation { entries }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn pending_permissions(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| matches!(e, Entry::Permission(p) if p.state == PermissionState::Pending))
            .count()
    }

    /// Applies a change made elsewhere (the driver's copy), so a mirror stays
    /// in step: an append pushes, a change replaces.
    pub fn mirror(&mut self, change: Change, entry: Entry) {
        match change {
            Change::Appended(i) if i >= self.entries.len() => self.entries.push(entry),
            Change::Appended(i) | Change::Changed(i) => {
                if let Some(slot) = self.entries.get_mut(i) {
                    *slot = entry;
                }
            }
        }
    }

    pub fn apply(&mut self, update: Update) -> Vec<Change> {
        self.apply_at(update, now_millis())
    }

    /// [`apply`](Self::apply) with the time given, for tests.
    pub fn apply_at(&mut self, update: Update, now: u64) -> Vec<Change> {
        match update {
            Update::UserPrompt(text) => self.push(Entry::User { text }),
            Update::UserChunk { text, .. } => {
                // The agent's echo of the prompt just sent is dropped (Zed).
                let echo = self.entries.iter().rev().find_map(|e| match e {
                    Entry::User { text } => Some(text),
                    _ => None,
                });
                if echo.is_some_and(|prompt| prompt.contains(text.trim())) {
                    Vec::new()
                } else {
                    self.push(Entry::User { text })
                }
            }
            Update::AgentChunk { text, message_id } => self.chunk(false, text, message_id, now),
            Update::ThoughtChunk { text, message_id } => self.chunk(true, text, message_id, now),
            Update::ToolCall(fields) => self.tool(fields, true, now),
            Update::ToolCallUpdate(fields) => self.tool(fields, false, now),
            Update::Plan(items) => self.plan(items),
            Update::PlanRemoved => self.plan(Vec::new()),
            Update::Permission(request) => {
                let mut changes = Vec::new();
                // A new request on the same tool call replaces the pending one.
                for (i, e) in self.entries.iter_mut().enumerate() {
                    if let Entry::Permission(p) = e
                        && p.tool_call == request.tool_call
                        && p.state == PermissionState::Pending
                    {
                        p.state = PermissionState::Cancelled;
                        changes.push(Change::Changed(i));
                    }
                }
                changes.extend(self.push(Entry::Permission(request)));
                changes
            }
            Update::PermissionState { id, state } => {
                let found = self
                    .entries
                    .iter_mut()
                    .enumerate()
                    .find_map(|(i, e)| match e {
                        Entry::Permission(p) if p.id == id => Some((i, p)),
                        _ => None,
                    });
                match found {
                    Some((i, p)) if p.state == PermissionState::Pending => {
                        p.state = state;
                        vec![Change::Changed(i)]
                    }
                    _ => Vec::new(),
                }
            }
            Update::Notice(notice) => self.push(Entry::Notice(notice)),
            Update::TurnSummary { turn } => self.push(Entry::TurnSummary { turn }),
            Update::TurnEnd => self.push(Entry::TurnEnd { at: now }),
        }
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
            }),
        }
    }

    /// `tool_call` is an upsert that keeps the output gathered so far;
    /// `tool_call_update` patches and creates a placeholder for an unknown id
    /// (Zed 6524, Athas 892-934).
    fn tool(&mut self, fields: ToolCallFields, upsert: bool, now: u64) -> Vec<Change> {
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
                    command: None,
                    output: Vec::new(),
                    diffs: Vec::new(),
                    added: 0,
                    removed: 0,
                    started_at: now,
                    ended_at: None,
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
            call.status = status;
        }
        if let Some(locations) = fields.locations {
            call.locations = locations;
        }
        if fields.command.is_some() {
            call.command = fields.command;
        }
        if let Some(output) = fields.output
            && !(upsert && output.is_empty())
        {
            call.output = output;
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
        vec![change]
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

    /// The permission request with this id.
    pub fn permission(&self, id: RequestId) -> Option<&PermissionRequest> {
        self.entries.iter().find_map(|e| match e {
            Entry::Permission(p) if p.id == id => Some(p),
            _ => None,
        })
    }

    /// The oldest pending permission request (US3.8).
    pub fn oldest_pending(&self) -> Option<&PermissionRequest> {
        self.entries.iter().find_map(|e| match e {
            Entry::Permission(p) if p.state == PermissionState::Pending => Some(p),
            _ => None,
        })
    }

    /// Saved copies keep no pending request: each becomes Cancelled (R7).
    pub fn cancel_pending(&mut self) -> Vec<Change> {
        let mut changes = Vec::new();
        for (i, e) in self.entries.iter_mut().enumerate() {
            match e {
                Entry::Permission(p) if p.state == PermissionState::Pending => {
                    p.state = PermissionState::Cancelled;
                    changes.push(Change::Changed(i));
                }
                Entry::Tool(t) if !t.status.is_finished() => {
                    t.status = ToolStatus::Cancelled;
                    changes.push(Change::Changed(i));
                }
                _ => {}
            }
        }
        changes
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
            command: None,
            output: Vec::new(),
            diffs: Vec::new(),
            added,
            removed: 0,
            started_at: 0,
            ended_at: None,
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

    fn texts(c: &Conversation) -> Vec<String> {
        c.entries()
            .iter()
            .map(|e| match e {
                Entry::User { text } => format!("U:{text}"),
                Entry::Agent { text, .. } => format!("A:{text}"),
                Entry::Thought { text, .. } => format!("T:{text}"),
                Entry::Tool(t) => format!("tool:{}", t.id),
                Entry::Plan { items } => format!("plan:{}", items.len()),
                _ => "other".into(),
            })
            .collect()
    }

    #[test]
    fn a_turn_end_is_stamped_with_the_time_it_is_applied() {
        let mut c = Conversation::default();
        assert_eq!(
            c.apply_at(Update::TurnEnd, 1_700_000_000_000),
            [Change::Appended(0)]
        );
        assert_eq!(
            c.entries(),
            [Entry::TurnEnd {
                at: 1_700_000_000_000
            }]
        );
    }

    fn tool(id: &str) -> ToolCallFields {
        ToolCallFields {
            id: id.into(),
            kind: Some(ToolKind::Read),
            title: Some("Read a.rs".into()),
            status: Some(ToolStatus::Running),
            locations: Some(vec!["/w/a.rs".into()]),
            command: None,
            output: Some(vec![]),
            diffs: Some(vec![]),
        }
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
        c.apply(Update::PlanRemoved);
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
}
