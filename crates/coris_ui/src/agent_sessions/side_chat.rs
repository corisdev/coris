//! Side chats (`029`): a read-only fork of a session, asked beside it.
//!
//! The fork, its mode and the read-only rule live in `coris_agent`
//! (`AgentProcess::fork_side`, `close_side`, `set_read_only`); this module
//! keeps each side chat's view apart from the session list (research R2)
//! and forwards the user's actions.

use coris_agent::{
    Entry, OutgoingMessage, SendState, SessionEvent, SessionId, SessionState, SideMode,
};
use gpui_kit::component::input::TextareaState;
use gpui_kit::{Context, Entity, FollowMode, Window};

use super::{AgentSessions, SessionView};
use crate::theme;

/// A hidden read-only fork asked to resolve a merge (`032` US5, R10): never
/// shown, closed and deleted once it answers.
pub struct Resolver {
    pub(super) main: SessionId,
    pub(super) view: SessionView,
    /// The merge tab that asked.
    tag: u64,
    /// The prompt, while the main session is being reopened.
    pending: Option<OutgoingMessage>,
    forked: bool,
}

/// A side chat: its view and what the panel needs besides (data-model.md).
pub struct SideChat {
    pub view: SessionView,
    /// When the fork was made, in Unix milliseconds; `None` before the
    /// first question.
    pub forked_at: Option<u64>,
    /// The first question, while the main session is being reopened.
    pending: Option<OutgoingMessage>,
    pub width: f32,
}

impl AgentSessions {
    /// Whether `main` offers a side chat: its agent forks and some mode of
    /// it asks before acting (`029` FR-001, Clarifications 2026-12-14).
    pub fn offers_side_chat(&self, main: &SessionId) -> bool {
        self.sessions.iter().any(|s| {
            s.info.id == *main
                && s.info.run_mode == coris_agent::RunMode::Chat
                && !s.info.read_only
                && s.info.caps.fork
                && s.info.modes.side_mode() != SideMode::Unavailable
        })
    }

    pub fn side_chat(&self, main: &SessionId) -> Option<&SideChat> {
        self.side.get(main)
    }

    /// The session or side chat whose composer is `composer`.
    pub fn by_composer(&self, composer: &Entity<TextareaState>) -> Option<&SessionView> {
        self.sessions
            .iter()
            .chain(self.side.values().map(|s| &s.view))
            .find(|s| s.composer == *composer)
    }

    /// A side chat or a merge resolver: out of alerts and saving.
    pub(super) fn is_side(&self, id: &SessionId) -> bool {
        self.side.values().any(|s| s.view.info.id == *id) || self.resolvers.contains_key(id)
    }

    /// The main session of the side chat `id`.
    pub fn main_of(&self, id: &SessionId) -> Option<SessionId> {
        self.side
            .iter()
            .find(|(_, s)| s.view.info.id == *id)
            .map(|(main, _)| main.clone())
    }

    /// Opens `main`'s side chat, or adds to the one open: `quote` joins its
    /// draft (US1.1, US1.8). Returns the side chat's id.
    pub fn open_side_chat(
        &mut self,
        main: &SessionId,
        composer: impl FnOnce() -> Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) -> Option<SessionId> {
        if !self.offers_side_chat(main) {
            return None;
        }
        if !self.side.contains_key(main) {
            let source = self.session(main)?;
            let mut info = source.info.clone();
            info.id = SessionId::new();
            info.title = "Side chat".into();
            info.title_set_by_user = false;
            info.state = SessionState::Idle;
            info.connected = false;
            info.agent_session_id = None;
            info.closed = false;
            info.done = false;
            info.queue = Default::default();
            info.changes = Default::default();
            info.usage = Default::default();
            let view = SessionView::new(info, Vec::new(), composer());
            self.side.insert(
                main.clone(),
                SideChat {
                    view,
                    forked_at: None,
                    pending: None,
                    width: theme::SIDE_CHAT_WIDTH,
                },
            );
        }
        let id = self.side.get(main)?.view.info.id.clone();
        cx.notify();
        Some(id)
    }

