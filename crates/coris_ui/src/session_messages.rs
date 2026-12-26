//! Messages between sessions in the chat (`089`): the cards that ask, the
//! step of each call, a message that came, suggested tasks, and the lines
//! over the message box. What happens is decided in
//! [`crate::agent_sessions::between`].

use std::rc::Rc;
use std::time::{Duration, Instant};

use coris_agent::between::{
    self, Answer, FromSession, How, KeptWhy, Loss, Receive, SessionCall, SessionStep, StepState,
    Task, TaskState, Why,
};
use coris_agent::{Entry, RequestId, SendState, SessionId, SessionInfo, now_millis};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Role, ScrollHandle, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity,
    Window, div,
};

use crate::Shell;
use crate::agent_sessions::between::OpenCall;
use crate::agent_sessions::{AgentSessions, SessionView};
use crate::chat::{act, eid, link, turn_time};
use crate::icons::{Codicon, codicon};
use crate::review_card::{Look, button};
use crate::theme::{self, color, size};

/// Enter decides nothing so soon after a card came up (FR-021).
const ENTER_DELAY: Duration = Duration::from_millis(500);
/// A card scrolls a text of more lines than this.
const CARD_LINES: f32 = 12.;
/// A message that came folds after so many lines.
const FOLD_LINES: usize = 6;

/// One of the two sessions of a card.
#[derive(Clone)]
struct Who {
    title: String,
    /// "Codex · web · idle".
    detail: String,
    agent: String,
}

impl Who {
    /// The session that asks: it waits for this card, so no state.
    fn sender(info: &SessionInfo) -> Who {
        Who {
            title: info.title.clone(),
            detail: format!("{} \u{b7} {}", info.agent_name, between::folder_name(info)),
            agent: info.agent_name.clone(),
        }
    }

    fn of(info: &SessionInfo) -> Who {
        let state = match between::state_word(info) {
            "waits for the user" => "waits for you",
            word => word,
        };
        let mut who = Who::sender(info);
        who.detail.push_str(&format!(" \u{b7} {state}"));
        who
    }
}

/// A call that waits, as its card shows it.
struct Ask {
    from: SessionId,
    to: Option<SessionId>,
    request: RequestId,
    sender: Who,
    other: Option<Who>,
    receive: Option<Receive>,
    shown: Instant,
    focus: FocusHandle,
    scroll: ScrollHandle,
    bar: AnyElement,
    loss: Option<Loss>,
    worktree: bool,
    changed: bool,
    busy: bool,
}

impl Ask {
    fn of(agents: &AgentSessions, call: &OpenCall, cx: &App) -> Option<Ask> {
        let to = call.to().and_then(|id| agents.session(id));
        Some(Ask {
            from: call.from.clone(),
            to: call.to().cloned(),
            request: call.step.id,
            sender: Who::sender(&agents.session(&call.from)?.info),
            other: to.map(|s| Who::of(&s.info)),
            receive: to.map(|s| between::receive(&s.info)),
            shown: call.shown,
            focus: call.focus.clone(),
            scroll: call.scroll.clone(),
            bar: crate::scrollbars::top_dropdown(&call.scroll, cx).into_any_element(),
            loss: call.archive.loss.clone(),
            worktree: call.archive.worktree,
            changed: call.archive.changed,
            busy: call.archive.busy,
        })
    }
}

/// A suggested task as the card shows it.
struct Suggested {
    ix: usize,
    at: u64,
    task: Task,
    open: bool,
}

/// What a step draws besides itself, read before drawing.
pub(crate) struct CardState {
    agent: String,
    ask: Option<Ask>,
    /// A split that waits (`090`).
    split: Option<crate::split_view::Ask>,
    /// The tasks of the turn, at the first of them.
    tasks: Vec<Suggested>,
    /// No message of the user came after it: a dismissed task has Undo.
    latest: bool,
}

impl CardState {
    /// `None` when entry `ix` is no step; `Some(None)` when another entry
    /// draws it.
    pub(crate) fn of(
        agents: &AgentSessions,
        session: &SessionView,
        ix: usize,
        cx: &App,
    ) -> Option<Option<CardState>> {
        let entries = session.conversation.entries();
        let Entry::Session(step) = entries.get(ix)? else {
            return None;
        };
        // The agent's own report of each call stands between two of them.
        let part = |i: &usize| match &entries[*i] {
            Entry::Tool(call) => session.conversation.is_step(&call.id),
            entry => suggestion(entry).is_some(),
        };
        let mut tasks = Vec::new();
        if suggestion(&entries[ix]).is_some() {
            let mut before = (0..ix).rev().take_while(part);
            if before.any(|i| suggestion(&entries[i]).is_some()) {
                return Some(None);
            }
            tasks = (ix..entries.len())
                .take_while(part)
                .filter_map(|i| {
                    let (at, task) = suggestion(&entries[i])?;
                    Some(Suggested {
                        ix: i,
                        at,
                        task: task.clone(),
                        open: session.expanded.contains(&i),
                    })
                })
                .collect();
        }
        let call = agents
            .open_call(&session.info.id, step.id)
            .filter(|_| step.waits());
        Some(Some(CardState {
            agent: session.info.agent_name.clone(),
            ask: call.and_then(|call| Ask::of(agents, call, cx)),
            split: call.and_then(|call| crate::split_view::Ask::of(agents, call, cx)),
            tasks,
            latest: !entries[ix..]
                .iter()
                .any(|e| matches!(e, Entry::User { .. })),
        }))
    }
}

/// A task that was shown to the user.
fn suggestion(entry: &Entry) -> Option<(u64, &Task)> {
    match entry {
        Entry::Session(step) if matches!(step.state, StepState::Done { .. }) => match &step.call {
            SessionCall::Suggest(task) => Some((step.at, task)),
            _ => None,
        },
        _ => None,
    }
}

/// Where a step is drawn, and what its presses go to.
pub(crate) struct Place<'a> {
    pub ix: usize,
    pub sid: &'a SessionId,
    pub shell: &'a WeakEntity<Shell>,
}

/// One call of an agent (cards 4 to 6, 8 to 10).
pub(crate) fn step(at: &Place, step: &SessionStep, expanded: bool, state: CardState) -> AnyElement {
    let body = if !state.tasks.is_empty() {
        tasks(at, state)
    } else if let Some(split) = state.split {
        crate::split_view::card(at, split)
    } else if let Some(ask) = state.ask {
        match step.state {
            StepState::Held => paused(at.shell, step, ask),
            _ => card(at, step, ask),
        }
    } else {
        line(at, step, expanded)
    };
    div()
        .id(eid("entry", at.ix))
        .child(body)
        .test_support()
        .into_any_element()
}

