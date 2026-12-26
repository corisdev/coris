//! Coding agents: which ones exist, and sessions with them.
//!
//! Each agent can be driven two ways:
//!
//! - over the Agent Client Protocol (ACP), by spawning its adapter as a
//!   subprocess speaking JSON-RPC on stdio, which backs the native chat panel;
//! - by running its CLI in an embedded terminal.
//!
//! Coris never stores API keys; authentication belongs to the agent's own CLI.
//!
//! One process serves every chat session of an agent ([`AgentProcess`]). ACP
//! types stay inside the private `acp` module (Principle V): everything this
//! crate exports is Coris's own.

mod acp;
pub mod adapters;
pub mod attempts;
pub mod between;
pub mod comments;
pub mod compose;
mod conversation;
pub mod drafts;
mod driver;
pub mod findings;
pub mod folders;
pub mod follow;
pub mod lists;
pub mod mcp;
pub mod permissions;
pub mod pictures;
pub mod plan;
mod process;
pub mod pull_request;
pub mod question;
pub mod queue;
mod registry;
mod review;
mod saved;
pub mod split;
pub mod suggestion;
pub mod tasks;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod tests_line;
pub mod transcript;
mod worktree;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub use comments::{Comment, CommentSide, CommentState, Comments};
pub use compose::{
    Attachment, AttachmentSource, AttachmentState, ComposeError, Draft, DraftToken, EditorCopy,
    Mention, MentionInput, MentionKind, MentionSources, MentionTarget, OutgoingMessage, OwnControl,
    PromptCaps, PromptPart, Quote, ResolvedContext, SessionContext, TERMINAL_LINES, TokenKind,
    Trigger, TriggerKind, attachment_state, changes_base, check_file, check_image, compose_prompt,
    filter_skills, freeze, mention_kinds, own_control, quote_insertion, read_attachment,
    resolve_mention, trigger_at,
};
pub use conversation::{
    Change, CheckpointRef, CompactionStatus, Conversation, CursorAnchor, EntityRef, Entry,
    LoginMethod, Notice, PermissionKind, PermissionOption, PermissionOptionKind, PermissionRequest,
    PermissionState, PlanItem, PlanStatus, ProposedDiff, Restore, SendState, Subagent,
    SubagentMessage, SubagentPatch, SubagentState, ToolCall, ToolCallFields, ToolGroup, ToolKind,
    ToolStatus, TurnRecord, Update,
};
pub use driver::{AgentEvent, AgentProcess, HiddenError, ProcessEvent, SessionEvent};
pub use findings::{CodeReview, Finding, FindingRef, Findings};
pub use folders::FolderChange;
pub use follow::{FOLLOW_STEP, Follow, FollowTarget};
pub use pictures::ToolPicture;
pub use plan::{PlanComments, PlanReview, PlanState};
pub use process::{Spawn, TrafficLog, redact};
pub use question::{
    Answer, FieldKind, FieldValue, FoldedLine, FormDraft, FormField, FormReply, Question,
    QuestionBody, QuestionDraft, QuestionOption, QuestionRequest, QuestionSource, QuestionState,
    Reply as QuestionReply, check_form,
};
pub use queue::{Busy, MessageQueue, QueueKind, QueuedMessage, TurnOutcome};
pub use registry::{
    AgentEntry, AgentSource, CLAUDE_EXECUTABLE, CommandLookup, Installed, Registry, RegistryError,
    ResolvedCommand, Via, use_installed_claude,
};
pub use review::{
    ChangeRef, ChangeSource, FileEdit, FileReview, HunkState, NoLongerApplies, PendingHunk,
    ReviewChange, ReviewStore,
};
pub use saved::{Collected, SaveState, SavedRows, SavedSession, SessionSave};
pub use suggestion::{Moment, NextMessage, one_line};
pub use tasks::{
    BackgroundTask, End, EndingTasks, OutputPlace, StoppedBy, TaskChange, TaskId, TaskKind,
    TaskList, TaskOutput, TaskState, ending,
};
pub use tests_line::{TestsLine, TestsState, TestsStopped, Tone};
pub use transcript::{
    CacheClock, Category, Collapsed, ContextReport, McpToolUsage, ReopenNotice, before_clear_copy,
    cache_clock, collapse, context_fill, context_report, entry_markdown, first_lines, fork_summary,
    reopen_notice, self_started_text, session_cache_clock, session_context, to_markdown,
};
pub use worktree::{expand_home, suggest_branch, without_accents, worktree_dir};

/// A command line: program plus arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// CLI only: the arguments that open one of the agent's own sessions,
    /// after `args`, with [`SESSION_PLACEHOLDER`] standing for its id
    /// (`012` R1). Valid only when exactly one item holds the placeholder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<Vec<String>>,
}

/// Stands for the agent's session id in [`Command::resume`].
pub const SESSION_PLACEHOLDER: &str = "{session}";

impl Command {
    pub fn new(program: &str, args: &[&str]) -> Self {
        Self {
            program: program.to_owned(),
            args: args.iter().map(|&a| a.to_owned()).collect(),
            resume: None,
        }
    }

    fn with_resume(mut self, resume: &[&str]) -> Self {
        self.resume = Some(resume.iter().map(|&a| a.to_owned()).collect());
        self
    }
}

/// How Coris installs a built-in adapter, on the user's click (research R12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallRecipe {
    pub npm_package: String,
    /// Pinned: the adapter Coris was tested with. It is what a first
    /// install gets, the oldest that is used, and the way back from a
    /// newer one (`061`).
    pub version: String,
    /// The package's executable under `node_modules/.bin`.
    pub bin: String,
}

impl InstallRecipe {
    pub fn pin(&self) -> adapters::Version {
        self.version
            .parse()
            .expect("a built-in pins a semantic version")
    }
}

/// How to launch one agent. Users add their own in settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDefinition {
    /// Stable identifier used in settings and session records.
    pub id: String,
    pub name: String,
    /// Starts the agent's ACP adapter on stdio. `None` means terminal only.
    #[serde(default)]
    pub acp: Option<Command>,
    /// Starts the agent's interactive CLI in a terminal.
    #[serde(default)]
    pub cli: Option<Command>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Built-ins only: the pinned npm package behind `acp`.
    #[serde(default)]
    pub install: Option<InstallRecipe>,
}

/// The adapter versions the built-ins pin, checked against npm on 2026-12-12.
/// Updating them is a code change, reviewed like any dependency bump; the
/// user can install a newer release on their own (`061`).
pub const CLAUDE_AGENT_ACP_VERSION: &str = "0.117.1";
/// See [`CLAUDE_AGENT_ACP_VERSION`].
pub const CODEX_ACP_VERSION: &str = "2.14.1";

/// Agents available without any configuration.
pub fn builtin_agents() -> Vec<AgentDefinition> {
    let builtin = |id: &str, name: &str, package: &str, version: &str, bin: &str, cli: Command| {
        AgentDefinition {
            id: id.into(),
            name: name.into(),
            acp: Some(Command::new(bin, &[])),
            cli: Some(cli),
            env: BTreeMap::new(),
            install: Some(InstallRecipe {
                npm_package: package.into(),
                version: version.into(),
                bin: bin.into(),
            }),
        }
    };
    vec![
        builtin(
            "claude-code",
            "Claude Code",
            "@agentclientprotocol/claude-agent-acp",
            CLAUDE_AGENT_ACP_VERSION,
            "claude-agent-acp",
            Command::new("claude", &[]).with_resume(&["--resume", SESSION_PLACEHOLDER]),
        ),
        builtin(
            "codex",
            "Codex",
            "@agentclientprotocol/codex-acp",
            CODEX_ACP_VERSION,
            "codex-acp",
            Command::new("codex", &[]).with_resume(&["resume", SESSION_PLACEHOLDER]),
        ),
    ]
}

impl AgentDefinition {
    /// The CLI command that opens the agent's session `agent_session_id`
    /// (`012` R1): `program`, `args`, then `resume` with the id in place of
    /// [`SESSION_PLACEHOLDER`]. None without a CLI, without a valid
    /// `resume`, or for an empty id.
    pub fn resume_command(&self, agent_session_id: &str) -> Option<Command> {
        let cli = self.cli.as_ref()?;
        let resume = cli.resume.as_ref()?;
        let holders = resume
            .iter()
            .filter(|a| a.contains(SESSION_PLACEHOLDER))
            .count();
        if holders != 1 || agent_session_id.is_empty() {
            return None;
        }
        let mut args = cli.args.clone();
        args.extend(
            resume
                .iter()
                .map(|a| a.replace(SESSION_PLACEHOLDER, agent_session_id)),
        );
        Some(Command {
            program: cli.program.clone(),
            args,
            resume: None,
        })
    }
}

/// What the Terminal tab of a session starts (`012` US1, data-model.md
/// "CLI launch"). Decided here so views only render it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliLaunch {
    /// A terminal session: its CLI is the session itself (`027` US6).
    Unchanged,
    /// The session's directory no longer exists.
    Gone,
    /// A turn is running; the CLI starts when it ends.
    Wait,
    /// The CLI on the chat's own conversation; the chat is handed off.
    Resume(Command),
    /// The CLI on a new conversation: the agent has none saved yet.
    Fresh(Command),
    /// No CLI, or one that cannot open a session: a plain shell.
    Shell,
}

