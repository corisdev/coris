//! What agents do with the other sessions of the window (`089`): a call the
//! driver brings is decided by [`coris_agent::between`], carried out here,
//! and answered.

use coris_agent::between::{
    self, Answer, Asked, Between, By, FromSession, Held, How, KeptWhy, Loss, Peer, Receive, Sender,
    SessionCall, SessionStep, StepState, TaskState, Verdict, Why, World,
};

use super::*;

/// A call that waits for the user.
pub struct OpenCall {
    pub from: SessionId,
    /// The sender's turn it came in.
    turn: u32,
    asked: Asked,
    pub step: SessionStep,
    /// When its card came up: Enter decides nothing in the first moments.
    pub shown: Instant,
    /// The first button, or Deny of an archive.
    pub focus: gpui_kit::FocusHandle,
    /// The text of a message, which scrolls.
    pub scroll: ScrollHandle,
    pub archive: ArchiveCall,
    /// A split and what the user makes of it (`090`).
    pub split: super::split::SplitCall,
}

/// What the card about archiving a session knows.
#[derive(Default)]
pub struct ArchiveCall {
    /// What would end or be lost, once measured.
    pub loss: Option<Loss>,
    /// "Also remove the worktree".
    pub worktree: bool,
    /// It was another when the user pressed.
    pub changed: bool,
    /// It is being measured again, or done.
    pub busy: bool,
}

impl OpenCall {
    /// Its card can be shown: git was read for a split.
    fn ready(&self) -> bool {
        !matches!(self.asked.call, SessionCall::Split(_)) || self.split.draft.is_some()
    }

    /// The session it is about.
    pub fn to(&self) -> Option<&SessionId> {
        self.asked.session.as_ref()
    }
}

/// What goes on between the sessions of a window.
#[derive(Default)]
pub struct Exchanges {
    between: Between,
    calls: Vec<OpenCall>,
    /// What came of messages whose step the driver has not shown yet.
    pub(super) later: Vec<(SessionId, u64, Result<How, Why>)>,
    /// The leads whose results are being measured (`090`).
    pub(super) collecting: BTreeSet<SessionId>,
}

impl AgentSessions {
    /// The session is given Coris's own server (FR-006).
    pub(super) fn gets_tools(&self, info: &SessionInfo) -> bool {
        let trusted = self
            .policies
            .get(&info.folder)
            .is_some_and(|p| p.workdir_trusted);
        trusted && info.run_mode == RunMode::Chat && !info.read_only
    }

    /// A call that waits for the user.
    pub fn open_call(&self, from: &SessionId, request: RequestId) -> Option<&OpenCall> {
        let mut calls = self.exchanges.calls.iter();
        calls.find(|c| c.from == *from && c.step.id == request)
    }

    pub fn open_call_mut(&mut self, from: &SessionId, request: RequestId) -> Option<&mut OpenCall> {
        let mut calls = self.exchanges.calls.iter_mut();
        calls.find(|c| c.from == *from && c.step.id == request)
    }

    /// The oldest call `id` waits for the user with, its own or a message to
    /// it that is held (US4.1).
    pub fn waiting_call(&self, id: &SessionId) -> Option<&OpenCall> {
        self.exchanges
            .calls
            .iter()
            .filter(|c| c.ready())
            .find(|c| c.from == *id || (c.step.state == StepState::Held && c.to() == Some(id)))
    }

    pub fn exchanges_of(&self, id: &SessionId) -> Vec<between::Exchange> {
        self.exchanges.between.exchanges(id)
    }

    /// Runs `rule` with the sender and what it is decided with.
    fn rule(
        &mut self,
        from: &SessionId,
        turn: u32,
        rule: impl FnOnce(&mut Between, Sender, &World) -> Verdict,
    ) -> Verdict {
        let sessions: Vec<&SessionInfo> = self.sessions.iter().map(|s| &s.info).collect();
        let Some(session) = sessions.iter().copied().find(|s| s.id == *from) else {
            return Verdict::No(Why::NotTrusted);
        };
        let policy = self.policies.get(&session.folder).cloned();
        let values = policy.clone().unwrap_or_default().values;
        let world = World {
            sessions: &sessions,
            trusted: policy.as_ref().is_some_and(|p| p.workdir_trusted),
            values: &values.at_most(session.mode),
        };
        rule(
            &mut self.exchanges.between,
            Sender { session, turn },
            &world,
        )
    }