pub(crate) fn small(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(text.into())
}

/// The name of a session as a link to it.
pub(crate) fn name_link(
    id: ElementId,
    title: &str,
    to: &SessionId,
    shell: &WeakEntity<Shell>,
) -> AnyElement {
    let to = to.clone();
    link(id, format!("\u{201c}{title}\u{201d}"))
        .on_click(act(shell, move |this, window, cx| {
            cx.stop_propagation();
            this.show_session(&to, window, cx)
        }))
        .test_support()
        .into_any_element()
}

/// The box a text of an agent stands in, whole; a long one scrolls.
fn text_box(id: &str, text: &str, scroll: Option<(&ScrollHandle, AnyElement)>) -> AnyElement {
    let text = div()
        .id(ElementId::Name(id.to_owned().into()))
        .aria_label(text.to_owned())
        .py(size(theme::SPACE_8))
        .px(size(theme::SPACE_10))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .child(text.to_owned());
    let frame = div()
        .relative()
        .rounded(size(theme::RADIUS_BUTTON))
        .bg(color(theme::SUNKEN));
    match scroll {
        Some((handle, bar)) => {
            let line = theme::line(theme::TIMELINE_LINE_HEIGHT, theme::TEXT_BASE).as_f32();
            frame
                .child(
                    text.max_h(gpui_kit::px(line * CARD_LINES + 2. * theme::SPACE_8))
                        .overflow_y_scroll()
                        .track_scroll(handle)
                        .test_support(),
                )
                .child(bar)
                .into_any_element()
        }
        None => frame.child(text.test_support()).into_any_element(),
    }
}

/// A step that is over, or that waits in a session this window has not.
fn line(at: &Place, step: &SessionStep, expanded: bool) -> AnyElement {
    let (ix, shell) = (at.ix, at.shell);
    let words = step.words();
    let icon = match step.call {
        SessionCall::List => Codicon::ListUnordered,
        SessionCall::Read { .. } => Codicon::Eye,
        SessionCall::Message { .. } => Codicon::Send,
        SessionCall::Rename { .. } => Codicon::Edit,
        SessionCall::Archive => Codicon::Archive,
        SessionCall::Suggest(_) => Codicon::Lightbulb,
        SessionCall::Split(_) => match step.state {
            StepState::Done { .. } => Codicon::Check,
            _ => Codicon::CircleSlash,
        },
    };
    let tint = match (&step.call, &step.state) {
        (SessionCall::Split(_), StepState::Done { .. }) => theme::SUCCESS,
        (SessionCall::Split(_), StepState::NotDone(Why::Denied)) => theme::DANGER,
        (SessionCall::Split(_), _) => theme::MUTED,
        (_, StepState::NotDone(_)) => theme::WARNING,
        _ => theme::MUTED,
    };
    let text = match &step.call {
        SessionCall::Message { text } => Some(text.clone()),
        _ => None,
    };
    let mut label = words.before.clone();
    if let Some(name) = &words.name {
        label.push_str(&format!(" \u{201c}{name}\u{201d}"));
    }
    if !words.after.is_empty() {
        label.push_str(&format!(" {}", words.after));
    }
    if let Some(note) = &words.note {
        label.push_str(&format!(". {note}"));
    }
    let name = words.name.as_ref().map(|name| match &step.with {
        Some(with) => name_link(eid("step-name", ix), name, &with.id, shell),
        None => div()
            .child(format!("\u{201c}{name}\u{201d}"))
            .into_any_element(),
    });
    let (time, _) = turn_time(step.at, &jiff::tz::TimeZone::system());
    let toggle = at.sid.clone();
    div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_6))
        .child(
            div()
                .flex()
                .gap(size(theme::SPACE_10))
                .child(div().pt(size(theme::SPACE_4)).child(codicon(
                    icon,
                    theme::ICON_SIZE_SMALL,
                    tint,
                )))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .id(eid("step", ix))
                                .aria_label(label)
                                .flex()
                                .gap(size(theme::SPACE_8))
                                .line_height(theme::line(
                                    theme::TIMELINE_LINE_HEIGHT,
                                    theme::TEXT_BASE,
                                ))
                                .when(text.is_some(), |row| {
                                    row.role(Role::Button)
                                        .tab_index(0)
                                        .cursor_pointer()
                                        .on_click(act(shell, move |this, _, cx| {
                                            this.toggle_entry(&toggle, ix, cx)
                                        }))
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_wrap()
                                        .gap_x(size(theme::SPACE_4))
                                        .text_color(color(theme::FOREGROUND_BRIGHT))
                                        .child(words.before)
                                        .children(name)
                                        .children((!words.after.is_empty()).then_some(words.after)),
                                )
                                .child(small(time).flex_shrink_0())
                                .test_support(),
                        )
                        .when(words.note.is_some(), |d| {
                            d.child(
                                small(words.note.unwrap_or_default())
                                    .id(eid("step-note", ix))
                                    .flex()
                                    .flex_wrap()
                                    .gap(size(theme::SPACE_10))
                                    .children(offer(at, step))
                                    .test_support(),
                            )
                        })
                        .when(step.words().note.is_none(), |d| {
                            d.children(offer(at, step).map(|link| small("").child(link)))
                        }),
                ),
        )
        .children(
            text.filter(|_| expanded)
                .map(|text| text_box(&format!("step-text-{ix}"), &text, None)),
        )
        .into_any_element()
}