impl CliLaunch {
    /// The text on the right of the terminal bar.
    pub fn bar_text(&self, agent_name: &str) -> Option<String> {
        match self {
            CliLaunch::Unchanged => None,
            CliLaunch::Gone => Some("The session's folder is gone".into()),
            CliLaunch::Wait => Some("Waiting for the chat's turn to end".into()),
            CliLaunch::Resume(_) => Some("Same session as Chat, shown as the raw CLI".into()),
            CliLaunch::Fresh(_) => Some("New conversation, not the chat's".into()),
            CliLaunch::Shell => Some(format!("{agent_name}'s CLI cannot open this session")),
        }
    }
}

/// Decides what the Terminal tab of `info` starts with `def`'s CLI.
pub fn cli_launch(info: &SessionInfo, def: &AgentDefinition, dir_exists: bool) -> CliLaunch {
    if info.run_mode == RunMode::Terminal {
        return CliLaunch::Unchanged;
    }
    if !dir_exists {
        return CliLaunch::Gone;
    }
    let Some(cli) = def.cli.as_ref() else {
        return CliLaunch::Shell;
    };
    if def.resume_command("id").is_none() {
        return CliLaunch::Shell;
    }
    match info.agent_session_id.as_deref().filter(|id| !id.is_empty()) {
        None => CliLaunch::Fresh(Command {
            program: cli.program.clone(),
            args: cli.args.clone(),
            resume: None,
        }),
        Some(_) if info.state.is_live_turn() => CliLaunch::Wait,
        Some(id) => def
            .resume_command(id)
            .map_or(CliLaunch::Shell, CliLaunch::Resume),
    }
}

/// How long a built-in agent keeps its prompt cache after a request, in
/// minutes, for the cache clock (`027` FR-031). Keyed by the agent's id, so
/// it holds when the user's settings replace the built-in's commands;
/// agents the user adds have none. Claude Code: 60 on a subscription login;
/// it can be shorter, hence the clock's "about".
pub fn cache_window_minutes(id: &str) -> Option<u64> {
    match id {
        "claude-code" => Some(60),
        _ => None,
    }
}

/// The install guide of a built-in agent, in Markdown (`009` R7): how to
/// install its CLI and sign in through it. Agents the user adds have none.
pub fn install_guide(id: &str) -> Option<&'static str> {
    match id {
        "claude-code" => Some(include_str!("../guides/claude-code.md")),
        "codex" => Some(include_str!("../guides/codex.md")),
        _ => None,
    }
}

/// Coris's own id for a session, stable across restarts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SessionId(pub String);

impl SessionId {
    /// `s-<unix millis>-<counter>`: unique within the process and, through
    /// the clock, across restarts.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        SessionId(format!("s-{}-{n}", now_millis()))
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Coris's id for a request an agent made (a permission, a read, a write).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RequestId(pub u64);

/// Where a session's agent works.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionWorkdir {
    /// Directly in the project folder.
    Project(PathBuf),
    /// In a dedicated `git worktree`, so parallel agents do not collide.
    Worktree {
        project: PathBuf,
        worktree: PathBuf,
        branch: String,
        base: String,
    },
}

impl SessionWorkdir {
    /// The directory the agent works in.
    pub fn dir(&self) -> &Path {
        match self {
            SessionWorkdir::Project(path) => path,
            SessionWorkdir::Worktree { worktree, .. } => worktree,
        }
    }

    pub fn branch(&self) -> Option<&str> {
        match self {
            SessionWorkdir::Project(_) => None,
            SessionWorkdir::Worktree { branch, .. } => Some(branch),
        }
    }
}

/// How a session's agent runs (US6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunMode {
    Chat,
    Terminal,
}

/// A session's lifecycle (FR-005; data-model.md state transitions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionState {
    Starting,
    Idle,
    Running,
    NeedsApproval,
    Done,
    Failed { reason: String },
}

impl SessionState {
    /// A turn is in progress.
    pub fn is_live_turn(&self) -> bool {
        matches!(self, SessionState::Running | SessionState::NeedsApproval)
    }

    pub fn is_ended(&self) -> bool {
        matches!(self, SessionState::Done | SessionState::Failed { .. })
    }
}

/// What a system notification says happened to a session (`014` R9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Approval,
    Finished,
    Failed,
}

/// What moving from `prev` to `next` is worth a system notification for:
/// a request for permission, a turn that ends (back to Idle, or Done) or a
/// failure. Whether it is shown is the user's setting (`014` FR-012).
pub fn notice_for(prev: &SessionState, next: &SessionState) -> Option<NoticeKind> {
    match (prev, next) {
        (SessionState::NeedsApproval, SessionState::NeedsApproval) => None,
        (_, SessionState::NeedsApproval) => Some(NoticeKind::Approval),
        (prev, SessionState::Idle | SessionState::Done) if prev.is_live_turn() => {
            Some(NoticeKind::Finished)
        }
        (SessionState::Failed { .. }, SessionState::Failed { .. }) => None,
        (_, SessionState::Failed { .. }) => Some(NoticeKind::Failed),
        _ => None,
    }
}

/// A session whose worktree the merged-worktree sweep looks at (`014` R10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeCandidate {
    pub id: SessionId,
    pub agent_name: String,
    pub folder: PathBuf,
    pub project: PathBuf,
    pub worktree: PathBuf,
    pub branch: String,
    pub base: String,
}

/// The worktree sessions that are not starting or in a turn and whose
/// worktree still exists.
pub fn worktrees_to_check<'a>(
    sessions: impl IntoIterator<Item = &'a SessionInfo>,
) -> Vec<WorktreeCandidate> {
    sessions
        .into_iter()
        .filter(|s| !s.state.is_live_turn() && s.state != SessionState::Starting)
        .filter_map(|s| match &s.workdir {
            SessionWorkdir::Worktree {
                project,
                worktree,
                branch,
                base,
            } if worktree.is_dir() => Some(WorktreeCandidate {
                id: s.id.clone(),
                agent_name: s.agent_name.clone(),
                folder: s.folder.clone(),
                project: project.clone(),
                worktree: worktree.clone(),
                branch: branch.clone(),
                base: base.clone(),
            }),
            _ => None,
        })
        .collect()
}

/// The files an agent changed and the lines it added and removed (US2.6).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeTally {
    pub files: BTreeSet<PathBuf>,
    pub added: usize,
    pub removed: usize,
}

/// The agent's modes for a session (research R6).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionModes {
    pub current: Option<String>,
    pub available: Vec<ModeChoice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeChoice {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// The mode lets the agent act without asking (listed last, confirmed).
    pub skips_permissions: bool,
}

impl SessionModes {
    /// The mode after the current one, wrapping: what Shift Tab switches to.
    pub fn next(&self) -> Option<&ModeChoice> {
        let at = self
            .available
            .iter()
            .position(|m| Some(&m.id) == self.current.as_ref())
            .map_or(0, |i| (i + 1) % self.available.len());
        self.available.get(at)
    }

    pub fn current_choice(&self) -> Option<&ModeChoice> {
        self.available
            .iter()
            .find(|m| Some(&m.id) == self.current.as_ref())
    }

    /// The mode a side chat's fork takes (`029` R4): a mode that only reads,
    /// else an asking one; none when every mode lets the agent act without
    /// asking, since refusing what Coris sees cannot stop that.
    pub fn side_mode(&self) -> SideMode {
        if self.available.is_empty() {
            return SideMode::Keep;
        }
        let asking = || self.available.iter().filter(|m| !m.skips_permissions);
        if let Some(reads) = asking().find(|m| {
            let both = format!("{} {}", m.id, m.name).to_lowercase();
            both.contains("plan") || both.contains("read")
        }) {
            return SideMode::Set(reads.id.clone());
        }
        if self.current_choice().is_some_and(|m| !m.skips_permissions) {
            return SideMode::Keep;
        }
        asking()
            .next()
            .map_or(SideMode::Unavailable, |m| SideMode::Set(m.id.clone()))
    }
}

/// Why a read-only session's edit, command or write was refused: a side
/// chat (`029` R3) or a draft (`031` R2).
pub const READ_ONLY_REASON: &str = "Refused: this session is read only";

/// What a side chat's fork does with its mode (`029` R4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideMode {
    /// Switch the fork to this mode before its first question.
    Set(String),
    /// Leave the mode the fork starts in: it asks before acting.
    Keep,
    /// No mode asks: the session offers no side chat.
    Unavailable,
}

impl ModeChoice {
    /// Whether a mode with this id and name skips permissions (R6).
    pub fn skips(id: &str, name: &str) -> bool {
        let both = format!("{id} {name}").to_lowercase();
        both.contains("bypass") || both.contains("yolo")
    }
}

