//! The MCP servers popover of a session (`052`; `McpComposer.dc.html` @ `7c0beff`):
//! `/mcp` in the composer lists the servers the agent reports, with their
//! status, and acts on them through the agent's own `/mcp` command, run
//! hidden. Parsing and the status model are in `coris_agent::mcp::session`;
//! this keeps what a session last learned and renders it.

use std::collections::BTreeMap;

use coris_agent::SessionId;
use coris_agent::mcp::session::{
    Init, LiveServer, McpAction, live_servers, parse_server_list, parse_status_markdown,
};
use coris_agent::mcp::{AddKind, browser, entry_from};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, Subscription, Window};

use crate::agent_sessions::AgentSessions;
use crate::composer::ComposerMenu;
use crate::icons::{Codicon, codicon};

/// Which page of the popover is open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum McpPage {
    #[default]
    List,
    /// One server, by name.
    Server(String),
    /// Add server's form (US1b).
    Add,
}

/// What a session last learned of its MCP servers (data-model.md
/// `LiveServers`), and the popover's own state.
#[derive(Default)]
pub struct McpLive {
    /// The last `system/init`, and the errors of the last `/mcp` answer.
    pub init: Option<Init>,
    /// The agent sends no `system/init`: `init` is its `/mcp` answer (`073`).
    pub from_answer: bool,
    pub errors: BTreeMap<String, String>,
    pub servers: Vec<LiveServer>,
    /// Unix milliseconds of the last report.
    pub read_at: Option<u64>,
    pub reading: bool,
    /// The last read did not answer.
    pub failed: bool,
    pub page: McpPage,
    /// The "Filter servers…" field.
    pub filter: Option<(Entity<InputState>, Subscription)>,
    /// Actions that wait for the end of a turn (data-model.md "Queued
    /// actions"), and a read that does.
    pub queue: Vec<McpAction>,
    pub read_waits: bool,
    /// Failures the agent reported for servers Coris passed (US5).
    pub notices: Vec<coris_agent::mcp::session::McpNotice>,
    pub signing: Option<PendingSignIn>,
    /// "Signed in to docs · 3 tools ready" and the like, until dismissed.
    pub toast: Option<String>,
    /// A server just signed in: the next read says how many tools it has.
    pub announce: Option<String>,
    /// Reconnect was asked from the failure notice: when its read ends,
    /// the servers now connected leave the notice.
    pub notice_reconnect: bool,
    /// Servers a reconnect asked for is under way (US2.2).
    pub reconnecting: std::collections::BTreeSet<String>,
    /// Servers added from the popover since the session started (US1b).
    pub added: Vec<String>,
    pub add: Option<AddForm>,
}

/// Add server's form in the popover (US1b).
pub struct AddForm {
    /// Command, HTTP or Browser.
    pub kind: AddKind,
    pub name: Entity<InputState>,
    pub value: Entity<InputState>,
    /// An index into the session's places to save to.
    pub place: usize,
    pub places_open: bool,
    pub error: Option<String>,
}

/// A sign-in the popover started (data-model.md `PendingSignIn`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingSignIn {
    pub server: String,
    /// Unix milliseconds.
    pub started: u64,
    pub state: SignInState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInState {
    /// `/mcp reconnect` sent; the agent has not asked for the page yet.
    Asking,
    /// The page is open in the browser; the server will say when done.
    Waiting {
        request: coris_agent::RequestId,
        url: String,
    },
    /// An address that is not http or https: shown, never opened.
    Refused { url: String },
}

/// How long a sign-in is waited for, as the adapter does (R4).
const SIGN_IN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

impl McpLive {
    /// After a read: "Signed in to …" for a sign-in just done, and
    /// "Reconnected …" for the servers of the failure notice that now are.
    fn say_what_changed(&mut self) {
        let tools = |servers: &[LiveServer], name: &str| {
            servers
                .iter()
                .find(|l| l.name == name && l.status == LiveStatus::Connected)
                .map(|l| tools_count(l.tool_count))
        };
        self.say_signed_in();
        if std::mem::take(&mut self.notice_reconnect) {
            let mut said = Vec::new();
            for notice in &mut self.notices {
                notice
                    .servers
                    .retain(|name| match tools(&self.servers, name) {
                        Some(n) => {
                            said.push(format!("Reconnected {name} \u{b7} {n}"));
                            false
                        }
                        None => true,
                    });
            }
            self.notices.retain(|n| !n.servers.is_empty());
            if !said.is_empty() {
                self.toast = Some(said.join(" \u{b7} "));
            }
        }
    }

    /// Nothing read yet, a read of more than two seconds ago, or a server
    /// still connecting: worth reading again.
    fn stale(&self) -> bool {
        self.read_at
            .is_none_or(|at| crate::agent_sessions::now_ms().saturating_sub(at) > 2000)
            || self.connecting()
    }

    /// "Signed in to …" once the server of a sign-in just done is
    /// connected. A read that began before the sign-in ended still shows it
    /// waiting, and its answer can come before the `system/init` that says
    /// it connected: the toast waits for whichever tells it next.
    fn say_signed_in(&mut self) {
        let Some(server) = self.announce.take() else {
            return;
        };
        let Some(live) = self.servers.iter().find(|l| l.name == server) else {
            return;
        };
        match live.status {
            LiveStatus::Connected => {
                let n = tools_count(live.tool_count);
                self.toast = Some(format!("Signed in to {server} \u{b7} {n} ready"));
            }
            LiveStatus::NeedsSignIn | LiveStatus::Connecting => self.announce = Some(server),
            _ => {}
        }
    }

    fn connecting(&self) -> bool {
        self.servers
            .iter()
            .any(|s| s.status == LiveStatus::Connecting)
    }

    /// The request of the sign-in page the popover took over.
    pub fn signing_request(&self) -> Option<coris_agent::RequestId> {
        match self.signing.as_ref().map(|s| &s.state) {
            Some(SignInState::Waiting { request, .. }) => Some(*request),
            _ => None,
        }
    }

    fn rebuild(&mut self, passed: &[String], tools_off: &[(String, String)]) {
        if let Some(init) = &self.init {
            self.servers = live_servers(init, &self.errors, passed, tools_off);
        }
    }

    /// Whether a queued action names `server` (its row reads "After this
    /// turn").
    pub fn waits_for(&self, server: &str) -> bool {
        self.queue.iter().any(|a| match a {
            McpAction::Reconnect(Some(n))
            | McpAction::Enable(n)
            | McpAction::Disable(n)
            | McpAction::SignIn(n) => n == server,
            McpAction::Reconnect(None) | McpAction::Read => false,
        })
    }
}

fn tools_count(n: usize) -> String {
    format!("{n} tool{}", if n == 1 { "" } else { "s" })
}

/// Whether the session's agent offers `/mcp` (US6).
pub fn offers_mcp(info: &coris_agent::SessionInfo) -> bool {
    info.commands.iter().any(|c| c.name == "mcp")
}

impl AgentSessions {
    /// The names of the servers Coris passed to the session, and the tools
    /// turned off in Settings.
    fn mcp_passed(&self, id: &SessionId) -> (Vec<String>, Vec<(String, String)>) {
        let Some(session) = self.session(id) else {
            return (Vec::new(), Vec::new());
        };
        let names = session.info.mcp.iter().map(|m| m.name.clone()).collect();
        let off = self
            .mcp_launch(&session.info.folder)
            .map(|l| l.tools_off.clone())
            .unwrap_or_default();
        (names, off)
    }

    /// The agent reported its MCP servers (`system/init` of a turn).
    pub(crate) fn mcp_init(&mut self, id: &SessionId, init: Init, cx: &mut Context<Self>) {
        let (passed, off) = self.mcp_passed(id);
        if let Some(s) = self.session_mut(id) {
            s.mcp.init = Some(init);
            s.mcp.from_answer = false;
            s.mcp.read_at = Some(crate::agent_sessions::now_ms());
            s.mcp.rebuild(&passed, &off);
            s.mcp.say_signed_in();
            cx.notify();
        }
    }

    /// Whether a hidden `/mcp` would tell something new now: the agent
    /// offers it, nothing runs, and what was read is stale.
    pub(crate) fn mcp_wants_read(&self, id: &SessionId) -> bool {
        self.session(id).is_some_and(|s| {
            offers_mcp(&s.info)
                && !s.mcp.reading
                && !s.mcp.read_waits
                && !s.info.state.is_live_turn()
                && s.mcp.stale()
        })
    }

    /// Esc on a server page or the Add form goes back to the list; false
    /// when the popover is not open on one.
    pub(crate) fn mcp_back(&mut self, id: &SessionId) -> bool {
        let Some(s) = self.session_mut(id) else {
            return false;
        };
        if s.menu == Some(ComposerMenu::Mcp) && s.mcp.page != McpPage::List {
            s.mcp.page = McpPage::List;
            s.mcp.add = None;
            return true;
        }
        false
    }

    /// Opens Add server's form in the popover (US1b.1).
    pub(crate) fn open_mcp_add(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut field = |placeholder: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let name = field("Optional", cx);
        let value = field("", cx);
        value.update(cx, |i, cx| i.focus(window, cx));
        let Some(s) = self.session_mut(id) else {
            return;
        };
        s.mcp.page = McpPage::Add;
        s.mcp.add = Some(AddForm {
            kind: AddKind::Command,
            name,
            value,
            place: 0,
            places_open: false,
            error: None,
        });
        cx.notify();
    }

    /// Another type in Add server's form. Browser fills it in (`088`
    /// US2.2); what it filled goes with it when it was not changed.
    pub(crate) fn set_mcp_add_kind(
        &mut self,
        id: &SessionId,
        kind: AddKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = self.session_mut(id).and_then(|s| s.mcp.add.as_mut()) else {
            return;
        };
        let was = std::mem::replace(&mut form.kind, kind);
        form.error = None;
        for (input, ours) in [(&form.name, browser::NAME), (&form.value, browser::COMMAND)] {
            input.update(cx, |i, cx| match (kind, was) {
                (AddKind::Browser, AddKind::Browser) => {}
                (AddKind::Browser, _) => i.set_value(ours, window, cx),
                (_, AddKind::Browser) if i.value() == ours => i.set_value("", window, cx),
                _ => {}
            });
        }
        cx.notify();
    }