/// What the user can do about a step: Undo, Reopen, Open, Copy, Try again.
fn offer(at: &Place, step: &SessionStep) -> Option<AnyElement> {
    let (ix, sid, when) = (at.ix, at.sid.clone(), step.at);
    let to = step.with.as_ref()?.id.clone();
    type Press = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;
    let open: Press = {
        let to = to.clone();
        Rc::new(move |this, window, cx| this.show_session(&to, window, cx))
    };
    let reopen: Press = {
        let to = to.clone();
        Rc::new(move |this, window, cx| {
            this.agents.update(cx, |a, cx| a.reopen(&to, cx));
            this.show_session(&to, window, cx);
            let gone = this.agents.read(cx).session(&to).is_some_and(|s| {
                s.info.workdir.branch().is_some() && !s.info.workdir.dir().is_dir()
            });
            if gone {
                this.reopen_worktree(&to, window, cx);
            }
        })
    };
    let (label, press): (&'static str, Press) = match (&step.state, &step.call) {
        (
            StepState::Done {
                how: How::Renamed { undone: false, .. },
                ..
            },
            _,
        ) => (
            "Undo",
            Rc::new(move |this, _, cx| {
                this.agents
                    .update(cx, |a, cx| a.undo_rename(&sid, when, cx))
            }),
        ),
        (
            StepState::Done {
                how: How::Archived { .. },
                ..
            }
            | StepState::NotDone(Why::Archived),
            _,
        ) => ("Reopen", reopen),
        (
            StepState::Done {
                how: How::Kept(KeptWhy::NoStart(_)),
                ..
            },
            _,
        ) => (
            "Try again",
            Rc::new(move |this, _, cx| {
                this.agents
                    .update(cx, |a, cx| a.try_message_again(&sid, when, &to, cx))
            }),
        ),
        (
            StepState::Done {
                how: How::Kept(KeptWhy::Closed) | How::BehindAnswer,
                ..
            },
            _,
        ) => ("Open", open),
        (StepState::NotDone(Why::Terminal), SessionCall::Message { text }) => {
            let text = text.clone();
            (
                "Copy",
                Rc::new(move |_, _, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.clone()))
                }),
            )
        }
        _ => return None,
    };
    Some(
        link(eid("step-offer", ix), label)
            .role(Role::Button)
            .tab_index(0)
            .aria_label(label)
            .on_click(act(at.shell, move |this, window, cx| {
                cx.stop_propagation();
                press(this, window, cx)
            }))
            .test_support()
            .into_any_element(),
    )
}

/// The frame of what needs the user, as a permission's.
pub(crate) fn frame(id: ElementId, title: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(title)
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_10))
        .p(size(theme::SPACE_12))
        .border_1()
        .border_color(color(theme::APPROVAL_BORDER))
        .rounded(size(theme::RADIUS_CARD))
        .bg(color(theme::APPROVAL_BACKGROUND))
}

/// A button of a card. A key pressed as the card came up was meant for
/// something else.
pub(crate) fn press(
    id: &str,
    label: &str,
    look: Look,
    shown: Instant,
    shell: &WeakEntity<Shell>,
    f: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> Stateful<Div> {
    let shell = shell.clone();
    button(
        ElementId::Name(id.to_owned().into()),
        label.to_owned(),
        look,
    )
    .h(size(theme::CONTROL_HEIGHT))
    .px(size(theme::SPACE_12))
    .on_click(move |event: &ClickEvent, window, cx| {
        let since = cx.background_executor().now().duration_since(shown);
        if matches!(event, ClickEvent::Keyboard(_)) && since < ENTER_DELAY {
            return;
        }
        shell.update(cx, |this, cx| f(this, window, cx)).ok();
    })
}

fn row(name: &'static str, who: AnyElement) -> Div {
    div()
        .flex()
        .gap(size(theme::SPACE_10))
        .child(
            div()
                .w(size(theme::MESSAGE_WHO_WIDTH))
                .flex_shrink_0()
                .text_color(color(theme::MUTED))
                .child(name),
        )
        .child(div().flex_1().min_w_0().child(who))
}

fn who(who: &Who) -> AnyElement {
    let name = format!("\u{201c}{}\u{201d}", who.title);
    let bright = gpui_kit::HighlightStyle {
        color: Some(color(theme::FOREGROUND_BRIGHT).into()),
        ..Default::default()
    };
    let end = name.len();
    div()
        .text_color(color(theme::MUTED))
        .child(
            gpui_kit::StyledText::new(format!("{name} \u{b7} {}", who.detail))
                .with_highlights([(0..end, bright)]),
        )
        .into_any_element()
}

/// The card that asks (cards 5, 6 and the one for reading).
fn card(at: &Place, step: &SessionStep, ask: Ask) -> AnyElement {
    let (agent, shell) = (ask.sender.agent.clone(), at.shell);
    let other = ask.other.clone();
    let title = other.as_ref().map_or_else(String::new, |o| o.title.clone());
    let head = match &step.call {
        SessionCall::List => format!("{agent} wants to see the sessions of this workspace"),
        SessionCall::Read { .. } => format!("{agent} wants to read \u{201c}{title}\u{201d}"),
        SessionCall::Message { .. } => {
            format!("{agent} wants to send a message to another session")
        }
        SessionCall::Rename { .. } => format!("{agent} wants to rename a session"),
        SessionCall::Archive => format!("{agent} wants to archive \u{201c}{title}\u{201d}"),
        SessionCall::Suggest(_) | SessionCall::Split(_) => String::new(),
    };
    let answer = |id: &'static str, label: &str, look: Look, answer: Answer| {
        let (from, request) = (ask.from.clone(), ask.request);
        press(id, label, look, ask.shown, shell, move |this, _, cx| {
            this.agents
                .update(cx, |a, cx| a.answer_call(&from, request, answer, cx))
        })
    };
    let deny = answer("call-deny", "Deny", Look::Plain, Answer::Deny);
    let once = answer("call-once", "Allow once", Look::Fix, Answer::Once).track_focus(&ask.focus);
    let mut frame = frame(eid("call-card", at.ix), head.clone()).child(
        div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .child(head),
    );
    let mut buttons = Vec::new();
    match &step.call {
        SessionCall::List | SessionCall::Read { .. } => {
            let what = match &step.call {
                SessionCall::Read { last } => format!(
                    "The last {last} messages, without tool output. What it reads goes to its provider."
                ),
                _ => "Name, agent, folder, branch and state of each. What it reads goes to its provider.".into(),
            };
            frame = frame.children(other.as_ref().map(who)).child(small(what));
            buttons.push(once);
            buttons.push(answer(
                "call-session",
                "Allow for this session",
                Look::Plain,
                Answer::Session,
            ));
            buttons.push(deny);
        }
        SessionCall::Message { text } => {
            frame = frame
                .child(row("From", who(&ask.sender)))
                .children(other.as_ref().map(|o| row("To", who(o))))
                .child(text_box("call-text", text, Some((&ask.scroll, ask.bar))));
            if let Some(other) = &other {
                let to = &other.agent;
                let what = match ask.receive {
                    Some(Receive::Now) => format!(
                        "It gives {to} this text, starts a turn there and uses your {to} plan."
                    ),
                    Some(Receive::Queue) => format!(
                        "It gives {to} this text after its turn there and uses your {to} plan."
                    ),
                    Some(Receive::BehindAnswer) => format!(
                        "It gives {to} this text after your answer there and uses your {to} plan."
                    ),
                    _ => "That session is closed. The text waits there until you open it.".into(),
                };
                frame = frame.child(small(what));
            }
            buttons.push(once);
            buttons.push(answer(
                "call-pair",
                "Allow for these two sessions",
                Look::Plain,
                Answer::Pair,
            ));
            buttons.push(deny);
        }
        SessionCall::Rename { name } => {
            let bright = |text: String| {
                div()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(text)
                    .into_any_element()
            };
            frame = frame
                .child(row("From", bright(title)))
                .child(row("To", bright(name.clone())));
            let (from, request) = (ask.from.clone(), ask.request);
            buttons.push(once);
            buttons.push(press(
                "call-always",
                "Always allow renaming",
                Look::Plain,
                ask.shown,
                shell,
                move |this, window, cx| this.always_rename(&from, request, window, cx),
            ));
            buttons.push(deny);
        }
        SessionCall::Archive => {
            frame = archive(frame, &ask, shell);
            let label = match ask.worktree {
                true => "Archive and Remove Worktree",
                false => "Archive Session",
            };
            let (from, request) = (ask.from.clone(), ask.request);
            let ready = ask.loss.is_some() && !ask.busy;
            buttons.push(
                press(
                    "call-archive",
                    label,
                    Look::Plain,
                    ask.shown,
                    shell,
                    move |this, window, cx| {
                        if ready {
                            this.archive_for(&from, request, window, cx)
                        }
                    },
                )
                .when(!ready, |b| b.opacity(theme::DISABLED_OPACITY)),
            );
            buttons.push(deny.track_focus(&ask.focus));
        }
        SessionCall::Suggest(_) | SessionCall::Split(_) => {}
    }
    frame
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(size(theme::SPACE_8))
                .children(buttons.into_iter().map(|b| b.test_support())),
        )
        .test_support()
        .into_any_element()
}