    /// The first question of a side chat makes the fork (`029` FR-005, R1):
    /// shown at once as sending, sent once the fork is open. A main session
    /// not open with its agent is reopened first (R11). Returns false when
    /// `id` is not a side chat waiting for its fork.
    pub(super) fn send_first_side(
        &mut self,
        id: &SessionId,
        message: OutgoingMessage,
        cx: &mut Context<Self>,
    ) -> Result<bool, String> {
        let Some(main) = self.main_of(id) else {
            return Ok(false);
        };
        let side = &self.side[&main];
        // Forked: an ordinary send. A fork that failed is made again.
        let failed = side.view.info.agent_session_id.is_none()
            && matches!(side.view.info.state, SessionState::Failed { .. });
        if side.forked_at.is_some() && !failed {
            return Ok(false);
        }
        let Some(message) = self.hold(id, message, cx) else {
            return Ok(true);
        };
        let main_open = self.session(&main).is_some_and(|s| {
            s.info.connected && !s.info.state.is_ended() && s.info.agent_session_id.is_some()
        });
        let side = self.side.get_mut(&main).expect("looked up above");
        side.view.push_local(Entry::User {
            message: message.clone(),
            state: SendState::Sending,
            at: coris_agent::now_millis(),
            message_id: None,
            fork_cursor: None,
            rewind_cursor: None,
            checkpoint: None,
            steered: false,
            remote: false,
        });
        side.view.list.set_follow_mode(FollowMode::Tail);
        side.view.info.state = SessionState::Starting;
        if main_open {
            self.fork_side(&main, message);
        } else {
            side.pending = Some(message);
            self.reconnect(&main, false, cx)?;
        }
        cx.notify();
        Ok(true)
    }

    fn fork_side(&mut self, main: &SessionId, message: OutgoingMessage) {
        let Some(source) = self.sessions.iter().find(|s| s.info.id == *main) else {
            return;
        };
        let mode = match source.info.modes.side_mode() {
            SideMode::Set(mode) => Some(mode),
            SideMode::Keep | SideMode::Unavailable => None,
        };
        let agent = source.info.agent_id.clone();
        let Some(side) = self.side.get_mut(main) else {
            return;
        };
        side.forked_at = Some(coris_agent::now_millis());
        side.view.info.connected = true;
        let id = side.view.info.id.clone();
        let workdir = side.view.info.workdir.dir().to_path_buf();
        self.send_mcp(&id);
        let Some((process, _)) = self.processes.get(&agent) else {
            return;
        };
        process.fork_side(main, id.clone(), workdir, mode);
        process.prompt(&id, message);
        if let Some(view) = self.session(&id) {
            self.send_policy(&view.info);
        }
    }

    /// Retry after a failed fork: the question goes to a new fork.
    pub(super) fn fork_side_again(&mut self, main: &SessionId, message: OutgoingMessage) {
        if let Some(side) = self.side.get_mut(main) {
            side.view.info.state = SessionState::Starting;
        }
        self.fork_side(main, message);
    }

    /// A main session reopened for its side chat's first question forks it
    /// once idle (R11). Never consumes the event.
    pub(super) fn side_event(&mut self, id: &SessionId, event: &SessionEvent) -> bool {
        if matches!(event, SessionEvent::State(SessionState::Idle)) {
            if let Some(message) = self.side.get_mut(id).and_then(|s| s.pending.take()) {
                self.fork_side(id, message);
            }
            let waiting: Vec<SessionId> = self
                .resolvers
                .iter()
                .filter(|(_, r)| r.main == *id && r.pending.is_some())
                .map(|(fork, _)| fork.clone())
                .collect();
            for fork in waiting {
                self.fork_resolver(&fork);
            }
        }
        false
    }

    /// Whether the side chat has an answer, so closing it asks first.
    pub fn side_has_answers(&self, main: &SessionId) -> bool {
        self.side.get(main).is_some_and(|s| {
            s.view
                .conversation
                .entries()
                .iter()
                .any(|e| matches!(e, Entry::Agent { .. }))
        })
    }