/// One select option of the agent's session configuration, such as the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "ConfigChoiceRepr")]
pub struct ConfigChoice {
    pub id: String,
    pub name: String,
    /// What the composer shows it as: the model menu, or its Effort row.
    pub kind: ConfigKind,
    pub current: String,
    pub values: Vec<ConfigValue>,
    /// The agent's words about the option, also why it is not possible.
    #[serde(default)]
    pub description: Option<String>,
    /// On or off: the values are [`SWITCH_OFF`] and [`SWITCH_ON`].
    #[serde(default)]
    pub switch: bool,
}

/// The values of a [`ConfigChoice`] that is a switch.
pub const SWITCH_OFF: &str = "false";
pub const SWITCH_ON: &str = "true";

/// Sessions saved before kinds were kept have none: the kind follows the
/// option's id, as the agents name them.
#[derive(Deserialize)]
struct ConfigChoiceRepr {
    id: String,
    name: String,
    kind: Option<ConfigKind>,
    current: String,
    values: Vec<ConfigValue>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    switch: bool,
}

impl From<ConfigChoiceRepr> for ConfigChoice {
    fn from(r: ConfigChoiceRepr) -> Self {
        let kind = r.kind.unwrap_or(match r.id.as_str() {
            "model" => ConfigKind::Model,
            "effort" | "thought_level" => ConfigKind::Effort,
            _ => ConfigKind::Other,
        });
        Self {
            id: r.id,
            name: r.name,
            kind,
            current: r.current,
            values: r.values,
            description: r.description,
            switch: r.switch,
        }
    }
}

/// In the order choices go to the agent: another model changes what the
/// options after it offer (`085` R3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ConfigKind {
    Model,
    /// The agent's thought or reasoning level.
    Effort,
    /// How fast the model answers, such as a Fast mode (`085`).
    Speed,
    /// Another setting of the model (`085`).
    ModelSetting,
    /// Not shown.
    #[default]
    Other,
}

/// One value of a [`ConfigChoice`], with the line the agent describes it by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "ConfigValueRepr")]
pub struct ConfigValue {
    pub value: String,
    pub name: String,
    pub description: Option<String>,
}

/// Sessions saved before descriptions were kept hold `(value, name)` pairs.
#[derive(Deserialize)]
#[serde(untagged)]
enum ConfigValueRepr {
    Pair(String, String),
    Full {
        value: String,
        name: String,
        description: Option<String>,
    },
}

impl From<ConfigValueRepr> for ConfigValue {
    fn from(repr: ConfigValueRepr) -> Self {
        match repr {
            ConfigValueRepr::Pair(value, name) => Self {
                value,
                name,
                description: None,
            },
            ConfigValueRepr::Full {
                value,
                name,
                description,
            } => Self {
                value,
                name,
                description,
            },
        }
    }
}

impl ConfigChoice {
    /// The name of the current value, else the value itself.
    pub fn current_name(&self) -> &str {
        self.values
            .iter()
            .find(|v| v.value == self.current)
            .map_or(self.current.as_str(), |v| v.name.as_str())
    }

    /// A speed above the slowest, which agents list first (`085` FR-006).
    pub fn is_faster(&self) -> bool {
        self.kind == ConfigKind::Speed
            && self.values.first().is_some_and(|v| v.value != self.current)
    }

    /// The choice of `value` for this option.
    pub fn choice(&self, value: &str) -> Choice {
        let named = self.values.iter().find(|v| v.value == value);
        Choice {
            option: self.id.clone(),
            value: value.to_owned(),
            name: match named {
                Some(v) if !self.switch => v.name.clone(),
                _ if self.switch => self.name.clone(),
                _ => value.to_owned(),
            },
            kind: self.kind,
            kept: false,
        }
    }
}

/// A value for one of the agent's options (`085`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub option: String,
    pub value: String,
    /// What the user knows it by: the value's name, or a switch's.
    pub name: String,
    pub kind: ConfigKind,
    /// The session had it before: only a model that the agent no longer
    /// takes stops a message.
    pub kept: bool,
}

/// What a session opened again has to have (`085` R4): the agent may be back
/// at its defaults.
pub fn kept_choices(config: &[ConfigChoice]) -> Vec<Choice> {
    config
        .iter()
        .filter(|c| c.kind != ConfigKind::Other)
        .map(|c| Choice {
            kept: true,
            ..c.choice(&c.current)
        })
        .collect()
}

/// The options Coris shows (`085` FR-005).
pub fn shown_options(config: &[ConfigChoice]) -> Vec<ConfigChoice> {
    let shown = config.iter().filter(|c| c.kind != ConfigKind::Other);
    shown.cloned().collect()
}

/// The choices of a draft its agent still offers: another model may not have
/// the option or the value (`085` US1.3).
pub fn offered_choices(config: &[ConfigChoice], choices: &[Choice]) -> Vec<Choice> {
    let offers = |c: &&Choice| {
        config
            .iter()
            .any(|o| o.id == c.option && o.values.iter().any(|v| v.value == c.value))
    };
    choices.iter().filter(offers).cloned().collect()
}

/// `config` with a draft's choices in it.
pub fn with_choices(mut config: Vec<ConfigChoice>, choices: &[Choice]) -> Vec<ConfigChoice> {
    for choice in offered_choices(&config, choices) {
        if let Some(option) = config.iter_mut().find(|o| o.id == choice.option) {
            option.current = choice.value;
        }
    }
    config
}

/// `text` of an agent on one line, cut at `max` characters.
pub(crate) fn short_line(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let cut: String = line.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}

/// The one chat session working in `root`, which owns a diff of that
/// folder for line comments (`030` R13); `None` when no session or more
/// than one works there.
pub fn owner_of<'a>(
    root: &Path,
    sessions: impl IntoIterator<Item = &'a SessionInfo>,
) -> Option<SessionId> {
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let root = canonical(root);
    let mut found = sessions.into_iter().filter(|s| {
        s.run_mode == RunMode::Chat
            && !s.read_only
            && !s.closed
            && canonical(s.workdir.dir()) == root
    });
    let first = found.next()?;
    found.next().is_none().then(|| first.id.clone())
}

/// What the sidebar row shows and what is saved for a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: SessionId,
    pub agent_id: String,
    pub agent_name: String,
    /// The workspace folder root the session belongs to.
    pub folder: PathBuf,
    pub workdir: SessionWorkdir,
    /// The folders the user added for the agent to work in too (`085`):
    /// real paths, none inside another or inside the session's own.
    #[serde(default)]
    pub extra_folders: Vec<PathBuf>,
    pub run_mode: RunMode,
    pub title: String,
    /// Unix milliseconds.
    pub created_at: u64,
    pub state: SessionState,
    /// False while the agent's process is stopped (idle, crash, restored);
    /// the session reconnects on demand.
    #[serde(skip)]
    pub connected: bool,
    /// The agent's own session id, for `session/load` (R7).
    pub agent_session_id: Option<String>,
    /// Handed to the agent's CLI in the Terminal tab (`012` US1): the chat
    /// sends nothing until the CLI exits. Never saved.
    #[serde(skip)]
    pub in_terminal: bool,
    /// Remote Control while it is on (`040`). Never saved: it ends with the
    /// agent's process.
    #[serde(skip)]
    pub remote_control: Option<RemoteControl>,
    pub changes: ChangeTally,
    #[serde(default)]
    pub modes: SessionModes,
    #[serde(default)]
    pub config: Vec<ConfigChoice>,
    #[serde(default)]
    pub usage: SessionUsage,
    /// When the last turn ended, in Unix milliseconds, for the cache clock
    /// (`027` FR-030). None before the first turn ends.
    #[serde(default)]
    pub last_turn_ended_at: Option<u64>,
    /// Closed by the user: not in the sidebar, still saved and in the
    /// history, from which it opens again.
    #[serde(default)]
    pub closed: bool,
    /// Marked as done by the user: listed in the sidebar's Done group
    /// until it is used again (`027` FR-027). Never sent to the agent.
    #[serde(default)]
    pub done: bool,
    /// The commands and skills the agent last offered for the session.
    #[serde(default)]
    pub commands: Vec<SlashCommand>,
    /// The user named the session: later titles from the agent do not
    /// replace it (FR-013).
    #[serde(default)]
    pub title_set_by_user: bool,
    /// A copy of a conversation that was cleared: shown from the saved
    /// transcript and never connected (research R8).
    #[serde(default)]
    pub read_only: bool,
    /// Messages waiting for a turn to end (FR-004).
    #[serde(default)]
    pub queue: MessageQueue,
    /// Following the agent in the editor (`030` FR-001): off for a new
    /// session, saved with it.
    #[serde(default)]
    pub follow: bool,
    /// What the agent offers; known once the session is open.
    #[serde(skip)]
    pub caps: AgentCaps,
    /// The MCP servers the session started with (`051`), to tell when the
    /// settings changed since.
    #[serde(default)]
    pub mcp: Vec<mcp::SessionServer>,
    /// The session it was forked from (`064` US4.6): listed under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<SessionId>,
    /// The attempt of a task this session is (`066`): grouped with the
    /// others in Sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<attempts::AttemptOf>,
    /// Its branch's pull request on GitHub, and what was told of it
    /// (`074`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<pull_request::SavedPullRequest>,
    /// The work it split between sessions (`090`), the last one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<split::Split>,
    /// The part of another session's split it does: it splits nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<split::PartOf>,
    /// The loosest mode it may have, whatever the settings allow (`090`
    /// FR-008).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<permissions::Mode>,
}