/// What archiving would end or lose, and the tick for the worktree.
fn archive(mut frame: Stateful<Div>, ask: &Ask, shell: &WeakEntity<Shell>) -> Stateful<Div> {
    let Some(loss) = &ask.loss else {
        return frame.child(small("Looking at what it would end\u{2026}"));
    };
    if ask.changed {
        frame = frame.child(
            div()
                .id("call-changed")
                .text_color(color(theme::WARNING))
                .child("This changed while you looked at it. Here is how it is now.")
                .test_support(),
        );
    }
    for (n, (strong, rest)) in loss.lines().into_iter().enumerate() {
        frame = frame.child(
            div()
                .id(eid("call-loss", n))
                .aria_label(format!("{strong}{rest}"))
                .flex()
                .gap(size(theme::SPACE_8))
                .child(div().pt(size(theme::SPACE_2)).child(codicon(
                    Codicon::Warning,
                    theme::ICON_SIZE_SMALL,
                    theme::WARNING,
                )))
                .child(div().flex_1().min_w_0().child(
                    gpui_kit::StyledText::new(format!("{strong}{rest}")).with_highlights([(
                        0..strong.len(),
                        gpui_kit::HighlightStyle {
                            color: Some(color(theme::FOREGROUND_BRIGHT).into()),
                            ..Default::default()
                        },
                    )]),
                ))
                .test_support(),
        );
    }
    if let Some((path, bytes)) = &loss.worktree {
        let (from, request, on) = (ask.from.clone(), ask.request, ask.worktree);
        let mut detail = format!("{} \u{b7} {bytes}", path.display());
        if let Some(lost) = loss.with_worktree() {
            detail.push_str(&format!(" \u{b7} {lost}"));
        }
        frame = frame.child(
            div()
                .id("call-worktree")
                .role(Role::CheckBox)
                .aria_label(format!("Also remove the worktree. {detail}"))
                .aria_selected(on)
                .tab_index(0)
                .flex()
                .gap(size(theme::SPACE_8))
                .cursor_pointer()
                .on_click(act(shell, move |this, _, cx| {
                    this.agents.update(cx, |a, cx| {
                        if let Some(call) = a.open_call_mut(&from, request) {
                            call.archive.worktree = !on;
                        }
                        cx.notify();
                    });
                }))
                .child(
                    div()
                        .mt(size(theme::SPACE_2))
                        .size(size(theme::GRAPH_CHECKBOX))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(size(theme::RADIUS_CHECKBOX))
                        .border_1()
                        .border_color(color(theme::SUBTLE))
                        .when(on, |b| {
                            b.child(codicon(
                                Codicon::Check,
                                theme::ICON_SIZE_SMALL,
                                theme::FOREGROUND_BRIGHT,
                            ))
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child("Also remove the worktree"),
                        )
                        .child(small(detail)),
                )
                .test_support(),
        );
    }
    frame.child(small(match loss.worktree {
        Some(_) => "The transcript stays under Done. The branch stays.",
        None => "The transcript stays under Done.",
    }))
}

/// Ten messages went without a word from the user (card 8). It stands in the
/// sender's chat and over the message box of the other session.
fn paused(shell: &WeakEntity<Shell>, step: &SessionStep, ask: Ask) -> AnyElement {
    let SessionCall::Message { text } = &step.call else {
        return div().into_any_element();
    };
    let names = format!(
        "\u{201c}{}\u{201d} and \u{201c}{}\u{201d} sent each other {} messages without a word from you.",
        ask.sender.title,
        ask.other.as_ref().map_or("", |o| &o.title),
        between::LIMIT
    );
    let both = |f: fn(&mut AgentSessions, &SessionId, &SessionId, &mut Context<AgentSessions>)| {
        let (from, to) = (ask.from.clone(), ask.to.clone());
        move |this: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
            if let Some(to) = &to {
                this.agents.update(cx, |a, cx| f(a, &from, to, cx))
            }
        }
    };
    frame(
        "call-paused".into(),
        format!("Messages are paused. {names}"),
    )
    .child(
        div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .child(codicon(
                Codicon::DebugPause,
                theme::ICON_SIZE_SMALL,
                theme::WARNING,
            ))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child("Messages are paused"),
            ),
    )
    .child(names)
    .child(small(format!(
        "Waiting to go out, from {}:",
        ask.sender.agent
    )))
    .child(text_box("call-text", text, Some((&ask.scroll, ask.bar))))
    .child(
        div()
            .flex()
            .flex_wrap()
            .gap(size(theme::SPACE_8))
            .child(
                press(
                    "call-continue",
                    "Continue",
                    Look::Fix,
                    ask.shown,
                    shell,
                    both(AgentSessions::resume_messages),
                )
                .track_focus(&ask.focus)
                .test_support(),
            )
            .child(
                press(
                    "call-stop",
                    "Stop Messages",
                    Look::Plain,
                    ask.shown,
                    shell,
                    both(AgentSessions::stop_messages),
                )
                .test_support(),
            ),
    )
    .test_support()
    .into_any_element()
}