    /// Opens the popover at `page` and reads the servers (US1.2).
    pub fn open_mcp(
        &mut self,
        id: &SessionId,
        page: McpPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filter = self
            .session(id)
            .is_some_and(|s| s.mcp.filter.is_none())
            .then(|| {
                let input =
                    cx.new(|cx| InputState::new(window, cx).placeholder("Filter servers\u{2026}"));
                let sub = cx.subscribe_in(&input, window, |_, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                });
                (input, sub)
            });
        let Some(s) = self.session_mut(id) else {
            return;
        };
        s.menu = Some(ComposerMenu::Mcp);
        let on_list = page == McpPage::List;
        s.mcp.page = page;
        if let Some(filter) = filter {
            s.mcp.filter = Some(filter);
        }
        if let Some((input, _)) = &s.mcp.filter {
            input.update(cx, |i, cx| {
                i.set_value("", window, cx);
                if on_list {
                    i.focus(window, cx);
                }
            });
        }
        if !on_list {
            let handle = gpui_kit::Focusable::focus_handle(s.composer.read(cx), cx);
            window.focus(&handle, cx);
        }
        cx.notify();
        if self.mcp_wants_read(id) {
            self.mcp_run(id, Vec::new(), cx);
        }
    }

    /// An action on a server or on all: now, or after the turn that runs.
    pub fn mcp_act(&mut self, id: &SessionId, action: McpAction, cx: &mut Context<Self>) {
        if let McpAction::SignIn(server) = &action
            && let Some(s) = self.session_mut(id)
        {
            let started = crate::agent_sessions::now_ms();
            s.mcp.signing = Some(PendingSignIn {
                server: server.clone(),
                started,
                state: SignInState::Asking,
            });
            s.mcp.toast = None;
            let (id, server) = (id.clone(), server.clone());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SIGN_IN_TIMEOUT).await;
                this.update(cx, |this, cx| {
                    this.mcp_sign_in_timeout(&id, &server, started, cx)
                })
                .ok();
            })
            .detach();
        }
        self.mcp_run(id, vec![action], cx);
    }

    /// 10 minutes without the sign-in finishing: Coris stops waiting.
    fn mcp_sign_in_timeout(
        &mut self,
        id: &SessionId,
        server: &str,
        started: u64,
        cx: &mut Context<Self>,
    ) {
        let same = self.session(id).is_some_and(|s| {
            s.mcp
                .signing
                .as_ref()
                .is_some_and(|p| p.server == server && p.started == started)
        });
        if same {
            self.mcp_cancel_sign_in(id, cx);
        }
    }

    /// Cancel: Coris stops waiting and the server stays "Needs sign-in".
    /// The page was accepted when it opened and a link cannot be taken
    /// back; the adapter gives up after 10 minutes.
    pub fn mcp_cancel_sign_in(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(s) = self.session_mut(id) {
            s.mcp.signing = None;
            cx.notify();
        }
    }

    /// After each event of the session: the page the agent asks for is
    /// opened at once, and its completion reads the servers again.
    pub(crate) fn mcp_sign_in_tick(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        use coris_agent::QuestionBody;
        let Some(s) = self.session(id) else {
            return;
        };
        let Some(signing) = s.mcp.signing.clone() else {
            return;
        };
        match signing.state {
            SignInState::Asking => {
                let wanted = format!("{}{}", crate::question_card::MCP_SIGN_IN, signing.server);
                let found = s.conversation.entries().iter().find_map(|e| match e {
                    coris_agent::Entry::Question(q) if q.state.is_open() && q.message == wanted => {
                        match &q.body {
                            QuestionBody::Link { url, .. } => Some((q.id, url.clone())),
                            _ => None,
                        }
                    }
                    _ => None,
                });
                let Some((request, url)) = found else {
                    return;
                };
                let web = url.starts_with("https://") || url.starts_with("http://");
                let state = if web {
                    cx.open_url(&url);
                    self.reply_question(id, request, coris_agent::QuestionReply::Open);
                    SignInState::Waiting { request, url }
                } else {
                    self.reply_question(id, request, coris_agent::QuestionReply::Decline);
                    SignInState::Refused { url }
                };
                if let Some(s) = self.session_mut(id)
                    && let Some(p) = &mut s.mcp.signing
                {
                    p.state = state;
                }
                cx.notify();
            }
            SignInState::Waiting { request, .. } => {
                use coris_agent::QuestionState as Q;
                let state = s.conversation.entries().iter().find_map(|e| match e {
                    coris_agent::Entry::Question(q) if q.id == request => Some(q.state.clone()),
                    _ => None,
                });
                if matches!(state, Some(Q::Opened | Q::Pending)) {
                    return;
                }
                if let Some(s) = self.session_mut(id) {
                    s.mcp.signing = None;
                    // Done: the next read says how many tools it brought.
                    if state == Some(Q::Completed) {
                        s.mcp.announce = Some(signing.server);
                    }
                }
                if state == Some(Q::Completed) {
                    self.mcp_run(id, Vec::new(), cx);
                }
                cx.notify();
            }
            SignInState::Refused { .. } => {}
        }
    }

    /// Runs `actions` as hidden commands, then reads the list again. One
    /// run at a time: during a turn or another run they wait (R3).
    pub(crate) fn mcp_run(
        &mut self,
        id: &SessionId,
        actions: Vec<McpAction>,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.session_mut(id) else {
            return;
        };
        if !offers_mcp(&s.info) {
            return;
        }
        if s.info.state.is_live_turn() || s.mcp.reading {
            s.mcp.queue.extend(actions);
            s.mcp.read_waits = true;
            cx.notify();
            return;
        }
        s.mcp.reading = true;
        s.mcp.failed = false;
        s.mcp.read_waits = false;
        for action in &actions {
            match action {
                McpAction::Reconnect(Some(name)) => {
                    s.mcp.reconnecting.insert(name.clone());
                }
                McpAction::Reconnect(None) => s.mcp.reconnecting.extend(
                    s.mcp
                        .servers
                        .iter()
                        .filter(|l| {
                            matches!(l.status, LiveStatus::Failed | LiveStatus::NeedsSignIn)
                        })
                        .map(|l| l.name.clone()),
                ),
                _ => {}
            }
        }
        let id = id.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut last = None;
            let mut outcome = Ok(());
            let mut rest = actions.into_iter();
            let mut pending: Vec<McpAction> = Vec::new();
            for action in rest.by_ref().chain([McpAction::Read]) {
                let answer = this
                    .update(cx, |this, _| {
                        Some(this.process_of(&id)?.hidden(&id, &action.command()))
                    })
                    .ok()
                    .flatten();
                let Some(answer) = answer else {
                    outcome = Err(());
                    break;
                };
                match answer.await {
                    Ok(Ok(text)) => last = Some(text),
                    Ok(Err(coris_agent::HiddenError::Busy)) => {
                        // A turn began meanwhile: this and the rest wait.
                        pending.push(action);
                        pending.extend(rest.by_ref());
                        break;
                    }
                    _ => {
                        outcome = Err(());
                        break;
                    }
                }
            }
            this.update(cx, |this, cx| {
                this.mcp_done(&id, last, pending, outcome.is_err(), cx)
            })
            .ok();
        })
        .detach();
    }

    /// A run ended: the errors of its last answer, or why it did not.
    /// What waited for it runs next, unless a turn began meanwhile
    /// (`busy`); while the popover shows a server connecting, it reads
    /// again in two seconds.
    fn mcp_done(
        &mut self,
        id: &SessionId,
        text: Option<String>,
        busy: Vec<McpAction>,
        failed: bool,
        cx: &mut Context<Self>,
    ) {
        let (passed, off) = self.mcp_passed(id);
        let Some(s) = self.session_mut(id) else {
            return;
        };
        s.mcp.reading = false;
        s.mcp.failed = failed;
        s.mcp.reconnecting.clear();
        let turn = !busy.is_empty();
        s.mcp
            .queue
            .extend(busy.into_iter().filter(|a| *a != McpAction::Read));
        if let Some(text) = text {
            s.mcp.errors = parse_status_markdown(&text);
            if (s.mcp.init.is_none() || s.mcp.from_answer)
                && let Some(list) = parse_server_list(&text)
            {
                s.mcp.init = Some(list);
                s.mcp.from_answer = true;
            }
            s.mcp.read_at = Some(crate::agent_sessions::now_ms());
            s.mcp.rebuild(&passed, &off);
            s.mcp.say_what_changed();
        }
        let poll = matches!(s.menu, Some(ComposerMenu::Mcp | ComposerMenu::Commands))
            && s.mcp.connecting();
        cx.notify();
        if turn {
            return;
        }
        if s.mcp.read_waits || !s.mcp.queue.is_empty() {
            let actions = std::mem::take(&mut s.mcp.queue);
            return self.mcp_run(id, actions, cx);
        }
        if poll {
            let id = id.clone();
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                this.update(cx, |this, cx| {
                    let open = this.session(&id).is_some_and(|s| {
                        matches!(s.menu, Some(ComposerMenu::Mcp | ComposerMenu::Commands))
                    });
                    if open && this.mcp_wants_read(&id) {
                        this.mcp_run(&id, Vec::new(), cx);
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// A turn ended: what waited for it runs (spec edge case "After this
    /// turn").
    pub(crate) fn mcp_idle(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(s) = self.session_mut(id) else {
            return;
        };
        if s.mcp.queue.is_empty() && !s.mcp.read_waits {
            return;
        }
        let actions = std::mem::take(&mut s.mcp.queue);
        self.mcp_run(id, actions, cx);
    }
}

// ---------------------------------------------------------------------
// What the settings say, and the rows of the popover.
// ---------------------------------------------------------------------

/// What the settings say of one server of a folder: where it is saved, and
/// what it runs, for the popover's groups and pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownServer {
    pub name: String,
    /// "Workspace", "User" or "Folder: <name>".
    pub group: String,
    pub enabled: bool,
    pub transport: &'static str,
    pub target: String,
}

impl KnownServer {
    pub fn of(server: &coris_agent::mcp::Server) -> Self {
        use coris_agent::mcp::Level;
        let group = match &server.level {
            Level::User => "User".to_owned(),
            Level::Workspace => "Workspace".to_owned(),
            level @ Level::Folder(_) => format!("Folder: {}", level.label()),
        };
        KnownServer {
            name: server.entry.name.clone(),
            group,
            enabled: server.enabled && server.problem.is_none(),
            transport: server.entry.transport_label(),
            target: server.entry.target(),
        }
    }
}

const CLAUDE_GROUP: &str = "Claude Code";

/// One row of the popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopoverRow {
    pub group: String,
    pub server: LiveServer,
    pub known: Option<KnownServer>,
    /// Turned off in Settings, so the session started without it.
    pub off_in_settings: bool,
    /// Added from the popover; the session needs a reload for it (US1b).
    pub added: bool,
}

/// The group's place: Workspace, User, the folders, then Claude Code.
fn group_order(group: &str) -> (u8, String) {
    match group {
        "Workspace" => (0, String::new()),
        "User" => (1, String::new()),
        CLAUDE_GROUP => (3, String::new()),
        other => (2, other.to_owned()),
    }
}

/// A server Coris knows of only by name.
fn named(name: &str, status: LiveStatus) -> LiveServer {
    LiveServer {
        name: name.to_owned(),
        status,
        source: LiveSource::Passed,
        tools: Vec::new(),
        tool_count: 0,
        tools_off: Vec::new(),
        error: None,
        also_claude: false,
    }
}

/// The rows of the popover, grouped (US1.3–4): the servers the agent
/// reports, those Settings turned off, which the agent never heard of, and
/// those `added` from the popover since the session started (US1b).
pub fn popover_rows(
    live: &[LiveServer],
    known: &[KnownServer],
    added: &[String],
) -> Vec<PopoverRow> {
    let row = |server: LiveServer, known: Option<&KnownServer>, off, added| PopoverRow {
        group: match (server.source, known) {
            (LiveSource::Passed, Some(k)) => k.group.clone(),
            (LiveSource::Passed, None) => "Passed".to_owned(),
            (LiveSource::ClaudeCode(_), _) => CLAUDE_GROUP.to_owned(),
        },
        known: known.cloned(),
        server,
        off_in_settings: off,
        added,
    };
    let find = |name: &str| known.iter().find(|k| k.name == name);
    let mut rows: Vec<PopoverRow> = live
        .iter()
        .map(|s| row(s.clone(), find(&s.name), false, false))
        .collect();
    for k in known.iter().filter(|k| !k.enabled) {
        if !live.iter().any(|s| s.name == k.name) {
            rows.push(row(named(&k.name, LiveStatus::Off), Some(k), true, false));
        }
    }
    for name in added {
        if !rows.iter().any(|r| &r.server.name == name) {
            rows.push(row(named(name, LiveStatus::Off), find(name), false, true));
        }
    }
    rows.sort_by_key(|r| group_order(&r.group));
    rows
}

/// A row of the slash menu typed with "/mcp" (US1.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashRow {
    /// `/mcp`: open the popover.
    Open,
    /// `/mcp reconnect`.
    ReconnectAll,
    /// "MCP servers": Settings › MCP servers.
    Settings,
    /// A server of this session: open its page.
    Server(String),
}

impl AgentSessions {
    pub(crate) fn set_mcp_known(
        &mut self,
        known: BTreeMap<std::path::PathBuf, Vec<KnownServer>>,
        places: Vec<crate::mcp_view::McpPlace>,
    ) {
        self.mcp_known = known;
        self.mcp_places = places;
    }

    pub(crate) fn mcp_known_for(&self, folder: &std::path::Path) -> &[KnownServer] {
        self.mcp_known.get(folder).map_or(&[], Vec::as_slice)
    }

    /// The rows of the popover for the session.
    pub fn mcp_rows(&self, id: &SessionId) -> Vec<PopoverRow> {
        let Some(s) = self.session(id) else {
            return Vec::new();
        };
        let known = self.mcp_known_for(&s.info.folder);
        if offers_mcp(&s.info) {
            return popover_rows(&s.mcp.servers, known, &s.mcp.added);
        }
        // An agent without `/mcp` (US6): what Coris passed, with no status.
        let said = format!("Status not reported by {}", s.info.agent_name);
        let passed: Vec<LiveServer> = s
            .info
            .mcp
            .iter()
            .map(|p| named(&p.name, LiveStatus::Unknown(said.clone())))
            .collect();
        popover_rows(&passed, known, &s.mcp.added)
    }

    /// The rows of the slash menu when the text is "/mcp…" and the agent
    /// offers `/mcp`; `None` for the usual commands menu.
    pub fn mcp_slash_rows(&self, id: &SessionId, text: &str) -> Option<Vec<SlashRow>> {
        let s = self.session(id)?;
        if !text.starts_with("/mcp") {
            return None;
        }
        let mut rows = if offers_mcp(&s.info) {
            vec![SlashRow::Open, SlashRow::ReconnectAll, SlashRow::Settings]
        } else {
            vec![SlashRow::Settings]
        };
        rows.extend(
            self.mcp_rows(id)
                .into_iter()
                .map(|r| SlashRow::Server(r.server.name)),
        );
        Some(rows)
    }
}

// ---------------------------------------------------------------------
// Rendering.
// ---------------------------------------------------------------------

use coris_agent::mcp::session::{ClaudeFrom, LiveSource, LiveStatus};
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Div, ElementId, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, deferred, div,
};