impl SessionInfo {
    /// The folders the session works in: its own, then the added ones.
    pub fn roots(&self) -> Vec<PathBuf> {
        std::iter::once(self.workdir.dir().to_path_buf())
            .chain(self.extra_folders.iter().cloned())
            .collect()
    }
}

/// What the agent behind a session offers, from `initialize`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AgentCaps {
    pub prompt: PromptCaps,
    /// `session/fork`, and cursors to fork at.
    pub fork: bool,
    /// A session may work in more folders than its own (`085`).
    pub folders: bool,
    /// An open conversation can be opened again where it was.
    pub reopen: bool,
    /// `session/close`.
    pub close: bool,
    /// `session/delete`.
    pub delete: bool,
    /// The steering extension.
    pub steering: bool,
    /// MCP servers that are commands: always in version 1 (`088` R9).
    pub mcp_stdio: bool,
    /// MCP servers over HTTP and over SSE (`051`).
    pub mcp_http: bool,
    pub mcp_sse: bool,
    /// The tools for other sessions, over the agent's own connection
    /// (`089`).
    pub sessions: bool,
}

/// A command the agent offers in a session with `available_commands_update`:
/// its slash commands, including the skills of the folder it works in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlashCommand {
    /// Without the slash.
    pub name: String,
    pub description: String,
    /// What to type after the command, when it takes text.
    pub hint: Option<String>,
}

/// The commands the composer's text asks for: `None` unless the text is a
/// slash and part of a name with nothing after it; otherwise the commands
/// whose name starts with that part, then those that contain it (case
/// ignored).
pub fn matching_commands<'a>(
    commands: &'a [SlashCommand],
    text: &str,
) -> Option<Vec<&'a SlashCommand>> {
    let query = text.strip_prefix('/')?;
    if query.chars().any(char::is_whitespace) {
        return None;
    }
    let query = query.to_lowercase();
    let (mut first, mut then) = (Vec::new(), Vec::new());
    for c in commands {
        let name = c.name.to_lowercase();
        if name.starts_with(&query) {
            first.push(c);
        } else if name.contains(&query) {
            then.push(c);
        }
    }
    first.extend(then);
    Some(first)
}

/// The commands `agent_id` offered in the newest of `sessions` that works
/// in `folder` and got any: what a new session's draft lists before its
/// agent runs (`027` FR-024). Empty when no such session is known.
pub fn last_commands<'a>(
    sessions: impl IntoIterator<Item = &'a SessionInfo>,
    agent_id: &str,
    folder: &Path,
) -> &'a [SlashCommand] {
    sessions
        .into_iter()
        .filter(|s| s.agent_id == agent_id && s.folder == folder && !s.commands.is_empty())
        .max_by_key(|s| s.created_at)
        .map_or(&[], |s| s.commands.as_slice())
}

/// The composer's text after picking command `name`: it replaces a slash
/// being typed, else goes before the text.
pub fn insert_command(text: &str, name: &str) -> String {
    if text.starts_with('/') && !text.chars().any(char::is_whitespace) {
        format!("/{name} ")
    } else {
        format!("/{name} {text}")
    }
}

/// Lines of a failed task's output handed to an agent, at most.
pub const TASK_OUTPUT_LINES: usize = 200;
/// Bytes of a failed task's output handed to an agent, at most.
pub const TASK_OUTPUT_BYTES: usize = 16 * 1024;

/// The user message that hands a failed task to a session's agent (`033`
/// FR-012): the command, its exit code and where it ran, then the end of its
/// output, at most [`TASK_OUTPUT_LINES`] lines and [`TASK_OUTPUT_BYTES`]
/// bytes, in a code block.
pub fn task_failure_message(command: &str, code: i32, place: &str, lines: &[String]) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut bytes = 0;
    for line in lines.iter().rev().take(TASK_OUTPUT_LINES) {
        if bytes + line.len() + 1 > TASK_OUTPUT_BYTES {
            // One line longer than the whole limit: its end is what matters.
            if kept.is_empty() {
                let mut start = line.len() - (TASK_OUTPUT_BYTES - 1);
                while !line.is_char_boundary(start) {
                    start += 1;
                }
                kept.push(&line[start..]);
            }
            break;
        }
        bytes += line.len() + 1;
        kept.push(line);
    }
    kept.reverse();
    let output = fenced(&kept.join("\n"));
    format!("`{command}` failed with exit code {code} in {place}:\n\n{output}")
}

/// `text` between fences longer than any run of backticks in it.
fn fenced(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}\n{text}\n{fence}")
}

/// A failed test, for [`test_failures_message`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FailedTest {
    /// With the groups it is in.
    pub name: String,
    /// "src/lib.rs:12", when it is known.
    pub place: Option<String>,
    /// Why, over as many lines as it takes.
    pub message: String,
}

impl FailedTest {
    /// Its part of the message; a reason longer than `room` bytes is cut.
    fn text(&self, room: usize) -> String {
        let name = &self.name;
        let whole = self.message.trim();
        let mut end = room.min(whole.len());
        while !whole.is_char_boundary(end) {
            end -= 1;
        }
        let cut = if end < whole.len() { "\u{2026}" } else { "" };
        let reason = format!("{}{cut}", &whole[..end]);
        let short = !reason.contains(['\n', '`']);
        let mut text = format!("`{name}`\n");
        text.extend(self.place.as_deref());
        if !reason.is_empty() {
            text.push_str(match (&self.place, short) {
                (Some(_), true) => " \u{b7} ",
                (Some(_), false) => "\n",
                (None, _) => "",
            });
            text.push_str(&if short { reason } else { fenced(&reason) });
        }
        format!("{}\n\n", text.trim_end())
    }
}

/// The user message that hands failed tests to a session's agent (`077`
/// R11): each with its place and reason, then the command that runs them. At
/// most [`TASK_OUTPUT_BYTES`] bytes: it says how many are left out, and keeps
/// a command that leaves room for a test.
pub fn test_failures_message(place: &str, tests: &[FailedTest], command: &str) -> String {
    let what = match tests.len() {
        1 => "1 test fails".to_owned(),
        n => format!("{n} tests fail"),
    };
    let mut text = format!("{what} in {place}:\n\n");
    let run = match (tests.len(), command.contains('\n')) {
        _ if command.is_empty() || command.len() > TASK_OUTPUT_BYTES / 2 => String::new(),
        (1, false) => format!("Run it: `{command}`"),
        (_, false) => format!("Run them: `{command}`"),
        (_, true) => format!("Run them:\n{}", fenced(command)),
    };
    let left_out = |n: usize| format!("{n} more left out.\n\n");
    let room = TASK_OUTPUT_BYTES - text.len() - run.len() - left_out(tests.len()).len();
    let mut used = 0;
    for (at, test) in tests.iter().enumerate() {
        let mut part = test.text(usize::MAX);
        if at == 0 && part.len() > room {
            // The fences and the name take the rest.
            let more = part.len() - test.message.trim().len();
            part = test.text(room.saturating_sub(more + "\u{2026}".len()));
        }
        if used + part.len() > room {
            text.push_str(&left_out(tests.len() - at));
            break;
        }
        used += part.len();
        text.push_str(&part);
    }
    text.push_str(&run);
    text.truncate(text.trim_end().len());
    text
}

/// The session a task of `folder` sends its failure to (`033` FR-011): the
/// selected one when it works in that folder, else the folder's session that
/// was active last. `folder` may be a session's worktree, whose sessions are
/// then the ones working in it. Each session comes with the time of its last activity.
/// Closed, done and read-only sessions, and sessions run in a terminal, are
/// never a target.
pub fn task_target<'a>(
    sessions: impl IntoIterator<Item = (&'a SessionInfo, u64)>,
    selected: Option<&SessionId>,
    folder: &Path,
) -> Option<&'a SessionInfo> {
    let mut latest: Option<(&SessionInfo, u64)> = None;
    for (info, active) in sessions {
        if (info.folder != folder && info.workdir.dir() != folder)
            || info.closed
            || info.done
            || info.read_only
            || info.run_mode != RunMode::Chat
        {
            continue;
        }
        if Some(&info.id) == selected {
            return Some(info);
        }
        if latest.is_none_or(|(_, at)| active > at) {
            latest = Some((info, active));
        }
    }
    latest.map(|(info, _)| info)
}

/// What the agent last reported a session uses (FR-021); each part stays
/// `None` until the agent reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionUsage {
    /// Tokens in the context window and the window's size.
    pub context: Option<(u64, u64)>,
    /// Input and output tokens of the session so far.
    pub tokens: Option<(u64, u64)>,
    /// The session's cost, as text: "$0.84", "12.50 credits".
    pub cost: Option<String>,
    /// The same cost in hundredths of its currency, with the currency
    /// code, so costs can be added up.
    #[serde(default)]
    pub spent: Option<(u64, String)>,
    /// What the last turn used, with the optional counts the agent reports.
    #[serde(default)]
    pub last_turn: Option<TurnTokens>,
    /// The same, added up over the turns of the session.
    #[serde(default)]
    pub session_tokens: Option<TurnTokens>,
}