/// A message that came from another session (cards 7, 10): never a bubble of
/// the user's.
#[allow(clippy::too_many_arguments)]
pub(crate) fn received(
    at: &Place,
    from: &FromSession,
    text: &str,
    when: u64,
    state: &SendState,
    expanded: bool,
    font: f32,
    tools: Option<AnyElement>,
) -> Stateful<Div> {
    let (ix, shell) = (at.ix, at.shell);
    let (time, full) = turn_time(when, &jiff::tz::TimeZone::system());
    let columns = (theme::chat_width_px() - 2. * theme::SPACE_24) / (font / 2.);
    let folded = coris_agent::first_lines(text, columns as usize, FOLD_LINES);
    let (shown, more) = match &folded {
        Some((head, more)) if !expanded => (head.as_str(), Some(*more)),
        _ => (text, None),
    };
    let toggle = at.sid.clone();
    let label = match (more, &folded) {
        (Some(1), _) => Some("Show 1 more line".to_owned()),
        (Some(n), _) => Some(format!("Show {n} more lines")),
        (None, Some(_)) => Some("Show less".to_owned()),
        (None, None) => None,
    };
    let (sender, step) = (from.peer.id.clone(), from.step);
    div()
        .id(eid("entry", ix))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_4))
        .child(
            div()
                .id(eid("received", ix))
                .aria_label(format!(
                    "Message from \u{201c}{}\u{201d}, {}. {text}",
                    from.peer.title, from.peer.agent
                ))
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_5))
                .py(size(theme::SPACE_10))
                .px(size(theme::SPACE_12))
                .rounded(size(theme::RADIUS_CARD))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::PANEL))
                .when(*state == SendState::Sending, |b| {
                    b.opacity(theme::OPACITY_SENDING)
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_7))
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(codicon(Codicon::Mail, theme::ICON_SIZE_SMALL, theme::MUTED))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_wrap()
                                .gap_x(size(theme::SPACE_4))
                                .child("Message from")
                                .child(
                                    link(
                                        eid("received-from", ix),
                                        format!("\u{201c}{}\u{201d}", from.peer.title),
                                    )
                                    .on_click(act(shell, move |this, window, cx| {
                                        this.show_step(&sender, step, window, cx)
                                    }))
                                    .test_support(),
                                )
                                .child(format!("\u{b7} {}", from.peer.agent)),
                        )
                        .child(div().id(eid("received-time", ix)).child(time).tooltip(
                            move |window, cx| Tooltip::new(full.clone()).build(window, cx),
                        )),
                )
                .child(
                    div()
                        .text_size(size(font))
                        .child(gpui_kit::base::SelectableText::new(
                            eid("received-text", ix),
                            shown.to_owned(),
                        )),
                )
                .children(label.map(|label| {
                    link(eid("received-more", ix), label.clone())
                        .role(Role::Button)
                        .tab_index(0)
                        .aria_label(label)
                        .text_size(theme::text(theme::TEXT_SM))
                        .on_click(act(shell, move |this, _, cx| {
                            this.toggle_entry(&toggle, ix, cx)
                        }))
                        .test_support()
                }))
                .test_support(),
        )
        .children(tools)
        .children(not_read(at, "Not read yet", state))
}

/// Under a message that could not go: why, and "Retry".
pub(crate) fn not_read(at: &Place, what: &str, state: &SendState) -> Option<Div> {
    let SendState::Failed { reason } = state else {
        return None;
    };
    let (ix, retry) = (at.ix, at.sid.clone());
    Some(
        div()
            .flex()
            .gap(size(theme::SPACE_12))
            .text_size(theme::text(theme::TEXT_SM))
            .child(
                div()
                    .id(eid("not-sent", ix))
                    .text_color(color(theme::DANGER))
                    .child(format!("{what} \u{b7} {reason}"))
                    .test_support(),
            )
            .child(
                link(eid("retry-send", ix), "Retry")
                    .on_click(act(at.shell, move |this, _, cx| {
                        this.agents.update(cx, |a, cx| a.retry(&retry, ix, cx));
                    }))
                    .test_support(),
            ),
    )
}

/// Suggested tasks (card 9): one alone, several of a turn as one card, and
/// below it a line for each that was dealt with.
fn tasks(at: &Place, state: CardState) -> AnyElement {
    let (open, over): (Vec<_>, Vec<_>) = state
        .tasks
        .into_iter()
        .partition(|t| t.task.state == TaskState::Open);
    let card = match open.as_slice() {
        [] => None,
        [one] => Some(one_task(at, one, &state.agent)),
        many => Some(many_tasks(at, many, &state.agent)),
    };
    div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_8))
        .children(card)
        .children(
            over.iter()
                .filter_map(|task| task_over(at, task, state.latest)),
        )
        .into_any_element()
}

fn task_frame(id: ElementId, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(label)
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
}

fn bulb() -> Div {
    div().pt(size(theme::SPACE_2)).child(codicon(
        Codicon::Lightbulb,
        theme::ICON_SIZE_SMALL,
        theme::WARNING,
    ))
}

fn task_button(at: &Place, task: &Suggested, to: TaskState) -> Stateful<Div> {
    let (sid, when) = (at.sid.clone(), task.at);
    let (id, label, look) = match to {
        TaskState::Draft(_) => ("task-start", "Start Session", Look::Fix),
        TaskState::Here(_) => ("task-here", "Do It Here", Look::Plain),
        _ => ("task-dismiss", "Dismiss", Look::Plain),
    };
    button(eid(id, task.ix), label, look)
        .aria_label(format!("{label}: {}", task.task.title))
        .tab_index(0)
        .on_click(act(at.shell, move |this, window, cx| {
            this.do_task(&sid, when, to, window, cx)
        }))
}