use crate::Shell;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

/// How a row shows its server (US1.7): the label, its color, and whether
/// the dot is open (something is under way).
struct Shown {
    label: String,
    token: u32,
    open: bool,
}

fn shown(live: Option<&McpLive>, row: &PopoverRow) -> Shown {
    let server = &row.server;
    let is = |label: &str, token, open| Shown {
        label: label.to_owned(),
        token,
        open,
    };
    let base = match &server.status {
        LiveStatus::Connected => is("Connected", theme::SUCCESS, false),
        LiveStatus::Connecting => is("Connecting\u{2026}", theme::MCP_CONNECTING, true),
        LiveStatus::NeedsSignIn => is("Needs sign-in", theme::WARNING, false),
        LiveStatus::Failed => is("Failed", theme::DANGER, false),
        LiveStatus::Off => is("Off", theme::SUBTLE, false),
        LiveStatus::Unknown(text) => is(text, theme::SUBTLE, false),
    };
    let Some(live) = live else { return base };
    if row.added {
        is("Added \u{b7} reload to use", theme::PRIMARY, false)
    } else if live.waits_for(&server.name) {
        Shown {
            label: "After this turn".into(),
            ..base
        }
    } else if live
        .signing
        .as_ref()
        .is_some_and(|p| p.server == server.name)
    {
        is("Signing in\u{2026}", theme::WARNING, true)
    } else if live.reconnecting.contains(&server.name) {
        is("Connecting\u{2026}", theme::MCP_CONNECTING, true)
    } else {
        base
    }
}

/// The dot of a status: filled, or open while something is under way.
fn status_dot(shown: &Shown) -> Div {
    div()
        .flex_shrink_0()
        .size(size(7.))
        .rounded_full()
        .border(gpui_kit::px(1.5))
        .border_color(color(shown.token))
        .when(!shown.open, |d| d.bg(color(shown.token)))
}

/// A row's status: the dot and the label (US1.1, US1.3).
fn status_of(shown: Shown, dot: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .text_size(theme::text(theme::TEXT_TAB))
        .text_color(color(if shown.token == theme::PRIMARY {
            theme::PRIMARY
        } else {
            theme::MUTED
        }))
        .when(dot, |d| d.child(status_dot(&shown)))
        .child(shown.label)
}

pub(crate) fn button(id: String, label: &str, primary: bool) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .h(size(theme::MCP_BUTTON_HEIGHT))
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_BUTTON))
        .cursor_pointer()
        .text_size(theme::text(theme::TEXT_SM))
        .when(primary, |b| {
            b.bg(color(theme::PRIMARY)).text_color(color(theme::PANEL))
        })
        .when(!primary, |b| {
            b.border_1()
                .border_color(color(theme::BORDER_STRONG))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .hover(|b| b.bg(color(theme::SELECTED)))
        })
        .aria_label(label.to_owned())
        .child(label.to_owned())
}

fn heading(text: String, count: usize) -> Div {
    div()
        .px(size(theme::SPACE_14))
        .pt(size(theme::SPACE_8))
        .pb(size(theme::SPACE_2))
        .text_size(theme::text(theme::TEXT_TAB))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .flex()
        .gap(size(theme::SPACE_4))
        .child(text)
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color(theme::MUTED))
                .child(format!("({count})")),
        )
}

/// What a Settings link on a server's page opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Open {
    Settings,
    Output,
}

/// The popover of `/mcp`, above the composer, when the session's menu is
/// [`ComposerMenu::Mcp`].
pub(crate) fn mcp_popup(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    let (rows, page, filter, footer, failed, offers, folder) = {
        let a = agents.read(cx);
        let s = a.session(id)?;
        if s.menu != Some(ComposerMenu::Mcp) {
            return None;
        }
        let needle = s
            .mcp
            .filter
            .as_ref()
            .map(|(input, _)| input.read(cx).value().to_lowercase())
            .unwrap_or_default();
        let mut rows = a.mcp_rows(id);
        if s.mcp.page == McpPage::List && !needle.is_empty() {
            rows.retain(|r| r.server.name.to_lowercase().contains(&needle));
        }
        (
            rows,
            s.mcp.page.clone(),
            s.mcp.filter.as_ref().map(|(input, _)| input.clone()),
            footer_text(&s.info, &s.mcp),
            s.mcp.failed,
            offers_mcp(&s.info),
            s.info.folder.clone(),
        )
    };
    let body = match page {
        McpPage::List => list_page(agents, id, rows, filter, (footer, failed), offers, cx),
        McpPage::Server(name) => {
            let row = rows.into_iter().find(|r| r.server.name == name);
            server_page(agents, id, &name, row, offers, &folder, cx)
        }
        McpPage::Add => add_page(agents, id, cx)?,
    };
    Some(
        deferred(
            crate::composer::popup("mcp-popover", theme::MCP_POPOVER_WIDTH)
                .left_0()
                .bottom_full()
                .mb(size(theme::COMPOSER_MENU_GAP))
                .py_0()
                .child(body)
                .test_support(),
        )
        .into_any_element(),
    )
}

fn footer_text(info: &coris_agent::SessionInfo, live: &McpLive) -> String {
    if let Some(toast) = &live.toast {
        return toast.clone();
    }
    if let Some(name) = live.added.last() {
        return format!("{name} added \u{b7} reload the session to use it");
    }
    if live.failed {
        return "Not updated".into();
    }
    if info.state.is_live_turn()
        && let Some(at) = live.read_at
    {
        let secs = crate::agent_sessions::now_ms().saturating_sub(at) / 1000;
        return if secs < 60 {
            format!("Updated {secs} s ago")
        } else {
            format!("Updated {} min ago", secs / 60)
        };
    }
    format!(
        "{} passed to this session \u{b7} set when it starts",
        info.mcp.len()
    )
}

fn list_page(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    rows: Vec<PopoverRow>,
    filter: Option<Entity<InputState>>,
    (footer, failed): (String, bool),
    offers: bool,
    cx: &mut Context<Shell>,
) -> Div {
    let close = id.clone();
    let settings = id.clone();
    let retry = id.clone();
    let add = id.clone();
    let mut list = div()
        .id("mcp-list")
        .max_h(size(theme::MCP_POPOVER_LIST_HEIGHT))
        .overflow_y_scroll()
        .pb(size(theme::SPACE_4))
        .flex()
        .flex_col();
    let mut group: Option<String> = None;
    for (ix, row) in rows.iter().enumerate() {
        if group.as_deref() != Some(row.group.as_str()) {
            let count = rows.iter().filter(|r| r.group == row.group).count();
            list = list.child(heading(row.group.clone(), count));
            group = Some(row.group.clone());
        }
        let name = row.server.name.clone();
        let page_id = id.clone();
        let status = shown(agents.read(cx).session(id).map(|s| &s.mcp), row);
        let aria = format!("{name} \u{b7} {}", status.label);
        list = list.child(
            div()
                .id(ElementId::Name(format!("mcp-row-{ix}").into()))
                .h(size(theme::COMPOSER_MENU_ROW_HEIGHT))
                .px(size(theme::SPACE_14))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_12))
                .cursor_pointer()
                .hover(|r| r.bg(color(theme::SELECTED)))
                .aria_label(aria)
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(SharedString::from(name.clone())),
                )
                .child(div().flex_1())
                .child(status_of(status, offers || row.added))
                .child(codicon(Codicon::ChevronRight, 14., theme::SUBTLE))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.agents.update(cx, |a, cx| {
                        if let Some(s) = a.session_mut(&page_id) {
                            s.mcp.page = McpPage::Server(name.clone());
                            // A page has no field: Esc is the composer's.
                            let handle = gpui_kit::Focusable::focus_handle(s.composer.read(cx), cx);
                            window.focus(&handle, cx);
                        }
                        cx.notify();
                    });
                }))
                .test_support(),
        );
    }
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .pt(size(theme::SPACE_12))
                .pb(size(theme::SPACE_8))
                .pl(size(theme::SPACE_14))
                .pr(size(theme::SPACE_10))
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(theme::text(theme::TEXT_MESSAGE))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child("MCP servers"),
                )
                .child(
                    div()
                        .id("mcp-add")
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_4))
                        .mr(size(theme::SPACE_6))
                        .text_size(theme::text(theme::TEXT_TAB))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .cursor_pointer()
                        .child(codicon(Codicon::Add, 14., theme::FOREGROUND_BRIGHT))
                        .child("Add server")
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.agents
                                .update(cx, |a, cx| a.open_mcp_add(&add, window, cx));
                        }))
                        .test_support(),
                )
                .child(
                    div()
                        .id("mcp-close")
                        .size(size(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(size(theme::RADIUS_ICON_BUTTON))
                        .cursor_pointer()
                        .hover(|b| b.bg(color(theme::SELECTED)))
                        .aria_label("Close")
                        .child(codicon(Codicon::Close, 14., theme::MUTED))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.close_composer_menu(&close, cx);
                        }))
                        .test_support(),
                ),
        )
        .children(filter.map(|input| {
            div()
                .mx(size(theme::SPACE_12))
                .mb(size(theme::SPACE_4))
                .h(size(28.))
                .px(size(theme::SPACE_8))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .rounded(size(theme::RADIUS_BUTTON))
                .border_1()
                .border_color(color(theme::PRIMARY))
                .bg(color(theme::SUNKEN))
                .child(codicon(Codicon::Search, 14., theme::SUBTLE))
                .child(
                    Input::new(&input)
                        .appearance(false)
                        .px_0()
                        .text_size(theme::text(theme::TEXT_TAB)),
                )
        }))
        .child(list)
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_10))
                .px(size(theme::SPACE_14))
                .py(size(9.))
                .border_t_1()
                .border_color(color(theme::BORDER_STRONG))
                .text_size(theme::text(theme::TEXT_TAB))
                .child(
                    div()
                        .id("mcp-footer")
                        .flex_1()
                        .text_color(color(theme::MUTED))
                        .aria_label(footer.clone())
                        .child(footer)
                        .test_support(),
                )
                .when(failed, |d| {
                    d.child(
                        div()
                            .id("mcp-retry")
                            .cursor_pointer()
                            .text_color(color(theme::PRIMARY))
                            .child("Retry")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.agents
                                    .update(cx, |a, cx| a.mcp_run(&retry, Vec::new(), cx));
                            }))
                            .test_support(),
                    )
                })
                .child(
                    div()
                        .id("mcp-settings")
                        .cursor_pointer()
                        .text_color(color(theme::PRIMARY))
                        .child("MCP settings")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open_mcp_settings(&settings, None, Open::Settings, cx);
                        }))
                        .test_support(),
                ),
        )
}