    /// An agent calls one of Coris's tools.
    pub(super) fn session_call(
        &mut self,
        from: &SessionId,
        request: RequestId,
        tool_call: Option<String>,
        asked: Asked,
        cx: &mut Context<Self>,
    ) {
        let Some(turn) = self.session(from).map(|s| s.turn) else {
            return;
        };
        let verdict = self.rule(from, turn, |b, sender, world| {
            b.decide(sender, &asked, request, world)
        });
        // Nothing is told of a session the agent may not see.
        let with = (verdict != Verdict::No(Why::NotHere))
            .then(|| self.session(asked.session.as_ref()?))
            .flatten()
            .map(|s| Peer::from(&s.info));
        let call = OpenCall {
            from: from.clone(),
            turn,
            step: SessionStep {
                id: request,
                at: self.exchanges.between.stamp(),
                tool_call,
                call: asked.call.clone(),
                with,
                state: StepState::Waiting,
            },
            asked,
            shown: cx.background_executor().now(),
            focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            archive: ArchiveCall::default(),
            split: Default::default(),
        };
        self.settle(call, verdict, cx);
    }

    pub(super) fn settle(&mut self, mut call: OpenCall, verdict: Verdict, cx: &mut Context<Self>) {
        match verdict {
            // The card needs what git says first.
            Verdict::Ask if matches!(call.asked.call, SessionCall::Split(_)) => {
                let (from, request) = (call.from.clone(), call.step.id);
                self.exchanges.calls.push(call);
                cx.emit(AgentSessionsEvent::SplitProposed(from, request));
            }
            Verdict::Ask | Verdict::Hold => {
                call.step.state = match verdict {
                    Verdict::Hold => StepState::Held,
                    _ => StepState::Waiting,
                };
                if let Some(process) = self.process_of(&call.from) {
                    process.show_step(&call.from, call.step.clone());
                }
                let (from, request) = (call.from.clone(), call.step.id);
                let archive = matches!(call.asked.call, SessionCall::Archive);
                self.exchanges.calls.push(call);
                if archive {
                    self.measure_first(&from, request, cx);
                }
                if self.selected.as_ref() != Some(&from) {
                    cx.emit(AgentSessionsEvent::PermissionElsewhere(from));
                }
            }
            Verdict::Go(by) => self.carry_out(call, by, cx),
            Verdict::No(why) => self.finish(call, StepState::NotDone(why), None, cx),
        }
        cx.notify();
    }

    pub(super) fn take_call(&mut self, from: &SessionId, request: RequestId) -> Option<OpenCall> {
        let calls = &mut self.exchanges.calls;
        let at = calls
            .iter()
            .position(|c| c.from == *from && c.step.id == request)?;
        Some(calls.remove(at))
    }

    /// The user pressed a button of the card. Archiving goes through
    /// [`Self::may_archive`].
    pub fn answer_call(
        &mut self,
        from: &SessionId,
        request: RequestId,
        answer: Answer,
        cx: &mut Context<Self>,
    ) {
        if let Some(call) = self.take_call(from, request) {
            let verdict = self.answered(&call, answer);
            self.settle(call, verdict, cx);
        }
    }

    pub(super) fn answered(&mut self, call: &OpenCall, answer: Answer) -> Verdict {
        self.rule(&call.from, call.turn, |b, sender, world| {
            b.answer(sender, &call.asked, call.step.id, answer, world)
        })
    }

    /// The agent does not wait for the call any more; the driver has said so
    /// in the chat.
    pub(super) fn call_gone(&mut self, from: &SessionId, request: RequestId) {
        self.exchanges.between.gone(from, request);
        self.take_call(from, request);
    }