fn task_body(at: &Place, task: &Suggested, start: bool) -> Vec<AnyElement> {
    let buttons = [
        start.then(|| task_button(at, task, TaskState::Draft(0))),
        Some(task_button(at, task, TaskState::Here(0))),
        Some(task_button(at, task, TaskState::Dismissed)),
    ];
    let mut out = Vec::new();
    if !task.task.reason.is_empty() {
        out.push(div().child(task.task.reason.clone()).into_any_element());
    }
    out.push(text_box(
        &format!("task-prompt-{}", task.ix),
        &task.task.prompt,
        None,
    ));
    out.push(
        div()
            .flex()
            .flex_wrap()
            .gap(size(theme::SPACE_8))
            .children(buttons.into_iter().flatten().map(|b| b.test_support()))
            .into_any_element(),
    );
    out
}

fn one_task(at: &Place, task: &Suggested, agent: &str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_6))
        .child(
            div()
                .text_size(theme::text(theme::TEXT_XS))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::MUTED))
                .child(format!("SUGGESTED BY {}", agent.to_uppercase())),
        )
        .child(
            task_frame(
                eid("task", task.ix),
                format!("Suggested by {agent}: {}", task.task.title),
            )
            .gap(size(theme::SPACE_8))
            .py(size(theme::SPACE_10))
            .px(size(theme::SPACE_12))
            .child(
                div().flex().gap(size(theme::SPACE_8)).child(bulb()).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(task.task.title.clone()),
                ),
            )
            .children(task_body(at, task, true))
            .test_support(),
        )
        .into_any_element()
}

fn many_tasks(at: &Place, tasks: &[Suggested], agent: &str) -> AnyElement {
    let title = format!("{} suggested tasks", tasks.len());
    let (sid, all) = (
        at.sid.clone(),
        tasks.iter().map(|t| t.at).collect::<Vec<_>>(),
    );
    let mut card = task_frame(eid("tasks", at.ix), format!("{title}, {agent}")).child(
        div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .py(size(theme::SPACE_8))
            .px(size(theme::SPACE_12))
            .child(bulb())
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(title),
            )
            .child(small(agent.to_owned()))
            .child(
                link("tasks-dismiss-all".into(), "Dismiss all")
                    .role(Role::Button)
                    .tab_index(0)
                    .on_click(act(at.shell, move |this, window, cx| {
                        for when in &all {
                            this.do_task(&sid, *when, TaskState::Dismissed, window, cx);
                        }
                    }))
                    .test_support(),
            ),
    );
    for task in tasks {
        let (sid, ix) = (at.sid.clone(), task.ix);
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_8))
                .py(size(theme::SPACE_7))
                .px(size(theme::SPACE_12))
                .border_t_1()
                .border_color(color(theme::BORDER_STRONG))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .child(
                            div()
                                .id(eid("task-row", ix))
                                .role(Role::Button)
                                .aria_label(task.task.title.clone())
                                .aria_expanded(task.open)
                                .tab_index(0)
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(size(theme::SPACE_8))
                                .cursor_pointer()
                                .on_click(act(at.shell, move |this, _, cx| {
                                    this.toggle_entry(&sid, ix, cx);
                                    this.agents.update(cx, |a, _| {
                                        if let Some(s) = a.session(&sid) {
                                            s.list.remeasure();
                                        }
                                    });
                                }))
                                .child(codicon(
                                    if task.open {
                                        Codicon::ChevronDown
                                    } else {
                                        Codicon::ChevronRight
                                    },
                                    theme::ICON_SIZE_SMALL,
                                    theme::MUTED,
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                                .child(task.task.title.clone()),
                                        )
                                        .when(!task.open && !task.task.reason.is_empty(), |d| {
                                            d.child(small(task.task.reason.clone()).truncate())
                                        }),
                                )
                                .test_support(),
                        )
                        .child(task_button(at, task, TaskState::Draft(0)).test_support()),
                )
                .when(task.open, |d| d.children(task_body(at, task, false))),
        );
    }
    card.test_support().into_any_element()
}

/// What the user did with a task. A dismissed one goes with the next
/// message.
fn task_over(at: &Place, task: &Suggested, latest: bool) -> Option<AnyElement> {
    let title = format!("\u{201c}{}\u{201d}", task.task.title);
    let (text, when, undo) = match task.task.state {
        TaskState::Draft(when) => (format!("Draft {title} opened"), Some(when), false),
        TaskState::Here(when) => (
            format!("{title} was put into the message box"),
            Some(when),
            false,
        ),
        TaskState::Dismissed if latest => (format!("{title} dismissed"), None, true),
        TaskState::Dismissed | TaskState::Open => return None,
    };
    let (sid, at_step) = (at.sid.clone(), task.at);
    Some(
        div()
            .id(eid("task-over", task.ix))
            .aria_label(text.clone())
            .flex()
            .items_center()
            .gap(size(theme::SPACE_10))
            .text_color(color(theme::MUTED))
            .child(codicon(
                Codicon::Lightbulb,
                theme::ICON_SIZE_SMALL,
                theme::MUTED,
            ))
            .child(div().min_w_0().truncate().child(text))
            .when(undo, |d| {
                d.child(
                    link(eid("task-undo", task.ix), "Undo")
                        .role(Role::Button)
                        .tab_index(0)
                        .on_click(act(at.shell, move |this, window, cx| {
                            this.do_task(&sid, at_step, TaskState::Open, window, cx)
                        }))
                        .test_support(),
                )
            })
            .child(div().flex_1())
            .children(when.map(|w| small(turn_time(w, &jiff::tz::TimeZone::system()).0)))
            .test_support()
            .into_any_element(),
    )
}