/// A server's page (US2.1).
fn server_page(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    name: &str,
    row: Option<PopoverRow>,
    offers: bool,
    folder: &std::path::Path,
    cx: &mut Context<Shell>,
) -> Div {
    let back = id.clone();
    let header = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .pt(size(theme::SPACE_12))
        .pb(size(theme::SPACE_8))
        .pl(size(theme::SPACE_10))
        .pr(size(theme::SPACE_14))
        .child(
            div()
                .id("mcp-back")
                .size(size(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .cursor_pointer()
                .hover(|b| b.bg(color(theme::SELECTED)))
                .aria_label("Back to MCP servers")
                .child(codicon(Codicon::ChevronLeft, 16., theme::MUTED))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.agents.update(cx, |a, cx| {
                        if let Some(s) = a.session_mut(&back) {
                            s.mcp.page = McpPage::List;
                            if let Some((input, _)) = &s.mcp.filter {
                                input.update(cx, |i, cx| i.focus(window, cx));
                            }
                        }
                        cx.notify();
                    });
                }))
                .test_support(),
        )
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(theme::text(theme::TEXT_MESSAGE))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(SharedString::from(name.to_owned())),
        );
    let Some(row) = row else {
        return div().flex().flex_col().child(header).child(
            div()
                .px(size(theme::SPACE_14))
                .pb(size(theme::SPACE_12))
                .text_color(color(theme::MUTED))
                .child("This server is no longer in the session."),
        );
    };
    let server = row.server.clone();
    let (waits, status, signing, reconnecting) = {
        let live = agents.read(cx).session(id).map(|s| &s.mcp);
        (
            live.is_some_and(|l| l.waits_for(&server.name)),
            shown(live, &row),
            live.and_then(|l| l.signing.clone())
                .filter(|p| p.server == server.name),
            live.is_some_and(|l| l.reconnecting.contains(&server.name)),
        )
    };
    let level = match (server.source, &row.known) {
        (LiveSource::ClaudeCode(_), _) => CLAUDE_GROUP.to_owned(),
        (_, Some(k)) => k.group.clone(),
        _ => String::new(),
    };
    let status_line = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .text_size(theme::text(theme::TEXT_TAB))
        .text_color(color(theme::MUTED))
        .child(status_dot(&status))
        .child(div().text_color(color(status.token)).child(status.label))
        .child(format!("\u{b7} {level}"))
        .when(server.also_claude, |d| {
            d.child(
                div()
                    .id("mcp-also-claude")
                    .child("\u{b7} Also loaded by Claude Code")
                    .test_support(),
            )
        });
    let what: String = match (server.source, &row.known) {
        (LiveSource::Passed, Some(k)) => format!("{} \u{b7} {}", k.transport, k.target),
        (LiveSource::ClaudeCode(ClaudeFrom::Project), _) => format!(
            "from .mcp.json in {}",
            folder.file_name().map_or_else(
                || folder.display().to_string(),
                |n| n.to_string_lossy().into_owned()
            )
        ),
        (LiveSource::ClaudeCode(ClaudeFrom::Own), _) => {
            "from Claude Code\u{2019}s own settings".into()
        }
        _ => String::new(),
    };
    let mut body = div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_14))
        .pb(size(theme::SPACE_12))
        .child(status_line)
        .child(
            div()
                .font_family(Fonts::mono(cx))
                .text_size(theme::code(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(what),
        );
    if let LiveSource::ClaudeCode(from) = server.source {
        body = body.child(
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .line_height(gpui_kit::relative(1.5))
                .text_color(color(theme::MUTED))
                .child(match from {
                    ClaudeFrom::Project => "Claude Code loads this server from .mcp.json in the folder. Coris shows it and can reconnect or turn it off for this session; edit it there.",
                    ClaudeFrom::Own => "Claude Code loads this server from its own settings. Coris shows it and can reconnect or turn it off for this session; edit it in Claude Code.",
                }),
        );
    }
    let note = |text: SharedString| {
        div()
            .text_size(theme::text(theme::TEXT_SM))
            .line_height(gpui_kit::relative(1.5))
            .text_color(color(theme::MUTED))
            .child(text)
    };
    let mut actions = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .pt(size(theme::SPACE_4));
    let act =
        |label: &str, key: &str, primary: bool, action: McpAction, cx: &mut Context<Shell>| {
            let sid = id.clone();
            button(format!("mcp-{key}"), label, primary)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.agents
                        .update(cx, |a, cx| a.mcp_act(&sid, action.clone(), cx));
                }))
                .test_support()
        };
    let go = |label: &str, key: &str, open: Open, cx: &mut Context<Shell>| {
        let (sid, n) = (id.clone(), name.to_owned());
        button(format!("mcp-{key}"), label, false)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.open_mcp_settings(&sid, Some(&n), open, cx);
            }))
            .test_support()
    };
    let live_actions = offers && !waits;
    match (&server.status, row.off_in_settings, signing) {
        _ if row.added => {
            body = body.child(note(
                "Joins new sessions; reload this one to use it.".into(),
            ));
        }
        (LiveStatus::Connected, ..) => {
            if !server.tools.is_empty() {
                let total = server.tools.len();
                let off = server
                    .tools
                    .iter()
                    .filter(|t| server.tools_off.contains(t))
                    .count();
                let shown = if off == 0 {
                    format!("TOOLS \u{b7} {total}")
                } else {
                    format!("TOOLS \u{b7} {} of {total}", total - off)
                };
                body = body.child(
                    div()
                        .text_size(theme::text(theme::TEXT_XS))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color(theme::MUTED))
                        .child(shown),
                );
                body = body.child(div().flex().flex_wrap().gap(size(theme::SPACE_6)).children(
                    server.tools.iter().map(|t| {
                        crate::widgets::chip()
                            .font_family(Fonts::mono(cx))
                            .text_size(theme::code(theme::TEXT_XS))
                            .when(server.tools_off.contains(t), |c| {
                                c.line_through().text_color(color(theme::SUBTLE))
                            })
                            .child(SharedString::from(t.clone()))
                    }),
                ));
            } else if server.tool_count > 0 {
                body = body.child(note(tools_count(server.tool_count).into()));
            }
            if live_actions {
                actions = actions
                    .child(act(
                        "Reconnect",
                        "reconnect",
                        false,
                        McpAction::Reconnect(Some(server.name.clone())),
                        cx,
                    ))
                    .child(act(
                        "Turn off for this session",
                        "turn-off",
                        false,
                        McpAction::Disable(server.name.clone()),
                        cx,
                    ));
            }
        }
        (LiveStatus::NeedsSignIn, _, Some(sign)) => {
            let cancel_id = id.clone();
            let url = match &sign.state {
                SignInState::Asking => None,
                SignInState::Waiting { url, .. } | SignInState::Refused { url } => {
                    Some(url.clone())
                }
            };
            let refused = matches!(sign.state, SignInState::Refused { .. });
            body = body.child(note(
                if refused {
                    "Coris opens only http and https pages."
                } else if url.is_some() {
                    "Waiting for you in the browser\u{2026}"
                } else {
                    "Signing in\u{2026}"
                }
                .into(),
            ));
            if let Some(url) = url.clone() {
                body = body.child(
                    div()
                        .id("mcp-sign-in-url")
                        .px(size(theme::SPACE_10))
                        .py(size(theme::SPACE_6))
                        .rounded(size(theme::RADIUS_BUTTON))
                        .bg(color(theme::SUNKEN))
                        .font_family("monospace")
                        .text_size(theme::code(theme::TEXT_SM))
                        .child(SharedString::from(url))
                        .test_support(),
                );
            }
            actions = actions.child(
                button("mcp-cancel".into(), "Cancel", false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.agents
                            .update(cx, |a, cx| a.mcp_cancel_sign_in(&cancel_id, cx));
                    }))
                    .test_support(),
            );
            if let (Some(url), false) = (url, refused) {
                actions = actions.child(
                    button("mcp-open-again".into(), "Open the page again", false)
                        .on_click(move |_, _, cx| cx.open_url(&url))
                        .test_support(),
                );
            }
        }
        (LiveStatus::NeedsSignIn, ..) => {
            body = body.child(note(
                "Its tools stay off until you sign in. The sign-in page opens in your browser."
                    .into(),
            ));
            if live_actions {
                actions = actions.child(act(
                    "Sign in",
                    "sign-in",
                    true,
                    McpAction::SignIn(server.name.clone()),
                    cx,
                ));
            }
        }
        (LiveStatus::Failed, ..) if reconnecting => {
            body = body.child(
                div()
                    .id("mcp-reconnecting")
                    .px(size(theme::SPACE_10))
                    .py(size(theme::SPACE_8))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .bg(color(theme::PANEL))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child("Reconnecting in this session\u{2026} If it fails again, the error comes back here.")
                    .test_support(),
            );
            actions = actions.child(go("Output", "output", Open::Output, cx));
        }
        (LiveStatus::Failed, ..) => {
            body = body.child(
                div()
                    .px(size(theme::SPACE_10))
                    .py(size(theme::SPACE_8))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .bg(color(theme::MCP_ERROR_BACKGROUND))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::DANGER))
                    .child(SharedString::from(
                        server
                            .error
                            .clone()
                            .unwrap_or_else(|| "It did not start.".into()),
                    )),
            );
            body = body.child(note("Its tools are unavailable in this session.".into()));
            if live_actions {
                actions = actions.child(act(
                    "Reconnect",
                    "reconnect",
                    false,
                    McpAction::Reconnect(Some(server.name.clone())),
                    cx,
                ));
            }
            actions = actions.child(go("Output", "output", Open::Output, cx));
        }
        (LiveStatus::Off, true, _) => {
            body = body.child(note(
                "Off in Settings, so this session started without it. Turn it on there, then reload the session.".into(),
            ));
            actions = actions.child(go(
                "Turn on in Settings",
                "turn-on-settings",
                Open::Settings,
                cx,
            ));
        }
        (LiveStatus::Off, false, _) => {
            body = body.child(note("Turned off for this session.".into()));
            if live_actions {
                actions = actions.child(act(
                    "Turn on for this session",
                    "turn-on",
                    false,
                    McpAction::Enable(server.name.clone()),
                    cx,
                ));
            }
        }
        (LiveStatus::Connecting | LiveStatus::Unknown(_), ..) => {}
    }
    if !(server.status == LiveStatus::Off && row.off_in_settings) {
        actions = actions.child(go("Settings", "settings", Open::Settings, cx));
    }
    div()
        .flex()
        .flex_col()
        .child(header)
        .child(body.child(actions))
}

/// A click that changes Add server's form.
fn edit_form(
    id: &SessionId,
    f: fn(&mut AddForm),
    cx: &mut Context<Shell>,
) -> impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static {
    let id = id.clone();
    cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.agents.update(cx, |a, cx| {
            if let Some(form) = a.session_mut(&id).and_then(|s| s.mcp.add.as_mut()) {
                f(form);
                cx.notify();
            }
        });
    })
}

