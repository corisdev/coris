//! Agent sessions in the window (`027`): the registry, one process per agent,
//! and each session's mirror of its transcript, review and composer.
//!
//! The logic lives in `coris_agent`: the driver owns the protocol and the
//! transcript, this entity only mirrors its events (coalesced per frame),
//! keeps the user's per-session state (draft, scroll, expanded rows) and
//! forwards the user's actions. Reads and writes the agent asks for go to
//! the editor through [`AgentSessionsEvent`].

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use coris_agent::adapters::{self, AdapterInfo, Version};
use coris_agent::between::Why;
use coris_agent::permissions::Policy;
use coris_agent::{
    AgentDefinition, AgentEvent, AgentProcess, Change, Collected, Command, CommandLookup,
    Conversation, Entry, ListedSession, OutgoingMessage, PermissionKind, PermissionOptionKind,
    PermissionState, PlanState, ProcessEvent, QueueKind, Registry, RequestId, ReviewStore, RunMode,
    SaveState, SavedSession, SendState, SessionEvent, SessionId, SessionInfo, SessionSave,
    SessionState, SessionWorkdir, Spawn, SubagentState, builtin_agents, now_millis,
};
use coris_settings::AgentSettings;
use coris_workspace::session_writer::{Job, SessionRows};
use coris_workspace::{StateError, StoredSession, WorkspaceKey};
use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedReceiver;
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::{
    Context, Entity, EventEmitter, FollowMode, ListAlignment, ListState, ScrollHandle, px,
};

mod account;
#[cfg(test)]
mod account_tests;
pub(crate) mod between;
#[cfg(test)]
mod between_tests;
mod checkpoints;
mod drafts;
pub(crate) mod findings;
mod folders;
mod options;
#[cfg(test)]
mod options_tests;
pub(crate) mod review;
#[cfg(test)]
pub(crate) mod review_tests;
#[cfg(test)]
mod saving_tests;
mod side_chat;
pub(crate) mod split;
#[cfg(test)]
mod split_tests;
#[cfg(test)]
mod suggestion_tests;
#[cfg(test)]
mod trust_tests;
pub use checkpoints::{ForkFrom, InlineEdit};
pub use drafts::{DraftRun, DraftTag};
pub use side_chat::SideChat;

/// What the window must do for the sessions: the agent's reads and writes go
/// through the editor's buffers (R4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentSessionsEvent {
    Read {
        agent: String,
        request: RequestId,
        path: PathBuf,
    },
    Write {
        agent: String,
        request: RequestId,
        path: PathBuf,
        text: String,
    },
    /// A code review came, or one changed (`087`): its places are followed.
    Reviewed(SessionId),
    /// A file an agent changed: a clean open tab reloads.
    FileChanged(PathBuf),
    /// An agent proposes a split (`090`): git is read before its card comes.
    SplitProposed(SessionId, RequestId),
    /// A permission request arrived for a session no pane shows (US3.6).
    PermissionElsewhere(SessionId),
    /// The user sent a message that waits for their answer to what the
    /// folder brings (`091` US2).
    ReviewNeeded(SessionId),
    /// A question arrived: the window makes the card's field (`040` US4).
    QuestionAsked(SessionId),
    /// The user answered "Allow always" to a command (`015` R9).
    AllowedAlways { folder: PathBuf, command: String },
    /// A session's state changed, each change on its own, for the system
    /// notifications (`014` R9).
    StateChanged {
        id: SessionId,
        prev: SessionState,
        next: SessionState,
    },
    /// An agent's process became ready: an open history asks it for its
    /// sessions (FR-020).
    ProcessReady,
    /// The session's suggestion arrived or ended (`059`).
    SuggestionChanged(SessionId),
    /// The followed agent's place changed, the turn ended or the session
    /// was selected (`030` US1), with the place to show now if one is
    /// due. It is taken when the event is sent, so a turn that ends at once
    /// still shows its place.
    Follow(SessionId, Option<coris_agent::FollowTarget>),
    /// A merge resolver's answer, or why there is none (`032` US5).
    Resolved {
        tag: u64,
        reply: Result<String, String>,
    },
    /// An agent said what it offers, to keep for the next draft (`085`).
    OptionsReported { agent: String, json: String },
    /// The draft's agent did not take a choice made in the draft (`085`).
    DraftChoiceRefused {
        agent: String,
        choice: coris_agent::Choice,
        reason: String,
    },
    /// What came of a login or a logout (`085`).
    Login { agent: String, news: LoginNews },
    /// A turn starts, or ended without a message of the queue that follows
    /// it (`082`).
    Turn {
        id: SessionId,
        turn: u32,
        end: Option<coris_agent::TurnOutcome>,
    },
    /// Something to tell in a toast (`064`).
    Notice { error: bool, text: String },
    /// A restored message goes back into the session's composer (`064`).
    Draft {
        id: SessionId,
        message: Box<OutgoingMessage>,
    },
    /// A draft's reply so far (`031`).
    DraftText { tag: DraftTag, text: String },
    /// A draft's whole reply, or why there is none (`031`).
    DraftEnded {
        tag: DraftTag,
        outcome: Result<String, String>,
    },
}

/// How processes start: the real adapter, or the scripted fake in tests.
pub enum Starter {
    Real,
    #[cfg(test)]
    Fake(Rc<dyn Fn(&AgentDefinition) -> coris_agent::testing::Script>),
}

/// The `npm install` of a version of a built-in's adapter into a folder;
/// replaced in tests.
pub type Installer = Rc<dyn Fn(&coris_agent::InstallRecipe, &Version, &Path) -> Command>;

pub(crate) use account::LoginMenu;
pub use account::LoginNews;
pub use folders::AddedFolder;
pub(crate) use folders::{
    one_folder_only, parts as folder_parts, waiting_line as folders_waiting_line,
};
pub use options::{DraftOptions, Refused};
pub(crate) use options::{own_control, own_line};

/// What the New session dialog asks for.
pub struct StartSession {
    pub agent_id: String,
    pub folder: PathBuf,
    pub workdir: SessionWorkdir,
    pub run_mode: RunMode,
    pub task: String,
    /// Pasted into the draft; sent with the task (`043`).
    pub attachments: Vec<coris_agent::Attachment>,
    /// The worktree's setup: the task waits for it (`065` US1).
    pub setup: Option<crate::worktree_run::SetupView>,
    /// The attempt of a task it is (`066`).
    pub attempt: Option<coris_agent::attempts::AttemptOf>,
    /// The options chosen in the draft: the task waits for them (`085`).
    pub choices: Vec<coris_agent::Choice>,
    /// The folders it works in beside `folder` (`085` US4): real paths.
    pub folders: Vec<PathBuf>,
    /// The part of a split it does (`090`): it starts beside the session
    /// that is shown.
    pub part: Option<split::PartStart>,
}

/// One session as the window shows it.
pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What the question card holds while its request waits (`040` US4).
pub struct QuestionUi {
    pub request: RequestId,
    pub draft: coris_agent::QuestionDraft,
    /// The "Other" field, shared by the questions of the card.
    pub other: Entity<TextareaState>,
    pub focus: gpui_kit::FocusHandle,
    /// An MCP server's form: what is chosen, and the text fields by key.
    pub form: coris_agent::FormDraft,
    pub fields: Vec<(String, Entity<TextareaState>)>,
}

/// What `/context` answered, as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextResult {
    Report(coris_agent::ContextReport),
    /// An answer Coris could not read: shown as it is.
    Text(String),
    /// The agent does not offer `/context`.
    NotReported,
}

/// A group of the Context popover that opens (`048`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextGroup {
    Mcp,
    Skills,
    Memory,
}

impl ContextGroup {
    pub fn key(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Skills => "skills",
            Self::Memory => "memory",
        }
    }
}

/// The Context popover of a session (`040` US7, `048`).
pub struct ContextState {
    /// Groups the user opened.
    pub open: Vec<ContextGroup>,
    pub loading: bool,
    /// A refresh was asked for during a turn and waits for its end.
    pub busy: bool,
    pub result: Option<ContextResult>,
    /// Unix milliseconds of the answer.
    pub at: Option<u64>,
}

pub struct SessionView {
    pub info: SessionInfo,
    pub conversation: Conversation,
    pub review: ReviewStore,
    /// Line comments on the agent's diff (`030` User Story 2), saved with
    /// the session.
    pub comments: coris_agent::Comments,
    /// Comments on the agent's plans (`069`), saved with the session.
    pub plan_comments: coris_agent::PlanComments,
    /// What the cards of its plans show.
    pub plans: crate::plan_card::PlanViews,
    /// What the user did with the findings of its code reviews (`087`), saved
    /// with the session.
    pub findings: coris_agent::Findings,
    /// What the cards of its code reviews show.
    pub review_views: findings::ReviewViews,
    /// Following the agent in the editor while a turn runs (`030` User
    /// Story 1); the on/off flag is `info.follow`.
    pub follow: coris_agent::Follow,
    /// Where the driver's entry 0 sits in `conversation`: a session reopened
    /// after a restore or a crash continues after the entries it had.
    base: usize,
    /// The latest turn; its changes are the ones Review shows.
    pub turn: u32,
    pub composer: Entity<TextareaState>,
    pub list: ListState,
    /// Entries the user expanded (thoughts, tool output).
    pub expanded: BTreeSet<usize>,
    /// Tool call groups the user opened, by the index of their first call
    /// (`Main.dc.html` @ `33b7fe5`).
    pub groups: BTreeSet<usize>,
    pub running_since: Option<Instant>,
    /// The header has no room for the words of the Run chip (`088` US1.2).
    pub run_narrow: bool,
    /// The user confirmed a mode that skips permissions (R6).
    pub skip_confirmed: bool,
    /// The composer popup that is open, if any.
    pub menu: Option<crate::composer::ComposerMenu>,
    /// The option whose values the model menu lists (`085`).
    pub unfolded: Option<String>,
    /// The model button, once the menu was opened by a command: Tab goes on
    /// into the menu.
    pub model_focus: Option<gpui_kit::FocusHandle>,
    /// The choice the agent did not take, until the next one or a message.
    pub refused: Option<Refused>,
    /// A command that was not sent, as Coris has its own control for it
    /// (`085` US5): the line stands while the composer holds it.
    pub own: Option<String>,
    /// The added folders once the change that waits is made (`085` US4).
    pub folders_waiting: Option<Vec<PathBuf>>,
    /// What it was opened with of what its folders bring (`091`), and the
    /// files whose edits then ask.
    opened: review::Opened,
    guarded: Vec<PathBuf>,
    /// Added folders whose contents the user declined.
    declined: Vec<PathBuf>,
    brought: Option<review::Brought>,
    /// Closed only to be opened again: the driver's word that it ended is
    /// still to come, and says nothing.
    let_go: bool,
    /// What it waits for before it gets another message (`091` FR-008).
    asked: Option<review::Review>,
    /// The options chosen in the draft, until it is first opened (`085`).
    first_choices: Vec<coris_agent::Choice>,
    /// The composer's row cap, from the chat's height (`COMPOSER_MAX_SHARE`).
    pub composer_rows: usize,
    /// The highlighted row of the commands menu, and its scroll.
    pub command_pick: usize,
    pub command_scroll: ScrollHandle,
    /// The entry whose Copy button shows its check, for a moment.
    pub copied: Option<usize>,
    /// Finished turns whose steps are folded, by their first tool call.
    pub folded: BTreeSet<usize>,
    /// The Quote and Copy menu over a selection, when open.
    pub selection_menu: Option<SelectionMenu>,
    /// Where the last left press in the transcript was: where a dragged
    /// selection starts (`057` FR-006).
    pub selection_press: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    /// Files and images attached to the draft.
    pub attachments: Vec<coris_agent::Attachment>,
    next_attachment: u32,
    /// The attached text that is shown in full (`074`).
    pub attached_text: Option<u32>,
    /// The title being edited from the "⋯" menu.
    pub renaming: Option<(Entity<InputState>, gpui_kit::Subscription)>,
    /// The "@" menu while it is open.
    pub mention: Option<crate::mention_menu::MentionMenu>,
    /// What each inline token of the composer stands for, by token id.
    pub token_kinds: HashMap<String, coris_agent::TokenKind>,
    /// Mention tokens whose target was gone at Send: drawn in red.
    pub gone: BTreeSet<String>,
    pub next_token: u32,
    /// How far back Up has recalled a sent message into the composer
    /// (0 is the latest), while the composer still holds it.
    pub recalled: Option<usize>,
    /// The card of the question that waits, once the window made its field.
    pub question: Option<QuestionUi>,
    /// The context panel, while open, and what it last learned.
    pub context: Option<ContextState>,
    /// The MCP servers the agent reports and the `/mcp` popover (`052`).
    pub mcp: crate::mcp_popover::McpLive,
    /// Sub-agent blocks the user folded or opened, against their default
    /// (open while they run) (`049`).
    pub subagents_toggled: BTreeSet<String>,
    /// The sub-agent whose transcript is open beside the chat.
    pub subagent_pane: Option<String>,
    /// The commands and monitors the agent leaves running (`073`).
    pub tasks: coris_agent::TaskList,
    /// The next message the agent suggests (`059`); never saved.
    pub suggestion: coris_agent::NextMessage,
    /// The message being edited in place (`064` US2).
    pub editing: Option<InlineEdit>,
    /// What follows the cut the driver is doing (`064`).
    after_cut: Option<checkpoints::AfterCut>,
    /// A cut waiting for the running turn to stop: the driver's index and
    /// the restore.
    cut_waiting: Option<(usize, coris_agent::Restore)>,
    /// The summary a fork's first message carries (`064` US4.4).
    pub fork_context: Option<coris_agent::SessionContext>,
    /// Checkpoints whose commit is gone from the repository, checked once
    /// when the session is first shown (`064` R9): shown as plain time,
    /// without Restore code or Fork.
    pub missing_checkpoints: Option<HashSet<String>>,
    /// The worktree being set up, or set up with its commands skipped
    /// (`065` US1).
    pub setup: Option<crate::worktree_run::SetupView>,
    /// A step of the worktree's setup was left out: no tests run there by
    /// themselves (`082`).
    pub not_set_up: bool,
    /// What stands over the message box about a check of the running app
    /// (`088`).
    pub check: crate::browser_check::CheckState,
    /// Text of another session was put into the message box (`089`): its row
    /// says "Draft" until it is sent or the box is empty.
    pub handed: bool,
    /// The list of the split's parts over the message box is open (`090`).
    pub split_open: bool,
    /// "Fix failing checks", while it is on (`074`). Not saved: it is off
    /// after a start.
    pub fixing: Option<crate::github::fixing::On>,
    /// Its pull request needs the user, until they look at it or send a
    /// message (`074`).
    pub pull_waits: bool,
    /// What the session's next save needs (`070`).
    save: SaveState,
}

/// The menu a right-click on a selection opens (US3).
#[derive(Clone)]
pub struct SelectionMenu {
    pub text: String,
    /// The toolbar's bottom left corner: just above the selection's first
    /// line (`057` FR-006).
    pub at: gpui_kit::Point<gpui_kit::Pixels>,
    /// A selection in an agent reply can be quoted; one in a message cannot.
    pub quotable: bool,
}

impl SessionView {
    fn new(info: SessionInfo, entries: Vec<Entry>, composer: Entity<TextareaState>) -> Self {
        // One row more than the entries: the status line under them.
        let list = ListState::new(entries.len() + 1, ListAlignment::Top, px(400.));
        list.set_follow_mode(FollowMode::Tail);
        let turn = entries
            .iter()
            .filter_map(|e| match e {
                Entry::TurnSummary { turn } => Some(*turn),
                Entry::CodeReview(review) => Some(review.turn),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        let base = entries.len();
        Self {
            info,
            conversation: Conversation::from_entries(entries),
            review: ReviewStore::default(),
            comments: coris_agent::Comments::default(),
            plan_comments: coris_agent::PlanComments::default(),
            plans: crate::plan_card::PlanViews::default(),
            findings: coris_agent::Findings::default(),
            review_views: findings::ReviewViews::default(),
            follow: coris_agent::Follow::default(),
            base,
            turn,
            composer,
            list,
            expanded: BTreeSet::new(),
            groups: BTreeSet::new(),
            running_since: None,
            run_narrow: false,
            skip_confirmed: false,
            menu: None,
            unfolded: None,
            folders_waiting: None,
            opened: Default::default(),
            guarded: Vec::new(),
            declined: Vec::new(),
            brought: None,
            let_go: false,
            asked: None,
            first_choices: Vec::new(),
            own: None,
            model_focus: None,
            refused: None,
            composer_rows: crate::theme::COMPOSER_MIN_ROWS,
            command_pick: 0,
            copied: None,
            folded: BTreeSet::new(),
            selection_menu: None,
            selection_press: None,
            attachments: Vec::new(),
            attached_text: None,
            next_attachment: 0,
            renaming: None,
            mention: None,
            token_kinds: HashMap::new(),
            gone: BTreeSet::new(),
            next_token: 0,
            command_scroll: ScrollHandle::new(),
            recalled: None,
            question: None,
            context: None,
            mcp: crate::mcp_popover::McpLive::default(),
            subagents_toggled: BTreeSet::new(),
            subagent_pane: None,
            tasks: coris_agent::TaskList::default(),
            suggestion: coris_agent::NextMessage::default(),
            editing: None,
            after_cut: None,
            cut_waiting: None,
            missing_checkpoints: None,
            fork_context: None,
            setup: None,
            not_set_up: false,
            check: Default::default(),
            handed: false,
            split_open: false,
            fixing: None,
            pull_waits: false,
            save: SaveState::default(),
        }
    }

    /// Whether entry `ix` is in the agent's own conversation, not only in
    /// the transcript shown before it (a fork's or a reopened session's).
    pub(crate) fn in_agent(&self, ix: usize) -> bool {
        ix >= self.base
    }

    /// An empty transcript again, as after Clear.
    fn reset_transcript(&mut self) {
        self.conversation.clear();
        self.base = 0;
        self.list.reset(1);
        self.expanded.clear();
        self.groups.clear();
        self.folded.clear();
        self.copied = None;
        self.plan_comments = coris_agent::PlanComments::default();
        self.plans = crate::plan_card::PlanViews::default();
        self.findings = coris_agent::Findings::default();
        self.review_views = findings::ReviewViews::default();
        self.attachments.clear();
        self.selection_menu = None;
        self.running_since = None;
    }

    /// The first pending permission request, oldest first.
    pub fn pending_request(&self) -> Option<&coris_agent::PermissionRequest> {
        self.conversation.oldest_pending()
    }

    /// The request about the agent's plan that waits, if any (`069`).
    pub fn plan_request(&self) -> Option<&coris_agent::PermissionRequest> {
        self.conversation
            .entries()
            .iter()
            .filter_map(Entry::pending_request)
            .find(|r| r.kind == PermissionKind::Plan)
    }

    /// The newest plan with drafts that can still be sent: not one that was
    /// approved (`069` R9).
    pub fn plan_with_drafts(&self) -> Option<u64> {
        let (_, plan) = self.conversation.newest_plan()?;
        (plan.state() != PlanState::Approved && self.plan_comments.drafts(plan.at) > 0)
            .then_some(plan.at)
    }

    /// The first question still waiting for an answer, oldest first.
    pub fn pending_question(&self) -> Option<&coris_agent::QuestionRequest> {
        self.conversation.oldest_question().map(|(_, q)| q)
    }

    /// Mirrors the driver's changes and keeps the list in step.
    /// The commands of pending requests these changes answer "Allow
    /// always" by the user (not by a policy).
    fn allowed_always(&self, changes: &[(Change, Entry)]) -> Vec<String> {
        changes
            .iter()
            .filter_map(|(change, entry)| match (change, entry) {
                (Change::Changed(i), Entry::Permission(p))
                    if p.kind == PermissionKind::Command
                        && p.reason.is_none()
                        && matches!(
                            p.state,
                            PermissionState::Decided {
                                kind: PermissionOptionKind::AllowAlways,
                                ..
                            }
                        )
                        && matches!(
                            self.conversation.entries().get(self.base.saturating_add(*i)),
                            Some(Entry::Permission(old)) if old.state == PermissionState::Pending
                        ) =>
                {
                    p.command.clone()
                }
                _ => None,
            })
            .collect()
    }

    fn mirror(&mut self, changes: Vec<(Change, Entry)>) -> bool {
        let mut before = self.conversation.entries().len();
        let mut changed = Vec::new();
        let (mut asked, mut plan_asked) = (false, false);
        // A sub-agent's calls and requests are drawn in its block (`049`).
        let subagents = changes.iter().any(|(_, e)| match e {
            Entry::Tool(t) => t.subagent.is_some() || t.parent.is_some(),
            Entry::Permission(_) => true,
            _ => false,
        });
        // A folded or opened block goes back to its default when its
        // sub-agent starts or ends (`049`).
        let live = |c: &Conversation, id: &str| {
            c.tool_call(id)
                .and_then(|t| c.subagent_state(t))
                .is_some_and(SubagentState::is_live)
        };
        let was_live: Vec<(String, bool)> = if subagents {
            self.subagents_toggled
                .iter()
                .map(|id| (id.clone(), live(&self.conversation, id)))
                .collect()
        } else {
            Vec::new()
        };
        for (change, entry) in changes {
            if let Entry::Permission(request) = &entry
                && request.state == PermissionState::Pending
                && matches!(change, Change::Appended(_))
            {
                asked = true;
            }
            // A plan shown first as text may get its request later (`069`).
            let plan_asks = matches!(&entry, Entry::PlanReview(p) if p.state() == PlanState::Waiting)
                && match change {
                    Change::Appended(_) => true,
                    Change::Changed(i) => self
                        .conversation
                        .entries()
                        .get(self.base.saturating_add(i))
                        .is_none_or(|e| e.pending_request().is_none()),
                    Change::Truncated(_) => false,
                };
            asked |= plan_asks;
            plan_asked |= plan_asks;
            let change = match change {
                Change::Appended(i) => Change::Appended(self.base.saturating_add(i)),
                Change::Changed(i) => Change::Changed(self.base.saturating_add(i)),
                Change::Truncated(i) => Change::Truncated(self.base.saturating_add(i)),
            };
            // A cut (`064`): the rows from `i` on go, with what was open in
            // them.
            if let Change::Truncated(i) = change {
                let len = self.conversation.entries().len();
                self.conversation.mirror(change, entry);
                if i < len {
                    self.list.splice(i..len, 0);
                }
                before = before.min(i);
                changed.retain(|&c| c < i);
                self.expanded.retain(|&e| e < i);
                self.groups.retain(|&e| e < i);
                self.folded.retain(|&e| e < i);
                if self.copied.is_some_and(|c| c >= i) {
                    self.copied = None;
                }
                if i > 0 {
                    self.list.remeasure_items(i - 1..i);
                }
                self.prune_tasks();
                continue;
            }
            if let Change::Changed(i) = change
                && i < before
            {
                changed.push(i);
            }
            self.conversation.mirror(change, entry);
        }
        let after = self.conversation.entries().len();
        // A changed row is measured again where it stands: a splice would
        // throw the reading position back to the top of the row on every
        // streamed chunk (040 R2). The row before it may depend on it (a
        // group header counts its calls).
        for i in changed {
            self.list.remeasure_items(i.saturating_sub(1)..i + 1);
        }
        if subagents {
            for (id, was) in was_live {
                if live(&self.conversation, &id) != was {
                    self.subagents_toggled.remove(&id);
                }
            }
            self.remeasure_subagents();
        }
        if after > before {
            self.list.splice(before..before, after - before);
            // The row that was last drew a caret and no toolbar; it now has
            // a successor.
            if before > 0 {
                self.list.remeasure_items(before - 1..before);
            }
        }
        if self.conversation.pending_questions() == 0 {
            self.question = None;
        }
        // The plan's own tool call, in the rows above it, is drawn no more.
        if plan_asked {
            let entries = self.conversation.entries();
            let turn = entries
                .iter()
                .rposition(|e| matches!(e, Entry::User { .. }))
                .unwrap_or(0);
            self.list.remeasure_items(turn..entries.len());
        }
        self.redraw_status();
        asked
    }

    /// The sub-agents' blocks are measured again: their steps, requests and
    /// the header over them live in other entries.
    fn remeasure_subagents(&mut self) {
        let blocks: Vec<usize> = self
            .conversation
            .entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, Entry::Tool(t) if t.subagent.is_some()))
            .map(|(i, _)| i)
            .collect();
        for i in blocks {
            self.list.remeasure_items(i..i + 1);
        }
    }

    /// Forgets old ended tasks whose card is gone (`073`).
    fn prune_tasks(&mut self) {
        let conversation = &self.conversation;
        self.tasks
            .prune(|call| conversation.tool_call(call).is_some());
    }

    /// Takes a change of a background task and measures its card again. One
    /// that starts or ends also moves the tool calls around it, which it
    /// leaves or whose turn it is in. Whether the user can see it.
    fn task_changed(&mut self, change: coris_agent::TaskChange) -> bool {
        use coris_agent::TaskChange;
        let id = change.id().clone();
        let (output, ended) = (
            matches!(change, TaskChange::Output { .. }),
            matches!(change, TaskChange::Ended { .. }),
        );
        if !self.tasks.apply(change) {
            return false;
        }
        if ended {
            self.prune_tasks();
        }
        let entries = self.conversation.entries();
        let tool = |i: usize| matches!(entries.get(i), Some(Entry::Tool(_)));
        let card = self
            .tasks
            .get(&id)
            .and_then(|t| t.call.as_deref())
            .and_then(|call| {
                entries
                    .iter()
                    .rposition(|e| matches!(e, Entry::Tool(t) if t.id == call))
            });
        if let Some(at) = card {
            let rows = if output {
                at..at + 1
            } else {
                let first = (0..at).rev().take_while(|&i| tool(i)).last();
                let last = (at + 1..).take_while(|&i| tool(i)).last();
                first.unwrap_or(at)..last.unwrap_or(at) + 1
            };
            self.list.remeasure_items(rows);
        }
        true
    }

    /// Whether these changes bring a question that now waits.
    fn asks_question(changes: &[(Change, Entry)]) -> bool {
        changes.iter().any(|(change, entry)| {
            matches!(change, Change::Appended(_))
                && matches!(entry, Entry::Question(q) if q.state == coris_agent::QuestionState::Pending)
        })
    }
    /// Adds an entry the driver has not told about yet. The driver's own
    /// entry for it arrives at this slot and replaces it.
    pub(crate) fn push_local(&mut self, entry: Entry) {
        let at = self.conversation.entries().len();
        self.mirror(vec![(
            Change::Appended(at.saturating_sub(self.base)),
            entry,
        )]);
    }

    /// Sets the send state of the user entry at `ix`.
    fn set_user_state(&mut self, ix: usize, to: SendState) {
        let Some(mut entry) = self.conversation.entries().get(ix).cloned() else {
            return;
        };
        if let Entry::User { state, .. } = &mut entry {
            *state = to;
            self.conversation.mirror(Change::Changed(ix), entry);
            self.list.remeasure_items(ix..ix + 1);
        }
    }

    /// The queue row being sent, if any.
    fn sending_row(&self) -> Option<u32> {
        self.info
            .queue
            .rows()
            .iter()
            .find(|r| r.sending)
            .map(|r| r.id)
    }

    /// Redraws the status line row, which follows the last entry.
    pub fn redraw_status(&self) {
        let at = self.conversation.entries().len();
        self.list.remeasure_items(at..at + 1);
    }

    /// The driver starts a new copy of the transcript (a new process or a
    /// reopen): its entries continue after the current ones.
    fn rebase(&mut self) {
        self.base = self.conversation.entries().len();
    }
}

/// See [`AgentSessions::warm_up`].
struct Warm {
    agent_id: String,
    folder: PathBuf,
    /// With what the folder brings (`091`).
    with: bool,
    id: SessionId,
    state: SessionState,
    /// Its options, once reported (`085`).
    config: Option<Vec<coris_agent::ConfigChoice>>,
}

pub struct AgentSessions {
    /// Folder-relative files per folder, listed for the "@" menu.
    pub mention_files: HashMap<PathBuf, Vec<String>>,
    pub mention_walking: BTreeSet<PathBuf>,
    registry: Registry,
    /// Invalid `agents` entries, for the settings banner (US6.5).
    pub registry_errors: Vec<String>,
    user_agents: BTreeMap<String, AgentSettings>,
    env: Vec<(OsString, OsString)>,
    agents_dir: PathBuf,
    pub(crate) processes: HashMap<String, (AgentProcess, u64)>,
    /// Where the last process was started.
    #[cfg(test)]
    started_in: Option<PathBuf>,
    /// Agents that log in or out now, and those whose login ended and that
    /// have not said yet who is logged in (`085`).
    logging_in: BTreeSet<String>,
    logging_out: BTreeSet<String>,
    logged_in: BTreeSet<String>,
    /// The program and `env` each agent's process was last started with
    /// (`061`, `062`).
    programs: HashMap<String, (PathBuf, BTreeMap<String, String>)>,
    /// `chat.installed_claude_code` (`062`).
    installed_claude: bool,
    /// `chat.suggest_next` (`059`).
    suggest: bool,
    /// The built-ins' adapters, read when the registry is built.
    adapters: BTreeMap<String, AdapterInfo>,
    /// The adapter versions the user went back from, by agent.
    declined: BTreeMap<String, Version>,
    /// `npm` is on the login `PATH`.
    npm: bool,
    /// A session opened while a draft is shown, only to read the commands
    /// and skills its agent offers in the folder; no prompt goes to it
    /// (`043`).
    warm: Option<Warm>,
    /// The commands warm sessions read, by agent and folder.
    warm_commands: HashMap<(String, PathBuf), Vec<coris_agent::SlashCommand>>,
    /// The options each agent reported last (`085`).
    last_options: HashMap<String, Vec<coris_agent::ConfigChoice>>,
    generation: u64,
    /// Agents whose process has been starting for more than 20 s.
    pub still_starting: BTreeSet<String>,
    /// `[run]` commands running from session headers (`065` US2).
    pub runs: Vec<crate::worktree_run::RunningCommand>,
    /// The ports given to them, kept per working copy and command.
    pub ports: coris_project::worktree_config::Ports,
    /// Worktree sessions whose branch is merged into its base (`065` US3.1).
    pub merged: BTreeSet<SessionId>,
    /// The session whose Run menu is open, and the menu's focus.
    pub run_menu: Option<(SessionId, gpui_kit::FocusHandle)>,
    /// The open popover of a pull request (`074`).
    pub pull: Option<crate::github::popover::Open>,
    /// The keys on the header's chip of it.
    pub pull_chip: Option<gpui_kit::FocusHandle>,
    /// Worktrees the user reopened after a merge: not removed again.
    pub reopened: BTreeSet<SessionId>,
    /// Each folder's `.coris/worktree.toml`, read again when it changes.
    pub(crate) worktree_configs: crate::worktree_run::ConfigCache,
    pub starter: Starter,
    pub installer: Installer,
    sessions: Vec<SessionView>,
    selected: Option<SessionId>,
    /// Sessions that may differ from their saved copy.
    dirty: BTreeSet<SessionId>,
    /// Sessions removed from the list, to delete from the database.
    removed: Vec<SessionId>,
    /// Those whose deletion failed: tried again with the next save.
    not_deleted: Vec<SessionId>,
    /// What running agents answered to `session/list`, by agent and
    /// folder (FR-020).
    listed: BTreeMap<(String, PathBuf), Vec<ListedSession>>,
    /// What each workspace folder's sessions are decided with (`015` R2);
    /// a folder missing here asks for everything.
    policies: BTreeMap<PathBuf, Policy>,
    /// The folders each process was told are not trusted, as it started
    /// (`015` FR-017).
    told: HashMap<String, BTreeMap<PathBuf, bool>>,
    /// The user's answers for what each open folder brings (`091`).
    answers: BTreeMap<PathBuf, coris_project::brings::Answers>,
    /// The folders below each open one that have skills of their own.
    below: BTreeMap<PathBuf, Vec<PathBuf>>,
    /// What the window knows of the folders added to sessions (`085`).
    added: BTreeMap<PathBuf, AddedFolder>,
    /// The agents that said they work in one folder only.
    one_folder: BTreeSet<String>,
    /// The MCP servers each workspace folder's sessions get (`051`); a
    /// folder missing here gets none.
    mcp: BTreeMap<PathBuf, coris_agent::mcp::McpLaunch>,
    /// What the settings say of each folder's servers, for the `/mcp` popover
    /// (`052`).
    pub(crate) mcp_known: BTreeMap<PathBuf, Vec<crate::mcp_popover::KnownServer>>,
    /// Where Add server in the popover can save (`052` US1b).
    pub(crate) mcp_places: Vec<crate::mcp_view::McpPlace>,
    /// The folders that have a browser server already (`088` US2.3).
    pub(crate) mcp_browsers: BTreeMap<PathBuf, crate::mcp_view::Installed>,
    /// The server lists whose "Servers changed" bar was dismissed, by
    /// session (`051` US7.2).
    mcp_dismissed: HashMap<SessionId, Vec<coris_agent::mcp::SessionServer>>,
    /// A redraw for what background tasks write is on its way (`073`).
    task_redraw: bool,
    /// The time of a running task was drawn since the last second, so it
    /// has to count.
    task_clock: std::cell::Cell<bool>,
    /// Open side chats by their main session (`029` R2): never in
    /// `sessions`, so the sidebar, counts and saving do not see them.
    side: HashMap<SessionId, SideChat>,
    /// Agent session ids of side forks closed while Coris runs, left out of
    /// the history (`029` R6).
    hidden_forks: BTreeSet<String>,
    /// Hidden read-only forks resolving a merge, by their own id (`032` R10).
    resolvers: HashMap<SessionId, side_chat::Resolver>,
    /// Hidden read-only sessions writing drafts (`031`): never in
    /// `sessions`, alerts, counts or saved state.
    drafts: Vec<DraftRun>,
    /// What agents do with the other sessions (`089`).
    exchanges: between::Exchanges,
    /// `chat.font_size`, in pixels: the messages of every chat.
    pub(crate) chat_font_size: f32,
}

impl EventEmitter<AgentSessionsEvent> for AgentSessions {}

impl AgentSessions {
    pub fn new(
        user_agents: BTreeMap<String, AgentSettings>,
        env: Vec<(OsString, OsString)>,
        agents_dir: PathBuf,
    ) -> Self {
        let mut this = Self {
            registry: <Registry as Default>::default(),
            registry_errors: Vec::new(),
            user_agents,
            env,
            agents_dir,
            processes: HashMap::new(),
            #[cfg(test)]
            started_in: None,
            logging_in: BTreeSet::new(),
            logging_out: BTreeSet::new(),
            logged_in: BTreeSet::new(),
            programs: HashMap::new(),
            installed_claude: false,
            suggest: true,
            adapters: BTreeMap::new(),
            declined: BTreeMap::new(),
            npm: false,
            warm: None,
            warm_commands: HashMap::new(),
            last_options: HashMap::new(),
            mention_files: HashMap::new(),
            mention_walking: BTreeSet::new(),
            generation: 0,
            still_starting: BTreeSet::new(),
            runs: Vec::new(),
            ports: Default::default(),
            merged: BTreeSet::new(),
            run_menu: None,
            pull: None,
            pull_chip: None,
            reopened: BTreeSet::new(),
            worktree_configs: Default::default(),
            starter: Starter::Real,
            installer: Rc::new(adapters::install_command),
            sessions: Vec::new(),
            selected: None,
            dirty: BTreeSet::new(),
            removed: Vec::new(),
            not_deleted: Vec::new(),
            listed: BTreeMap::new(),
            policies: BTreeMap::new(),
            told: HashMap::new(),
            answers: BTreeMap::new(),
            below: BTreeMap::new(),
            added: BTreeMap::new(),
            one_folder: BTreeSet::new(),
            mcp: BTreeMap::new(),
            mcp_known: BTreeMap::new(),
            mcp_places: Vec::new(),
            mcp_browsers: BTreeMap::new(),
            mcp_dismissed: HashMap::new(),
            task_redraw: false,
            task_clock: std::cell::Cell::new(false),
            side: HashMap::new(),
            hidden_forks: BTreeSet::new(),
            resolvers: HashMap::new(),
            drafts: Vec::new(),
            exchanges: Default::default(),
            chat_font_size: crate::theme::TEXT_MESSAGE,
        };
        this.rebuild_registry();
        this
    }

    /// Looks the agents up again: after a settings reload, an install, or
    /// once the login environment is known. File checks only (FR-002).
    pub fn rebuild_registry(&mut self) {
        let lookup = self.command_lookup();
        let user = self
            .user_agents
            .iter()
            .map(|(id, a)| user_definition(id, a))
            .collect();
        let mut builtin = builtin_agents();
        if self.installed_claude {
            coris_agent::use_installed_claude(&mut builtin, &lookup);
        }
        let (registry, errors) = Registry::new(builtin, user, &lookup);
        self.adapters = registry
            .entries()
            .iter()
            .filter_map(|e| Some((e.definition.id.clone(), AdapterInfo::of(e, &lookup)?)))
            .collect();
        self.npm = lookup.find("npm").is_some();
        self.registry = registry;
        self.registry_errors = errors.iter().map(|e| e.to_string()).collect();
    }

    /// Draws the messages at `px`; the transcripts measure their rows again.
    pub(crate) fn set_chat_font_size(&mut self, px: f32) {
        if self.chat_font_size == px {
            return;
        }
        self.chat_font_size = px;
        self.remeasure();
    }

    /// Every transcript measures its rows again.
    pub(crate) fn remeasure(&self) {
        let side = self.side.values().map(|s| &s.view);
        for view in self.sessions.iter().chain(side) {
            view.list.remeasure();
        }
    }

    pub fn set_user_agents(&mut self, agents: BTreeMap<String, AgentSettings>) {
        if agents != self.user_agents {
            self.user_agents = agents;
            self.rebuild_registry();
        }
    }

    #[cfg_attr(test, allow(dead_code))]
    pub fn set_env(&mut self, env: Vec<(OsString, OsString)>) {
        self.env = env;
        self.rebuild_registry();
    }

    /// Sets the adapter versions the user went back from and looks the
    /// agents up again (`061`).
    pub fn set_declined(&mut self, declined: BTreeMap<String, Version>) {
        self.declined = declined;
        self.rebuild_registry();
    }

    /// Turns `chat.installed_claude_code` on or off, from the next process.
    pub fn set_installed_claude(&mut self, on: bool) {
        if on != self.installed_claude {
            self.installed_claude = on;
            self.rebuild_registry();
        }
    }

    /// Turns `chat.suggest_next` on or off (`059` R5): off ends every
    /// session's suggestion at once.
    pub fn set_suggestions(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.suggest {
            return;
        }
        self.suggest = on;
        for (process, _) in self.processes.values() {
            process.set_suggestions(on);
        }
        for session in &mut self.sessions {
            if !on {
                session.suggestion.spend();
            }
            cx.emit(AgentSessionsEvent::SuggestionChanged(
                session.info.id.clone(),
            ));
        }
    }

    /// The suggestion session `id` shows, given whether its composer is
    /// empty (FR-007).
    pub fn suggestion(&self, id: &SessionId, composer_empty: bool) -> Option<&str> {
        let s = self.session(id)?;
        s.suggestion.shown(&coris_agent::Moment {
            composer_empty,
            live_turn: s.info.state.is_live_turn(),
            queued: !s.info.queue.is_empty(),
            waiting: s.pending_request().is_some() || s.pending_question().is_some(),
            enabled: self.suggest,
        })
    }

    /// The installed `claude` the built-in agent `id` chats with, when it
    /// does (`062`).
    pub fn installed_claude(&self, id: &str) -> Option<&str> {
        self.adapters.get(id)?;
        let env = &self.registry.get(id)?.definition.env;
        env.get(coris_agent::CLAUDE_EXECUTABLE).map(String::as_str)
    }

    /// The built-ins' adapters by agent; not those a user's agent replaces.
    pub fn adapters(&self) -> &BTreeMap<String, AdapterInfo> {
        &self.adapters
    }

    pub fn adapter(&self, id: &str) -> Option<&AdapterInfo> {
        self.adapters.get(id)
    }

    /// Whether `npm` was found, which installs adapters.
    pub fn has_npm(&self) -> bool {
        self.npm
    }

    /// The program and `env` `id`'s process runs with.
    fn running_program(&self, id: &str) -> Option<&(PathBuf, BTreeMap<String, String>)> {
        self.programs.get(id).filter(|_| self.is_running(id))
    }

    /// The folder of the adapter Coris installed that `id`'s process runs
    /// from.
    pub fn managed_in_use(&self, id: &str) -> Option<PathBuf> {
        adapters::managed_dir(&self.agents_dir, &self.running_program(id)?.0)
    }

    /// `id`'s process runs with another adapter or `env` than the next one
    /// will.
    pub fn is_outdated(&self, id: &str) -> bool {
        let next = self.registry.get(id);
        let next = next.and_then(|e| Some((e.acp()?, &e.definition.env)));
        self.running_program(id)
            .zip(next)
            .is_some_and(|((program, env), (acp, next))| *program != acp.program || env != next)
    }

    /// Whether `folder` is restricted. One the window knows nothing of is.
    fn is_restricted(&self, folder: &Path) -> bool {
        !self.policies.get(folder).is_some_and(|p| p.workdir_trusted)
    }

    /// `id`'s process treats `dir` of `folder` as it should now. Codex learns
    /// which folders count when it starts; the others with each session.
    fn knows_trust(&self, id: &str, folder: &Path, dir: &Path) -> bool {
        let Some(told) = self.told.get(id).filter(|_| id == CODEX) else {
            return true;
        };
        !self.is_running(id)
            || Self::codex_trusts(told, folder, dir) == self.may_bring(id, folder, dir)
    }

    /// It trusts one it was not told of (`015` FR-017).
    fn codex_trusts(told: &BTreeMap<PathBuf, bool>, folder: &Path, dir: &Path) -> bool {
        *told.get(dir).or(told.get(folder)).unwrap_or(&true)
    }

    /// Lets go of a session opened before its folder's trust changed, or what
    /// the folder brings: it is opened again, with what holds now, for its
    /// next message (`015` FR-018, `091` FR-010). A running turn ends first.
    fn close_after_trust_change(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(session) = self.sessions.iter().find(|s| s.info.id == *id) else {
            return;
        };
        let info = &session.info;
        // A folder that left the window: its sessions stay as they are.
        if !info.connected || !info.caps.reopen || !self.policies.contains_key(&info.folder) {
            return;
        }
        let at_work = info.state == SessionState::Starting || info.state.is_live_turn();
        let Some((true, with)) = self.opened_otherwise(id) else {
            return;
        };
        if at_work {
            if !with {
                self.tell_again(id, info.extra_folders.clone());
            }
            return;
        }
        if !with {
            self.close_side_of(id, cx);
        }
        if let Some(process) = self.process_of(id) {
            process.close(id);
        }
        if let Some(session) = self.session_mut(id) {
            session.info.connected = false;
            session.let_go = true;
        }
    }

    /// Stops `id`'s process when it [is outdated](Self::is_outdated) or does
    /// not [know the trust](Self::knows_trust) of `dir` in `folder`, and is
    /// not at work, so the session about to open gets a new one (`062`
    /// FR-006); the others reconnect on their next message, as after the idle
    /// stop.
    fn replace_outdated(&mut self, id: &str, folder: &Path, dir: &Path, cx: &mut Context<Self>) {
        let at_work = |s: &SessionView| {
            let state = &s.info.state;
            s.info.agent_id == id
                && s.info.connected
                && (*state == SessionState::Starting || state.is_live_turn())
        };
        // The forks of side chats and resolvers live in the process only.
        let forks = self.side.values().map(|s| &s.view);
        let mut forks = forks.chain(self.resolvers.values().map(|r| &r.view));
        if !(self.is_outdated(id) || !self.knows_trust(id, folder, dir))
            || self.sessions.iter().any(at_work)
            || forks.any(|v| v.info.agent_id == id)
            || self.drafts_on(id)
            || self.processes[id].0.idle_for().is_zero()
        {
            return;
        }
        if let Some((process, _)) = self.processes.remove(id) {
            // Waits for the process to end.
            cx.background_executor()
                .spawn(async move { process.stop_idle() })
                .detach();
        }
        self.warm.take_if(|w| w.agent_id == id);
        for session in self.sessions.iter_mut().filter(|s| s.info.agent_id == id) {
            session.info.connected = false;
        }
    }

    /// The login environment agents and setup commands get.
    pub(crate) fn login_env(&self) -> &[(OsString, OsString)] {
        &self.env
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn sessions(&self) -> &[SessionView] {
        &self.sessions
    }

    /// Replaces the folders' policies and sends them to every session, so
    /// the next request of a running session follows (US4.7).
    pub fn set_policies(&mut self, policies: BTreeMap<PathBuf, Policy>, cx: &mut Context<Self>) {
        self.policies = policies;
        for session in &self.sessions {
            self.send_policy(&session.info);
        }
        let ids: Vec<SessionId> = self.sessions.iter().map(|s| s.info.id.clone()).collect();
        for id in ids {
            self.close_after_trust_change(&id, cx);
        }
        let warm = self.warm.as_ref();
        if warm.is_some_and(|w| w.with != self.may_bring(&w.agent_id, &w.folder, &w.folder)) {
            self.cool_down();
        }
        self.look_at_sessions(cx);
    }

    /// Replaces the servers each folder's sessions get; open sessions keep
    /// theirs and show the difference (`051` US7).
    pub fn set_mcp_launches(&mut self, launches: BTreeMap<PathBuf, coris_agent::mcp::McpLaunch>) {
        self.mcp = launches;
    }

    /// The servers a new session in `folder` gets.
    pub fn mcp_launch(&self, folder: &Path) -> Option<&coris_agent::mcp::McpLaunch> {
        self.mcp.get(folder)
    }

    /// The login environment agents and MCP servers start with.
    pub fn env(&self) -> &[(OsString, OsString)] {
        &self.env
    }

    /// How commands are found on the login `PATH`.
    pub fn command_lookup(&self) -> CommandLookup {
        CommandLookup::new(&self.env, self.agents_dir.clone()).with_declined(self.declined.clone())
    }

    /// The servers and tools session `id` gets now.
    fn launch_of(&self, id: &SessionId) -> coris_agent::mcp::McpLaunch {
        let Some(session) = self.session(id) else {
            return Default::default();
        };
        let mut launch = self.mcp.get(&session.info.folder).cloned();
        let launch = launch.get_or_insert_default();
        // Side chats and resolvers are not sessions of the list (`089`).
        let listed = self.sessions.iter().any(|s| s.info.id == *id);
        launch.own = listed && self.gets_tools(&session.info);
        std::mem::take(launch)
    }

    /// Hands the session its folder's servers before it is opened, with what
    /// the folder brings, and records them with it (`051` FR-007).
    fn send_mcp(&mut self, id: &SessionId) {
        let mut launch = self.launch_of(id);
        self.add_what_it_brings(id, &mut launch);
        let Some(process) = self.process_of(id) else {
            return;
        };
        process.set_mcp(id, launch.clone());
        self.mcp_dismissed.remove(id);
        if let Some(session) = self.session_mut(id) {
            session.info.mcp = launch.record;
        }
    }

    /// The agents that said, in a session of this window, that they accept
    /// MCP servers over HTTP and over SSE (`051` US2.5).
    pub fn mcp_remote_agents(&self) -> (Vec<String>, Vec<String>) {
        let (mut http, mut sse) = (Vec::new(), Vec::new());
        for s in &self.sessions {
            let name = &s.info.agent_name;
            if s.info.caps.mcp_http && !http.contains(name) {
                http.push(name.clone());
            }
            if s.info.caps.mcp_sse && !sse.contains(name) {
                sse.push(name.clone());
            }
        }
        (http, sse)
    }

    /// How the servers of the session's folder differ from those it started
    /// with, unless dismissed for that list (`051` US7).
    pub fn servers_changed(&self, id: &SessionId) -> Option<coris_agent::mcp::ServersChanged> {
        let session = self.session(id)?;
        // A stopped session gets the current list when it reconnects.
        if session.info.run_mode != RunMode::Chat
            || session.info.read_only
            || !session.info.connected
        {
            return None;
        }
        let now = self.mcp.get(&session.info.folder)?.record.as_slice();
        if self.mcp_dismissed.get(id).is_some_and(|d| d == now) {
            return None;
        }
        let diff = coris_agent::mcp::servers_changed(&session.info.mcp, now);
        (!diff.is_empty()).then_some(diff)
    }

    /// × on the bar: hidden until the list changes again.
    pub fn dismiss_servers_changed(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(folder) = self.session(id).map(|s| s.info.folder.clone()) else {
            return;
        };
        let now = self
            .mcp
            .get(&folder)
            .map(|l| l.record.clone())
            .unwrap_or_default();
        self.mcp_dismissed.insert(id.clone(), now);
        cx.notify();
    }

    fn send_policy(&self, info: &SessionInfo) {
        if info.run_mode != RunMode::Chat {
            return;
        }
        let Some((process, _)) = self.processes.get(&info.agent_id) else {
            return;
        };
        let mut policy = self.policies.get(&info.folder).cloned().unwrap_or_default();
        policy.values = policy.values.at_most(info.mode);
        let dir = info.workdir.dir();
        policy.workdir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        self.add_to_policy(&info.id, &mut policy);
        policy.guarded = self
            .session(&info.id)
            .map_or_else(Vec::new, |s| s.guarded.clone());
        process.set_policy(&info.id, policy);
        // Checkpoints for the sessions of the list, not side chats or
        // resolvers (`064` R10).
        if self.sessions.iter().any(|s| s.info.id == info.id) {
            process.set_checkpoints(&info.id, checkpoints::checkpoints_on(info));
        }
    }

    /// A session of the list, or a side chat by its own id.
    pub fn session(&self, id: &SessionId) -> Option<&SessionView> {
        self.sessions
            .iter()
            .find(|s| s.info.id == *id)
            .or_else(|| {
                self.side
                    .values()
                    .map(|s| &s.view)
                    .find(|v| v.info.id == *id)
            })
            .or_else(|| self.resolvers.get(id).map(|r| &r.view))
    }

    pub fn session_mut(&mut self, id: &SessionId) -> Option<&mut SessionView> {
        if let Some(at) = self.sessions.iter().position(|s| s.info.id == *id) {
            return self.sessions.get_mut(at);
        }
        if self.resolvers.contains_key(id) {
            return self.resolvers.get_mut(id).map(|r| &mut r.view);
        }
        self.side
            .values_mut()
            .map(|s| &mut s.view)
            .find(|v| v.info.id == *id)
    }

    pub fn selected_id(&self) -> Option<&SessionId> {
        self.selected.as_ref()
    }

    pub fn selected(&self) -> Option<&SessionView> {
        self.selected.as_ref().and_then(|id| self.session(id))
    }

    /// Selects a session; a closed one, opened from the history, comes
    /// back to the sidebar.
    pub fn select(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        let due = session
            .info
            .follow
            .then(|| session.follow.due(std::time::Instant::now()))
            .flatten();
        if session.info.closed {
            session.info.closed = false;
            self.dirty.insert(id.clone());
        }
        self.selected = Some(id.clone());
        cx.emit(AgentSessionsEvent::Follow(id.clone(), due));
        self.check_checkpoints(id, cx);
        self.look_at_session(id, cx);
        cx.notify();
    }

    /// Following on or off (`030` FR-001); returns whether it is on.
    pub fn toggle_follow(&mut self, id: &SessionId, cx: &mut Context<Self>) -> bool {
        let Some(session) = self.session_mut(id) else {
            return false;
        };
        session.info.follow = !session.info.follow;
        let on = session.info.follow;
        if !on {
            session.follow.end_turn();
        }
        self.dirty.insert(id.clone());
        cx.emit(AgentSessionsEvent::Follow(id.clone(), None));
        cx.notify();
        on
    }

    /// Looks, off the UI thread, for the session's checkpoints whose commit
    /// no longer exists (`064` R9); once per session.
    fn check_checkpoints(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        if session.missing_checkpoints.is_some() {
            return;
        }
        session.missing_checkpoints = Some(HashSet::new());
        let ids: Vec<String> = session
            .conversation
            .entries()
            .iter()
            .filter_map(|e| match e {
                Entry::User {
                    checkpoint: Some(c),
                    ..
                } => Some(c.id.clone()),
                _ => None,
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        let dir = session.info.workdir.dir().to_path_buf();
        let folder = session.info.folder.clone();
        let task = cx.background_executor().spawn(async move {
            ids.into_iter()
                .filter(|c| {
                    coris_git::checkpoint::find(&dir, c)
                        .or_else(|| coris_git::checkpoint::find(&folder, c))
                        .is_none()
                })
                .collect::<HashSet<String>>()
        });
        let id = id.clone();
        cx.spawn(async move |this, cx| {
            let missing = task.await;
            if missing.is_empty() {
                return;
            }
            this.update(cx, |this, cx| {
                if let Some(session) = this.session_mut(&id) {
                    session.missing_checkpoints = Some(missing);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Makes `id` the selected session as it is: a pane of the split may
    /// show a closed or removed session, or none (`011`).
    pub fn set_selected(&mut self, id: Option<SessionId>, cx: &mut Context<Self>) {
        self.selected = id;
        cx.notify();
    }

    /// The newest session in the sidebar, to select when the selected one
    /// leaves it.
    pub(crate) fn last_open(&self) -> Option<SessionId> {
        self.sessions
            .iter()
            .rev()
            .find(|s| !s.info.closed)
            .map(|s| s.info.id.clone())
    }

    /// Titles of the sessions with a turn in progress or still starting,
    /// for the Sessions header's running count (`027` US9).
    pub fn running_titles(&self) -> Vec<&str> {
        self.sessions
            .iter()
            .filter(|s| s.info.state.is_live_turn() || s.info.state == SessionState::Starting)
            .map(|s| s.info.title.as_str())
            .collect()
    }

    /// Sessions whose agent process runs and has not ended, for the quit
    /// confirmation.
    pub fn live_count(&self) -> usize {
        self.sessions
            .iter()
            .filter(|s| s.info.connected && !s.info.state.is_ended())
            .filter(|s| s.info.run_mode == RunMode::Chat)
            .count()
    }

    /// The background tasks that run, of all sessions.
    pub fn task_count(&self) -> usize {
        self.sessions.iter().map(|s| s.tasks.running_count()).sum()
    }

    /// The background tasks that stop when these sessions end, for the
    /// question about it (`073` FR-006).
    pub fn ending_tasks(&self, ids: &[SessionId]) -> Option<coris_agent::EndingTasks> {
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| self.session(id))
            .flat_map(|s| s.tasks.running())
            .map(|task| task.name.clone())
            .collect();
        coris_agent::ending(&names)
    }

    /// Coris goes: what the sessions' tasks read when they are shown again.
    fn tasks_end_with_coris(&mut self) {
        for session in &mut self.sessions {
            session
                .tasks
                .close(coris_agent::End::CorisClosed, now_millis());
        }
    }

    /// Sessions waiting for the user, oldest request first (`027` US9).
    pub fn waiting(&self) -> Vec<&SessionId> {
        let mut waiting: Vec<_> = self
            .sessions
            .iter()
            .filter_map(|s| {
                let request = s.pending_request().map(|r| r.id);
                let question = s.pending_question().map(|q| q.id);
                let call = self.waiting_call(&s.info.id).map(|c| c.step.id);
                request
                    .into_iter()
                    .chain(question)
                    .chain(call)
                    .min()
                    .map(|r| (r, &s.info.id))
            })
            .collect();
        waiting.sort_by_key(|(request, _)| *request);
        let mut waiting: Vec<&SessionId> = waiting.into_iter().map(|(_, id)| id).collect();
        // Then those whose folder brings something new (`091`), and those
        // whose pull request needs the user (`074`).
        let asked = self.sessions.iter().filter(|s| s.asked.is_some());
        let pulls = asked.chain(self.sessions.iter().filter(|s| s.pull_waits));
        for id in pulls.map(|s| &s.info.id) {
            if !waiting.contains(&id) {
                waiting.push(id);
            }
        }
        waiting
    }

    /// The waiting session after `current` in [`Self::waiting`] order,
    /// wrapping; the first one when `current` is not waiting.
    pub fn next_waiting(&self, current: Option<&SessionId>) -> Option<&SessionId> {
        let waiting = self.waiting();
        let next = current
            .and_then(|c| waiting.iter().position(|id| *id == c))
            .map_or(0, |i| (i + 1) % waiting.len());
        waiting.get(next).copied()
    }

    /// Starts a session: its agent's process on first use, then
    /// `session/new` and the task as the first prompt. A terminal session
    /// only gets its row; the window opens the terminal.
    pub fn start(
        &mut self,
        start: StartSession,
        composer: Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) -> Result<SessionId, String> {
        let entry = self
            .registry
            .get(&start.agent_id)
            .ok_or_else(|| format!("unknown agent: {}", start.agent_id))?
            .clone();
        let id = SessionId::new();
        let dir = start.workdir.dir();
        // Then it opens with its first message (`091` FR-008).
        let asks = self.would_ask(&entry.definition.id, &start.folder, dir, &start.folders);
        let opens = start.run_mode == RunMode::Chat && !asks;
        let part = start.part;
        let title = match &part {
            Some(part) => part.title.clone(),
            None => title_of(&start.task),
        };
        let info = SessionInfo {
            id: id.clone(),
            agent_id: entry.definition.id.clone(),
            agent_name: entry.definition.name.clone(),
            folder: start.folder.clone(),
            workdir: start.workdir.clone(),
            extra_folders: start.folders.clone(),
            run_mode: start.run_mode,
            title,
            created_at: now_millis(),
            state: match start.run_mode {
                RunMode::Chat if asks => SessionState::Idle,
                RunMode::Chat => SessionState::Starting,
                RunMode::Terminal => SessionState::Running,
            },
            connected: opens,
            agent_session_id: None,
            in_terminal: false,
            remote_control: None,
            changes: Default::default(),
            title_set_by_user: part.is_some(),
            read_only: false,
            done: false,
            queue: Default::default(),
            follow: false,
            caps: Default::default(),
            mcp: Vec::new(),
            parent: None,
            attempt: start.attempt.clone(),
            pull_request: None,
            split: None,
            mode: part.as_ref().map(|p| p.mode),
            part: part.as_ref().map(|p| p.of.clone()),
            modes: Default::default(),
            config: Vec::new(),
            usage: Default::default(),
            last_turn_ended_at: None,
            closed: false,
            commands: Vec::new(),
        };
        if opens {
            self.process_for(&entry.definition.id, &start.folder, dir, cx)?;
        }
        let mut view = SessionView::new(info, Vec::new(), composer);
        view.setup = start.setup;
        let holds = view.setup.as_ref().is_some_and(|s| !s.setup.is_done());
        self.sessions.push(view);
        if part.is_none() {
            self.selected = Some(id.clone());
        }
        if !opens && let Some(session) = self.session_mut(&id) {
            session.first_choices = start.choices;
        } else if opens {
            self.send_mcp(&id);
            let left_out = self.send_folders(&id);
            let process = &self.processes[&entry.definition.id].0;
            let dir = start.workdir.dir().to_path_buf();
            process.open_after(id.clone(), dir, None, 0, false, start.choices);
            if let Some(text) = left_out {
                process.tell_folders(&id, text);
            }
            if let Some(session) = self.session(&id) {
                self.send_policy(&session.info);
            }
        }
        if start.run_mode == RunMode::Chat {
            let task = start.task.trim();
            if !task.is_empty() || !start.attachments.is_empty() {
                // Files are read now, as at a Send (`043`).
                let mut attachments = start.attachments;
                for attachment in &mut attachments {
                    coris_agent::read_attachment(attachment);
                }
                let message = OutgoingMessage {
                    attachments,
                    proposed_by: part.map(|p| Box::new(p.of.lead)),
                    ..OutgoingMessage::text(task)
                };
                if holds {
                    // Sent once the worktree is set up (`065` FR-003).
                    if let Some(setup) = self.session_mut(&id).and_then(|s| s.setup.as_mut()) {
                        setup.held.push(message);
                    }
                } else if asks {
                    self.hold(&id, message, cx);
                } else {
                    self.processes[&entry.definition.id].0.prompt(&id, message);
                }
            }
        }
        self.dirty.insert(id.clone());
        cx.notify();
        Ok(id)
    }

    /// Starts the agent's process unless it runs.
    /// A draft shows `agent_id` in `folder`: the agent starts and opens a
    /// session there without a prompt, so its commands and skills are
    /// listed before the first message, and that message starts sooner
    /// (`043`).
    /// `choices` are those made in the draft before.
    pub fn warm_up(
        &mut self,
        agent_id: &str,
        folder: &Path,
        choices: Vec<coris_agent::Choice>,
        cx: &mut Context<Self>,
    ) {
        if self
            .warm
            .as_ref()
            .is_some_and(|w| w.agent_id == agent_id && w.folder == folder)
        {
            return;
        }
        self.cool_down();
        if self.process_for(agent_id, folder, folder, cx).is_err() {
            return;
        }
        let id = SessionId::new();
        let launch = self.hidden_launch(agent_id, folder, folder);
        let with = !launch.restricted;
        self.processes[agent_id].0.set_mcp(&id, launch);
        self.processes[agent_id].0.open_after(
            id.clone(),
            folder.to_path_buf(),
            None,
            0,
            false,
            choices,
        );
        self.warm = Some(Warm {
            agent_id: agent_id.to_owned(),
            folder: folder.to_path_buf(),
            with,
            id,
            state: SessionState::Starting,
            config: None,
        });
    }

    /// The draft is gone: its warm session closes; the agent process stays
    /// for the sessions to come.
    pub fn cool_down(&mut self) {
        if let Some(warm) = self.warm.take()
            && let Some((process, _)) = self.processes.get(&warm.agent_id)
        {
            process.close(&warm.id);
        }
    }

    /// The commands a warm session of `agent_id` in `folder` read.
    pub fn warm_commands(&self, agent_id: &str, folder: &Path) -> &[coris_agent::SlashCommand] {
        self.warm_commands
            .get(&(agent_id.to_owned(), folder.to_path_buf()))
            .map_or(&[], Vec::as_slice)
    }

    /// The process a session in `folder` opens in, started in `dir` if none
    /// runs. An error when it still trusts a folder whose settings no longer
    /// count and cannot be replaced yet.
    fn process_for(
        &mut self,
        agent_id: &str,
        folder: &Path,
        dir: &Path,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.replace_outdated(agent_id, folder, dir, cx);
        if !self.knows_trust(agent_id, folder, dir) && !self.may_bring(agent_id, folder, dir) {
            let name = self.registry.get(agent_id).map(|e| &e.definition.name);
            return Err(format!(
                "{} still treats {} as trusted while it works in another session. \
                 Try again when that is done.",
                name.map_or(agent_id, |n| n),
                coris_agent::folders::name(folder),
            ));
        }
        self.ensure_process(agent_id, dir, Some(folder), cx)
    }

    /// `folder`: whose session opens, if one does.
    fn ensure_process(
        &mut self,
        agent_id: &str,
        cwd: &Path,
        folder: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self
            .processes
            .get(agent_id)
            .is_some_and(|(p, _)| p.is_running())
        {
            return Ok(());
        }
        self.processes.remove(agent_id);
        let trust = match agent_id {
            CODEX => self.codex_trust(folder.map(|folder| (folder, cwd))),
            _ => BTreeMap::new(),
        };
        let entry = self
            .registry
            .get(agent_id)
            .ok_or_else(|| format!("unknown agent: {agent_id}"))?;
        let program = entry
            .acp()
            .map(|acp| (acp.program.clone(), entry.definition.env.clone()));
        let (process, events) = match &self.starter {
            Starter::Real => {
                let command = entry
                    .acp()
                    .ok_or_else(|| format!("{} has no ACP adapter", entry.definition.name))?
                    .clone();
                AgentProcess::start(Spawn {
                    agent: entry.definition.clone(),
                    command,
                    env: self.env.clone(),
                    cwd: cwd.to_path_buf(),
                    suggestions: self.suggest,
                    trust: trust.clone(),
                })
            }
            #[cfg(test)]
            Starter::Fake(script) => AgentProcess::in_process(
                entry.definition.clone(),
                script(&entry.definition),
                self.suggest,
            ),
        };
        #[cfg(test)]
        {
            self.started_in = Some(cwd.to_path_buf());
        }
        self.generation += 1;
        let generation = self.generation;
        self.processes
            .insert(agent_id.to_owned(), (process, generation));
        match program {
            Some(program) => self.programs.insert(agent_id.to_owned(), program),
            None => self.programs.remove(agent_id),
        };
        self.told.insert(agent_id.to_owned(), trust);
        // The process this one replaces may have run an older adapter.
        crate::adapter_updates::sweep_later(cx);
        self.pump(agent_id.to_owned(), generation, events, cx);
        Ok(())
    }

    /// Drains a process's events on the foreground, a batch per wake-up so
    /// a burst of chunks costs one frame.
    fn pump(
        &self,
        agent: String,
        generation: u64,
        mut events: UnboundedReceiver<AgentEvent>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while let Some(first) = events.next().await {
                let mut batch = vec![first];
                while let Ok(event) = events.try_recv() {
                    batch.push(event);
                }
                let alive = this.update(cx, |this, cx| {
                    let output = batch.iter().all(is_task_output);
                    for event in batch {
                        this.on_event(&agent, generation, event, cx);
                    }
                    if output {
                        this.redraw_tasks_soon(cx);
                    } else {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
            let process = (this.entity_id(), generation);
            cx.update(|cx| crate::windows::AgentAccount::ended(&agent, process, cx));
        })
        .detach();
    }

    /// A task may write thousands of lines a second: its output is drawn at
    /// most ten times a second (`073` FR-008).
    fn redraw_tasks_soon(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.task_redraw, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TASK_REDRAW).await;
            this.update(cx, |this, cx| {
                this.task_redraw = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The time of a running task is on screen.
    pub(crate) fn count_task_time(&self) {
        self.task_clock.set(true);
    }

    /// A second passed: whether something shown or to be saved changed with
    /// it.
    fn tick(&mut self) -> bool {
        let mut tick = self.task_clock.take();
        for s in &self.sessions {
            if s.running_since.is_some() {
                s.redraw_status();
                tick = true;
            }
            // Output waits for its turn to be saved, also of a task that
            // writes no more.
            if s.tasks.has_unsaved() && self.dirty.insert(s.info.id.clone()) {
                tick = true;
            }
        }
        tick
    }

    pub(crate) fn on_event(
        &mut self,
        agent: &str,
        generation: u64,
        event: AgentEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            AgentEvent::Process(event) => {
                let current = self
                    .processes
                    .get(agent)
                    .is_some_and(|(_, g)| *g == generation);
                if !current {
                    return;
                }
                match event {
                    ProcessEvent::Starting => {}
                    ProcessEvent::Ready => {
                        self.still_starting.remove(agent);
                        cx.emit(AgentSessionsEvent::ProcessReady);
                    }
                    ProcessEvent::StillStarting => {
                        self.still_starting.insert(agent.to_owned());
                    }
                    ProcessEvent::Stopped { .. } | ProcessEvent::Crashed { .. } => {
                        let reason = match &event {
                            ProcessEvent::Crashed { reason, .. } => Some(reason.as_str()),
                            _ => None,
                        };
                        self.login_interrupted(agent, reason, cx);
                        self.still_starting.remove(agent);
                        self.processes.remove(agent);
                        crate::adapter_updates::sweep_later(cx);
                    }
                }
            }
            AgentEvent::Session { session, event } => {
                // A replaced process lets go of a session that may be open
                // in the new one.
                let replaced = self
                    .processes
                    .get(agent)
                    .is_some_and(|(_, g)| *g != generation);
                if replaced && matches!(event, SessionEvent::Connected(false)) {
                    return;
                }
                self.on_session_event(agent, &session, event, cx)
            }
            AgentEvent::Listed { cwd, sessions } => {
                self.listed.insert((agent.to_owned(), cwd), sessions);
            }
            AgentEvent::Quota(pools) => {
                // Shared by every window: the quota is the agent's (`036` R7).
                cx.default_global::<crate::windows::AgentQuota>()
                    .0
                    .insert(agent.to_owned(), (pools, now_millis()));
                cx.refresh_windows();
            }
            event => self.account_event(agent, generation, event, cx),
        }
    }

    fn on_session_event(
        &mut self,
        agent: &str,
        id: &SessionId,
        event: SessionEvent,
        cx: &mut Context<Self>,
    ) {
        if self.draft_event(id, &event, cx)
            || self.side_event(id, &event)
            || self.resolver_event(id, &event, cx)
        {
            return;
        }
        let event = match event {
            SessionEvent::McpInit(init) => return self.mcp_init(id, init, cx),
            SessionEvent::SessionCall {
                request,
                tool_call,
                asked,
            } => return self.session_call(id, request, tool_call, asked, cx),
            SessionEvent::CallGone(request) => {
                self.call_gone(id, request);
                return cx.notify();
            }
            event => event,
        };
        let turn_over = matches!(&event, SessionEvent::State(state) if !state.is_live_turn());
        if self.warm.as_ref().is_some_and(|w| w.id == *id) {
            return self.warm_event(event, cx);
        }
        let heard = match &event {
            SessionEvent::Conversation(changes) => between::Heard::of(changes),
            _ => Vec::new(),
        };
        // A side chat stays out of alerts and saving (`029` R2).
        let side = self.is_side(id);
        // Only a listed session holds a suggestion (`059` R8).
        let suggests = self.suggest && !side && !self.resolvers.contains_key(id);
        let selected = side || self.selected.as_ref() == Some(id);
        let chosen = self.selected.as_ref() == Some(id);
        // A running turn is saved as it goes (`070` FR-003).
        if matches!(
            event,
            SessionEvent::Conversation(_)
                | SessionEvent::FileChanged { .. }
                | SessionEvent::Usage(_)
                | SessionEvent::Modes(_)
                | SessionEvent::Config(_)
        ) {
            self.dirty.insert(id.clone());
        }
        let Some(session) = self
            .sessions
            .iter_mut()
            .find(|s| s.info.id == *id)
            .or_else(|| {
                self.side
                    .values_mut()
                    .map(|s| &mut s.view)
                    .find(|v| v.info.id == *id)
            })
            .or_else(|| self.resolvers.get_mut(id).map(|r| &mut r.view))
        else {
            return;
        };
        match event {
            SessionEvent::State(state) => {
                // Work started, whatever started it: the suggestion ends
                // (`059` US3.1).
                if state.is_live_turn() && !session.info.state.is_live_turn() {
                    session.suggestion.spend();
                }
                if state.is_live_turn() && session.running_since.is_none() {
                    session.running_since = Some(Instant::now());
                } else if !state.is_live_turn() {
                    session.running_since = None;
                }
                session.redraw_status();
                let turn_ended = session.info.state.is_live_turn() && !state.is_live_turn();
                if turn_ended || state.is_ended() {
                    self.dirty.insert(id.clone());
                }
                let prev = std::mem::replace(&mut session.info.state, state.clone());
                if prev.is_live_turn() && !state.is_live_turn() && session.cut_waiting.is_some() {
                    self.send_waiting_cut(id);
                }
                if !side {
                    cx.emit(AgentSessionsEvent::StateChanged {
                        id: id.clone(),
                        prev,
                        next: state,
                    });
                }
                self.close_after_trust_change(id, cx);
            }
            SessionEvent::Connected(connected) => {
                session.info.connected = connected;
                if !connected {
                    session.info.remote_control = None;
                    // Nothing is left to wait for: the next opening tells.
                    if let Some(folders) = session.folders_waiting.take() {
                        session.info.extra_folders = folders;
                    }
                }
            }
            SessionEvent::RemoteControl(remote) => session.info.remote_control = remote,
            SessionEvent::Conversation(changes) => {
                // The agent's place, for following (`030` R2).
                let roots = session.info.roots();
                let place = changes.iter().rev().find_map(|(_, e)| match e {
                    Entry::Tool(call) => coris_agent::follow::target(call, &roots),
                    _ => None,
                });
                if let Some(place) = place
                    && session.info.follow
                {
                    session.follow.report(place);
                    let due = chosen
                        .then(|| session.follow.due(std::time::Instant::now()))
                        .flatten();
                    cx.emit(AgentSessionsEvent::Follow(id.clone(), due));
                }
                let always = session.allowed_always(&changes);
                let question = SessionView::asks_question(&changes);
                let reviewed = changes
                    .iter()
                    .any(|(_, e)| matches!(e, Entry::CodeReview(_)));
                let steered: Vec<coris_agent::FindingRef> = changes
                    .iter()
                    .filter_map(|(change, e)| match (change, e) {
                        (
                            Change::Appended(_),
                            Entry::User {
                                message,
                                steered: true,
                                ..
                            },
                        ) => Some(message.findings.iter().map(|f| f.finding.clone())),
                        _ => None,
                    })
                    .flatten()
                    .collect();
                if !steered.is_empty() {
                    session.steer_fix(steered);
                }
                let silent = changes.iter().rev().find_map(|(_, e)| match e {
                    Entry::Tool(call) => coris_agent::mcp::browser::refused_port(call),
                    _ => None,
                });
                let asked = session.mirror(changes);
                if reviewed {
                    session.reviews_changed();
                    cx.emit(AgentSessionsEvent::Reviewed(id.clone()));
                }
                if question {
                    cx.emit(AgentSessionsEvent::QuestionAsked(id.clone()));
                }
                if asked && !selected {
                    cx.emit(AgentSessionsEvent::PermissionElsewhere(id.clone()));
                }
                for command in always {
                    cx.emit(AgentSessionsEvent::AllowedAlways {
                        folder: session.info.folder.clone(),
                        command,
                    });
                }
                if let Some(port) = silent {
                    self.app_silent(id, port);
                }
            }
            SessionEvent::Caps(caps) => {
                session.info.caps = caps;
                self.folder_caps(id, caps);
            }
            SessionEvent::Folders(folders) => {
                session.info.extra_folders = folders;
                self.dirty.insert(id.clone());
                self.folders_changed(id);
            }
            SessionEvent::FoldersWaiting(waiting) => {
                session.folders_waiting = waiting;
                self.folders_changed(id);
            }
            SessionEvent::Accepted => {
                if let Some(row) = session.sending_row() {
                    session.info.queue.sent(row);
                    self.dirty.insert(id.clone());
                }
            }
            SessionEvent::SendFailed { .. } => {
                session.unsent_fix();
                if let Some(row) = session.sending_row() {
                    session.info.queue.send_failed(row);
                    self.dirty.insert(id.clone());
                }
            }
            SessionEvent::ChoiceRefused { choice, reason } => {
                session.refused = Some(Refused {
                    name: choice.name,
                    reason,
                    unsent: false,
                });
            }
            SessionEvent::Unsent(message) => self.unsent(id, message, cx),
            SessionEvent::SteerFellBack | SessionEvent::Forked { .. } | SessionEvent::Cleared => {}
            SessionEvent::CheckpointFailed(reason) => {
                if !side {
                    cx.emit(AgentSessionsEvent::Notice {
                        error: false,
                        text: format!("No checkpoint was saved for this message: {reason}"),
                    });
                }
            }
            SessionEvent::Cut(result) => {
                self.dirty.insert(id.clone());
                self.on_cut(id, result, cx);
            }
            SessionEvent::TurnEnded(outcome) => {
                // For the cache clock (`027` FR-030), however the turn ended.
                session.info.last_turn_ended_at = Some(now_millis());
                session.follow.end_turn();
                cx.emit(AgentSessionsEvent::Follow(id.clone(), None));
                if let Some(on) = &mut session.fixing {
                    on.end_turn(outcome == coris_agent::TurnOutcome::Stopped);
                }
                let next = session.info.queue.after_turn(outcome);
                if next.is_none() && !side {
                    cx.emit(AgentSessionsEvent::Turn {
                        id: id.clone(),
                        turn: session.turn,
                        end: Some(outcome),
                    });
                }
                self.dirty.insert(id.clone());
                self.part_ended(id, outcome);
                if let Some(row) = next {
                    self.send_queued(id, row.message, cx);
                }
            }
            SessionEvent::Modes(modes) => session.info.modes = modes,
            SessionEvent::Config(config) => session.info.config = config,
            SessionEvent::FileReadRequested { request, path } => {
                cx.emit(AgentSessionsEvent::Read {
                    agent: agent.to_owned(),
                    request,
                    path,
                });
            }
            SessionEvent::FileWriteRequested {
                request,
                path,
                text,
            } => {
                cx.emit(AgentSessionsEvent::Write {
                    agent: agent.to_owned(),
                    request,
                    path,
                    text,
                });
            }
            SessionEvent::FileChanged {
                turn,
                path,
                before,
                after,
                source,
            } => {
                session
                    .review
                    .record(turn, &path, before.as_deref(), after.as_deref(), source);
                session.info.changes = session.review.tally();
                cx.emit(AgentSessionsEvent::FileChanged(path));
            }
            SessionEvent::Usage(usage) => {
                let mine = &mut session.info.usage;
                if usage.context.is_some() {
                    mine.context = usage.context;
                }
                if usage.tokens.is_some() {
                    mine.tokens = usage.tokens;
                }
                if usage.last_turn.is_some() {
                    mine.last_turn = usage.last_turn;
                    mine.session_tokens = usage.session_tokens;
                }
                if usage.cost.is_some() {
                    mine.cost = usage.cost;
                }
                if usage.spent.is_some() {
                    mine.spent = usage.spent;
                }
            }
            SessionEvent::AgentSessionId(agent_id) => {
                session.info.agent_session_id = Some(agent_id);
                self.dirty.insert(id.clone());
            }
            SessionEvent::Title(title) => {
                // A name the user chose is kept (FR-013).
                if !session.info.title_set_by_user {
                    session.info.title = title;
                    self.dirty.insert(id.clone());
                }
            }
            SessionEvent::Commands(commands) => {
                session.info.commands = commands;
                self.dirty.insert(id.clone());
            }
            SessionEvent::Task(change) => {
                if session.task_changed(change) && session.tasks.has_unsaved() {
                    self.dirty.insert(id.clone());
                }
            }
            SessionEvent::Suggestion(text) => {
                if suggests {
                    let queued = !session.info.queue.is_empty();
                    session.suggestion.arrive(text, queued);
                    cx.emit(AgentSessionsEvent::SuggestionChanged(id.clone()));
                    cx.notify();
                }
            }
            // Taken before this match.
            SessionEvent::McpInit(_)
            | SessionEvent::SessionCall { .. }
            | SessionEvent::CallGone(_) => {}
            SessionEvent::McpNotice(notice) => session.mcp.notices.push(notice),
            // Changes stay undecided across turns until the user decides
            // (`030`, replacing `027` US3a.7).
            SessionEvent::TurnStarted(turn) => {
                session.turn = turn;
                session.begin_fix(turn);
                if !side {
                    cx.emit(AgentSessionsEvent::Turn {
                        id: id.clone(),
                        turn,
                        end: None,
                    });
                }
            }
            SessionEvent::FixEnded {
                turn,
                differs,
                last,
            } => {
                session.end_fix(turn, differs, last);
                self.dirty.insert(id.clone());
            }
            SessionEvent::Ended { reason: None } if session.let_go => session.let_go = false,
            SessionEvent::Ended { reason } => {
                let next = match reason {
                    Some(reason) => SessionState::Failed { reason },
                    None => SessionState::Done,
                };
                let prev = std::mem::replace(&mut session.info.state, next.clone());
                if !side {
                    cx.emit(AgentSessionsEvent::StateChanged {
                        id: id.clone(),
                        prev,
                        next,
                    });
                }
                session.running_since = None;
                session.redraw_status();
                self.dirty.insert(id.clone());
            }
        }
        if side {
            self.dirty.remove(id);
        } else {
            self.heard(id, heard, cx);
        }
        self.mcp_sign_in_tick(id, cx);
        // The popover was opened before the agent said it offers `/mcp`.
        if self
            .session(id)
            .is_some_and(|s| s.menu == Some(crate::composer::ComposerMenu::Mcp))
            && self.mcp_wants_read(id)
        {
            self.mcp_run(id, Vec::new(), cx);
        }
        if turn_over {
            self.mcp_idle(id, cx);
        }
        self.part_moved(id, cx);
    }

    /// Sends the user's text; see [`AgentSessions::send_message`].
    pub fn send(
        &mut self,
        id: &SessionId,
        text: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.send_message(id, text.into(), false, cx)
    }

    /// Sends the user's message. During a turn it steers into the turn when
    /// asked and the agent steers, and waits in the queue otherwise. On an
    /// idle session it shows at once, `Sending`, then goes out: a
    /// disconnected or restored session first reopens the agent's session
    /// (R7).
    /// The one chat session working in `root`, which owns that folder's
    /// diffs for line comments (`030` R13).
    pub fn owner_of(&self, root: &Path) -> Option<SessionId> {
        coris_agent::owner_of(root, self.sessions.iter().map(|s| &s.info))
    }

    pub fn send_message(
        &mut self,
        id: &SessionId,
        message: OutgoingMessage,
        steer: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.send_first_side(id, message.clone(), cx)? {
            return Ok(());
        }
        let Some(session) = self.session_mut(id) else {
            return Err("no such session".into());
        };
        if session.info.in_terminal {
            return Err(CONTINUING_IN_TERMINAL.into());
        }
        session.check = Default::default();
        session.pull_waits &= message.fixing.is_some();
        self.part_works(id);
        let session = self.session_mut(id).expect("looked up above");
        // While the worktree is set up, messages wait (`065` FR-003).
        if let Some(setup) = session.setup.as_mut().filter(|s| !s.setup.is_done()) {
            setup.held.push(message);
            cx.notify();
            return Ok(());
        }
        if session.info.state.is_live_turn() {
            if steer && session.info.caps.steering && session.info.connected {
                let agent = session.info.agent_id.clone();
                self.processes[&agent].0.steer(id, message);
            } else {
                session.info.queue.push(message, QueueKind::AfterTurn);
                self.dirty.insert(id.clone());
            }
            cx.notify();
            return Ok(());
        }
        // One message waits for the session to open; the next for its turn.
        let last = session.conversation.entries().last();
        let waits = matches!(last, Some(Entry::User { state, .. }) if *state == SendState::Sending);
        if session.info.state == SessionState::Starting && waits {
            session.info.queue.push(message, QueueKind::AfterTurn);
            self.dirty.insert(id.clone());
            cx.notify();
            return Ok(());
        }
        let Some(message) = self.hold(id, message, cx) else {
            return Ok(());
        };
        self.reconnect(id, false, cx)?;
        let session = self.session_mut(id).expect("checked by reconnect");
        // Until the agent titles it, a session without a task is named by
        // its first message.
        let retitled =
            message.is_users() && [NEW_SESSION, UNTITLED].contains(&session.info.title.as_str());
        if retitled {
            session.info.title = title_of(&message.text);
        }
        // Drawn before anything else happens (SC-002); the driver's own
        // entry for the message takes this slot.
        session.push_local(Entry::User {
            message: message.clone(),
            state: SendState::Sending,
            at: now_millis(),
            message_id: None,
            fork_cursor: None,
            rewind_cursor: None,
            checkpoint: None,
            steered: false,
            remote: false,
        });
        // Sending brings the transcript back to its end, even when the user
        // had scrolled up, so the message is seen at once.
        session.list.set_follow_mode(FollowMode::Tail);
        session.refused = None;
        // A sent message ends the suggestion for good (`059` FR-005).
        session.suggestion.spend();
        cx.emit(AgentSessionsEvent::SuggestionChanged(id.clone()));
        let agent = session.info.agent_id.clone();
        if retitled {
            self.dirty.insert(id.clone());
        }
        self.processes[&agent].0.prompt(id, message);
        cx.notify();
        Ok(())
    }

    /// Copy on a message or reply: its Markdown goes to the clipboard and
    /// the button shows a check for a moment.
    pub fn copy_entry(&mut self, id: &SessionId, ix: usize, cx: &mut Context<Self>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        let Some(text) = session
            .conversation
            .entries()
            .get(ix)
            .and_then(coris_agent::entry_markdown)
        else {
            return;
        };
        session.copied = Some(ix);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        let id = id.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(crate::theme::COPY_CHECK_MS))
                .await;
            this.update(cx, |this, cx| {
                if let Some(session) = this.session_mut(&id)
                    && session.copied == Some(ix)
                {
                    session.copied = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Attaches files: sized and sniffed now, read at Send.
    pub fn attach_paths(&mut self, id: &SessionId, paths: &[PathBuf], cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(id) {
            for path in paths.iter().filter(|p| p.is_file()) {
                session.next_attachment += 1;
                let attachment = coris_agent::check_file(session.next_attachment, path);
                session.attachments.push(attachment);
            }
            cx.notify();
        }
    }

    /// Attaches what Coris made itself (`074`).
    pub fn attach(
        &mut self,
        id: &SessionId,
        attachments: Vec<coris_agent::Attachment>,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session_mut(id) {
            for mut attachment in attachments {
                session.next_attachment += 1;
                attachment.id = session.next_attachment;
                session.attachments.push(attachment);
            }
            cx.notify();
        }
    }

    /// Attaches an image from the clipboard; its bytes stay in memory.
    pub fn attach_image(
        &mut self,
        id: &SessionId,
        mime: &str,
        bytes: Vec<u8>,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session_mut(id) {
            session.next_attachment += 1;
            let ext = mime.rsplit('/').next().unwrap_or("png");
            let name = format!("image-{}.{ext}", session.next_attachment);
            let attachment =
                coris_agent::check_image(session.next_attachment, &name, mime, bytes.into());
            session.attachments.push(attachment);
            cx.notify();
        }
    }

    /// A press on the chip of an attached text shows what will be sent, or
    /// hides it (`074` US2.3).
    pub fn toggle_attached_text(
        &mut self,
        id: &SessionId,
        attachment: u32,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session_mut(id) {
            let open = session.attached_text == Some(attachment);
            session.attached_text = (!open).then_some(attachment);
            cx.notify();
        }
    }

    pub fn remove_attachment(&mut self, id: &SessionId, attachment: u32, cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(id) {
            session.attachments.retain(|a| a.id != attachment);
            cx.notify();
        }
    }

    pub fn open_selection_menu(
        &mut self,
        id: &SessionId,
        menu: SelectionMenu,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session_mut(id) {
            session.selection_menu = Some(menu);
            cx.notify();
        }
    }

    /// Remembers a left press in the transcript; nothing redraws.
    pub fn press_selection(&mut self, id: &SessionId, at: gpui_kit::Point<gpui_kit::Pixels>) {
        if let Some(session) = self.session_mut(id) {
            session.selection_press = Some(at);
        }
    }

    pub fn close_selection_menu(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(id)
            && session.selection_menu.take().is_some()
        {
            cx.notify();
        }
    }

    /// Sends a failed message again (Retry).
    pub fn retry(&mut self, id: &SessionId, entry: usize, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        let Some(Entry::User {
            message,
            state: SendState::Failed { .. },
            ..
        }) = session.conversation.entries().get(entry).cloned()
        else {
            return;
        };
        if session.info.state.is_live_turn() {
            return;
        }
        // A side chat whose fork failed forks again (`029` edge cases).
        if self.is_side(id) && session.info.agent_session_id.is_none() {
            if let Some(session) = self.session_mut(id) {
                session.set_user_state(entry, SendState::Sending);
            }
            if let Some(main) = self.main_of(id) {
                self.fork_side_again(&main, message);
            }
            cx.notify();
            return;
        }
        if self.hold_retry(id, entry, cx) || self.reconnect(id, false, cx).is_err() {
            return;
        }
        self.part_works(id);
        let session = self.session_mut(id).expect("checked by reconnect");
        session.set_user_state(entry, SendState::Sending);
        let agent = session.info.agent_id.clone();
        self.processes[&agent].0.prompt(id, message);
        cx.notify();
    }

    /// Takes a queue row out; the row goes out as a steer when asked and the
    /// turn runs.
    pub fn queue_remove(&mut self, id: &SessionId, row: u32, cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(id) {
            let title = session.info.title.clone();
            let mut rows = session.info.queue.rows().iter();
            let gone = rows.find(|r| r.id == row).cloned();
            session.info.queue.remove(row);
            self.dirty.insert(id.clone());
            self.results_removed(id, gone.as_slice());
            self.not_read(&title, gone.into_iter().collect(), &Why::Removed);
            cx.notify();
        }
    }

    pub fn queue_move(&mut self, id: &SessionId, row: u32, to: usize, cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(id) {
            session.info.queue.move_to(row, to);
            self.dirty.insert(id.clone());
            cx.notify();
        }
    }

    /// Switches a row between "After this turn" and "Steer: next step". A
    /// row switched to steer during a turn goes into the turn at once.
    pub fn queue_set_kind(
        &mut self,
        id: &SessionId,
        row: u32,
        kind: QueueKind,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        if kind == QueueKind::Steer && !session.info.caps.steering {
            return;
        }
        session.info.queue.set_kind(row, kind);
        let steer_now =
            kind == QueueKind::Steer && session.info.state.is_live_turn() && session.info.connected;
        let message = session
            .info
            .queue
            .rows()
            .iter()
            .find(|r| r.id == row)
            .map(|r| r.message.clone());
        if let (true, Some(message)) = (steer_now, message) {
            session.info.queue.remove(row);
            let agent = session.info.agent_id.clone();
            self.processes[&agent].0.steer(id, message);
        }
        self.dirty.insert(id.clone());
        cx.notify();
    }

    /// "Resume queue": on an idle session the first row goes out now.
    pub fn resume_queue(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        if session.info.state.is_live_turn() {
            session.info.queue.unpause();
        } else if let Some(row) = session.info.queue.resume() {
            self.send_queued(id, row.message, cx);
        }
        self.dirty.insert(id.clone());
        cx.notify();
    }

    /// A queue row goes out as a prompt: the driver's own entry is its
    /// first sign in the chat.
    fn send_queued(&mut self, id: &SessionId, message: OutgoingMessage, cx: &mut Context<Self>) {
        self.part_works(id);
        if self.hold_queue(id, cx) {
            return;
        }
        if let Some(s) = self.session_mut(id) {
            s.suggestion.spend();
        }
        if self.reconnect(id, false, cx).is_ok() {
            let agent = self.session(id).map(|s| s.info.agent_id.clone());
            if let Some(agent) = agent {
                self.processes[&agent].0.prompt(id, message);
            }
        }
    }

    /// Reopens the agent's session when it is not open: after a restore, a
    /// crash, an idle stop or an end (`force` reopens even an open one).
    pub fn reconnect(
        &mut self,
        id: &SessionId,
        force: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(session) = self.session(id) else {
            return Err("no such session".into());
        };
        if session.info.run_mode != RunMode::Chat {
            return Err("this session runs in a terminal".into());
        }
        if session.info.in_terminal {
            return Err(CONTINUING_IN_TERMINAL.into());
        }
        let agent = session.info.agent_id.clone();
        let dir = session.info.workdir.dir().to_path_buf();
        if !dir.is_dir() {
            return Err("worktree removed".into());
        }
        let folder = session.info.folder.clone();
        self.close_after_trust_change(id, cx);
        let session = self.session(id).expect("looked up above");
        let needs_open = force
            || !session.info.connected
            || session.info.state.is_ended()
            || !self.processes.contains_key(&agent);
        if needs_open {
            self.process_for(&agent, &folder, &dir, cx)?;
            let session = self.session_mut(id).expect("looked up above");
            session.rebase();
            // Used again: back to its folder group (`027` US8.5).
            let was_done = std::mem::take(&mut session.info.done);
            session.info.connected = true;
            session.info.state = SessionState::Starting;
            let resume = session.info.agent_session_id.clone();
            let turn = session.turn;
            // A session Coris has no copy of shows the agent's replay.
            let replay = resume.is_some() && session.conversation.entries().is_empty();
            // The agent may be back at its defaults (`085` R4).
            let choices = match std::mem::take(&mut session.first_choices) {
                first if first.is_empty() => coris_agent::kept_choices(&session.info.config),
                first => first,
            };
            self.send_mcp(id);
            let left_out = self.send_folders(id);
            let process = &self.processes[&agent].0;
            if let Some(first) = self.session(id).and_then(|s| s.prompt_of_part()) {
                process.hide_prompt(first);
            }
            process.open_after(id.clone(), dir, resume, turn, replay, choices);
            if let Some(text) = left_out {
                process.tell_folders(id, text);
            }
            if was_done {
                self.dirty.insert(id.clone());
            }
            if let Some(session) = self.session(id) {
                self.send_policy(&session.info);
            }
            cx.notify();
        }
        Ok(())
    }

    /// Gives the session to its agent's CLI (`012` R2): the chat sends
    /// nothing until [`release_cli`](Self::release_cli).
    pub fn hand_off_to_cli(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        session.info.in_terminal = true;
        let agent = session.info.agent_id.clone();
        if let Some((process, _)) = self.processes.get(&agent) {
            process.hand_off(id);
        }
        if let Some(session) = self.session_mut(id) {
            session.info.connected = false;
        }
        cx.notify();
    }

    /// The session's CLI ended (`012` R3): the chat opens the agent's
    /// session again and adds the turns the CLI made. Nothing happens for a
    /// session that was not handed off.
    pub fn release_cli(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        if !std::mem::take(&mut session.info.in_terminal) {
            return;
        }
        let agent = session.info.agent_id.clone();
        let dir = session.info.workdir.dir().to_path_buf();
        let folder = session.info.folder.clone();
        let Some(resume) = session.info.agent_session_id.clone() else {
            cx.notify();
            return;
        };
        if self.process_for(&agent, &folder, &dir, cx).is_err() {
            cx.notify();
            return;
        }
        let session = self.session_mut(id).expect("looked up above");
        session.rebase();
        session.info.connected = true;
        session.info.state = SessionState::Starting;
        let turn = session.turn;
        let users = session
            .conversation
            .entries()
            .iter()
            .filter(|e| matches!(e, Entry::User { .. }))
            .count();
        self.send_mcp(id);
        self.processes[&agent]
            .0
            .reload(id.clone(), dir, resume, turn, users);
        if let Some(session) = self.session(id) {
            self.send_policy(&session.info);
        }
        // Results may have waited for it (`090`).
        self.results_due(id, cx);
        cx.notify();
    }

    /// Asks every running agent for its sessions in `folders`; the answers
    /// arrive as [`AgentEvent::Listed`]. No process is started (FR-020).
    pub fn request_listings(&self, folders: &[PathBuf]) {
        for (process, _) in self.processes.values() {
            if process.is_running() {
                for folder in folders {
                    process.list_sessions(folder.clone());
                }
            }
        }
    }

    /// Asks a running agent for its quota again; no process is started.
    pub fn refresh_quota(&self, agent_id: &str) {
        if let Some((process, _)) = self.processes.get(agent_id)
            && process.is_running()
        {
            process.refresh_quota();
        }
    }

    /// The sessions with `agent` that are in a turn.
    fn working_with(&self, agent: &str) -> usize {
        let of = |s: &&SessionView| s.info.agent_id == agent && s.info.state.is_live_turn();
        self.sessions.iter().filter(of).count()
    }

    /// The agent's process is running.
    pub fn is_running(&self, agent_id: &str) -> bool {
        self.processes
            .get(agent_id)
            .is_some_and(|(p, _)| p.is_running())
    }

    /// The sessions agents listed that Coris does not have yet, as
    /// `(agent id, folder, session)`.
    pub fn listed(&self) -> Vec<(String, PathBuf, ListedSession)> {
        let known: BTreeSet<(&str, &str)> = self
            .sessions
            .iter()
            .chain(self.side.values().map(|s| &s.view))
            .filter_map(|s| {
                Some((
                    s.info.agent_id.as_str(),
                    s.info.agent_session_id.as_deref()?,
                ))
            })
            .collect();
        self.listed
            .iter()
            .flat_map(|((agent, folder), sessions)| {
                sessions
                    .iter()
                    .filter(|l| {
                        !known.contains(&(agent.as_str(), l.agent_session_id.as_str()))
                            && !self.hidden_forks.contains(&l.agent_session_id)
                    })
                    .map(|l| (agent.clone(), folder.clone(), l.clone()))
            })
            .collect()
    }

    /// Makes a session an agent listed into a Coris session under `folder`,
    /// selects it and opens it with its agent (US7.7).
    pub fn import(
        &mut self,
        agent_id: &str,
        folder: PathBuf,
        listed: ListedSession,
        composer: Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) -> Result<SessionId, String> {
        let agent_name = self
            .registry
            .get(agent_id)
            .ok_or_else(|| format!("unknown agent: {agent_id}"))?
            .definition
            .name
            .clone();
        let id = SessionId::new();
        let info = SessionInfo {
            id: id.clone(),
            agent_id: agent_id.to_owned(),
            agent_name,
            folder,
            workdir: SessionWorkdir::Project(listed.cwd),
            extra_folders: Vec::new(),
            run_mode: RunMode::Chat,
            title: listed.title.unwrap_or_else(|| UNTITLED.to_owned()),
            created_at: listed.updated_at.unwrap_or_else(now_millis),
            state: SessionState::Done,
            connected: false,
            agent_session_id: Some(listed.agent_session_id),
            in_terminal: false,
            remote_control: None,
            changes: Default::default(),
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
            modes: Default::default(),
            config: Vec::new(),
            usage: Default::default(),
            last_turn_ended_at: None,
            closed: false,
            commands: Vec::new(),
        };
        self.sessions
            .push(SessionView::new(info, Vec::new(), composer));
        self.selected = Some(id.clone());
        self.dirty.insert(id.clone());
        self.reconnect(&id, false, cx)?;
        cx.notify();
        Ok(id)
    }

    pub(crate) fn process_of(&self, id: &SessionId) -> Option<&AgentProcess> {
        let session = self.session(id)?;
        self.processes.get(&session.info.agent_id).map(|(p, _)| p)
    }

    /// Stop: `session/cancel` (US5.1).
    pub fn cancel(&self, id: &SessionId) {
        if let Some(process) = self.process_of(id) {
            process.cancel(id);
        }
    }

    /// Stops sub-agent `child`, or (`None`) every running one; the driver
    /// stops the turn when the agent cannot stop them alone (`049` US2).
    pub fn stop_subagent(&self, id: &SessionId, child: Option<&str>) {
        if let Some(process) = self.process_of(id) {
            match child {
                Some(child) => process.stop_subagent(id, child),
                None => process.stop_subagents(id),
            }
        }
    }

    /// Asks the agent to stop one background task (`073` US2).
    pub fn stop_task(&self, id: &SessionId, task: &coris_agent::TaskId) {
        if let Some(process) = self.process_of(id) {
            process.stop_task(id, task);
        }
    }

    /// Folds or opens a sub-agent's block.
    pub fn toggle_subagent(&mut self, id: &SessionId, child: &str, cx: &mut Context<Self>) {
        if let Some(s) = self.session_mut(id) {
            if !s.subagents_toggled.remove(child) {
                s.subagents_toggled.insert(child.to_owned());
            }
            s.remeasure_subagents();
            cx.notify();
        }
    }

    /// Opens a sub-agent's transcript beside the chat (`049` US4).
    pub fn open_subagent(&mut self, id: &SessionId, child: &str, cx: &mut Context<Self>) {
        if let Some(s) = self.session_mut(id) {
            s.subagent_pane = Some(child.to_owned());
            s.menu = None;
            cx.notify();
        }
    }

    /// Closes the sub-agent's transcript; false when none was open.
    pub fn close_subagent(&mut self, id: &SessionId, cx: &mut Context<Self>) -> bool {
        let closed = self
            .session_mut(id)
            .and_then(|s| s.subagent_pane.take())
            .is_some();
        if closed {
            cx.notify();
        }
        closed
    }

    /// Scrolls the session's chat to the end of `turn`, where its changes
    /// are summed up (`034` Open Session).
    pub fn reveal_turn(&mut self, id: &SessionId, turn: u32, cx: &mut Context<Self>) {
        if let Some(s) = self.session_mut(id)
            && let Some(at) = s
                .conversation
                .entries()
                .iter()
                .position(|e| matches!(e, Entry::TurnSummary { turn: t } if *t == turn))
        {
            s.list.scroll_to_reveal_item(at);
            cx.notify();
        }
    }

    /// Scrolls the chat to a tool call: a sub-agent's block (`049` US5), a
    /// background task's card (`073`).
    pub fn reveal_call(&mut self, id: &SessionId, call: &str, cx: &mut Context<Self>) {
        if let Some(s) = self.session_mut(id)
            && let Some(at) = s
                .conversation
                .entries()
                .iter()
                .position(|e| matches!(e, Entry::Tool(t) if t.id == call))
        {
            // A list that follows its end would jump back to it.
            s.list.pause_following_tail();
            s.list.scroll_to_reveal_item(at);
            cx.notify();
        }
    }

    /// The user's decision on a permission request; only the request's own
    /// options are sent (the driver checks again).
    pub fn decide(&self, id: &SessionId, request: RequestId, option: &str) {
        let offered = self
            .session(id)
            .and_then(|s| s.conversation.permission(request))
            .is_some_and(|r| {
                r.state == PermissionState::Pending && r.options.iter().any(|o| o.id == option)
            });
        if offered && let Some(process) = self.process_of(id) {
            process.decide(id, request, Some(option.to_owned()));
        }
    }

    /// "Keep planning": the agent's own choice that refuses, or the request
    /// cancelled when it offers none (`069` R5).
    pub fn refuse_plan(&self, id: &SessionId, request: RequestId) {
        let pending = self
            .session(id)
            .and_then(|s| s.conversation.permission(request))
            .filter(|r| r.state == PermissionState::Pending);
        if let Some(r) = pending
            && let Some(process) = self.process_of(id)
        {
            let refuse = coris_agent::plan::choices(&r.options).refuse;
            process.decide(id, request, refuse);
        }
    }

    /// A message that says what to change (`069` FR-008, FR-009): the plan
    /// that waits is refused and the message is the next one the agent gets.
    /// Without such a plan it is an ordinary message.
    pub fn ask_for_changes(
        &mut self,
        id: &SessionId,
        message: OutgoingMessage,
        steer: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let waiting = self.session(id).and_then(SessionView::plan_request);
        let request = waiting.map(|r| r.id);
        // After "Keep planning" the turn may still be ending.
        let ending = !steer
            && self.session(id).is_some_and(|s| {
                s.info.state.is_live_turn()
                    && s.conversation
                        .entries()
                        .iter()
                        .rev()
                        .take_while(|e| !matches!(e, Entry::User { .. }))
                        .any(|e| {
                            matches!(e, Entry::PlanReview(p)
                                if p.state() == PlanState::ChangesAsked)
                        })
            });
        if request.is_none() && !ending {
            return self.send_message(id, message, steer, cx);
        }
        let Some(session) = self.session_mut(id) else {
            return Err("no such session".into());
        };
        if session.info.in_terminal {
            return Err(CONTINUING_IN_TERMINAL.into());
        }
        // Queued before the answer goes out: a turn that ends at once hands
        // it out.
        session.info.queue.push_next(message);
        session.list.set_follow_mode(FollowMode::Tail);
        self.dirty.insert(id.clone());
        if let Some(request) = request {
            self.refuse_plan(id, request);
        }
        cx.notify();
        Ok(())
    }

    /// Changes the comments on a session's plans; true from `change` saves
    /// them.
    pub fn change_plan_comments(
        &mut self,
        id: &SessionId,
        change: impl FnOnce(&mut coris_agent::PlanComments) -> bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.session_mut(id)
            && change(&mut s.plan_comments)
        {
            self.mark_dirty(id);
        }
        cx.notify();
    }

    /// The question that waits in a session, with its card state.
    pub fn pending_question_of(
        &self,
        id: &SessionId,
    ) -> Option<(&coris_agent::QuestionRequest, &QuestionUi)> {
        let s = self.session(id)?;
        Some((s.pending_question()?, s.question.as_ref()?))
    }

    /// Changes the card's choices; the "Other" text follows the question on
    /// view, and the row is measured again.
    pub fn edit_question(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut coris_agent::QuestionDraft, &[coris_agent::Question]),
    ) {
        let Some(s) = self.session_mut(id) else {
            return;
        };
        let Some((at, request)) = s.conversation.oldest_question() else {
            return;
        };
        let coris_agent::QuestionBody::Questions(questions) = &request.body else {
            return;
        };
        let questions = questions.clone();
        let Some(ui) = s.question.as_mut() else {
            return;
        };
        let text = ui.other.read(cx).value().to_string();
        ui.draft.set_other(&text);
        edit(&mut ui.draft, &questions);
        let shown = ui.draft.other(ui.draft.current).to_owned();
        let other = ui.other.clone();
        s.list.remeasure_items(at..at + 1);
        other.update(cx, |o, cx| o.set_value(shown, window, cx));
        cx.notify();
    }

    /// Opens the Context popover, the composer's one popup, and reads the
    /// context (`048` US2).
    pub fn open_context(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(s) = self.session_mut(id) {
            s.menu = Some(crate::composer::ComposerMenu::Context);
        }
        self.refresh_context(id, cx);
    }

    /// Opens or closes one of the popover's groups.
    pub fn toggle_context_group(
        &mut self,
        id: &SessionId,
        group: ContextGroup,
        cx: &mut Context<Self>,
    ) {
        if let Some(c) = self.session_mut(id).and_then(|s| s.context.as_mut()) {
            match c.open.iter().position(|g| *g == group) {
                Some(at) => {
                    c.open.remove(at);
                }
                None => c.open.push(group),
            }
        }
        cx.notify();
    }

    /// Runs the hidden `/context`. During a turn nothing is sent: the panel
    /// keeps its last report and says so.
    pub fn refresh_context(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let live = self
            .session(id)
            .is_some_and(|s| s.info.state.is_live_turn());
        let answer = if live {
            None
        } else {
            self.process_of(id).map(|p| p.hidden(id, "/context"))
        };
        let Some(s) = self.session_mut(id) else {
            return;
        };
        let state = s.context.get_or_insert(ContextState {
            open: Vec::new(),
            loading: false,
            busy: false,
            result: None,
            at: None,
        });
        let Some(answer) = answer else {
            state.busy = live;
            cx.notify();
            return;
        };
        state.busy = false;
        state.loading = true;
        let id = id.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = answer.await;
            this.update(cx, |this, cx| {
                if let Some(state) = this.session_mut(&id).and_then(|s| s.context.as_mut()) {
                    state.loading = false;
                    match result {
                        Ok(Ok(text)) => {
                            state.result = Some(match coris_agent::context_report(&text) {
                                Ok(report) => ContextResult::Report(report),
                                Err(text) => ContextResult::Text(text),
                            });
                            state.at = Some(now_ms());
                        }
                        Ok(Err(coris_agent::HiddenError::Unsupported)) => {
                            state.result = Some(ContextResult::NotReported);
                        }
                        Ok(Err(coris_agent::HiddenError::Busy)) => state.busy = true,
                        Ok(Err(coris_agent::HiddenError::Failed(why))) => {
                            state.result = Some(ContextResult::Text(why));
                        }
                        Err(_) => {}
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The question's row is measured again (a field changed its errors).
    pub fn question_redraw(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(s) = self.session_mut(id)
            && let Some((at, _)) = s.conversation.oldest_question()
        {
            s.list.remeasure_items(at..at + 1);
        }
        cx.notify();
    }

    /// The form's values: its draft with the text typed in the fields.
    pub fn form_values(
        &self,
        id: &SessionId,
        cx: &gpui_kit::App,
    ) -> Option<coris_agent::FormDraft> {
        let (request, ui) = self.pending_question_of(id)?;
        let coris_agent::QuestionBody::Form(fields) = &request.body else {
            return None;
        };
        let mut draft = ui.form.clone();
        for (key, input) in &ui.fields {
            if let Some(field) = fields.iter().find(|f| f.key == *key) {
                draft.set_text(field, &input.read(cx).value());
            }
        }
        Some(draft)
    }

    /// Changes a non-text field of the form.
    pub fn edit_form(
        &mut self,
        id: &SessionId,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut coris_agent::FormDraft),
    ) {
        if let Some(draft) = self.form_values(id, cx)
            && let Some(ui) = self.session_mut(id).and_then(|s| s.question.as_mut())
        {
            ui.form = draft;
            edit(&mut ui.form);
        }
        self.question_redraw(id, cx);
    }

    /// Send on a form, only while every field is fine.
    pub fn send_form(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(draft) = self.form_values(id, cx) else {
            return;
        };
        let Some((request, _)) = self.pending_question_of(id) else {
            return;
        };
        let coris_agent::QuestionBody::Form(fields) = &request.body else {
            return;
        };
        if !draft.errors(fields).is_empty() {
            return;
        }
        let request = request.id;
        self.reply_question(
            id,
            request,
            coris_agent::QuestionReply::Form(draft.content()),
        );
    }

    /// Decline on a form or link, or on one Coris cannot show.
    pub fn decline_question(&self, id: &SessionId) {
        if let Some(request) = self.session(id).and_then(|s| s.pending_question()) {
            self.reply_question(id, request.id, coris_agent::QuestionReply::Decline);
        }
    }

    /// Sends the card's answers (a skipped question is left out).
    pub fn submit_question(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_question(id, window, cx, |_, _| {});
        let Some((request, ui)) = self.pending_question_of(id) else {
            return;
        };
        let coris_agent::QuestionBody::Questions(questions) = &request.body else {
            return;
        };
        let reply = coris_agent::QuestionReply::Submit(ui.draft.answers(questions));
        let request = request.id;
        self.reply_question(id, request, reply);
    }

    /// Esc, or a message sent instead: the agent is told nothing was chosen.
    pub fn dismiss_questions(&self, id: &SessionId) {
        if let Some(request) = self.session(id).and_then(|s| s.pending_question()) {
            let reply = match request.body {
                coris_agent::QuestionBody::Questions(_) => coris_agent::QuestionReply::Dismiss,
                _ => coris_agent::QuestionReply::Decline,
            };
            self.reply_question(id, request.id, reply);
        }
    }

    pub fn reply_question(
        &self,
        id: &SessionId,
        request: RequestId,
        reply: coris_agent::QuestionReply,
    ) {
        if let Some(process) = self.process_of(id) {
            process.answer(id, request, reply);
        }
    }

    pub fn answer_read(&self, agent: &str, request: RequestId, text: Option<String>) {
        if let Some((process, _)) = self.processes.get(agent) {
            process.answer_read(request, text);
        }
    }

    pub fn answer_write(&self, agent: &str, request: RequestId, written: bool) {
        if let Some((process, _)) = self.processes.get(agent) {
            process.answer_write(request, written);
        }
    }

    /// Switches the session's mode. A session that is not open with the
    /// agent (restored, idle-stopped, crashed) is reopened first, without a
    /// prompt; the driver sends the mode once it is open. The menu shows the
    /// choice at once.
    pub fn set_mode(&mut self, id: &SessionId, mode: &str, cx: &mut Context<Self>) {
        if !self.ready_for_changes(id, cx) {
            return;
        }
        if let Some(s) = self.session_mut(id) {
            s.info.modes.current = Some(mode.to_owned());
        }
        if let Some(process) = self.process_of(id) {
            process.set_mode(id, mode.to_owned());
        }
        cx.notify();
    }

    /// Sets one of the agent's options, reopening the session as
    /// [`Self::set_mode`] does.
    pub fn set_config(
        &mut self,
        id: &SessionId,
        option: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.ready_for_changes(id, cx) {
            return;
        }
        if let Some(s) = self.session_mut(id) {
            s.refused = None;
            if let Some(c) = s.info.config.iter_mut().find(|c| c.id == option) {
                c.current = value.to_owned();
            }
        }
        if let Some(process) = self.process_of(id) {
            process.set_config(id, option.to_owned(), value.to_owned());
        }
        cx.notify();
    }

    /// Opens the session with its agent when it is not open; false when it
    /// cannot be (a terminal session, a removed worktree).
    fn ready_for_changes(&mut self, id: &SessionId, cx: &mut Context<Self>) -> bool {
        let open = self
            .session(id)
            .is_some_and(|s| s.info.connected && !s.info.state.is_ended())
            && self.process_of(id).is_some();
        open || self.reconnect(id, false, cx).is_ok()
    }

    /// End session: closes it on the agent's side; the row stays as Done.
    pub fn end(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.close_side_of(id, cx);
        if let Some(process) = self.process_of(id) {
            process.close(id);
        }
        if let Some(session) = self.session_mut(id) {
            session.info.state = SessionState::Done;
            session.info.connected = false;
            session.running_since = None;
            session.redraw_status();
        }
        self.dirty.insert(id.clone());
        cx.notify();
    }

    /// Mark as done: ends the session as [`Self::end`] does when it is
    /// still open, and moves it to the sidebar's Done group (`027` US8).
    /// Makes a session an attempt of a task, or no longer one (`066`).
    pub fn set_attempt(
        &mut self,
        id: &SessionId,
        attempt: Option<coris_agent::attempts::AttemptOf>,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session_mut(id) {
            session.info.attempt = attempt;
            self.dirty.insert(id.clone());
            cx.notify();
        }
    }

    pub fn mark_done(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if self.session(id).is_some_and(|s| !s.info.state.is_ended()) {
            self.end(id, cx);
        }
        self.leaves(id, &Why::Archived, cx);
        if let Some(session) = self.session_mut(id) {
            session.info.done = true;
            // The parts go on as sessions of their own (`090`).
            session.info.split = None;
            self.dirty.insert(id.clone());
            cx.notify();
        }
        self.part_moved(id, cx);
    }

    /// A terminal session's program ended.
    pub fn terminal_ended(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(id) {
            session.info.state = SessionState::Done;
            self.dirty.insert(id.clone());
            cx.notify();
        }
    }

    /// Rename: the user's title; later titles from the agent are ignored
    /// (FR-013). A blank name changes nothing.
    pub fn rename(&mut self, id: &SessionId, title: &str, cx: &mut Context<Self>) {
        let title = title.trim();
        if title.is_empty() {
            return;
        }
        if let Some(session) = self.session_mut(id) {
            session.info.title = title.to_owned();
            session.info.title_set_by_user = true;
            self.dirty.insert(id.clone());
            cx.notify();
        }
    }

    /// The transcript as Markdown, from Coris's own copy (FR-014).
    pub fn transcript(&self, id: &SessionId) -> Option<String> {
        let s = self.session(id)?;
        Some(coris_agent::to_markdown(&s.info, s.conversation.entries()))
    }

    /// Whether Clear is offered: a chat session of its own, between turns.
    pub fn can_clear(&self, id: &SessionId) -> bool {
        self.session(id).is_some_and(|s| {
            s.info.run_mode == RunMode::Chat
                && !s.info.read_only
                && !s.info.state.is_live_turn()
                && s.info.state != SessionState::Starting
        })
    }

    /// Clear: keeps the conversation so far as an archived "(before clear)"
    /// copy, ends its review, empties the queue and the transcript, and has
    /// the agent start again with an empty context (FR-015). Returns the
    /// copy's id.
    pub fn clear(
        &mut self,
        id: &SessionId,
        copy_composer: Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) -> Option<SessionId> {
        if !self.can_clear(id) {
            return None;
        }
        let session = self.session(id)?;
        let saved = SavedSession::from_live(&session.info, &session.conversation, &session.review);
        let plan_comments = session.plan_comments.clone();
        let findings = session.findings.clone();
        let copy_id = SessionId::new();
        let copy = coris_agent::before_clear_copy(&saved, copy_id.clone());
        let mut view = SessionView::new(copy.info, copy.entries, copy_composer);
        view.review = copy.review;
        view.plan_comments = plan_comments;
        view.findings = findings;
        // Their cards are in the copy; the agent starts again without them.
        view.tasks = session.tasks.clone();
        view.tasks.close(coris_agent::End::ByUser, now_millis());
        self.dirty.insert(copy_id.clone());
        self.sessions.push(view);
        let connected = self.session(id).is_some_and(|s| s.info.connected);
        if connected {
            self.send_mcp(id);
        }
        if connected && let Some(process) = self.process_of(id) {
            process.clear(id);
        }
        let session = self.session_mut(id)?;
        for turn in session.review.turns() {
            session.review.close_turn(turn);
        }
        let title = session.info.title.clone();
        let gone = session.info.queue.rows().to_vec();
        session.info.queue.clear();
        session.info.agent_session_id = None;
        session.reset_transcript();
        session.tasks.clear();
        session.suggestion.spend();
        if connected {
            session.info.state = SessionState::Starting;
        }
        self.results_removed(id, &gone);
        self.not_read(&title, gone, &Why::Removed);
        self.dirty.insert(id.clone());
        cx.notify();
        Some(copy_id)
    }

    /// Close session: leaves the sidebar, stays saved and in the history.
    /// A session still open with its agent is ended first; one in the
    /// middle of a turn is not closed.
    pub fn close(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        if !session.info.state.is_live_turn() {
            self.close_side_of(id, cx);
        }
        let Some(session) = self.session(id) else {
            return;
        };
        if session.info.state.is_live_turn() {
            return;
        }
        if !session.info.state.is_ended() {
            self.end(id, cx);
        }
        if let Some(session) = self.session_mut(id) {
            session.info.closed = true;
            session.menu = None;
        }
        if self.selected.as_ref() == Some(id) {
            self.selected = self.last_open();
        }
        self.dirty.insert(id.clone());
        self.part_moved(id, cx);
        cx.notify();
    }

    /// Delete session (ended sessions): gone with its saved chat.
    pub fn delete(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.close_side_of(id, cx);
        // Its checkpoints go with it, best effort (`064` FR-011); the ref
        // is shared by every worktree of the repository.
        if let Some(s) = self.session(id) {
            let (folder, sid) = (s.info.folder.clone(), id.0.clone());
            cx.background_executor()
                .spawn(async move {
                    let _ = coris_git::checkpoint::remove(&folder, &sid);
                })
                .detach();
        }
        self.leaves(id, &Why::Removed, cx);
        let lead = self.lead_of(id);
        self.sessions.retain(|s| s.info.id != *id);
        if self.selected.as_ref() == Some(id) {
            self.selected = self.last_open();
        }
        self.dirty.remove(id);
        self.removed.push(id.clone());
        if let Some(lead) = lead {
            self.results_due(&lead, cx);
        }
        cx.notify();
    }

    /// Stops the processes idle for `limit` whose agent can reload its
    /// sessions; their sessions reconnect on the next message (US5.10).
    pub fn stop_idle(&mut self, limit: Duration, cx: &mut Context<Self>) {
        let idle: Vec<String> = self
            .processes
            .iter()
            .filter(|(_, (p, _))| p.idle_for() >= limit)
            .map(|(agent, _)| agent.clone())
            .collect();
        for agent in idle {
            if let Some((process, _)) = self.processes.remove(&agent) {
                process.stop_idle();
            }
            for session in self
                .sessions
                .iter_mut()
                .filter(|s| s.info.agent_id == agent)
            {
                session.info.connected = false;
            }
        }
        crate::adapter_updates::sweep_later(cx);
        cx.notify();
    }

    /// Quit: every process gets the stop sequence.
    pub fn shutdown_all(&mut self) {
        // Side chats are not kept: their forks are closed, best effort (`029` R10).
        for side in std::mem::take(&mut self.side).into_values() {
            if side.forked_at.is_some()
                && let Some((process, _)) = self.processes.get(&side.view.info.agent_id)
            {
                process.close_side(&side.view.info.id);
            }
        }
        for (_, (process, _)) in self.processes.drain() {
            process.shutdown();
        }
    }

    /// The redacted traffic of a session's agent process (R16).
    pub fn traffic(&self, id: &SessionId) -> Vec<String> {
        self.process_of(id).map(|p| p.traffic()).unwrap_or_default()
    }

    /// Works on the next save for about `budget`: a part of one session, or
    /// the sessions removed from the list. `None` when nothing is left.
    pub fn next_save(&mut self, budget: Duration) -> Option<SaveStep> {
        for (position, s) in self.sessions.iter_mut().enumerate() {
            if !self.dirty.contains(&s.info.id) {
                continue;
            }
            match s.save.collect(
                &s.info,
                &mut s.conversation,
                &mut s.review,
                (&s.comments, &s.plan_comments, &s.findings),
                &mut s.tasks,
                budget,
            ) {
                Collected::Busy => {}
                Collected::More => return Some(SaveStep::More),
                Collected::Ready(save) => {
                    self.dirty.remove(&s.info.id);
                    return Some(SaveStep::Save {
                        id: s.info.id.clone(),
                        position: position as i64,
                        save,
                    });
                }
            }
        }
        // Only sessions of the list are saved.
        let sessions = &self.sessions;
        self.dirty
            .retain(|id| sessions.iter().any(|s| s.info.id == *id));
        let mut removed = std::mem::take(&mut self.not_deleted);
        removed.append(&mut self.removed);
        (!removed.is_empty()).then_some(SaveStep::Delete(removed))
    }

    /// How a save of `id` ended. One that failed is tried again with the
    /// session's next change; one refused because nothing is stored of the
    /// session, at once and whole.
    pub fn save_ended(&mut self, id: &SessionId, result: Result<(), &StateError>) {
        let Some(s) = self.sessions.iter_mut().find(|s| s.info.id == *id) else {
            return;
        };
        let Err(error) = result else {
            return s.save.saved();
        };
        let missing = matches!(error, StateError::SessionMissing);
        s.save
            .failed(missing, &mut s.conversation, &mut s.review, &mut s.tasks);
        if missing {
            self.dirty.insert(id.clone());
        }
    }

    /// The deletion of `id` from the database failed.
    pub fn deletion_failed(&mut self, id: SessionId) {
        self.not_deleted.push(id);
    }

    /// The workspace has another name, under which nothing is stored: every
    /// session is saved whole.
    pub fn save_anew(&mut self, cx: &mut Context<Self>) {
        for s in &mut self.sessions {
            s.save = SaveState::default();
            self.dirty.insert(s.info.id.clone());
        }
        cx.notify();
    }

    /// Another workspace opens: the sessions, already saved and stopped,
    /// leave the list with their workspace.
    pub fn forget_sessions(&mut self) {
        self.sessions.clear();
        self.selected = None;
        self.dirty.clear();
        self.removed.clear();
        self.not_deleted.clear();
        self.resolvers.clear();
        self.still_starting.clear();
    }

    /// Marks the sessions for saving (at quit). One still as an earlier
    /// Coris left it is saved only if it changed: converting them all would
    /// make the first quit after an update wait (`070` R7).
    pub fn mark_all_dirty(&mut self) {
        let sessions = self.sessions.iter().filter(|s| !s.save.is_old());
        self.dirty.extend(sessions.map(|s| s.info.id.clone()));
    }

    pub fn has_dirty(&self) -> bool {
        !self.dirty.is_empty() || !self.removed.is_empty()
    }

    /// Restores saved sessions, shown from the saved copy without
    /// contacting an agent (SC-011): Idle and not connected when they were
    /// open with their agent, else as they ended (FR-005a).
    pub fn restore(
        &mut self,
        saved: Vec<(SavedSession, SaveState)>,
        mut composer: impl FnMut() -> Entity<TextareaState>,
    ) {
        for (saved, save) in saved {
            let mut view = SessionView::new(saved.info, saved.entries, composer());
            // A turn's number is not used twice: its changes would join
            // those of the turn that has it (`070` R10).
            let reviewed = saved.review.turns().into_iter().max();
            view.turn = view.turn.max(reviewed.unwrap_or(0));
            view.turn = view.turn.max(saved.findings.last_turn());
            view.review = saved.review;
            view.comments = saved.comments;
            view.plan_comments = saved.plan_comments;
            view.findings = saved.findings;
            view.tasks = coris_agent::TaskList::from_saved(saved.tasks);
            view.info.connected = false;
            view.save = save;
            self.sessions.push(view);
        }
        if self.selected.is_none() {
            self.selected = self.last_open();
        }
    }

    /// The install of `version` of a built-in's adapter, to run on a
    /// background thread: `Err` holds the last lines of npm's output.
    pub fn install_job(
        &self,
        id: &str,
        version: &Version,
    ) -> Option<impl FnOnce() -> Result<(), String> + Send + 'static> {
        let recipe = self.registry.get(id)?.definition.install.clone()?;
        let (id, version) = (id.to_owned(), version.clone());
        let (dir, env) = (self.agents_dir.clone(), self.env.clone());
        let command = (self.installer)(&recipe, &version, &adapters::part_dir(&dir, &id, &version));
        Some(move || adapters::install(&dir, &id, &recipe, &version, &env, &command))
    }

    /// Shows the line about the tests after a turn (`082`), in the place of
    /// the one with its id. The transcript is the driver's while the agent
    /// has the session.
    pub(crate) fn show_tests(&mut self, id: &SessionId, line: coris_agent::TestsLine) {
        let connected = self.session(id).is_some_and(|s| s.info.connected);
        match self.process_of(id).filter(|_| connected) {
            Some(process) => process.show_tests(id, line),
            None => {
                if let Some(session) = self.session_mut(id) {
                    let at = session.conversation.tests_at(line.id);
                    let entry = Entry::Tests(line);
                    match at.and_then(|at| at.checked_sub(session.base)) {
                        Some(at) => {
                            session.mirror(vec![(Change::Changed(at), entry)]);
                        }
                        None => session.push_local(entry),
                    }
                }
            }
        }
        self.mark_dirty(id);
    }

    pub(crate) fn mark_dirty(&mut self, id: &SessionId) {
        self.dirty.insert(id.clone());
    }
}

/// What [`AgentSessions::next_save`] came to.
pub enum SaveStep {
    /// More of the same session is to be copied.
    More,
    Save {
        id: SessionId,
        position: i64,
        save: Box<SessionSave>,
    },
    Delete(Vec<SessionId>),
}

/// Whether an event only brings more of what a background task writes.
fn is_task_output(event: &AgentEvent) -> bool {
    matches!(
        event,
        AgentEvent::Session {
            event: SessionEvent::Task(coris_agent::TaskChange::Output { .. }),
            ..
        }
    )
}

/// The rows of a save as the state database takes them.
fn rows_to_store(rows: coris_agent::SavedRows) -> SessionRows {
    SessionRows {
        whole: rows.whole,
        head: rows.head,
        len: rows.len,
        entries: rows.entries,
        files: rows.files,
        tasks: rows.tasks,
    }
}

/// The rows of the state database as a session is read from.
fn stored_rows(rows: SessionRows) -> coris_agent::SavedRows {
    coris_agent::SavedRows {
        whole: rows.whole,
        head: rows.head,
        len: rows.len,
        entries: rows.entries,
        files: rows.files,
        tasks: rows.tasks,
    }
}

/// The title of a listed session the agent gave none.
pub const UNTITLED: &str = "Untitled session";

/// The title of a session started without a task.
pub const NEW_SESSION: &str = "New session";

/// Why a session handed to its CLI takes no message (`012` US1).
pub const CONTINUING_IN_TERMINAL: &str = "Continuing in Terminal";

/// `env` with what makes `coris` reach `window` from an agent (`058` R10).
fn with_command(
    mut env: Vec<(OsString, OsString)>,
    window: gpui_kit::AnyWindowHandle,
) -> Vec<(OsString, OsString)> {
    let path = env
        .iter()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| v.clone());
    let window = window.window_id().as_u64();
    for (key, value) in coris_workspace::command::environment(window, true, path) {
        env.retain(|(k, _)| *k != key);
        env.push((key, value));
    }
    env
}

/// A user `agents.<id>` entry as an agent definition.
fn user_definition(id: &str, agent: &AgentSettings) -> AgentDefinition {
    let command = |c: &coris_settings::CommandSettings| Command {
        program: c.program.clone(),
        args: c.args.clone(),
        resume: c.resume.clone(),
    };
    AgentDefinition {
        id: id.to_owned(),
        name: agent.name.clone(),
        acp: agent.acp.as_ref().map(command),
        cli: agent.cli.as_ref().map(command),
        env: agent.env.clone(),
        install: None,
    }
}

/// The row's title: the task's first line, shortened; "New session" when
/// there is no task.
pub fn title_of(task: &str) -> String {
    let line = task.lines().map(str::trim).find(|l| !l.is_empty());
    match line {
        None => NEW_SESSION.into(),
        Some(line) if line.chars().count() > 60 => {
            let cut: String = line.chars().take(59).collect();
            format!("{}\u{2026}", cut.trim_end())
        }
        Some(line) => line.to_owned(),
    }
}

/// "45s", "4m 5s", "1h 5m 3s": how long a turn has run.
pub fn elapsed(since: Instant) -> String {
    duration_text(since.elapsed().as_secs())
}

pub(crate) fn duration_text(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    match secs {
        0..60 => format!("{s}s"),
        60..3600 => format!("{m}m {s}s"),
        _ => format!("{h}h {m}m {s}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_time_shows_the_seconds_after_minutes_and_hours() {
        assert_eq!(duration_text(45), "45s");
        assert_eq!(duration_text(65), "1m 5s");
        assert_eq!(duration_text(3600 + 5 * 60 + 3), "1h 5m 3s");
    }

    #[test]
    fn titles_come_from_the_first_line_of_the_task() {
        assert_eq!(title_of(""), "New session");
        assert_eq!(title_of("\n  Fix the bug\nmore"), "Fix the bug");
        let long = "a".repeat(80);
        let title = title_of(&long);
        assert_eq!(title.chars().count(), 60);
        assert!(title.ends_with('\u{2026}'));
    }

    #[test]
    fn user_entries_become_definitions_without_an_install() {
        let settings = AgentSettings {
            name: "Mine".into(),
            acp: Some(coris_settings::CommandSettings {
                program: "/bin/mine".into(),
                args: vec!["--acp".into()],
                resume: None,
            }),
            cli: None,
            env: BTreeMap::from([("A".into(), "1".into())]),
        };
        let def = user_definition("mine", &settings);
        assert_eq!(def.id, "mine");
        assert_eq!(def.acp.unwrap().args, ["--acp"]);
        assert!(def.install.is_none());
        assert_eq!(def.env["A"], "1");
    }
}

/// How long a change waits before it is saved, and how far apart the saves
/// of a session are (`070` R8).
const SAVE_DELAY: Duration = Duration::from_secs(1);
/// Between two redraws for the output of background tasks (`073` FR-008).
const TASK_REDRAW: Duration = Duration::from_millis(100);
/// How long a save may hold the interface's thread at a time (`070` R4).
const SAVE_BUDGET: Duration = Duration::from_millis(1);
/// Between two such steps, for the window to draw and take input.
const SAVE_PAUSE: Duration = Duration::from_millis(1);
/// The agent that learns which folders count when its process starts.
const CODEX: &str = "codex";

/// How often idle agents are looked at, and how long they may idle (US5.10).
const IDLE_CHECK: Duration = Duration::from_secs(60);
const IDLE_LIMIT: Duration = Duration::from_secs(30 * 60);

impl crate::Shell {
    /// Starts the draft the commit box asked for, with the agent for drafts
    /// (`031` US1).
    pub(crate) fn draft_message(
        &mut self,
        ask: &crate::git_panel::DraftMessage,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let tag = DraftTag::Commit(ask.root.clone());
        let started = self.agents.update(cx, |agents, cx| {
            agents.start_draft(&ask.agent, &ask.root, ask.prompt.clone(), tag, cx)
        });
        if let Err(reason) = started {
            let root = ask.root.clone();
            self.git.update(cx, |git, cx| {
                git.draft_ended(&root, Err(reason), window, cx)
            });
        }
    }

    /// The agent for drafts, from the user's choice and the registry, for
    /// the commit box's sparkle (`031` R9).
    pub(crate) fn sync_draft_agent(&mut self, cx: &mut Context<Self>) {
        let chosen = self
            .settings
            .resolve_at(coris_settings::Scope::User)
            .chat
            .draft_agent;
        let agent = coris_agent::drafts::draft_agent(
            self.agents.read(cx).registry().entries(),
            chosen.as_deref(),
        )
        .map(|e| (e.definition.id.clone(), e.definition.name.clone()))
        .map_err(|e| e.to_string());
        if self.git.read(cx).draft_agent != agent {
            self.git.update(cx, |git, cx| {
                git.draft_agent = agent;
                cx.notify();
            });
        }
    }

    /// A draft's text or end, to whoever asked for it.
    fn on_draft_event(
        &mut self,
        event: &AgentSessionsEvent,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            AgentSessionsEvent::DraftText {
                tag: DraftTag::Commit(root),
                text,
            } => self
                .git
                .update(cx, |git, cx| git.draft_text(root, text, window, cx)),
            AgentSessionsEvent::DraftEnded {
                tag: DraftTag::Commit(root),
                outcome,
            } => self.git.update(cx, |git, cx| {
                git.draft_ended(root, outcome.clone(), window, cx)
            }),
            AgentSessionsEvent::DraftText {
                tag: DraftTag::PullRequest(id),
                text,
            } => self.pull_request_draft(*id, Some(text), None, window, cx),
            AgentSessionsEvent::DraftEnded {
                tag: DraftTag::PullRequest(id),
                outcome,
            } => self.pull_request_draft(*id, None, Some(outcome.clone()), window, cx),
            _ => {}
        }
    }

    /// The sessions entity, the editor bridge, the restore and the timers.
    pub(crate) fn init_agents(
        agents: &Entity<AgentSessions>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(agents, window, Self::on_agent_event)
            .detach();
        cx.observe(agents, |this, _, cx| {
            this.schedule_save(cx);
            this.save_split_on_focus_change(cx);
            this.sync_plan_tabs(cx);
            cx.notify();
        })
        .detach();
        cx.observe(agents, |this, _, cx| this.sync_draft_agent(cx))
            .detach();
        #[cfg(not(test))]
        {
            // The login shell runs once, off the foreground (R13).
            let task = cx
                .background_executor()
                .spawn(async { coris_terminal::login_environment().to_vec() });
            let agents = agents.downgrade();
            let window = window.window_handle();
            cx.spawn(async move |_, cx| {
                let env = with_command(task.await, window);
                agents
                    .update(cx, |agents, cx| {
                        agents.set_env(env);
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
        }
        // The clocks of running turns (status line, sidebar) count every
        // second. The sessions entity is notified, not only the window:
        // the chat's rows are kept while nothing they read changes.
        let running = agents.downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let ticked = running.update(cx, |agents, cx| {
                    if agents.tick() {
                        cx.notify();
                    }
                });
                if ticked.is_err() {
                    break;
                }
            }
        })
        .detach();
        let agents = agents.downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(IDLE_CHECK).await;
                if agents
                    .update(cx, |agents, cx| agents.stop_idle(IDLE_LIMIT, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// The environment agents are looked up in before the login shell has
    /// answered; in tests, an empty `PATH` so no real agent is found.
    pub(crate) fn initial_agent_env(window: &gpui_kit::Window) -> Vec<(OsString, OsString)> {
        let env = if cfg!(test) {
            vec![("PATH".into(), "".into())]
        } else {
            std::env::vars_os().collect()
        };
        with_command(env, window.window_handle())
    }

    /// Lists the saved sessions of the open workspace, not connected; not
    /// when Restore sessions is off, which keeps them saved (`014` R11).
    pub(crate) fn restore_sessions(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.resolve(None).startup.restore_sessions {
            return;
        }
        let Some(key) = self.workspace.key() else {
            return;
        };
        let mut restored = Vec::new();
        for stored in self.state.load_sessions(&key).unwrap_or_default() {
            let id = stored.id().to_owned();
            let session = match stored {
                StoredSession::Old { json, .. } => {
                    SavedSession::from_json(&json).map(|saved| (saved, SaveState::old()))
                }
                StoredSession::Parts { rows, .. } => SavedSession::from_rows(stored_rows(rows)),
            };
            match session {
                Ok(session) => restored.push(session),
                Err(e) => self.notices.push(format!("session {id}: {e}")),
            }
        }
        if restored.is_empty() {
            return;
        }
        let mut composers: Vec<Entity<TextareaState>> = restored
            .iter()
            .map(|(saved, _)| self.new_composer(&saved.info.agent_name, window, cx))
            .collect();
        composers.reverse();
        self.agents.update(cx, |agents, _| {
            agents.restore(restored, || {
                composers.pop().expect("one composer per session")
            })
        });
        self.refresh_added_folders(&[], cx);
    }

    /// A composer for one session: ⏎ sends, ⇧⏎ adds a line (R15).
    pub(crate) fn new_composer(
        &mut self,
        agent_name: &str,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        use gpui_kit::AppContext as _;
        use gpui_kit::component::input::InputEvent;
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(format!("Ask {agent_name}"))
                // The chat raises the cap once it knows its height.
                .auto_grow(
                    crate::theme::COMPOSER_MIN_ROWS,
                    crate::theme::COMPOSER_MIN_ROWS,
                )
                .submit_on_enter(true)
        });
        cx.subscribe_in(
            &composer,
            window,
            |this, composer, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { shift: false, .. } => {
                    this.send_from(composer, window, cx);
                }
                InputEvent::Change => {
                    // "- " typed at the start of a line becomes a bullet (`037`).
                    crate::composer::edit_list(composer, coris_agent::lists::on_space, window, cx);
                    this.composer_changed(composer, cx)
                }
                _ => {}
            },
        )
        .detach();
        composer
    }

    /// Sends the composer's text to its session; during a turn it waits in
    /// the queue.
    pub(crate) fn send_from(
        &mut self,
        composer: &Entity<TextareaState>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        self.send_composer(composer, false, window, cx);
    }

    /// Alt Enter: during a turn the message goes into it (FR-003).
    pub(crate) fn steer_from(
        &mut self,
        composer: &Entity<TextareaState>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        self.send_composer(composer, true, window, cx);
    }

    fn send_composer(
        &mut self,
        composer: &Entity<TextareaState>,
        steer: bool,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let text = composer.read(cx).value().trim().to_owned();
        let found = self
            .agents
            .read(cx)
            .by_composer(composer)
            .map(|s| (s.info.id.clone(), s.attachments.clone()));
        let Some((id, mut attachments)) = found else {
            return;
        };
        // A message sent instead of answering dismisses the questions (040).
        if text.is_empty() && attachments.is_empty() {
            return;
        }
        self.agents.read(cx).dismiss_questions(&id);
        // "/clear" alone is Coris's own command; with other text it is sent
        // as typed (FR-015).
        if text == "/clear" && attachments.is_empty() {
            // Not clearable (a turn is running, still starting): keep the
            // text and say why instead of dropping it.
            if !self.agents.read(cx).can_clear(&id) {
                crate::toast::show(
                    crate::toast::Toast::note("Clear is unavailable while the agent is working."),
                    window,
                    cx,
                );
                return;
            }
            composer.update(cx, |c, cx| c.set_value("", window, cx));
            self.confirm_clear(&id, window, cx);
            return;
        }
        // A command only the agent's own terminal has leads to Coris's
        // control (`085` US5).
        let own = self.agents.read(cx).session(&id);
        let own = own.and_then(|s| s.own_control(&text, cx));
        if attachments.is_empty() && own.is_some() {
            self.agents.update(cx, |a, cx| {
                if let Some(s) = a.session_mut(&id) {
                    s.own = Some(text);
                }
                cx.notify();
            });
            return;
        }
        // Attachments alone are a message too (US3.5).
        if text.is_empty() && attachments.is_empty() {
            return;
        }
        // Files are read now, not when attached (spec Edge Cases); any item
        // that is not fine blocks Send, with its reason shown.
        let (caps, agent) = self
            .agents
            .read(cx)
            .session(&id)
            .map(|s| (s.info.caps.prompt, s.info.agent_name.clone()))
            .unwrap_or_default();
        for attachment in &mut attachments {
            coris_agent::read_attachment(attachment);
            attachment.state = coris_agent::attachment_state(attachment, caps, &agent);
        }
        if attachments
            .iter()
            .any(|a| a.state != coris_agent::AttachmentState::Ok)
        {
            self.agents.update(cx, |agents, cx| {
                if let Some(s) = agents.session_mut(&id) {
                    s.attachments = attachments;
                }
                cx.notify();
            });
            return;
        }
        // Mentions are read now, not when typed (FR-012); one whose target
        // is gone stops the send and turns its chip red.
        let mentions: Vec<(String, coris_agent::Mention)> = {
            let content = composer.read(cx).content();
            let agents = self.agents.read(cx);
            let kinds = agents.session(&id).map(|s| &s.token_kinds);
            content
                .tokens()
                .iter()
                .filter_map(|span| {
                    let token = span.token().id().to_string();
                    match kinds?.get(&token) {
                        Some(coris_agent::TokenKind::Mention(m)) => Some((token, m.clone())),
                        _ => None,
                    }
                })
                .collect()
        };
        let resolved = match self.resolve_mentions(&id, &mentions, cx) {
            Ok(resolved) => resolved,
            Err(reason) => {
                crate::toast::show(crate::toast::Toast::error(reason), window, cx);
                return;
            }
        };
        // The drafts on the plan go before the text (`069` US4.7).
        let drafts = self.agents.read(cx).session(&id).and_then(|s| {
            let at = s.plan_with_drafts()?;
            Some((at, s.plan_comments.message(at)?))
        });
        let text = match &drafts {
            Some((_, comments)) if text.is_empty() => comments.clone(),
            Some((_, comments)) => format!("{comments}\n\n{text}"),
            None => text,
        };
        let message = OutgoingMessage {
            text,
            // A quote is typed into the text as a block quote (`037`).
            quotes: Vec::new(),
            attachments,
            mentions: mentions.into_iter().map(|(_, m)| m).collect(),
            resolved,
            // A fork's summary goes with its first message (`064` US4.4).
            context: self
                .agents
                .read(cx)
                .session(&id)
                .and_then(|s| s.fork_context.clone()),
            // A queued message that was taken back to edit it (`087`).
            findings: self
                .agents
                .read(cx)
                .session(&id)
                .map(|s| s.review_views.edited.clone())
                .unwrap_or_default(),
            from: None,
            fixing: None,
            proposed_by: None,
            results: None,
        };
        let result = self.agents.update(cx, |agents, cx| {
            agents.ask_for_changes(&id, message, steer, cx)
        });
        match result {
            Ok(()) => {
                self.agents.update(cx, |agents, cx| {
                    if let Some((plan, _)) = drafts {
                        agents.change_plan_comments(
                            &id,
                            |c| {
                                c.mark_sent(plan);
                                true
                            },
                            cx,
                        );
                    }
                    if let Some(s) = agents.session_mut(&id) {
                        s.attachments.clear();
                        s.token_kinds.clear();
                        s.gone.clear();
                        s.handed = false;
                        s.fork_context = None;
                    }
                });
                composer.update(cx, |c, cx| c.set_value("", window, cx));
            }
            Err(message) => crate::toast::show(crate::toast::Toast::error(message), window, cx),
        }
    }

    fn on_agent_event(
        &mut self,
        _: &Entity<AgentSessions>,
        event: &AgentSessionsEvent,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            AgentSessionsEvent::StateChanged { id, prev, next } => {
                if !next.is_live_turn() {
                    self.follow_findings(id, Duration::ZERO, cx);
                    // The agent may have made skills in a folder below.
                    let session = self.agents.read(cx).session(id);
                    if let Some(folder) = session.map(|s| s.info.folder.clone())
                        && self.is_trusted_folder(&folder)
                    {
                        self.look_again(folder, crate::folder_contents::REST, cx);
                    }
                }
                self.sync_composer_placeholder(id, window, cx);
                self.compare_session_changed(id, window, cx);
                self.notify_state_change(id, prev, next, window, cx)
            }
            AgentSessionsEvent::Read {
                agent,
                request,
                path,
            } => {
                // The unsaved text of an open buffer, else the disk (R4).
                let editors = self.editors.read(cx);
                let text = editors
                    .find(path)
                    .filter(|id| editors.is_modified(*id))
                    .and_then(|id| editors.text(id, cx));
                self.agents.read(cx).answer_read(agent, *request, text);
            }
            AgentSessionsEvent::Write {
                agent,
                request,
                path,
                text,
            } => {
                let open = self.editors.read(cx).find(path);
                let written = match open {
                    Some(id) => self
                        .editors
                        .update(cx, |e, cx| e.write_through(id, text.clone(), window, cx))
                        .is_ok(),
                    None => false,
                };
                self.agents.read(cx).answer_write(agent, *request, written);
            }
            AgentSessionsEvent::Reviewed(id) => self.follow_findings(id, Duration::ZERO, cx),
            AgentSessionsEvent::FileChanged(path) => {
                self.findings_touched(|p| p == path, findings::EDIT_REST, cx);
                self.compare_file_changed(path, window, cx);
                let editors = self.editors.read(cx);
                if let Some(id) = editors.find(path)
                    && !editors.is_modified(id)
                {
                    self.editors.update(cx, |e, cx| e.reload(id, window, cx));
                }
            }
            AgentSessionsEvent::SplitProposed(id, request) => {
                self.look_at_split(id.clone(), *request, window, cx)
            }
            AgentSessionsEvent::PermissionElsewhere(id) => {
                self.show_permission_elsewhere(id.clone(), window, cx)
            }
            AgentSessionsEvent::ReviewNeeded(id) => self.review_session(id, window, cx),
            AgentSessionsEvent::QuestionAsked(id) => self.show_question(id, window, cx),
            AgentSessionsEvent::AllowedAlways { folder, command } => {
                self.add_always_rules(folder, command, window, cx)
            }
            AgentSessionsEvent::Resolved { tag, reply } => {
                self.merge_resolved(*tag, reply, window, cx)
            }
            AgentSessionsEvent::SuggestionChanged(id) => {
                self.sync_composer_placeholder(id, window, cx);
                cx.notify();
            }
            AgentSessionsEvent::OptionsReported { agent, json } => {
                if let Err(error) = self.state.save_agent_options(agent, json) {
                    eprintln!("coris: the options of {agent} were not saved: {error}");
                }
            }
            AgentSessionsEvent::DraftChoiceRefused {
                agent,
                choice,
                reason,
            } => {
                if let Some(draft) = &self.draft {
                    draft.update(cx, |d, cx| d.choice_refused(agent, choice, reason, cx));
                }
            }
            AgentSessionsEvent::Login { agent, news } => {
                self.on_login_news(agent, news, window, cx)
            }
            AgentSessionsEvent::Turn { id, turn, end } => match end {
                None => {
                    // This event may come late, and the agent be faster.
                    let session = self.agents.read(cx).session(id);
                    let sent = session.and_then(|s| s.conversation.turn_began_at());
                    // To the next millisecond: what the user wrote just
                    // before is no change of the agent.
                    let sent = sent.map(|sent| std::time::Duration::from_millis(sent + 1));
                    let at = sent.map_or_else(std::time::SystemTime::now, |sent| {
                        std::time::UNIX_EPOCH + sent
                    });
                    self.tests_turn_started(id, *turn, at, cx)
                }
                Some(outcome) => self.tests_turn_ended(id, *turn, *outcome, cx),
            },
            AgentSessionsEvent::Notice { error, text } => {
                let toast = if *error {
                    crate::toast::Toast::error(text.clone())
                } else {
                    crate::toast::Toast::note(text.clone())
                };
                crate::toast::show(toast, window, cx);
            }
            AgentSessionsEvent::Draft { id, message } => {
                // The restored message, unsent, in the composer (R11).
                let composer = self.agents.read(cx).session(id).map(|s| s.composer.clone());
                if let Some(composer) = composer {
                    composer.update(cx, |c, cx| {
                        c.set_value(message.text.clone(), window, cx);
                        c.focus(window, cx);
                    });
                }
            }
            AgentSessionsEvent::DraftText { .. } | AgentSessionsEvent::DraftEnded { .. } => {
                self.on_draft_event(event, window, cx)
            }
            AgentSessionsEvent::Follow(id, due) => match due {
                Some(target) => self.follow_to(id, target, window, cx),
                None => self.follow_tick(id, window, cx),
            },
            AgentSessionsEvent::ProcessReady => {
                if self.history.is_some() {
                    let folders: Vec<PathBuf> = self
                        .workspace
                        .projects
                        .iter()
                        .map(|p| p.root.clone())
                        .collect();
                    self.agents.read(cx).request_listings(&folders);
                }
            }
        }
    }

    /// The composer asks to be bypassed while a question waits (040 US4).
    fn sync_composer_placeholder(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some(s) = agents.session(id) else {
            return;
        };
        let text = if s.pending_question().is_some() {
            "Answer above, or type to reply instead".to_owned()
        } else if agents.suggestion(id, true).is_some() {
            // The suggestion takes the line (`059` R7).
            String::new()
        } else {
            format!("Ask {}", s.info.agent_name)
        };
        s.composer
            .clone()
            .update(cx, |c, cx| c.set_placeholder(text, window, cx));
    }

    /// Puts the keys on the question card of a session that waits, when it
    /// was opened from the chip, the count or a notification (040 US4).
    pub(crate) fn focus_question(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let focus = self
            .agents
            .read(cx)
            .pending_question_of(id)
            .map(|(_, ui)| ui.focus.clone());
        if let Some(focus) = focus {
            window.focus(&focus, cx);
        } else {
            self.focus_call(id, window, cx);
        }
    }

    /// Gives a waiting question its card state: the "Other" field and the
    /// focus the keys go to (`040` US4).
    fn show_question(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::AppContext as _;
        let Some((request, questions, form)) = self.agents.read(cx).session(id).and_then(|s| {
            let request = s.pending_question()?;
            match &request.body {
                coris_agent::QuestionBody::Questions(q) => {
                    Some((request.id, q.clone(), Vec::new()))
                }
                coris_agent::QuestionBody::Form(f) => Some((request.id, Vec::new(), f.clone())),
                _ => Some((request.id, Vec::new(), Vec::new())),
            }
        }) else {
            return;
        };
        // A text input per text or number field; typing redraws the card.
        let mut fields = Vec::new();
        for field in &form {
            let start = match &field.kind {
                coris_agent::FieldKind::Text { default, .. } => default.clone(),
                coris_agent::FieldKind::Number { default, .. } => default.map(|d| d.to_string()),
                _ => continue,
            };
            let input = cx.new(|cx| {
                let mut state = TextareaState::new(window, cx).auto_grow(1, 4);
                if let Some(text) = &start {
                    state.set_value(text.clone(), window, cx);
                }
                state
            });
            let session = id.clone();
            cx.subscribe_in(
                &input,
                window,
                move |this, _, event: &gpui_kit::component::input::InputEvent, _, cx| {
                    if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                        this.agents
                            .update(cx, |a, cx| a.question_redraw(&session, cx));
                    }
                },
            )
            .detach();
            fields.push((field.key.clone(), input));
        }
        let form_draft = coris_agent::FormDraft::new(&form);
        let other = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Something else\u{2026}")
                .auto_grow(1, 4)
        });
        let focus = cx.focus_handle();
        let draft = coris_agent::QuestionDraft::new(&questions);
        self.sync_composer_placeholder(id, window, cx);
        self.agents.update(cx, |agents, cx| {
            if let Some(s) = agents.session_mut(id) {
                s.question = Some(QuestionUi {
                    request,
                    draft,
                    other,
                    focus,
                    form: form_draft,
                    fields,
                });
                if let Some((at, _)) = s.conversation.oldest_question() {
                    s.list.remeasure_items(at..at + 1);
                    s.list.scroll_to_reveal_item(at);
                }
            }
            cx.notify();
        });
    }

    /// The dialog for a request no pane shows; one at a time (US3.6). While
    /// another dialog is open the request waits for it to close (`013`
    /// FR-008c).
    fn show_permission_elsewhere(
        &mut self,
        id: SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        // A pane of the split shows its card (`011` FR-008).
        if self.shows_session(&id, cx) {
            return;
        }
        if window.has_active_dialog(cx) {
            if !self.waiting_permissions.contains(&id) {
                self.waiting_permissions.push_back(id);
            }
            return;
        }
        if self.show_plan_elsewhere(&id, window, cx) {
            return;
        }
        if (self.agents.read(cx).session(&id)).is_some_and(|s| s.pending_request().is_none())
            && self.show_call_elsewhere(&id, window, cx)
        {
            return;
        }
        let Some((title, session, folder, detail, request, allow, deny)) =
            self.agents.read(cx).session(&id).and_then(|s| {
                let r = s.pending_request()?;
                let allow = r
                    .options
                    .iter()
                    .find(|o| o.kind == coris_agent::PermissionOptionKind::AllowOnce)
                    .map(|o| o.id.clone());
                let deny = r
                    .options
                    .iter()
                    .find(|o| !o.kind.allows())
                    .map(|o| o.id.clone());
                let detail = r
                    .command
                    .clone()
                    .or_else(|| r.diffs.first().map(|d| d.path.display().to_string()));
                let title = if r.command.is_some() {
                    format!("{} wants to run a command", s.info.agent_name)
                } else {
                    format!("{} \u{b7} {}", s.info.agent_name, r.title)
                };
                let folder = s
                    .info
                    .folder
                    .file_name()
                    .unwrap_or(s.info.folder.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                Some((
                    title,
                    s.info.title.clone(),
                    folder,
                    detail,
                    r.id,
                    allow,
                    deny,
                ))
            })
        else {
            return;
        };
        let shell = cx.entity().downgrade();
        let decide = |option: Option<String>| -> Option<crate::dialog::Action> {
            let option = option?;
            let (shell, id) = (shell.clone(), id.clone());
            Some(Rc::new(move |_, cx| {
                shell
                    .update(cx, |this, cx| {
                        this.agents.read(cx).decide(&id, request, &option);
                    })
                    .ok();
            }))
        };
        let on_open: crate::dialog::Action = {
            let (shell, id) = (shell.clone(), id.clone());
            Rc::new(move |window, cx| {
                shell
                    .update(cx, |this, cx| this.select_session(&id, window, cx))
                    .ok();
            })
        };
        crate::dialog::agent_permission(
            crate::dialog::AgentPermission {
                title: title.into(),
                session: session.into(),
                folder: folder.into(),
                detail: detail.map(Into::into),
                on_open,
                on_deny: decide(deny),
                on_allow: decide(allow),
            },
            window,
            cx,
        );
    }

    /// After a dialog closed: the oldest waiting request that still needs an
    /// answer, and whose session is still not on screen, opens its dialog.
    pub(crate) fn next_permission(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        if window.has_active_dialog(cx) {
            return;
        }
        while let Some(id) = self.waiting_permissions.pop_front() {
            self.show_permission_elsewhere(id, window, cx);
            if window.has_active_dialog(cx) {
                return;
            }
        }
    }

    pub(crate) fn select_session(
        &mut self,
        id: &SessionId,
        _: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |agents, cx| {
            agents.pull.take_if(|open| !open.is_of(id));
            agents.select(id, cx)
        });
        self.follow_findings(id, Duration::ZERO, cx);
        self.session_menu = None;
        self.select_center(crate::CenterTab::Chat, cx);
    }

    /// The approval counter: the oldest session waiting for a decision.
    /// The "needs you" pill and Ctrl Shift A: the next waiting session
    /// after the selected one (`027` US9).
    pub(crate) fn select_next_waiting(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        if let Some(id) = agents.next_waiting(agents.selected_id()).cloned() {
            self.select_session(&id, window, cx);
            self.focus_question(&id, window, cx);
            self.reveal_plan(&id, cx);
        }
    }

    pub(crate) fn toggle_session_menu(
        &mut self,
        id: &SessionId,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.session_menu = if self
            .session_menu
            .as_ref()
            .is_some_and(|(open, _)| open == id)
        {
            None
        } else {
            Some((id.clone(), at))
        };
        cx.notify();
    }

    pub(crate) fn session_menu_action(
        &mut self,
        id: &SessionId,
        action: crate::sessions::MenuAction,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use crate::sessions::MenuAction;

        match action {
            MenuAction::OpenInTerminal => self.open_cli_terminal(id, None, window, cx),
            MenuAction::ShowLog => self.show_acp_log(id, window, cx),
            MenuAction::End => {
                let title = self.about_session("End", id, cx);
                let ended = id.clone();
                self.ask_about_tasks(
                    std::slice::from_ref(id),
                    (title, "End session"),
                    Rc::new(move |this, _, cx| {
                        this.stop_session_runs(&ended, cx);
                        this.agents.update(cx, |a, cx| a.end(&ended, cx))
                    }),
                    window,
                    cx,
                );
            }
            MenuAction::Reconnect => {
                let result = self.agents.update(cx, |a, cx| a.reconnect(id, true, cx));
                if let Err(message) = result {
                    crate::toast::show(crate::toast::Toast::error(message), window, cx);
                }
            }
            MenuAction::RemoveWorktree => self.confirm_remove_worktree(id, window, cx),
            MenuAction::Parts(item) => self.run_session_item(id, item, window, cx),
            MenuAction::Close => self.close_session(id, window, cx),
            MenuAction::Delete => self.remove_session(id, true, cx),
        }
        cx.notify();
    }

    /// "End “Add refund endpoint”?"
    pub(crate) fn about_session(
        &self,
        verb: &str,
        id: &SessionId,
        cx: &mut Context<Self>,
    ) -> gpui_kit::SharedString {
        let agents = self.agents.read(cx);
        let title = agents.session(id).map_or("", |s| s.info.title.as_str());
        format!("{verb} \u{201c}{title}\u{201d}?").into()
    }

    /// Close session, in the sidebar.
    pub(crate) fn close_session(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let closed = id.clone();
        self.ask_to_close(
            id,
            ("Close", "Close session"),
            Rc::new(move |this, _, cx| this.remove_session(&closed, false, cx)),
            window,
            cx,
        );
    }

    /// Close or Archive: a session is not closed during a turn, and then
    /// there is nothing to ask.
    pub(crate) fn ask_to_close(
        &mut self,
        id: &SessionId,
        (verb, button): (&str, &'static str),
        then: crate::editing::Done,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.agents.read(cx).session(id);
        if session.is_some_and(|s| s.info.state.is_live_turn()) {
            then(self, window, cx);
            return;
        }
        let title = self.about_session(verb, id, cx);
        self.ask_about_tasks(std::slice::from_ref(id), (title, button), then, window, cx);
    }

    /// `then` ends these sessions. With background tasks it runs once the
    /// user agreed that they stop, without any it runs at once (`073`
    /// FR-006). For the actions that ask nothing else; `question` is its
    /// title and its button.
    pub(crate) fn ask_about_tasks(
        &mut self,
        ids: &[SessionId],
        question: (gpui_kit::SharedString, &'static str),
        then: crate::editing::Done,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let tasks = agents.ending_tasks(ids);
        if tasks.is_none() {
            then(self, window, cx);
            return;
        }
        let works = ids
            .iter()
            .filter_map(|id| agents.session(id))
            .any(|s| s.info.state.is_live_turn());
        let shell = cx.entity().downgrade();
        crate::dialog::destructive_with(
            crate::dialog::Destructive {
                typed: None,
                title: question.0,
                names: Vec::new(),
                consequence: if works {
                    "It is still working.".into()
                } else {
                    "".into()
                },
                confirm: question.1.into(),
                on_confirm: Rc::new(move |window, cx| {
                    shell.update(cx, |this, cx| then(this, window, cx)).ok();
                }),
            },
            tasks,
            window,
            cx,
        );
    }

    /// The redacted traffic of the session's agent process (R16).
    fn show_acp_log(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let lines = self.agents.read(cx).traffic(id);
        let details = if lines.is_empty() {
            "No traffic: the agent's process is not running.".to_owned()
        } else {
            lines.join("\n")
        };
        crate::dialog::failure(
            crate::dialog::Failure {
                title: "ACP log".into(),
                message: "What Coris and the agent exchanged, with secrets removed.".into(),
                details: details.into(),
                next: None,
            },
            window,
            cx,
        );
    }

    /// Remove worktree: confirmed, refused while it has changes; the branch
    /// is kept (US4.8, FR-014).
    /// Mark as done (`027` US8): a session in the middle of a turn, or with
    /// background tasks (`073`), asks first, since marking it ends the
    /// session.
    pub(crate) fn mark_session_done(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let lead = id.clone();
        self.ask_about_parts(
            id,
            Rc::new(move |this, window, cx| this.mark_done_now(&lead, window, cx)),
            window,
            cx,
        );
    }

    fn mark_done_now(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some((title, live)) = self
            .agents
            .read(cx)
            .session(id)
            .map(|s| (s.info.title.clone(), s.info.state.is_live_turn()))
        else {
            return;
        };
        let tasks = self.agents.read(cx).ending_tasks(std::slice::from_ref(id));
        if !live && tasks.is_none() {
            self.agents.update(cx, |a, cx| a.mark_done(id, cx));
            self.compare_session_changed(id, window, cx);
            return;
        }
        let (shell, id) = (cx.entity().downgrade(), id.clone());
        crate::dialog::destructive_with(
            crate::dialog::Destructive {
                typed: None,
                title: "Mark as done?".into(),
                names: live.then(|| title.into()).into_iter().collect(),
                consequence: if live {
                    " is still working. Marking it done ends the session.".into()
                } else {
                    "Marking it done ends the session.".into()
                },
                confirm: "Mark as done".into(),
                on_confirm: Rc::new(move |window, cx| {
                    shell
                        .update(cx, |this, cx| {
                            this.agents.update(cx, |a, cx| a.mark_done(&id, cx));
                            this.compare_session_changed(&id, window, cx);
                        })
                        .ok();
                }),
            },
            tasks,
            window,
            cx,
        );
    }

    fn confirm_remove_worktree(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(SessionWorkdir::Worktree {
            project,
            worktree,
            branch,
            ..
        }) = self
            .agents
            .read(cx)
            .session(id)
            .map(|s| s.info.workdir.clone())
        else {
            return;
        };
        let shell = cx.entity().downgrade();
        crate::dialog::destructive(
            crate::dialog::Destructive {
                typed: None,
                title: "Remove worktree?".into(),
                names: vec![worktree.display().to_string().into()],
                consequence: format!(" will be deleted. The branch {branch} is kept.").into(),
                confirm: "Remove".into(),
                on_confirm: Rc::new(move |window, cx| {
                    let (project, worktree) = (project.clone(), worktree.clone());
                    shell
                        .update(cx, |this, cx| {
                            this.remove_worktree(project, worktree, window, cx)
                        })
                        .ok();
                }),
            },
            window,
            cx,
        );
    }

    pub(crate) fn remove_worktree(
        &mut self,
        project: PathBuf,
        worktree: PathBuf,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use coris_git::Repository as _;

        let task = cx.background_executor().spawn(async move {
            coris_git::GitRepository::open(&project)
                .and_then(|repo| repo.remove_worktree(&worktree))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                // The git panel stops listing it.
                Ok(()) => this.sync_git(window, cx),
                Err(error) => crate::toast::show(
                    crate::toast::Toast::error(format!("Could not remove the worktree: {error}")),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    /// Opens the New session dialog.
    pub(crate) fn open_new_session(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let folder = self
            .agents
            .read(cx)
            .selected()
            .map(|s| s.info.folder.clone());
        self.open_draft(folder, window, cx);
    }

    /// Opens the new session draft (`027` US1b), or brings back the one
    /// already open, with `folder` chosen when given. Nothing is created
    /// on disk; in a trusted folder the agent starts early to list its
    /// commands and skills (`043`, in place of `027` FR-025).
    pub(crate) fn open_draft(
        &mut self,
        folder: Option<std::path::PathBuf>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::AppContext as _;
        let draft = match self.draft.clone() {
            Some(draft) => draft,
            None => {
                let cards = crate::new_session::agent_cards(self.agents.read(cx));
                let folders = crate::new_session::folder_choices(self, cx);
                let first = folders.first().map(|f| f.root.clone());
                let settings = self.settings.resolve(first.as_deref()).sessions;
                let shell = cx.entity().downgrade();
                let draft = cx.new(|cx| {
                    crate::new_session::NewSession::new(
                        shell, cards, folders, 0, settings, window, cx,
                    )
                });
                cx.observe(&draft, |this, _, cx| {
                    this.warm_draft(cx);
                    cx.notify()
                })
                .detach();
                // The commands the warm session reads show in the draft.
                let agents = self.agents.clone();
                draft.update(cx, |_, cx| {
                    cx.observe(&agents, |_, _, cx| cx.notify()).detach()
                });
                self.draft = Some(draft.clone());
                draft
            }
        };
        if let Some(folder) = folder {
            draft.update(cx, |d, cx| {
                if let Some(index) = d.folders.iter().position(|f| f.root == folder)
                    && index != d.folder
                {
                    d.pick_folder(index, window, cx);
                }
            });
        }
        self.warm_draft(cx);
        self.agents.update(cx, |a, cx| a.set_selected(None, cx));
        self.session_menu = None;
        self.select_center(crate::CenterTab::Chat, cx);
        let focus = gpui_kit::Focusable::focus_handle(draft.read(cx).task.read(cx), cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Another agent picked in a session's composer: its draft moves into a
    /// New session draft in the same folder with that agent; the session
    /// itself is left as it was and nothing is sent (`012` FR-011).
    pub(crate) fn move_draft_to_agent(
        &mut self,
        id: &SessionId,
        agent: &str,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some((composer, attachments, folder)) = self.agents.update(cx, |a, _| {
            let s = a.session_mut(id)?;
            s.token_kinds.clear();
            s.gone.clear();
            Some((
                s.composer.clone(),
                std::mem::take(&mut s.attachments),
                s.info.folder.clone(),
            ))
        }) else {
            return;
        };
        let moved = composer.read(cx).content();
        composer.update(cx, |c, cx| c.set_value("", window, cx));
        self.open_draft(Some(folder), window, cx);
        if let Some(draft) = self.draft.clone() {
            draft.update(cx, |d, cx| {
                d.pick_agent(agent, cx);
                d.take_draft(&moved, attachments, window, cx);
            });
        }
    }

    /// Discards the draft without a question: nothing was created (US1b.11).
    pub(crate) fn close_draft(&mut self, cx: &mut Context<Self>) {
        self.draft = None;
        self.agents.update(cx, |a, _| a.cool_down());
        cx.notify();
    }

    /// Starts the draft's agent in its folder, only a trusted one: an
    /// agent's start runs the folder's own setup, such as its hooks (`043`).
    fn warm_draft(&mut self, cx: &mut Context<Self>) {
        let Some((agent, folder, choices)) =
            self.draft.as_ref().and_then(|d| d.read(cx).warm_target())
        else {
            self.agents.update(cx, |a, _| a.cool_down());
            return;
        };
        if self.state.is_trusted(&folder).unwrap_or(false) {
            self.agents
                .update(cx, |a, cx| a.warm_up(&agent, &folder, choices, cx));
        } else {
            self.agents.update(cx, |a, _| a.cool_down());
        }
    }

    /// "Trust Folder…" in the draft: once the user agrees, its agent starts
    /// and lists its models and skills.
    pub(crate) fn trust_draft_folder(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some((folder, agent)) = self.draft.as_ref().and_then(|d| {
            let d = d.read(cx);
            Some((d.folder_root()?.clone(), d.agent_name()))
        }) else {
            return;
        };
        let name = coris_agent::folders::name(&folder);
        let words = crate::dialog::trust_draft_folder(&name, &agent);
        let then = Rc::new(
            |this: &mut crate::Shell, _: &mut gpui_kit::Window, cx: &mut Context<crate::Shell>| {
                this.warm_draft(cx)
            },
        );
        self.ask_trust(vec![folder], words, then, window, cx);
    }

    /// The draft shows in the Chat tab while no session is selected.
    pub(crate) fn draft_shown(&self, cx: &gpui_kit::App) -> bool {
        self.draft.is_some() && self.agents.read(cx).selected_id().is_none()
    }

    /// Start session from the draft: a worktree first, or the folder's
    /// branch switched, when asked, then the session. Any failure keeps the
    /// draft and creates nothing (US1b.12).
    pub(crate) fn start_session_request(
        &mut self,
        request: crate::new_session::Request,
        dialog: gpui_kit::WeakEntity<crate::new_session::NewSession>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use coris_git::Repository as _;
        let Some((branch, base, path)) = request.worktree.clone() else {
            if let Some(target) = request.switch_to.clone() {
                return self.switch_then_start(request, target, dialog, window, cx);
            }
            let workdir = SessionWorkdir::Project(request.folder.clone());
            // The draft's own update is still running: finish on the next
            // turn of the loop.
            cx.spawn_in(window, async move |this, cx| {
                this.update_in(cx, |this, window, cx| {
                    this.finish_start(request, workdir, dialog, window, cx)
                })
                .ok();
            })
            .detach();
            return;
        };
        // Creating a worktree runs git in the folder: the trust check of
        // `004` FR-019 comes first.
        if !self.state.is_trusted(&request.folder).unwrap_or(false) {
            let name = request
                .folder
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let retry = request.clone();
            let dialog_again = dialog.clone();
            cx.defer_in(window, move |this, window, cx| {
                dialog_again
                    .update(cx, |d, cx| {
                        d.failed("Trust the folder to create a worktree in it.".into(), cx)
                    })
                    .ok();
                let folder = retry.folder.clone();
                let then = Rc::new(
                    move |this: &mut Self,
                          window: &mut gpui_kit::Window,
                          cx: &mut Context<Self>| {
                        let (retry, dialog) = (retry.clone(), dialog_again.clone());
                        dialog.update(cx, |d, _| d.busy = true).ok();
                        this.start_session_request(retry, dialog, window, cx)
                    },
                );
                let words = crate::dialog::trust_git(&name);
                this.ask_trust(vec![folder], words, then, window, cx);
            });
            return;
        }
        let folder = request.folder.clone();
        let (b, p, base2) = (branch.clone(), path.clone(), base.clone());
        let task = cx.background_executor().spawn(async move {
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| coris_git::GitError::Command(e.to_string()))?;
            }
            coris_git::GitRepository::open(&folder)
                .and_then(|repo| repo.add_worktree(&p, &b, &base2))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    // The git panel lists the new worktree.
                    this.sync_git(window, cx);
                    let workdir = SessionWorkdir::Worktree {
                        project: request.folder.clone(),
                        worktree: path,
                        branch,
                        base,
                    };
                    this.finish_start(request, workdir, dialog, window, cx)
                }
                Err(error) => {
                    dialog
                        .update(cx, |d, cx| d.failed(error.to_string(), cx))
                        .ok();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Several attempts of one task (`066` US1.4): a worktree and branch
    /// each, from the same base, then a session each with the same first
    /// message. One that fails does not stop the others; its reason shows
    /// in a toast, and only when all fail does the draft stay.
    pub(crate) fn start_attempts(
        &mut self,
        requests: Vec<crate::new_session::Request>,
        dialog: gpui_kit::WeakEntity<crate::new_session::NewSession>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use coris_git::Repository as _;
        let Some(folder) = requests.first().map(|r| r.folder.clone()) else {
            return;
        };
        // Creating worktrees runs git in the folder (`004` FR-019).
        if !self.state.is_trusted(&folder).unwrap_or(false) {
            cx.defer_in(window, move |_, _, cx| {
                dialog
                    .update(cx, |d, cx| {
                        d.failed("Trust the folder to create a worktree in it.".into(), cx)
                    })
                    .ok();
            });
            return;
        }
        let jobs: Vec<_> = requests.iter().map(|r| r.worktree.clone()).collect();
        let task = cx.background_executor().spawn(async move {
            jobs.into_iter()
                .map(|job| {
                    let (branch, base, path) =
                        job.ok_or_else(|| coris_git::GitError::Command("no worktree".into()))?;
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent)
                            .map_err(|e| coris_git::GitError::Command(e.to_string()))?;
                    }
                    coris_git::GitRepository::open(&folder)?.add_worktree(&path, &branch, &base)?;
                    // The commit the attempt starts from: Compare's base.
                    coris_git::GitRepository::open(&path)?
                        .head_commit()?
                        .map(|c| c.0)
                        .ok_or_else(|| coris_git::GitError::Command("no commit".into()))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let results = task.await;
            this.update_in(cx, |this, window, cx| {
                this.sync_git(window, cx);
                let mut failures = Vec::new();
                let mut started = false;
                for (mut request, result) in requests.into_iter().zip(results) {
                    let letter = request.attempt.as_ref().map_or('A', |a| a.letter);
                    match (result, request.worktree.clone()) {
                        (Ok(commit), Some((branch, base, worktree))) => {
                            if let Some(attempt) = request.attempt.as_mut() {
                                attempt.base = commit;
                            }
                            let workdir = SessionWorkdir::Worktree {
                                project: request.folder.clone(),
                                worktree,
                                branch,
                                base,
                            };
                            this.finish_start(request, workdir, dialog.clone(), window, cx);
                            started = true;
                        }
                        (Err(error), _) => {
                            failures.push(format!("Attempt {letter}: {error}"));
                            this.attempt_failed(&request, error.to_string(), cx);
                        }
                        (Ok(_), None) => {}
                    }
                }
                if !started {
                    let message = failures.join("\n");
                    dialog.update(cx, |d, cx| d.failed(message, cx)).ok();
                }
            })
            .ok();
        })
        .detach();
    }

    /// "Folder itself" on another branch: the working copy switches first,
    /// through the git CLI, after the trust check; a refused switch (local
    /// changes, a hook) keeps the draft with git's message.
    fn switch_then_start(
        &mut self,
        request: crate::new_session::Request,
        target: String,
        dialog: gpui_kit::WeakEntity<crate::new_session::NewSession>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use coris_git::Repository as _;
        if !self.state.is_trusted(&request.folder).unwrap_or(false) {
            cx.defer_in(window, move |_, _, cx| {
                dialog
                    .update(cx, |d, cx| {
                        d.failed("Trust the folder to switch its branch.".into(), cx)
                    })
                    .ok();
            });
            return;
        }
        let folder = request.folder.clone();
        let task = cx.background_executor().spawn(async move {
            coris_git::GitRepository::open(&folder).and_then(|repo| {
                repo.switch(&coris_git::BranchChoice {
                    name: target,
                    remote: false,
                    current: false,
                    upstream: None,
                    time: None,
                })
            })
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(_) => {
                    this.sync_git(window, cx);
                    let workdir = SessionWorkdir::Project(request.folder.clone());
                    this.finish_start(request, workdir, dialog, window, cx)
                }
                Err(error) => {
                    dialog
                        .update(cx, |d, cx| d.failed(error.to_string(), cx))
                        .ok();
                }
            })
            .ok();
        })
        .detach();
    }

    fn finish_start(
        &mut self,
        request: crate::new_session::Request,
        workdir: SessionWorkdir,
        dialog: gpui_kit::WeakEntity<crate::new_session::NewSession>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .agents
            .read(cx)
            .registry()
            .get(&request.agent_id)
            .map(|e| e.definition.name.clone())
            .unwrap_or_default();
        let composer = self.new_composer(&name, window, cx);
        let run_mode = request.run_mode;
        // "/mcp" alone in the draft starts the session without a message
        // and opens the popover over it (`052`): nothing is sent.
        let opens_mcp = run_mode == RunMode::Chat && request.task.trim() == "/mcp";
        let start = StartSession {
            agent_id: request.agent_id.clone(),
            folder: request.folder.clone(),
            workdir: workdir.clone(),
            run_mode,
            task: if opens_mcp {
                String::new()
            } else {
                request.task.clone()
            },
            attachments: request.attachments.clone(),
            setup: self.plan_setup(&request.folder, &workdir),
            attempt: request.attempt.clone(),
            choices: request.choices.clone(),
            folders: request.folders.clone(),
            part: None,
        };
        self.refresh_added_folders(&request.folders, cx);
        let result = self
            .agents
            .update(cx, |agents, cx| agents.start(start, composer, cx));
        match result {
            Ok(id) => {
                self.draft = None;
                self.begin_setup(std::slice::from_ref(&id), window, cx);
                // The session has its own now; the agent process stays.
                self.agents.update(cx, |a, _| a.cool_down());
                self.select_center(crate::CenterTab::Chat, cx);
                // The draft's composer is gone: typing goes on in the chat.
                let composer = self
                    .agents
                    .read(cx)
                    .session(&id)
                    .map(|s| s.composer.clone());
                if let Some(composer) = composer {
                    let focus = gpui_kit::Focusable::focus_handle(composer.read(cx), cx);
                    window.focus(&focus, cx);
                }
                if opens_mcp {
                    self.agents.update(cx, |a, cx| {
                        a.open_mcp(&id, crate::mcp_popover::McpPage::List, window, cx)
                    });
                }
                if run_mode == RunMode::Terminal {
                    let task = request.task.trim().to_owned();
                    let task = (!task.is_empty()).then_some(task);
                    // The CLI waits for the worktree's setup, as a chat's
                    // first message does (`065` R5).
                    let waiting = self.agents.update(cx, |a, _| {
                        a.session_mut(&id)
                            .and_then(|s| s.setup.as_mut())
                            .filter(|s| !s.setup.is_done())
                            .map(|s| s.cli = Some(task.clone()))
                            .is_some()
                    });
                    if !waiting {
                        self.open_cli_terminal(&id, task, window, cx);
                    }
                }
            }
            Err(message) => {
                if let SessionWorkdir::Worktree {
                    project, worktree, ..
                } = workdir
                {
                    self.remove_worktree(project, worktree, window, cx);
                }
                if request.attempt.is_some() {
                    self.attempt_failed(&request, message.clone(), cx);
                }
                dialog.update(cx, |d, cx| d.failed(message, cx)).ok();
            }
        }
    }

    /// The "+" button: pick files to attach (US4).
    pub(crate) fn pick_attachments(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        let id = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                this.update(cx, |this, cx| {
                    this.agents
                        .update(cx, |a, cx| a.attach_paths(&id, &paths, cx))
                })
                .ok();
            }
        })
        .detach();
    }

    /// The Terminal tab of the selected chat session (`012` US1): its
    /// agent's CLI, as [`coris_agent::cli_launch`] decides, or its CLI tab
    /// when it has one. False when the tab behaves as before: no chat
    /// session is selected, or it runs in a terminal anyway.
    pub(crate) fn open_session_cli(
        &mut self,
        tasks_asked: bool,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let agents = self.agents.read(cx);
        let Some(info) = agents.selected().map(|s| s.info.clone()) else {
            return false;
        };
        if info.run_mode != RunMode::Chat || info.read_only {
            return false;
        }
        let own = self
            .terminals
            .tabs
            .iter()
            .find(|t| t.bound && t.session.as_ref() == Some(&info.id))
            .map(|t| t.id);
        if let Some(own) = own {
            self.select_center(crate::CenterTab::Terminal, cx);
            self.select_terminal(own, window, cx);
            return true;
        }
        let Some(entry) = agents.registry().get(&info.agent_id) else {
            return false;
        };
        let mut definition = entry.definition.clone();
        let program = entry.cli().map(|p| p.to_string_lossy().into_owned());
        if program.is_none() {
            // Not on this computer: as if it had no CLI.
            definition.cli = None;
        }
        let dir = info.workdir.dir().to_path_buf();
        let launch = coris_agent::cli_launch(&info, &definition, dir.is_dir());
        let note = launch
            .bar_text(&info.agent_name)
            .map(gpui_kit::SharedString::from);
        // The CLI takes the session, and its background tasks stop.
        let id = info.id.clone();
        if matches!(launch, coris_agent::CliLaunch::Resume(_))
            && !tasks_asked
            && agents.ending_tasks(std::slice::from_ref(&id)).is_some()
        {
            let title = self.about_session("Open", &id, cx);
            let title = format!("{} in the terminal?", title.trim_end_matches('?'));
            self.ask_about_tasks(
                &[id],
                (title.into(), "Open in terminal"),
                Rc::new(|this, window, cx| {
                    this.open_session_cli(true, window, cx);
                }),
                window,
                cx,
            );
            return true;
        }
        if !matches!(launch, coris_agent::CliLaunch::Unchanged) {
            self.select_center(crate::CenterTab::Terminal, cx);
        }
        let cli_spawn = |c: Command| coris_terminal::SpawnCommand {
            program: program.clone(),
            args: c.args,
            cwd: Some(dir.clone()),
            // The terminal has the login environment already; the entry's
            // own variables go on top (FR-003).
            env: definition.env.clone(),
            shell: false,
            tap: None,
        };
        let (command, resume) = match launch {
            coris_agent::CliLaunch::Unchanged => return false,
            coris_agent::CliLaunch::Gone | coris_agent::CliLaunch::Wait => {
                self.terminals.notice = note;
                cx.notify();
                return true;
            }
            coris_agent::CliLaunch::Shell => {
                let roots: Vec<PathBuf> = self
                    .workspace
                    .projects
                    .iter()
                    .map(|p| p.root.clone())
                    .collect();
                let root = crate::terminals::start_folder(&roots, Some(&dir));
                let settings = self.settings.resolve(root.as_deref()).terminal;
                let mut shell = crate::terminals::spawn_command(&settings, &[], None);
                shell.cwd = Some(dir.clone());
                shell.shell = true;
                (shell, false)
            }
            coris_agent::CliLaunch::Fresh(c) => (cli_spawn(c), false),
            coris_agent::CliLaunch::Resume(c) => (cli_spawn(c), true),
        };
        let Some(pane) = self.open_terminal_with(command, window, cx) else {
            return true;
        };
        let id = info.id.clone();
        if let Some(mut tab) = self.terminals.tabs.pop() {
            tab.session = Some(id.clone());
            tab.bound = true;
            tab.note = note;
            // First in the bar (US1.1).
            self.terminals.groups.move_first(tab.id);
            self.terminals.tabs.insert(0, tab);
            self.terminals.bar_scroll.scroll_to_item(0);
        }
        if resume {
            self.agents.update(cx, |a, cx| a.hand_off_to_cli(&id, cx));
            // Any end gives the session back to the chat (edge case).
            cx.observe(&pane, move |this, pane, cx| {
                if pane.read(cx).terminal.exit().is_some() {
                    this.agents.update(cx, |a, cx| a.release_cli(&id, cx));
                }
            })
            .detach();
        }
        cx.notify();
        true
    }

    /// The label of the Terminal bar's button that opens the selected chat
    /// session's CLI, while it has no CLI tab: the Terminal tab itself only
    /// shows terminals.
    pub(crate) fn session_cli_reopen(&self, cx: &gpui_kit::App) -> Option<gpui_kit::SharedString> {
        let info = &self.agents.read(cx).selected()?.info;
        if info.run_mode != RunMode::Chat || info.read_only {
            return None;
        }
        let open = self
            .terminals
            .tabs
            .iter()
            .any(|t| t.bound && t.session.as_ref() == Some(&info.id));
        (!open).then(|| format!("Open {} CLI", info.agent_name).into())
    }

    /// The agent's CLI in a terminal tab, in the session's directory; the
    /// task as an argument for Claude Code and Codex (US6.3).
    pub(crate) fn open_cli_terminal(
        &mut self,
        id: &SessionId,
        task: Option<String>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some(session) = agents.session(id) else {
            return;
        };
        let Some(entry) = agents.registry().get(&session.info.agent_id) else {
            return;
        };
        let Some(program) = entry.cli().map(Path::to_path_buf) else {
            crate::toast::show(
                crate::toast::Toast::note(format!(
                    "{} has no command-line program",
                    entry.definition.name
                )),
                window,
                cx,
            );
            return;
        };
        let mut args = entry
            .definition
            .cli
            .as_ref()
            .map(|c| c.args.clone())
            .unwrap_or_default();
        if let Some(task) = task
            && matches!(entry.definition.id.as_str(), "claude-code" | "codex")
        {
            args.push(task);
        }
        // The terminal has the login environment already; the entry's
        // own variables go on top.
        let env = entry.definition.env.clone();
        let terminal = session.info.run_mode == RunMode::Terminal;
        let command = coris_terminal::SpawnCommand {
            program: Some(program.to_string_lossy().into_owned()),
            args,
            cwd: Some(session.info.workdir.dir().to_path_buf()),
            env,
            shell: false,
            tap: None,
        };
        let id = id.clone();
        if let Some(pane) = self.open_terminal_with(command, window, cx)
            && terminal
        {
            if let Some(tab) = self.terminals.tabs.last_mut() {
                tab.session = Some(id.clone());
            }
            // The row follows the terminal's process.
            cx.observe(&pane, move |this, pane, cx| {
                if pane.read(cx).terminal.exit().is_some() {
                    this.agents.update(cx, |a, cx| a.terminal_ended(&id, cx));
                }
            })
            .detach();
        }
    }

    /// Saves the changed sessions after a short pause: copied here a little
    /// at a time, written in the background (`070`).
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.save_task.is_some()
            || !self.agents.read(cx).has_dirty()
            // No workspace to save under: they wait for one.
            || self.workspace.key().is_none()
        {
            return;
        }
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            while let Ok(true) = this.update(cx, |this, cx| this.save_step(SAVE_BUDGET, cx)) {
                cx.background_executor().timer(SAVE_PAUSE).await;
            }
            let Ok(writer) = this.update(cx, |this, _| this.session_writer.clone()) else {
                return;
            };
            cx.background_executor()
                .spawn(async move { writer.run() })
                .await;
            this.update(cx, |this, cx| {
                this.save_task = None;
                this.saves_ended(cx);
                this.schedule_save(cx);
            })
            .ok();
        }));
    }

    /// One step of saving on the interface's thread; false when every
    /// change is queued for the writer.
    fn save_step(&mut self, budget: Duration, cx: &mut Context<Self>) -> bool {
        let Some(key) = self.workspace.key() else {
            return false;
        };
        let Some(step) = self.agents.update(cx, |a, _| a.next_save(budget)) else {
            return false;
        };
        match step {
            SaveStep::More => {}
            SaveStep::Save { id, position, save } => self.session_writer.push(Job::Save {
                key,
                id: id.0,
                position,
                rows: Box::new(move || {
                    let rows = save.into_rows().map_err(|e| e.to_string())?;
                    Ok(rows_to_store(rows))
                }),
            }),
            SaveStep::Delete(ids) => {
                for id in ids {
                    let key: WorkspaceKey = key.clone();
                    self.session_writer.push(Job::Delete { key, id: id.0 });
                }
            }
        }
        true
    }

    /// Takes in how the written saves ended. A failure is told once, until
    /// a save works again (`070` FR-008).
    fn saves_ended(&mut self, cx: &mut Context<Self>) {
        for done in self.session_writer.take_done() {
            let id = SessionId(done.id);
            if done.deletion {
                if done.result.is_err() {
                    self.agents.update(cx, |a, _| a.deletion_failed(id));
                }
                continue;
            }
            self.agents.update(cx, |a, _| {
                a.save_ended(&id, done.result.as_ref().map(|_| ()))
            });
            match done.result {
                Ok(()) => self.save_failed = false,
                Err(StateError::SessionMissing) => {}
                Err(e) if !self.save_failed => {
                    self.save_failed = true;
                    self.error_toast(format!("Could not save a session: {e}"), cx);
                }
                Err(_) => {}
            }
        }
    }

    /// Writes the changed sessions to the state database now, and waits.
    pub(crate) fn flush_sessions(&mut self, cx: &mut Context<Self>) {
        self.save_task = None;
        // What is on its way first: the parts of a save that failed go with
        // the next. Then a second time, for a session to be saved whole.
        self.session_writer.run();
        self.saves_ended(cx);
        for _ in 0..2 {
            while self.save_step(Duration::MAX, cx) {}
            self.session_writer.run();
            self.saves_ended(cx);
        }
    }

    /// Saves every session, then gives each agent the stop sequence.
    pub(crate) fn stop_agents(&mut self, cx: &mut Context<Self>) {
        self.stop_all_runs(cx);
        self.agents.update(cx, |a, _| {
            a.tasks_end_with_coris();
            a.mark_all_dirty();
        });
        self.flush_sessions(cx);
        self.agents.update(cx, |a, _| a.shutdown_all());
        crate::adapter_updates::sweep_later(cx);
    }
}

gpui_kit::actions!(
    agent,
    [
        KeepAgentHunk,
        RejectAgentHunk,
        NextAgentChange,
        PreviousAgentChange,
        NewSession,
        NextWaitingSession,
        StopTurn,
        MarkSessionDone
    ]
);

/// Keep / Reject the agent's hunk at the editor's cursor (US3a.4).
#[cfg(target_os = "macos")]
const KEEP_KEY: &str = "cmd-y";
#[cfg(target_os = "macos")]
const REJECT_KEY: &str = "cmd-alt-n";
#[cfg(not(target_os = "macos"))]
const KEEP_KEY: &str = "ctrl-shift-y";
#[cfg(not(target_os = "macos"))]
const REJECT_KEY: &str = "ctrl-alt-n";
#[cfg(target_os = "macos")]
pub(crate) const KEEP_HINT: &str = "\u{2318}Y";
#[cfg(target_os = "macos")]
pub(crate) const REJECT_HINT: &str = "\u{2325}\u{2318}N";
#[cfg(not(target_os = "macos"))]
pub(crate) const KEEP_HINT: &str = "Ctrl+Shift+Y";
#[cfg(not(target_os = "macos"))]
pub(crate) const REJECT_HINT: &str = "Ctrl+Alt+N";

/// ⌘N / Ctrl N: New Session, everywhere; Reject moved off it (`035` R4).
pub(crate) const NEW_SESSION_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-n"
} else {
    "ctrl-n"
};

/// ⌘⇧A / Ctrl Shift A: go to the next session that needs you (`027` US9).
pub(crate) const NEXT_WAITING_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-shift-a"
} else {
    "ctrl-shift-a"
};

pub fn init(cx: &mut gpui_kit::App) {
    cx.bind_keys([
        gpui_kit::KeyBinding::new(KEEP_KEY, KeepAgentHunk, Some(crate::editing::CONTEXT)),
        gpui_kit::KeyBinding::new(REJECT_KEY, RejectAgentHunk, Some(crate::editing::CONTEXT)),
        // Between the undecided changes of a Review tab (`030` R11).
        gpui_kit::KeyBinding::new(
            "alt-down",
            NextAgentChange,
            Some(crate::review_diff::CONTEXT),
        ),
        gpui_kit::KeyBinding::new(
            "alt-up",
            PreviousAgentChange,
            Some(crate::review_diff::CONTEXT),
        ),
        gpui_kit::KeyBinding::new(NEXT_WAITING_KEY, NextWaitingSession, None),
        gpui_kit::KeyBinding::new(NEW_SESSION_KEY, NewSession, None),
    ]);
}

/// A pending hunk of one session in an open file.
pub(crate) struct AgentHunk {
    session: SessionId,
    path: PathBuf,
    pub hunk: coris_agent::PendingHunk,
}

impl crate::Shell {
    /// Every session's pending hunks in `path`, in row order. The review
    /// store keys files by the path the agent gave, which may be the
    /// canonical form of the path the editor opened.
    /// The selected session's review changed, or another session was
    /// selected: the agent-line bars are worked out again (`012` US2).
    pub(crate) fn agent_lines_follow(&mut self, cx: &mut Context<Self>) {
        let agents = self.agents.read(cx);
        let key = (
            agents.selected_id().cloned(),
            agents.selected().map_or(0, |s| s.review.revision()),
        );
        if self.agent_lines_seen.as_ref() != Some(&key) {
            self.agent_lines_seen = Some(key);
            self.refresh_agent_lines(None, cx);
        }
    }

    /// Works out the lines the selected session's agent added in the file
    /// of `doc`, or of every open file, away from the UI thread, and marks
    /// them (`012` FR-006). With no session selected nothing is marked.
    pub(crate) fn refresh_agent_lines(
        &mut self,
        doc: Option<crate::editor::DocId>,
        cx: &mut Context<Self>,
    ) {
        let review = self.agents.read(cx).selected().map(|s| s.review.clone());
        let editors = self.editors.read(cx);
        let docs: Vec<(crate::editor::DocId, PathBuf, Option<String>)> = editors
            .docs()
            .iter()
            .filter(|d| doc.is_none_or(|id| d.id == id))
            // An image has no lines.
            .map(|d| {
                let text = d
                    .picture
                    .is_none()
                    .then(|| editors.text(d.id, cx))
                    .flatten();
                (d.id, d.path.clone(), text)
            })
            .collect();
        for (id, path, text) in docs {
            let (Some(review), Some(text)) = (review.clone(), text) else {
                self.agent_line_tasks.remove(&id);
                self.editors
                    .update(cx, |e, cx| e.set_agent_lines(id, Vec::new(), cx));
                continue;
            };
            let rows = gpui_kit::AppContext::background_spawn(cx, async move {
                let canonical = std::fs::canonicalize(&path).ok();
                let mut rows = review.agent_lines(&path, &text);
                if rows.is_empty()
                    && let Some(canonical) = canonical.filter(|c| *c != path)
                {
                    rows = review.agent_lines(&canonical, &text);
                }
                rows
            });
            let task = cx.spawn(async move |this, cx| {
                let rows = rows.await;
                this.update(cx, |this, cx| {
                    this.agent_line_tasks.remove(&id);
                    this.editors
                        .update(cx, |e, cx| e.set_agent_lines(id, rows, cx));
                    cx.notify();
                })
                .ok();
            });
            self.agent_line_tasks.insert(id, task);
        }
    }

    pub(crate) fn agent_hunks(&self, path: &Path, cx: &gpui_kit::App) -> Vec<AgentHunk> {
        let canonical = std::fs::canonicalize(path).ok();
        let paths: Vec<&Path> = std::iter::once(path)
            .chain(canonical.as_deref().filter(|c| *c != path))
            .collect();
        let mut out = Vec::new();
        for s in self.agents.read(cx).sessions() {
            for p in &paths {
                out.extend(s.review.pending_hunks(p).into_iter().map(|hunk| AgentHunk {
                    session: s.info.id.clone(),
                    path: p.to_path_buf(),
                    hunk,
                }));
            }
        }
        out.sort_by_key(|h| h.hunk.rows.start);
        out
    }

    /// The hunk the cursor is in, else the next one, else the first; with
    /// its place "K of N".
    pub(crate) fn current_agent_hunk(
        &self,
        cx: &gpui_kit::App,
    ) -> Option<(AgentHunk, usize, usize)> {
        let id = self.active_doc()?;
        let editors = self.editors.read(cx);
        let path = editors.doc(id)?.path.clone();
        let row = editors.cursor_line(id, cx) as usize;
        let mut hunks = self.agent_hunks(&path, cx);
        let total = hunks.len();
        if total == 0 {
            return None;
        }
        let index = hunks
            .iter()
            .position(|h| h.hunk.rows.end > row)
            .unwrap_or(0);
        Some((hunks.swap_remove(index), index + 1, total))
    }

    /// Keeps the hunk at the cursor; false when there is none.
    pub(crate) fn keep_agent_hunk(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((h, _, _)) = self.current_agent_hunk(cx) else {
            return false;
        };
        self.keep_review(&h.session, h.hunk.turn, Some(h.path), Some(h.hunk.hunk), cx);
        true
    }

    /// Rejects the hunk at the cursor; false when there is none.
    pub(crate) fn reject_agent_hunk(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((h, _, _)) = self.current_agent_hunk(cx) else {
            return false;
        };
        let path = Some(h.path);
        self.reject_review(&h.session, h.hunk.turn, path, Some(h.hunk.hunk), window, cx);
        true
    }
}

#[cfg(test)]
pub(crate) mod window_tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use coris_agent::testing::{Script, Step};
    use coris_agent::{
        Notice, PermissionOptionKind, PermissionState, PlanStatus, ToolKind, ToolStatus,
    };
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, WindowHandle};

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};

    pub(crate) const FAKE: &str = r#""agents": { "fake": { "name": "Fake", "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh" } } }"#;

    /// A folder with the fake agent in the user settings, served by
    /// `script` in process. `settings` holds more members of the user
    /// settings object, or is empty.
    pub(crate) fn open_with(
        cx: &mut TestAppContext,
        script: Script,
        settings: &str,
        setup: impl FnOnce(&Path),
    ) -> Opened {
        let settings = if settings.is_empty() {
            format!("{{ {FAKE} }}")
        } else {
            format!("{{ {FAKE}, {settings} }}")
        };
        let o = open_proj(cx, |proj| {
            setup(proj);
            let user = proj.parent().unwrap().join("user");
            std::fs::create_dir_all(&user).unwrap();
            std::fs::write(user.join("settings.json"), settings).unwrap();
        });
        fake_agent(cx, &o, script);
        o
    }

    /// Serves the fake agent of `o`'s user settings with `script`, and
    /// trusts its folder.
    pub(crate) fn fake_agent(cx: &mut TestAppContext, o: &Opened, script: Script) {
        let agents = cx.update(|cx| o.shell.read(cx).agents.clone());
        let user = cx.update(|cx| o.shell.read(cx).settings.agents());
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.set_user_agents(user);
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()));
            })
        });
        // The folder is the user's own: requests ask rather than being
        // refused as a restricted folder's (`015` R8).
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                let root = s.workspace.projects[0].root.clone();
                s.state.set_trusted(&root, true).unwrap();
                s.refresh_policies(cx);
            })
        });
    }

    /// Another window, over its own folder `proj` and the fake agent, on the
    /// state database of `first`'s window (`036`).
    pub(crate) fn open_second_with(
        cx: &mut TestAppContext,
        first: &Opened,
        script: Script,
    ) -> Opened {
        let dir = tempfile::tempdir().unwrap();
        let proj = dir.path().join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let user = dir.path().join("user");
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(user.join("settings.json"), format!("{{ {FAKE} }}")).unwrap();
        let (window, shell) = crate::tests::open_second(
            cx,
            &first.shell,
            coris_workspace::Workspace::single(proj),
            &user,
        );
        let o = Opened { window, shell, dir };
        fake_agent(cx, &o, script);
        o
    }

    pub(crate) fn wait_until(
        cx: &mut TestAppContext,
        what: &str,
        cond: impl Fn(&mut TestAppContext) -> bool,
    ) {
        let start = Instant::now();
        loop {
            cx.run_until_parked();
            if cond(cx) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "timed out waiting for {what}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(crate) fn agents(cx: &mut TestAppContext, o: &Opened) -> Entity<AgentSessions> {
        cx.update(|cx| o.shell.read(cx).agents.clone())
    }

    pub(crate) fn selected(cx: &mut TestAppContext, o: &Opened) -> SessionId {
        let agents = agents(cx, o);
        cx.update(|cx| agents.read(cx).selected_id().cloned().expect("a session"))
    }

    pub(crate) fn state(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> SessionState {
        let agents = agents(cx, o);
        cx.update(|cx| agents.read(cx).session(id).unwrap().info.state.clone())
    }

    pub(crate) fn entries(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<Entry> {
        let agents = agents(cx, o);
        cx.update(|cx| {
            agents
                .read(cx)
                .session(id)
                .unwrap()
                .conversation
                .entries()
                .to_vec()
        })
    }

    pub(crate) fn index_of(
        cx: &mut TestAppContext,
        o: &Opened,
        id: &SessionId,
        pred: impl Fn(&Entry) -> bool,
    ) -> usize {
        entries(cx, o, id).iter().position(pred).expect("the entry")
    }

    /// Saves the sessions and empties the list, as after a restart.
    pub(crate) fn forget_sessions(cx: &mut TestAppContext, o: &Opened) {
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.flush_sessions(cx)));
        let agents = agents(cx, o);
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.shutdown_all();
                a.sessions.clear();
                a.selected = None;
            })
        });
    }

    /// Waits for the turn to end. A session is still idle while its message
    /// goes out, so that has to be over too.
    pub(crate) fn wait_idle(cx: &mut TestAppContext, o: &Opened, id: &SessionId) {
        wait_until(cx, "the turn to end", |cx| {
            state(cx, o, id) == SessionState::Idle
                && !entries(cx, o, id).iter().any(|entry| {
                    matches!(
                        entry,
                        Entry::User {
                            state: SendState::Sending,
                            ..
                        }
                    )
                })
        });
    }

    pub(crate) fn type_task(cx: &mut TestAppContext, window: WindowHandle<Root>, text: &str) {
        let text = text.to_owned();
        with(cx, window, |w, cx| w.input(&text, cx));
        cx.run_until_parked();
    }

    /// Opens `picker`'s menu on the draft and picks `item`.
    pub(crate) fn pick(cx: &mut TestAppContext, o: &Opened, picker: &str, item: &str) {
        click(cx, o.window, picker);
        click(cx, o.window, item);
    }

    /// Sends the draft: the send button with a task, or the draft's own
    /// start without one (an idle session, as tests need).
    pub(crate) fn send_draft(cx: &mut TestAppContext, o: &Opened) {
        let draft = cx.update(|cx| o.shell.read(cx).draft.clone().expect("a draft"));
        let empty = cx.update(|cx| draft.read(cx).task.read(cx).value().trim().is_empty());
        if empty {
            with(cx, o.window, |w, cx| {
                draft.update(cx, |d, cx| d.start(w, cx))
            });
            cx.run_until_parked();
        } else {
            click(cx, o.window, "draft-send");
        }
    }

    /// New session → Fake → in the folder → the task → send.
    pub(crate) fn start(cx: &mut TestAppContext, o: &Opened, task: &str) -> SessionId {
        click(cx, o.window, "new-session");
        assert!(present(cx, o.window, "new-session-draft"));
        pick(cx, o, "draft-agent", "draft-agent-fake");
        pick(cx, o, "draft-where", "draft-where-folder");
        type_task(cx, o.window, task);
        send_draft(cx, o);
        wait_until(cx, "the draft to become a session", |cx| {
            !present(cx, o.window, "new-session-draft")
        });
        selected(cx, o)
    }

    pub(crate) fn focus_composer(cx: &mut TestAppContext, o: &Opened, id: &SessionId) {
        let agents = agents(cx, o);
        let composer = cx.update(|cx| agents.read(cx).session(id).unwrap().composer.clone());
        with(cx, o.window, |w, cx| {
            let handle = gpui_kit::Focusable::focus_handle(composer.read(cx), cx);
            w.focus(&handle, cx);
        });
    }

    pub(crate) fn send(cx: &mut TestAppContext, o: &Opened, id: &SessionId, text: &str) {
        focus_composer(cx, o, id);
        let text = text.to_owned();
        with(cx, o.window, |w, cx| w.input(&text, cx));
        with(cx, o.window, |w, cx| w.press("enter", cx));
        cx.run_until_parked();
    }

    fn streaming() -> Script {
        Script::new().on_prompt(
            "hello",
            vec![
                Step::think(&["Looking ", "around."]),
                Step::plan(&[("Say hello", PlanStatus::InProgress)]),
                Step::say("m1", &["Hello ", "there."]),
            ],
        )
    }

    #[gpui_kit::test]
    fn the_draft_lists_agents_and_starts_a_streaming_session(cx: &mut TestAppContext) {
        let o = open_with(cx, streaming(), "", |_| {});
        click(cx, o.window, "new-session");
        // The built-ins are not on this PATH: dimmed, not selectable.
        let agents_entity = agents(cx, &o);
        assert!(cx.update(|cx| {
            !agents_entity
                .read(cx)
                .registry()
                .get("claude-code")
                .unwrap()
                .is_found()
        }));
        click(cx, o.window, "draft-agent");
        assert!(present(cx, o.window, "draft-agent-claude-code"));
        assert!(!present(cx, o.window, "agent-install-claude-code"));
        click(cx, o.window, "draft-agent-claude-code");
        assert!(
            present(cx, o.window, "draft-menu"),
            "a missing agent is not picked"
        );
        click(cx, o.window, "draft-agent");
        assert!(!present(cx, o.window, "draft-menu"));
        click(cx, o.window, "draft-close");
        assert!(!present(cx, o.window, "new-session-draft"));

        let id = start(cx, &o, "hello");
        assert!(present(cx, o.window, &format!("session-{}", id.0)));
        wait_idle(cx, &o, &id);
        let all = entries(cx, &o, &id);
        assert!(matches!(&all[0], Entry::User { message, .. } if message.text == "hello"));
        assert!(all.iter().any(|e| matches!(e, Entry::Thought { .. })));
        assert!(all.iter().any(|e| matches!(e, Entry::Plan { .. })));
        assert!(
            all.iter()
                .any(|e| matches!(e, Entry::Agent { text, .. } if text == "Hello there."))
        );
        let thought = index_of(cx, &o, &id, |e| matches!(e, Entry::Thought { .. }));
        assert!(!present(cx, o.window, &format!("thought-text-{thought}")));
        click(cx, o.window, &format!("thought-{thought}"));
        assert!(present(cx, o.window, &format!("thought-text-{thought}")));
        assert_eq!(
            cx.update(|cx| agents_entity.read(cx).running_titles().len()),
            0
        );
    }

    /// US1b.1, US1b.11, FR-025: without an agent nothing starts; a draft
    /// creates nothing and closes without a question.
    #[gpui_kit::test]
    fn no_agent_means_no_start_and_a_closed_draft_leaves_nothing(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        click(cx, o.window, "new-session");
        assert!(present(cx, o.window, "new-session-summary"));
        assert!(present(cx, o.window, "session-draft"));
        type_task(cx, o.window, "do it");
        click(cx, o.window, "draft-send");
        assert!(present(cx, o.window, "new-session-draft"));
        let agents = agents(cx, &o);
        assert!(cx.update(|cx| agents.read(cx).sessions().is_empty()));
        click(cx, o.window, "draft-close");
        assert!(!present(cx, o.window, "new-session-draft"));
        assert!(!present(cx, o.window, "session-draft"));
        assert!(cx.update(|cx| agents.read(cx).sessions().is_empty()));
    }

    /// US1b.2, US1b.3, US1b.9: a folder's own "+" opens the draft there,
    /// its row follows the folder, one menu is open at a time and the line
    /// under the composer says the choice.
    #[gpui_kit::test]
    fn a_folder_plus_opens_the_draft_there_and_the_row_follows(cx: &mut TestAppContext) {
        let o = crate::general_view::tests::open_two(cx, "", serde_json::json!({}), "");
        let other = cx.update(|cx| o.shell.read(cx).workspace.projects[1].root.clone());
        with(cx, o.window, |w, cx| w.hover("session-group-1", cx));
        cx.run_until_parked();
        click(cx, o.window, "session-group-new-1");
        assert!(present(cx, o.window, "new-session-draft"));
        let root = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let draft = o.shell.read(cx).draft.clone().unwrap();
                draft.read(cx).folder_root().cloned()
            })
        };
        assert_eq!(root(cx), Some(other));
        let below = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, _| {
                w.find("session-draft").bounds().top() > w.find("session-group-1").bounds().top()
            })
        };
        assert!(below(cx));
        click(cx, o.window, "draft-folder");
        click(cx, o.window, "draft-where");
        assert!(present(cx, o.window, "draft-where-folder"));
        assert!(
            !present(cx, o.window, "draft-folder-0"),
            "one menu at a time"
        );
        click(cx, o.window, "draft-where-folder");
        pick(cx, &o, "draft-folder", "draft-folder-0");
        let proj = cx.update(|cx| o.shell.read(cx).workspace.projects[0].root.clone());
        assert_eq!(root(cx), Some(proj));
        assert!(!below(cx), "the row moved to the first folder");
        let place = cx.update(|cx| o.shell.read(cx).draft.clone().unwrap().read(cx).place);
        assert_eq!(place, crate::new_session::Where::Folder);
        // The sidebar row brings the draft back after another tab.
        click(cx, o.window, "center-tab-Terminal");
        click(cx, o.window, "session-draft");
        assert!(present(cx, o.window, "new-session-draft"));
        with(cx, o.window, |w, cx| w.hover("session-draft", cx));
        cx.run_until_parked();
        click(cx, o.window, "session-draft-close");
        assert!(!present(cx, o.window, "session-draft"));
    }

    /// US1b.10: Enter sends the first message and the draft becomes the
    /// session; "Folder itself" on another branch switches it first.
    #[gpui_kit::test]
    fn enter_starts_the_session_on_the_branch_picked_for_the_folder(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m1", &["Done."])]);
        let o = open_with(cx, script, "", |proj| {
            repo(proj);
            git(proj, &["branch", "feature"]);
        });
        let proj = o.proj();
        cx.update(|cx| o.shell.read(cx).state.set_trusted(&proj, true).unwrap());
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-where", "draft-where-folder");
        pick(cx, &o, "draft-branch", "draft-branch-feature");
        let detail = cx.update(|cx| {
            let draft = o.shell.read(cx).draft.clone().unwrap();
            draft.read(cx).row_detail()
        });
        assert_eq!(detail, "Fake \u{b7} feature");
        let summary = cx.update(|cx| {
            let draft = o.shell.read(cx).draft.clone().unwrap();
            draft.read(cx).summary(cx)
        });
        assert_eq!(
            summary,
            "Fake in proj, as chat, in your working copy on feature"
        );
        let draft = cx.update(|cx| o.shell.read(cx).draft.clone().unwrap());
        let task = cx.update(|cx| draft.read(cx).task.clone());
        with(cx, o.window, |w, cx| {
            let handle = gpui_kit::Focusable::focus_handle(task.read(cx), cx);
            w.focus(&handle, cx);
        });
        type_task(cx, o.window, "go");
        with(cx, o.window, |w, cx| w.press("enter", cx));
        cx.run_until_parked();
        wait_until(cx, "the session", |cx| {
            !present(cx, o.window, "new-session-draft")
        });
        let id = selected(cx, &o);
        wait_idle(cx, &o, &id);
        assert!(
            matches!(&entries(cx, &o, &id)[0], Entry::User { message, .. } if message.text == "go")
        );
        let head = std::process::Command::new("git")
            .args(["branch", "--show-current"])
            .current_dir(&proj)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), "feature");
        assert!(!present(cx, o.window, "session-draft"));
    }

    #[gpui_kit::test]
    fn an_empty_task_leaves_the_session_idle(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        assert!(entries(cx, &o, &id).is_empty());
        let agents = agents(cx, &o);
        let title = cx.update(|cx| agents.read(cx).session(&id).unwrap().info.title.clone());
        assert_eq!(title, "New session");
    }

    /// Trusts every MCP server of the page, as Trust and start does.
    pub(crate) fn trust_all_mcp(cx: &mut TestAppContext, o: &Opened) {
        o.shell.update(cx, |shell, cx| {
            for row in shell.mcp_rows() {
                shell.state.trust_mcp(&row.key, 0).unwrap();
            }
            shell.refresh_mcp(cx);
        });
        cx.run_until_parked();
    }

    pub(crate) fn set_user_mcp(cx: &mut TestAppContext, o: &Opened, servers: serde_json::Value) {
        o.shell.update(cx, |shell, cx| {
            shell
                .settings
                .write(coris_settings::Scope::User, "mcp.servers", servers)
                .unwrap();
            shell.apply_settings_change(cx);
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn new_session_shows_the_trusted_mcp_servers(cx: &mut TestAppContext) {
        let servers = r#""mcp": { "servers": [{ "name": "files", "command": "/bin/sh" }] }"#;
        let o = open_with(cx, Script::new(), servers, |_| {});
        click(cx, o.window, "new-session");
        assert!(!present(cx, o.window, "new-session-mcp"), "not trusted yet");
        trust_all_mcp(cx, &o);
        assert_eq!(label(cx, o.window, "new-session-mcp-0"), "files");
    }

    #[gpui_kit::test]
    fn a_session_shows_servers_changed_until_dismissed_or_reloaded(cx: &mut TestAppContext) {
        let servers = r#""mcp": { "servers": [{ "name": "files", "command": "/bin/sh" }] }"#;
        let o = open_with(cx, Script::new(), servers, |_| {});
        trust_all_mcp(cx, &o);
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let agents = agents(cx, &o);
        let started = cx.update(|cx| agents.read(cx).session(&id).unwrap().info.mcp.clone());
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].name, "files");
        assert!(!present(cx, o.window, "servers-changed"));

        set_user_mcp(cx, &o, serde_json::json!([]));
        assert_eq!(
            label(cx, o.window, "servers-changed-name-0"),
            "\u{2212} files"
        );
        click(cx, o.window, "servers-changed-dismiss");
        assert!(!present(cx, o.window, "servers-changed"));

        set_user_mcp(
            cx,
            &o,
            serde_json::json!([{ "name": "notes", "command": "/bin/sh" }]),
        );
        trust_all_mcp(cx, &o);
        assert!(
            present(cx, o.window, "servers-changed"),
            "a new list shows again"
        );
        assert_eq!(label(cx, o.window, "servers-changed-name-0"), "+ notes");
        click(cx, o.window, "servers-changed-reload");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "servers-changed"));
        let now = cx.update(|cx| agents.read(cx).session(&id).unwrap().info.mcp.clone());
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].name, "notes");
    }

    pub(crate) fn asking() -> Script {
        Script::new().on_prompt(
            "go",
            vec![
                Step::tool("t1", ToolKind::Read, "Read a.txt", ToolStatus::Running),
                Step::update("t1", Some(ToolStatus::Completed), Some(&["one", "two"])),
                Step::ask_command("t2", "cargo test")
                    .then_on(
                        Some(PermissionOptionKind::AllowOnce),
                        vec![Step::say("ok", &["ran"])],
                    )
                    .then_on(
                        Some(PermissionOptionKind::RejectOnce),
                        vec![Step::say("no", &["skipped"])],
                    ),
            ],
        )
    }

    #[gpui_kit::test]
    fn tool_calls_show_in_place_and_a_number_key_decides(cx: &mut TestAppContext) {
        let script = asking();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_until(cx, "the request", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Permission(_)))
        });
        let agents_entity = agents(cx, &o);
        assert_eq!(cx.update(|cx| agents_entity.read(cx).waiting().len()), 1);
        assert!(present(cx, o.window, &format!("session-approve-{}", id.0)));
        let tool = index_of(cx, &o, &id, |e| matches!(e, Entry::Tool(_)));
        assert!(
            matches!(&entries(cx, &o, &id)[tool], Entry::Tool(t) if t.status == ToolStatus::Completed)
        );
        // The group's line; its rows once open.
        assert!(present(cx, o.window, &format!("tool-group-{tool}")));
        assert!(!present(cx, o.window, &format!("tool-{tool}")));
        click(cx, o.window, &format!("tool-group-{tool}"));
        click(cx, o.window, &format!("tool-{tool}"));
        assert!(present(cx, o.window, &format!("tool-output-{tool}")));
        click(cx, o.window, &format!("tool-{tool}"));
        assert!(!present(cx, o.window, &format!("tool-output-{tool}")));
        let ask = index_of(cx, &o, &id, |e| matches!(e, Entry::Permission(_)));
        assert!(present(cx, o.window, &format!("permission-{ask}-1")));

        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("1", cx));
        wait_idle(cx, &o, &id);
        assert!(
            log.calls().iter().any(|c| c == "permission:AllowOnce"),
            "{:?}",
            log.calls()
        );
        assert!(present(cx, o.window, &format!("permission-outcome-{ask}")));
        assert_eq!(cx.update(|cx| agents_entity.read(cx).waiting().len()), 0);
    }

    fn decided(
        cx: &mut TestAppContext,
        o: &Opened,
        id: &SessionId,
    ) -> coris_agent::PermissionRequest {
        entries(cx, o, id)
            .into_iter()
            .find_map(|e| match e {
                Entry::Permission(p) => Some(p),
                _ => None,
            })
            .expect("a recorded request")
    }

    #[gpui_kit::test]
    fn a_deny_rule_answers_without_a_card(cx: &mut TestAppContext) {
        let script = asking();
        let log = script.clone();
        let rules = r#""permissions": { "rules": [{ "kind": "deny", "pattern": "cargo *" }] }"#;
        let o = open_with(cx, script, rules, |_| {});
        let id = start(cx, &o, "go");
        wait_idle(cx, &o, &id);
        assert!(log.calls().iter().any(|c| c == "permission:RejectOnce"));
        let request = decided(cx, &o, &id);
        assert_eq!(request.reason.as_deref(), Some("Refused by rule `cargo *`"));
        let ask = index_of(cx, &o, &id, |e| matches!(e, Entry::Permission(_)));
        assert!(present(cx, o.window, &format!("permission-outcome-{ask}")));
        assert!(!present(cx, o.window, &format!("permission-{ask}-1")));
        let agents_entity = agents(cx, &o);
        assert_eq!(cx.update(|cx| agents_entity.read(cx).waiting().len()), 0);
    }

    #[gpui_kit::test]
    fn a_restricted_folder_refuses_commands(cx: &mut TestAppContext) {
        let script = asking();
        let log = script.clone();
        let o = open_with(cx, script, r#""permissions": { "mode": "auto" }"#, |_| {});
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                let root = s.workspace.projects[0].root.clone();
                s.state.set_trusted(&root, false).unwrap();
                s.refresh_policies(cx);
            })
        });
        let id = start(cx, &o, "go");
        wait_idle(cx, &o, &id);
        assert!(log.calls().iter().any(|c| c == "permission:RejectOnce"));
        let reason = decided(cx, &o, &id).reason.unwrap();
        assert!(
            reason.ends_with("is restricted. Trust it in Settings › Permissions"),
            "{reason}"
        );
    }

    #[gpui_kit::test]
    fn allow_always_on_a_card_adds_a_rule(cx: &mut TestAppContext) {
        let script = asking();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_until(cx, "the request", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Permission(_)))
        });
        let ask = index_of(cx, &o, &id, |e| matches!(e, Entry::Permission(_)));
        // The second option is "Always allow cargo test".
        click(cx, o.window, &format!("permission-{ask}-1"));
        let user = o.dir.path().join("user").join("settings.json");
        wait_until(cx, "the rule on disk", |_| {
            std::fs::read_to_string(&user).is_ok_and(|t| t.contains("\"folder\""))
        });
        let text = std::fs::read_to_string(user).unwrap();
        assert!(text.contains("\"pattern\": \"cargo test *\""), "{text}");
        assert!(text.contains("\"folder\""), "{text}");
    }

    #[gpui_kit::test]
    fn consecutive_tool_calls_share_one_line_on_the_timeline(cx: &mut TestAppContext) {
        let done = ToolStatus::Completed;
        let script = Script::new().on_prompt(
            "go",
            vec![
                Step::tool("t1", ToolKind::Read, "Read a.txt", done),
                Step::tool("t2", ToolKind::Run, "Run ls", done)
                    .command("ls")
                    .output(&["a.txt"]),
                Step::tool("t3", ToolKind::Run, "Run false", ToolStatus::Failed).command("false"),
                Step::say("m1", &["Now again."]),
                Step::tool("t4", ToolKind::Run, "Run ls", done).command("ls"),
            ],
        );
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_idle(cx, &o, &id);
        let tools: Vec<usize> = entries(cx, &o, &id)
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, Entry::Tool(_)))
            .map(|(i, _)| i)
            .collect();
        let [first, second, third, fourth] = tools[..] else {
            panic!("four tool calls: {tools:?}");
        };
        // Two groups, split by the agent's text; the first reports its failure.
        assert!(present(cx, o.window, &format!("tool-group-{first}")));
        assert!(present(cx, o.window, &format!("tool-group-failed-{first}")));
        assert!(!present(cx, o.window, &format!("tool-group-{second}")));
        assert!(present(cx, o.window, &format!("tool-group-{fourth}")));
        assert!(!present(
            cx,
            o.window,
            &format!("tool-group-failed-{fourth}")
        ));
        // Closed, no rows; open, a row per call, and a row opens its output.
        assert!(!present(cx, o.window, &format!("tool-{second}")));
        click(cx, o.window, &format!("tool-group-{first}"));
        for ix in [first, second, third] {
            assert!(present(cx, o.window, &format!("tool-{ix}")), "row {ix}");
        }
        assert!(!present(cx, o.window, &format!("tool-{fourth}")));
        click(cx, o.window, &format!("tool-{second}"));
        assert!(present(cx, o.window, &format!("tool-output-{second}")));
        click(cx, o.window, &format!("tool-group-{first}"));
        assert!(!present(cx, o.window, &format!("tool-{third}")));
    }

    #[gpui_kit::test]
    fn escape_denies_and_a_click_on_a_button_decides(cx: &mut TestAppContext) {
        let script = asking();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_until(cx, "the request", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Permission(_)))
        });
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("escape", cx));
        wait_idle(cx, &o, &id);
        assert!(
            log.calls()
                .iter()
                .any(|c| c.starts_with("permission:Reject")),
            "{:?}",
            log.calls()
        );

        send(cx, &o, &id, "go");
        wait_until(cx, "the second request", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Permission(r) if r.state == PermissionState::Pending))
        });
        let ask = entries(cx, &o, &id)
            .iter()
            .rposition(|e| matches!(e, Entry::Permission(_)))
            .unwrap();
        click(cx, o.window, &format!("permission-{ask}-0"));
        wait_idle(cx, &o, &id);
        assert!(log.calls().iter().any(|c| c == "permission:AllowOnce"));
    }

    #[gpui_kit::test]
    fn a_request_in_another_session_opens_the_dialog(cx: &mut TestAppContext) {
        let script = asking().on_prompt("quiet", vec![Step::say("q", &["ok"])]);
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let first = start(cx, &o, "quiet");
        wait_idle(cx, &o, &first);
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        click(cx, o.window, &format!("session-{}", first.0));
        // The prompt goes to the second session while the first is shown.
        let agents = agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, cx| a.send(&second, "go".into(), cx).unwrap()));
        wait_until(cx, "the dialog", |cx| present(cx, o.window, "dialog-allow"));
        click(cx, o.window, "dialog-deny");
        wait_idle(cx, &o, &second);
        assert!(
            log.calls()
                .iter()
                .any(|c| c.starts_with("permission:Reject"))
        );
    }

    /// `count` sessions that each ask when sent "go", after one that never
    /// asks and is the one on screen.
    fn off_screen_askers(
        cx: &mut TestAppContext,
        count: usize,
    ) -> (Opened, Script, Vec<SessionId>) {
        let script = asking().on_prompt("quiet", vec![Step::say("q", &["ok"])]);
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let first = start(cx, &o, "quiet");
        wait_idle(cx, &o, &first);
        let askers: Vec<SessionId> = (0..count)
            .map(|_| {
                let id = start(cx, &o, "");
                wait_idle(cx, &o, &id);
                id
            })
            .collect();
        click(cx, o.window, &format!("session-{}", first.0));
        (o, log, askers)
    }

    fn ask(cx: &mut TestAppContext, o: &Opened, id: &SessionId) {
        let agents = agents(cx, o);
        cx.update(|cx| agents.update(cx, |a, cx| a.send(id, "go".into(), cx).unwrap()));
    }

    /// Whether the session's request has reached the window.
    fn asked(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> bool {
        let agents = agents(cx, o);
        cx.update(|cx| {
            agents
                .read(cx)
                .session(id)
                .is_some_and(|s| s.pending_request().is_some())
        })
    }

    fn decisions(log: &Script) -> Vec<String> {
        log.calls()
            .into_iter()
            .filter(|c| c.starts_with("permission:"))
            .collect()
    }

    #[gpui_kit::test]
    fn enter_allows_once_only_after_the_dialog_has_been_open_a_moment(cx: &mut TestAppContext) {
        let (o, log, askers) = off_screen_askers(cx, 1);
        ask(cx, &o, &askers[0]);
        wait_until(cx, "the dialog", |cx| present(cx, o.window, "dialog-allow"));
        // A key typed for something else as the dialog appears decides nothing.
        with(cx, o.window, |w, cx| w.press("enter", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog-allow"));
        assert!(decisions(&log).is_empty());
        cx.executor().advance_clock(Duration::from_millis(600));
        with(cx, o.window, |w, cx| w.press("enter", cx));
        wait_idle(cx, &o, &askers[0]);
        assert_eq!(decisions(&log), ["permission:AllowOnce"]);
        // Gone once its exit transition has played.
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "dialog-allow"));
    }

    #[gpui_kit::test]
    fn a_click_on_allow_once_works_at_once_and_open_session_shows_the_asker(
        cx: &mut TestAppContext,
    ) {
        let (o, log, askers) = off_screen_askers(cx, 2);
        ask(cx, &o, &askers[0]);
        wait_until(cx, "the dialog", |cx| present(cx, o.window, "dialog-allow"));
        click(cx, o.window, "dialog-allow");
        wait_idle(cx, &o, &askers[0]);
        assert_eq!(decisions(&log), ["permission:AllowOnce"]);

        ask(cx, &o, &askers[1]);
        wait_until(cx, "the dialog", |cx| present(cx, o.window, "dialog-allow"));
        click(cx, o.window, "dialog-open-session");
        assert!(!present(cx, o.window, "dialog-allow"));
        assert_eq!(selected(cx, &o), askers[1]);
        // Its card still waits for the answer.
        assert_eq!(decisions(&log).len(), 1);
    }

    #[gpui_kit::test]
    fn two_requests_open_two_dialogs_one_after_the_other(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        let (o, log, askers) = off_screen_askers(cx, 2);
        ask(cx, &o, &askers[0]);
        wait_until(cx, "the first dialog", |cx| {
            present(cx, o.window, "dialog-allow")
        });
        ask(cx, &o, &askers[1]);
        wait_until(cx, "the second request", |cx| asked(cx, &o, &askers[1]));
        // Never two at once.
        let shown = with(cx, o.window, |w, _| w.find_all("dialog-allow").len());
        assert_eq!(shown, 1);
        click(cx, o.window, "dialog-deny");
        wait_idle(cx, &o, &askers[0]);
        // The one that waited opens now.
        wait_until(cx, "the second dialog", |cx| {
            present(cx, o.window, "dialog-allow")
        });
        click(cx, o.window, "dialog-allow");
        wait_idle(cx, &o, &askers[1]);
        assert_eq!(
            decisions(&log),
            ["permission:RejectOnce", "permission:AllowOnce"]
        );
        assert!(!present(cx, o.window, "dialog-allow"));
    }

    #[gpui_kit::test]
    fn a_waiting_request_that_no_longer_needs_a_dialog_opens_none(cx: &mut TestAppContext) {
        let (o, log, askers) = off_screen_askers(cx, 2);
        ask(cx, &o, &askers[0]);
        wait_until(cx, "the first dialog", |cx| {
            present(cx, o.window, "dialog-allow")
        });
        ask(cx, &o, &askers[1]);
        wait_until(cx, "the second request", |cx| asked(cx, &o, &askers[1]));
        // Its session comes on screen while it waits: the card is enough.
        let (shell, second) = (o.shell.clone(), askers[1].clone());
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.select_session(&second, w, cx))
        });
        click(cx, o.window, "dialog-deny");
        wait_idle(cx, &o, &askers[0]);
        cx.run_until_parked();
        assert!(!present(cx, o.window, "dialog-allow"));
        assert_eq!(decisions(&log), ["permission:RejectOnce"]);
    }

    #[gpui_kit::test]
    fn a_request_waits_for_any_open_dialog(cx: &mut TestAppContext) {
        let (o, _, askers) = off_screen_askers(cx, 1);
        with(cx, o.window, crate::dialog::about);
        cx.run_until_parked();
        ask(cx, &o, &askers[0]);
        wait_until(cx, "the request", |cx| asked(cx, &o, &askers[0]));
        assert!(!present(cx, o.window, "dialog-allow"));
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the dialog", |cx| present(cx, o.window, "dialog-allow"));
    }

    #[gpui_kit::test]
    fn a_write_lands_and_reject_all_reverts_it(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| write(proj, "a.txt", "old\n"));
        let path = o.proj().join("a.txt");
        let script = Script::new().on_prompt(
            "edit",
            vec![
                Step::Write {
                    path: path.clone(),
                    text: "new\n".into(),
                },
                Step::say("d", &["done"]),
            ],
        );
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "edit");
        wait_idle(cx, &o, &id);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\n");
        let summary = index_of(cx, &o, &id, |e| matches!(e, Entry::TurnSummary { .. }));
        assert!(present(cx, o.window, "changes-bar"));
        assert_eq!(label(cx, o.window, "changes-count"), "1 file changed");
        // Under the turn, when it ended.
        let end = index_of(cx, &o, &id, |e| matches!(e, Entry::TurnEnd { .. }));
        assert_eq!(end, summary + 1);
        let time = label(cx, o.window, &format!("turn-time-{end}"));
        // Its label is the tooltip's: the date and the zone.
        assert!(time.contains(", 20") && time.contains("UTC"), "{time:?}");
        click(cx, o.window, "review-diff");
        assert!(present(cx, o.window, "review-change-0"));
        assert_eq!(label(cx, o.window, "review-count"), "1 change in 1 file");
        click(cx, o.window, "review-reject-all");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old\n");
        assert_eq!(label(cx, o.window, "review-state-0"), "Rejected");
        // Undo puts the agent's text back (US3.6).
        click(cx, o.window, "review-undo-0");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\n");
        assert!(present(cx, o.window, "review-keep-0"));
        let chat = |cx: &mut TestAppContext| {
            let shell = o.shell.clone();
            cx.update(|cx| shell.update(cx, |s, cx| s.select_center(crate::CenterTab::Chat, cx)));
            cx.run_until_parked();
        };
        chat(cx);
        assert!(present(cx, o.window, "changes-bar"));
        // Session › Review Changes selects the same tab (US3.1).
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(crate::menus::ReviewChanges), cx)
        });
        cx.run_until_parked();
        let reviews = cx.update(|cx| {
            o.shell
                .read(cx)
                .diffs
                .read(cx)
                .tabs()
                .iter()
                .filter(|t| matches!(t.key, crate::diff_view::DiffKey::Review { .. }))
                .count()
        });
        assert_eq!(reviews, 1);
        // Once nothing is undecided the bar goes (FR-013).
        click(cx, o.window, "review-keep-all");
        chat(cx);
        assert!(!present(cx, o.window, "changes-bar"));
    }

    /// `030` User Story 3, Independent Test: decide by mouse and by keys in
    /// the Review diff; the chat's bar counts what is left.
    #[gpui_kit::test]
    fn the_review_diff_decides_changes_by_mouse_and_keys(cx: &mut TestAppContext) {
        let before: String = (1..=30).map(|n| format!("{n}\n")).collect();
        let after = before
            .replacen("\n2\n", "\ntwo\n", 1)
            .replacen("\n26\n", "\ntwenty-six\n", 1);
        let initial = before.clone();
        let o = open_with(cx, Script::new(), "", move |proj| {
            write(proj, "a.txt", &initial);
            write(proj, "b.txt", "b\n");
        });
        let (a, b) = (o.proj().join("a.txt"), o.proj().join("b.txt"));
        let script = Script::new().on_prompt(
            "edit",
            vec![
                Step::Write {
                    path: a.clone(),
                    text: after.clone(),
                },
                Step::Write {
                    path: b.clone(),
                    text: "B\n".into(),
                },
            ],
        );
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |ag, _| {
                ag.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "edit");
        wait_idle(cx, &o, &id);
        let shell = o.shell.clone();
        let sid = id.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_review(&sid, w, cx))
        });
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "review-count"), "3 changes in 2 files");
        // Reject the first change: the file loses it; Undo brings it back.
        click(cx, o.window, "review-reject-0");
        assert_eq!(
            std::fs::read_to_string(&a).unwrap(),
            before.replacen("\n26\n", "\ntwenty-six\n", 1)
        );
        click(cx, o.window, "review-undo-0");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), after);
        // Keys: Alt Down to the second change, keep it, focus moves on.
        let press = |cx: &mut TestAppContext, key: &str| {
            let key = key.to_owned();
            with(cx, o.window, move |w, cx| w.press(&key, cx));
            cx.run_until_parked();
        };
        press(cx, "alt-down");
        press(cx, KEEP_KEY);
        assert_eq!(label(cx, o.window, "review-state-1"), "Kept");
        assert_eq!(
            std::fs::read_to_string(&a).unwrap(),
            after,
            "Keep writes nothing"
        );
        // The reject key on the focused third change.
        press(cx, REJECT_KEY);
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b\n");
        assert_eq!(label(cx, o.window, "review-state-2"), "Rejected");
        press(cx, "alt-up");
        press(cx, KEEP_KEY);
        assert_eq!(label(cx, o.window, "review-count"), "0 changes in 0 files");
        // Decided blocks stay with their Undo (US3.12).
        assert!(present(cx, o.window, "review-undo-0"));
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.select_center(crate::CenterTab::Chat, cx)));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "changes-bar"));
        let pending = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .review
                .undecided()
        });
        assert!(pending.files.is_empty());
    }

    /// The row of tab `tab`'s Unified rows that draws `kind`'s line `n`.
    fn diff_row_of(
        cx: &mut TestAppContext,
        o: &Opened,
        kind: coris_git::LineKind,
        n: u32,
    ) -> (crate::diff_view::DiffId, usize) {
        use crate::diff_view::{DiffMode, DisplayRow};
        cx.update(|cx| {
            let diffs = o.shell.read(cx).diffs.read(cx);
            let tab = diffs.tabs().last().expect("a diff tab");
            let at = tab
                .data
                .rows(DiffMode::Unified)
                .iter()
                .position(|r| match r {
                    DisplayRow::Unified { file, hunk, line } => {
                        let l = &tab.data.diffs[*file].hunks[*hunk].lines[*line];
                        let no = match kind {
                            coris_git::LineKind::Removed => l.old_no,
                            _ => l.new_no,
                        };
                        l.kind == kind && no == Some(n)
                    }
                    _ => false,
                })
                .expect("the line is drawn");
            (tab.id, at)
        })
    }

    /// `030` User Story 2: comment on lines of the Review diff, edit,
    /// delete, discard and send them as one message; during a turn the
    /// message joins the queue.
    #[gpui_kit::test]
    fn line_comments_in_the_review_diff_go_out_as_one_message(cx: &mut TestAppContext) {
        let before: String = (1..=10).map(|n| format!("{n}\n")).collect();
        let after = before.replacen("\n3\n", "\nthree\n", 1);
        let initial = before.clone();
        let o = open_with(cx, Script::new(), "", move |proj| {
            write(proj, "a.txt", &initial)
        });
        let a = o.proj().join("a.txt");
        let script = Script::new()
            .on_prompt(
                "edit",
                vec![Step::Write {
                    path: a.clone(),
                    text: after.clone(),
                }],
            )
            .on_prompt("hold", vec![Step::say("h", &["one"]), Step::WaitCancel])
            .on_prompt("*", vec![Step::say("", &["ok"])]);
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |ag, _| {
                ag.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "edit");
        wait_idle(cx, &o, &id);
        click(cx, o.window, "review-diff");
        // US2.1, US2.2: the gutter button opens the field under the line.
        let (_, added) = diff_row_of(cx, &o, coris_git::LineKind::Added, 3);
        assert!(present(cx, o.window, &format!("comment-add-0-{added}")));
        click(cx, o.window, &format!("comment-add-0-{added}"));
        assert!(present(cx, o.window, "comment-field"));
        type_task(cx, o.window, "Keep the digit");
        click(cx, o.window, "comment-save");
        assert!(!present(cx, o.window, "comment-field"));
        assert_eq!(label(cx, o.window, "comment-place-1"), "line 3");
        assert_eq!(label(cx, o.window, "comment-text-1"), "Keep the digit");
        assert_eq!(label(cx, o.window, "comments-count"), "1 comment in 1 file");
        // A removed line is named as removed.
        let (_, removed) = diff_row_of(cx, &o, coris_git::LineKind::Removed, 3);
        click(cx, o.window, &format!("comment-add-0-{removed}"));
        type_task(cx, o.window, "Gone?");
        click(cx, o.window, "comment-save");
        assert_eq!(label(cx, o.window, "comment-place-2"), "removed line 3");
        assert_eq!(
            label(cx, o.window, "comments-count"),
            "2 comments in 1 file"
        );
        // US2.5: Edit changes the text; Delete removes the card.
        click(cx, o.window, "comment-edit-1");
        type_task(cx, o.window, " please");
        click(cx, o.window, "comment-save");
        assert_eq!(
            label(cx, o.window, "comment-text-1"),
            "Keep the digit please"
        );
        click(cx, o.window, "comment-delete-2");
        assert!(!present(cx, o.window, "comment-2"));
        // US2.5: Discard asks, then removes every draft.
        click(cx, o.window, "comments-discard");
        click(cx, o.window, "dialog-confirm");
        assert!(!present(cx, o.window, "comment-1"));
        assert!(!present(cx, o.window, "comments-bar"));
        // US2.6: a new draft is sent as one ordinary message.
        click(cx, o.window, &format!("comment-add-0-{added}"));
        type_task(cx, o.window, "Use a digit");
        click(cx, o.window, "comment-save");
        click(cx, o.window, "comments-send");
        wait_idle(cx, &o, &id);
        let sent = user_texts(cx, &o, &id).pop().unwrap();
        assert!(sent.contains("a.txt") && sent.contains("line 3"), "{sent}");
        assert!(sent.contains("Use a digit"), "{sent}");
        // Sent: greyed, no Edit; the bar goes.
        assert!(present(cx, o.window, "comment-3"));
        assert!(!present(cx, o.window, "comment-edit-3"));
        assert!(!present(cx, o.window, "comments-bar"));
        // US2.7: during a turn the comments join the queue.
        send_message(cx, &o, &id, "hold", false);
        wait_until(cx, "running", |cx| {
            state(cx, &o, &id) == SessionState::Running
        });
        let (_, row) = diff_row_of(cx, &o, coris_git::LineKind::Context, 4);
        click(cx, o.window, &format!("comment-add-0-{row}"));
        type_task(cx, o.window, "And here");
        click(cx, o.window, "comment-save");
        click(cx, o.window, "comments-send");
        let queued = queue_of(cx, &o, &id).0;
        assert_eq!(queued.len(), 1);
        assert!(queued[0].contains("And here"), "{queued:?}");
    }

    /// `030` US2.3: a drag over line numbers comments on the range.
    #[gpui_kit::test]
    fn a_drag_over_line_numbers_comments_on_a_range(cx: &mut TestAppContext) {
        let before: String = (1..=10).map(|n| format!("{n}\n")).collect();
        let after = before.replacen("\n3\n", "\nthree\n", 1);
        let initial = before.clone();
        let o = open_with(cx, Script::new(), "", move |proj| {
            write(proj, "a.txt", &initial)
        });
        let a = o.proj().join("a.txt");
        let script = Script::new().on_prompt(
            "edit",
            vec![Step::Write {
                path: a.clone(),
                text: after.clone(),
            }],
        );
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |ag, _| {
                ag.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "edit");
        wait_idle(cx, &o, &id);
        click(cx, o.window, "review-diff");
        let (_, from) = diff_row_of(cx, &o, coris_git::LineKind::Added, 3);
        let (_, to) = diff_row_of(cx, &o, coris_git::LineKind::Context, 5);
        let (from, to) = (
            format!("comment-add-0-{from}"),
            format!("comment-add-0-{to}"),
        );
        with(cx, o.window, move |w, cx| {
            w.render_frame(cx);
            let start = w.find(from).bounds().center();
            let end = w.find(to).bounds().center();
            w.drag(start, end, cx);
        });
        cx.run_until_parked();
        type_task(cx, o.window, "These three");
        click(cx, o.window, "comment-save");
        assert_eq!(label(cx, o.window, "comment-place-1"), "lines 3\u{2013}5");
        // US2.9: drafts come back with the session.
        forget_sessions(cx, &o);
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.restore_sessions(w, cx))
        });
        cx.run_until_parked();
        let shell = o.shell.clone();
        let sid = id.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_review(&sid, w, cx))
        });
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "comment-place-1"), "lines 3\u{2013}5");
        assert_eq!(label(cx, o.window, "comments-count"), "1 comment in 1 file");
    }

    /// `030` US2.1 in a Source Control diff: the folder's one session owns
    /// it; with a second session in the folder nobody does.
    #[gpui_kit::test]
    fn a_source_control_diff_takes_comments_for_the_folders_one_session(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = open_with(cx, script, "", |proj| {
            write(proj, "a.txt", "1\n2\n3\n");
            repo(proj);
            write(proj, "a.txt", "1\ntwo\n3\n");
        });
        let proj = o.proj();
        cx.update(|cx| o.shell.read(cx).state.set_trusted(&proj, true).unwrap());
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let shell = o.shell.clone();
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.open_diff(
                    crate::git_panel::OpenDiff {
                        repo: 0,
                        path: Some("a.txt".into()),
                        side: coris_git::DiffSide::Unstaged,
                    },
                    cx,
                )
            })
        });
        wait_until(cx, "the diff", |cx| {
            cx.update(|cx| {
                o.shell
                    .read(cx)
                    .diffs
                    .read(cx)
                    .tabs()
                    .last()
                    .is_some_and(|t| !t.data.diffs.is_empty())
            })
        });
        let (_, row) = diff_row_of(cx, &o, coris_git::LineKind::Added, 2);
        click(cx, o.window, &format!("comment-add-0-{row}"));
        type_task(cx, o.window, "Why?");
        click(cx, o.window, "comment-save");
        assert_eq!(label(cx, o.window, "comment-place-1"), "line 2");
        let agents_entity = agents(cx, &o);
        let drafts = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .comments
                .drafts()
        });
        assert_eq!(drafts, (1, 1));
        // A second session in the folder: no button (edge case).
        let other = start(cx, &o, "");
        wait_idle(cx, &o, &other);
        let shell = o.shell.clone();
        cx.update(|cx| {
            let tab = shell.read(cx).diffs.read(cx).tabs().last().unwrap().id;
            shell.update(cx, |s, cx| s.select_center(crate::CenterTab::Diff(tab), cx))
        });
        cx.run_until_parked();
        assert!(!present(cx, o.window, &format!("comment-add-0-{row}")));
    }

    /// The doc following shows, and its marked row.
    fn followed(cx: &mut TestAppContext, o: &Opened) -> Option<(PathBuf, Option<usize>, bool)> {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let (_, doc) = shell.follow_doc.clone()?;
            let editors = shell.editors.read(cx);
            let d = editors.doc(doc)?;
            Some((d.path.clone(), editors.follow_row(doc), d.preview_tab))
        })
    }

    /// `030` User Story 1, Independent Test: Ctrl Enter sends and follows;
    /// the editor shows each place marked in a preview tab right of the
    /// chat while the composer keeps the focus; the bar pauses, resumes
    /// and stops.
    #[gpui_kit::test]
    fn following_shows_each_place_the_agent_reads_or_edits(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| {
            write(proj, "a.rs", &"a\n".repeat(20));
            write(proj, "b.rs", &"b\n".repeat(10));
        });
        let (a, b) = (o.proj().join("a.rs"), o.proj().join("b.rs"));
        let done = ToolStatus::Completed;
        let script = Script::new()
            .on_prompt(
                "go",
                vec![
                    Step::tool("r", ToolKind::Read, "Read a.rs", done)
                        .locations(vec![a.clone()])
                        .line(10),
                    Step::Sleep(400),
                    Step::tool("e", ToolKind::Edit, "Edit b.rs", done)
                        .locations(vec![b.clone()])
                        .line(4),
                    Step::WaitCancel,
                ],
            )
            .on_prompt("*", vec![Step::say("", &["ok"])]);
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |ag, _| {
                ag.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let following = |cx: &mut TestAppContext| {
            cx.update(|cx| agents_entity.read(cx).session(&id).unwrap().info.follow)
        };
        assert!(!following(cx));
        // Enter sends without changing following.
        send(cx, &o, &id, "hello");
        wait_idle(cx, &o, &id);
        assert!(!following(cx));
        // Ctrl Enter: on, then sent (US1.2).
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.input("go", cx));
        with(cx, o.window, |w, cx| w.press("ctrl-enter", cx));
        cx.run_until_parked();
        assert!(following(cx));
        wait_until(cx, "a.rs", |cx| {
            followed(cx, &o).is_some_and(|(p, row, _)| p == a && row == Some(9))
        });
        // The crosshair is on, and so is Session › Follow the Agent (US1.9).
        assert_eq!(label(cx, o.window, "chat-follow"), "Following");
        let checked = cx.update(|cx| {
            o.shell
                .read(cx)
                .menu_state(cx)
                .checks
                .contains(&"menu::FollowAgent")
        });
        assert!(checked);
        let composer = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .composer
                .clone()
        });
        let composer_focused = |cx: &mut TestAppContext| {
            let composer = composer.clone();
            with(cx, o.window, move |w, cx| {
                gpui_kit::Focusable::focus_handle(composer.read(cx), cx).is_focused(w)
            })
        };
        assert!(composer_focused(cx), "the composer keeps the focus");
        // The file opened right of the chat, which stays in front.
        let (groups, center) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            (shell.groups.len(), shell.center)
        });
        assert_eq!((groups, center), (2, crate::CenterTab::Chat));
        let agent = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .info
                .agent_name
                .clone()
        });
        assert_eq!(
            label(cx, o.window, "follow-bar"),
            format!("Following {agent}")
        );
        // The next file takes the preview tab's place.
        wait_until(cx, "b.rs", |cx| {
            followed(cx, &o).is_some_and(|(p, row, _)| p == b && row == Some(3))
        });
        assert!(followed(cx, &o).unwrap().2, "a preview tab");
        assert_eq!(label(cx, o.window, "follow-place"), "b.rs:4");
        let a_open = cx.update(|cx| o.shell.read(cx).editors.read(cx).find(&a).is_some());
        assert!(!a_open, "the preview tab was reused");
        assert!(composer_focused(cx));
        assert_eq!(
            cx.update(|cx| o.shell.read(cx).groups.len()),
            2,
            "one split only"
        );
        // US1.6: the user's own input pauses; a click on the bar resumes.
        let doc = cx.update(|cx| o.shell.read(cx).follow_doc.clone().unwrap().1);
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.follow_input(doc, cx)));
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "follow-bar"), "Paused, click to resume");
        click(cx, o.window, "follow-bar");
        assert_eq!(
            label(cx, o.window, "follow-bar"),
            format!("Following {agent}")
        );
        // US1.9: Stop turns following off; the tab stays.
        click(cx, o.window, "follow-stop");
        assert!(!following(cx));
        assert!(!present(cx, o.window, "follow-bar"));
        assert_eq!(followed(cx, &o), None);
        let b_open = cx.update(|cx| o.shell.read(cx).editors.read(cx).find(&b).is_some());
        assert!(b_open);
        cx.update(|cx| agents_entity.read(cx).cancel(&id));
        wait_idle(cx, &o, &id);
    }

    /// `030` US1.7: typing in the preview tab makes it a normal tab; US1.8:
    /// the turn's end clears the mark and keeps the tab.
    #[gpui_kit::test]
    fn an_edit_keeps_the_preview_tab_and_the_turn_end_clears_the_mark(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| write(proj, "a.rs", "a\nb\n"));
        let a = o.proj().join("a.rs");
        let done = ToolStatus::Completed;
        let script = Script::new().on_prompt(
            "go",
            vec![
                Step::tool("r", ToolKind::Read, "Read a.rs", done).locations(vec![a.clone()]),
                Step::Sleep(300),
            ],
        );
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |ag, _| {
                ag.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.toggle_follow(&id, cx)));
        send(cx, &o, &id, "go");
        wait_until(cx, "a.rs", |cx| {
            followed(cx, &o).is_some_and(|(_, row, _)| row == Some(0))
        });
        let doc = cx.update(|cx| o.shell.read(cx).follow_doc.clone().unwrap().1);
        let state = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(doc)
                .unwrap()
                .state
                .clone()
        });
        with(cx, o.window, |w, cx| {
            state.update(cx, |s, cx| s.insert("x", w, cx));
        });
        cx.run_until_parked();
        let preview = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(doc)
                .unwrap()
                .preview_tab
        });
        assert!(!preview, "an edit makes it a normal tab");
        wait_idle(cx, &o, &id);
        assert_eq!(followed(cx, &o), None);
        let row = cx.update(|cx| o.shell.read(cx).editors.read(cx).follow_row(doc));
        assert_eq!(row, None);
        assert!(cx.update(|cx| o.shell.read(cx).editors.read(cx).doc(doc).is_some()));
        // Following stays on for the next turn (FR-001).
        assert!(cx.update(|cx| agents_entity.read(cx).session(&id).unwrap().info.follow));
    }

    /// `030` FR-005, SC-002, US1.10 and the missing-file edge case: the
    /// agent receives the same calls with following on; the first place
    /// shows at once while the user types in the composer; a file that is
    /// not there is skipped; following comes back with the session.
    #[gpui_kit::test]
    fn following_sends_nothing_more_and_keeps_the_composer(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| {
            write(proj, "a.rs", &"a\n".repeat(20))
        });
        let a = o.proj().join("a.rs");
        let missing = o.proj().join("missing.rs");
        let done = ToolStatus::Completed;
        let script = Script::new().on_prompt(
            "go",
            vec![
                Step::tool("r", ToolKind::Read, "Read a.rs", done)
                    .locations(vec![a.clone()])
                    .line(5),
                Step::Sleep(300),
                Step::tool("m", ToolKind::Read, "Read missing.rs", done)
                    .locations(vec![missing.clone()])
                    .line(2),
                Step::Sleep(300),
                Step::say("d", &["done"]),
            ],
        );
        let log = script.clone();
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |ag, _| {
                ag.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        // A turn with following off, then the same turn with it on.
        let before = log.calls().len();
        send(cx, &o, &id, "go");
        wait_idle(cx, &o, &id);
        let off: Vec<String> = log.calls()[before..].to_vec();
        assert_eq!(followed(cx, &o), None);
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.toggle_follow(&id, cx)));
        let before = log.calls().len();
        let sent = std::time::Instant::now();
        send(cx, &o, &id, "go");
        wait_until(cx, "a.rs", |cx| {
            followed(cx, &o).is_some_and(|(p, row, _)| p == a && row == Some(4))
        });
        assert!(
            sent.elapsed() <= std::time::Duration::from_millis(300),
            "the first place shows at once: {:?}",
            sent.elapsed()
        );
        // Typing goes on in the composer while the editor follows.
        with(cx, o.window, |w, cx| w.input("next", cx));
        cx.run_until_parked();
        wait_idle(cx, &o, &id);
        let on: Vec<String> = log.calls()[before..].to_vec();
        assert_eq!(on, off, "following changes nothing sent");
        let typed = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .composer
                .read(cx)
                .value()
                .to_string()
        });
        assert_eq!(typed, "next");
        // The missing file was skipped: nothing opened it.
        let opened = cx.update(|cx| o.shell.read(cx).editors.read(cx).find(&missing).is_some());
        assert!(!opened);
        // US1.10: following comes back on with the session.
        forget_sessions(cx, &o);
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.restore_sessions(w, cx))
        });
        cx.run_until_parked();
        assert!(cx.update(|cx| agents_entity.read(cx).session(&id).unwrap().info.follow));
    }

    /// `030` US1.3 and the session-switch edge case: a file open in a
    /// normal tab of the group is shown there, at an edit's first changed
    /// line; another session's moves wait until it is selected again.
    #[gpui_kit::test]
    fn following_uses_an_open_tab_and_only_the_selected_session(cx: &mut TestAppContext) {
        let old: String = (1..=10).map(|n| format!("{n}\n")).collect();
        let new = old.replacen("\n6\n", "\nsix\n", 1);
        let initial = old.clone();
        let o = open_with(cx, Script::new(), "", move |proj| {
            write(proj, "a.rs", &"a\n".repeat(20));
            write(proj, "b.rs", &initial);
        });
        let (a, b) = (o.proj().join("a.rs"), o.proj().join("b.rs"));
        let done = ToolStatus::Completed;
        let script = Script::new()
            .on_prompt(
                "first",
                vec![
                    Step::tool("r", ToolKind::Read, "Read a.rs", done)
                        .locations(vec![a.clone()])
                        .line(2),
                ],
            )
            .on_prompt(
                "edit",
                vec![
                    Step::tool("e", ToolKind::Edit, "Edit b.rs", done)
                        .locations(vec![b.clone()])
                        .diff(b.clone(), Some(&old), &new),
                    Step::Sleep(500),
                ],
            )
            .on_prompt(
                "later",
                vec![
                    Step::Sleep(300),
                    Step::tool("l", ToolKind::Read, "Read a.rs", done)
                        .locations(vec![a.clone()])
                        .line(7),
                    Step::WaitCancel,
                ],
            )
            .on_prompt("*", vec![Step::say("", &["ok"])]);
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |ag, _| {
                ag.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.toggle_follow(&id, cx)));
        send(cx, &o, &id, "first");
        wait_idle(cx, &o, &id);
        assert_eq!(cx.update(|cx| o.shell.read(cx).groups.len()), 2);
        // The user opens b.rs in a normal tab of the right group, then goes
        // back to the chat.
        let shell = o.shell.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| {
                s.open_file(b.clone(), w, cx);
                let doc = s.editors.read(cx).find(&b).unwrap();
                s.drop_tab(crate::CenterTab::File(doc), 1, None, w, cx);
                let main = s.groups.main();
                s.focus_group(main, w, cx);
            })
        });
        cx.run_until_parked();
        let normal = cx.update(|cx| o.shell.read(cx).editors.read(cx).find(&b).unwrap());
        send(cx, &o, &id, "edit");
        wait_until(cx, "b.rs", |cx| {
            followed(cx, &o).is_some_and(|(p, row, _)| p == b && row == Some(5))
        });
        let (doc, preview) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let doc = shell.follow_doc.clone().unwrap().1;
            (doc, shell.editors.read(cx).doc(doc).unwrap().preview_tab)
        });
        assert_eq!(doc, normal, "the open tab is used");
        assert!(!preview);
        wait_idle(cx, &o, &id);
        // A move while another session is selected waits for it.
        send(cx, &o, &id, "later");
        let other = start(cx, &o, "");
        wait_idle(cx, &o, &other);
        std::thread::sleep(std::time::Duration::from_millis(400));
        cx.run_until_parked();
        let shown = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .follow
                .shown()
                .cloned()
        });
        assert!(
            shown.is_none_or(|t| t.line != 7),
            "not moved while unselected"
        );
        click(cx, o.window, &format!("session-{}", id.0));
        wait_until(cx, "a.rs:7", |cx| {
            followed(cx, &o).is_some_and(|(p, row, _)| p == a && row == Some(6))
        });
        cx.update(|cx| agents_entity.read(cx).cancel(&id));
        wait_idle(cx, &o, &id);
    }

    /// `030`: changes stay undecided when the next turn starts; Clear
    /// Conversation still keeps them.
    #[gpui_kit::test]
    fn undecided_changes_stay_undecided_across_turns(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| write(proj, "a.txt", "old\n"));
        let path = o.proj().join("a.txt");
        let script = Script::new()
            .on_prompt(
                "edit",
                vec![Step::Write {
                    path: path.clone(),
                    text: "new\n".into(),
                }],
            )
            .on_prompt("next", vec![Step::say("m", &["ok"])]);
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "edit");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "next");
        wait_idle(cx, &o, &id);
        let pending = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                agents_entity
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .review
                    .pending(1)
            })
        };
        assert_eq!(pending(cx), 1);
        let composer = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .composer
                .clone()
        });
        cx.update(|cx| agents_entity.update(cx, |a, cx| a.clear(&id, composer, cx)));
        assert_eq!(pending(cx), 0);
    }

    #[gpui_kit::test]
    fn the_editor_marks_agent_hunks_and_keeps_or_rejects_at_the_cursor(cx: &mut TestAppContext) {
        let before: String = (1..=30).map(|n| format!("{n}\n")).collect();
        let after = before
            .replacen("\n2\n", "\ntwo\n", 1)
            .replacen("\n14\n", "\nfourteen\n", 1)
            .replacen("\n26\n", "\ntwenty-six\n", 1);
        let initial = before.clone();
        let o = open_with(cx, Script::new(), "", move |proj| {
            write(proj, "a.txt", &initial)
        });
        let path = o.proj().join("a.txt");
        let script = Script::new().on_prompt(
            "edit",
            vec![Step::Write {
                path: path.clone(),
                text: after.clone(),
            }],
        );
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "edit");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "agent-hunk-bar"));

        let shell = o.shell.clone();
        let p = path.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_file(p, w, cx))
        });
        cx.run_until_parked();
        let rows = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let shell = o.shell.read(cx);
                shell
                    .agent_hunks(&path, cx)
                    .into_iter()
                    .map(|h| h.hunk.rows)
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(rows(cx), vec![1..2, 13..14, 25..26]);
        assert!(present(cx, o.window, "agent-hunk-bar"));
        let place = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                o.shell
                    .read(cx)
                    .current_agent_hunk(cx)
                    .map(|(_, k, n)| (k, n))
            })
        };
        assert_eq!(place(cx), Some((1, 3)));

        // Reject in place undoes only the hunk at the cursor, in the buffer
        // and on disk.
        click(cx, o.window, "agent-hunk-reject");
        cx.run_until_parked();
        let expected = after.replacen("\ntwo\n", "\n2\n", 1);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        let text = cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            editors.text(editors.find(&path).unwrap(), cx).unwrap()
        });
        assert_eq!(text, expected);
        assert_eq!(rows(cx), vec![13..14, 25..26]);

        // The shortcut keeps the next one and leaves the file as it is.
        let key = KEEP_KEY;
        with(cx, o.window, |w, cx| w.press(key, cx));
        cx.run_until_parked();
        assert_eq!(rows(cx), vec![25..26]);
        assert_eq!(place(cx), Some((1, 1)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);

        click(cx, o.window, "agent-hunk-keep");
        cx.run_until_parked();
        assert!(rows(cx).is_empty());
        assert!(!present(cx, o.window, "agent-hunk-bar"));
    }

    #[gpui_kit::test]
    fn an_open_dirty_buffer_receives_the_write(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| write(proj, "a.txt", "old\n"));
        let path = o.proj().join("a.txt");
        let script = Script::new().on_prompt(
            "edit",
            vec![Step::Write {
                path: path.clone(),
                text: "agent\n".into(),
            }],
        );
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let shell = o.shell.clone();
        let p = path.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_file(p, w, cx))
        });
        cx.run_until_parked();
        let id = start(cx, &o, "edit");
        wait_idle(cx, &o, &id);
        let text = cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            let doc = editors.find(&path).unwrap();
            editors.text(doc, cx).unwrap()
        });
        assert_eq!(text, "agent\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "agent\n");
    }

    #[gpui_kit::test]
    fn stop_ends_the_turn_and_end_session_disables_the_composer(cx: &mut TestAppContext) {
        let script =
            Script::new().on_prompt("wait", vec![Step::say("w", &["Waiting"]), Step::WaitCancel]);
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "wait");
        wait_until(cx, "the turn", |cx| state(cx, &o, &id).is_live_turn());
        let agents_entity = agents(cx, &o);
        assert_eq!(
            cx.update(|cx| agents_entity.read(cx).running_titles().len()),
            1
        );
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        assert!(
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Notice(Notice::Stopped)))
        );

        send(cx, &o, &id, "wait");
        wait_until(cx, "the second turn", |cx| {
            state(cx, &o, &id).is_live_turn()
        });
        // Esc in an empty composer leaves the turn running; Stop ends it.
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(state(cx, &o, &id).is_live_turn());
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);

        click(cx, o.window, &format!("session-{}", id.0));
        with(cx, o.window, |w, cx| {
            w.right_click(format!("session-{}", id.0), cx)
        });
        cx.run_until_parked();
        click(cx, o.window, "menu-end");
        assert_eq!(state(cx, &o, &id), SessionState::Done);
        assert!(present(cx, o.window, "composer-hint"));
    }

    /// The row menu floats at the pointer: the rows under it stay where
    /// they were, and a click outside closes it (`037`).
    #[gpui_kit::test]
    fn the_row_menu_floats_over_the_rows_below(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        let top = |cx: &mut TestAppContext, id: &SessionId| {
            let row = format!("session-{}", id.0);
            with(cx, o.window, move |w, _| w.find(row).bounds().top())
        };
        let (a, b) = (top(cx, &first), top(cx, &second));
        let upper = if a < b { first.clone() } else { second.clone() };
        let lower = if a < b { second.clone() } else { first.clone() };
        let before = top(cx, &lower);
        with(cx, o.window, |w, cx| {
            w.right_click(format!("session-{}", upper.0), cx)
        });
        cx.run_until_parked();
        let menu = format!("session-menu-{}", upper.0);
        assert!(present(cx, o.window, &menu));
        assert_eq!(top(cx, &lower), before, "the row below did not move");
        click(cx, o.window, "session-menu-backdrop");
        assert!(!present(cx, o.window, &menu));
    }

    /// A fake agent that forks, closes and deletes sessions (`029`).
    pub(crate) fn side_script() -> Script {
        let mut script = Script::new()
            .on_prompt("wait", vec![Step::say("w", &["Waiting"]), Step::WaitCancel])
            .on_prompt("hello", vec![Step::say("h", &["Hi"])])
            .on_prompt("why", vec![Step::say("a", &["Because 402"])])
            .caps(false, false, true, true, false);
        script.delete = true;
        script
    }

    pub(crate) fn side_id(cx: &mut TestAppContext, o: &Opened, main: &SessionId) -> SessionId {
        let agents = agents(cx, o);
        cx.update(|cx| {
            agents
                .read(cx)
                .side_chat(main)
                .expect("a side chat")
                .view
                .info
                .id
                .clone()
        })
    }

    pub(crate) fn answered(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> bool {
        entries(cx, o, id)
            .iter()
            .any(|e| matches!(e, Entry::Agent { text, .. } if text.contains("Because 402")))
    }

    /// A side chat forks at its first question, answers beside the running
    /// session, and the session gains nothing (`029` US1).
    #[gpui_kit::test]
    fn a_side_chat_forks_at_its_first_question_and_leaves_the_session_alone(
        cx: &mut TestAppContext,
    ) {
        let script = side_script();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let main = start(cx, &o, "wait");
        wait_until(cx, "the turn", |cx| state(cx, &o, &main).is_live_turn());
        assert!(!present(cx, o.window, "side-chat"));
        click(cx, o.window, "side-chat-button");
        assert!(present(cx, o.window, "side-chat"));
        assert!(label(cx, o.window, "side-chat-intro").contains("up to now"));
        assert!(
            !log.calls().iter().any(|c| c.starts_with("session/fork")),
            "no fork before the first question"
        );
        let side = side_id(cx, &o, &main);
        send(cx, &o, &side, "why");
        wait_until(cx, "the answer", |cx| answered(cx, &o, &side));
        assert!(
            log.calls()
                .iter()
                .any(|c| c.starts_with("session/fork:") && c.ends_with(':'))
        );
        assert!(!label(cx, o.window, "side-chat-intro").contains("up to now"));
        assert!(state(cx, &o, &main).is_live_turn(), "the session runs on");
        assert!(!entries(cx, &o, &main).iter().any(|e| matches!(
            e,
            Entry::User { message, .. } if message.text == "why"
        )));
        // The side chat is not a session of the sidebar.
        assert!(!present(cx, o.window, &format!("session-{}", side.0)));
    }

    /// Two drafts at once share the agent's process, each reporting its own
    /// text and end; neither becomes a session, and both are closed with
    /// the agent and left out of its history (`031` T005).
    #[gpui_kit::test]
    fn drafts_run_hidden_side_by_side_and_report_by_tag(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt("commit", vec![Step::say("c", &["Add ", "drafts"])])
            .on_prompt("pr", vec![Step::say("p", &["Title\n\nBody"])]);
        let mut script = script;
        script.close = true;
        script.delete = true;
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let agents = agents(cx, &o);
        let seen: Rc<std::cell::RefCell<Vec<String>>> = Default::default();
        let sink = seen.clone();
        cx.update(|cx| {
            cx.subscribe(&agents, move |_, event, _| match event {
                AgentSessionsEvent::DraftText { tag, text } => {
                    sink.borrow_mut().push(format!("{tag:?} text {text}"))
                }
                AgentSessionsEvent::DraftEnded { tag, outcome } => {
                    sink.borrow_mut().push(format!("{tag:?} end {outcome:?}"))
                }
                _ => {}
            })
            .detach()
        });
        let root = o.proj().to_path_buf();
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.start_draft(
                    "fake",
                    &root,
                    "commit".into(),
                    DraftTag::Commit(root.clone()),
                    cx,
                )
                .unwrap();
                a.start_draft("fake", &root, "pr".into(), DraftTag::PullRequest(1), cx)
                    .unwrap();
            })
        });
        let tag = DraftTag::Commit(root.clone());
        wait_until(cx, "both drafts end", |cx| {
            cx.update(|cx| agents.read(cx).drafts.is_empty())
        });
        let seen = seen.borrow().clone();
        assert!(
            seen.contains(&format!("{tag:?} end Ok(\"Add drafts\")")),
            "{seen:#?}"
        );
        assert!(
            seen.contains(&format!("{tag:?} text Add drafts")),
            "{seen:#?}"
        );
        assert!(
            seen.contains(&"PullRequest(1) end Ok(\"Title\\n\\nBody\")".to_owned()),
            "{seen:#?}"
        );
        cx.update(|cx| {
            let a = agents.read(cx);
            assert!(a.sessions.is_empty());
            assert_eq!(a.processes.len(), 1);
            assert_eq!(a.hidden_forks.len(), 2);
        });
        assert_eq!(
            log.calls().iter().filter(|c| *c == "session/new").count(),
            2
        );
        // A draft ends before the agent has the request to close it.
        wait_until(cx, "both drafts to close", |_| {
            log.calls()
                .iter()
                .filter(|c| c.starts_with("session/close"))
                .count()
                >= 2
        });
    }

    /// Resolve with the session's agent: a hidden read-only fork answers,
    /// its proposal fills the Result, nothing is written and the session
    /// gains nothing; the fork is closed (`032` US5).
    #[gpui_kit::test]
    fn the_sessions_agent_resolves_a_merge_in_a_hidden_fork(cx: &mut TestAppContext) {
        let reply = "Merged.\n```conflict 1\nfn b() { 23 }\n```\n";
        let script = side_script().on_prompt("*", vec![Step::say("r", &[reply])]);
        let log = script.clone();
        let base = "fn a() {}\n\nfn b() { 1 }\n\nfn c() {}\n\nfn e() {}\n\nfn d() {}\n";
        let o = open_with(cx, script, "", |proj| {
            crate::merge_view::tests::stop_in_a_merge(
                proj,
                base,
                &base
                    .replace("{ 1 }", "{ 2 }")
                    .replace("d() {}", "d() { refund() }"),
                &base
                    .replace("{ 1 }", "{ 3 }")
                    .replace("d() {}", "d() { charge() }"),
            )
        });
        let main = start(cx, &o, "hello");
        wait_idle(cx, &o, &main);
        let before = entries(cx, &o, &main).len();
        let file = o.proj().join("src/mod.rs");
        let on_disk = std::fs::read_to_string(&file).unwrap();
        let shell = o.shell.clone();
        gpui_kit::AppContext::update_window(cx, o.window.into(), |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.open_merge(
                    crate::git_panel::OpenMerge {
                        repo: 0,
                        path: "src/mod.rs".into(),
                    },
                    window,
                    cx,
                )
            })
        })
        .unwrap();
        wait_until(cx, "the merge tab", |cx| {
            present(cx, o.window, "merge-toolbar-agent")
        });
        click(cx, o.window, "merge-toolbar-agent");
        wait_until(cx, "the proposal", |cx| {
            label(cx, o.window, "merge-label-0") == "Manually Edited"
        });
        assert_eq!(label(cx, o.window, "merge-label-1"), "No Changes Accepted");
        let result = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let crate::CenterTab::Merge(id) = shell.center else {
                return String::new();
            };
            shell.merge(id).unwrap().read(cx).doc().result().to_owned()
        });
        assert!(result.contains("fn b() { 23 }"), "{result}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), on_disk);
        assert_eq!(
            entries(cx, &o, &main).len(),
            before,
            "the session gains nothing"
        );
        assert!(log.calls().iter().any(|c| c.starts_with("session/fork:")));
        wait_until(cx, "the fork to close", |_| {
            log.calls().iter().any(|c| c.starts_with("session/close:"))
        });
        assert!(!present(cx, o.window, "side-chat"));
    }

    /// The selection menu and the command open it; a second Ask adds a
    /// quote; the border drags between 280 and 480 (`029` US1).
    #[gpui_kit::test]
    fn the_side_chat_opens_from_a_selection_and_the_command_and_resizes(cx: &mut TestAppContext) {
        let o = open_with(cx, side_script(), "", |_| {});
        let main = start(cx, &o, "hello");
        wait_idle(cx, &o, &main);
        let agents_entity = agents(cx, &o);
        let select = |cx: &mut TestAppContext, text: &str| {
            let (agents, main, text) = (agents_entity.clone(), main.clone(), text.to_owned());
            cx.update(|cx| {
                agents.update(cx, |a, cx| {
                    a.open_selection_menu(
                        &main,
                        SelectionMenu {
                            text,
                            at: gpui_kit::point(px(200.), px(200.)),
                            quotable: true,
                        },
                        cx,
                    )
                })
            });
            cx.run_until_parked();
        };
        select(cx, "402 when the provider declines");
        click(cx, o.window, "selection-side-chat");
        assert!(present(cx, o.window, "side-chat"));
        // The selection is quoted into the side chat's composer (`037`).
        let draft = |cx: &mut TestAppContext| {
            let (agents, main) = (agents_entity.clone(), main.clone());
            cx.update(|cx| {
                agents
                    .read(cx)
                    .side_chat(&main)
                    .map(|s| s.view.composer.read(cx).value().to_string())
                    .unwrap_or_default()
            })
        };
        assert_eq!(draft(cx), "> 402 when the provider declines\n\n");
        select(cx, "404 for an unknown order");
        click(cx, o.window, "selection-side-chat");
        assert_eq!(
            draft(cx),
            "> 402 when the provider declines\n\n> 404 for an unknown order\n\n",
            "one side chat per session"
        );

        let width = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, cx| {
                w.render_frame(cx);
                f32::from(w.find("side-chat").bounds().size.width)
            })
        };
        assert!((width(cx) - crate::theme::SIDE_CHAT_WIDTH).abs() < 1.);
        let drag = |cx: &mut TestAppContext, dx: f32| {
            with(cx, o.window, move |w, cx| {
                w.render_frame(cx);
                let from = w.find("side-chat-resize").bounds().center();
                w.drag(from, gpui_kit::point(from.x + px(dx), from.y), cx);
            });
            cx.run_until_parked();
        };
        drag(cx, -400.);
        assert!((width(cx) - crate::theme::SIDE_CHAT_MAX_WIDTH).abs() < 1.);
        drag(cx, 400.);
        assert!((width(cx) - crate::theme::SIDE_CHAT_MIN_WIDTH).abs() < 1.);

        // Closed at once without answers; the command opens it again.
        click(cx, o.window, "side-chat-close");
        assert!(!present(cx, o.window, "side-chat"));
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(crate::menus::OpenSideChat), cx)
        });
        cx.run_until_parked();
        assert!(present(cx, o.window, "side-chat"));
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "side-chat"), "Esc closes it");
        with(cx, o.window, |w, cx| {
            w.press(crate::menus::SIDE_CHAT_KEY, cx)
        });
        cx.run_until_parked();
        assert!(present(cx, o.window, "side-chat"), "and so does the key");
    }

    /// Without fork, or with only modes that act without asking, there is
    /// no side chat (`029` US1.9, Clarifications).
    #[gpui_kit::test]
    fn no_side_chat_without_fork_or_an_asking_mode(cx: &mut TestAppContext) {
        let no_fork = Script::new().on_prompt("hello", vec![Step::say("h", &["Hi"])]);
        let o = open_with(cx, no_fork, "", |_| {});
        let main = start(cx, &o, "hello");
        wait_idle(cx, &o, &main);
        assert!(!present(cx, o.window, "side-chat-button"));
        with(cx, o.window, |w, cx| {
            w.press(crate::menus::SIDE_CHAT_KEY, cx)
        });
        cx.run_until_parked();
        assert!(!present(cx, o.window, "side-chat"));

        let mut only_bypass = side_script();
        only_bypass.modes = vec![("bypassPermissions".into(), "Bypass Permissions".into())];
        let o = open_with(cx, only_bypass, "", |_| {});
        let main = start(cx, &o, "hello");
        wait_idle(cx, &o, &main);
        assert!(!present(cx, o.window, "side-chat-button"));
    }

    /// Insert puts an answer into the session's draft as a quote; nothing
    /// is sent (`029` US2).
    #[gpui_kit::test]
    fn insert_puts_an_answer_into_the_session_draft(cx: &mut TestAppContext) {
        let script = side_script();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let main = start(cx, &o, "hello");
        wait_idle(cx, &o, &main);
        click(cx, o.window, "side-chat-button");
        let side = side_id(cx, &o, &main);
        send(cx, &o, &side, "why");
        wait_until(cx, "the answer", |cx| answered(cx, &o, &side));
        wait_idle(cx, &o, &side);
        let reply = index_of(cx, &o, &side, |e| matches!(e, Entry::Agent { .. }));
        let prompts = log
            .calls()
            .iter()
            .filter(|c| c.starts_with("session/prompt"))
            .count();
        click(cx, o.window, &format!("side-chat-insert-{reply}"));
        let agents = agents(cx, &o);
        let draft = cx.update(|cx| {
            let composer = agents.read(cx).session(&main).unwrap().composer.clone();
            composer.read(cx).value().to_string()
        });
        assert_eq!(draft, "> Because 402\n\n");
        assert_eq!(
            log.calls()
                .iter()
                .filter(|c| c.starts_with("session/prompt"))
                .count(),
            prompts,
            "nothing is sent"
        );
    }

    /// Close asks once when there are answers and deletes the fork; Keep
    /// makes it a session of the sidebar (`029` US3).
    #[gpui_kit::test]
    fn closing_asks_once_and_deletes_and_keep_makes_a_session(cx: &mut TestAppContext) {
        let script = side_script();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let main = start(cx, &o, "hello");
        wait_idle(cx, &o, &main);
        click(cx, o.window, "side-chat-button");
        let side = side_id(cx, &o, &main);
        send(cx, &o, &side, "why");
        wait_until(cx, "the answer", |cx| answered(cx, &o, &side));
        wait_idle(cx, &o, &side);
        click(cx, o.window, "side-chat-close");
        assert!(present(cx, o.window, "dialog"), "asks first");
        assert!(present(cx, o.window, "side-chat"));
        click(cx, o.window, "dialog-confirm");
        assert!(!present(cx, o.window, "side-chat"));
        wait_until(cx, "the fork deleted", |_| {
            log.calls().iter().any(|c| c.starts_with("session/delete:"))
        });
        assert!(log.calls().iter().any(|c| c.starts_with("session/close:")));

        click(cx, o.window, "side-chat-button");
        let kept = side_id(cx, &o, &main);
        send(cx, &o, &kept, "why");
        wait_until(cx, "the answer", |cx| answered(cx, &o, &kept));
        wait_idle(cx, &o, &kept);
        click(cx, o.window, "side-chat-keep");
        assert!(!present(cx, o.window, "side-chat"));
        assert!(present(cx, o.window, &format!("session-{}", kept.0)));
        let agents = agents(cx, &o);
        cx.update(|cx| {
            let a = agents.read(cx);
            assert_eq!(a.session(&kept).unwrap().info.title, "Side: why");
            assert_eq!(a.selected_id(), Some(&main), "the session stays selected");
        });

        // Ending the session closes its side chat without asking.
        click(cx, o.window, "side-chat-button");
        assert!(present(cx, o.window, "side-chat"));
        cx.update(|cx| agents.update(cx, |a, cx| a.end(&main, cx)));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "side-chat"));
    }

    /// Stop Turn in the menus acts only while a turn runs (035 US3).
    #[gpui_kit::test]
    fn the_stop_turn_item_is_available_only_while_a_turn_runs(cx: &mut TestAppContext) {
        let script =
            Script::new().on_prompt("wait", vec![Step::say("w", &["Waiting"]), Step::WaitCancel]);
        let o = open_with(cx, script, "", |_| {});
        let available = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, cx| w.is_action_available(&StopTurn, cx))
        };
        assert!(!available(cx));
        let id = start(cx, &o, "wait");
        wait_until(cx, "the turn", |cx| state(cx, &o, &id).is_live_turn());
        assert!(available(cx));
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(StopTurn), cx)
        });
        wait_idle(cx, &o, &id);
        assert!(!available(cx));
    }

    /// ⌘N / Ctrl N opens a new session from anywhere, an editor included
    /// (035 R4).
    #[gpui_kit::test]
    fn the_new_session_key_opens_the_draft_from_an_editor(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| {
            write(proj, "a.rs", "fn a() {}\n")
        });
        let (shell, path) = (o.shell.clone(), o.proj().join("a.rs"));
        with(cx, o.window, move |window, cx| {
            shell.update(cx, |shell, cx| shell.open_file(path, window, cx))
        });
        cx.run_until_parked();
        assert!(!present(cx, o.window, "new-session-draft"));
        with(cx, o.window, |w, cx| w.press(NEW_SESSION_KEY, cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "new-session-draft"));
    }

    #[gpui_kit::test]
    fn the_composer_grows_with_its_text_up_to_a_share_of_the_chat(cx: &mut TestAppContext) {
        use gpui_kit::{Bounds, Pixels, px, size};
        let o = open_with(cx, streaming(), "", |_| {});
        cx.simulate_window_resize(o.window.into(), size(px(1200.), px(900.)));
        let id = start(cx, &o, "hello");
        wait_idle(cx, &o, &id);
        let agents = agents(cx, &o);
        let composer = cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone());
        let field: gpui_kit::ElementId = ("input", composer.entity_id()).into();
        let bounds = |cx: &mut TestAppContext, id: gpui_kit::ElementId| -> Bounds<Pixels> {
            cx.run_until_parked();
            with(cx, o.window, move |w, cx| {
                w.render_frame(cx);
                w.find(id).bounds()
            })
        };
        let field_height = |cx: &mut TestAppContext| bounds(cx, field.clone()).size.height;
        // The text field stays inside the composer, within its share.
        let fits = |cx: &mut TestAppContext| {
            let text = bounds(cx, field.clone());
            let frame = bounds(cx, "composer".into());
            let chat = bounds(cx, "chat-view".into()).size.height;
            assert!(
                text.bottom() <= frame.bottom(),
                "{text:?} spills out of {frame:?}"
            );
            let rows = cx.update(|cx| composer.read(cx).input_bounds().size.height);
            assert!(
                rows <= chat * crate::theme::COMPOSER_MAX_SHARE,
                "{rows:?} in {chat:?}"
            );
            cx.update(|cx| {
                let state = composer.read(cx);
                let (caret, _) = state.cursor_layout().expect("a laid-out caret");
                let top = caret.top() + state.scroll_offset().y;
                let view = state.input_bounds();
                assert!(top >= view.top() && top + caret.size.height <= view.bottom());
            });
        };
        let line = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, cx| {
                w.press("shift-enter", cx);
                w.input("more", cx);
            });
        };
        focus_composer(cx, &o, &id);
        let empty = field_height(cx);
        with(cx, o.window, |w, cx| w.input("one", cx));
        line(cx);
        assert_eq!(field_height(cx), empty, "two rows fit");
        line(cx);
        let three = field_height(cx);
        assert!(three > empty, "a third row grows it");
        for _ in 0..60 {
            line(cx);
        }
        let tall = field_height(cx);
        assert!(tall > three);
        fits(cx);
        // A shorter window lowers the cap, a taller one raises it again.
        cx.simulate_window_resize(o.window.into(), size(px(1200.), px(500.)));
        let short = field_height(cx);
        assert!(short < tall, "{short:?} < {tall:?}");
        fits(cx);
        cx.simulate_window_resize(o.window.into(), size(px(1200.), px(900.)));
        assert_eq!(field_height(cx), tall);
        fits(cx);
        // Sending empties it back to two rows.
        with(cx, o.window, |w, cx| w.press("enter", cx));
        assert_eq!(field_height(cx), empty);
    }

    #[gpui_kit::test]
    fn the_status_line_shows_while_a_turn_runs_and_stops_it(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt(
                "run",
                vec![
                    Step::tool("t1", ToolKind::Run, "Run cargo test", ToolStatus::Running)
                        .command("cargo test"),
                    Step::WaitCancel,
                ],
            )
            .on_prompt("think", vec![Step::think(&["Hmm"]), Step::WaitCancel])
            .on_prompt("say", vec![Step::say("s", &["Typing"]), Step::WaitCancel])
            .on_prompt("ask", vec![Step::ask_command("t2", "ls"), Step::WaitCancel]);
        let o = open_with(cx, script, "", |_| {});
        // A running tool call: a verb, not the call its group line already
        // names, with the clock right after it; Stop ends the turn.
        let id = start(cx, &o, "run");
        wait_until(cx, "the verb", |cx| present(cx, o.window, "status-verb"));
        let verb = label(cx, o.window, "status-verb");
        assert!(
            verb.ends_with('\u{2026}') && !verb.contains("cargo"),
            "{verb}"
        );
        assert!(label(cx, o.window, "status-elapsed").ends_with('s'));
        assert!(!present(cx, o.window, "status-stop"));
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "chat-status"));
        // Also under reduce motion.
        cx.update(|cx| cx.set_reduce_motion(true));
        send(cx, &o, &id, "think");
        wait_until(cx, "the verb", |cx| present(cx, o.window, "status-verb"));
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        // Shown while the agent's text streams in, hidden while a card waits.
        send(cx, &o, &id, "say");
        wait_until(cx, "the text", |cx| {
            matches!(entries(cx, &o, &id).last(), Some(Entry::Agent { .. }))
        });
        assert!(present(cx, o.window, "chat-status"));
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "ask");
        wait_until(cx, "the card", |cx| {
            state(cx, &o, &id) == SessionState::NeedsApproval
        });
        assert!(!present(cx, o.window, "chat-status"));
    }

    #[gpui_kit::test]
    fn the_status_line_sits_under_the_last_entry(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt(
            "run",
            vec![
                Step::tool("t1", ToolKind::Run, "Run cargo test", ToolStatus::Running)
                    .command("cargo test"),
                Step::WaitCancel,
            ],
        );
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "run");
        wait_until(cx, "the status line", |cx| {
            present(cx, o.window, "chat-status")
        });
        let (status, composer) = with(cx, o.window, |w, _| {
            (
                w.find("chat-status".to_owned()).bounds(),
                w.find("composer".to_owned()).bounds(),
            )
        });
        // A short transcript leaves room: the line follows the text, not
        // the composer.
        assert!(
            composer.top() - status.bottom() > gpui_kit::px(100.),
            "{status:?} {composer:?}"
        );
        // The clock counts while the turn runs.
        let before = label(cx, o.window, "status-elapsed");
        std::thread::sleep(Duration::from_millis(1100));
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        let after = label(cx, o.window, "status-elapsed");
        assert_ne!(before, after);
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "chat-status"));
    }

    fn title(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
        let agents = agents(cx, o);
        cx.update(|cx| agents.read(cx).session(id).unwrap().info.title.clone())
    }

    #[gpui_kit::test]
    fn the_first_message_names_a_session_until_the_agent_titles_it(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt(
                "Fix tax rounding\nin the invoice",
                vec![Step::say("", &["ok"])],
            )
            .on_prompt("go on", vec![Step::Title("Tax rounding fix".into())])
            .on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        assert_eq!(title(cx, &o, &id), NEW_SESSION);
        send(cx, &o, &id, "Fix tax rounding\nin the invoice");
        wait_idle(cx, &o, &id);
        assert_eq!(title(cx, &o, &id), "Fix tax rounding");
        // The agent's title wins, and later messages keep it.
        send(cx, &o, &id, "go on");
        wait_until(cx, "the agent's title", |cx| {
            title(cx, &o, &id) == "Tax rounding fix"
        });
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "more");
        wait_idle(cx, &o, &id);
        assert_eq!(title(cx, &o, &id), "Tax rounding fix");
    }

    #[gpui_kit::test]
    fn a_slash_lists_the_agents_commands_and_picks_one(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt(
                "hi",
                vec![Step::Commands(vec![
                    ("review".into(), "Review the changes".into(), None),
                    (
                        "speckit-plan".into(),
                        "Plan a feature".into(),
                        Some("feature".into()),
                    ),
                    ("init".into(), "Write CLAUDE.md".into(), None),
                ])],
            )
            .on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        // No commands yet, no button.
        assert!(!present(cx, o.window, "composer-commands"));
        send(cx, &o, &id, "hi");
        wait_idle(cx, &o, &id);
        // The update and the end of the turn arrive by different paths, in
        // either order.
        wait_until(cx, "the commands", |cx| {
            present(cx, o.window, "composer-commands")
        });
        let agents = agents(cx, &o);
        let composer = cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone());
        let text = |cx: &mut TestAppContext| cx.update(|cx| composer.read(cx).value().to_string());
        let type_text = |cx: &mut TestAppContext, t: &str| {
            let t = t.to_owned();
            with(cx, o.window, |w, cx| w.input(&t, cx));
            cx.run_until_parked();
        };
        let clear = |cx: &mut TestAppContext| {
            let composer = composer.clone();
            with(cx, o.window, move |w, cx| {
                composer.update(cx, |c, cx| c.set_value("", w, cx))
            });
        };
        let press = |cx: &mut TestAppContext, key: &str| {
            let key = key.to_owned();
            with(cx, o.window, |w, cx| w.press(&key, cx));
            cx.run_until_parked();
        };

        // A slash opens the menu with every command; more text filters it
        // and ⏎ puts the command in, without sending.
        focus_composer(cx, &o, &id);
        type_text(cx, "/");
        assert!(present(cx, o.window, "commands-menu"));
        assert!(present(cx, o.window, "command-2"));
        type_text(cx, "pl");
        assert!(present(cx, o.window, "command-0"));
        assert!(!present(cx, o.window, "command-1"));
        press(cx, "enter");
        assert_eq!(text(cx), "/speckit-plan ");
        assert!(!present(cx, o.window, "commands-menu"));
        assert_eq!(state(cx, &o, &id), SessionState::Idle);
        let sent = entries(cx, &o, &id)
            .iter()
            .filter(|e| matches!(e, Entry::User { .. }))
            .count();
        assert_eq!(sent, 1);

        // The arrows move the highlight, wrapping; ⇥ picks too.
        clear(cx);
        type_text(cx, "/");
        press(cx, "up");
        press(cx, "tab");
        assert_eq!(text(cx), "/init ");

        // Esc closes the menu and keeps the text.
        clear(cx);
        type_text(cx, "/re");
        press(cx, "escape");
        assert!(!present(cx, o.window, "commands-menu"));
        assert_eq!(text(cx), "/re");

        // The button opens it over typed text; a click puts the command
        // before that text.
        clear(cx);
        type_text(cx, "the tax code");
        click(cx, o.window, "composer-commands");
        assert!(present(cx, o.window, "commands-menu"));
        click(cx, o.window, "command-0");
        assert_eq!(text(cx), "/review the tax code");

        // On an empty composer the button types the slash.
        clear(cx);
        click(cx, o.window, "composer-commands");
        assert_eq!(text(cx), "/");
        assert!(present(cx, o.window, "commands-menu"));

        // ⏎ with nothing listed sends the text as typed.
        type_text(cx, "zz");
        assert!(present(cx, o.window, "commands-menu"));
        press(cx, "enter");
        wait_until(cx, "the message", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::User { message, .. } if message.text == "/zz"))
        });
        assert_eq!(text(cx), "");
    }

    /// In a trusted folder the draft starts its agent without a prompt, so
    /// a slash lists the commands and skills it offers there before the
    /// first message; an untrusted folder starts nothing (`043`).
    #[gpui_kit::test]
    fn the_draft_starts_its_agent_early_for_the_commands(cx: &mut TestAppContext) {
        let mut script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        script.before_new = vec![Step::Commands(vec![
            ("review".into(), "Review the changes".into(), None),
            ("speckit-plan".into(), "Plan a feature".into(), None),
        ])];
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-where", "draft-where-folder");
        wait_until(cx, "the warm session's commands", |cx| {
            let shell = o.shell.read_with(cx, |s, _| s.agents.clone());
            let root = o.proj();
            shell.read_with(cx, |a, _| !a.warm_commands("fake", &root).is_empty())
        });
        type_task(cx, o.window, "/");
        assert!(present(cx, o.window, "commands-menu"));
        assert!(present(cx, o.window, "command-1"));
        assert!(
            !log.calls().iter().any(|c| c.starts_with("session/prompt")),
            "no token spent before the first message"
        );
        assert!(cx.update(|cx| o.shell.read(cx).agents.read(cx).sessions().is_empty()));

        // Untrusted: closing the draft and opening it again starts nothing.
        click(cx, o.window, "draft-close");
        let opened = log.calls().iter().filter(|c| *c == "session/new").count();
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                let root = s.workspace.projects[0].root.clone();
                s.state.set_trusted(&root, false).unwrap();
            })
        });
        click(cx, o.window, "new-session");
        cx.run_until_parked();
        assert_eq!(
            log.calls().iter().filter(|c| *c == "session/new").count(),
            opened
        );
    }

    /// A new session's draft has no agent running yet: a slash lists what
    /// the same agent last offered in the same folder.
    #[gpui_kit::test]
    fn a_slash_in_the_draft_lists_the_commands_last_offered_in_the_folder(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt(
                "hi",
                vec![Step::Commands(vec![
                    ("review".into(), "Review the changes".into(), None),
                    (
                        "speckit-plan".into(),
                        "Plan a feature".into(),
                        Some("feature".into()),
                    ),
                ])],
            )
            .on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = open_with(cx, script, "", |_| {});
        // Before any session offered commands, a slash opens nothing.
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-where", "draft-where-folder");
        type_task(cx, o.window, "/");
        assert!(!present(cx, o.window, "commands-menu"));
        let draft = cx.update(|cx| o.shell.read(cx).draft.clone().expect("a draft"));
        with(cx, o.window, |w, cx| {
            draft.update(cx, |d, cx| {
                d.task.update(cx, |t, cx| t.set_value("", w, cx))
            })
        });
        send_draft(cx, &o);
        wait_until(cx, "the draft to become a session", |cx| {
            !present(cx, o.window, "new-session-draft")
        });
        let first = selected(cx, &o);
        wait_idle(cx, &o, &first);
        send(cx, &o, &first, "hi");
        wait_until(cx, "the commands", |cx| {
            present(cx, o.window, "composer-commands")
        });

        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-where", "draft-where-folder");
        type_task(cx, o.window, "/");
        assert!(present(cx, o.window, "commands-menu"));
        assert!(present(cx, o.window, "command-1"));
        type_text_and_press(cx, &o, "pl", "enter");
        let draft = cx.update(|cx| o.shell.read(cx).draft.clone().expect("a draft"));
        let task = |cx: &mut TestAppContext| {
            cx.update(|cx| draft.read(cx).task.read(cx).value().to_string())
        };
        assert_eq!(task(cx), "/speckit-plan ");
        assert!(!present(cx, o.window, "commands-menu"));
        // Esc closes it and keeps the text.
        type_text_and_press(cx, &o, "x /re", "escape");
        assert!(!present(cx, o.window, "commands-menu"));
        assert_eq!(task(cx), "/speckit-plan x /re");
    }

    fn type_text_and_press(cx: &mut TestAppContext, o: &Opened, text: &str, key: &str) {
        type_task(cx, o.window, text);
        let key = key.to_owned();
        with(cx, o.window, |w, cx| w.press(&key, cx));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn the_sessions_header_counts_and_the_pill_cycles_through_waiting_sessions(
        cx: &mut TestAppContext,
    ) {
        let script = Script::new()
            .on_prompt("wait", vec![Step::say("w", &["Waiting"]), Step::WaitCancel])
            .on_prompt("ask", vec![Step::ask_command("t", "ls"), Step::WaitCancel]);
        let o = open_with(cx, script, "", |_| {});
        // The title bar has no workspace chip, counters or mark any more
        // (`003` FR-009, T031).
        for id in [
            "command-center-box",
            "toggle-sessions-sidebar",
            "toggle-panel",
            "toggle-right-sidebar",
            "title-settings",
        ] {
            assert!(present(cx, o.window, id), "{id}");
        }
        for id in ["workspace-chip", "running-counter", "approval-counter"] {
            assert!(!present(cx, o.window, id), "{id}");
        }
        // Nothing runs, nothing waits: both counts are hidden.
        assert!(!present(cx, o.window, "sessions-running"));
        assert!(!present(cx, o.window, "sessions-needs-you"));

        let running = start(cx, &o, "wait");
        wait_until(cx, "the turn", |cx| state(cx, &o, &running).is_live_turn());
        assert!(present(cx, o.window, "sessions-running"));
        assert_eq!(
            label(cx, o.window, "sessions-running"),
            "1 session running: wait"
        );
        assert!(!present(cx, o.window, "sessions-needs-you"));

        let first = start(cx, &o, "ask");
        wait_until(cx, "the first request", |cx| {
            state(cx, &o, &first) == SessionState::NeedsApproval
        });
        let second = start(cx, &o, "ask");
        wait_until(cx, "the second request", |cx| {
            state(cx, &o, &second) == SessionState::NeedsApproval
        });
        assert!(
            label(cx, o.window, "sessions-needs-you")
                .starts_with("2 sessions need you: go to the next ("),
        );

        // From the running session, the oldest waiting one first; then the
        // pill cycles, and the key does the same.
        click(cx, o.window, &format!("session-{}", running.0));
        assert_eq!(selected(cx, &o), running);
        click(cx, o.window, "sessions-needs-you");
        assert_eq!(selected(cx, &o), first);
        click(cx, o.window, "sessions-needs-you");
        assert_eq!(selected(cx, &o), second);
        focus_composer(cx, &o, &second);
        with(cx, o.window, |w, cx| w.press(NEXT_WAITING_KEY, cx));
        cx.run_until_parked();
        assert_eq!(selected(cx, &o), first);
    }

    #[gpui_kit::test]
    fn shell_keys_work_after_leaving_a_session_whose_composer_had_focus(cx: &mut TestAppContext) {
        let o = open_with(cx, streaming(), "", |_| {});
        let first = start(cx, &o, "one");
        wait_idle(cx, &o, &first);
        let second = start(cx, &o, "two");
        wait_idle(cx, &o, &second);
        focus_composer(cx, &o, &second);
        // The composer that holds the focus is no longer drawn.
        click(cx, o.window, &format!("session-{}", first.0));
        assert_eq!(selected(cx, &o), first);
        cx.run_until_parked();
        with(cx, o.window, |w, cx| w.press("ctrl-`", cx));
        cx.run_until_parked();
        let shell = o.shell.clone();
        assert_eq!(
            cx.update(|cx| shell.read(cx).center),
            crate::CenterTab::Terminal
        );
    }

    #[gpui_kit::test]
    fn the_sidebar_shows_each_agents_tightest_limit_and_its_popover(cx: &mut TestAppContext) {
        let mut script = streaming();
        script.quota = Some(vec![(
            "Plan usage".into(),
            vec![
                ("5-hour limit".into(), 38, Some(8_040)),
                ("Weekly limit".into(), 82, None),
            ],
        )]);
        let o = open_with(cx, script, "", |_| {});
        // No process yet: no meter, and nothing is started to get one.
        assert!(present(cx, o.window, "agent-usage-fake"));
        assert!(!present(cx, o.window, "agent-usage-percent-fake"));
        let id = start(cx, &o, "hello");
        wait_idle(cx, &o, &id);
        wait_until(cx, "the meter", |cx| {
            present(cx, o.window, "agent-usage-percent-fake")
        });
        click(cx, o.window, "agent-usage-fake");
        assert!(present(cx, o.window, "agent-usage-popover"));
        assert!(present(cx, o.window, "agent-usage-limits"));
        assert!(present(cx, o.window, "agent-usage-local"));
        // A built-in that is not installed says so on its row and its tab.
        click(cx, o.window, "agent-usage-tab-claude-code");
        assert!(present(cx, o.window, "agent-usage-missing"));
        assert!(!present(cx, o.window, "agent-usage-limits"));
        click(cx, o.window, "agent-usage-close");
        assert!(!present(cx, o.window, "agent-usage-popover"));
        focus_composer(cx, &o, &id);
        click(cx, o.window, "agent-usage-fake");
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "agent-usage-popover"));
        // Esc closed the popover only; the session is still idle.
        assert_eq!(state(cx, &o, &id), SessionState::Idle);
    }

    #[gpui_kit::test]
    fn sessions_are_saved_restored_and_continue_without_duplicates(cx: &mut TestAppContext) {
        let script = streaming()
            .on_prompt("more", vec![Step::say("m2", &["More."])])
            .supports_load(true, vec![Step::say("m1", &["Hello there."])]);
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "hello");
        wait_idle(cx, &o, &id);
        let before = entries(cx, &o, &id).len();
        // A second session, ended by the user before Coris quits.
        let ended = start(cx, &o, "");
        wait_idle(cx, &o, &ended);
        let agents_entity = agents(cx, &o);
        cx.update(|cx| agents_entity.update(cx, |a, cx| a.end(&ended, cx)));
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.flush_sessions(cx)));
        // A fresh list, as after a restart: shown from the saved copy.
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.shutdown_all();
                a.sessions.clear();
                a.selected = None;
            })
        });
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.restore_sessions(w, cx))
        });
        cx.run_until_parked();
        // FR-005a: the one that was open reads Idle with its process
        // stopped, as after the idle stop; the one the user ended, Ended.
        assert_eq!(state(cx, &o, &id), SessionState::Idle);
        assert_eq!(state(cx, &o, &ended), SessionState::Done);
        assert_eq!(entries(cx, &o, &id).len(), before);
        let row = format!("session-{}", id.0);
        assert!(present(cx, o.window, &row));
        assert!(present(
            cx,
            o.window,
            &format!("session-disconnected-{}", id.0)
        ));
        assert!(!present(
            cx,
            o.window,
            &format!("session-disconnected-{}", ended.0)
        ));
        with(cx, o.window, |w, cx| w.right_click(row.clone(), cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "menu-end"));
        assert!(present(cx, o.window, "menu-reconnect"));
        assert!(!present(cx, o.window, "menu-delete"), "only ended sessions");
        click(cx, o.window, &row);
        assert!(!present(cx, o.window, "menu-end"));

        send(cx, &o, &id, "more");
        wait_idle(cx, &o, &id);
        let all = entries(cx, &o, &id);
        let hellos = all
            .iter()
            .filter(|e| matches!(e, Entry::Agent { text, .. } if text == "Hello there."))
            .count();
        assert_eq!(hellos, 1, "{all:#?}");
        assert!(
            all.iter()
                .any(|e| matches!(e, Entry::Agent { text, .. } if text == "More."))
        );
        assert!(
            log.calls().iter().any(|c| c.starts_with("session/load")),
            "{:?}",
            log.calls()
        );
        // FR-018: prompts only for what the user sent.
        let prompts: Vec<_> = log
            .calls()
            .into_iter()
            .filter(|c| c.starts_with("session/prompt"))
            .collect();
        assert_eq!(prompts, ["session/prompt:hello", "session/prompt:more"]);
    }

    #[gpui_kit::test]
    fn opening_a_workspace_lists_its_sessions_and_only_them(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let (proj, other) = (o.proj(), o.dir.path().join("other"));
        std::fs::create_dir_all(&other).unwrap();
        let shell = o.shell.clone();
        let open = |cx: &mut TestAppContext, folder: PathBuf| {
            with(cx, o.window, |w, cx| {
                shell.update(cx, |s, cx| {
                    s.open_workspace(coris_workspace::Workspace::single(folder), w, cx)
                })
            });
            cx.run_until_parked();
        };
        let ids = |cx: &mut TestAppContext| {
            let agents = agents(cx, &o);
            cx.update(|cx| {
                agents
                    .read(cx)
                    .sessions()
                    .iter()
                    .map(|s| s.info.id.clone())
                    .collect::<Vec<_>>()
            })
        };
        // Another workspace: none of this one's sessions.
        open(cx, other);
        assert!(ids(cx).is_empty());
        // Back again, as from the welcome screen: its session, as Idle.
        open(cx, proj);
        assert_eq!(ids(cx), std::slice::from_ref(&id));
        assert_eq!(state(cx, &o, &id), SessionState::Idle);
    }

    #[gpui_kit::test]
    fn opening_a_workspace_with_a_live_session_asks_then_stops_it(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let key = cx.update(|cx| o.shell.read(cx).workspace.key().unwrap());
        let other = o.dir.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        let shell = o.shell.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_path_or_notify(&other, w, cx))
        });
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog-confirm"));
        // Nothing changes until the user confirms.
        assert_eq!(state(cx, &o, &id), SessionState::Idle);
        cx.update(|cx| assert_eq!(shell.read(cx).workspace.projects[0].root, o.proj()));
        click(cx, o.window, "dialog-confirm");
        cx.update(|cx| {
            assert_eq!(
                shell.read(cx).workspace.projects[0].root,
                other.canonicalize().unwrap()
            )
        });
        let agents = agents(cx, &o);
        cx.update(|cx| assert!(agents.read(cx).sessions().is_empty()));
        assert!(!cx.update(|cx| agents.read(cx).is_running("fake")));
        let saved = cx.update(|cx| shell.read(cx).state.load_sessions(&key).unwrap());
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id(), id.0);
    }

    #[gpui_kit::test]
    fn quitting_with_a_live_session_asks_and_saves(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let shell = o.shell.clone();
        let close = with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.close_requested(w, cx))
        });
        assert!(!close);
        assert!(present(cx, o.window, "dialog-confirm"));
        click(cx, o.window, "dialog-confirm");
        let key = cx.update(|cx| shell.read(cx).workspace.key().unwrap());
        let saved = cx.update(|cx| shell.read(cx).state.load_sessions(&key).unwrap());
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id(), id.0);
    }

    #[gpui_kit::test]
    fn the_history_lists_sessions_and_opens_one_an_agent_listed(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let root = cx.update(|cx| o.shell.read(cx).workspace.projects[0].root.clone());
        let mut script = Script::new().supports_load(true, vec![Step::say("", &["from the CLI"])]);
        script.listed = vec![(
            "cli-1".into(),
            root.clone(),
            "Fix tax rounding".into(),
            "2026-12-01T10:00:00Z".into(),
        )];
        let calls = script.clone();
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()));
            })
        });

        // Without a running agent, only Coris's own sessions; nothing starts.
        click(cx, o.window, "session-history");
        assert!(present(cx, o.window, "session-history-popover"));
        assert!(present(cx, o.window, "history-none"));
        assert!(calls.calls().is_empty(), "{:?}", calls.calls());
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "session-history-popover"));

        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        click(cx, o.window, "session-history");
        wait_until(cx, "the agent's list", |cx| {
            present(cx, o.window, "history-row-1")
        });
        assert!(calls.calls().contains(&"session/list".to_owned()));
        // Search keeps the matching row only.
        with(cx, o.window, |w, cx| w.input("tax", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "history-row-0"));
        assert!(!present(cx, o.window, "history-row-1"));
        click(cx, o.window, "history-row-0");
        assert!(!present(cx, o.window, "session-history-popover"));
        let imported = selected(cx, &o);
        assert_ne!(imported, first);
        wait_idle(cx, &o, &imported);
        assert!(calls.calls().contains(&"session/load:cli-1".to_owned()));
        let text: Vec<Entry> = entries(cx, &o, &imported);
        assert!(
            text.iter()
                .any(|e| matches!(e, Entry::Agent { text, .. } if text == "from the CLI")),
            "{text:?}"
        );
        let info = cx.update(|cx| agents.read(cx).session(&imported).unwrap().info.clone());
        assert_eq!(info.title, "Fix tax rounding");
        assert_eq!(info.folder, root);

        // Listed again, it is not offered twice; a click beside closes.
        click(cx, o.window, "session-history");
        wait_until(cx, "the list", |cx| present(cx, o.window, "history-row-1"));
        assert!(!present(cx, o.window, "history-row-2"));
        click(cx, o.window, "history-backdrop");
        assert!(!present(cx, o.window, "session-history-popover"));
    }

    #[gpui_kit::test]
    fn an_open_history_lists_an_agent_that_becomes_ready(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let root = cx.update(|cx| o.shell.read(cx).workspace.projects[0].root.clone());
        let mut script = Script::new();
        script.listed = vec![(
            "cli-1".into(),
            root.clone(),
            "Fix tax rounding".into(),
            "2026-12-01T10:00:00Z".into(),
        )];
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()));
            })
        });

        click(cx, o.window, "session-history");
        assert!(present(cx, o.window, "history-none"));
        // The agent starts for another reason while the popover is open.
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.ensure_process("fake", &root, None, cx).unwrap()
            })
        });
        wait_until(cx, "the agent's list", |cx| {
            present(cx, o.window, "history-row-0")
        });
        assert!(present(cx, o.window, "session-history-popover"));
    }

    #[gpui_kit::test]
    fn close_keeps_a_session_in_the_history_and_delete_removes_it(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        let menu = |cx: &mut TestAppContext, id: &SessionId| {
            let row = format!("session-{}", id.0);
            with(cx, o.window, |w, cx| w.right_click(row, cx));
            cx.run_until_parked();
        };
        let row = |id: &SessionId| format!("session-{}", id.0);

        // Close: ended with its agent, out of the sidebar, still saved.
        menu(cx, &second);
        assert!(!present(cx, o.window, "menu-delete"), "only ended sessions");
        click(cx, o.window, "menu-close");
        assert!(!present(cx, o.window, &row(&second)));
        assert_eq!(selected(cx, &o), first);
        assert_eq!(state(cx, &o, &second), SessionState::Done);
        let agents = agents(cx, &o);
        assert!(cx.update(|cx| agents.read(cx).session(&second).unwrap().info.closed));

        // The history opens it again, back in the sidebar.
        click(cx, o.window, "session-history");
        click(cx, o.window, "history-row-0");
        assert_eq!(selected(cx, &o), second);
        assert!(present(cx, o.window, &row(&second)));

        // Delete: gone, from the history too.
        menu(cx, &second);
        click(cx, o.window, "menu-close");
        click(cx, o.window, "session-history");
        click(cx, o.window, "history-row-0");
        menu(cx, &second);
        click(cx, o.window, "menu-delete");
        assert!(cx.update(|cx| agents.read(cx).session(&second).is_none()));
        click(cx, o.window, "session-history");
        assert!(present(cx, o.window, "history-row-0"));
        assert!(!present(cx, o.window, "history-row-1"));
    }

    #[gpui_kit::test]
    fn the_session_keeps_what_the_agent_reported(cx: &mut TestAppContext) {
        let mut script = Script::new().on_prompt(
            "go",
            vec![Step::Usage {
                used: 29_000,
                size: 200_000,
                cost_cents: Some(84),
            }],
        );
        script.turn_usage = Some((184_000, 12_000));
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        // The header's gauge and its popover are gone (`048`).
        assert!(!present(cx, o.window, "session-usage"));
        assert_eq!(label_text(cx, &o, "context-ring"), "Context");

        send(cx, &o, &id, "go");
        let agents = agents(cx, &o);
        wait_until(cx, "the turn's usage", |cx| {
            cx.update(|cx| {
                agents
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .info
                    .usage
                    .tokens
                    .is_some()
            })
        });
        let usage = cx.update(|cx| agents.read(cx).session(&id).unwrap().info.usage.clone());
        let turn = coris_agent::TurnTokens {
            input: 184_000,
            output: 12_000,
            ..Default::default()
        };
        assert_eq!(
            usage,
            coris_agent::SessionUsage {
                context: Some((29_000, 200_000)),
                tokens: Some((184_000, 12_000)),
                cost: Some("$0.84".into()),
                spent: Some((84, "USD".into())),
                last_turn: Some(turn),
                session_tokens: Some(turn),
            }
        );
        assert_eq!(
            label_text(cx, &o, "context-ring"),
            "Context: 14% used, 29K of 200K tokens"
        );
    }

    #[gpui_kit::test]
    fn the_new_session_composer_has_attach_and_the_mode_a_chat_starts_in(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-where", "draft-where-folder");
        assert!(present(cx, o.window, "draft-attach"));
        assert_eq!(label_text(cx, &o, "draft-mode"), "Ask");
        o.shell.update(cx, |shell, _| {
            shell
                .settings
                .write(
                    coris_settings::Scope::User,
                    "permissions.mode",
                    "auto".into(),
                )
                .unwrap();
        });
        cx.run_until_parked();
        assert_eq!(label_text(cx, &o, "draft-mode"), "Auto");
        pick(cx, &o, "draft-run", "draft-run-terminal");
        assert!(
            !present(cx, o.window, "draft-mode"),
            "a terminal has no mode"
        );
        // Attach adds a chip per file, as a pasted file does.
        let file = o.proj().join("notes.txt");
        std::fs::write(&file, "hi").unwrap();
        let draft = cx.update(|cx| o.shell.read(cx).draft.clone().unwrap());
        cx.update(|cx| {
            draft.update(cx, |d, cx| {
                d.attach_paths(&[file]);
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(present(cx, o.window, "draft-attachments"));
    }

    #[gpui_kit::test]
    fn terminal_mode_opens_the_cli_in_a_terminal_tab(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-run", "draft-run-terminal");
        pick(cx, &o, "draft-where", "draft-where-folder");
        send_draft(cx, &o);
        wait_until(cx, "the terminal", |cx| {
            present(cx, o.window, "terminal-view")
        });
        let id = selected(cx, &o);
        let agents = agents(cx, &o);
        assert_eq!(
            cx.update(|cx| agents.read(cx).session(&id).unwrap().info.run_mode),
            RunMode::Terminal
        );
        assert_eq!(cx.update(|cx| o.shell.read(cx).terminals.tabs.len()), 1);
        // Its CLI is the session itself: no legend (`012` US1.7).
        assert!(!present(cx, o.window, "terminal-legend"));
    }

    /// The fake agent with a CLI that can open its sessions (`012` R1).
    fn open_resumable(cx: &mut TestAppContext, script: Script) -> Opened {
        let agents = r#"{ "agents": { "fake": { "name": "Fake", "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh", "resume": ["{session}"] } } } }"#;
        let o = open_proj(cx, |proj| {
            let user = proj.parent().unwrap().join("user");
            std::fs::create_dir_all(&user).unwrap();
            std::fs::write(user.join("settings.json"), agents).unwrap();
        });
        fake_agent(cx, &o, script);
        o
    }

    fn in_terminal(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> bool {
        let agents = agents(cx, o);
        cx.update(|cx| agents.read(cx).session(id).unwrap().info.in_terminal)
    }

    fn agent_texts(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<String> {
        entries(cx, o, id)
            .into_iter()
            .filter_map(|e| match e {
                Entry::Agent { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }

    #[gpui_kit::test]
    fn the_agent_control_moves_the_draft_to_a_new_session_of_another_agent(
        cx: &mut TestAppContext,
    ) {
        let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        let log = script.clone();
        let o = open_proj(cx, |proj| {
            let user = proj.parent().unwrap().join("user");
            std::fs::create_dir_all(&user).unwrap();
            let settings = format!(
                r#"{{ "agents": {{ "fake": {{ "name": "Fake", "acp": {{ "program": "/bin/sh" }}, "cli": {{ "program": "/bin/sh" }} }}, "other": {{ "name": "Other", "acp": {{ "program": "/bin/sh" }} }}, "gone": {{ "name": "Gone", "acp": {{ "program": "{}" }} }} }} }}"#,
                proj.join("no-such-agent").display()
            );
            std::fs::write(user.join("settings.json"), settings).unwrap();
        });
        fake_agent(cx, &o, script);
        let id = start(cx, &o, "task");
        wait_idle(cx, &o, &id);
        let agents = agents(cx, &o);
        let entries = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                agents
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .conversation
                    .entries()
                    .len()
            })
        };
        let prompts = || {
            log.calls()
                .iter()
                .filter(|c| c.starts_with("session/prompt"))
                .count()
        };
        let draft = |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).draft.clone());

        // The menu lists the agents; Esc and a click beside it close it.
        click(cx, o.window, "composer-agent");
        assert!(present(cx, o.window, "composer-agent-menu"));
        assert!(present(cx, o.window, "composer-agent-fake"));
        assert!(present(cx, o.window, "composer-agent-other"));
        assert!(present(cx, o.window, "composer-add-agent"));
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "composer-agent-menu"));
        click(cx, o.window, "composer-agent");
        click(cx, o.window, "composer-menu-backdrop");
        assert!(!present(cx, o.window, "composer-agent-menu"));

        // A missing agent cannot be picked; the session's own closes the menu.
        click(cx, o.window, "composer-agent");
        click(cx, o.window, "composer-agent-gone");
        assert!(present(cx, o.window, "composer-agent-menu"));
        click(cx, o.window, "composer-agent-fake");
        assert!(!present(cx, o.window, "composer-agent-menu"));
        assert!(draft(cx).is_none());

        // Another agent: the text and the attachments move to a New session
        // draft with it; the session keeps its conversation, nothing is sent.
        let before = (entries(cx), prompts());
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.input("move me", cx));
        let file = o.proj().join("notes.txt");
        std::fs::write(&file, "notes").unwrap();
        cx.update(|cx| agents.update(cx, |a, cx| a.attach_paths(&id, &[file], cx)));
        click(cx, o.window, "composer-agent");
        click(cx, o.window, "composer-agent-other");
        cx.run_until_parked();
        let draft = draft(cx).expect("a New session draft");
        let (agent, task, attached) = cx.update(|cx| {
            let d = draft.read(cx);
            (
                d.agent.clone(),
                d.task.read(cx).value().to_string(),
                d.attachments.len(),
            )
        });
        assert_eq!(agent.as_deref(), Some("other"));
        assert_eq!(task, "move me");
        assert_eq!(attached, 1);
        let (left, left_attached) = cx.update(|cx| {
            let s = agents.read(cx).session(&id).unwrap();
            (s.composer.read(cx).value().to_string(), s.attachments.len())
        });
        assert_eq!((left.as_str(), left_attached), ("", 0));
        assert_eq!((entries(cx), prompts()), before);

        // "Add Agent…" opens Settings at Agents.
        let shell = o.shell.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.select_session(&id, w, cx))
        });
        click(cx, o.window, "composer-agent");
        click(cx, o.window, "composer-add-agent");
        let (center, section) = cx.update(|cx| {
            let s = o.shell.read(cx);
            (s.center, s.settings_section)
        });
        assert_eq!(center, crate::CenterTab::Settings);
        assert_eq!(section, crate::settings_view::SettingsSection::Agents);
    }

    #[gpui_kit::test]
    fn the_terminal_tab_hands_a_chat_session_to_its_cli_and_back(cx: &mut TestAppContext) {
        let replay = vec![
            Step::user_say("u1", &["task"]),
            Step::say("", &["ok"]),
            Step::user_say("u2", &["from the cli"]),
            Step::say("", &["cli answer"]),
        ];
        let script = Script::new()
            .supports_load(true, replay)
            .on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = open_resumable(cx, script);
        let id = start(cx, &o, "task");
        wait_idle(cx, &o, &id);

        // Selecting the tab only shows a terminal (user feedback).
        click(cx, o.window, "center-tab-Terminal");
        assert!(
            cx.update(|cx| o.shell.read(cx).terminals.tabs.iter().all(|t| !t.bound)),
            "the tab does not open the CLI"
        );
        assert!(!in_terminal(cx, &o, &id));
        assert_eq!(label(cx, o.window, "terminal-reopen"), "Open Fake CLI");
        click(cx, o.window, "terminal-reopen");
        let (bound, session) = cx.update(|cx| {
            let tab = &o.shell.read(cx).terminals.tabs[0];
            (tab.bound, tab.session.clone())
        });
        assert!(bound);
        assert_eq!(session.as_ref(), Some(&id));
        assert_eq!(
            label(cx, o.window, "terminal-legend"),
            "Same session as Chat, shown as the raw CLI"
        );
        assert!(!present(cx, o.window, "terminal-reopen"));
        assert!(in_terminal(cx, &o, &id));

        // The chat takes no message while the CLI has the session.
        let agents = agents(cx, &o);
        let sent = cx
            .update(|cx| agents.update(cx, |a, cx| a.send_message(&id, "more".into(), false, cx)));
        assert_eq!(sent, Err(CONTINUING_IN_TERMINAL.to_owned()));
        click(cx, o.window, "center-tab-Chat");
        assert_eq!(label(cx, o.window, "composer-hint"), CONTINUING_IN_TERMINAL);
        assert!(present(cx, o.window, "composer-show-terminal"));
        click(cx, o.window, "composer-show-terminal");
        let (center, active) = cx.update(|cx| {
            let s = o.shell.read(cx);
            (s.center, s.terminals.active_tab().map(|t| t.bound))
        });
        assert_eq!((center, active), (crate::CenterTab::Terminal, Some(true)));

        // The CLI ends: the chat adds the turns made there.
        let tab = cx.update(|cx| o.shell.read(cx).terminals.tabs[0].id);
        cx.update(|cx| o.shell.update(cx, |s, cx| s.remove_terminal(tab, cx)));
        wait_until(cx, "the reload", |cx| {
            agent_texts(cx, &o, &id).contains(&"cli answer".to_owned())
        });
        assert!(!in_terminal(cx, &o, &id));
        assert_eq!(agent_texts(cx, &o, &id), ["ok", "cli answer"]);
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "composer-show-terminal"));
    }

    /// `073` R10: the CLI takes the session, so its background tasks are
    /// named first.
    #[gpui_kit::test]
    fn the_cli_takes_a_session_with_tasks_only_when_the_user_agrees(cx: &mut TestAppContext) {
        let mut script = Script::new().supports_load(true, Vec::new()).on_prompt(
            "*",
            vec![
                Step::in_background("t", "pnpm dev"),
                Step::background(&["t"]),
            ],
        );
        script.v2 = true;
        let o = open_resumable(cx, script);
        let id = start(cx, &o, "task");
        wait_until(cx, "the task", |cx| present(cx, o.window, "task-card-t"));
        wait_idle(cx, &o, &id);
        let show = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, cx| {
                o.shell.update(cx, |s, cx| s.show_session_cli(w, cx))
            });
            cx.run_until_parked();
        };
        let center = |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).center);
        show(cx);
        assert_eq!(
            label(cx, o.window, "dialog-tasks"),
            "1 background task will stop: pnpm dev."
        );
        click(cx, o.window, "dialog-cancel");
        assert_eq!(center(cx), crate::CenterTab::Chat);
        assert!(!in_terminal(cx, &o, &id));
        show(cx);
        click(cx, o.window, "dialog-confirm");
        assert_eq!(center(cx), crate::CenterTab::Terminal);
        assert!(in_terminal(cx, &o, &id));
        let agents = agents(cx, &o);
        wait_until(cx, "the end", |cx| {
            cx.update(|cx| agents.read(cx).task_count()) == 0
        });
    }

    /// The Terminal tab follows the selected session: its latest terminal, or
    /// a new shell in its folder or worktree (`012` US1.1).
    #[gpui_kit::test]
    fn the_terminal_tab_follows_the_selected_session(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let kept = seen.clone();
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                let cat = crate::terminal_view::cat_factory();
                s.terminals.factory = std::rc::Rc::new(move |command, size, palette, notify| {
                    kept.borrow_mut().push(command.cwd.clone().unwrap());
                    cat(command, size, palette, notify)
                });
            })
        });
        let active = |cx: &mut TestAppContext| {
            cx.update(|cx| o.shell.read(cx).terminals.active.expect("a terminal"))
        };
        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        let tree = tempfile::tempdir().unwrap();
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.session_mut(&second).unwrap().info.workdir = SessionWorkdir::Worktree {
                    project: o.proj(),
                    worktree: tree.path().to_path_buf(),
                    branch: "agent/two".into(),
                    base: "main".into(),
                };
            })
        });
        let row = |id: &SessionId| format!("session-{}", id.0);

        click(cx, o.window, &row(&first));
        click(cx, o.window, "center-tab-Terminal");
        let firsts = active(cx);

        // The other session's terminal is not shown for this one.
        click(cx, o.window, &row(&second));
        click(cx, o.window, "center-tab-Terminal");
        let seconds = active(cx);
        assert_ne!(firsts, seconds);
        assert_eq!(*seen.borrow(), [o.proj(), tree.path().to_path_buf()]);

        // Of several, the one shown last; nothing more is started.
        with(cx, o.window, |w, cx| {
            o.shell.update(cx, |s, cx| {
                s.new_terminal(w, cx);
                s.select_terminal(seconds, w, cx);
            })
        });
        click(cx, o.window, &row(&first));
        click(cx, o.window, "center-tab-Terminal");
        assert_eq!(active(cx), firsts);
        click(cx, o.window, &row(&second));
        click(cx, o.window, "center-tab-Terminal");
        assert_eq!(active(cx), seconds);
        assert_eq!(seen.borrow().len(), 3);

        // Its terminals closed: selecting the tab opens a shell again.
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                for id in s.terminals.tabs.iter().map(|t| t.id).collect::<Vec<_>>() {
                    if id != firsts {
                        s.remove_terminal(id, cx);
                    }
                }
            })
        });
        click(cx, o.window, "center-tab-Chat");
        click(cx, o.window, "center-tab-Terminal");
        assert_ne!(active(cx), firsts);
        assert_eq!(seen.borrow().last().unwrap(), tree.path());

        // Its worktree gone and no terminal left: no shell elsewhere.
        let last = active(cx);
        cx.update(|cx| o.shell.update(cx, |s, cx| s.remove_terminal(last, cx)));
        tree.close().unwrap();
        click(cx, o.window, "center-tab-Chat");
        click(cx, o.window, "center-tab-Terminal");
        assert_eq!(active(cx), firsts);
        assert_eq!(seen.borrow().len(), 4);
    }

    #[gpui_kit::test]
    fn after_the_cli_ends_the_terminal_tab_offers_it_again(cx: &mut TestAppContext) {
        let o = open_resumable(cx, Script::new().supports_load(true, vec![]));
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        cx.update(|cx| {
            o.shell
                .update(cx, |s, cx| s.select_center(crate::CenterTab::Terminal, cx))
        });
        click(cx, o.window, "terminal-reopen");
        let tab = cx.update(|cx| o.shell.read(cx).terminals.tabs[0].id);
        cx.update(|cx| o.shell.update(cx, |s, cx| s.remove_terminal(tab, cx)));
        cx.run_until_parked();
        assert!(cx.update(|cx| o.shell.read(cx).terminals.tabs.is_empty()));
        assert_eq!(label(cx, o.window, "terminal-reopen"), "Open Fake CLI");
        click(cx, o.window, "terminal-reopen");
        assert_eq!(cx.update(|cx| o.shell.read(cx).terminals.tabs.len()), 1);
    }

    #[gpui_kit::test]
    fn an_agent_whose_cli_cannot_resume_gets_a_shell(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        click(cx, o.window, "center-tab-Terminal");
        click(cx, o.window, "terminal-reopen");
        let bound = cx.update(|cx| o.shell.read(cx).terminals.tabs[0].bound);
        assert!(bound);
        assert_eq!(
            label(cx, o.window, "terminal-legend"),
            "Fake's CLI cannot open this session"
        );
        assert!(!in_terminal(cx, &o, &id));
    }

    fn bar_rows(cx: &mut TestAppContext, o: &Opened) -> Vec<std::ops::Range<usize>> {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let id = shell.active_doc().expect("an open file");
            shell.editors.read(cx).agent_line_rows(id, cx)
        })
    }

    #[gpui_kit::test]
    #[allow(clippy::single_range_in_vec_init)]
    fn the_editor_marks_the_lines_the_selected_sessions_agent_added(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| write(proj, "a.rs", "a\nb\n"));
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let path = o.proj().join("a.rs");
        let after = "a\nx\ny\nb\n";
        std::fs::write(&path, after).unwrap();
        let agents = agents(cx, &o);
        let (p, sid) = (path.clone(), id.clone());
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.session_mut(&sid).unwrap().review.record(
                    1,
                    &p,
                    Some("a\nb\n"),
                    Some(after),
                    coris_agent::ChangeSource::FsWrite,
                );
                cx.notify();
            })
        });
        let shell = o.shell.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_file(path.clone(), w, cx))
        });
        wait_until(cx, "the bar", |cx| !bar_rows(cx, &o).is_empty());
        assert_eq!(bar_rows(cx, &o), [1..3]);
        assert_eq!(
            label(cx, o.window, "path-bar-agent-legend"),
            crate::editor::AGENT_LEGEND
        );

        // Lines typed above move the bar with the agent's lines.
        let state = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let doc = shell.active_doc().unwrap();
            shell.editors.read(cx).doc(doc).unwrap().state.clone()
        });
        with(cx, o.window, |w, cx| {
            state.update(cx, |s, cx| s.insert("top\n", w, cx))
        });
        wait_until(cx, "the bar to follow", |cx| bar_rows(cx, &o) == [2..4]);

        // A marked line the user changes loses its bar.
        with(cx, o.window, |w, cx| {
            state.update(cx, |s, cx| {
                s.set_cursor_position(gpui_kit::component::input::Position::new(2, 1), w, cx);
                s.insert(" changed", w, cx)
            })
        });
        wait_until(cx, "the changed line to lose its bar", |cx| {
            bar_rows(cx, &o) == [3..4]
        });

        // No session selected: no bar and no legend.
        cx.update(|cx| agents.update(cx, |a, cx| a.set_selected(None, cx)));
        wait_until(cx, "the bar to go", |cx| bar_rows(cx, &o).is_empty());
        assert!(!present(cx, o.window, "path-bar-agent-legend"));
    }

    /// `072`: a line that Replace in Files changed is the user's.
    #[gpui_kit::test]
    #[allow(clippy::single_range_in_vec_init)]
    fn a_replaced_line_is_no_longer_marked_as_the_agents(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| write(proj, "a.rs", "a\nb\n"));
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let path = o.proj().join("a.rs");
        let after = "a\ncolour\ny\nb\n";
        std::fs::write(&path, after).unwrap();
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.session_mut(&id).unwrap().review.record(
                    1,
                    &path,
                    Some("a\nb\n"),
                    Some(after),
                    coris_agent::ChangeSource::FsWrite,
                );
                cx.notify();
            })
        });
        let shell = o.shell.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_file(path.clone(), w, cx))
        });
        wait_until(cx, "the bar", |cx| bar_rows(cx, &o) == [1..3]);
        crate::replacing::tests::search(cx, &o, "colour", "color");
        click(cx, o.window, "search-match-proj-a.rs-0-replace");
        wait_until(cx, "the replaced line to lose its bar", |cx| {
            bar_rows(cx, &o) == [2..3]
        });
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\ncolor\ny\nb\n");
    }

    fn reload_git(cx: &mut TestAppContext, o: &Opened) {
        let git = cx.update(|cx| o.shell.read(cx).git.clone());
        with(cx, o.window, |w, cx| {
            git.update(cx, |g, cx| g.reload_all_status(w, cx))
        });
        cx.run_until_parked();
    }

    fn tab_letter(cx: &mut TestAppContext, o: &Opened) -> Option<String> {
        let id = cx.update(|cx| o.shell.read(cx).active_doc().unwrap());
        let tab = format!("tab-status-{}", id.0);
        present(cx, o.window, &tab).then(|| label(cx, o.window, &tab))
    }

    #[gpui_kit::test]
    fn a_file_tab_shows_the_files_git_status(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", repo);
        let readme = o.proj().join("README.md");
        let shell = o.shell.clone();
        let open = |cx: &mut TestAppContext, path: PathBuf| {
            with(cx, o.window, |w, cx| {
                shell.update(cx, |s, cx| s.open_file(path, w, cx))
            });
            cx.run_until_parked();
        };
        open(cx, readme.clone());
        reload_git(cx, &o);
        assert_eq!(tab_letter(cx, &o), None, "unchanged");

        std::fs::write(&readme, "# changed\n").unwrap();
        reload_git(cx, &o);
        wait_until(cx, "the letter", |cx| tab_letter(cx, &o).is_some());
        assert_eq!(tab_letter(cx, &o).as_deref(), Some("M"));

        git(
            &o.proj(),
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@e",
                "commit",
                "-qam",
                "change",
            ],
        );
        reload_git(cx, &o);
        wait_until(cx, "the letter to go", |cx| tab_letter(cx, &o).is_none());

        write(&o.proj(), "new.txt", "new\n");
        open(cx, o.proj().join("new.txt"));
        reload_git(cx, &o);
        wait_until(cx, "the untracked letter", |cx| {
            tab_letter(cx, &o).is_some()
        });
        assert_eq!(tab_letter(cx, &o).as_deref(), Some("U"));

        // A file in no repository has no letter.
        let outside = tempfile::tempdir().unwrap();
        let loose = outside.path().join("loose.txt");
        std::fs::write(&loose, "x\n").unwrap();
        open(cx, loose);
        assert_eq!(tab_letter(cx, &o), None);
    }

    pub(crate) fn git(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // No config is read, so name the author here: a CI runner's
            // account has no full name for Git to fall back on.
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@e")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@e")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    pub(crate) fn repo(proj: &Path) {
        write(proj, "README.md", "# proj\n");
        git(proj, &["init", "-q", "-b", "main"]);
        git(
            proj,
            &["-c", "user.name=T", "-c", "user.email=t@e", "add", "-A"],
        );
        git(
            proj,
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@e",
                "commit",
                "-q",
                "-m",
                "first",
            ],
        );
    }

    fn commit_draft(cx: &mut TestAppContext, o: &Opened) -> String {
        cx.update(|cx| {
            let git = o.shell.read(cx).git.read(cx);
            git.repos[0]
                .draft
                .as_ref()
                .map(|d| d.read(cx).value().to_string())
                .unwrap_or_default()
        })
    }

    /// The commit box's draft state: its line, or `None` without a draft.
    fn draft_line(cx: &mut TestAppContext, o: &Opened) -> Option<String> {
        cx.update(|cx| {
            o.shell.read(cx).git.read(cx).repos[0]
                .message_draft
                .as_ref()
                .map(|d| d.line())
        })
    }

    fn set_message(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let field = cx.update(|cx| {
            o.shell.read(cx).git.read(cx).repos[0]
                .draft
                .clone()
                .unwrap()
        });
        let text = text.to_owned();
        with(cx, o.window, move |w, cx| {
            field.update(cx, |f, cx| f.set_value(text, w, cx))
        });
        cx.run_until_parked();
    }

    /// Types into the commit field as the user does.
    fn type_message(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let field = cx.update(|cx| {
            o.shell.read(cx).git.read(cx).repos[0]
                .draft
                .clone()
                .unwrap()
        });
        with(cx, o.window, move |w, cx| {
            let handle = gpui_kit::Focusable::focus_handle(field.read(cx), cx);
            w.focus(&handle, cx);
        });
        type_task(cx, o.window, text);
    }

    /// The git panel's blocks as trusted (`true`) or not.
    pub(crate) fn trust_blocks(cx: &mut TestAppContext, o: &Opened, trusted: bool) {
        let git_panel = cx.update(|cx| o.shell.read(cx).git.clone());
        cx.update(|cx| {
            git_panel.update(cx, |g, _| {
                for block in &mut g.repos {
                    block.trusted = trusted;
                }
            })
        });
    }

    /// A repository with `notes.txt` and `b.txt` staged, trusted, the
    /// Changes tab open.
    fn staged_two(cx: &mut TestAppContext, script: Script) -> Opened {
        let o = open_with(cx, script, "", |proj| {
            repo(proj);
            write(proj, "notes.txt", "remember the milk\n");
            write(proj, "b.txt", "b\n");
            git(proj, &["add", "notes.txt", "b.txt"]);
            git(proj, &["config", "user.name", "T"]);
            git(proj, &["config", "user.email", "t@e"]);
            git(proj, &["config", "commit.gpgsign", "false"]);
        });
        click(cx, o.window, "right-tab-Changes");
        wait_until(cx, "the commit field", |cx| {
            present(cx, o.window, "commit-ai-proj")
                && label(cx, o.window, "commit-ai-proj") == "Draft commit message"
        });
        trust_blocks(cx, &o, true);
        o
    }

    /// The sparkle drafts from the staged changes in a hidden session: the
    /// text streams into the box, the line names the agent and the files,
    /// nothing is committed or staged and no session is listed (`031` US1).
    #[gpui_kit::test]
    fn the_sparkle_drafts_the_commit_message_in_a_hidden_session(cx: &mut TestAppContext) {
        let script =
            Script::new().on_prompt("*", vec![Step::say("m", &["```\nAdd ", "notes\n```"])]);
        let log = script.clone();
        let o = staged_two(cx, script);
        let proj = o.proj().to_path_buf();
        let read = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&proj)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        let head = read(&["rev-parse", "HEAD"]);
        click(cx, o.window, "commit-ai-proj");
        wait_until(cx, "the message", |cx| commit_draft(cx, &o) == "Add notes");
        assert_eq!(
            draft_line(cx, &o).as_deref(),
            Some("Drafted by Fake from 2 staged files")
        );
        assert!(present(cx, o.window, "commit-draft-undo-proj"));
        assert_eq!(read(&["rev-parse", "HEAD"]), head);
        assert_eq!(
            read(&["diff", "--cached", "--name-only"]),
            "b.txt\nnotes.txt"
        );
        let agents = agents(cx, &o);
        cx.update(|cx| assert!(agents.read(cx).sessions.is_empty()));
        let prompt = log
            .calls()
            .into_iter()
            .find(|c| c.starts_with("session/prompt:"))
            .expect("the prompt");
        assert!(
            prompt.contains("Changed files (2, staged):\nb.txt\nnotes.txt\n"),
            "{prompt}"
        );
        assert!(prompt.contains("+remember the milk"), "{prompt}");
        assert!(prompt.contains("Recent commit subjects, newest first:\nfirst\n"));

        // A commit takes the line away (US1.9).
        click(cx, o.window, "commit-proj");
        wait_until(cx, "the commit", |cx| draft_line(cx, &o).is_none());
    }

    /// Settings › Agents › Agent for drafts: a choice that is gone turns
    /// the sparkle off with the reason; "(default)" removes the choice and
    /// the next draft names the agent (`031` US3).
    #[gpui_kit::test]
    fn the_agent_for_drafts_is_chosen_in_settings(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &["Add notes"])]);
        let o = staged_two(cx, script);
        let written = cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.settings
                    .write(
                        coris_settings::Scope::User,
                        "chat.draft_agent",
                        "gone".into(),
                    )
                    .map(|_| s.apply_settings_change(cx))
            })
        });
        assert!(written.is_ok());
        cx.run_until_parked();
        assert_eq!(
            label(cx, o.window, "commit-ai-proj"),
            "gone is not installed"
        );

        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-agents");
        assert_eq!(
            label(cx, o.window, "settings-draft-agent"),
            "gone not installed"
        );
        click(cx, o.window, "settings-draft-agent");
        assert_eq!(
            label(cx, o.window, "settings-draft-agent-default"),
            "Fake (default)"
        );
        click(cx, o.window, "settings-draft-agent-default");
        assert_eq!(
            label(cx, o.window, "settings-draft-agent"),
            "Fake (default)"
        );
        let user = o
            .proj()
            .parent()
            .unwrap()
            .join("user")
            .join("settings.json");
        let text = std::fs::read_to_string(user).unwrap();
        assert!(!text.contains("draft_agent"), "{text}");

        click(cx, o.window, "center-tab-Settings-close");
        click(cx, o.window, "right-tab-Changes");
        assert_eq!(
            label(cx, o.window, "commit-ai-proj"),
            "Draft commit message"
        );
        click(cx, o.window, "commit-ai-proj");
        wait_until(cx, "the message", |cx| commit_draft(cx, &o) == "Add notes");
        assert_eq!(
            draft_line(cx, &o).as_deref(),
            Some("Drafted by Fake from 2 staged files")
        );
    }

    /// Git › Draft Commit Message, also the palette's "Git: Draft Commit
    /// Message", is on and drafts in the block with changes (`031` T010).
    #[gpui_kit::test]
    fn the_menu_item_drafts_the_commit_message(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &["Add notes"])]);
        let o = staged_two(cx, script);
        let action = crate::menus::DraftCommitMessage;
        assert!(with(cx, o.window, |w, cx| w.is_action_available(&action, cx)));
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(action), cx)
        });
        wait_until(cx, "the message", |cx| commit_draft(cx, &o) == "Add notes");
        assert_eq!(
            draft_line(cx, &o).as_deref(),
            Some("Drafted by Fake from 2 staged files")
        );
    }

    /// With nothing staged the draft reads every change (US1.3); with no
    /// change, or no agent, the sparkle says why it is off (US1.1).
    #[gpui_kit::test]
    fn the_sparkle_reads_every_change_or_says_why_it_cannot(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &["Update notes"])]);
        let o = open_with(cx, script, "", repo);
        click(cx, o.window, "right-tab-Changes");
        // A clean repository starts closed, as in VS Code.
        wait_until(cx, "the block", |cx| {
            present(cx, o.window, "repo-toggle-proj")
        });
        click(cx, o.window, "repo-toggle-proj");
        wait_until(cx, "the commit field", |cx| {
            present(cx, o.window, "commit-ai-proj")
        });
        trust_blocks(cx, &o, true);
        assert_eq!(label(cx, o.window, "commit-ai-proj"), "No changes");
        click(cx, o.window, "commit-ai-proj");
        assert_eq!(draft_line(cx, &o), None);

        let proj = o.proj().to_path_buf();
        write(&proj, "notes.txt", "changed\n");
        write(&proj, "new.txt", "new\n");
        write(&proj, "other.txt", "other\n");
        click(cx, o.window, "git-refresh");
        wait_until(cx, "the changes", |cx| {
            label(cx, o.window, "commit-ai-proj") == "Draft commit message"
        });
        click(cx, o.window, "commit-ai-proj");
        wait_until(cx, "the message", |cx| {
            commit_draft(cx, &o) == "Update notes"
        });
        assert_eq!(
            draft_line(cx, &o).as_deref(),
            Some("Drafted by Fake from 3 changed files")
        );

        let written = cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.settings
                    .write(
                        coris_settings::Scope::User,
                        "chat.draft_agent",
                        "gone".into(),
                    )
                    .map(|_| s.apply_settings_change(cx))
            })
        });
        assert!(written.is_ok());
        cx.run_until_parked();
        assert_eq!(
            label(cx, o.window, "commit-ai-proj"),
            "gone is not installed"
        );
    }

    /// Typing or Stop ends a running draft and keeps the text; Undo puts back
    /// the earlier text; Again drafts anew (US1.4–US1.6).
    #[gpui_kit::test]
    fn a_draft_stops_on_typing_and_stop_and_undoes(cx: &mut TestAppContext) {
        let script =
            Script::new().on_prompt("*", vec![Step::say("m", &["Add notes"]), Step::WaitCancel]);
        let o = staged_two(cx, script);
        set_message(cx, &o, "wip");
        click(cx, o.window, "commit-ai-proj");
        wait_until(cx, "the text", |cx| commit_draft(cx, &o) == "Add notes");
        assert_eq!(label(cx, o.window, "commit-ai-proj"), "Stop");
        type_message(cx, &o, "!");
        wait_until(cx, "the stop", |cx| {
            label(cx, o.window, "commit-ai-proj") == "Draft commit message"
        });
        assert!(commit_draft(cx, &o).contains("Add notes"));
        assert!(commit_draft(cx, &o).contains('!'));
        assert_eq!(
            draft_line(cx, &o).as_deref(),
            Some("Drafted by Fake from 2 staged files")
        );

        click(cx, o.window, "commit-draft-again-proj");
        wait_until(cx, "the second draft", |cx| {
            label(cx, o.window, "commit-ai-proj") == "Stop"
        });
        click(cx, o.window, "commit-ai-proj");
        assert_eq!(
            label(cx, o.window, "commit-ai-proj"),
            "Draft commit message"
        );
        click(cx, o.window, "commit-draft-undo-proj");
        assert_eq!(commit_draft(cx, &o), "wip");
        assert_eq!(draft_line(cx, &o), None);
        let agents = agents(cx, &o);
        wait_until(cx, "the drafts to close", |cx| {
            cx.update(|cx| agents.read(cx).drafts.is_empty())
        });
    }

    /// An empty reply puts the earlier text back with the reason and Again
    /// (US1.8).
    #[gpui_kit::test]
    fn a_failed_draft_restores_the_text_and_says_why(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &["```\n```"])]);
        let o = staged_two(cx, script);
        set_message(cx, &o, "wip");
        click(cx, o.window, "commit-ai-proj");
        wait_until(cx, "the failure", |cx| {
            draft_line(cx, &o).as_deref() == Some("Fake returned no message")
        });
        assert_eq!(commit_draft(cx, &o), "wip");
        assert!(present(cx, o.window, "commit-draft-again-proj"));
        assert!(!present(cx, o.window, "commit-draft-undo-proj"));
    }

    /// In a folder that is not trusted the first draft asks first; nothing
    /// starts before the answer (spec Edge Cases).
    #[gpui_kit::test]
    fn an_untrusted_folder_asks_before_the_first_draft(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &["Add notes"])]);
        let log = script.clone();
        let o = staged_two(cx, script);
        trust_blocks(cx, &o, false);
        click(cx, o.window, "commit-ai-proj");
        assert!(present(cx, o.window, "dialog"));
        assert!(!log.calls().iter().any(|c| c == "session/new"));
        assert!(present(cx, o.window, "brings-list"));
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the message", |cx| commit_draft(cx, &o) == "Add notes");
    }

    /// The "⋯" menu of a worktree session opens Create Pull Request for its
    /// branch into its base (`031` US2.1).
    #[gpui_kit::test]
    fn a_worktree_session_offers_its_pull_request(cx: &mut TestAppContext) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let settings = format!(
            r#""sessions": {{ "worktree_location": {} }}"#,
            serde_json::Value::from(trees_path.display().to_string())
        );
        let script = Script::new().on_prompt("one", vec![Step::say("m", &["ok"])]);
        let o = open_with(
            cx,
            script,
            &settings,
            crate::pull_request::window_tests::feature,
        );
        let shell = o.shell.clone();
        let proj = o.proj();
        cx.update(|cx| shell.read(cx).state.set_trusted(&proj, true).unwrap());
        trust_blocks(cx, &o, true);

        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        type_task(cx, o.window, "one");
        click(cx, o.window, "draft-send");
        wait_until(cx, "the draft to become a session", |cx| {
            !present(cx, o.window, "new-session-draft")
        });
        let id = selected(cx, &o);
        wait_idle(cx, &o, &id);
        let agents = agents(cx, &o);
        let workdir = cx.update(|cx| agents.read(cx).session(&id).unwrap().info.workdir.clone());
        let SessionWorkdir::Worktree { branch, base, .. } = workdir else {
            panic!("not a worktree session: {workdir:?}");
        };
        trust_blocks(cx, &o, true);

        click(cx, o.window, "session-more");
        click(cx, o.window, "session-menu-pull-request");
        wait_until(cx, "the dialog", |cx| {
            crate::pull_request::window_tests::dialog(cx, &o)
                .is_some_and(|pr| cx.update(|cx| !pr.read(cx).form.base.is_empty()))
        });
        let pr = crate::pull_request::window_tests::dialog(cx, &o).unwrap();
        cx.update(|cx| {
            assert_eq!(pr.read(cx).form.head, branch);
            assert_eq!(pr.read(cx).form.base, base);
        });
    }

    #[gpui_kit::test]
    fn worktree_sessions_write_only_into_their_own_worktree(cx: &mut TestAppContext) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let settings = format!(
            r#""sessions": {{ "worktree_location": {} }}"#,
            serde_json::Value::from(trees_path.display().to_string())
        );
        let one = trees_path.join("proj-agent-one").join("one.txt");
        let two = trees_path.join("proj-agent-two").join("two.txt");
        let script = Script::new()
            .on_prompt(
                "one",
                vec![Step::Write {
                    path: one.clone(),
                    text: "1\n".into(),
                }],
            )
            .on_prompt(
                "two",
                vec![Step::Write {
                    path: two.clone(),
                    text: "2\n".into(),
                }],
            );
        let o = open_with(cx, script, &settings, repo);
        let shell = o.shell.clone();
        let proj = o.proj();
        cx.update(|cx| shell.read(cx).state.set_trusted(&proj, true).unwrap());

        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        type_task(cx, o.window, "one");
        click(cx, o.window, "draft-branch");
        assert!(present(cx, o.window, "branch-field"));
        click(cx, o.window, "draft-branch");
        click(cx, o.window, "draft-send");
        wait_until(cx, "the draft to become a session", |cx| {
            !present(cx, o.window, "new-session-draft")
        });
        let first = selected(cx, &o);
        wait_idle(cx, &o, &first);

        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        type_task(cx, o.window, "two");
        click(cx, o.window, "draft-send");
        wait_until(cx, "the draft to become a session", |cx| {
            !present(cx, o.window, "new-session-draft")
        });
        let second = selected(cx, &o);
        wait_idle(cx, &o, &second);

        assert_eq!(std::fs::read_to_string(&one).unwrap(), "1\n");
        assert_eq!(std::fs::read_to_string(&two).unwrap(), "2\n");
        assert!(!one.parent().unwrap().join("two.txt").exists());
        assert!(!proj.join("one.txt").exists());
        let status = std::process::Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(&proj)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&status.stdout).trim().is_empty());

        // The same name again, which it is without its accents, is refused
        // and the draft stays.
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        click(cx, o.window, "draft-branch");
        with(cx, o.window, |w, cx| w.click("branch-field", cx));
        with(cx, o.window, |w, cx| w.press("secondary-a", cx));
        type_task(cx, o.window, "agent/óne");
        send_draft(cx, &o);
        assert!(present(cx, o.window, "new-session-error"));
        assert!(present(cx, o.window, "new-session-draft"));
        click(cx, o.window, "draft-close");

        // Remove worktree: refused while dirty, then done; the branch stays.
        let agents = agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, cx| a.end(&first, cx)));
        with(cx, o.window, |w, cx| {
            w.right_click(format!("session-{}", first.0), cx)
        });
        cx.run_until_parked();
        click(cx, o.window, "menu-remove-worktree");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the refusal", |_| one.parent().unwrap().exists());
        std::fs::remove_file(&one).unwrap();
        with(cx, o.window, |w, cx| {
            w.right_click(format!("session-{}", first.0), cx)
        });
        cx.run_until_parked();
        click(cx, o.window, "menu-remove-worktree");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the removal", |_| !one.parent().unwrap().exists());
        let branches = std::process::Command::new("git")
            .args(["branch", "--list", "agent/one"])
            .current_dir(&proj)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&branches.stdout).contains("agent/one"));
    }

    #[gpui_kit::test]
    fn the_model_and_mode_menus_pick_what_the_agent_offers(cx: &mut TestAppContext) {
        let mut script = Script::new();
        script.modes = vec![
            ("default".into(), "Ask".into()),
            ("acceptEdits".into(), "Accept edits".into()),
            ("plan".into(), "Plan".into()),
        ];
        script.models = vec![
            ("small".into(), "Small".into()),
            ("big".into(), "Big".into()),
        ];
        script.efforts = vec![("low".into(), "Low".into()), ("high".into(), "High".into())];
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let agents_entity = agents(cx, &o);
        let config = |cx: &mut TestAppContext, kind: coris_agent::ConfigKind| {
            cx.update(|cx| {
                agents_entity
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .info
                    .config
                    .iter()
                    .find(|c| c.kind == kind)
                    .map(|c| c.current.clone())
            })
        };
        let mode = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                agents_entity
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .info
                    .modes
                    .current
                    .clone()
            })
        };
        assert_eq!(mode(cx).as_deref(), Some("default"));

        // The model menu lists the models and the Effort row; a model closes
        // it, an effort step keeps it open.
        click(cx, o.window, "composer-model");
        assert!(present(cx, o.window, "model-menu"));
        assert!(present(cx, o.window, "model-1"));
        assert!(present(cx, o.window, "effort"));
        click(cx, o.window, "model-1");
        assert!(!present(cx, o.window, "model-menu"));
        wait_until(cx, "the model", |cx| {
            config(cx, coris_agent::ConfigKind::Model).as_deref() == Some("big")
        });
        click(cx, o.window, "composer-model");
        click(cx, o.window, "effort-1");
        wait_until(cx, "the effort", |cx| {
            config(cx, coris_agent::ConfigKind::Effort).as_deref() == Some("high")
        });
        assert!(present(cx, o.window, "model-menu"));
        assert_eq!(
            config(cx, coris_agent::ConfigKind::Model).as_deref(),
            Some("big")
        );

        // One popup at a time; Esc and a click beside it close it.
        click(cx, o.window, "composer-mode");
        assert!(present(cx, o.window, "mode-menu"));
        assert!(!present(cx, o.window, "model-menu"));
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "mode-menu"));
        click(cx, o.window, "composer-mode");
        click(cx, o.window, "composer-menu-backdrop");
        assert!(!present(cx, o.window, "mode-menu"));

        click(cx, o.window, "composer-mode");
        click(cx, o.window, "mode-1");
        assert!(!present(cx, o.window, "mode-menu"));
        wait_until(cx, "accept edits", |cx| {
            mode(cx).as_deref() == Some("acceptEdits")
        });

        // Shift Tab switches to the next mode, even with a draft, and wraps.
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.input("draft", cx));
        with(cx, o.window, |w, cx| w.press("shift-tab", cx));
        wait_until(cx, "plan", |cx| mode(cx).as_deref() == Some("plan"));
        with(cx, o.window, |w, cx| w.press("shift-tab", cx));
        wait_until(cx, "ask", |cx| mode(cx).as_deref() == Some("default"));
        let draft = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .composer
                .read(cx)
                .value()
                .to_string()
        });
        assert_eq!(draft, "draft");
    }

    #[gpui_kit::test]
    fn a_mode_picked_in_a_stopped_session_reopens_it_and_reaches_the_agent(
        cx: &mut TestAppContext,
    ) {
        let mut script = Script::new().supports_load(true, Vec::new());
        script.modes = vec![
            ("default".into(), "Ask".into()),
            ("plan".into(), "Plan".into()),
        ];
        script.models = vec![
            ("small".into(), "Small".into()),
            ("big".into(), "Big".into()),
        ];
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let agents_entity = agents(cx, &o);
        // The agent stops, as after an idle stop: the session is disconnected.
        cx.update(|cx| agents_entity.update(cx, |a, cx| a.stop_idle(Duration::ZERO, cx)));
        wait_until(cx, "the disconnect", |cx| {
            !cx.update(|cx| agents_entity.read(cx).session(&id).unwrap().info.connected)
        });

        click(cx, o.window, "composer-mode");
        click(cx, o.window, "mode-1");
        click(cx, o.window, "composer-model");
        click(cx, o.window, "model-1");
        wait_until(cx, "the mode and the model at the agent", |_| {
            let calls = log.calls();
            calls.contains(&"session/set_mode:plan".to_owned())
                && calls.contains(&"session/set_config_option:model=big".to_owned())
        });
        wait_idle(cx, &o, &id);
        let (mode, model) = cx.update(|cx| {
            let s = agents_entity.read(cx).session(&id).unwrap();
            (
                s.info.modes.current.clone(),
                s.info.config.first().map(|c| c.current.clone()),
            )
        });
        assert_eq!(mode.as_deref(), Some("plan"));
        assert_eq!(model.as_deref(), Some("big"));
        // Reopening sent no prompt (FR-018).
        assert!(!log.calls().iter().any(|c| c.starts_with("session/prompt")));
    }

    #[gpui_kit::test]
    fn switching_sessions_keeps_each_draft(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        focus_composer(cx, &o, &first);
        with(cx, o.window, |w, cx| w.input("draft one", cx));
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        click(cx, o.window, &format!("session-{}", first.0));
        let agents = agents(cx, &o);
        let draft = cx.update(|cx| {
            agents
                .read(cx)
                .session(&first)
                .unwrap()
                .composer
                .read(cx)
                .value()
                .to_string()
        });
        assert_eq!(draft, "draft one");
    }

    fn queue_of(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> (Vec<String>, bool) {
        let agents = agents(cx, o);
        cx.update(|cx| {
            let q = &agents.read(cx).session(id).unwrap().info.queue;
            (
                q.rows().iter().map(|r| r.message.text.clone()).collect(),
                q.paused(),
            )
        })
    }

    fn user_texts(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<String> {
        entries(cx, o, id)
            .into_iter()
            .filter_map(|e| match e {
                Entry::User { message, .. } => Some(message.text),
                _ => None,
            })
            .collect()
    }

    fn send_message(cx: &mut TestAppContext, o: &Opened, id: &SessionId, text: &str, steer: bool) {
        let agents = agents(cx, o);
        let (id, text) = (id.clone(), text.to_owned());
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.send_message(&id, text.into(), steer, cx).unwrap()
            })
        });
        cx.run_until_parked();
    }

    /// The newest message is sent and the turn is over.
    fn turn_done(cx: &mut TestAppContext, o: &Opened, id: &SessionId) {
        wait_until(cx, "the message to be sent", |cx| {
            matches!(
                entries(cx, o, id)
                    .iter()
                    .rev()
                    .find(|e| matches!(e, Entry::User { .. })),
                Some(Entry::User {
                    state: SendState::Sent,
                    ..
                })
            )
        });
        wait_idle(cx, o, id);
    }

    fn slow() -> Script {
        Script::new()
            .on_prompt("first", vec![Step::say("a1", &["one"]), Step::Sleep(400)])
            .on_prompt("hold", vec![Step::say("a1", &["one"]), Step::WaitCancel])
            .on_prompt("*", vec![Step::say("", &["ok"])])
    }

    #[gpui_kit::test]
    fn a_message_shows_at_once_sending_then_sent(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.input("first", cx));
        with(cx, o.window, |w, cx| w.press("enter", cx));
        // Before the executor runs anything: the entry is already there.
        assert!(matches!(
            entries(cx, &o, &id).last(),
            Some(Entry::User {
                state: SendState::Sending,
                ..
            })
        ));
        cx.run_until_parked();
        turn_done(cx, &o, &id);
        assert!(matches!(
            entries(cx, &o, &id)
                .iter()
                .find(|e| matches!(e, Entry::User { .. })),
            Some(Entry::User {
                state: SendState::Sent,
                ..
            })
        ));
        assert_eq!(user_texts(cx, &o, &id), ["first"]);
    }

    #[gpui_kit::test]
    fn a_refused_message_is_not_sent_and_retry_sends_it_again(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("bad", vec![Step::RefusePrompt("no".into())]);
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "bad");
        wait_until(cx, "not sent", |cx| {
            matches!(
                entries(cx, &o, &id)
                    .iter()
                    .find(|e| matches!(e, Entry::User { .. })),
                Some(Entry::User {
                    state: SendState::Failed { .. },
                    ..
                })
            )
        });
        wait_idle(cx, &o, &id);
        with(cx, o.window, |w, _| {
            assert!(w.try_find("not-sent-0".to_owned()).is_some());
        });
        // Its text can still be copied.
        assert!(present(cx, o.window, "copy-message-0"));
        click(cx, o.window, "retry-send-0");
        wait_until(cx, "the second line", |_| {
            log.calls()
                .iter()
                .filter(|c| *c == "session/prompt:bad")
                .count()
                == 2
        });
        wait_idle(cx, &o, &id);
        assert_eq!(user_texts(cx, &o, &id), ["bad"]);
    }

    #[gpui_kit::test]
    fn two_queued_messages_go_out_one_per_finished_turn(cx: &mut TestAppContext) {
        let script = slow();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send_message(cx, &o, &id, "first", false);
        wait_until(cx, "running", |cx| {
            state(cx, &o, &id) == SessionState::Running
        });
        send_message(cx, &o, &id, "second", false);
        send_message(cx, &o, &id, "third", false);
        assert_eq!(queue_of(cx, &o, &id).0, ["second", "third"]);
        assert!(present(cx, o.window, "queue-title"));
        assert_eq!(label_text(cx, &o, "queue-title"), "QUEUED \u{b7} 2");
        wait_until(cx, "all three sent", |cx| {
            queue_of(cx, &o, &id).0.is_empty() && user_texts(cx, &o, &id).len() == 3
        });
        wait_idle(cx, &o, &id);
        assert_eq!(user_texts(cx, &o, &id), ["first", "second", "third"]);
        let prompts: Vec<String> = log
            .calls()
            .into_iter()
            .filter(|c| c.starts_with("session/prompt:"))
            .collect();
        assert_eq!(
            prompts,
            [
                "session/prompt:first",
                "session/prompt:second",
                "session/prompt:third"
            ]
        );
    }

    fn label_text(cx: &mut TestAppContext, o: &Opened, id: &str) -> String {
        label(cx, o.window, id)
    }

    #[gpui_kit::test]
    fn stop_pauses_the_queue_and_resume_queue_sends_it(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send_message(cx, &o, &id, "hold", false);
        wait_until(cx, "running", |cx| {
            state(cx, &o, &id) == SessionState::Running
        });
        send_message(cx, &o, &id, "second", false);
        let agents_entity = agents(cx, &o);
        cx.update(|cx| agents_entity.read(cx).cancel(&id));
        wait_idle(cx, &o, &id);
        assert_eq!(queue_of(cx, &o, &id), (vec!["second".to_owned()], true));
        assert!(present(cx, o.window, "queue-resume"));
        click(cx, o.window, "queue-resume");
        wait_until(cx, "second sent", |cx| user_texts(cx, &o, &id).len() == 2);
        wait_idle(cx, &o, &id);
        assert_eq!(queue_of(cx, &o, &id).0.len(), 0);
    }

    #[gpui_kit::test]
    fn a_message_sent_while_paused_does_not_resume_the_queue(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send_message(cx, &o, &id, "hold", false);
        wait_until(cx, "running", |cx| {
            state(cx, &o, &id) == SessionState::Running
        });
        send_message(cx, &o, &id, "second", false);
        let agents_entity = agents(cx, &o);
        cx.update(|cx| agents_entity.read(cx).cancel(&id));
        wait_idle(cx, &o, &id);
        send_message(cx, &o, &id, "direct", false);
        wait_until(cx, "direct sent", |cx| user_texts(cx, &o, &id).len() == 2);
        wait_idle(cx, &o, &id);
        assert_eq!(queue_of(cx, &o, &id), (vec!["second".to_owned()], true));
    }

    #[gpui_kit::test]
    fn a_steer_sits_where_it_was_sent_and_only_when_the_agent_steers(cx: &mut TestAppContext) {
        let script = slow().caps(false, false, false, false, true);
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send_message(cx, &o, &id, "hold", false);
        wait_until(cx, "running", |cx| {
            state(cx, &o, &id) == SessionState::Running
        });
        wait_until(cx, "text", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Agent { .. }))
        });
        send_message(cx, &o, &id, "also this", true);
        wait_until(cx, "steered", |_| {
            log.calls()
                .contains(&"session/steering:also this".to_owned())
        });
        wait_until(cx, "accepted", |cx| {
            matches!(
                entries(cx, &o, &id).last(),
                Some(Entry::User {
                    steered: true,
                    state: SendState::Sent,
                    ..
                })
            )
        });
        assert_eq!(state(cx, &o, &id), SessionState::Running);
        // A queued row offers the chip, and the hint shows.
        send_message(cx, &o, &id, "later", false);
        assert!(present(cx, o.window, "queue-hint"));
        assert_eq!(label_text(cx, &o, "queue-kind-0"), "After this turn");
    }

    #[gpui_kit::test]
    fn without_steering_there_is_no_steer_hint_and_alt_enter_queues(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send_message(cx, &o, &id, "hold", false);
        wait_until(cx, "running", |cx| {
            state(cx, &o, &id) == SessionState::Running
        });
        send_message(cx, &o, &id, "later", true);
        assert_eq!(queue_of(cx, &o, &id).0, ["later"]);
        assert!(present(cx, o.window, "queue-row-0"));
        assert!(!present(cx, o.window, "queue-hint"));
    }

    #[gpui_kit::test]
    fn each_session_keeps_its_own_queue(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        send_message(cx, &o, &first, "hold", false);
        wait_until(cx, "running", |cx| {
            state(cx, &o, &first) == SessionState::Running
        });
        send_message(cx, &o, &first, "queued", false);
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        assert!(queue_of(cx, &o, &second).0.is_empty());
        click(cx, o.window, &format!("session-{}", first.0));
        assert_eq!(queue_of(cx, &o, &first).0, ["queued"]);
        assert!(present(cx, o.window, "queue-row-0"));
    }

    #[gpui_kit::test]
    fn a_restored_queue_comes_back_paused(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send_message(cx, &o, &id, "hold", false);
        wait_until(cx, "running", |cx| {
            state(cx, &o, &id) == SessionState::Running
        });
        send_message(cx, &o, &id, "queued", false);
        forget_sessions(cx, &o);
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.restore_sessions(w, cx))
        });
        cx.run_until_parked();
        assert_eq!(queue_of(cx, &o, &id), (vec!["queued".to_owned()], true));
    }

    #[gpui_kit::test]
    fn copy_puts_the_message_on_the_clipboard_and_shows_a_check(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "first");
        turn_done(cx, &o, &id);
        let user = index_of(cx, &o, &id, |e| matches!(e, Entry::User { .. }));
        assert!(present(cx, o.window, &format!("toolbar-{user}")));
        click(cx, o.window, &format!("copy-message-{user}"));
        let text = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(text.as_deref(), Some("first"));
        let agents_entity = agents(cx, &o);
        assert_eq!(
            cx.update(|cx| agents_entity.read(cx).session(&id).unwrap().copied),
            Some(user)
        );
        // An agent reply copies as well.
        let reply = index_of(cx, &o, &id, |e| matches!(e, Entry::Agent { .. }));
        click(cx, o.window, &format!("copy-message-{reply}"));
        let text = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(text.as_deref(), Some("one"));
    }

    /// `027`: Copy shows on the code block under the pointer only, and takes
    /// its code without the fence.
    #[gpui_kit::test]
    fn a_code_block_under_the_pointer_can_be_copied(cx: &mut TestAppContext) {
        let reply = "Run it:\n\n```sh\ncargo test\ncargo fmt\n```\n\nThen:\n\n```\nplain\n```\n";
        let script = Script::new().on_prompt("*", vec![Step::say("m", &[reply])]);
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "how");
        turn_done(cx, &o, &id);
        let shown = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, _| {
                let all = w.find_all("code-copy");
                all.iter().map(|b| b.visible()).collect::<Vec<_>>()
            })
        };
        assert_eq!(shown(cx), [false, false]);
        // Over the code itself, far from the button.
        let over = |cx: &mut TestAppContext, block: usize| {
            let button = with(cx, o.window, |w, _| w.find_all("code-copy")[block].bounds());
            let at = button.bottom_left() + gpui_kit::point(gpui_kit::px(-200.), gpui_kit::px(8.));
            let mut mouse = gpui_kit::VisualTestContext::from_window(o.window.into(), cx);
            mouse.simulate_mouse_move(at, None, gpui_kit::Modifiers::default());
            cx.run_until_parked();
        };
        over(cx, 0);
        assert_eq!(shown(cx), [true, false]);
        over(cx, 1);
        assert_eq!(shown(cx), [false, true]);

        let first = with(cx, o.window, |w, _| {
            let path = w.find_all("code-copy")[0].path().to_vec();
            path[path.len() - 3].clone()
        });
        over(cx, 0);
        let block = first.clone();
        with(cx, o.window, |w, cx| w.within(block).click("code-copy", cx));
        cx.run_until_parked();
        let text = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(text.as_deref(), Some("cargo test\ncargo fmt"));
        let name = |cx: &mut TestAppContext| {
            let block = first.clone();
            with(cx, o.window, |w, _| {
                w.within(block).find("code-copy").label().map(str::to_owned)
            })
        };
        assert_eq!(name(cx).as_deref(), Some("Copied"));
        cx.executor()
            .advance_clock(Duration::from_millis(crate::theme::COPY_CHECK_MS));
        cx.run_until_parked();
        assert_eq!(name(cx).as_deref(), Some("Copy"));
    }

    #[gpui_kit::test]
    fn there_is_no_edit_without_a_fork_cursor(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "first");
        turn_done(cx, &o, &id);
        let user = index_of(cx, &o, &id, |e| matches!(e, Entry::User { .. }));
        assert!(present(cx, o.window, &format!("copy-message-{user}")));
        assert!(!present(cx, o.window, &format!("edit-message-{user}")));
    }

    #[gpui_kit::test]
    fn a_finished_turn_has_a_header_and_a_footer(cx: &mut TestAppContext) {
        let tool = |cost| {
            vec![
                Step::tool("t1", ToolKind::Read, "Read a", ToolStatus::Completed),
                Step::tool("t2", ToolKind::Read, "Read b", ToolStatus::Completed),
                Step::Usage {
                    used: 1,
                    size: 100,
                    cost_cents: Some(cost),
                },
            ]
        };
        let mut script = Script::new()
            .on_prompt("one", tool(100))
            .on_prompt("two", tool(250));
        script.models = vec![("m1".into(), "Model One".into())];
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "one");
        turn_done(cx, &o, &id);
        send(cx, &o, &id, "two");
        turn_done(cx, &o, &id);
        let ends: Vec<usize> = entries(cx, &o, &id)
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, Entry::TurnEnd { .. }))
            .map(|(i, _)| i)
            .collect();
        // No cost for the first turn: its part and separator are left out.
        let first = label(cx, o.window, &format!("turn-footer-{}", ends[0]));
        assert!(first.contains("Fake \u{b7} Model One \u{b7} "), "{first}");
        assert!(!first.contains('$'), "{first}");
        let second = label(cx, o.window, &format!("turn-footer-{}", ends[1]));
        assert!(second.contains("$1.50"), "{second}");
        // The header counts the steps and folds them.
        let header = index_of(cx, &o, &id, |e| matches!(e, Entry::Tool(_)));
        let text = label(cx, o.window, &format!("turn-header-{header}"));
        assert!(text.starts_with("Completed 2 steps in "), "{text}");
        click(cx, o.window, &format!("turn-header-{header}"));
        assert!(present(cx, o.window, &format!("turn-header-{header}")));
        assert!(!present(cx, o.window, &format!("tool-{}", header + 1)));
    }

    #[gpui_kit::test]
    fn a_long_message_collapses_and_expands(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let long = (1..=8)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        send_message(cx, &o, &id, &long, false);
        turn_done(cx, &o, &id);
        let user = index_of(cx, &o, &id, |e| matches!(e, Entry::User { .. }));
        assert_eq!(
            label(cx, o.window, &format!("show-more-{user}")),
            "Show 5 more lines"
        );
        // The toggle sits on the right of the bubble.
        let (bubble, more) = with(cx, o.window, |w, _| {
            (
                w.find(format!("user-bubble-{user}")).bounds(),
                w.find(format!("show-more-{user}")).bounds(),
            )
        });
        assert!(
            bubble.right() - more.right() < gpui_kit::px(2. * crate::theme::SPACE_14),
            "{bubble:?} {more:?}"
        );
        click(cx, o.window, &format!("show-more-{user}"));
        assert!(present(cx, o.window, &format!("show-less-{user}")));
        click(cx, o.window, &format!("show-less-{user}"));
        assert!(present(cx, o.window, &format!("show-more-{user}")));
    }

    #[gpui_kit::test]
    fn a_message_is_as_wide_as_its_text_up_to_85_percent(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send_message(cx, &o, &id, "short", false);
        turn_done(cx, &o, &id);
        let long = "word ".repeat(200);
        send_message(cx, &o, &id, &long, false);
        turn_done(cx, &o, &id);
        let users: Vec<usize> = cx.update(|cx| {
            let agents = o.shell.read(cx).agents.clone();
            let agents = agents.read(cx);
            agents
                .session(&id)
                .unwrap()
                .conversation
                .entries()
                .iter()
                .enumerate()
                .filter(|(_, e)| matches!(e, Entry::User { .. }))
                .map(|(ix, _)| ix)
                .collect()
        });
        let bounds = |cx: &mut TestAppContext, ix: usize| {
            with(cx, o.window, move |w, _| {
                (
                    w.find(format!("entry-{ix}")).bounds(),
                    w.find(format!("user-bubble-{ix}")).bounds(),
                )
            })
        };
        let (entry, short) = bounds(cx, users[0]);
        assert_eq!(short.right(), entry.right(), "on the right");
        assert!(short.size.width < entry.size.width / 4., "{short:?}");
        let (entry, long) = bounds(cx, users[1]);
        let most = entry.size.width * crate::theme::USER_BUBBLE_MAX_SHARE;
        assert!(long.size.width <= most + gpui_kit::px(1.), "{long:?}");
        assert!(long.size.width > most - gpui_kit::px(40.), "{long:?}");
    }

    fn open_menu(cx: &mut TestAppContext, o: &Opened, id: &SessionId, text: &str, quotable: bool) {
        let agents = agents(cx, o);
        let (id, text) = (id.clone(), text.to_owned());
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.open_selection_menu(
                    &id,
                    SelectionMenu {
                        text,
                        at: gpui_kit::point(gpui_kit::px(40.), gpui_kit::px(40.)),
                        quotable,
                    },
                    cx,
                )
            })
        });
        cx.run_until_parked();
    }

    /// The draft's text, as the composer holds it.
    fn draft(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
        let agents = agents(cx, o);
        cx.update(|cx| {
            let composer = agents.read(cx).session(id).unwrap().composer.clone();
            composer.read(cx).value().to_string()
        })
    }

    /// Quote types the selection into the composer as a block quote, and
    /// the reply is typed under it (`037`).
    #[gpui_kit::test]
    fn a_quoted_selection_is_sent_as_a_block_quote_before_the_text(cx: &mut TestAppContext) {
        let script = slow();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        open_menu(cx, &o, &id, "picked line", true);
        click(cx, o.window, "selection-quote");
        assert!(!present(cx, o.window, "selection-menu"));
        assert!(
            !present(cx, o.window, "draft-quotes"),
            "nothing above the composer"
        );
        assert_eq!(draft(cx, &o, &id), "> picked line\n\n");
        send(cx, &o, &id, "why");
        turn_done(cx, &o, &id);
        assert!(
            log.calls()
                .contains(&"session/prompt:> picked line\n\nwhy".to_owned())
        );
        assert_eq!(draft(cx, &o, &id), "");
    }

    /// Double-clicks the word at `at` in `id` (selecting it), then
    /// right-clicks it.
    fn select_and_right_click(cx: &mut TestAppContext, o: &Opened, id: &str, at: (f32, f32)) {
        use gpui_kit::MouseButton;
        use gpui_kit::test::ClickOptions;
        let at = gpui_kit::point(gpui_kit::px(at.0), gpui_kit::px(at.1));
        for options in [
            ClickOptions::new().with_offset(at).with_count(2),
            ClickOptions::new()
                .with_offset(at)
                .with_button(MouseButton::Right),
        ] {
            let id = id.to_owned();
            with(cx, o.window, |w, cx| w.click_with_options(id, options, cx));
            cx.run_until_parked();
        }
    }

    #[gpui_kit::test]
    fn right_clicking_a_selection_in_a_reply_offers_quote(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "first");
        turn_done(cx, &o, &id);
        let reply = index_of(cx, &o, &id, |e| matches!(e, Entry::Agent { .. }));
        select_and_right_click(cx, &o, &format!("entry-{reply}"), (4., 8.));
        assert!(present(cx, o.window, "selection-quote"));
        click(cx, o.window, "selection-quote");
        assert!(draft(cx, &o, &id).starts_with("> "));
    }

    #[gpui_kit::test]
    fn selecting_in_a_reply_opens_the_menu_without_a_right_click(cx: &mut TestAppContext) {
        use gpui_kit::test::ClickOptions;
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "first");
        turn_done(cx, &o, &id);
        let reply = index_of(cx, &o, &id, |e| matches!(e, Entry::Agent { .. }));
        // A plain click selects nothing and opens nothing.
        let at = gpui_kit::point(gpui_kit::px(4.), gpui_kit::px(8.));
        let entry = format!("entry-{reply}");
        for (count, menu) in [(1, false), (2, true)] {
            let entry = entry.clone();
            with(cx, o.window, |w, cx| {
                w.click_with_options(
                    entry,
                    ClickOptions::new().with_offset(at).with_count(count),
                    cx,
                )
            });
            cx.run_until_parked();
            assert_eq!(
                present(cx, o.window, "selection-quote"),
                menu,
                "{count} clicks"
            );
        }
        // Picking Quote closes the menu; releasing on it does not reopen it.
        click(cx, o.window, "selection-quote");
        assert!(!present(cx, o.window, "selection-menu"));
        assert!(draft(cx, &o, &id).starts_with("> "));
    }

    #[gpui_kit::test]
    fn messages_and_the_composer_follow_chat_font_size(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "first");
        turn_done(cx, &o, &id);
        let user = index_of(cx, &o, &id, |e| matches!(e, Entry::User { .. }));
        let reply = index_of(cx, &o, &id, |e| matches!(e, Entry::Agent { .. }));
        let composer = {
            let agents = agents(cx, &o);
            cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone())
        };
        let heights = |cx: &mut TestAppContext| {
            let [sent, reply] = [format!("entry-{user}"), format!("entry-{reply}")]
                .map(|id| with(cx, o.window, move |w, _| w.find(id).bounds().size.height));
            let input = cx.update(|cx| composer.read(cx).line_height().unwrap());
            [sent, reply, input]
        };
        let before = heights(cx);
        // The default keeps the composer's rows as they were.
        assert_eq!(before[2], gpui_kit::px(16.));
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.settings
                    .write(coris_settings::Scope::User, "chat.font_size", 28.into())
                    .unwrap();
                s.apply_settings_change(cx);
            })
        });
        cx.run_until_parked();
        let after = heights(cx);
        for (i, what) in ["sent message", "reply", "composer"].iter().enumerate() {
            assert!(after[i] > before[i], "{what}: {before:?} -> {after:?}");
        }
    }

    /// 040 US1: the New session composer reads like the chat's one, and
    /// both follow the chat font size.
    #[gpui_kit::test]
    fn new_session_composer_matches_the_chat_font(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let chat = {
            let agents = agents(cx, &o);
            cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone())
        };
        click(cx, o.window, "new-session");
        let draft = {
            let shell = o.shell.clone();
            cx.update(|cx| shell.read(cx).draft.clone().unwrap().read(cx).task.clone())
        };
        let (rows, _) = cx.update(|cx| (draft.read(cx).line_height().unwrap(), ()));
        assert_eq!(rows, gpui_kit::px(16.), "the chat's rows at the default");
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.settings
                    .write(coris_settings::Scope::User, "chat.font_size", 28.into())
                    .unwrap();
                s.apply_settings_change(cx);
            })
        });
        cx.run_until_parked();
        let draft_rows = cx.update(|cx| draft.read(cx).line_height().unwrap());
        // Back in the chat, whose composer follows the same size.
        click(cx, o.window, "draft-close");
        let agents = agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, cx| a.select(&id, cx)));
        cx.run_until_parked();
        let chat_rows = cx.update(|cx| chat.read(cx).line_height().unwrap());
        assert!(draft_rows > gpui_kit::px(16.), "the draft follows the size");
        assert_eq!(draft_rows, chat_rows, "same rows at 28 px");
    }

    #[gpui_kit::test]
    fn a_selection_in_a_sent_message_can_be_copied(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "first");
        turn_done(cx, &o, &id);
        let user = index_of(cx, &o, &id, |e| matches!(e, Entry::User { .. }));
        // The bubble's text starts 14 px from its edge.
        let entry = format!("user-bubble-{user}");
        let on_text = (crate::theme::SPACE_14 + 6., crate::theme::SPACE_10 + 6.);
        select_and_right_click(cx, &o, &entry, on_text);
        assert!(present(cx, o.window, "selection-copy"));
        assert!(!present(cx, o.window, "selection-quote"));
        click(cx, o.window, "selection-copy");
        let text = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(text.as_deref(), Some("first"));
    }

    #[gpui_kit::test]
    fn a_selection_in_a_message_offers_copy_only(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        open_menu(cx, &o, &id, "mine", false);
        assert!(present(cx, o.window, "selection-copy"));
        assert!(!present(cx, o.window, "selection-quote"));
        click(cx, o.window, "selection-copy");
        let text = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(text.as_deref(), Some("mine"));
        assert!(!present(cx, o.window, "selection-menu"));
    }

    /// "- " becomes a bullet, ⇧⏎ starts the next item, ⇥ moves it in, and
    /// the bullets are sent as markdown (`037`).
    #[gpui_kit::test]
    fn the_composer_makes_lists_as_they_are_typed(cx: &mut TestAppContext) {
        let script = slow();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        focus_composer(cx, &o, &id);
        for text in ["-", " ", "a"] {
            type_task(cx, o.window, text);
        }
        assert_eq!(draft(cx, &o, &id), "\u{2022} a");
        with(cx, o.window, |w, cx| w.press("shift-enter", cx));
        type_task(cx, o.window, "b");
        with(cx, o.window, |w, cx| w.press("tab", cx));
        assert_eq!(draft(cx, &o, &id), "\u{2022} a\n  \u{2022} b");
        // An empty item ends the list.
        with(cx, o.window, |w, cx| w.press("shift-enter", cx));
        with(cx, o.window, |w, cx| w.press("shift-enter", cx));
        assert_eq!(draft(cx, &o, &id), "\u{2022} a\n  \u{2022} b\n");
        type_task(cx, o.window, "1. x");
        with(cx, o.window, |w, cx| w.press("shift-enter", cx));
        assert_eq!(draft(cx, &o, &id), "\u{2022} a\n  \u{2022} b\n1. x\n2. ");
        with(cx, o.window, |w, cx| w.press("enter", cx));
        turn_done(cx, &o, &id);
        assert!(
            log.calls()
                .contains(&"session/prompt:- a\n  - b\n1. x\n2.".to_owned()),
            "{:?}",
            log.calls()
        );
    }

    fn running() -> serde_json::Value {
        serde_json::json!({ "state": "running" })
    }

    fn ended() -> serde_json::Value {
        serde_json::json!({ "state": "idle", "stopReason": "end_turn" })
    }

    fn subagent_ix(cx: &mut TestAppContext, o: &Opened, id: &SessionId, child: &str) -> usize {
        index_of(cx, o, id, |e| matches!(e, Entry::Tool(t) if t.id == child))
    }

    /// A child session is a block where it started, with its type, task,
    /// counts and last four steps; none of its calls is the main agent's.
    /// The chip opens the Agent map, whose row opens its transcript
    /// (`049` US1, US4, US6).
    #[gpui_kit::test]
    fn a_sub_agent_is_a_block_and_the_agent_map_opens_its_transcript(cx: &mut TestAppContext) {
        let mut steps = vec![
            Step::child("c1", "Find every caller", "Explore", running()),
            Step::message("main", "c1", "List file and line of each caller"),
        ];
        for n in 1..=5 {
            steps.push(
                Step::tool(
                    &format!("r{n}"),
                    ToolKind::Read,
                    &format!("Read src/f{n}.rs"),
                    ToolStatus::Completed,
                )
                .on("c1"),
            );
        }
        steps
            .push(Step::tool("r6", ToolKind::Read, "Read src/f6.rs", ToolStatus::Running).on("c1"));
        steps.push(Step::say("m1", &["Found 7 callers"]).on("c1"));
        steps.push(Step::WaitCancel);
        let script = Script::new().on_prompt("go", steps);
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "composer-agent-map"));
        send(cx, &o, &id, "go");
        wait_until(cx, "the sub-agent's steps", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Tool(t) if t.id == "r6"))
                && present(cx, o.window, "composer-agent-map")
        });
        let ix = subagent_ix(cx, &o, &id, "c1");
        assert_eq!(
            label(cx, o.window, &format!("subagent-{ix}")),
            "Explore \u{b7} Find every caller"
        );
        assert!(
            label(cx, o.window, &format!("subagent-counts-{ix}")).starts_with("6 tools \u{b7} ")
        );
        // The last four steps, and a link to all of them.
        assert!(!present(cx, o.window, &format!("subagent-step-{ix}-1")));
        assert!(present(cx, o.window, &format!("subagent-step-{ix}-2")));
        assert!(present(cx, o.window, &format!("subagent-step-{ix}-5")));
        assert!(present(cx, o.window, &format!("subagent-all-steps-{ix}")));
        let r1 = subagent_ix(cx, &o, &id, "r1");
        assert!(!present(cx, o.window, &format!("entry-{r1}")));
        assert!(!present(cx, o.window, &format!("tool-group-{r1}")));
        // Folds and opens.
        click(cx, o.window, &format!("subagent-toggle-{ix}"));
        assert!(!present(cx, o.window, &format!("subagent-step-{ix}-5")));
        click(cx, o.window, &format!("subagent-toggle-{ix}"));
        assert!(present(cx, o.window, &format!("subagent-step-{ix}-5")));

        assert_eq!(
            label(cx, o.window, "composer-agent-map"),
            "Agent map: 1 subagent running"
        );
        click(cx, o.window, "composer-agent-map");
        assert!(present(cx, o.window, "agent-map-main"));
        assert_eq!(
            label(cx, o.window, "agent-map-0"),
            "Explore \u{b7} Find every caller"
        );
        click(cx, o.window, "agent-map-0");
        assert!(!present(cx, o.window, "agent-map"));
        assert!(present(cx, o.window, "subagent-pane"));
        assert!(present(cx, o.window, "subagent-pane-prompt"));
        assert!(present(cx, o.window, "subagent-pane-message-0"));
        assert!(present(cx, o.window, "subagent-pane-note"));
        click(cx, o.window, "subagent-pane-close");
        assert!(!present(cx, o.window, "subagent-pane"));
        // The arrow opens it too, and Esc closes it.
        click(cx, o.window, &format!("subagent-open-{ix}"));
        assert!(present(cx, o.window, "subagent-pane"));
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("escape", cx));
        assert!(!present(cx, o.window, "subagent-pane"));

        // Stop ends the sub-agent alone.
        click(cx, o.window, &format!("subagent-stop-{ix}"));
        wait_until(cx, "the child's cancel", |_| {
            log.calls().iter().any(|c| c == "session/cancel:c1")
        });
        assert_eq!(state(cx, &o, &id), SessionState::Running);
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
    }

    /// A finished sub-agent folds and says what it returned; a turn of two
    /// has a header with their states (`049` US1).
    #[gpui_kit::test]
    fn finished_sub_agents_fold_and_a_turn_of_two_has_a_header(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt(
            "go",
            vec![
                Step::child("c1", "Find every caller", "Explore", running()),
                Step::child("c2", "List the tests", "Explore", running()),
                Step::tool("r1", ToolKind::Read, "Read a.rs", ToolStatus::Completed).on("c2"),
                Step::message(
                    "c2",
                    "main",
                    "## 3 **test** files\n\n- `a.rs`\n- b.rs\n- c.rs\n- d.rs\n- e.rs",
                ),
                Step::child("c2", "List the tests", "Explore", ended()),
                Step::WaitCancel,
            ],
        );
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "go");
        let c2 = |cx: &mut TestAppContext| {
            entries(cx, &o, &id).iter().find_map(|e| match e {
                Entry::Tool(t) if t.id == "c2" => Some(t.status),
                _ => None,
            })
        };
        wait_until(cx, "the second sub-agent's end", |cx| {
            c2(cx) == Some(ToolStatus::Completed)
        });
        let first = subagent_ix(cx, &o, &id, "c1");
        let second = subagent_ix(cx, &o, &id, "c2");
        assert_eq!(
            label(cx, o.window, &format!("subagents-header-{first}")),
            "1 running \u{b7} 1 done"
        );
        assert!(!present(
            cx,
            o.window,
            &format!("subagents-header-{second}")
        ));
        assert!(present(
            cx,
            o.window,
            &format!("subagent-returned-{second}")
        ));
        assert!(!present(cx, o.window, &format!("subagent-steps-{second}")));
        // What it returned is three lines of plain words folded, all of it
        // as Markdown open.
        let returned = format!("subagent-returned-{second}");
        assert_eq!(
            label(cx, o.window, &returned),
            "Returned: \u{201c}3 test files a.rs b.rs c.rs d.rs e.rs\u{201d}"
        );
        let height = |cx: &mut TestAppContext| {
            let id = returned.clone();
            with(cx, o.window, |w, _| w.find(id).bounds().size.height)
        };
        let folded = height(cx);
        click(cx, o.window, &returned);
        assert!(present(cx, o.window, &format!("subagent-steps-{second}")));
        assert!(height(cx) > folded);
        click(cx, o.window, &format!("subagent-toggle-{second}"));
        assert!(!present(cx, o.window, &format!("subagent-steps-{second}")));
        assert_eq!(height(cx), folded);
        assert!(!present(cx, o.window, &format!("subagent-stop-{second}")));
        assert!(present(cx, o.window, &format!("subagent-stop-{first}")));
        assert_eq!(
            label(cx, o.window, "composer-agent-map"),
            "Agent map: 1 subagent running"
        );
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
    }

    /// A sub-agent whose call ends with no last report folds, even one the
    /// user folded while it ran; the chevron opens it (`049` US1).
    #[gpui_kit::test]
    fn a_sub_agent_folds_when_its_call_ends(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt(
            "go",
            vec![
                Step::child("c1", "Find every caller", "Explore", running()),
                Step::child("c2", "List the tests", "Explore", running()),
                Step::tool("r1", ToolKind::Read, "Read a.rs", ToolStatus::Completed).on("c1"),
                Step::tool("r2", ToolKind::Read, "Read b.rs", ToolStatus::Completed).on("c2"),
                Step::ask_command("t1", "ls").then_on(
                    Some(PermissionOptionKind::AllowOnce),
                    vec![
                        Step::update("c1", Some(ToolStatus::Completed), Some(&["7 callers"])),
                        Step::update("c2", Some(ToolStatus::Completed), Some(&["3 files"])),
                        Step::WaitCancel,
                    ],
                ),
            ],
        );
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "go");
        wait_until(cx, "the request", |cx| {
            state(cx, &o, &id) == SessionState::NeedsApproval
        });
        let first = subagent_ix(cx, &o, &id, "c1");
        let second = subagent_ix(cx, &o, &id, "c2");
        let steps = |ix: usize| format!("subagent-steps-{ix}");
        assert!(present(cx, o.window, &steps(first)));
        assert!(present(cx, o.window, &steps(second)));
        // The user folds the second while it runs.
        click(cx, o.window, &format!("subagent-toggle-{second}"));
        assert!(!present(cx, o.window, &steps(second)));

        let ask = index_of(cx, &o, &id, |e| matches!(e, Entry::Permission(_)));
        click(cx, o.window, &format!("permission-{ask}-0"));
        let ended = |cx: &mut TestAppContext| {
            entries(cx, &o, &id)
                .iter()
                .filter(|e| matches!(e, Entry::Tool(t) if t.subagent.is_some() && t.status == ToolStatus::Completed))
                .count()
                == 2
        };
        wait_until(cx, "the sub-agents' ends", ended);
        for ix in [first, second] {
            assert!(!present(cx, o.window, &steps(ix)));
            assert!(!present(cx, o.window, &format!("subagent-stop-{ix}")));
            assert!(present(cx, o.window, &format!("subagent-returned-{ix}")));
        }
        click(cx, o.window, &format!("subagent-toggle-{first}"));
        assert!(present(cx, o.window, &steps(first)));
        click(cx, o.window, &format!("subagent-toggle-{first}"));
        assert!(!present(cx, o.window, &steps(first)));
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
    }

    /// A sub-agent's request is inside its block and answered there; the
    /// session needs approval (`049` US3).
    #[gpui_kit::test]
    fn a_sub_agents_request_is_answered_in_its_block(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt(
            "go",
            vec![
                Step::child("c1", "Check the provider", "general-purpose", running()),
                Step::ask_command("t1", "cargo tree -i stripe").on("c1"),
                Step::say("", &["after"]),
            ],
        );
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "go");
        wait_until(cx, "the request", |cx| {
            state(cx, &o, &id) == SessionState::NeedsApproval
        });
        let ix = subagent_ix(cx, &o, &id, "c1");
        let ask = index_of(cx, &o, &id, |e| matches!(e, Entry::Permission(_)));
        assert!(present(cx, o.window, &format!("subagent-request-{ix}")));
        assert!(!present(cx, o.window, &format!("permission-{ask}-1")));
        assert!(present(cx, o.window, &format!("session-approve-{}", id.0)));
        click(cx, o.window, &format!("subagent-allow-{ix}"));
        wait_idle(cx, &o, &id);
        assert!(log.calls().iter().any(|c| c == "permission:AllowOnce"));
        assert!(!present(cx, o.window, &format!("subagent-request-{ix}")));
    }

    /// The sessions list counts a session's sub-agents and lists the
    /// running ones under the selected session; Claude Code's Agent call
    /// without child sessions draws the same block, and Stop then stops the
    /// turn (`049` US2, US5).
    #[gpui_kit::test]
    fn agent_calls_are_blocks_and_the_sessions_list_shows_them(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt(
            "go",
            vec![
                Step::tool("a1", ToolKind::Think, "Map the parser", ToolStatus::Running)
                    .subagent("Explore", "Find where tokens are read"),
                Step::tool("r1", ToolKind::Read, "Read lexer.rs", ToolStatus::Completed)
                    .parent("a1"),
                Step::WaitCancel,
            ],
        );
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "go");
        wait_until(cx, "the sub-agent's call", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Tool(t) if t.id == "r1"))
        });
        let ix = subagent_ix(cx, &o, &id, "a1");
        assert_eq!(
            label(cx, o.window, &format!("subagent-{ix}")),
            "Explore \u{b7} Map the parser"
        );
        assert!(present(cx, o.window, &format!("subagent-step-{ix}-0")));
        assert!(present(
            cx,
            o.window,
            &format!("session-subagents-{}", id.0)
        ));
        assert!(present(
            cx,
            o.window,
            &format!("session-subagent-0-{}", id.0)
        ));
        click(cx, o.window, &format!("session-subagent-0-{}", id.0));
        // No child session to stop alone: the turn stops.
        click(cx, o.window, &format!("subagent-stop-{ix}"));
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "composer-agent-map"));
        assert!(!present(
            cx,
            o.window,
            &format!("session-subagent-0-{}", id.0)
        ));
        assert!(present(
            cx,
            o.window,
            &format!("session-subagents-{}", id.0)
        ));
    }

    /// Each quote goes in at the caret, so several can be answered in one
    /// message (`037`).
    #[gpui_kit::test]
    fn quotes_go_in_at_the_caret_in_order(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        open_menu(cx, &o, &id, "first", true);
        click(cx, o.window, "selection-quote");
        type_task(cx, o.window, "yes");
        open_menu(cx, &o, &id, "second", true);
        click(cx, o.window, "selection-quote");
        assert_eq!(draft(cx, &o, &id), "> first\n\nyes\n\n> second\n\n");
    }

    #[gpui_kit::test]
    fn quotes_alone_make_a_message(cx: &mut TestAppContext) {
        let script = slow();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        open_menu(cx, &o, &id, "only this", true);
        click(cx, o.window, "selection-quote");
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("enter", cx));
        cx.run_until_parked();
        turn_done(cx, &o, &id);
        assert!(
            log.calls()
                .contains(&"session/prompt:> only this".to_owned())
        );
    }

    fn attach(cx: &mut TestAppContext, o: &Opened, id: &SessionId, paths: Vec<PathBuf>) {
        let agents = agents(cx, o);
        let id = id.clone();
        cx.update(|cx| agents.update(cx, |a, cx| a.attach_paths(&id, &paths, cx)));
        cx.run_until_parked();
    }

    fn attach_png(cx: &mut TestAppContext, o: &Opened, id: &SessionId) {
        let agents = agents(cx, o);
        let id = id.clone();
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.attach_image(&id, "image/png", vec![1, 2, 3], cx)
            })
        });
        cx.run_until_parked();
    }

    fn send_composer(cx: &mut TestAppContext, o: &Opened, id: &SessionId, text: &str) {
        send(cx, o, id, text);
    }

    #[gpui_kit::test]
    fn a_dropped_file_and_a_pasted_image_are_sent_as_the_agent_allows(cx: &mut TestAppContext) {
        let script = slow().caps(true, true, false, false, false);
        let log = script.clone();
        let o = open_with(cx, script, "", |dir| {
            std::fs::write(dir.join("notes.txt"), "hello").unwrap();
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let file = o.dir.path().join("proj").join("notes.txt");
        attach(cx, &o, &id, vec![file]);
        attach_png(cx, &o, &id);
        // The file is a chip, the image a thumbnail.
        assert!(
            present(cx, o.window, "attachment-0") && present(cx, o.window, "attachment-thumb-1")
        );
        assert!(!present(cx, o.window, "attachment-1"));
        send_composer(cx, &o, &id, "look");
        turn_done(cx, &o, &id);
        let calls = log.calls();
        assert!(
            calls
                .iter()
                .any(|c| c.starts_with("prompt/part:[embedded file://")),
            "{calls:?}"
        );
        assert!(
            calls.contains(&"prompt/part:[image image/png]".to_owned()),
            "{calls:?}"
        );
        // Cleared after Send, and shown on the sent bubble.
        assert!(!present(cx, o.window, "attachment-0"));
        let user = index_of(cx, &o, &id, |e| matches!(e, Entry::User { .. }));
        assert!(present(cx, o.window, &format!("sent-attachment-{user}-0")));
        assert!(present(
            cx,
            o.window,
            &format!("sent-attachment-thumb-{user}-1")
        ));
    }

    #[gpui_kit::test]
    fn a_pasted_image_shows_as_a_thumbnail_until_removed(cx: &mut TestAppContext) {
        use gpui_kit::{ClipboardEntry, ClipboardItem, Image, ImageFormat};
        let o = open_with(cx, slow().caps(true, true, false, false, false), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        cx.update(|cx| {
            cx.write_to_clipboard(ClipboardItem {
                entries: vec![ClipboardEntry::Image(Image::from_bytes(
                    ImageFormat::Png,
                    vec![0x89, b'P', b'N', b'G'],
                ))],
            })
        });
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("secondary-v", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "attachment-thumb-0"));
        assert!(!present(cx, o.window, "attachment-0"), "not a chip");
        click(cx, o.window, "attachment-remove-0");
        assert!(!present(cx, o.window, "attachment-thumb-0"));
    }

    /// The worktree icon and the changed lines stay in the row however long
    /// the branch is.
    #[gpui_kit::test]
    fn a_long_branch_leaves_room_for_the_worktree_icon_and_the_tally(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let (row, icon) = (
            format!("session-{}", id.0),
            format!("session-worktree-{}", id.0),
        );
        assert!(!present(cx, o.window, &icon), "in the working copy");
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                let info = &mut a.session_mut(&id).unwrap().info;
                info.changes.added = 12;
                info.changes.removed = 3;
                info.workdir = SessionWorkdir::Worktree {
                    project: o.proj(),
                    worktree: o.proj(),
                    branch: "agent/a-very-long-branch-name-that-does-not-fit-the-row".into(),
                    base: "main".into(),
                };
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert_eq!(label_text(cx, &o, &icon), "Own worktree");
        assert_eq!(label_text(cx, &o, "chat-worktree"), "Own worktree");
        let removed = format!("session-removed-{}", id.0);
        let (row, icon, removed) = with(cx, o.window, |w, _| {
            (
                w.find(row).bounds(),
                w.find(icon).bounds(),
                w.find(removed).bounds(),
            )
        });
        assert!(icon.right() <= removed.left(), "{icon:?} {removed:?}");
        assert!(removed.right() <= row.right(), "{removed:?} in {row:?}");
    }

    /// A tall image is cropped to its tile, not drawn over the composer.
    #[gpui_kit::test]
    fn a_tall_pasted_image_stays_in_its_tile(cx: &mut TestAppContext) {
        // A grey 2 × 40 PNG.
        const TALL: &[u8] = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x02\x00\x00\x00\x28\x08\x00\x00\x00\x00\xf1\xea\x74\xa8\x00\x00\x00\x0e\x49\x44\x41\x54\x78\xda\x63\x68\x68\x60\x18\x08\x04\x00\x60\xff\x28\x01\x46\xed\xad\x6a\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";
        let o = open_with(cx, slow(), "", |_| {});
        click(cx, o.window, "new-session");
        let draft = cx.update(|cx| o.shell.read(cx).draft.clone().expect("a draft"));
        cx.update(|cx| {
            draft.update(cx, |d, cx| {
                d.attachments.push(coris_agent::check_image(
                    1,
                    "tall.png",
                    "image/png",
                    TALL.into(),
                ));
                cx.notify();
            })
        });
        cx.run_until_parked();
        let tile = with(cx, o.window, |w, _| {
            w.find("draft-attachment-thumb-0").bounds()
        });
        let image = gpui_kit::VisualTestContext::from_window(o.window.into(), cx)
            .debug_bounds("thumbnail-image")
            .expect("the image is drawn");
        assert!(
            image.size.height <= tile.size.height,
            "{image:?} in {tile:?}"
        );
        assert!(image.size.width <= tile.size.width, "{image:?} in {tile:?}");
    }

    /// An image pasted into the new session's draft attaches to it and goes
    /// with the first message (`043`).
    #[gpui_kit::test]
    fn an_image_pastes_into_the_draft_and_goes_with_the_task(cx: &mut TestAppContext) {
        use gpui_kit::{ClipboardEntry, ClipboardItem, Image, ImageFormat};
        let mut script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        script.image = true;
        let o = open_with(cx, script, "", |_| {});
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-where", "draft-where-folder");
        let draft = cx.update(|cx| o.shell.read(cx).draft.clone().expect("a draft"));
        with(cx, o.window, |w, cx| {
            let focus = gpui_kit::Focusable::focus_handle(draft.read(cx).task.read(cx), cx);
            w.focus(&focus, cx)
        });
        cx.update(|cx| {
            cx.write_to_clipboard(ClipboardItem {
                entries: vec![ClipboardEntry::Image(Image::from_bytes(
                    ImageFormat::Png,
                    vec![0x89, b'P', b'N', b'G'],
                ))],
            })
        });
        with(cx, o.window, |w, cx| w.press("secondary-v", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "draft-attachment-thumb-0"));
        click(cx, o.window, "draft-attachment-remove-0");
        assert!(!present(cx, o.window, "draft-attachment-thumb-0"));
        with(cx, o.window, |w, cx| w.press("secondary-v", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "draft-attachment-thumb-0"));

        type_task(cx, o.window, "what is this");
        send_draft(cx, &o);
        wait_until(cx, "the draft to become a session", |cx| {
            !present(cx, o.window, "new-session-draft")
        });
        let id = selected(cx, &o);
        wait_until(cx, "the message with its image", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::User { message, .. } if message.attachments.len() == 1))
        });
    }

    #[gpui_kit::test]
    fn a_file_copied_in_the_finder_pastes_as_an_attachment(cx: &mut TestAppContext) {
        use gpui_kit::{ClipboardEntry, ClipboardItem, ClipboardString, ExternalPaths};
        let o = open_with(cx, slow(), "", |dir| {
            std::fs::write(dir.join("notes.txt"), "hello").unwrap();
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        // The Finder puts the path and the file's name on the clipboard.
        let file = o.dir.path().join("proj").join("notes.txt");
        cx.update(|cx| {
            cx.write_to_clipboard(ClipboardItem {
                entries: vec![
                    ClipboardEntry::ExternalPaths(ExternalPaths(vec![file].into())),
                    ClipboardEntry::String(ClipboardString::new("notes.txt".into())),
                ],
            })
        });
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("secondary-v", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "attachment-0"));
        let agents_entity = agents(cx, &o);
        let composer = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .composer
                .clone()
        });
        assert_eq!(composer_text(cx, &composer), "");
    }

    #[gpui_kit::test]
    fn an_image_the_agent_does_not_take_blocks_send_until_removed(cx: &mut TestAppContext) {
        let script = slow();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        attach_png(cx, &o, &id);
        assert!(label(cx, o.window, "attachment-reason").contains("not supported by Fake"));
        send_composer(cx, &o, &id, "look");
        assert!(
            !log.calls()
                .iter()
                .any(|c| c.starts_with("session/prompt:look"))
        );
        click(cx, o.window, "attachment-remove-0");
        assert!(!present(cx, o.window, "attachment-0"));
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("enter", cx));
        cx.run_until_parked();
        turn_done(cx, &o, &id);
        assert!(log.calls().iter().any(|c| c == "session/prompt:look"));
    }

    #[gpui_kit::test]
    fn a_big_file_is_refused_and_a_deleted_one_turns_to_an_error(cx: &mut TestAppContext) {
        let script = slow().caps(true, true, false, false, false);
        let o = open_with(cx, script, "", |dir| {
            std::fs::write(dir.join("big.txt"), vec![b'a'; 1_100_000]).unwrap();
            std::fs::write(dir.join("small.txt"), "x").unwrap();
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let proj = o.dir.path().join("proj");
        attach(cx, &o, &id, vec![proj.join("big.txt")]);
        assert!(label(cx, o.window, "attachment-reason").contains("1 MB"));
        click(cx, o.window, "attachment-remove-0");
        attach(cx, &o, &id, vec![proj.join("small.txt")]);
        std::fs::remove_file(proj.join("small.txt")).unwrap();
        send_composer(cx, &o, &id, "go");
        assert!(label(cx, o.window, "attachment-reason").contains("is missing"));
        assert!(user_texts(cx, &o, &id).is_empty());
    }

    #[gpui_kit::test]
    fn without_embedded_context_a_file_goes_as_a_link(cx: &mut TestAppContext) {
        let script = slow().caps(true, false, false, false, false);
        let log = script.clone();
        let o = open_with(cx, script, "", |dir| {
            std::fs::write(dir.join("notes.txt"), "hello").unwrap();
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        attach(
            cx,
            &o,
            &id,
            vec![o.dir.path().join("proj").join("notes.txt")],
        );
        send_composer(cx, &o, &id, "look");
        turn_done(cx, &o, &id);
        let calls = log.calls();
        assert!(
            calls
                .iter()
                .any(|c| c.starts_with("prompt/part:[link file://")),
            "{calls:?}"
        );
        assert!(
            !calls.iter().any(|c| c.starts_with("prompt/part:[embedded")),
            "{calls:?}"
        );
    }

    fn command_script() -> Script {
        slow().on_prompt(
            "/compact",
            vec![
                Step::Usage {
                    used: 180_000,
                    size: 200_000,
                    cost_cents: None,
                },
                Step::Compact {
                    id: "c1".into(),
                    summary: "we fixed A".into(),
                    status: coris_agent::CompactionStatus::InProgress,
                },
                Step::Compact {
                    id: "c1".into(),
                    summary: String::new(),
                    status: coris_agent::CompactionStatus::Completed,
                },
                Step::Usage {
                    used: 21_000,
                    size: 200_000,
                    cost_cents: None,
                },
            ],
        )
    }

    fn open_session_menu(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "session-more");
        assert!(present(cx, o.window, "session-menu"));
    }

    #[gpui_kit::test]
    fn the_more_menu_lists_its_items_and_hides_compact_without_the_command(
        cx: &mut TestAppContext,
    ) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        open_session_menu(cx, &o);
        for item in [
            "session-menu-rename",
            "session-menu-copy",
            "session-menu-export",
            "session-menu-clear",
            "session-menu-archive",
        ] {
            assert!(present(cx, o.window, item), "{item}");
        }
        assert!(!present(cx, o.window, "session-menu-compact"));
        assert!(!present(cx, o.window, "session-menu-delete"));
    }

    #[gpui_kit::test]
    fn rename_survives_a_title_from_the_agent(cx: &mut TestAppContext) {
        let script = slow().on_prompt("name", vec![Step::Title("Agent title".into())]);
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let agents = agents(cx, &o);
        let target = id.clone();
        cx.update(|cx| agents.update(cx, |a, cx| a.rename(&target, "  My name ", cx)));
        send(cx, &o, &id, "name");
        turn_done(cx, &o, &id);
        let (title, set) = cx.update(|cx| {
            let a = agents.read(cx);
            let s = a.session(&id).unwrap();
            (s.info.title.clone(), s.info.title_set_by_user)
        });
        assert_eq!((title.as_str(), set), ("My name", true));
    }

    #[gpui_kit::test]
    fn copy_transcript_puts_the_markdown_on_the_clipboard(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "first");
        turn_done(cx, &o, &id);
        let expected = {
            let agents = agents(cx, &o);
            cx.update(|cx| agents.read(cx).transcript(&id).unwrap())
        };
        assert!(expected.contains("## You"));
        open_session_menu(cx, &o);
        click(cx, o.window, "session-menu-copy");
        let text = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(text.as_deref(), Some(expected.as_str()));
    }

    #[gpui_kit::test]
    fn clear_asks_then_empties_the_transcript_and_keeps_a_before_clear_copy(
        cx: &mut TestAppContext,
    ) {
        let script = slow();
        let log = script.clone().caps(false, false, false, true, false);
        let o = open_with(cx, log, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "first");
        turn_done(cx, &o, &id);
        assert!(!entries(cx, &o, &id).is_empty());
        open_session_menu(cx, &o);
        click(cx, o.window, "session-menu-clear");
        assert!(present(cx, o.window, "dialog"));
        // Cancelling changes nothing.
        click(cx, o.window, "dialog-cancel");
        assert!(!entries(cx, &o, &id).is_empty());
        open_session_menu(cx, &o);
        click(cx, o.window, "session-menu-clear");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "an empty transcript", |cx| {
            entries(cx, &o, &id).is_empty() && state(cx, &o, &id) == SessionState::Idle
        });
        let agents = agents(cx, &o);
        let copies = cx.update(|cx| {
            agents
                .read(cx)
                .sessions()
                .iter()
                .filter(|s| s.info.read_only)
                .map(|s| {
                    (
                        s.info.title.clone(),
                        s.info.closed,
                        s.conversation.entries().len(),
                    )
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(copies.len(), 1);
        assert!(copies[0].0.ends_with("(before clear)"));
        assert!(copies[0].1 && copies[0].2 > 0);
    }

    #[gpui_kit::test]
    fn clear_is_disabled_during_a_turn_and_typed_clear_opens_the_dialog(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send_message(cx, &o, &id, "hold", false);
        wait_until(cx, "running", |cx| {
            state(cx, &o, &id) == SessionState::Running
        });
        {
            let agents = agents(cx, &o);
            assert!(!cx.update(|cx| agents.read(cx).can_clear(&id)));
        }
        open_session_menu(cx, &o);
        click(cx, o.window, "session-menu-clear");
        assert!(!present(cx, o.window, "dialog"));
        // Typed while the turn runs: the text stays, nothing is cleared.
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.input("/clear", cx));
        with(cx, o.window, |w, cx| w.press("enter", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "dialog"));
        let agents_entity = agents(cx, &o);
        let composer = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .composer
                .clone()
        });
        assert_eq!(composer_text(cx, &composer), "/clear");
        with(cx, o.window, |w, cx| {
            composer.update(cx, |c, cx| c.set_value("", w, cx))
        });
        let agents = agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, _| a.cancel(&id)));
        wait_idle(cx, &o, &id);
        let before = user_texts(cx, &o, &id);
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.input("/clear", cx));
        with(cx, o.window, |w, cx| w.press("enter", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog"));
        assert_eq!(user_texts(cx, &o, &id), before);
    }

    #[gpui_kit::test]
    fn a_compaction_shows_its_divider_and_counts(cx: &mut TestAppContext) {
        let o = open_with(cx, command_script(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "/compact");
        turn_done(cx, &o, &id);
        let ix = index_of(cx, &o, &id, |e| matches!(e, Entry::Compaction { .. }));
        let line = label_text(cx, &o, &format!("compaction-{ix}"));
        assert!(line.contains("Context compacted"), "{line}");
        assert!(line.contains("180k") && line.contains("21k"), "{line}");
    }

    #[gpui_kit::test]
    fn the_context_notice_appears_from_85_percent_only(cx: &mut TestAppContext) {
        let o = open_with(cx, command_script(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "context-notice"));
        let agents = agents(cx, &o);
        let target = id.clone();
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.session_mut(&target).unwrap().info.usage.context = Some((180_000, 200_000));
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert_eq!(label_text(cx, &o, "context-notice"), "Context 90% full");
    }

    #[gpui_kit::test]
    fn archive_then_unarchive_from_the_history(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        open_session_menu(cx, &o);
        click(cx, o.window, "session-menu-archive");
        let agents = agents(cx, &o);
        assert!(cx.update(|cx| agents.read(cx).session(&id).unwrap().info.closed));
        click(cx, o.window, "session-history");
        assert_eq!(label_text(cx, &o, "history-archived-0"), "Archived");
        click(cx, o.window, "history-unarchive-0");
        assert!(!cx.update(|cx| agents.read(cx).session(&id).unwrap().info.closed));
    }

    #[gpui_kit::test]
    fn a_saved_session_restores_without_contacting_an_agent(cx: &mut TestAppContext) {
        let script = command_script();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "/compact");
        turn_done(cx, &o, &id);
        let calls = log.calls().len();
        forget_sessions(cx, &o);
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.restore_sessions(w, cx))
        });
        cx.run_until_parked();
        let kinds = entries(cx, &o, &id);
        assert!(kinds.iter().any(|e| matches!(e, Entry::Compaction { .. })));
        assert!(kinds.iter().any(|e| matches!(e, Entry::TurnEnd { .. })));
        assert!(
            kinds
                .iter()
                .any(|e| matches!(e, Entry::User { at, .. } if *at > 0))
        );
        let ix = index_of(cx, &o, &id, |e| matches!(e, Entry::Compaction { .. }));
        assert!(present(cx, o.window, &format!("compaction-{ix}")));
        assert_eq!(log.calls().len(), calls, "no agent was contacted");
    }

    fn reopened(cx: &mut TestAppContext, usage: Option<(u64, u64)>) -> (Opened, SessionId) {
        let steps = std::iter::once(Step::say("a1", &["ok"]))
            .chain(usage.map(|(used, size)| Step::Usage {
                used,
                size,
                cost_cents: Some(84),
            }))
            .collect();
        let o = open_with(cx, Script::new().on_prompt("go", steps), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "go");
        turn_done(cx, &o, &id);
        forget_sessions(cx, &o);
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.restore_sessions(w, cx))
        });
        cx.run_until_parked();
        (o, id)
    }

    #[gpui_kit::test]
    fn reopen_notice_shows_for_a_restored_session_and_hides_after_send(cx: &mut TestAppContext) {
        let (o, id) = reopened(cx, Some((84_000, 200_000)));
        assert!(present(cx, o.window, "reopen-notice"));
        let text = label_text(cx, &o, "reopen-notice");
        assert!(
            text.contains("about 84k tokens") && text.contains("42%"),
            "{text}"
        );
        // The fake agent keeps no cache window, so no clock says it is warm.
        assert!(text.ends_with("likely without the cache."), "{text}");
        send(cx, &o, &id, "go");
        wait_until(cx, "the notice to go", |cx| {
            !present(cx, o.window, "reopen-notice")
        });
    }

    #[gpui_kit::test]
    fn no_reopen_notice_without_context(cx: &mut TestAppContext) {
        let (o, _) = reopened(cx, None);
        assert!(!present(cx, o.window, "reopen-notice"));
    }

    #[gpui_kit::test]
    fn a_folder_group_folds_to_its_selected_session_and_stays_folded(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        let row = |id: &SessionId| format!("session-{}", id.0);
        click(cx, o.window, "session-group-0");
        assert!(
            present(cx, o.window, &row(&second)),
            "the selected one stays"
        );
        assert!(!present(cx, o.window, &row(&first)));
        let shell = o.shell.clone();
        let saved = cx.update(|cx| {
            let s = shell.read(cx);
            let key = s.workspace.key().expect("a folder workspace");
            s.state
                .load_layout(&key)
                .unwrap()
                .unwrap()
                .collapsed_sessions
        });
        assert_eq!(saved.len(), 1, "the fold is saved with the layout");
        click(cx, o.window, "session-group-0");
        assert!(present(cx, o.window, &row(&first)));
        assert!(present(cx, o.window, &row(&second)));
    }

    #[gpui_kit::test]
    fn collapse_all_folds_every_group_to_its_selected_session_and_expand_all_opens_them(
        cx: &mut TestAppContext,
    ) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        let row = |id: &SessionId| format!("session-{}", id.0);
        assert!(!present(cx, o.window, "sessions-expand"));
        click(cx, o.window, "sessions-collapse");
        // Each group folds as with its own header: the selected one stays.
        assert!(present(cx, o.window, &row(&second)));
        assert!(!present(cx, o.window, &row(&first)));
        assert!(!present(cx, o.window, "sessions-collapse"));
        let shell = o.shell.clone();
        let saved = cx.update(|cx| {
            let s = shell.read(cx);
            let key = s.workspace.key().expect("a folder workspace");
            s.state
                .load_layout(&key)
                .unwrap()
                .unwrap()
                .collapsed_sessions
        });
        assert!(!saved.is_empty(), "the folds are saved with the layout");
        click(cx, o.window, "sessions-expand");
        assert!(present(cx, o.window, &row(&first)));
        assert!(present(cx, o.window, &row(&second)));
    }

    /// `027` US8: Mark as done moves a session to the folded Done group,
    /// the flag survives a restart, and a new message brings it back.
    #[gpui_kit::test]
    fn mark_as_done_moves_a_session_to_the_done_group_until_it_is_used(cx: &mut TestAppContext) {
        let script = streaming().on_prompt("more", vec![Step::say("m2", &["More."])]);
        let o = open_with(cx, script, "", |_| {});
        let first = start(cx, &o, "hello");
        wait_idle(cx, &o, &first);
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        let row = |id: &SessionId| format!("session-{}", id.0);
        let done_row = |id: &SessionId| format!("session-done-{}", id.0);
        assert!(!present(cx, o.window, "session-group-done"));

        click(cx, o.window, &row(&first));
        click(cx, o.window, "session-mark-done");
        let agents_entity = agents(cx, &o);
        let info = |cx: &mut TestAppContext, id: &SessionId| {
            cx.update(|cx| agents_entity.read(cx).session(id).unwrap().info.clone())
        };
        assert!(info(cx, &first).done);
        assert_eq!(info(cx, &first).state, SessionState::Done, "ended");
        assert!(!present(cx, o.window, &row(&first)), "left its folder");
        assert!(present(cx, o.window, &row(&second)));
        assert!(present(cx, o.window, "session-group-done"));
        assert!(!present(cx, o.window, &done_row(&first)), "folded at first");
        assert!(!present(cx, o.window, "session-mark-done"));

        click(cx, o.window, "session-group-done");
        click(cx, o.window, &row(&second));
        click(cx, o.window, &done_row(&first));
        assert_eq!(selected(cx, &o), first);

        // A restart keeps the flag.
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.flush_sessions(cx)));
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.shutdown_all();
                a.sessions.clear();
                a.selected = None;
            })
        });
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.restore_sessions(w, cx))
        });
        cx.run_until_parked();
        assert!(info(cx, &first).done);
        assert!(present(cx, o.window, &done_row(&first)));

        click(cx, o.window, &done_row(&first));
        send(cx, &o, &first, "more");
        wait_idle(cx, &o, &first);
        assert!(!info(cx, &first).done, "used again");
        assert!(present(cx, o.window, &row(&first)));
        assert!(!present(cx, o.window, "session-group-done"));
    }

    /// `027` US8.3: a session in the middle of a turn asks first.
    #[gpui_kit::test]
    fn marking_a_running_session_done_asks_first(cx: &mut TestAppContext) {
        let script =
            Script::new().on_prompt("wait", vec![Step::say("w", &["Waiting"]), Step::WaitCancel]);
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "wait");
        wait_until(cx, "the turn", |cx| state(cx, &o, &id).is_live_turn());
        click(cx, o.window, "session-mark-done");
        assert!(present(cx, o.window, "dialog-confirm"));
        let agents_entity = agents(cx, &o);
        let done = |cx: &mut TestAppContext| {
            cx.update(|cx| agents_entity.read(cx).session(&id).unwrap().info.done)
        };
        assert!(!done(cx), "nothing happens before the answer");
        click(cx, o.window, "dialog-confirm");
        assert!(done(cx));
        assert_eq!(state(cx, &o, &id), SessionState::Done);
    }

    #[gpui_kit::test]
    fn up_recalls_sent_messages_into_an_empty_composer(cx: &mut TestAppContext) {
        let o = open_with(cx, streaming(), "", |_| {});
        let id = start(cx, &o, "hello");
        wait_idle(cx, &o, &id);
        focus_composer(cx, &o, &id);
        type_in(cx, &o, "second");
        press_key(cx, &o, "enter");
        wait_idle(cx, &o, &id);
        let composer = composer_of(cx, &o, &id);
        let text = |cx: &mut TestAppContext| composer_text(cx, &composer);
        press_key(cx, &o, "up");
        assert_eq!(text(cx), "second");
        press_key(cx, &o, "up");
        assert_eq!(text(cx), "hello");
        press_key(cx, &o, "up");
        assert_eq!(text(cx), "hello", "the oldest stays");
        press_key(cx, &o, "down");
        assert_eq!(text(cx), "second");
        press_key(cx, &o, "down");
        assert_eq!(text(cx), "", "past the latest the composer is empty again");
        // Edited text is the user's: the arrows leave it alone.
        press_key(cx, &o, "up");
        type_in(cx, &o, "!");
        press_key(cx, &o, "up");
        assert_eq!(text(cx), "second!");
        // A message of several lines: Up walks its lines before going back.
        let caret =
            |cx: &mut TestAppContext| cx.update(|cx| composer.read(cx).cursor_position().line);
        with(cx, o.window, |w, cx| w.press("secondary-a", cx));
        press_key(cx, &o, "backspace");
        type_in(cx, &o, "a");
        press_key(cx, &o, "shift-enter");
        type_in(cx, &o, "b");
        press_key(cx, &o, "enter");
        wait_idle(cx, &o, &id);
        press_key(cx, &o, "up");
        assert_eq!(text(cx), "a\nb");
        assert_eq!(caret(cx), 1, "the caret ends the text");
        press_key(cx, &o, "up");
        assert_eq!((text(cx).as_str(), caret(cx)), ("a\nb", 0));
        press_key(cx, &o, "up");
        assert_eq!(text(cx), "second", "from the first line Up goes back");
    }

    fn composer_of(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Entity<TextareaState> {
        let agents = agents(cx, o);
        cx.update(|cx| agents.read(cx).session(id).unwrap().composer.clone())
    }

    fn type_in(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let text = text.to_owned();
        with(cx, o.window, |w, cx| w.input(&text, cx));
        cx.run_until_parked();
    }

    fn press_key(cx: &mut TestAppContext, o: &Opened, key: &str) {
        let key = key.to_owned();
        with(cx, o.window, |w, cx| w.press(&key, cx));
        cx.run_until_parked();
    }

    fn composer_text(cx: &mut TestAppContext, composer: &Entity<TextareaState>) -> String {
        cx.update(|cx| composer.read(cx).value().to_string())
    }

    fn mention_script() -> Script {
        slow()
            .on_prompt(
                "hi",
                vec![Step::Commands(vec![
                    ("review".into(), "Review the changes".into(), None),
                    ("init".into(), "Write CLAUDE.md".into(), None),
                ])],
            )
            .caps(false, true, false, false, false)
    }

    #[gpui_kit::test]
    fn the_at_menu_lists_only_the_kinds_on_offer(cx: &mut TestAppContext) {
        let o = open_with(cx, mention_script(), "", |dir| {
            std::fs::write(dir.join("orders.rs"), "fn main() {}\n").unwrap();
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        focus_composer(cx, &o, &id);
        type_in(cx, &o, "@");
        assert!(present(cx, o.window, "mention-menu"));
        wait_until(cx, "the files", |cx| {
            present(cx, o.window, "mention-heading-files")
        });
        // No other session, no repository and no terminal: nothing else.
        for heading in ["sessions", "changes", "terminal", "symbols", "problems"] {
            assert!(
                !present(cx, o.window, &format!("mention-heading-{heading}")),
                "{heading}"
            );
        }
    }

    #[gpui_kit::test]
    fn a_picked_file_is_one_token_and_is_sent_as_embedded_context(cx: &mut TestAppContext) {
        let script = mention_script();
        let log = script.clone();
        let o = open_with(cx, script, "", |dir| {
            std::fs::write(dir.join("orders.rs"), "fn main() {}\n").unwrap();
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let composer = composer_of(cx, &o, &id);
        focus_composer(cx, &o, &id);
        type_in(cx, &o, "@orders");
        wait_until(cx, "the file row", |cx| present(cx, o.window, "mention-0"));
        press_key(cx, &o, "enter");
        assert_eq!(composer_text(cx, &composer), "@orders.rs ");
        assert!(!present(cx, o.window, "mention-menu"));
        type_in(cx, &o, "explain");
        press_key(cx, &o, "enter");
        turn_done(cx, &o, &id);
        let mentions = entries(cx, &o, &id)
            .into_iter()
            .find_map(|e| match e {
                Entry::User { message, .. } => Some(message.mentions),
                _ => None,
            })
            .unwrap();
        assert_eq!(mentions.len(), 1);
        assert!(
            log.calls()
                .iter()
                .any(|c| c.contains("embedded") && c.contains("orders.rs")),
            "{:?}",
            log.calls()
        );
    }

    #[gpui_kit::test]
    fn a_token_deletes_as_one_character(cx: &mut TestAppContext) {
        let o = open_with(cx, mention_script(), "", |dir| {
            std::fs::write(dir.join("orders.rs"), "x").unwrap();
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let composer = composer_of(cx, &o, &id);
        focus_composer(cx, &o, &id);
        type_in(cx, &o, "@orders");
        wait_until(cx, "the file row", |cx| present(cx, o.window, "mention-0"));
        press_key(cx, &o, "enter");
        assert_eq!(composer_text(cx, &composer), "@orders.rs ");
        // The space, then the token as a whole.
        press_key(cx, &o, "backspace");
        press_key(cx, &o, "backspace");
        assert_eq!(composer_text(cx, &composer), "");
    }

    #[gpui_kit::test]
    fn a_skill_picked_with_tab_is_a_token_sent_as_its_name(cx: &mut TestAppContext) {
        let script = mention_script();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "hi");
        turn_done(cx, &o, &id);
        wait_until(cx, "the commands", |cx| {
            present(cx, o.window, "composer-commands")
        });
        let composer = composer_of(cx, &o, &id);
        focus_composer(cx, &o, &id);
        type_in(cx, &o, "please /rev");
        assert!(present(cx, o.window, "commands-menu"));
        press_key(cx, &o, "tab");
        assert_eq!(composer_text(cx, &composer), "please /review ");
        let tokens = cx.update(|cx| composer.read(cx).tokens().len());
        assert_eq!(tokens, 1);
        press_key(cx, &o, "enter");
        wait_until(cx, "the prompt", |_| {
            log.calls()
                .iter()
                .any(|c| c == "session/prompt:please /review")
        });
    }

    #[gpui_kit::test]
    fn sending_follows_the_end_again_after_scrolling_up(cx: &mut TestAppContext) {
        let o = open_with(cx, slow(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let agents_entity = agents(cx, &o);
        let following = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                agents_entity
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .list
                    .is_following_tail()
            })
        };
        // As if the user scrolled up.
        cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .list
                .set_follow_mode(FollowMode::Normal)
        });
        assert!(!following(cx));
        send(cx, &o, &id, "first");
        assert!(following(cx));
    }

    /// A reply of `n` paragraphs, then a pause, then `m` more paragraphs
    /// (040 US2): the pause is where a test scrolls.
    fn long_reply(n: usize, m: usize) -> Script {
        let part = |from: usize, to: usize| Step::Say {
            id: Some("a1".into()),
            chunks: (from..to).map(|i| format!("paragraph {i}\n\n")).collect(),
        };
        Script::new().on_prompt(
            "stream",
            vec![
                part(0, n),
                Step::Sleep(500),
                part(n, n + m),
                Step::Sleep(50),
            ],
        )
    }

    fn list_of(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> ListState {
        let agents = agents(cx, o);
        cx.update(|cx| agents.read(cx).session(id).unwrap().list.clone())
    }

    fn reply_has(cx: &mut TestAppContext, o: &Opened, id: &SessionId, tail: &str) -> bool {
        entries(cx, o, id).iter().any(|e| match e {
            Entry::Agent { text, .. } => text.contains(tail),
            _ => false,
        })
    }

    /// 040 US2.1: at the end, the list keeps following while text arrives.
    #[gpui_kit::test]
    fn streaming_at_the_end_follows(cx: &mut TestAppContext) {
        let o = open_with(cx, long_reply(120, 40), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let list = list_of(cx, &o, &id);
        send(cx, &o, &id, "stream");
        wait_until(cx, "the first part", |cx| {
            reply_has(cx, &o, &id, "paragraph 119")
        });
        assert!(list.is_following_tail());
        wait_until(cx, "the second part", |cx| {
            reply_has(cx, &o, &id, "paragraph 159")
        });
        cx.run_until_parked();
        assert!(list.is_following_tail());
        assert_ne!(list.is_scrolled_to_end(), Some(false));
    }

    /// 040 US2.2: scrolled up inside the reply, the line being read does not
    /// move while more text arrives below.
    #[gpui_kit::test]
    fn scrolled_up_stays_put_while_streaming(cx: &mut TestAppContext) {
        let o = open_with(cx, long_reply(120, 40), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let list = list_of(cx, &o, &id);
        send(cx, &o, &id, "stream");
        wait_until(cx, "the first part", |cx| {
            reply_has(cx, &o, &id, "paragraph 119")
        });
        cx.run_until_parked();
        list.scroll_by(-gpui_kit::px(600.));
        cx.run_until_parked();
        let at = list.logical_scroll_top();
        assert!(!list.is_following_tail());
        wait_until(cx, "the second part", |cx| {
            reply_has(cx, &o, &id, "paragraph 159")
        });
        cx.run_until_parked();
        let now = list.logical_scroll_top();
        assert_eq!(
            (at.item_ix, at.offset_in_item),
            (now.item_ix, now.offset_in_item),
            "the reading position moved"
        );
    }

    /// `016` US3.4: another font size keeps the line being read.
    #[gpui_kit::test]
    fn scrolled_up_stays_put_when_the_font_size_changes(cx: &mut TestAppContext) {
        let o = open_with(cx, long_reply(60, 1), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let list = list_of(cx, &o, &id);
        for _ in 0..2 {
            send(cx, &o, &id, "stream");
            turn_done(cx, &o, &id);
        }
        list.scroll_by(-gpui_kit::px(900.));
        cx.run_until_parked();
        let share = |list: &ListState| {
            let top = list.logical_scroll_top();
            let row = list.bounds_for_item(top.item_ix).unwrap();
            (top.item_ix, top.offset_in_item / row.size.height)
        };
        let before = share(&list);
        for change in [
            serde_json::json!({ "code_font_size": 18, "interface_font_size": 18 }),
            serde_json::json!({ "density": "compact" }),
        ] {
            crate::appearance_view::tests::look(cx, &o, change);
            let after = share(&list);
            assert_eq!(before.0, after.0, "the message being read");
            assert!((before.1 - after.1).abs() < 0.01, "{before:?} {after:?}");
        }
    }

    /// 040 US2.3: a block above grows; the line being read stays, and
    /// scrolling back to the end follows again.
    #[gpui_kit::test]
    fn growing_tool_call_above_keeps_the_anchor(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt(
            "stream",
            vec![
                Step::tool("t1", ToolKind::Read, "Read a.rs", ToolStatus::Running),
                Step::Say {
                    id: Some("a1".into()),
                    chunks: (0..120).map(|i| format!("paragraph {i}\n\n")).collect(),
                },
                Step::Sleep(500),
                Step::update(
                    "t1",
                    Some(ToolStatus::Completed),
                    Some(&["l1", "l2", "l3", "l4", "l5", "l6", "l7", "l8"]),
                ),
                Step::Sleep(50),
            ],
        );
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let list = list_of(cx, &o, &id);
        send(cx, &o, &id, "stream");
        wait_until(cx, "the reply", |cx| {
            reply_has(cx, &o, &id, "paragraph 119")
        });
        cx.run_until_parked();
        list.scroll_by(-gpui_kit::px(600.));
        cx.run_until_parked();
        let at = list.logical_scroll_top();
        wait_until(cx, "the tool call to finish", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Tool(c) if c.status == ToolStatus::Completed))
        });
        cx.run_until_parked();
        let now = list.logical_scroll_top();
        assert_eq!(
            (at.item_ix, at.offset_in_item),
            (now.item_ix, now.offset_in_item),
            "the reading position moved"
        );
        // Back at the end, the list follows again.
        list.scroll_to_end();
        wait_until(cx, "following again", |_| list.is_following_tail());
    }

    /// 040 US3: a turn another client started (Remote Control) shows live in
    /// the chat, and the session runs until it ends.
    #[gpui_kit::test]
    fn a_remote_turn_shows_live(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt("go", vec![Step::say("a1", &["ok"])])
            .after_prompt(vec![
                Step::Sleep(100),
                Step::user_say("r1", &["Fix ", "the tests"]),
                Step::say("a2", &["on it"]),
                Step::Sleep(600),
                Step::Usage {
                    used: 1000,
                    size: 200_000,
                    cost_cents: None,
                },
            ]);
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "go");
        turn_done(cx, &o, &id);
        wait_until(cx, "the remote message", |cx| {
            entries(cx, &o, &id).iter().any(|e| {
                matches!(e, Entry::User { message, remote: true, .. } if message.text == "Fix the tests")
            })
        });
        wait_until(cx, "the remote reply", |cx| reply_has(cx, &o, &id, "on it"));
        let state = |cx: &mut TestAppContext| {
            let agents = agents(cx, &o);
            cx.update(|cx| agents.read(cx).session(&id).unwrap().info.state.clone())
        };
        assert_eq!(state(cx), SessionState::Running);
        wait_until(cx, "the remote turn to end", |cx| {
            state(cx) == SessionState::Idle
        });
        let ends = entries(cx, &o, &id)
            .iter()
            .filter(|e| matches!(e, Entry::TurnEnd { .. }))
            .count();
        assert_eq!(ends, 2);
    }

    /// 040 US3.5: the composer's tag shows while Remote Control is on and
    /// opens the session's page.
    #[gpui_kit::test]
    fn the_composer_tags_remote_control(cx: &mut TestAppContext) {
        let url = "https://claude.ai/code/session_1";
        let script = Script::new()
            .on_prompt(
                "/remote-control",
                vec![Step::say(
                    "a1",
                    &[&format!(
                        "Remote Control is active. Continue this session from claude.ai/code or the Claude mobile app:\n\n{url}\n\nRun /remote-control off to disconnect."
                    )],
                )],
            )
            .on_prompt(
                "/remote-control off",
                vec![Step::say(
                    "a2",
                    &["Remote Control is off. Run /remote-control to reconnect."],
                )],
            );
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "composer-remote-control"));
        send(cx, &o, &id, "/remote-control");
        turn_done(cx, &o, &id);
        assert_eq!(
            label(cx, o.window, "composer-remote-control"),
            "Remote Control"
        );
        click(cx, o.window, "composer-remote-control");
        assert_eq!(cx.opened_url().as_deref(), Some(url));
        send(cx, &o, &id, "/remote-control off");
        wait_until(cx, "the tag to go", |cx| {
            !present(cx, o.window, "composer-remote-control")
        });
    }

    fn questioning() -> Script {
        Script::new().on_prompt(
            "go",
            vec![
                Step::ask(
                    "t1",
                    &[
                        ("Scope", &["Narrow (Recommended)", "Wide"]),
                        ("Tests", &["Unit", "API"]),
                    ],
                ),
                Step::say("a1", &["thanks"]),
            ],
        )
    }

    fn question_at(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> usize {
        wait_until(cx, "the question", |cx| {
            entries(cx, o, id)
                .iter()
                .any(|e| matches!(e, Entry::Question(_)))
        });
        index_of(cx, o, id, |e| matches!(e, Entry::Question(_)))
    }

    #[gpui_kit::test]
    fn a_question_is_answered_by_clicks_and_keys(cx: &mut TestAppContext) {
        let script = questioning();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        let at = question_at(cx, &o, &id);
        assert!(present(cx, o.window, &format!("question-{at}")));
        // Nothing is sent before Submit.
        assert!(!log.calls().iter().any(|c| c.starts_with("question:")));
        let agents_entity = agents(cx, &o);
        assert_eq!(cx.update(|cx| agents_entity.read(cx).waiting().len()), 1);
        assert!(present(cx, o.window, &format!("session-answer-{}", id.0)));
        assert!(!present(cx, o.window, &format!("session-approve-{}", id.0)));
        // The first question by a click; then the keys, as the card has focus.
        click(cx, o.window, &format!("question-option-{at}-1"));
        click(cx, o.window, &format!("question-next-{at}"));
        press_key(cx, &o, "1");
        press_key(cx, &o, "enter");
        wait_idle(cx, &o, &id);
        let calls = log.calls();
        let reply = calls.iter().find(|c| c.starts_with("question:")).unwrap();
        assert!(reply.contains("Wide") && reply.contains("Unit"), "{reply}");
        assert!(present(cx, o.window, &format!("question-folded-{at}")));
        assert_eq!(cx.update(|cx| agents_entity.read(cx).waiting().len()), 0);
    }

    #[gpui_kit::test]
    fn skip_and_back_move_between_questions_and_other_is_a_note(cx: &mut TestAppContext) {
        let script = questioning();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        let at = question_at(cx, &o, &id);
        let agents_entity = agents(cx, &o);
        let current = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                agents_entity
                    .read(cx)
                    .pending_question_of(&id)
                    .map(|(_, ui)| ui.draft.current)
            })
        };
        // Skip leaves the first unanswered; Back returns to it.
        click(cx, o.window, &format!("question-skip-{at}"));
        assert_eq!(current(cx), Some(1));
        click(cx, o.window, &format!("question-back-{at}"));
        assert_eq!(current(cx), Some(0));
        // A pick plus Other text goes as a note on the pick.
        click(cx, o.window, &format!("question-option-{at}-0"));
        let other = cx.update(|cx| {
            agents_entity
                .read(cx)
                .pending_question_of(&id)
                .map(|(_, ui)| ui.other.clone())
                .unwrap()
        });
        with(cx, o.window, |w, cx| {
            other.update(cx, |t, cx| t.set_value("only on CI", w, cx))
        });
        click(cx, o.window, &format!("question-next-{at}"));
        click(cx, o.window, &format!("question-option-{at}-1"));
        click(cx, o.window, &format!("question-next-{at}"));
        wait_idle(cx, &o, &id);
        let calls = log.calls();
        let reply = calls.iter().find(|c| c.starts_with("question:")).unwrap();
        // Question 0 carries its pick; the adapter's schema has no Other key
        // here, so the note is kept in the answer, not sent as a key.
        assert!(reply.contains("Narrow") && reply.contains("API"), "{reply}");
        let Some(Entry::Question(q)) = entries(cx, &o, &id).get(at).cloned() else {
            panic!("question")
        };
        assert_eq!(q.folded_lines()[0].note.as_deref(), Some("only on CI"));
    }

    #[gpui_kit::test]
    fn the_chip_opens_the_session_with_the_card_focused(cx: &mut TestAppContext) {
        let o = open_with(cx, questioning(), "", |_| {});
        let id = start(cx, &o, "go");
        let at = question_at(cx, &o, &id);
        let agents_entity = agents(cx, &o);
        click(cx, o.window, &format!("session-{}", id.0));
        let focused = with(cx, o.window, |w, cx| {
            agents_entity
                .read(cx)
                .pending_question_of(&id)
                .is_some_and(|(_, ui)| ui.focus.is_focused(w))
        });
        assert!(focused);
        let _ = at;
    }

    fn serving(step: Step) -> Script {
        Script::new().on_prompt("go", vec![step, Step::say("a1", &["thanks"])])
    }

    #[gpui_kit::test]
    fn form_send_is_blocked_until_valid(cx: &mut TestAppContext) {
        let script = serving(Step::form(
            serde_json::json!({ "name": { "type": "string", "title": "Name" } }),
            &["name"],
        ));
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        let at = question_at(cx, &o, &id);
        assert!(present(cx, o.window, &format!("form-field-{at}-name")));
        assert!(present(cx, o.window, &format!("form-error-{at}-name")));
        // Send does nothing while a required field is empty.
        click(cx, o.window, &format!("question-send-{at}"));
        assert!(!log.calls().iter().any(|c| c.starts_with("question:")));
        let agents_entity = agents(cx, &o);
        let input = cx.update(|cx| {
            agents_entity
                .read(cx)
                .pending_question_of(&id)
                .map(|(_, ui)| ui.fields[0].1.clone())
                .unwrap()
        });
        with(cx, o.window, |w, cx| {
            input.update(cx, |t, cx| t.set_value("Ada", w, cx))
        });
        cx.run_until_parked();
        assert!(!present(cx, o.window, &format!("form-error-{at}-name")));
        click(cx, o.window, &format!("question-send-{at}"));
        wait_idle(cx, &o, &id);
        let calls = log.calls();
        let reply = calls.iter().find(|c| c.starts_with("question:")).unwrap();
        assert!(reply.contains("accept") && reply.contains("Ada"), "{reply}");
    }

    #[gpui_kit::test]
    fn form_decline_and_an_unsupported_form_decline(cx: &mut TestAppContext) {
        for step in [
            Step::form(
                serde_json::json!({ "name": { "type": "string", "title": "Name" } }),
                &[],
            ),
            Step::form(serde_json::json!({ "nested": { "type": "object" } }), &[]),
        ] {
            let script = serving(step);
            let log = script.clone();
            let o = open_with(cx, script, "", |_| {});
            let id = start(cx, &o, "go");
            let at = question_at(cx, &o, &id);
            click(cx, o.window, &format!("question-decline-{at}"));
            wait_idle(cx, &o, &id);
            let calls = log.calls();
            let reply = calls.iter().find(|c| c.starts_with("question:")).unwrap();
            assert!(reply.contains("decline"), "{reply}");
        }
    }

    #[gpui_kit::test]
    fn a_link_opens_only_on_click(cx: &mut TestAppContext) {
        let script = serving(Step::link("https://example.com/auth", "e1"));
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        let at = question_at(cx, &o, &id);
        assert!(present(cx, o.window, &format!("question-url-{at}")));
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!log.calls().iter().any(|c| c.starts_with("question:")));
        click(cx, o.window, &format!("question-open-{at}"));
        wait_idle(cx, &o, &id);
        assert!(
            log.calls()
                .iter()
                .any(|c| c.starts_with("question:") && c.contains("accept"))
        );
    }

    const CONTEXT_ANSWER: &str = include_str!("../../coris_agent/tests/fixtures/context.md");

    fn contextual() -> Script {
        Script::new()
            .on_prompt(
                "go",
                vec![
                    Step::Commands(vec![("context".into(), String::new(), None)]),
                    Step::tool("t1", ToolKind::Read, "Read a.txt", ToolStatus::Completed),
                    Step::say("a1", &["ok"]),
                ],
            )
            .local_command("context", CONTEXT_ANSWER)
    }

    fn context_asked(log: &Script) -> usize {
        log.calls()
            .iter()
            .filter(|c| *c == "session/prompt:/context")
            .count()
    }

    #[gpui_kit::test]
    fn the_ring_opens_the_popover_and_reads_the_context_without_a_usage_report(
        cx: &mut TestAppContext,
    ) {
        let script = contextual();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_idle(cx, &o, &id);
        let before = entries(cx, &o, &id).len();
        assert_eq!(
            label_text(cx, &o, "context-ring"),
            "Context",
            "no total yet"
        );
        click(cx, o.window, "context-ring");
        wait_until(cx, "the report", |cx| {
            present(cx, o.window, "context-total")
        });
        assert_eq!(label_text(cx, &o, "context-total"), "6% used");
        assert_eq!(label_text(cx, &o, "context-of"), "26.4K / 400K");
        assert_eq!(context_asked(&log), 1);
        assert_eq!(
            entries(cx, &o, &id).len(),
            before,
            "the transcript is unchanged"
        );
        assert_eq!(
            label_text(cx, &o, "context-ring"),
            "Context: 6% used, 26.4K of 400K tokens",
            "the ring takes the report's total"
        );
        assert!(present(cx, o.window, "context-autocompact"));
        assert!(present(cx, o.window, "context-deferred-0"));
        assert!(!present(cx, o.window, "context-items-mcp"));
        click(cx, o.window, "context-group-mcp");
        assert!(present(cx, o.window, "context-items-mcp"));
        click(cx, o.window, "context-refresh");
        wait_until(cx, "the second read", |_| context_asked(&log) == 2);
        click(cx, o.window, "context-close");
        assert!(!present(cx, o.window, "context-popover"));
        click(cx, o.window, "context-ring");
        assert!(present(cx, o.window, "context-popover"));
        click(cx, o.window, "context-ring");
        assert!(!present(cx, o.window, "context-popover"));
    }

    /// `027` US10: the clock before the ring counts from the end of the
    /// last turn, also across a restart, and asks the agent nothing.
    #[gpui_kit::test]
    fn the_cache_clock_counts_from_the_last_turn_and_survives_a_restart(cx: &mut TestAppContext) {
        // The fake under Claude Code's id: the built-in with a cache window,
        // its commands replaced by the user's settings.
        const CLAUDE: &str = r#"{ "agents": { "claude-code": { "name": "Claude Code",
            "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh" } } } }"#;
        const EXPIRED: &str =
            "Prompt cache: likely expired. The next message sends the whole context again.";
        let script = streaming().local_command("context", CONTEXT_ANSWER);
        let log = script.clone();
        let o = open_proj(cx, |proj| {
            let user = proj.parent().unwrap().join("user");
            std::fs::create_dir_all(&user).unwrap();
            std::fs::write(user.join("settings.json"), CLAUDE).unwrap();
        });
        fake_agent(cx, &o, script);
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-claude-code");
        pick(cx, &o, "draft-where", "draft-where-folder");
        type_task(cx, o.window, "");
        send_draft(cx, &o);
        wait_until(cx, "the draft to become a session", |cx| {
            !present(cx, o.window, "new-session-draft")
        });
        let id = selected(cx, &o);
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "cache-clock"), "no turn yet");

        send(cx, &o, &id, "hello");
        wait_idle(cx, &o, &id);
        // Minutes left round down: within the turn's own millisecond a
        // whole hour is left.
        let clock = label_text(cx, &o, "cache-clock");
        assert!(
            [59, 60]
                .map(|m| format!("Prompt cache: warm for about {m} min"))
                .contains(&clock),
            "{clock}"
        );
        let calls = log.calls().len();
        let agents_entity = agents(cx, &o);
        // The last turn ended `seconds` ago.
        let ago = |cx: &mut TestAppContext, seconds: u64| {
            cx.update(|cx| {
                agents_entity.update(cx, |a, cx| {
                    let info = &mut a.session_mut(&id).unwrap().info;
                    info.last_turn_ended_at = Some(now_millis() - seconds * 1000);
                    a.mark_dirty(&id);
                    cx.notify();
                })
            });
            cx.run_until_parked();
        };
        ago(cx, 56 * 60 + 30);
        assert_eq!(
            label_text(cx, &o, "cache-clock"),
            "Prompt cache: warm for about 3 min"
        );
        ago(cx, 59 * 60 + 30);
        assert_eq!(
            label_text(cx, &o, "cache-clock"),
            "Prompt cache: warm for less than a minute"
        );
        ago(cx, 61 * 60);
        assert_eq!(label_text(cx, &o, "cache-clock"), EXPIRED);
        // Hidden during a turn, whose requests renew the cache.
        let set_state = |cx: &mut TestAppContext, state: SessionState| {
            cx.update(|cx| {
                agents_entity.update(cx, |a, cx| {
                    a.session_mut(&id).unwrap().info.state = state;
                    cx.notify();
                })
            });
            cx.run_until_parked();
        };
        set_state(cx, SessionState::Running);
        assert!(!present(cx, o.window, "cache-clock"));
        set_state(cx, SessionState::Idle);
        assert_eq!(log.calls().len(), calls, "nothing is asked for the clock");

        // The Context popover says the same.
        click(cx, o.window, "context-ring");
        assert_eq!(label_text(cx, &o, "context-cache"), "Cache likely expired");
        click(cx, o.window, "context-close");

        // A restart between two readings: the clock goes on from the saved
        // end of the turn.
        ago(cx, 4 * 60 + 30);
        assert_eq!(
            label_text(cx, &o, "cache-clock"),
            "Prompt cache: warm for about 55 min"
        );
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.flush_sessions(cx)));
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.shutdown_all();
                a.sessions.clear();
                a.selected = None;
            })
        });
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.restore_sessions(w, cx))
        });
        cx.run_until_parked();
        assert_eq!(state(cx, &o, &id), SessionState::Idle);
        assert_eq!(
            label_text(cx, &o, "cache-clock"),
            "Prompt cache: warm for about 55 min"
        );
    }

    /// `027` FR-031: an agent with no known cache window has no clock; the
    /// end of its turn is recorded all the same.
    #[gpui_kit::test]
    fn an_agent_without_a_cache_window_has_no_clock(cx: &mut TestAppContext) {
        let o = open_with(cx, streaming(), "", |_| {});
        let id = start(cx, &o, "hello");
        wait_idle(cx, &o, &id);
        let agents_entity = agents(cx, &o);
        let ended = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .info
                .last_turn_ended_at
        });
        assert!(ended.is_some());
        assert!(present(cx, o.window, "context-ring"));
        assert!(!present(cx, o.window, "cache-clock"));
    }

    #[gpui_kit::test]
    fn refresh_during_a_turn_sends_nothing(cx: &mut TestAppContext) {
        let script = slow().local_command("context", CONTEXT_ANSWER);
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "hold");
        wait_until(cx, "running", |cx| {
            state(cx, &o, &id) == SessionState::Running
        });
        click(cx, o.window, "context-ring");
        assert!(present(cx, o.window, "context-busy"));
        assert_eq!(context_asked(&log), 0);
    }

    #[gpui_kit::test]
    fn an_agent_without_context_shows_not_reported(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        click(cx, o.window, "context-ring");
        wait_until(cx, "the answer", |cx| {
            present(cx, o.window, "context-not-reported")
        });
    }

    #[gpui_kit::test]
    fn escape_dismisses_the_questions(cx: &mut TestAppContext) {
        let script = questioning();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        let at = question_at(cx, &o, &id);
        click(cx, o.window, &format!("question-option-{at}-0"));
        press_key(cx, &o, "escape");
        wait_idle(cx, &o, &id);
        let calls = log.calls();
        let reply = calls.iter().find(|c| c.starts_with("question:")).unwrap();
        assert!(reply.contains("decline"), "{reply}");
    }

    #[gpui_kit::test]
    fn a_message_sent_instead_dismisses_the_questions(cx: &mut TestAppContext) {
        let script = questioning();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        question_at(cx, &o, &id);
        send(cx, &o, &id, "never mind");
        wait_until(cx, "the dismissal", |_| {
            log.calls()
                .iter()
                .any(|c| c.starts_with("question:") && c.contains("decline"))
        });
    }

    #[gpui_kit::test]
    fn a_cancelled_turn_withdraws_the_question(cx: &mut TestAppContext) {
        let o = open_with(cx, questioning(), "", |_| {});
        let id = start(cx, &o, "go");
        let at = question_at(cx, &o, &id);
        let agents_entity = agents(cx, &o);
        cx.update(|cx| agents_entity.read(cx).cancel(&id));
        wait_until(
            cx,
            "the withdrawal",
            |cx| matches!(&entries(cx, &o, &id)[at], Entry::Question(q) if q.state == coris_agent::QuestionState::Withdrawn),
        );
        assert!(present(cx, o.window, &format!("question-folded-{at}")));
    }

    #[gpui_kit::test]
    fn enter_on_a_command_that_is_the_whole_message_sends_it(cx: &mut TestAppContext) {
        let script = mention_script();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "hi");
        turn_done(cx, &o, &id);
        wait_until(cx, "the commands", |cx| {
            present(cx, o.window, "composer-commands")
        });
        let composer = composer_of(cx, &o, &id);
        focus_composer(cx, &o, &id);
        type_in(cx, &o, "/rev");
        assert!(present(cx, o.window, "commands-menu"));
        press_key(cx, &o, "enter");
        wait_until(cx, "the prompt", |_| {
            log.calls().iter().any(|c| c == "session/prompt:/review")
        });
        assert_eq!(composer_text(cx, &composer), "");
        assert_eq!(
            user_texts(cx, &o, &id).last().map(String::as_str),
            Some("/review")
        );
    }

    #[gpui_kit::test]
    fn a_slash_inside_a_path_opens_nothing(cx: &mut TestAppContext) {
        let o = open_with(cx, mention_script(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "hi");
        turn_done(cx, &o, &id);
        wait_until(cx, "the commands", |cx| {
            present(cx, o.window, "composer-commands")
        });
        focus_composer(cx, &o, &id);
        type_in(cx, &o, "see src/main.rs and me@example.com");
        assert!(!present(cx, o.window, "commands-menu"));
        assert!(!present(cx, o.window, "mention-menu"));
    }

    #[gpui_kit::test]
    fn a_mentioned_file_that_is_gone_blocks_send(cx: &mut TestAppContext) {
        let o = open_with(cx, mention_script(), "", |dir| {
            std::fs::write(dir.join("orders.rs"), "x").unwrap();
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        focus_composer(cx, &o, &id);
        type_in(cx, &o, "@orders");
        wait_until(cx, "the file row", |cx| present(cx, o.window, "mention-0"));
        press_key(cx, &o, "enter");
        let path = o.proj().join("orders.rs");
        std::fs::remove_file(&path).unwrap();
        assert!(std::fs::metadata(&path).is_err());
        type_in(cx, &o, "explain");
        press_key(cx, &o, "enter");
        cx.run_until_parked();
        assert!(user_texts(cx, &o, &id).is_empty());
        let agents = agents(cx, &o);
        let gone = cx.update(|cx| agents.read(cx).session(&id).unwrap().gone.len());
        assert_eq!(gone, 1);
    }

    #[gpui_kit::test]
    fn pasting_what_the_editor_has_selected_becomes_a_range_chip(cx: &mut TestAppContext) {
        let o = open_with(cx, mention_script(), "", |proj| {
            write(proj, "orders.rs", "one\ntwo\nthree\nfour\n")
        });
        let path = o.proj().join("orders.rs");
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let shell = o.shell.clone();
        let p = path.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_file(p, w, cx))
        });
        cx.run_until_parked();
        // "two\nthree" is lines 2 and 3.
        cx.update(|cx| {
            let editors = o.shell.read(cx).editors.clone();
            let state = {
                let editors = editors.read(cx);
                let doc = editors.find(&path).unwrap();
                editors
                    .docs()
                    .iter()
                    .find(|d| d.id == doc)
                    .unwrap()
                    .state
                    .clone()
            };
            state.update(cx, |s, cx| s.set_selected_range(4..13, cx));
        });
        let id2 = id.clone();
        let handled = with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.paste_as_range(&id2, "two\nthree", w, cx))
        });
        assert!(handled);
        let composer = composer_of(cx, &o, &id);
        assert_eq!(composer_text(cx, &composer), "@orders.rs:2\u{2013}3 ");
        // Text that is not the selection is not a chip.
        let shell = o.shell.clone();
        let other = with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.paste_as_range(&id, "something else", w, cx))
        });
        assert!(!other);
    }

    #[gpui_kit::test]
    fn an_agent_with_no_capabilities_gets_no_edit_steer_compact_or_extra_mentions(
        cx: &mut TestAppContext,
    ) {
        let script = slow().caps(false, false, false, false, false);
        let o = open_with(cx, script, "", |dir| {
            std::fs::write(dir.join("orders.rs"), "x").unwrap();
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "first");
        turn_done(cx, &o, &id);
        // No fork cursor: no Edit.
        let user = index_of(cx, &o, &id, |e| matches!(e, Entry::User { .. }));
        assert!(!present(cx, o.window, &format!("edit-message-{user}")));
        // No steering: Alt Enter queues, and the hint is not shown.
        let agents = agents(cx, &o);
        assert!(!cx.update(|cx| agents.read(cx).session(&id).unwrap().info.caps.steering));
        // No `compact` command: no Compact, no notice action.
        open_session_menu(cx, &o);
        assert!(!present(cx, o.window, "session-menu-compact"));
        click(cx, o.window, "session-more");
        // "@" offers files and a URL only.
        focus_composer(cx, &o, &id);
        type_in(cx, &o, "@");
        wait_until(cx, "the files", |cx| {
            present(cx, o.window, "mention-heading-files")
        });
        for heading in ["sessions", "changes", "terminal"] {
            assert!(!present(
                cx,
                o.window,
                &format!("mention-heading-{heading}")
            ));
        }
        // Images are blocked.
        attach_png(cx, &o, &id);
        assert!(label(cx, o.window, "attachment-reason").contains("not supported by Fake"));
    }
}