/// What stands over the message box of session `id`: whom it exchanges
/// messages with, the pause another session's message waits in, and messages
/// that came while it could not take them.
pub(crate) fn notes(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    cx: &mut Context<Shell>,
) -> Vec<AnyElement> {
    let shell = cx.entity().downgrade();
    let agents = agents.read(cx);
    let mut out = Vec::new();
    out.extend(crate::split_view::status(agents, id, &shell));
    for exchange in agents.exchanges_of(id) {
        // In the sender's chat the step itself is the card.
        for held in exchange.held.iter().filter(|h| h.from != *id) {
            if let Some(call) = agents.open_call(&held.from, held.request)
                && let Some(ask) = Ask::of(agents, call, cx)
            {
                out.push(paused(&shell, &call.step, ask));
            }
        }
        let Some(other) = agents.session(&exchange.other).filter(|_| exchange.allowed) else {
            continue;
        };
        let (a, b) = (id.clone(), exchange.other.clone());
        let title = &other.info.title;
        let count = format!("\u{b7} {} of {}", exchange.count, between::LIMIT);
        out.push(
            div()
                .id(ElementId::Name(format!("exchange-{}", b.0).into()))
                .aria_label(format!(
                    "Exchanges messages with \u{201c}{title}\u{201d} {count}"
                ))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .py(size(theme::SPACE_6))
                .px(size(theme::SPACE_12))
                .rounded(size(theme::RADIUS_CARD))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::PANEL))
                .child(codicon(Codicon::Mail, theme::ICON_SIZE_SMALL, theme::MUTED))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .gap_x(size(theme::SPACE_4))
                        .child("Exchanges messages with")
                        .child(name_link("exchange-name".into(), title, &b, &shell))
                        .child(count),
                )
                .child(
                    link("exchange-stop".into(), "Stop Messages")
                        .role(Role::Button)
                        .aria_label("Stop Messages")
                        .tab_index(0)
                        .flex_shrink_0()
                        .on_click(act(&shell, move |this, _, cx| {
                            this.agents
                                .update(cx, |agents, cx| agents.stop_messages(&a, &b, cx))
                        }))
                        .test_support(),
                )
                .test_support()
                .into_any_element(),
        );
    }
    out.into_iter()
        .map(|note| {
            div()
                .w_full()
                .max_w(theme::chat_width())
                .px(size(theme::SPACE_24))
                .pb(size(theme::SPACE_8))
                .child(note)
                .into_any_element()
        })
        .collect()
}

/// A row of the queue that waits for the user to start it: it came while the
/// session was closed, or its agent did not start (card 10).
pub(crate) fn kept(
    id: &SessionId,
    ix: usize,
    row: &coris_agent::QueuedMessage,
    why: &KeptWhy,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let shell = cx.entity().downgrade();
    let why = match why {
        KeptWhy::Closed => "It came while this session was closed.".to_owned(),
        KeptWhy::NoStart(reason) => format!("Its agent did not start: {reason}"),
    };
    let (start, remove) = (id.clone(), id.clone());
    let row_id = row.id;
    let results = row.message.results.as_deref();
    let results = results.map(crate::split_view::results_title);
    let label = match (&row.message.from, &results) {
        (Some(from), _) => format!("Message from \u{201c}{}\u{201d}", from.peer.title),
        (None, title) => title.clone().unwrap_or_default(),
    };
    let from = row.message.from.clone().map(|from| {
        let sender = from.clone();
        small("Message from")
            .flex_1()
            .min_w_0()
            .flex()
            .flex_wrap()
            .gap_x(size(theme::SPACE_4))
            .child(
                link(
                    eid("kept-from", ix),
                    format!("\u{201c}{}\u{201d}", from.peer.title),
                )
                .on_click(act(&shell, move |this, window, cx| {
                    this.show_step(&sender.peer.id, sender.step, window, cx)
                }))
                .test_support(),
            )
            .child(format!("\u{b7} {}", from.peer.agent))
    });
    let icon = match from {
        Some(_) => Codicon::Mail,
        None => Codicon::ListTree,
    };
    div()
        .id(eid("kept", ix))
        .role(Role::Group)
        .aria_label(format!("{label}. {why}"))
        .mb(size(theme::SPACE_6))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_5))
        .py(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_7))
                .child(codicon(icon, theme::ICON_SIZE_SMALL, theme::MUTED))
                .children(from)
                .children(results.clone()),
        )
        .children(results.is_none().then(|| {
            div()
                .id(eid("kept-text", ix))
                .max_h(gpui_kit::px(
                    theme::line(theme::TIMELINE_LINE_HEIGHT, theme::TEXT_BASE).as_f32()
                        * FOLD_LINES as f32,
                ))
                .overflow_y_scroll()
                .child(row.message.text.clone())
                .test_support()
        }))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(small(why).flex_1())
                .child(
                    button(eid("kept-start", ix), "Start Turn", Look::Fix)
                        .tab_index(0)
                        .on_click(act(&shell, move |this, _, cx| {
                            this.agents.update(cx, |a, cx| a.resume_queue(&start, cx))
                        }))
                        .test_support(),
                )
                .child(
                    button(eid("queue-remove", ix), "Remove", Look::Plain)
                        .tab_index(0)
                        .on_click(act(&shell, move |this, _, cx| {
                            this.agents
                                .update(cx, |a, cx| a.queue_remove(&remove, row_id, cx));
                        }))
                        .test_support(),
                ),
        )
        .test_support()
        .into_any_element()
}

impl Shell {
    /// A session named in a step or a message; it may be gone.
    pub(crate) fn show_session(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.agents.read(cx).session(id).is_some() {
            self.select_session(id, window, cx);
        } else {
            crate::toast::show(
                crate::toast::Toast::note("This session was deleted."),
                window,
                cx,
            );
        }
    }

    /// The step of a message in its sender's chat.
    fn show_step(&mut self, id: &SessionId, at: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.show_session(id, window, cx);
        if let Some(s) = self.agents.read(cx).session(id)
            && let Some((ix, _)) = s.conversation.step_at(at)
        {
            s.list.scroll_to_reveal_item(ix);
        }
    }

    /// Puts the keys on the first button of the card `id` waits with, when
    /// its session was opened for it.
    pub(crate) fn focus_call(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some(call) = agents.waiting_call(id) else {
            return;
        };
        let (focus, from, at) = (call.focus.clone(), call.from.clone(), call.step.at);
        if from == *id
            && let Some(s) = agents.session(id)
            && let Some((ix, _)) = s.conversation.step_at(at)
        {
            s.list.scroll_to_reveal_item(ix);
        }
        window.focus(&focus, cx);
    }