/// Add server's form (US1b, `McpComposer.dc.html` @ `7c0beff`).
fn add_page(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    cx: &mut Context<Shell>,
) -> Option<Div> {
    let (kind, name, value, place, places_open, error, places, installed) = {
        let a = agents.read(cx);
        let s = a.session(id)?;
        let f = s.mcp.add.as_ref()?;
        (
            f.kind,
            f.name.clone(),
            f.value.clone(),
            f.place,
            f.places_open,
            f.error.clone(),
            a.mcp_places.clone(),
            a.mcp_browsers.get(&s.info.folder).cloned(),
        )
    };
    let http = kind == AddKind::Http;
    let caution = entry_from(kind, &value.read(cx).value(), "")
        .ok()
        .and_then(|e| browser::warning(&e, kind == AddKind::Browser));
    let label = |text: &'static str| {
        div()
            .w(size(theme::MCP_ADD_LABEL_WIDTH))
            .flex_none()
            .text_size(theme::text(theme::TEXT_MCP_ADD))
            .text_color(color(theme::MUTED))
            .child(text)
    };
    let row = || {
        div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_10))
            .px(size(theme::SPACE_14))
            .pb(size(theme::SPACE_8))
    };
    let field = |input: &Entity<InputState>, mono: Option<SharedString>| {
        div()
            .flex_1()
            .min_w_0()
            .h(size(theme::MCP_ADD_FIELD_HEIGHT))
            .px(size(theme::SPACE_8))
            .flex()
            .items_center()
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::SUNKEN))
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .when_some(mono, |d, font| {
                d.font_family(font).text_size(theme::code(theme::TEXT_SM))
            })
            .child(Input::new(input).appearance(false).px_0())
    };
    let choice = |key: &'static str, text: &'static str, on: bool, left: bool| {
        div()
            .id(key)
            .flex_none()
            .h(size(theme::MCP_ADD_SWITCH_HEIGHT))
            .px(size(theme::SPACE_10))
            .flex()
            .items_center()
            .cursor_pointer()
            .text_size(theme::text(theme::TEXT_MCP_ADD))
            .when(left, |d| {
                d.border_l_1().border_color(color(theme::BORDER_STRONG))
            })
            .bg(color(if on {
                theme::BORDER_STRONG
            } else {
                theme::PANEL
            }))
            .text_color(color(if on {
                theme::FOREGROUND_BRIGHT
            } else {
                theme::MUTED
            }))
            .child(text)
    };
    let (back, close, more, cancel, submit) =
        (id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
    let header = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .pt(size(theme::SPACE_12))
        .pb(size(theme::SPACE_8))
        .pl(size(theme::SPACE_10))
        .pr(size(theme::SPACE_10))
        .child(
            div()
                .id("mcp-add-back")
                .size(size(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .cursor_pointer()
                .hover(|b| b.bg(color(theme::SELECTED)))
                .aria_label("Back to MCP servers")
                .child(codicon(Codicon::ChevronLeft, 16., theme::MUTED))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.agents.update(cx, |a, cx| {
                        a.mcp_back(&back);
                        cx.notify();
                    });
                }))
                .test_support(),
        )
        .child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(theme::text(theme::TEXT_MESSAGE))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child("Add server"),
        )
        .child(
            div()
                .id("mcp-add-close")
                .size(size(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .cursor_pointer()
                .hover(|b| b.bg(color(theme::SELECTED)))
                .aria_label("Close")
                .child(codicon(Codicon::Close, 14., theme::MUTED))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.agents.update(cx, |a, _| a.mcp_back(&close));
                    this.close_composer_menu(&close, cx);
                }))
                .test_support(),
        );
    let pick = |to: AddKind| {
        let id = id.clone();
        cx.listener(move |this: &mut Shell, _: &ClickEvent, window, cx| {
            this.agents
                .update(cx, |a, cx| a.set_mcp_add_kind(&id, to, window, cx));
        })
    };
    let types = row()
        .pb(size(theme::SPACE_10))
        .child(label("Type"))
        .child(
            div()
                .flex()
                .rounded(size(theme::RADIUS_BUTTON))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .overflow_hidden()
                .child(
                    choice(
                        "mcp-add-command",
                        "Command (stdio)",
                        kind == AddKind::Command,
                        false,
                    )
                    .on_click(pick(AddKind::Command))
                    .test_support(),
                )
                .child(
                    choice("mcp-add-http", "HTTP", http, true)
                        .on_click(pick(AddKind::Http))
                        .test_support(),
                )
                .child(
                    choice("mcp-add-browser", "Browser", kind == AddKind::Browser, true)
                        .on_click(pick(AddKind::Browser))
                        .test_support(),
                ),
        )
        .child(div().flex_1())
        .child(
            div()
                .id("mcp-add-more")
                .cursor_pointer()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::PRIMARY))
                .child("npm, pip, Docker\u{2026}")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open_mcp_settings(&more, None, Open::Settings, cx);
                }))
                .test_support(),
        );
    // One browser is enough: the one there is, in place of the form.
    if let Some(installed) = installed.filter(|_| kind == AddKind::Browser) {
        let sid = id.clone();
        return Some(
            div().flex().flex_col().child(header).child(types).child(
                row()
                    .pb(size(theme::SPACE_14))
                    .child(codicon(
                        Codicon::Globe,
                        theme::ICON_SIZE_SMALL,
                        theme::MUTED,
                    ))
                    .child(
                        div()
                            .id("mcp-add-installed")
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(theme::text(theme::TEXT_MCP_ADD))
                            .aria_label(installed.line.clone())
                            .child(SharedString::from(installed.line))
                            .test_support(),
                    )
                    .child(
                        button("mcp-add-show".into(), "Show", false)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.close_composer_menu(&sid, cx);
                                this.show_mcp_server(installed.key.clone(), cx);
                            }))
                            .test_support(),
                    ),
            ),
        );
    }
    let chosen = places.get(place);
    let file = chosen
        .and_then(|p| p.file.as_ref())
        .and_then(|f| f.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut save_to = div().flex().flex_col().child(
        row()
            .pb(size(theme::SPACE_10))
            .child(label("Save to"))
            .child(
                div()
                    .id("mcp-add-place")
                    .h(size(theme::MCP_ADD_SWITCH_HEIGHT))
                    .px(size(theme::SPACE_8))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_6))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .bg(color(theme::PANEL))
                    .cursor_pointer()
                    .text_size(theme::text(theme::TEXT_MCP_ADD))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(SharedString::from(
                        chosen.map(|p| p.label.clone()).unwrap_or_default(),
                    ))
                    .child(codicon(Codicon::ChevronDown, 12., theme::MUTED))
                    .on_click(edit_form(id, |f| f.places_open = !f.places_open, cx))
                    .test_support(),
            )
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(file),
            ),
    );
    if places_open {
        for (ix, p) in places.iter().enumerate() {
            let pick = id.clone();
            save_to = save_to.child(
                div()
                    .id(ElementId::Name(format!("mcp-add-place-{ix}").into()))
                    .ml(size(
                        theme::SPACE_14 + theme::MCP_ADD_LABEL_WIDTH + theme::SPACE_10,
                    ))
                    .mr(size(theme::SPACE_14))
                    .px(size(theme::SPACE_8))
                    .py(size(theme::SPACE_4))
                    .flex()
                    .gap(size(theme::SPACE_8))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .cursor_pointer()
                    .hover(|b| b.bg(color(theme::SELECTED)))
                    .text_size(theme::text(theme::TEXT_MCP_ADD))
                    .child(
                        div()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(SharedString::from(p.label.clone())),
                    )
                    .child(
                        div()
                            .text_color(color(theme::MUTED))
                            .child(SharedString::from(p.detail.clone())),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.agents.update(cx, |a, cx| {
                            if let Some(form) =
                                a.session_mut(&pick).and_then(|s| s.mcp.add.as_mut())
                            {
                                form.place = ix;
                                form.places_open = false;
                                cx.notify();
                            }
                        });
                    }))
                    .test_support(),
            );
        }
    }
    Some(
        div()
            .flex()
            .flex_col()
            .child(header)
            .child(types)
            .child(row().child(label("Name")).child(field(&name, None)))
            .child(
                row()
                    .child(label(if http { "URL" } else { "Command" }))
                    .child(field(&value, Some(Fonts::mono(cx)))),
            )
            .child(save_to)
            .when_some(error, |d, error| {
                d.child(
                    div()
                        .id("mcp-add-error")
                        .px(size(theme::SPACE_14))
                        .pb(size(theme::SPACE_8))
                        .text_size(theme::text(theme::TEXT_MCP_ADD))
                        .text_color(color(theme::DANGER))
                        .aria_label(error.clone())
                        .child(SharedString::from(error))
                        .test_support(),
                )
            })
            .child(
                div()
                    .mx(size(theme::SPACE_14))
                    .mb(size(theme::SPACE_10))
                    .px(size(theme::SPACE_10))
                    .py(size(theme::SPACE_8))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .bg(color(theme::PANEL))
                    .text_size(theme::text(theme::TEXT_MCP_ADD))
                    .line_height(gpui_kit::relative(1.45))
                    .text_color(color(theme::MUTED))
                    .child(match kind {
                        AddKind::Http => "If the server needs sign-in, Coris opens the page in your browser after you add it.",
                        AddKind::Browser => "Opens its own window, not signed in anywhere. Keep it that way: do not sign in to your real accounts in it.",
                        _ => "Runs on your computer with your access. Coris asks you to trust a command once, and again if it changes.",
                    }),
            )
            // "Trust and add" is the answer to this line too (`088` FR-006).
            .children(caution.map(|text| {
                div()
                    .px(size(theme::SPACE_14))
                    .pb(size(theme::SPACE_10))
                    .child(crate::dialog::caution_line("mcp-add-caution", text))
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_6))
                    .px(size(theme::SPACE_14))
                    .py(size(9.))
                    .border_t_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .child(
                        div()
                            .flex_1()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child("Joins new sessions; reload this one to use it."),
                    )
                    .child(
                        button("mcp-add-cancel".into(), "Cancel", false)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.agents.update(cx, |a, cx| {
                                    a.mcp_back(&cancel);
                                    cx.notify();
                                });
                            }))
                            .test_support(),
                    )
                    .child(
                        button(
                            "mcp-add-submit".into(),
                            if http { "Add" } else { "Trust and add" },
                            true,
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.mcp_add_submit(&submit, window, cx);
                        }))
                        .test_support(),
                    ),
            ),
    )
}

impl Shell {
    /// Add server's button: the consent to run the command (US1b.2). The
    /// server is saved, trusted and listed as added; errors stay on the form.
    fn mcp_add_submit(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        use coris_agent::mcp::{check_name, default_name};
        let places = self.mcp_places();
        let Some((kind, name, value, place)) = self.agents.read(cx).session(id).and_then(|s| {
            let f = s.mcp.add.as_ref()?;
            Some((
                f.kind,
                f.name.read(cx).value().trim().to_owned(),
                f.value.read(cx).value().to_string(),
                f.place,
            ))
        }) else {
            return;
        };
        let Some(place) = places.get(place) else {
            return;
        };
        let name = if name.is_empty() {
            default_name(kind, &value)
        } else {
            name
        };
        let entry = entry_from(kind, &value, &name)
            .and_then(|entry| check_name(&name, &place.taken).map(|()| entry));
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                self.agents.update(cx, |a, cx| {
                    if let Some(form) = a.session_mut(id).and_then(|s| s.mcp.add.as_mut()) {
                        form.error = Some(error);
                        cx.notify();
                    }
                });
                return;
            }
        };
        let browser = kind == AddKind::Browser;
        self.save_trusted_mcp(place.server(entry), browser, window, cx);
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.mcp.added.push(name);
                s.mcp.add = None;
                s.mcp.page = McpPage::List;
                s.mcp.toast = None;
                cx.notify();
            }
        });
        // Back to the request it was added for, with "Servers changed" over
        // it (`088` US2.7).
        if browser {
            self.close_composer_menu(id, cx);
            if let Some(s) = self.agents.read(cx).session(id) {
                window.focus(&s.composer.read(cx).focus_handle(cx), cx);
            }
        }
    }

    /// Opens Settings › MCP servers with `server` of the session's folder
    /// selected and, for `Output`, its log open; the popover closes.
    fn open_mcp_settings(
        &mut self,
        id: &SessionId,
        server: Option<&str>,
        open: Open,
        cx: &mut Context<Self>,
    ) {
        let folder = self
            .agents
            .read(cx)
            .session(id)
            .map(|s| s.info.folder.clone());
        self.close_composer_menu(id, cx);
        self.settings_tab = true;
        self.settings_section = crate::settings_view::SettingsSection::McpServers;
        if let (Some(folder), Some(name)) = (folder, server)
            && let Some(found) = self
                .mcp_servers_for(&folder)
                .into_iter()
                .find(|s| s.entry.name == name)
        {
            self.mcp_page.selected = Some(coris_agent::mcp::trust_key(&found));
            self.mcp_page.output = open == Open::Output;
        }
        self.probe_unlisted_mcp(cx);
        self.select_center(crate::CenterTab::Settings, cx);
    }
}