/// The tokens of one turn, or of a session's turns added up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnTokens {
    pub input: u64,
    pub output: u64,
    pub thought: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
}

impl TurnTokens {
    /// This and `other`, a count being known when either has it.
    pub fn plus(self, other: TurnTokens) -> TurnTokens {
        let add = |a: Option<u64>, b: Option<u64>| match (a, b) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
        };
        TurnTokens {
            input: self.input + other.input,
            output: self.output + other.output,
            thought: add(self.thought, other.thought),
            cache_read: add(self.cache_read, other.cache_read),
            cache_write: add(self.cache_write, other.cache_write),
        }
    }
}

impl SessionUsage {
    /// The cost as shown: a currency sign for USD and EUR, else the unit
    /// after the amount.
    pub fn format_cost(amount: f64, currency: &str) -> String {
        match currency.to_ascii_uppercase().as_str() {
            "USD" => format!("${amount:.2}"),
            "EUR" => format!("\u{20ac}{amount:.2}"),
            _ => format!("{amount:.2} {currency}"),
        }
    }
}

/// An allowance an agent reports with ACP's `quota` capability (FR-022):
/// a plan, one model's weekly allowance, extra usage. Only what the agent
/// reports is kept, in its own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaPool {
    pub label: Option<String>,
    pub meters: Vec<QuotaMeter>,
}

/// One measurement of a pool, such as a 5-hour or a weekly window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaMeter {
    pub label: Option<String>,
    /// Percent of the limit used, rounded; above 100 when over the limit.
    pub used_percent: Option<u32>,
    /// Unix milliseconds of the next reset.
    pub resets_at: Option<u64>,
}

/// Who the agent says is logged in (`085`). For display only: never saved,
/// logged or sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountState {
    /// The accounts in use, as far as the agent names them.
    LoggedIn(Vec<Account>),
    LoggedOut,
    /// The agent does not say, needs no login, or says what Coris does not
    /// know.
    NotReported,
}

/// An account in the agent's own words. No `Serialize`, and a `Debug`
/// without its fields: it belongs in no file and no log (FR-010).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Account {
    /// Such as "Claude Max" or "Anthropic API key".
    pub label: String,
    /// Such as where a key comes from.
    pub description: Option<String>,
    pub name: Option<String>,
    pub email: Option<String>,
    pub organization: Option<String>,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Account(..)")
    }
}

/// What an agent offers around its login (`085`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Logins {
    /// It reports its account.
    pub account: bool,
    /// It can log out.
    pub logout: bool,
    /// Its ways to log in.
    pub methods: Vec<LoginMethod>,
}

/// The most used meter of `pools`, in percent: the tightest limit.
pub fn tightest_limit(pools: &[QuotaPool]) -> Option<u32> {
    pools
        .iter()
        .flat_map(|p| &p.meters)
        .filter_map(|m| m.used_percent)
        .max()
}

/// A session an agent listed with `session/list` (FR-020).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedSession {
    /// The agent's own session id, for `session/load`.
    pub agent_session_id: String,
    pub cwd: PathBuf,
    pub title: Option<String>,
    /// Unix milliseconds of the last activity, when the agent says.
    pub updated_at: Option<u64>,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("unknown agent: {0}")]
    UnknownAgent(String),
    #[error("agent `{agent}` has no ACP adapter configured")]
    NoAcpAdapter { agent: String },
    #[error("failed to start agent `{agent}`: {message}")]
    Spawn { agent: String, message: String },
    #[error("{0}")]
    Protocol(String),
    #[error("the agent speaks ACP version {0}; Coris speaks version 1")]
    UnsupportedProtocol(u16),
    #[error("login needed: {0}")]
    LoginNeeded(String),
    #[error("{} is outside the session's folder", .0.display())]
    OutsideWorkdir(PathBuf),
    #[error("saved session version {0} is not supported")]
    SavedVersion(u32),
}

/// What a prompt does to Remote Control, which the adapter runs itself:
/// `Some(true)` for `/remote-control` (with or without a name),
/// `Some(false)` for `/remote-control off`, `None` for any other text. While
/// it is on, the agent is not stopped for being idle (040 R3).
pub fn remote_control(prompt: &str) -> Option<bool> {
    let rest = prompt.trim().strip_prefix("/remote-control")?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(!rest.trim().eq_ignore_ascii_case("off"))
}

/// Remote Control, on in a session: it can be driven from claude.ai/code or
/// the Claude app (`040`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteControl {
    /// The session's page on claude.ai, when the agent told it.
    pub url: Option<String>,
}

/// What the adapter's answer to `/remote-control`, or its notice when Remote
/// Control starts with the session, says: `Some(Some(_))` on, `Some(None)`
/// off, `None` when `text` is neither.
pub(crate) fn remote_control_answer(text: &str) -> Option<Option<RemoteControl>> {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '>' || c == '*');
    if text.starts_with("Remote Control is active") || text.starts_with(REMOTE_CONTROL_CONNECTED) {
        let url = text
            .split_whitespace()
            .find(|word| word.starts_with("https://claude.ai/"))
            .map(str::to_owned);
        return Some(Some(RemoteControl { url }));
    }
    let off = ["Remote Control is off", "Could not start Remote Control"];
    off.iter().any(|o| text.starts_with(o)).then_some(None)
}

/// The title of the adapter's notice that Remote Control started with the
/// session.
pub(crate) const REMOTE_CONTROL_CONNECTED: &str = "Remote Control connected";

/// Unix milliseconds now.
pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A timer waiting for its time, and who to tell.
type Timer = (Instant, futures::channel::oneshot::Sender<()>);

/// A future that completes after `duration`, without an async runtime: one
/// thread serves every timer, so an abandoned one costs no thread.
pub(crate) fn sleep(duration: Duration) -> futures::channel::oneshot::Receiver<()> {
    static TIMERS: LazyLock<mpsc::Sender<Timer>> = LazyLock::new(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("coris-acp-timer".into())
            .spawn(move || run_timers(&rx))
            .expect("spawn the timer thread");
        tx
    });
    let (tx, rx) = futures::channel::oneshot::channel();
    let _ = TIMERS.send((Instant::now() + duration, tx));
    rx
}