    fn carry_out(&mut self, call: OpenCall, by: By, cx: &mut Context<Self>) {
        let done = |how| StepState::Done { by, how };
        let to = call.asked.session.clone();
        match (call.asked.call.clone(), to) {
            (SessionCall::List, _) => {
                let sessions: Vec<&SessionInfo> = self.sessions.iter().map(|s| &s.info).collect();
                let Some(from) = self.session(&call.from) else {
                    return;
                };
                let world = World {
                    sessions: &sessions,
                    values: &Policy::default().values,
                    trusted: true,
                };
                let (text, count) = between::list(&from.info, &world);
                self.finish(call, done(How::Listed(count)), Some(text), cx);
            }
            (SessionCall::Read { last }, Some(to)) => {
                let Some(of) = self.session(&to) else {
                    return self.finish(call, StepState::NotDone(Why::NotHere), None, cx);
                };
                let entries = of.conversation.entries();
                let (text, count) = between::read(&Peer::from(&of.info), entries, last);
                self.finish(call, done(How::Read(count)), Some(text), cx);
            }
            (SessionCall::Message { text }, Some(to)) => {
                let how = self.deliver(&call, text, &to, cx);
                self.exchanges.between.sent(&call.from, &to);
                self.finish(call, done(how), None, cx);
            }
            (SessionCall::Rename { name }, Some(to)) => {
                let from = self.session(&to).map(|s| s.info.title.clone());
                self.rename(&to, &name, cx);
                let how = How::Renamed {
                    from: from.unwrap_or_default(),
                    undone: false,
                };
                self.finish(call, done(how), None, cx);
            }
            (SessionCall::Suggest(_), _) => self.finish(call, done(How::Suggested), None, cx),
            // Archiving and splitting are done by the window, once the user
            // pressed.
            _ => self.finish(call, StepState::NotDone(Why::NotHere), None, cx),
        }
    }

    /// Gives the text to its session as that can take it (User Story 6).
    fn deliver(
        &mut self,
        call: &OpenCall,
        text: String,
        to: &SessionId,
        cx: &mut Context<Self>,
    ) -> How {
        let Some((peer, receive)) = self
            .session(&call.from)
            .map(|s| Peer::from(&s.info))
            .zip(self.session(to).map(|s| between::receive(&s.info)))
        else {
            return How::Kept(KeptWhy::Closed);
        };
        let message = OutgoingMessage {
            text,
            from: Some(FromSession {
                peer,
                step: call.step.at,
            }),
            ..Default::default()
        };
        let (how, why) = match receive {
            Receive::Now => match self.send_message(to, message.clone(), false, cx) {
                Ok(()) => return How::Started,
                Err(reason) => {
                    let why = KeptWhy::NoStart(reason);
                    (How::Kept(why.clone()), Some(why))
                }
            },
            Receive::Queue => (How::Queued, None),
            Receive::BehindAnswer => (How::BehindAnswer, None),
            Receive::Keep | Receive::No(_) => (How::Kept(KeptWhy::Closed), Some(KeptWhy::Closed)),
        };
        if let Some(session) = self.session_mut(to) {
            match why {
                Some(why) => session.info.queue.keep(message, why),
                None => session.info.queue.push(message, QueueKind::AfterTurn),
            };
            self.dirty.insert(to.clone());
        }
        how
    }

    /// The call is over: its step says so and the agent gets its answer.
    pub(super) fn finish(
        &mut self,
        mut call: OpenCall,
        state: StepState,
        text: Option<String>,
        cx: &mut Context<Self>,
    ) {
        call.step.state = state;
        let (words, error) = call.step.answer();
        let mut words = text.unwrap_or(words);
        if let Some(notes) = self.exchanges.between.notes(&call.from) {
            words.push_str("\n\n");
            words.push_str(&notes);
        }
        if let Some(process) = self.process_of(&call.from) {
            process.end_call(&call.from, call.step, words, error);
        }
        cx.notify();
    }

    /// Messages that were held and go now, or not any more.
    fn release(&mut self, held: Vec<Held>, cx: &mut Context<Self>) {
        for held in held {
            let Some(call) = self.take_call(&held.from, held.request) else {
                continue;
            };
            let allowed = self.exchanges_of(&held.from).into_iter();
            let allowed = allowed.filter(|e| e.allowed).any(|e| e.other == held.to);
            let verdict = match self.answered(&call, Answer::Once) {
                Verdict::Go(_) if allowed => Verdict::Go(By::Pair),
                verdict => verdict,
            };
            self.settle(call, verdict, cx);
        }
    }