fn on_pick(
    id: &SessionId,
    ix: usize,
    cx: &mut Context<Shell>,
) -> impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static {
    let sid = id.clone();
    cx.listener(move |this, _: &ClickEvent, window, cx| {
        this.pick_mcp_slash(&sid, Some(ix), window, cx);
    })
}

fn slash_heading(text: &'static str) -> Div {
    div()
        .px(size(theme::SPACE_14))
        .pt(size(theme::SPACE_8))
        .pb(size(theme::SPACE_4))
        .text_size(theme::text(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text)
}

fn slash_separator() -> Div {
    div()
        .h(size(1.))
        .mx(size(theme::SPACE_14))
        .my(size(theme::SPACE_4))
        .bg(color(theme::BORDER_STRONG))
}

/// The slash menu while "/mcp" is typed (US1.1): the commands, the link to
/// Settings and the session's servers, the highlighted row at `pick`.
pub(crate) fn mcp_slash_menu(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    text: &str,
    pick: usize,
    cx: &mut Context<Shell>,
) -> Option<Div> {
    let (slash, rows, statuses, live) = {
        let a = agents.read(cx);
        let slash = a.mcp_slash_rows(id, text)?;
        let s = a.session(id)?;
        let rows = a.mcp_rows(id);
        let statuses: Vec<Shown> = rows.iter().map(|r| shown(Some(&s.mcp), r)).collect();
        (
            slash,
            rows,
            statuses,
            s.mcp.read_at.is_some() || !offers_mcp(&s.info),
        )
    };
    let row = |ix: usize, key: String| {
        div()
            .id(ElementId::Name(format!("mcp-slash-{key}").into()))
            .h(size(theme::COMPOSER_MENU_ROW_HEIGHT))
            .px(size(theme::SPACE_14))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_12))
            .cursor_pointer()
            .when(ix == pick, |r| r.bg(color(theme::SELECTED)))
            .hover(|r| r.bg(color(theme::BORDER_STRONG)))
    };
    let mut menu = div().flex().flex_col().pb(size(theme::SPACE_4));
    // An agent without `/mcp` has no slash commands of it (US6).
    let commands = slash
        .iter()
        .filter(|r| matches!(r, SlashRow::Open | SlashRow::ReconnectAll))
        .count();
    if commands > 0 {
        menu = menu.child(slash_heading("SLASH COMMANDS"));
    }
    for (ix, (name, hint, enter)) in [
        ("/mcp", "Manage MCP servers", true),
        (
            "/mcp reconnect",
            "Reconnect servers that are not connected",
            false,
        ),
    ]
    .into_iter()
    .take(commands)
    .enumerate()
    {
        menu = menu.child(
            row(ix, ix.to_string())
                .child(
                    div()
                        .w(size(130.))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(name),
                )
                .child(div().text_color(color(theme::MUTED)).child(hint))
                .child(div().flex_1())
                .when(enter, |r| r.child(crate::composer::keycap("\u{21b5}")))
                .on_click(on_pick(id, ix, cx))
                .test_support(),
        );
    }
    if commands > 0 {
        menu = menu.child(slash_separator());
    }
    menu = menu.child(slash_heading("CUSTOMIZE"));
    menu = menu.child(
        row(commands, "settings".into())
            .child(
                div()
                    .w(size(130.))
                    .flex()
                    .gap(size(theme::SPACE_4))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(div().text_color(color(theme::PRIMARY)).child("MCP"))
                    .child("servers"),
            )
            .child(
                div()
                    .text_color(color(theme::MUTED))
                    .child("Settings \u{203a} MCP servers: add, browse, tools"),
            )
            .child(div().flex_1())
            .child(codicon(Codicon::LinkExternal, 13., theme::MUTED))
            .on_click(on_pick(id, commands, cx))
            .test_support(),
    );
    menu = menu
        .child(slash_separator())
        .child(slash_heading("MCP SERVERS IN THIS SESSION"));
    if rows.is_empty() {
        menu = menu.child(
            div()
                .px(size(theme::SPACE_14))
                .py(size(theme::SPACE_6))
                .text_color(color(theme::MUTED))
                .child(if live {
                    "No MCP servers"
                } else {
                    "Reading the servers\u{2026}"
                }),
        );
    }
    let first = slash.len() - rows.len();
    for (i, (r, status)) in rows.iter().zip(statuses).enumerate() {
        let ix = first + i;
        menu = menu.child(
            row(ix, format!("server-{i}"))
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(SharedString::from(r.server.name.clone())),
                )
                .child(div().flex_1())
                .child(status_of(status, true))
                .on_click(on_pick(id, ix, cx))
                .test_support(),
        );
    }
    Some(menu)
}

/// The failure notice of the session (US5): the servers the adapter says
/// failed to start, with their error, and what to do about it.
pub(crate) fn mcp_notice_card(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    cx: &mut Context<Shell>,
) -> Option<impl IntoElement + use<>> {
    let notice = agents.read(cx).session(id)?.mcp.notices.first().cloned()?;
    let (title, text) = match notice.servers.as_slice() {
        [one] => (
            format!("{one} failed to start"),
            format!(
                "Its tools are unavailable in this session.{}",
                error_tail(&notice)
            ),
        ),
        many => (
            format!("{} MCP servers failed to start", many.len()),
            format!(
                "The tools of {} are unavailable in this session.{}",
                many.join(" and "),
                error_tail(&notice)
            ),
        ),
    };
    let servers = notice.servers.clone();
    let (reconnect, output, settings, dismiss) = (id.clone(), id.clone(), id.clone(), id.clone());
    let out_name = servers.first().cloned();
    let set_name = out_name.clone();
    let btn =
        |key: &str, label: &str, primary: bool| button(format!("mcp-notice-{key}"), label, primary);
    Some(
        div()
            .id("mcp-notice")
            .mx(size(theme::SPACE_12))
            .mb(size(theme::SPACE_6))
            .p(size(theme::SPACE_10))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .rounded(size(theme::RADIUS_BUTTON))
            .bg(color(theme::MCP_ERROR_BACKGROUND))
            .text_size(theme::text(theme::TEXT_SM))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::DANGER))
                    .child(SharedString::from(title)),
            )
            .child(
                div()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(SharedString::from(text)),
            )
            .child(
                div()
                    .flex()
                    .gap(size(theme::SPACE_8))
                    .child(
                        btn("reconnect", "Reconnect", true)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.agents.update(cx, |a, cx| {
                                    if let Some(s) = a.session_mut(&reconnect) {
                                        s.mcp.notice_reconnect = true;
                                    }
                                    let actions = servers
                                        .iter()
                                        .map(|n| McpAction::Reconnect(Some(n.clone())))
                                        .collect();
                                    a.mcp_run(&reconnect, actions, cx);
                                });
                            }))
                            .test_support(),
                    )
                    .child(
                        btn("output", "Output", false)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.open_mcp_settings(
                                    &output,
                                    out_name.as_deref(),
                                    Open::Output,
                                    cx,
                                );
                            }))
                            .test_support(),
                    )
                    .child(
                        btn("settings", "Settings", false)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.open_mcp_settings(
                                    &settings,
                                    set_name.as_deref(),
                                    Open::Settings,
                                    cx,
                                );
                            }))
                            .test_support(),
                    )
                    .child(div().flex_1())
                    .child(
                        btn("dismiss", "Dismiss", false)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.agents.update(cx, |a, cx| {
                                    if let Some(s) = a.session_mut(&dismiss) {
                                        s.mcp.notices.remove(0);
                                    }
                                    cx.notify();
                                });
                            }))
                            .test_support(),
                    ),
            )
            .test_support(),
    )
}

fn error_tail(notice: &coris_agent::mcp::session::McpNotice) -> String {
    notice
        .error
        .as_deref()
        .map_or(String::new(), |e| format!(" {e}"))
}

impl Shell {
    /// Picks the row `ix` (the highlighted one when `None`) of the slash
    /// menu typed with "/mcp"; false when that menu is not the one open.
    pub(crate) fn pick_mcp_slash(
        &mut self,
        id: &SessionId,
        ix: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let picked = {
            let a = self.agents.read(cx);
            a.session(id)
                .filter(|s| s.menu == Some(ComposerMenu::Commands))
                .and_then(|s| {
                    let text = crate::composer::skill_text(&s.composer, cx);
                    let row = a
                        .mcp_slash_rows(id, &text)?
                        .get(ix.unwrap_or(s.command_pick))?
                        .clone();
                    Some((s.composer.clone(), row))
                })
        };
        let Some((composer, row)) = picked else {
            return false;
        };
        composer.update(cx, |c, cx| c.set_value("", window, cx));
        match row {
            SlashRow::Settings => self.open_mcp_settings(id, None, Open::Settings, cx),
            SlashRow::Open => self.agents.update(cx, |a, cx| {
                a.open_mcp(id, McpPage::List, window, cx);
            }),
            SlashRow::ReconnectAll => self.agents.update(cx, |a, cx| {
                a.open_mcp(id, McpPage::List, window, cx);
                a.mcp_act(id, McpAction::Reconnect(None), cx);
            }),
            SlashRow::Server(name) => self.agents.update(cx, |a, cx| {
                a.open_mcp(id, McpPage::Server(name), window, cx);
            }),
        }
        true
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use coris_agent::testing::{FakeMcp, Script, Step};
    use coris_agent::{Entry, SessionId};
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use crate::agent_sessions::window_tests::{
        agents, entries, focus_composer, index_of, open_with, selected, send, start, wait_idle,
        wait_until,
    };
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{click, label, present, with};

    const AUTH: &str = "https://auth.example.com/start";

    /// Claude Code with `/mcp`: `docs` connected, `linear` waiting for
    /// sign-in, both from `.mcp.json`.
    fn live_script() -> Script {
        let mut script = Script::new()
            .on_prompt("*", vec![Step::say("", &["ok"])])
            .mcp_live(vec![
                FakeMcp::new("docs", "connected", "project").tools(&["search"]),
                FakeMcp::new("linear", "needs-auth", "project")
                    .tools(&["list_issues", "create_issue"])
                    .auth_url(AUTH),
            ]);
        script.before_new = vec![Step::Commands(vec![(
            "mcp".into(),
            "Manage MCP servers".into(),
            None,
        )])];
        script
    }

    /// A session of `script`, idle with its commands, before any message.
    fn idle(cx: &mut TestAppContext, script: Script) -> (Opened, SessionId) {
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        wait_until(cx, "the commands", |cx| {
            present(cx, o.window, "composer-commands")
        });
        (o, id)
    }

    fn type_in(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let id = selected(cx, o);
        focus_composer(cx, o, &id);
        let text = text.to_owned();
        with(cx, o.window, |w, cx| w.input(&text, cx));
        cx.run_until_parked();
    }

    pub(crate) fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
        let key = key.to_owned();
        with(cx, o.window, |w, cx| w.press(&key, cx));
        cx.run_until_parked();
    }