fn run_timers(new: &mpsc::Receiver<Timer>) {
    let mut waiting: Vec<Timer> = Vec::new();
    loop {
        let received = match waiting.iter().map(|(at, _)| *at).min() {
            Some(at) => new.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => new.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match received {
            Ok(timer) => waiting.push(timer),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let now = Instant::now();
        waiting.retain(|(_, tx)| !tx.is_canceled());
        let (due, later): (Vec<Timer>, Vec<Timer>) =
            waiting.into_iter().partition(|(at, _)| *at <= now);
        waiting = later;
        for (_, tx) in due {
            let _ = tx.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_timer_ends_before_a_longer_one_started_first() {
        let started = Instant::now();
        let mut long = sleep(Duration::from_secs(60));
        drop(sleep(Duration::from_secs(60)));
        futures::executor::block_on(sleep(Duration::from_millis(50))).unwrap();
        assert!(started.elapsed() >= Duration::from_millis(50));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(long.try_recv(), Ok(None), "the long one still waits");
    }

    /// `030` R13: the one session of a folder owns its diffs.
    #[test]
    fn a_diff_belongs_to_the_one_session_working_in_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path().join("tree");
        std::fs::create_dir(&tree).unwrap();
        let session = |id: &str, workdir: SessionWorkdir| {
            let mut info = crate::saved::tests::info();
            info.id = SessionId(id.into());
            info.closed = false;
            info.workdir = workdir;
            info
        };
        let worktree = session(
            "w",
            SessionWorkdir::Worktree {
                project: dir.path().into(),
                worktree: tree.clone(),
                branch: "b".into(),
                base: "main".into(),
            },
        );
        let a = session("a", SessionWorkdir::Project(dir.path().into()));
        let b = session("b", SessionWorkdir::Project(dir.path().into()));
        let all = [worktree.clone(), a.clone(), b];
        assert_eq!(owner_of(&tree, &all), Some(SessionId("w".into())));
        // Through another spelling of the same folder.
        let dotted = dir.path().join("tree/../tree");
        assert_eq!(owner_of(&dotted, &all), Some(SessionId("w".into())));
        // A folder shared by two sessions without worktrees: no owner.
        assert_eq!(owner_of(dir.path(), &all), None);
        assert_eq!(owner_of(dir.path(), [&a]), Some(SessionId("a".into())));
        let mut terminal = a.clone();
        terminal.run_mode = RunMode::Terminal;
        assert_eq!(owner_of(dir.path(), [&terminal]), None);
        assert_eq!(owner_of(&dir.path().join("none"), &all), None);
    }

    #[test]
    fn every_builtin_has_an_install_guide() {
        for agent in builtin_agents() {
            let guide = install_guide(&agent.id).expect("a guide");
            assert!(guide.starts_with(&format!("# Install {}", agent.name)));
        }
        assert_eq!(install_guide("my-agent"), None);
    }

    #[test]
    fn notices_follow_the_state() {
        use SessionState::*;
        let failed = || Failed { reason: "x".into() };
        let n = notice_for;
        assert_eq!(n(&Running, &NeedsApproval), Some(NoticeKind::Approval));
        assert_eq!(n(&Idle, &NeedsApproval), Some(NoticeKind::Approval));
        assert_eq!(n(&NeedsApproval, &NeedsApproval), None);
        assert_eq!(n(&Running, &Idle), Some(NoticeKind::Finished));
        assert_eq!(n(&Running, &Done), Some(NoticeKind::Finished));
        assert_eq!(n(&NeedsApproval, &Idle), Some(NoticeKind::Finished));
        assert_eq!(n(&Starting, &Idle), None);
        assert_eq!(n(&Idle, &Done), None);
        assert_eq!(n(&Done, &Done), None);
        assert_eq!(n(&Running, &failed()), Some(NoticeKind::Failed));
        assert_eq!(n(&failed(), &failed()), None);
        assert_eq!(n(&Idle, &Running), None);
    }

    fn builtin(id: &str) -> AgentDefinition {
        builtin_agents().into_iter().find(|d| d.id == id).unwrap()
    }

    #[test]
    fn built_in_clis_resume_the_agents_session() {
        let claude = builtin("claude-code").resume_command("abc").unwrap();
        assert_eq!(claude.program, "claude");
        assert_eq!(claude.args, ["--resume", "abc"]);
        assert_eq!(claude.resume, None);
        let codex = builtin("codex").resume_command("t-1").unwrap();
        assert_eq!(
            (codex.program.as_str(), codex.args),
            ("codex", vec!["resume".to_owned(), "t-1".to_owned()])
        );
    }

    #[test]
    fn a_resume_command_needs_a_cli_one_placeholder_and_an_id() {
        let mut def = builtin("claude-code");
        def.cli = Some(Command::new("mine", &["--x"]).with_resume(&["--session={session}"]));
        assert_eq!(
            def.resume_command("id").unwrap().args,
            ["--x", "--session=id"]
        );
        assert_eq!(def.resume_command(""), None);
        def.cli = Some(Command::new("mine", &[]));
        assert_eq!(def.resume_command("id"), None);
        def.cli = Some(Command::new("mine", &[]).with_resume(&["--resume"]));
        assert_eq!(def.resume_command("id"), None);
        def.cli = Some(Command::new("mine", &[]).with_resume(&["{session}", "{session}"]));
        assert_eq!(def.resume_command("id"), None);
        def.cli = None;
        assert_eq!(def.resume_command("id"), None);
    }

    #[test]
    fn the_terminal_tab_launch_follows_the_session_and_the_agent() {
        let claude = builtin("claude-code");
        let mut info = SessionInfo {
            agent_session_id: Some("abc".into()),
            state: SessionState::Idle,
            ..crate::saved::tests::info()
        };
        let resume = Command::new("claude", &["--resume", "abc"]);
        assert_eq!(cli_launch(&info, &claude, true), CliLaunch::Resume(resume));
        assert_eq!(cli_launch(&info, &claude, false), CliLaunch::Gone);
        info.state = SessionState::Running;
        assert_eq!(cli_launch(&info, &claude, true), CliLaunch::Wait);
        info.state = SessionState::NeedsApproval;
        assert_eq!(cli_launch(&info, &claude, true), CliLaunch::Wait);
        info.state = SessionState::Done;
        info.agent_session_id = None;
        assert_eq!(
            cli_launch(&info, &claude, true),
            CliLaunch::Fresh(Command::new("claude", &[]))
        );
        let mut no_resume = claude.clone();
        no_resume.cli = Some(Command::new("claude", &[]));
        info.agent_session_id = Some("abc".into());
        assert_eq!(cli_launch(&info, &no_resume, true), CliLaunch::Shell);
        no_resume.cli = None;
        assert_eq!(cli_launch(&info, &no_resume, true), CliLaunch::Shell);
        info.run_mode = RunMode::Terminal;
        assert_eq!(cli_launch(&info, &claude, false), CliLaunch::Unchanged);
    }

    #[test]
    fn launch_texts_name_the_agent() {
        assert_eq!(CliLaunch::Unchanged.bar_text("Codex"), None);
        assert_eq!(
            CliLaunch::Shell.bar_text("Codex").unwrap(),
            "Codex's CLI cannot open this session"
        );
        assert_eq!(
            CliLaunch::Resume(Command::new("c", &[]))
                .bar_text("Codex")
                .unwrap(),
            "Same session as Chat, shown as the raw CLI"
        );
    }

    #[test]
    fn a_session_in_the_terminal_is_not_saved_as_such() {
        let info = SessionInfo {
            in_terminal: true,
            remote_control: None,
            ..crate::saved::tests::info()
        };
        let back: SessionInfo =
            serde_json::from_str(&serde_json::to_string(&info).unwrap()).unwrap();
        assert!(!back.in_terminal);
    }

    #[test]
    fn a_draft_lists_the_commands_of_the_newest_session_of_its_agent_and_folder() {
        let with = |agent: &str, folder: &str, created_at: u64, names: &[&str]| SessionInfo {
            agent_id: agent.into(),
            folder: folder.into(),
            created_at,
            commands: names
                .iter()
                .map(|n| SlashCommand {
                    name: (*n).into(),
                    description: String::new(),
                    hint: None,
                })
                .collect(),
            ..crate::saved::tests::info()
        };
        let sessions = [
            with("claude-code", "/w", 1, &["old"]),
            with("claude-code", "/w", 3, &["new"]),
            // Newer, but nothing offered yet: an older list is better.
            with("claude-code", "/w", 4, &[]),
            with("codex", "/w", 5, &["codex"]),
            with("claude-code", "/other", 6, &["other"]),
        ];
        let names = |agent: &str, folder: &str| -> Vec<String> {
            last_commands(&sessions, agent, Path::new(folder))
                .iter()
                .map(|c| c.name.clone())
                .collect()
        };
        assert_eq!(names("claude-code", "/w"), ["new"]);
        assert_eq!(names("codex", "/w"), ["codex"]);
        assert!(names("gemini", "/w").is_empty());
        assert!(names("codex", "/other").is_empty());
    }

    fn chat_session(id: &str, folder: &str) -> SessionInfo {
        SessionInfo {
            id: SessionId(id.into()),
            agent_id: "claude-code".into(),
            agent_name: "Claude Code".into(),
            folder: folder.into(),
            workdir: SessionWorkdir::Project(folder.into()),
            extra_folders: Vec::new(),
            run_mode: RunMode::Chat,
            title: "t".into(),
            created_at: 1,
            state: SessionState::Idle,
            connected: false,
            agent_session_id: None,
            in_terminal: false,
            remote_control: None,
            changes: ChangeTally::default(),
            modes: Default::default(),
            config: vec![],
            usage: Default::default(),
            last_turn_ended_at: None,
            closed: false,
            commands: vec![],
            title_set_by_user: false,
            read_only: false,
            done: false,
            queue: Default::default(),
            follow: false,
            caps: Default::default(),
            mcp: Vec::new(),
            parent: None,
            attempt: None,
            pull_request: None,
            split: None,
            part: None,
            mode: None,
        }
    }

    #[test]
    fn a_task_goes_to_the_selected_session_of_its_folder_else_the_latest() {
        let api_old = chat_session("api-old", "/w/api");
        let api_new = chat_session("api-new", "/w/api");
        let web = chat_session("web", "/w/web");
        let sessions = [(&api_old, 10), (&api_new, 20), (&web, 30)];
        let target = |selected: Option<&str>, folder: &str| {
            let selected = selected.map(|s| SessionId(s.into()));
            task_target(sessions, selected.as_ref(), Path::new(folder)).map(|s| s.id.0.clone())
        };
        assert_eq!(
            target(Some("api-old"), "/w/api").as_deref(),
            Some("api-old")
        );
        // The selected session works elsewhere: the folder's latest.
        assert_eq!(target(Some("web"), "/w/api").as_deref(), Some("api-new"));
        assert_eq!(target(None, "/w/api").as_deref(), Some("api-new"));
        assert_eq!(target(None, "/w/docs"), None);
    }

    #[test]
    fn a_task_of_a_worktree_goes_to_the_session_working_in_it() {
        let plain = chat_session("plain", "/w/api");
        let mut tree = chat_session("tree", "/w/api");
        tree.workdir = SessionWorkdir::Worktree {
            project: "/w/api".into(),
            worktree: "/trees/api-fix".into(),
            branch: "fix".into(),
            base: "main".into(),
        };
        let sessions = [(&plain, 20), (&tree, 10)];
        let target =
            |folder: &str| task_target(sessions, None, Path::new(folder)).map(|s| s.id.0.clone());
        assert_eq!(target("/trees/api-fix").as_deref(), Some("tree"));
        // Both work for the folder: its latest.
        assert_eq!(target("/w/api").as_deref(), Some("plain"));
        assert_eq!(target("/trees/other"), None);
    }

    #[test]
    fn closed_done_read_only_and_terminal_sessions_are_never_a_target() {
        let mut closed = chat_session("closed", "/w");
        closed.closed = true;
        let mut done = chat_session("done", "/w");
        done.done = true;
        let mut copy = chat_session("copy", "/w");
        copy.read_only = true;
        let mut cli = chat_session("cli", "/w");
        cli.run_mode = RunMode::Terminal;
        let all = [&closed, &done, &copy, &cli];
        for selected in all {
            let sessions = all.into_iter().map(|s| (s, 1));
            assert!(task_target(sessions, Some(&selected.id), Path::new("/w")).is_none());
        }
    }

    #[test]
    fn a_task_failure_names_the_command_and_fences_the_end_of_the_output() {
        let lines = [
            "running 1 test".to_string(),
            "test a ... FAILED".to_string(),
        ];
        assert_eq!(
            task_failure_message("cargo test", 101, "api", &lines),
            "`cargo test` failed with exit code 101 in api:\n\n```\nrunning 1 test\ntest a ... FAILED\n```"
        );
        // Output with its own fences gets a longer one.
        let fenced = ["```rust".to_string(), "````".to_string()];
        let message = task_failure_message("just doc", 1, "api", &fenced);
        assert!(message.ends_with("\n`````\n```rust\n````\n`````"));
    }

    #[test]
    fn a_task_failure_keeps_the_last_200_lines_and_16_kb() {
        let lines: Vec<String> = (0..500).map(|n| format!("line {n}")).collect();
        let message = task_failure_message("make", 2, "web", &lines);
        assert!(!message.contains("line 299\n"));
        assert!(message.contains("\nline 300\n"));
        assert!(message.ends_with("line 499\n```"));

        // 300 lines of 100 bytes: cut to 16 KB on a line boundary.
        let long: Vec<String> = (0..300).map(|n| format!("{n:0>99}")).collect();
        let message = task_failure_message("make", 2, "web", &long);
        let body = message.split_once("```\n").unwrap().1;
        assert!(body.len() <= TASK_OUTPUT_BYTES + 4);
        assert!(body.lines().next().unwrap().len() == 99);
        assert!(body.lines().count() - 1 < 200);

        // One line beyond the limit keeps its end.
        let huge = [format!("{}é-end", "x".repeat(40_000))];
        let message = task_failure_message("make", 2, "web", &huge);
        assert!(message.len() < TASK_OUTPUT_BYTES + 100);
        assert!(message.ends_with("é-end\n```"));
    }

    /// `077` US3.1, US3.2 and SC-006.
    #[test]
    fn failed_tests_come_with_place_reason_and_command() {
        let test = |name: &str, place: Option<&str>, message: &str| FailedTest {
            name: name.into(),
            place: place.map(Into::into),
            message: message.into(),
        };
        let two = [
            test("a::b", Some("src/a.rs:49"), "expected 422, got 400\n"),
            test("a::c", None, "one\n```two"),
        ];
        let command = "cargo test -p api -- --exact a::b a::c";
        assert_eq!(
            test_failures_message("api", &two, command),
            format!(
                "2 tests fail in api:\n\n`a::b`\nsrc/a.rs:49 \u{b7} expected 422, got 400\n\n\
                 `a::c`\n````\none\n```two\n````\n\nRun them: `{command}`"
            )
        );
        assert_eq!(
            test_failures_message("web", &[test("x", Some("a.ts:1"), "")], "npx vitest"),
            "1 test fails in web:\n\n`x`\na.ts:1\n\nRun it: `npx vitest`"
        );
        let several = test_failures_message("web", &two[..1], "one\ntwo");
        assert!(
            several.ends_with("Run them:\n```\none\ntwo\n```"),
            "{several}"
        );

        // Cut between tests, with the command kept.
        let many = vec![test("t", None, &"m".repeat(1000)); 100];
        let text = test_failures_message("api", &many, command);
        assert!(text.len() <= TASK_OUTPUT_BYTES && text.len() > TASK_OUTPUT_BYTES - 1100);
        let kept = text.matches("`t`").count();
        assert!(
            text.contains(&format!("\n{} more left out.\n", 100 - kept)),
            "{text}"
        );
        assert!(text.ends_with(&format!("Run them: `{command}`")));

        // One that is too long by itself.
        for message in ["\u{e9}".repeat(20_000), "a\n`".repeat(20_000)] {
            let long = [test("t", Some("a.rs:1"), &message), two[0].clone()];
            let text = test_failures_message("api", &long, command);
            assert!(text.len() <= TASK_OUTPUT_BYTES && text.len() > TASK_OUTPUT_BYTES - 100);
            assert!(text.contains('\u{2026}') && text.contains("1 more left out."));
            assert!(text.ends_with(&format!("Run them: `{command}`")));
        }
        // A command that would leave no room.
        let text = test_failures_message("api", &two, &"n ".repeat(20_000));
        assert!(!text.contains("Run them") && text.contains("a::c"));
    }

    #[test]
    fn worktree_candidates_leave_out_folders_live_turns_and_missing_trees() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path().join("tree");
        std::fs::create_dir(&tree).unwrap();
        let session = |id: &str, state: SessionState, worktree: Option<&Path>| SessionInfo {
            id: SessionId(id.into()),
            agent_id: "claude-code".into(),
            agent_name: "Claude Code".into(),
            folder: "/w".into(),
            workdir: match worktree {
                Some(path) => SessionWorkdir::Worktree {
                    project: "/w".into(),
                    worktree: path.to_path_buf(),
                    branch: "agent/x".into(),
                    base: "main".into(),
                },
                None => SessionWorkdir::Project("/w".into()),
            },
            extra_folders: Vec::new(),
            run_mode: RunMode::Chat,
            title: "t".into(),
            created_at: 1,
            state,
            connected: false,
            agent_session_id: None,
            in_terminal: false,
            remote_control: None,
            changes: ChangeTally::default(),
            modes: Default::default(),
            config: vec![],
            usage: Default::default(),
            last_turn_ended_at: None,
            closed: false,
            commands: vec![],
            title_set_by_user: false,
            read_only: false,
            done: false,
            queue: Default::default(),
            follow: false,
            caps: Default::default(),
            mcp: Vec::new(),
            parent: None,
            attempt: None,
            pull_request: None,
            split: None,
            part: None,
            mode: None,
        };
        let gone = dir.path().join("gone");
        let sessions = [
            session("done", SessionState::Done, Some(&tree)),
            session("idle", SessionState::Idle, Some(&tree)),
            session(
                "failed",
                SessionState::Failed { reason: "x".into() },
                Some(&tree),
            ),
            session("running", SessionState::Running, Some(&tree)),
            session("asking", SessionState::NeedsApproval, Some(&tree)),
            session("starting", SessionState::Starting, Some(&tree)),
            session("folder", SessionState::Done, None),
            session("gone", SessionState::Done, Some(&gone)),
        ];
        let ids: Vec<_> = worktrees_to_check(&sessions)
            .into_iter()
            .map(|c| c.id.0)
            .collect();
        assert_eq!(ids, ["done", "idle", "failed"]);
        let first = &worktrees_to_check(&sessions)[0];
        assert_eq!(
            (first.branch.as_str(), first.base.as_str()),
            ("agent/x", "main")
        );
    }

    /// The adapter's own words (`claude-agent-acp` 0.119.0, `remote-control.js`).
    #[test]
    fn remote_control_is_read_from_the_answer() {
        let on = |url: Option<&str>| {
            Some(Some(RemoteControl {
                url: url.map(str::to_owned),
            }))
        };
        assert_eq!(
            remote_control_answer(
                "Remote Control is active. Continue this session from claude.ai/code or the Claude mobile app:\n\nhttps://claude.ai/code/session_1\n\nRun /remote-control off to disconnect."
            ),
            on(Some("https://claude.ai/code/session_1"))
        );
        assert_eq!(
            remote_control_answer(
                "\n\n> **Remote Control connected:** Continue this session from claude.ai/code or the Claude mobile app: https://claude.ai/code/session_2\n> Run /remote-control off to disconnect.\n\n"
            ),
            on(Some("https://claude.ai/code/session_2"))
        );
        assert_eq!(
            remote_control_answer(
                "Remote Control is active, but Claude Code did not return a session URL."
            ),
            on(None)
        );
        // Only claude.ai is opened from the tag.
        assert_eq!(
            remote_control_answer("Remote Control is active: https://claude.ai.example.com/x"),
            on(None)
        );
        for off in [
            "Remote Control is off. Run /remote-control to reconnect.",
            "Could not start Remote Control: disabled by policy",
        ] {
            assert_eq!(remote_control_answer(off), Some(None));
        }
        assert_eq!(
            remote_control_answer("Could not stop Remote Control: timeout"),
            None
        );
        assert_eq!(remote_control_answer("ok"), None);
    }

    #[test]
    fn remote_control_is_read_from_the_command() {
        assert_eq!(remote_control("/remote-control"), Some(true));
        assert_eq!(remote_control("  /remote-control  "), Some(true));
        assert_eq!(remote_control("/remote-control my-mac"), Some(true));
        assert_eq!(remote_control("/remote-control off"), Some(false));
        assert_eq!(remote_control("/remote-control OFF"), Some(false));
        assert_eq!(remote_control("/remote-controls"), None);
        assert_eq!(remote_control("please /remote-control"), None);
        assert_eq!(remote_control("hello"), None);
    }

    #[test]
    fn builtin_agents_have_unique_ids_and_both_launch_modes() {
        let agents = builtin_agents();
        let mut ids: Vec<_> = agents.iter().map(|a| a.id.as_str()).collect();
        ids.dedup();
        assert_eq!(ids, ["claude-code", "codex"]);
        assert!(agents.iter().all(|a| a.acp.is_some() && a.cli.is_some()));
    }

    #[test]
    fn builtin_agents_pin_their_adapters() {
        for agent in builtin_agents() {
            let recipe = agent.install.expect("a built-in has a recipe");
            assert!(recipe.npm_package.starts_with("@agentclientprotocol/"));
            assert!(recipe.version.split('.').all(|p| p.parse::<u32>().is_ok()));
            assert_eq!(agent.acp.unwrap().program, recipe.bin);
        }
    }

    #[test]
    fn session_ids_are_unique() {
        let ids: BTreeSet<SessionId> = (0..1000).map(|_| SessionId::new()).collect();
        assert_eq!(ids.len(), 1000);
        assert!(ids.iter().all(|id| id.0.starts_with("s-")));
    }

    #[test]
    fn next_mode_wraps_and_starts_at_the_first() {
        let mode = |id: &str| ModeChoice {
            id: id.into(),
            name: id.into(),
            description: None,
            skips_permissions: false,
        };
        let mut modes = SessionModes {
            current: None,
            available: vec![mode("ask"), mode("edit"), mode("plan")],
        };
        assert_eq!(modes.next().unwrap().id, "ask");
        modes.current = Some("edit".into());
        assert_eq!(modes.next().unwrap().id, "plan");
        modes.current = Some("plan".into());
        assert_eq!(modes.next().unwrap().id, "ask");
        assert!(SessionModes::default().next().is_none());
    }

    #[test]
    fn an_option_saved_before_switches_still_loads() {
        let old = r#"{"id":"m","name":"Model","kind":"Model","current":"a","values":[]}"#;
        let choice: ConfigChoice = serde_json::from_str(old).unwrap();
        assert_eq!((choice.switch, choice.description), (false, None));
    }

    #[test]
    fn a_speed_is_faster_unless_it_is_the_first() {
        let speed = |values: &[&str], current: &str, switch| ConfigChoice {
            id: "fast".into(),
            name: "Fast mode".into(),
            kind: ConfigKind::Speed,
            current: current.into(),
            values: values
                .iter()
                .map(|v| ConfigValue {
                    value: v.to_string(),
                    name: v.to_uppercase(),
                    description: None,
                })
                .collect(),
            description: None,
            switch,
        };
        assert!(speed(&[SWITCH_OFF, SWITCH_ON], SWITCH_ON, true).is_faster());
        assert!(!speed(&[SWITCH_OFF, SWITCH_ON], SWITCH_OFF, true).is_faster());
        let list = speed(&["standard", "fast"], "fast", false);
        assert!(list.is_faster());
        assert!(!speed(&["standard", "fast"], "standard", false).is_faster());
        // A choice is known by its value's name, a switch by its own.
        assert_eq!(list.choice("fast").name, "FAST");
        let switch = speed(&[SWITCH_OFF, SWITCH_ON], SWITCH_OFF, true);
        assert_eq!(switch.choice(SWITCH_ON).name, "Fast mode");
        // What is not shown is not given back to a session opened again.
        let other = ConfigChoice {
            kind: ConfigKind::Other,
            ..switch.clone()
        };
        assert_eq!(shown_options(&[switch.clone(), other.clone()]).len(), 1);
        let kept = kept_choices(&[switch.clone(), other]);
        assert_eq!(kept.len(), 1);
        assert!(kept[0].kept);
        // A draft's choice shows while the agent offers it, and no longer.
        let on = [switch.choice(SWITCH_ON), list.choice("gone")];
        assert_eq!(
            with_choices(vec![switch.clone()], &on)[0].current,
            SWITCH_ON
        );
        assert_eq!(offered_choices(&[switch], &on).len(), 1);
        assert!(offered_choices(&[], &on).is_empty());
    }

    #[test]
    fn text_of_an_agent_is_short_and_on_one_line() {
        assert_eq!(short_line("Fast\n  mode", 60), "Fast mode");
        let cut = short_line(&"é".repeat(300), 200);
        assert_eq!(cut.chars().count(), 200);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn config_values_saved_as_pairs_still_load() {
        let old = r#"{"id":"model","name":"Model","current":"b","values":[["a","A"],["b","B"]]}"#;
        let choice: ConfigChoice = serde_json::from_str(old).unwrap();
        assert_eq!(choice.kind, ConfigKind::Model);
        assert_eq!(choice.current_name(), "B");
        let again: ConfigChoice =
            serde_json::from_str(&serde_json::to_string(&choice).unwrap()).unwrap();
        assert_eq!(again, choice);
    }

    #[test]
    fn costs_read_as_money_or_units() {
        assert_eq!(SessionUsage::format_cost(0.8412, "USD"), "$0.84");
        assert_eq!(SessionUsage::format_cost(2.0, "eur"), "\u{20ac}2.00");
        assert_eq!(SessionUsage::format_cost(12.5, "credits"), "12.50 credits");
    }

    #[test]
    fn a_side_chat_reads_only_or_asks_and_is_unavailable_otherwise() {
        let mode = |id: &str, name: &str| ModeChoice {
            id: id.into(),
            name: name.into(),
            description: None,
            skips_permissions: ModeChoice::skips(id, name),
        };
        let claude = SessionModes {
            current: Some("bypassPermissions".into()),
            available: vec![
                mode("default", "Default"),
                mode("acceptEdits", "Accept Edits"),
                mode("plan", "Plan Mode"),
                mode("bypassPermissions", "Bypass Permissions"),
            ],
        };
        assert_eq!(claude.side_mode(), SideMode::Set("plan".into()));
        let codex = SessionModes {
            current: Some("auto".into()),
            available: vec![mode("read-only", "Read Only"), mode("auto", "Auto")],
        };
        assert_eq!(codex.side_mode(), SideMode::Set("read-only".into()));
        let asking = SessionModes {
            current: Some("ask".into()),
            available: vec![mode("ask", "Ask"), mode("yolo", "YOLO")],
        };
        assert_eq!(asking.side_mode(), SideMode::Keep);
        let from_bypass = SessionModes {
            current: Some("yolo".into()),
            ..asking
        };
        assert_eq!(from_bypass.side_mode(), SideMode::Set("ask".into()));
        assert_eq!(SessionModes::default().side_mode(), SideMode::Keep);
        let only_bypass = SessionModes {
            current: Some("yolo".into()),
            available: vec![mode("yolo", "YOLO")],
        };
        assert_eq!(only_bypass.side_mode(), SideMode::Unavailable);
    }

    #[test]
    fn modes_that_skip_permissions() {
        assert!(ModeChoice::skips("bypassPermissions", "Bypass"));
        assert!(ModeChoice::skips("x", "YOLO mode"));
        assert!(!ModeChoice::skips("default", "Ask"));
    }

    fn cmd(name: &str) -> SlashCommand {
        SlashCommand {
            name: name.into(),
            description: String::new(),
            hint: None,
        }
    }

    #[test]
    fn commands_match_the_slash_being_typed() {
        let all = [cmd("review"), cmd("init"), cmd("pr-review"), cmd("Release")];
        let names = |text: &str| {
            matching_commands(&all, text)
                .map(|m| m.iter().map(|c| c.name.clone()).collect::<Vec<_>>())
        };
        assert_eq!(names("/").unwrap().len(), 4);
        assert_eq!(names("/re").unwrap(), ["review", "Release", "pr-review"]);
        assert_eq!(names("/zz").unwrap(), Vec::<String>::new());
        assert_eq!(names("review"), None);
        assert_eq!(names("/review now"), None);
        assert_eq!(names(""), None);
    }

    #[test]
    fn a_picked_command_replaces_the_slash_or_leads_the_text() {
        assert_eq!(insert_command("/re", "review"), "/review ");
        assert_eq!(insert_command("", "review"), "/review ");
        assert_eq!(
            insert_command("the tax code", "review"),
            "/review the tax code"
        );
    }

    #[test]
    fn turn_tokens_add_up_and_an_old_usage_still_loads() {
        let a = TurnTokens {
            input: 10,
            output: 2,
            thought: Some(3),
            cache_read: None,
            cache_write: None,
        };
        let b = TurnTokens {
            input: 5,
            output: 1,
            thought: None,
            cache_read: Some(7),
            cache_write: None,
        };
        let sum = a.plus(b);
        assert_eq!((sum.input, sum.output), (15, 3));
        assert_eq!(
            (sum.thought, sum.cache_read, sum.cache_write),
            (Some(3), Some(7), None)
        );
        let old: SessionUsage =
            serde_json::from_str(r#"{"context":[1,2],"tokens":null,"cost":null}"#).unwrap();
        assert_eq!(old.last_turn, None);
        assert_eq!(old.session_tokens, None);
    }
}