    /// Continue, in either of the two (US4.2).
    pub fn resume_messages(&mut self, a: &SessionId, b: &SessionId, cx: &mut Context<Self>) {
        let held = self.exchanges.between.resume(a, b);
        self.release(held, cx);
        cx.notify();
    }

    /// Stop Messages, in either of the two (US4.3).
    pub fn stop_messages(&mut self, a: &SessionId, b: &SessionId, cx: &mut Context<Self>) {
        let held = self.exchanges.between.stop(a, b);
        self.refuse_held(held, Why::Stopped, cx);
        cx.notify();
    }

    fn refuse_held(&mut self, held: Vec<Held>, why: Why, cx: &mut Context<Self>) {
        for held in held {
            if let Some(call) = self.take_call(&held.from, held.request) {
                self.finish(call, StepState::NotDone(why.clone()), None, cx);
            }
        }
    }

    /// What the driver's changes to the chat of `id` say about messages
    /// between sessions: the user's own word starts the count again (US4.4),
    /// and a message that came has gone out, or could not.
    pub(super) fn heard(&mut self, id: &SessionId, heard: Vec<Heard>, cx: &mut Context<Self>) {
        for heard in heard {
            match heard {
                Heard::User => {
                    let held = self.exchanges.between.user_wrote(id);
                    self.release(held, cx);
                }
                Heard::Went(from) => self.changed(&from, |how| {
                    matches!(how, How::Queued | How::BehindAnswer | How::Kept(_))
                        .then_some(How::Started)
                }),
                Heard::Failed(from, reason) => {
                    let title = self.session(id).map(|s| s.info.title.clone());
                    let title = title.unwrap_or_default();
                    self.changed(&from, |_| Some(How::Kept(KeptWhy::NoStart(reason.clone()))));
                    self.exchanges.between.tell(
                        &from.peer.id,
                        format!(
                            "Your message to \u{201c}{title}\u{201d} was not read yet: its agent does not start ({reason}). It is kept there."
                        ),
                    );
                }
                Heard::Step => self.changed_later(id),
            }
        }
    }

    /// Changes what came of the message `from` names, in its sender's chat.
    fn changed(&mut self, from: &FromSession, to: impl Fn(&How) -> Option<How>) {
        let (sender, at) = (&from.peer.id, from.step);
        let known = self.session(sender).map(|s| {
            let step = s.conversation.step_at(at).map(|(_, step)| step);
            step.map(|s| s.state.clone())
        });
        match known {
            None => {}
            Some(Some(StepState::Done { how, .. })) => {
                if let Some(how) = to(&how) {
                    self.change_step(sender, at, Ok(how));
                }
            }
            Some(Some(StepState::NotDone(_))) => {}
            Some(_) => {
                if let Some(how) = to(&How::Queued) {
                    self.exchanges.later.push((sender.clone(), at, Ok(how)));
                }
            }
        }
    }

    fn changed_later(&mut self, sender: &SessionId) {
        let later = std::mem::take(&mut self.exchanges.later);
        for (from, at, what) in later {
            let shown = self.session(&from).and_then(|s| {
                let (_, step) = s.conversation.step_at(at)?;
                Some(!step.waits())
            });
            if from == *sender && shown == Some(true) {
                self.change_step(&from, at, what);
            } else {
                self.exchanges.later.push((from, at, what));
            }
        }
    }

    /// A step that is over reads otherwise from now on.
    fn change_step(&mut self, sender: &SessionId, at: u64, to: Result<How, Why>) {
        self.edit_step(sender, at, |step| match to {
            Ok(new) => match &mut step.state {
                StepState::Done { how, .. } => *how = new,
                // The agent gave up while the parts were started (`090`).
                state if matches!(new, How::Split { .. }) => {
                    *state = StepState::Done {
                        by: By::Once,
                        how: new,
                    }
                }
                _ => {}
            },
            Err(why) => step.state = StepState::NotDone(why),
        });
    }