    /// "/mcp" typed and the servers listed.
    fn slash_mcp(cx: &mut TestAppContext, o: &Opened) {
        type_in(cx, o, "/mcp");
        wait_until(cx, "the servers", |cx| {
            present(cx, o.window, "mcp-slash-server-0")
        });
    }

    fn prompts(log: &Script) -> Vec<String> {
        log.calls()
            .into_iter()
            .filter_map(|c| c.strip_prefix("session/prompt:").map(str::to_owned))
            .collect()
    }

    fn live<T>(
        cx: &mut TestAppContext,
        o: &Opened,
        id: &SessionId,
        f: impl FnOnce(&super::McpLive) -> T,
    ) -> T {
        let sessions = agents(cx, o);
        cx.update(|cx| f(&sessions.read(cx).session(id).unwrap().mcp))
    }

    #[gpui_kit::test]
    fn typing_mcp_lists_the_commands_customize_and_the_servers(cx: &mut TestAppContext) {
        let (o, _) = idle(cx, live_script());
        slash_mcp(cx, &o);
        for row in [
            "mcp-slash-0",
            "mcp-slash-1",
            "mcp-slash-settings",
            "mcp-slash-server-1",
        ] {
            assert!(present(cx, o.window, row), "{row}");
        }
    }

    #[gpui_kit::test]
    fn enter_on_mcp_opens_the_popover_and_sends_nothing(cx: &mut TestAppContext) {
        let script = live_script();
        let log = script.clone();
        let (o, id) = idle(cx, script);
        slash_mcp(cx, &o);
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "mcp-popover"));
        let sessions = agents(cx, &o);
        let composer = cx.update(|cx| {
            let composer = sessions.read(cx).session(&id).unwrap().composer.clone();
            composer.read(cx).value().to_string()
        });
        assert_eq!(composer, "");
        assert!(
            prompts(&log).iter().all(|p| p == "/mcp"),
            "{:?}",
            log.calls()
        );
        assert!(
            entries(cx, &o, &id).is_empty(),
            "nothing in the conversation"
        );
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "mcp-popover"));
    }

    #[gpui_kit::test]
    fn a_server_row_opens_its_page_and_escape_goes_back_then_closes(cx: &mut TestAppContext) {
        let (o, id) = idle(cx, live_script());
        slash_mcp(cx, &o);
        click(cx, o.window, "mcp-slash-server-1");
        assert_eq!(
            live(cx, &o, &id, |m| m.page.clone()),
            super::McpPage::Server("linear".into())
        );
        press(cx, &o, "escape");
        assert_eq!(live(cx, &o, &id, |m| m.page.clone()), super::McpPage::List);
        assert!(present(cx, o.window, "mcp-popover"));
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "mcp-popover"));
    }

    /// Over version 2 of the protocol (`073`) no turn tells the servers:
    /// the popover's own read does, with the number of tools only.
    #[gpui_kit::test]
    fn without_an_init_the_answer_is_the_list(cx: &mut TestAppContext) {
        use coris_agent::SessionState;
        use coris_agent::mcp::session::{LiveStatus, McpAction};
        let mut script = live_script();
        script.v2 = true;
        let (o, id) = idle(cx, script);
        slash_mcp(cx, &o);
        press(cx, &o, "enter");
        wait_until(cx, "the read", |cx| {
            let sessions = agents(cx, &o);
            let running = cx.update(|cx| {
                sessions.read(cx).session(&id).unwrap().info.state != SessionState::Idle
            });
            assert!(!running, "a read is no turn");
            live(cx, &o, &id, |m| !m.reading && m.servers.len() == 2)
        });
        let rows = live(cx, &o, &id, |m| m.servers.clone());
        let docs = rows.iter().find(|s| s.name == "docs").unwrap();
        assert_eq!((docs.tool_count, docs.tools.len()), (1, 0));
        let linear = rows.iter().find(|s| s.name == "linear").unwrap();
        assert_eq!(linear.status, LiveStatus::NeedsSignIn);
        // A later read replaces it.
        let sessions = agents(cx, &o);
        cx.update(|cx| {
            sessions.update(cx, |a, cx| {
                a.mcp_act(&id, McpAction::Disable("docs".into()), cx)
            })
        });
        wait_until(cx, "off", |cx| {
            live(cx, &o, &id, |m| {
                m.servers
                    .iter()
                    .any(|s| s.name == "docs" && s.status == LiveStatus::Off)
            })
        });
    }

    #[gpui_kit::test]
    fn customize_opens_settings_on_the_mcp_servers(cx: &mut TestAppContext) {
        let (o, _) = idle(cx, live_script());
        type_in(cx, &o, "/mcp");
        click(cx, o.window, "mcp-slash-settings");
        let section = cx.update(|cx| o.shell.read(cx).settings_section);
        assert_eq!(section, crate::settings_view::SettingsSection::McpServers);
        assert!(!present(cx, o.window, "mcp-popover"));
    }

    #[gpui_kit::test]
    fn turn_off_runs_its_hidden_command_then_reads_again(cx: &mut TestAppContext) {
        let script = live_script();
        let log = script.clone();
        let (o, id) = idle(cx, script);
        slash_mcp(cx, &o);
        click(cx, o.window, "mcp-slash-server-0");
        click(cx, o.window, "mcp-turn-off");
        wait_until(cx, "the read after it", |_| {
            let p = prompts(&log);
            p.iter()
                .position(|p| p == "/mcp disable docs")
                .is_some_and(|at| p[at..].iter().any(|p| p == "/mcp"))
        });
        assert_eq!(log.mcp_status("docs").unwrap().status, "disabled");
        assert!(
            entries(cx, &o, &id).is_empty(),
            "nothing in the conversation"
        );
        assert!(!o.proj().join(".coris").exists(), "no settings written");
    }

    /// `/mcp reconnect` from the menu runs after the read that opening the
    /// popover starts, not after the next turn.
    #[gpui_kit::test]
    fn reconnect_all_from_the_menu_runs_at_once(cx: &mut TestAppContext) {
        let script = live_script();
        let log = script.clone();
        let (o, _) = idle(cx, script);
        slash_mcp(cx, &o);
        click(cx, o.window, "mcp-slash-1");
        assert!(present(cx, o.window, "mcp-popover"));
        wait_until(cx, "the reconnect", |_| {
            prompts(&log).iter().any(|p| p == "/mcp reconnect")
        });
    }

    #[gpui_kit::test]
    fn an_action_during_a_turn_waits_for_its_end(cx: &mut TestAppContext) {
        let script =
            live_script().on_prompt("work", vec![Step::Sleep(400), Step::say("", &["done"])]);
        let log = script.clone();
        let (o, id) = idle(cx, script);
        send(cx, &o, &id, "work");
        let sessions = agents(cx, &o);
        cx.update(|cx| {
            sessions.update(cx, |a, cx| {
                a.mcp_act(&id, super::McpAction::Reconnect(Some("docs".into())), cx)
            })
        });
        assert!(
            !prompts(&log)
                .iter()
                .any(|p| p.starts_with("/mcp reconnect"))
        );
        wait_until(cx, "the queued command", |_| {
            prompts(&log).iter().any(|p| p == "/mcp reconnect docs")
        });
    }

    /// Sign in on `linear`'s page, up to the browser.
    fn sign_in(cx: &mut TestAppContext, script: Script) -> (Opened, SessionId) {
        let (o, id) = idle(cx, script);
        slash_mcp(cx, &o);
        click(cx, o.window, "mcp-slash-server-1");
        click(cx, o.window, "mcp-sign-in");
        wait_until(cx, "the address", |cx| {
            present(cx, o.window, "mcp-sign-in-url")
        });
        (o, id)
    }

    #[gpui_kit::test]
    fn sign_in_opens_the_page_and_ends_connected(cx: &mut TestAppContext) {
        let script = live_script();
        let log = script.clone();
        let (o, id) = sign_in(cx, script);
        assert_eq!(cx.opened_url().as_deref(), Some(AUTH));
        let at = index_of(cx, &o, &id, |e| matches!(e, Entry::Question(_)));
        assert!(
            !present(cx, o.window, &format!("question-open-{at}")),
            "no card"
        );
        log.finish_sign_in("linear");
        // Seen once on CI and never here: on a timeout, say where it stood.
        let start = std::time::Instant::now();
        while !live(cx, &o, &id, |m| m.toast.is_some()) {
            cx.run_until_parked();
            if start.elapsed() > std::time::Duration::from_secs(10) {
                let state = live(cx, &o, &id, |m| {
                    let servers: Vec<_> = m.servers.iter().map(|s| (&s.name, &s.status)).collect();
                    format!(
                        "signing {:?}, announce {:?}, reading {}, read_waits {}, failed {}, \
                         queue {:?}, servers {servers:?}",
                        m.signing, m.announce, m.reading, m.read_waits, m.failed, m.queue
                    )
                });
                panic!("no toast: {state}; agent calls {:?}", log.calls());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            live(cx, &o, &id, |m| m.toast.clone()).as_deref(),
            Some("Signed in to linear \u{b7} 2 tools ready")
        );
    }

    /// The answer of the read after a sign-in can arrive before the
    /// `system/init` of that turn: the read still sees the server waiting,
    /// and the init that says it connected shows the toast.
    #[gpui_kit::test]
    fn the_toast_follows_an_init_that_comes_after_the_read(cx: &mut TestAppContext) {
        let (o, id) = sign_in(cx, live_script());
        let sessions = agents(cx, &o);
        let mut init = cx.update(|cx| {
            sessions.update(cx, |a, _| {
                let s = a.session_mut(&id).unwrap();
                s.mcp.signing = None;
                s.mcp.announce = Some("linear".into());
                // The read's answer, with `linear` still waiting.
                s.mcp.say_what_changed();
                s.mcp.init.clone().unwrap()
            })
        });
        assert!(live(cx, &o, &id, |m| m.toast.is_none() && m.announce.is_some()));
        for server in &mut init.servers {
            if server.name == "linear" {
                server.status = coris_agent::mcp::session::LiveStatus::Connected;
            }
        }
        for tool in ["mcp__linear__list_issues", "mcp__linear__create_issue"] {
            if !init.tools.iter().any(|t| t == tool) {
                init.tools.push(tool.into());
            }
        }
        cx.update(|cx| sessions.update(cx, |a, cx| a.mcp_init(&id, init, cx)));
        assert_eq!(
            live(cx, &o, &id, |m| m.toast.clone()).as_deref(),
            Some("Signed in to linear \u{b7} 2 tools ready")
        );
    }

    /// The page was accepted when it opened: Coris stops waiting, and the
    /// adapter gives up on its own after 10 minutes.
    #[gpui_kit::test]
    fn cancel_stops_waiting(cx: &mut TestAppContext) {
        let (o, id) = sign_in(cx, live_script());
        click(cx, o.window, "mcp-cancel");
        assert!(live(cx, &o, &id, |m| m.signing.is_none()));
        assert!(present(cx, o.window, "mcp-sign-in"));
    }

    #[gpui_kit::test]
    fn an_address_that_is_not_http_is_shown_and_not_opened(cx: &mut TestAppContext) {
        let mut script = live_script();
        script.mcp_live[1] = script.mcp_live[1].clone().auth_url("file:///etc/passwd");
        let _ = sign_in(cx, script);
        assert_eq!(cx.opened_url(), None);
    }

    /// The agent asks to sign in without the popover: the card (US4).
    fn asked(cx: &mut TestAppContext) -> (Opened, Script, usize) {
        let script = live_script().on_prompt(
            "go",
            vec![Step::SignIn {
                server: "linear".into(),
                url: AUTH.into(),
            }],
        );
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_until(cx, "the card", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Question(_)))
        });
        let at = index_of(cx, &o, &id, |e| matches!(e, Entry::Question(_)));
        (o, log, at)
    }

    #[gpui_kit::test]
    fn an_unasked_sign_in_is_a_card_that_opens_on_click(cx: &mut TestAppContext) {
        let (o, log, at) = asked(cx);
        assert_eq!(cx.opened_url(), None, "nothing opens by itself");
        click(cx, o.window, &format!("question-open-{at}"));
        assert_eq!(cx.opened_url().as_deref(), Some(AUTH));
        wait_until(cx, "accepted", |_| {
            log.calls().iter().any(|c| c == "signin:linear:accepted")
        });
    }

    #[gpui_kit::test]
    fn not_now_declines_the_sign_in(cx: &mut TestAppContext) {
        let (o, log, at) = asked(cx);
        click(cx, o.window, &format!("question-decline-{at}"));
        wait_until(cx, "declined", |_| {
            log.calls().iter().any(|c| c == "signin:linear:declined")
        });
        assert_eq!(cx.opened_url(), None);
    }

    /// The adapter's agent message that tells servers failed (R5).
    fn failed(servers: &[&str]) -> Step {
        let text = format!(
            "\n\n> **MCP server \"{}\" failed to start:** Its tools are unavailable in this session. refused\n\n",
            servers[0]
        );
        Step::Notify(serde_json::json!({
            "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": text },
            "_meta": { "claudeCode": { "kind": "mcpServerStatus", "servers": servers, "status": "failed" } },
        }))
    }

    #[gpui_kit::test]
    fn a_failure_notice_is_a_card_whose_reconnect_runs_hidden(cx: &mut TestAppContext) {
        let mut script =
            live_script().on_prompt("go", vec![failed(&["pg"]), Step::say("a1", &["ok"])]);
        script.mcp_live = vec![FakeMcp::new("pg", "failed", "project").error("refused")];
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_until(cx, "the notice", |cx| present(cx, o.window, "mcp-notice"));
        wait_idle(cx, &o, &id);
        let said = entries(cx, &o, &id)
            .iter()
            .any(|e| matches!(e, Entry::Agent { text, .. } if text.contains("failed to start")));
        assert!(!said, "the notice is not conversation text");
        click(cx, o.window, "mcp-notice-reconnect");
        wait_until(cx, "the command", |_| {
            prompts(&log).iter().any(|p| p == "/mcp reconnect pg")
        });
    }

    #[gpui_kit::test]
    fn two_servers_in_one_notice_are_one_card(cx: &mut TestAppContext) {
        let o = open_with(
            cx,
            live_script().on_prompt("go", vec![failed(&["a", "b"]), Step::say("a1", &["ok"])]),
            "",
            |_| {},
        );
        let id = start(cx, &o, "go");
        wait_until(cx, "the notice", |cx| present(cx, o.window, "mcp-notice"));
        assert_eq!(live(cx, &o, &id, |m| m.notices.len()), 1);
    }

    #[gpui_kit::test]
    fn an_agent_without_mcp_has_no_slash_commands_for_it(cx: &mut TestAppContext) {
        let mut script = live_script();
        script.before_new = vec![Step::Commands(vec![(
            "review".into(),
            "Review the changes".into(),
            None,
        )])];
        let log = script.clone();
        let (o, _) = idle(cx, script);
        type_in(cx, &o, "/mcp");
        assert!(present(cx, o.window, "mcp-slash-settings"));
        assert!(!present(cx, o.window, "mcp-slash-0"), "no /mcp command");
        assert!(prompts(&log).is_empty(), "nothing is asked of it");
    }

    /// As in VS Code, the servers show before any message: "/mcp" alone
    /// in the draft starts the session without one and opens the popover.
    #[gpui_kit::test]
    fn mcp_alone_in_the_draft_opens_the_popover(cx: &mut TestAppContext) {
        let script = live_script();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "/mcp");
        wait_until(cx, "the servers", |cx| present(cx, o.window, "mcp-row-0"));
        assert!(
            entries(cx, &o, &id).is_empty(),
            "nothing in the conversation"
        );
        assert!(
            prompts(&log).iter().all(|p| p == "/mcp"),
            "{:?}",
            log.calls()
        );
    }

    /// Each state's page offers its own actions (US2.1); "Off in
    /// Settings" comes from the settings, not from the agent.
    #[gpui_kit::test]
    fn each_state_has_its_actions(cx: &mut TestAppContext) {
        let mut script = live_script();
        script.mcp_live = vec![
            FakeMcp::new("a-ok", "connected", "project").tools(&["x"]),
            FakeMcp::new("b-auth", "needs-auth", "user"),
            FakeMcp::new("c-bad", "failed", "project").error("ENOENT: posix_spawn"),
            FakeMcp::new("d-off", "disabled", "project"),
        ];
        let (o, id) = idle(cx, script);
        let folder = cx.update(|cx| o.shell.read(cx).workspace.projects[0].root.clone());
        let sessions = agents(cx, &o);
        cx.update(|cx| {
            sessions.update(cx, |a, _| {
                let off = super::KnownServer {
                    name: "e-set".into(),
                    group: "User".into(),
                    enabled: false,
                    transport: "stdio",
                    target: "e-set-mcp".into(),
                };
                a.set_mcp_known([(folder, vec![off])].into(), Vec::new());
            })
        });
        slash_mcp(cx, &o);
        press(cx, &o, "enter");
        wait_until(cx, "the rows", |cx| present(cx, o.window, "mcp-row-4"));
        let open = |cx: &mut TestAppContext, name: &str| {
            let page = super::McpPage::Server(name.into());
            cx.update(|cx| {
                sessions.update(cx, |a, cx| {
                    a.session_mut(&id).unwrap().mcp.page = page;
                    cx.notify();
                })
            });
            cx.run_until_parked();
        };
        for (name, there, not) in [
            (
                "a-ok",
                &["mcp-reconnect", "mcp-turn-off", "mcp-settings"][..],
                &["mcp-sign-in"][..],
            ),
            ("b-auth", &["mcp-sign-in"], &["mcp-turn-off"]),
            ("c-bad", &["mcp-reconnect", "mcp-output"], &["mcp-turn-off"]),
            ("d-off", &["mcp-turn-on"], &["mcp-reconnect"]),
            (
                "e-set",
                &["mcp-turn-on-settings"],
                &["mcp-turn-on", "mcp-settings"],
            ),
        ] {
            open(cx, name);
            for b in there {
                assert!(present(cx, o.window, b), "{name}: {b}");
            }
            for b in not {
                assert!(!present(cx, o.window, b), "{name}: no {b}");
            }
        }
        // The error comes back from the Markdown unescaped (`posix\_spawn`).
        let error = live(cx, &o, &id, |m| {
            m.servers
                .iter()
                .find(|s| s.name == "c-bad")
                .unwrap()
                .error
                .clone()
        });
        assert_eq!(error.as_deref(), Some("ENOENT: posix_spawn"));

        // While a reconnect runs, its server says so instead of its error
        // (US2.2, US1.7).
        cx.update(|cx| {
            sessions.update(cx, |a, _| {
                a.session_mut(&id)
                    .unwrap()
                    .mcp
                    .reconnecting
                    .insert("c-bad".into());
            })
        });
        open(cx, "c-bad");
        assert!(present(cx, o.window, "mcp-reconnecting"));
        assert!(present(cx, o.window, "mcp-output"));
        assert!(!present(cx, o.window, "mcp-reconnect"));
        cx.update(|cx| {
            sessions.update(cx, |a, cx| {
                a.session_mut(&id).unwrap().mcp.page = super::McpPage::List;
                cx.notify();
            })
        });
        cx.run_until_parked();
        let rows = cx.update(|cx| sessions.read(cx).mcp_rows(&id));
        let row = |name: &str| rows.iter().position(|r| r.server.name == name).unwrap();
        for (name, status) in [("b-auth", "Needs sign-in"), ("c-bad", "Connecting\u{2026}")] {
            assert_eq!(
                label(cx, o.window, &format!("mcp-row-{}", row(name))),
                format!("{name} \u{b7} {status}")
            );
        }
    }

    /// A server Coris passed that Claude Code also loads itself is one
    /// row, under Coris's level, marked as such.
    #[gpui_kit::test]
    fn a_server_also_loaded_by_claude_code_is_listed_once(cx: &mut TestAppContext) {
        let mut script = live_script();
        script.mcp_live = vec![FakeMcp::new("shared", "connected", "project")];
        let (o, id) = idle(cx, script);
        let sessions = agents(cx, &o);
        cx.update(|cx| {
            sessions.update(cx, |a, _| {
                a.session_mut(&id)
                    .unwrap()
                    .info
                    .mcp
                    .push(coris_agent::mcp::SessionServer {
                        name: "shared".into(),
                        fingerprint: String::new(),
                    });
            })
        });
        slash_mcp(cx, &o);
        assert!(!present(cx, o.window, "mcp-slash-server-1"), "one row");
        click(cx, o.window, "mcp-slash-server-0");
        assert!(present(cx, o.window, "mcp-also-claude"));
    }

    /// Sets a field of Add server's form.
    pub(crate) fn fill(
        cx: &mut TestAppContext,
        o: &Opened,
        id: &SessionId,
        name: &str,
        value: &str,
    ) {
        let form = live(cx, o, id, |l| {
            let f = l.add.as_ref().unwrap();
            (f.name.clone(), f.value.clone())
        });
        let (name, value) = (name.to_owned(), value.to_owned());
        with(cx, o.window, move |w, cx| {
            form.0.update(cx, |i, cx| i.set_value(name, w, cx));
            form.1.update(cx, |i, cx| i.set_value(value, w, cx));
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn add_server_in_the_popover_saves_trusts_and_lists_it_as_added(cx: &mut TestAppContext) {
        let script = live_script();
        let log = script.clone();
        let (o, id) = idle(cx, script);
        let probed = crate::mcp_view::tests::fake(&o, cx, false);
        slash_mcp(cx, &o);
        press(cx, &o, "enter");
        click(cx, o.window, "mcp-add");
        assert_eq!(label(cx, o.window, "mcp-add-submit"), "Trust and add");
        click(cx, o.window, "mcp-add-http");
        assert_eq!(label(cx, o.window, "mcp-add-submit"), "Add");
        click(cx, o.window, "mcp-add-command");

        click(cx, o.window, "mcp-add-submit");
        assert_eq!(label(cx, o.window, "mcp-add-error"), "Enter a command.");
        fill(cx, &o, &id, "bad name", "npx -y @acme/docs-mcp");
        click(cx, o.window, "mcp-add-submit");
        assert_eq!(
            label(cx, o.window, "mcp-add-error"),
            coris_agent::mcp::NAME_RULE
        );
        fill(cx, &o, &id, "docs-search", "npx -y @acme/docs-mcp");
        click(cx, o.window, "mcp-add-submit");

        let user = o.dir.path().join("user").join("settings.json");
        let written = std::fs::read_to_string(user).unwrap();
        assert!(
            written.contains("docs-search") && written.contains("@acme/docs-mcp"),
            "{written}"
        );
        assert_eq!(probed.lock().unwrap().as_slice(), ["docs-search"]);
        assert!(!present(cx, o.window, "mcp-add-submit"));
        let sessions = agents(cx, &o);
        let rows = cx.update(|cx| sessions.read(cx).mcp_rows(&id));
        let row = rows
            .iter()
            .position(|r| r.server.name == "docs-search")
            .unwrap();
        assert!(rows[row].added);
        assert!(
            label(cx, o.window, &format!("mcp-row-{row}")).contains("Added \u{b7} reload to use")
        );
        assert!(
            label(cx, o.window, "mcp-footer")
                .contains("docs-search added \u{b7} reload the session to use it")
        );
        // The agent was only read, not told.
        assert!(
            prompts(&log).iter().all(|p| p == "/mcp"),
            "{:?}",
            log.calls()
        );
    }
}