    /// Insert: the side chat's answer at `ix` joins the main session's draft
    /// as a quote; nothing is sent (`029` US2, FR-002).
    /// The side chat answer at `ix`, as markdown, for Insert (`029` US2.2).
    pub fn side_answer_text(&self, main: &SessionId, ix: usize) -> Option<String> {
        self.side.get(main).and_then(|s| {
            s.view
                .conversation
                .entries()
                .get(ix)
                .and_then(coris_agent::entry_markdown)
        })
    }

    /// Closes `main`'s side chat: its fork is cancelled, closed and deleted
    /// with the agent and kept out of the history (`029` FR-006, R5, R6).
    pub fn close_side_chat(&mut self, main: &SessionId, cx: &mut Context<Self>) {
        let Some(side) = self.side.remove(main) else {
            return;
        };
        let info = side.view.info;
        if side.forked_at.is_some()
            && let Some((process, _)) = self.processes.get(&info.agent_id)
        {
            process.close_side(&info.id);
        }
        if let Some(acp) = info.agent_session_id {
            self.hidden_forks.insert(acp);
        }
        cx.notify();
    }

    /// Keep as a session: the fork joins the list as an ordinary session
    /// under the same folder, writable, in the main session's mode (`029`
    /// US3.3, US3.4, R7). The main stays selected.
    pub fn keep_side_chat(&mut self, main: &SessionId, cx: &mut Context<Self>) {
        // Nothing to keep before the fork exists.
        if self
            .side
            .get(main)
            .is_none_or(|s| s.view.info.agent_session_id.is_none())
        {
            return;
        }
        let Some(side) = self.side.remove(main) else {
            return;
        };
        let mut view = side.view;
        let question = view.conversation.entries().iter().find_map(|e| match e {
            Entry::User { message, .. } => Some(message.text.clone()),
            _ => None,
        });
        let first = question
            .as_deref()
            .and_then(|q| q.lines().find(|l| !l.trim().is_empty()))
            .unwrap_or("")
            .trim();
        view.info.title = format!("Side: {first}");
        view.info.title_set_by_user = true;
        let id = view.info.id.clone();
        let agent = view.info.agent_id.clone();
        let mode = self
            .session(main)
            .and_then(|s| s.info.modes.current.clone());
        self.sessions.push(view);
        self.dirty.insert(id.clone());
        if let Some((process, _)) = self.processes.get(&agent) {
            process.set_read_only(&id, false);
        }
        if let Some(mode) = mode {
            self.set_mode(&id, &mode, cx);
        }
        cx.notify();
    }

    /// Follows a drag of the panel's left border (`029` FR-008).
    pub fn resize_side_chat(&mut self, main: &SessionId, width: f32, cx: &mut Context<Self>) {
        if let Some(side) = self.side.get_mut(main) {
            side.width = width.clamp(theme::SIDE_CHAT_MIN_WIDTH, theme::SIDE_CHAT_MAX_WIDTH);
            cx.notify();
        }
    }

    /// Closes the side chats whose main session left: ended, closed,
    /// deleted, or every one at quit (`029` R10).
    pub(super) fn close_side_of(&mut self, main: &SessionId, cx: &mut Context<Self>) {
        if self.side.contains_key(main) {
            self.close_side_chat(main, cx);
        }
    }
}