    /// The dialog for a card in a session no pane shows: it leads there and
    /// cannot answer (US2.4). False when none waits.
    pub(crate) fn show_call_elsewhere(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let agents = self.agents.read(cx);
        let Some((call, info)) = agents
            .waiting_call(id)
            .filter(|c| c.from == *id)
            .zip(agents.session(id).map(|s| &s.info))
        else {
            return false;
        };
        let agent = &info.agent_name;
        let title = match (&call.step.state, &call.step.call) {
            (StepState::Held, _) => "Messages between two sessions are paused".to_owned(),
            (_, SessionCall::List) => format!("{agent} wants to see your sessions"),
            (_, SessionCall::Read { .. }) => format!("{agent} wants to read a session"),
            (_, SessionCall::Rename { .. }) => format!("{agent} wants to rename a session"),
            (_, SessionCall::Archive) => format!("{agent} wants to archive a session"),
            (_, SessionCall::Split(proposal)) => format!(
                "{agent} wants to split its work into {}",
                coris_agent::split::sessions(proposal.parts.len())
            ),
            _ => format!("{agent} wants to send a message to a session"),
        };
        let (shell, open) = (cx.entity().downgrade(), id.clone());
        let dialog = crate::dialog::AgentPermission {
            title: title.into(),
            session: info.title.clone().into(),
            folder: between::folder_name(info).into(),
            detail: None,
            on_open: Rc::new(move |window, cx| {
                shell
                    .update(cx, |this, cx| {
                        this.select_session(&open, window, cx);
                        this.focus_call(&open, window, cx);
                    })
                    .ok();
            }),
            on_deny: None,
            on_allow: None,
        };
        crate::dialog::agent_permission(dialog, window, cx);
        true
    }

    /// "Always allow renaming": the user's own setting, then this one.
    fn always_rename(
        &mut self,
        from: &SessionId,
        request: RequestId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = coris_agent::permissions::Action::SessionRename;
        let result = self.settings.write(
            coris_settings::Scope::User,
            &format!("permissions.{}", action.key()),
            serde_json::Value::String("allow".into()),
        );
        self.after_general_write(result, window, cx);
        self.agents
            .update(cx, |a, cx| a.answer_call(from, request, Answer::Once, cx));
    }

    /// "Archive Session" on the card: what would be lost is measured again,
    /// and the card asks again when it is another (FR-009).
    fn archive_for(
        &mut self,
        from: &SessionId,
        request: RequestId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let measured = self.agents.update(cx, |a, cx| {
            let call = a.open_call_mut(from, request)?;
            let before = call.archive.loss.clone()?;
            call.archive.busy = true;
            let to = call.to()?.clone();
            cx.notify();
            Some((before, a.measure_loss(&to, cx)?, to))
        });
        let Some((before, task, to)) = measured else {
            return;
        };
        let from = from.clone();
        cx.spawn_in(window, async move |this, cx| {
            let now = task.await;
            this.update_in(cx, |this, window, cx| {
                let same = before.same(&now);
                let call = this.agents.update(cx, |a, cx| {
                    cx.notify();
                    if !same {
                        a.measured(&from, request, now.clone(), true);
                        return None;
                    }
                    a.may_archive(&from, request, cx)
                });
                if let Some(call) = call {
                    this.archive_now(call, &to, now, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn archive_now(
        &mut self,
        call: OpenCall,
        to: &SessionId,
        loss: Loss,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use coris_git::Repository as _;
        self.stop_session_runs(to, cx);
        let workdir = self.agents.update(cx, |a, cx| {
            a.mark_done(to, cx);
            a.session(to).map(|s| s.info.workdir.clone())
        });
        self.compare_session_changed(to, window, cx);
        let project = match workdir {
            Some(coris_agent::SessionWorkdir::Worktree { project, .. }) => Some(project),
            _ => None,
        };
        let remove = project.zip(loss.worktree).filter(|_| call.archive.worktree);
        let Some((project, (worktree, _))) = remove else {
            return self.agents.update(cx, |a, cx| a.archived(call, false, cx));
        };
        let task = cx.background_executor().spawn(async move {
            let repo = coris_git::GitRepository::open(&project)?;
            match loss.uncommitted {
                0 => repo.remove_worktree(&worktree),
                _ => repo.discard_worktree(&worktree),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                if let Err(e) = &result {
                    crate::toast::show(
                        crate::toast::Toast::error(format!("The worktree was not removed: {e}")),
                        window,
                        cx,
                    );
                }
                this.agents
                    .update(cx, |a, cx| a.archived(call, result.is_ok(), cx));
                this.sync_git(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// A press on a suggested task (US7). The times in `to` are given here.
    pub(crate) fn do_task(
        &mut self,
        id: &SessionId,
        at: u64,
        to: TaskState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some((info, task)) = agents.session(id).and_then(|s| {
            let (_, step) = s.conversation.step_at(at)?;
            match &step.call {
                SessionCall::Suggest(task) => Some((s.info.clone(), task.clone())),
                _ => None,
            }
        }) else {
            return;
        };
        let to = match to {
            TaskState::Draft(_) => {
                self.draft_task(&info, &task, window, cx);
                TaskState::Draft(now_millis())
            }
            TaskState::Here(_) => {
                if let Some(composer) = self.agents.read(cx).session(id).map(|s| s.composer.clone())
                {
                    composer.update(cx, |c, cx| {
                        append(c, &task.prompt, window, cx);
                        c.focus(window, cx);
                    });
                }
                TaskState::Here(now_millis())
            }
            to => to,
        };
        self.agents.update(cx, |a, cx| a.set_task(id, at, to, cx));
    }

    /// "Start Session": a New session draft with folder and prompt, not sent
    /// (US7.2).
    fn draft_task(
        &mut self,
        from: &SessionInfo,
        task: &Task,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let named = task.folder.as_ref().map(|name| {
            let path = std::path::Path::new(name);
            let real = path.canonicalize().ok();
            let found = self.workspace.projects.iter().find(|p| {
                p.name == *name
                    || p.root == path
                    || (real.is_some() && p.root.canonicalize().ok() == real)
            });
            found.map(|p| p.root.clone())
        });
        let elsewhere = matches!(named, Some(None));
        let folder = named.flatten().unwrap_or_else(|| from.folder.clone());
        self.open_draft(Some(folder), window, cx);
        if let Some(draft) = self.draft.clone() {
            draft.update(cx, |draft, cx| {
                draft.suggest_task(from, &task.prompt, elsewhere, window, cx)
            });
        }
    }
}

/// `text` after what a message box holds.
pub(crate) fn append(
    input: &mut gpui_kit::component::input::TextareaState,
    text: &str,
    window: &mut Window,
    cx: &mut Context<gpui_kit::component::input::TextareaState>,
) {
    let draft = input.value();
    input.set_cursor_position(crate::chat::end_of(&draft), window, cx);
    let gap = match draft.trim().is_empty() {
        true => "",
        false => "\n\n",
    };
    input.insert(format!("{gap}{text}"), window, cx);
}