    fn edit_step(&mut self, id: &SessionId, at: u64, edit: impl FnOnce(&mut SessionStep)) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        if let Some(ix) = session.conversation.change_step(at, edit) {
            session.list.remeasure_items(ix..ix + 1);
            self.dirty.insert(id.clone());
        }
    }

    /// The messages of sessions among `gone` will not be read: their senders
    /// are told `why` (US3.2).
    pub(super) fn not_read(
        &mut self,
        title: &str,
        gone: Vec<coris_agent::QueuedMessage>,
        why: &Why,
    ) {
        for from in gone.into_iter().filter_map(|row| row.message.from) {
            self.change_step(&from.peer.id, from.step, Err(why.clone()));
            let what = match why {
                Why::Archived => "the user archived it before it was read",
                _ => "the user removed it before it was read",
            };
            self.exchanges.between.tell(
                &from.peer.id,
                format!("Your message to \u{201c}{title}\u{201d} is gone: {what}."),
            );
        }
    }

    /// `id` is archived or deleted: what was allowed with it ends, and what
    /// waited for it does not go.
    pub(super) fn leaves(&mut self, id: &SessionId, why: &Why, cx: &mut Context<Self>) {
        let held = self.exchanges.between.forget(id);
        self.refuse_held(held, why.clone(), cx);
        self.exchanges.later.retain(|(from, ..)| from != id);
        let Some(session) = self.session_mut(id) else {
            return;
        };
        let title = session.info.title.clone();
        let rows: Vec<_> = session.info.queue.rows().to_vec();
        let gone: Vec<_> = rows
            .into_iter()
            .filter(|r| r.message.from.is_some())
            .collect();
        for row in &gone {
            session.info.queue.remove(row.id);
        }
        self.not_read(&title, gone, why);
    }

    /// Undo of a renaming (US5.4).
    pub fn undo_rename(&mut self, id: &SessionId, at: u64, cx: &mut Context<Self>) {
        let Some((to, old)) = self.session(id).and_then(|s| {
            let (_, step) = s.conversation.step_at(at)?;
            match &step.state {
                StepState::Done {
                    how: How::Renamed { from, .. },
                    ..
                } => Some((step.with.as_ref()?.id.clone(), from.clone())),
                _ => None,
            }
        }) else {
            return;
        };
        self.rename(&to, &old, cx);
        let how = How::Renamed {
            from: old,
            undone: true,
        };
        self.change_step(id, at, Ok(how));
        cx.notify();
    }

    /// What the user did with a suggested task (US7).
    pub fn set_task(&mut self, id: &SessionId, at: u64, to: TaskState, cx: &mut Context<Self>) {
        self.edit_step(id, at, |step| {
            if let SessionCall::Suggest(task) = &mut step.call {
                task.state = to;
            }
        });
        // One card stands for the tasks of a turn.
        if let Some(session) = self.session(id) {
            session.list.remeasure();
        }
        cx.notify();
    }

    /// "Try again": the message `at` in `sender`'s chat, which `to` has not
    /// got, goes out (US6.1).
    pub fn try_message_again(
        &mut self,
        sender: &SessionId,
        at: u64,
        to: &SessionId,
        cx: &mut Context<Self>,
    ) {
        let ours = |m: &OutgoingMessage| {
            let from = m.from.as_ref();
            from.is_some_and(|f| f.peer.id == *sender && f.step == at)
        };
        let Some(session) = self.session(to) else {
            return;
        };
        if session.info.queue.rows().iter().any(|r| ours(&r.message)) {
            return self.resume_queue(to, cx);
        }
        let failed = session.conversation.entries().iter().rposition(|e| {
            matches!(e, Entry::User { message, state: SendState::Failed { .. }, .. } if ours(message))
        });
        if let Some(ix) = failed {
            self.retry(to, ix, cx);
        }
    }

    /// Reopen: an archived session is back in its folder's group.
    pub fn reopen(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(id) {
            session.info.done = false;
            self.dirty.insert(id.clone());
            cx.notify();
        }
    }

    /// What archiving `id` would end or lose, as it is now (FR-009).
    pub fn measure_loss(&self, id: &SessionId, cx: &Context<Self>) -> Option<gpui_kit::Task<Loss>> {
        let session = self.session(id)?;
        let live = session.info.state.is_live_turn();
        let mut loss = Loss {
            working: live.then(|| session.running_since.map_or(0, |t| t.elapsed().as_secs())),
            commands: (self.runs.iter())
                .filter(|r| r.session == *id)
                .map(|r| r.label())
                .chain(session.tasks.running().into_iter().map(|t| t.name.clone()))
                .collect(),
            ..Loss::default()
        };
        let dir = session.info.workdir.dir().to_path_buf();
        // Not one that another session still works in.
        let shared = |s: &SessionView| {
            s.info.id != *id && !s.info.done && s.info.workdir.dir() == session.info.workdir.dir()
        };
        let worktree = session.info.workdir.branch().is_some() && !self.sessions.iter().any(shared);
        Some(cx.background_executor().spawn(async move {
            if dir.is_dir() {
                loss.uncommitted = coris_git::changed_files(&dir).unwrap_or(0);
                if worktree {
                    let size = crate::worktree_run::size_text(crate::worktree_run::dir_size(&dir));
                    loss.worktree = Some((dir, size));
                }
            }
            loss
        }))
    }

    fn measure_first(&mut self, from: &SessionId, request: RequestId, cx: &mut Context<Self>) {
        let to = self.open_call(from, request).and_then(|c| c.to().cloned());
        let Some(task) = to.and_then(|to| self.measure_loss(&to, cx)) else {
            return;
        };
        let from = from.clone();
        cx.spawn(async move |this, cx| {
            let loss = task.await;
            this.update(cx, |this, cx| {
                this.measured(&from, request, loss, false);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The card shows these numbers; `changed` when others stood there.
    pub fn measured(&mut self, from: &SessionId, request: RequestId, loss: Loss, changed: bool) {
        let Some(call) = self.open_call_mut(from, request) else {
            return;
        };
        call.archive.loss = Some(loss);
        call.archive.changed |= changed;
        call.archive.busy = false;
        self.remeasure_steps(from);
    }

    /// The rows of the running turn are measured again.
    pub(super) fn remeasure_steps(&self, id: &SessionId) {
        if let Some(session) = self.session(id) {
            let entries = session.conversation.entries();
            let turn = entries
                .iter()
                .rposition(|e| matches!(e, Entry::User { .. }))
                .unwrap_or(0);
            session.list.remeasure_items(turn..entries.len());
        }
    }

    /// The user pressed Archive on the card and nothing had changed. The
    /// call when it may be done now; it was answered otherwise if not.
    pub fn may_archive(
        &mut self,
        from: &SessionId,
        request: RequestId,
        cx: &mut Context<Self>,
    ) -> Option<OpenCall> {
        let call = self.take_call(from, request)?;
        match self.answered(&call, Answer::Once) {
            Verdict::Go(_) => Some(call),
            verdict => {
                self.settle(call, verdict, cx);
                None
            }
        }
    }

    pub fn archived(&mut self, call: OpenCall, worktree: bool, cx: &mut Context<Self>) {
        let state = StepState::Done {
            by: By::Once,
            how: How::Archived { worktree },
        };
        self.finish(call, state, None, cx);
    }
}

/// What the driver's changes to a chat say about messages between sessions.
pub(super) enum Heard {
    /// The user wrote.
    User,
    /// A message of a session was taken by the agent.
    Went(FromSession),
    Failed(FromSession, String),
    /// A step came or changed.
    Step,
}

impl Heard {
    pub(super) fn of(changes: &[(Change, Entry)]) -> Vec<Heard> {
        changes
            .iter()
            .filter_map(|(change, entry)| match entry {
                Entry::Session(_) => Some(Heard::Step),
                Entry::User {
                    message,
                    state,
                    remote,
                    ..
                } => match (&message.from, state) {
                    // Coris sent the results of a split (`090`).
                    (None, _) if message.results.is_some() => None,
                    (Some(from), SendState::Sent) => Some(Heard::Went(from.clone())),
                    (Some(from), SendState::Failed { reason }) => {
                        Some(Heard::Failed(from.clone(), reason.clone()))
                    }
                    // Only what this window sent: an agent can report a
                    // message of "the user" by itself.
                    (None, _) if matches!(change, Change::Appended(_)) && !remote => {
                        Some(Heard::User)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }
}