impl AgentSessions {
    /// The session that would resolve a merge in `file` (US5.1): the most
    /// recent one whose worktree or folder holds it; or why none can.
    pub fn resolver_for(&self, file: &std::path::Path) -> Result<SessionId, &'static str> {
        let main = self
            .sessions
            .iter()
            .filter(|s| !s.info.closed && s.info.run_mode == coris_agent::RunMode::Chat)
            .filter(|s| file.starts_with(s.info.workdir.dir()) || file.starts_with(&s.info.folder))
            .max_by_key(|s| s.info.created_at)
            .ok_or("No agent session works in this folder")?;
        if !main.info.caps.fork {
            return Err("This session\u{2019}s agent cannot fork a session");
        }
        if main.info.modes.side_mode() == SideMode::Unavailable {
            return Err("This session\u{2019}s agent has no mode that asks before acting");
        }
        Ok(main.info.id.clone())
    }

    /// Asks the session of `file` to resolve a merge, in a hidden read-only
    /// fork (US5.1); its answer comes back as `Resolved { tag }`.
    pub fn resolve_with_agent(
        &mut self,
        file: &std::path::Path,
        prompt: String,
        tag: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let main = self.resolver_for(file).map_err(str::to_owned)?;
        let source = self.session(&main).ok_or("The session is gone")?;
        let mut info = source.info.clone();
        info.id = SessionId::new();
        info.title = "Resolve conflicts".into();
        info.state = SessionState::Starting;
        info.connected = false;
        info.agent_session_id = None;
        info.queue = Default::default();
        info.changes = Default::default();
        info.usage = Default::default();
        let main_open = source.info.connected
            && !source.info.state.is_ended()
            && source.info.agent_session_id.is_some();
        let composer = source.composer.clone();
        let id = info.id.clone();
        self.resolvers.insert(
            id.clone(),
            Resolver {
                main: main.clone(),
                view: SessionView::new(info, Vec::new(), composer),
                tag,
                pending: Some(OutgoingMessage::text(prompt)),
                forked: false,
            },
        );
        if main_open {
            self.fork_resolver(&id);
        } else {
            self.reconnect(&main, false, cx)?;
        }
        Ok(())
    }

    fn fork_resolver(&mut self, id: &SessionId) {
        let Some(resolver) = self.resolvers.get(id) else {
            return;
        };
        let Some(source) = self.session(&resolver.main) else {
            return;
        };
        let mode = match source.info.modes.side_mode() {
            SideMode::Set(mode) => Some(mode),
            SideMode::Keep | SideMode::Unavailable => None,
        };
        let agent = source.info.agent_id.clone();
        let main = resolver.main.clone();
        let workdir = resolver.view.info.workdir.dir().to_path_buf();
        let Some(resolver) = self.resolvers.get_mut(id) else {
            return;
        };
        let Some(message) = resolver.pending.take() else {
            return;
        };
        resolver.forked = true;
        resolver.view.info.connected = true;
        self.send_mcp(id);
        let Some((process, _)) = self.processes.get(&agent) else {
            return;
        };
        process.fork_side(&main, id.clone(), workdir, mode);
        process.prompt(id, message);
        if let Some(view) = self.session(id) {
            self.send_policy(&view.info);
        }
    }

    /// The end of a resolver's turn, or its failure: its answer goes back
    /// and the fork is closed and deleted. Consumes only those events.
    pub(super) fn resolver_event(
        &mut self,
        id: &SessionId,
        event: &SessionEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.resolvers.contains_key(id) {
            return false;
        }
        let reply = match event {
            SessionEvent::TurnEnded(_) => {
                let view = &self.resolvers[id].view;
                Ok(view
                    .conversation
                    .entries()
                    .iter()
                    .filter(|e| matches!(e, Entry::Agent { .. }))
                    .filter_map(coris_agent::entry_markdown)
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            SessionEvent::State(SessionState::Failed { .. }) => {
                Err("The agent could not answer".to_owned())
            }
            SessionEvent::State(state) if state.is_ended() => {
                Err("The agent stopped before answering".to_owned())
            }
            _ => return false,
        };
        let tag = self.resolvers[id].tag;
        self.end_resolver(id, cx);
        cx.emit(super::AgentSessionsEvent::Resolved { tag, reply });
        true
    }

    /// Stops the merge tab `tag`'s resolver, if one runs.
    pub fn cancel_resolve(&mut self, tag: u64, cx: &mut Context<Self>) {
        let ids: Vec<SessionId> = self
            .resolvers
            .iter()
            .filter(|(_, r)| r.tag == tag)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            self.end_resolver(&id, cx);
        }
    }

    fn end_resolver(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(resolver) = self.resolvers.remove(id) else {
            return;
        };
        let info = resolver.view.info;
        if resolver.forked
            && let Some((process, _)) = self.processes.get(&info.agent_id)
        {
            process.close_side(&info.id);
        }
        if let Some(acp) = info.agent_session_id {
            self.hidden_forks.insert(acp);
        }
        cx.notify();
    }
}

impl crate::Shell {
    /// Opens the side chat of `main` with `quote` in its draft and the focus
    /// in its composer (`029` US1.1, US1.2).
    pub(crate) fn open_side_chat(
        &mut self,
        main: &SessionId,
        quote: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(agent) = self
            .agents
            .read(cx)
            .session(main)
            .map(|s| s.info.agent_name.clone())
        else {
            return;
        };
        let composer = if self.agents.read(cx).side_chat(main).is_none() {
            let composer = self.new_composer(&agent, window, cx);
            composer.update(cx, |c, cx| {
                c.set_placeholder("Ask about this session", window, cx);
            });
            Some(composer)
        } else {
            None
        };
        let opened = self.agents.update(cx, |a, cx| {
            a.open_side_chat(main, || composer.expect("a new side chat"), cx)
        });
        if let Some(id) = opened {
            match quote {
                Some(text) => self.quote_into(&id, &text, window, cx),
                None => self.focus_main_composer(&id, window, cx),
            }
        }
        cx.notify();
    }

    /// × or Esc: asks once when the side chat has answers (`029` US3.1).
    pub(crate) fn request_close_side_chat(
        &mut self,
        main: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.agents.read(cx).side_has_answers(main) {
            self.agents.update(cx, |a, cx| a.close_side_chat(main, cx));
            self.focus_main_composer(main, window, cx);
            return;
        }
        let shell = cx.entity().downgrade();
        let main = main.clone();
        crate::dialog::destructive(
            crate::dialog::Destructive {
                typed: None,
                title: "Close the side chat?".into(),
                names: Vec::new(),
                consequence: "Its answers are deleted.".into(),
                confirm: "Close".into(),
                on_confirm: std::rc::Rc::new(move |window, cx| {
                    shell
                        .update(cx, |this, cx| {
                            this.agents.update(cx, |a, cx| a.close_side_chat(&main, cx));
                            this.focus_main_composer(&main, window, cx);
                        })
                        .ok();
                }),
            },
            window,
            cx,
        );
    }

    /// Insert on the side chat `side`'s answer at `ix` (`029` US2.2).
    pub(crate) fn insert_side_answer(
        &mut self,
        side: &SessionId,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(main) = self.agents.read(cx).main_of(side) else {
            return;
        };
        if let Some(text) = self.agents.read(cx).side_answer_text(&main, ix) {
            self.quote_into(&main, &text, window, cx);
        }
    }

    /// Insert as quote on a selection inside the side chat `side`.
    pub(crate) fn insert_side_text(
        &mut self,
        side: &SessionId,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(main) = self.agents.read(cx).main_of(side) else {
            return;
        };
        self.quote_into(&main, &text, window, cx);
    }

    /// Quote: `text` goes into the session's composer at the caret, as a
    /// block quote the reply is typed under (`037`).
    pub(crate) fn quote_into(
        &mut self,
        id: &SessionId,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self.agents.read(cx).session(id).map(|s| s.composer.clone()) else {
            return;
        };
        input.update(cx, |c, cx| {
            let value = c.value();
            let at = c.cursor().min(value.len());
            let quote = coris_agent::quote_insertion(text, &value[..at], &value[at..]);
            c.insert(quote, window, cx);
            c.focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn focus_main_composer(
        &mut self,
        main: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(input) = self
            .agents
            .read(cx)
            .session(main)
            .map(|s| s.composer.clone())
        {
            input.update(cx, |c, cx| c.focus(window, cx));
        }
    }
}
