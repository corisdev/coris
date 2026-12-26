//! A split in the chat (`090`): the card that asks, the line over the
//! message box of the session that proposed it, its parts' first message and
//! their results. What happens is decided in
//! [`crate::agent_sessions::split`].

use std::time::Instant;

use coris_agent::between::Answer;
use coris_agent::permissions::Mode;
use coris_agent::split::{
    Draft, DraftPart, Outcome, PartAgent, PartOf, PartResult, PartState, Results, modes_under,
    sessions, short, still_works, titles,
};
use coris_agent::{OutgoingMessage, PermissionKind, RequestId, SendState, SessionId};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Role, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity, Window,
    anchored, deferred, div,
};

use crate::Shell;
use crate::agent_sessions::between::OpenCall;
use crate::agent_sessions::split::{SplitCall, SplitMenu, part_agents};
use crate::agent_sessions::{AgentSessions, SessionView, duration_text};
use crate::chat::{act, eid, link, turn_time};
use crate::icons::{Codicon, codicon};
use crate::permissions_view::mode_label;
use crate::review_card::Look;
use crate::session_messages::{Place, frame, name_link, not_read, press, small};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot, spinning};

/// A proposal that waits, as its card shows it.
pub(crate) struct Ask {
    from: SessionId,
    request: RequestId,
    agent: String,
    reason: String,
    draft: Draft,
    edit: Option<(usize, Entity<TextareaState>)>,
    menu: Option<SplitMenu>,
    agents: Vec<PartAgent>,
    modes: Vec<Mode>,
    shown: Instant,
    focus: FocusHandle,
    scroll: ScrollHandle,
    bar: AnyElement,
    mono: SharedString,
}

impl Ask {
    /// None for another call, and until git was read.
    pub(crate) fn of(agents: &AgentSessions, call: &OpenCall, cx: &App) -> Option<Ask> {
        let coris_agent::between::SessionCall::Split(proposal) = &call.step.call else {
            return None;
        };
        let info = &agents.session(&call.from)?.info;
        Some(Ask {
            from: call.from.clone(),
            request: call.step.id,
            agent: info.agent_name.clone(),
            reason: proposal.reason.clone(),
            draft: call.split.draft.clone()?,
            edit: call.split.edit.as_ref().map(|e| (e.part, e.input.clone())),
            menu: call.split.menu,
            agents: part_agents(agents, cx),
            modes: modes_under(agents.mode_of(info)),
            shown: call.shown,
            focus: call.focus.clone(),
            scroll: call.scroll.clone(),
            bar: crate::scrollbars::top_dropdown(&call.scroll, cx).into_any_element(),
            mono: Fonts::mono(cx),
        })
    }

    /// A press that changes the card.
    fn change(
        &self,
        shell: &WeakEntity<Shell>,
        f: impl Fn(&mut SplitCall, &mut Draft) + Clone + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let (shell, from, request) = (shell.clone(), self.from.clone(), self.request);
        move |_, cx| {
            shell
                .update(cx, |this, cx| {
                    this.agents
                        .update(cx, |a, cx| a.edit_split(&from, request, cx, f.clone()))
                })
                .ok();
        }
    }
}

/// The id of something of part `ix`, which is number `ix + 1` on the card.
fn part_id(what: &str, ix: usize) -> ElementId {
    eid(what, ix + 1)
}

fn line() -> Div {
    div().h(gpui_kit::px(1.)).bg(color(theme::BORDER_STRONG))
}

fn warning(text: impl IntoElement) -> Div {
    div()
        .flex()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::WARNING))
        .child(codicon(
            Codicon::Warning,
            theme::ICON_SIZE_SMALL,
            theme::WARNING,
        ))
        .child(div().flex_1().min_w_0().child(text))
}

fn action(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    link(id.into(), label)
        .role(Role::Button)
        .tab_index(0)
        .aria_label(label)
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_size(theme::text(theme::TEXT_SM))
}

/// "Claude Code wants to split this work into 3 sessions" (cards 1, 2, 8).
pub(crate) fn card(at: &Place, ask: Ask) -> AnyElement {
    let head = format!(
        "{} wants to split this work into {}",
        ask.agent,
        sessions(ask.draft.parts.len())
    );
    let shell = at.shell;
    let parts: Vec<AnyElement> = (ask.draft.parts.iter().enumerate())
        .map(|(ix, part)| match part.removed {
            true => removed(&ask, ix, part, shell),
            false => one(&ask, ix, part, shell),
        })
        .collect();
    let (from, request) = (ask.from.clone(), ask.request);
    let start_label = format!(
        "Start {} Session{}",
        ask.draft.left(),
        if ask.draft.left() == 1 { "" } else { "s" }
    );
    let ready = ask.draft.can_start();
    let start = press(
        "split-start",
        &start_label,
        if ready { Look::Fix } else { Look::Plain },
        ask.shown,
        shell,
        move |this, window, cx| this.start_parts(&from, request, window, cx),
    )
    .tab_index(0)
    .when(!ready, |b| {
        b.text_color(color(theme::SUBTLE)).cursor_default()
    });
    let (from, request) = (ask.from.clone(), ask.request);
    let deny = press(
        "call-deny",
        "Deny",
        Look::Plain,
        ask.shown,
        shell,
        move |this, _, cx| {
            this.agents
                .update(cx, |a, cx| a.answer_call(&from, request, Answer::Deny, cx))
        },
    )
    .tab_index(0);
    let on = |of: &str| {
        div()
            .font_family(ask.mono.clone())
            .text_size(theme::code(theme::TEXT_SM))
            .child(of.to_owned())
    };
    let escape = ask.change(shell, |call, _| call.menu = None);
    let menu_open = ask.menu.is_some();
    let uncommitted = match ask.draft.uncommitted {
        0 => None,
        1 => Some("1 uncommitted file is not in these sessions.".to_owned()),
        n => Some(format!("{n} uncommitted files are not in these sessions.")),
    };
    frame(eid("call-card", at.ix), head.clone())
        .track_focus(&ask.focus)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if menu_open && event.keystroke.key == "escape" {
                cx.stop_propagation();
                escape(window, cx);
            }
        })
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(head),
        )
        .children((!ask.reason.is_empty()).then(|| div().child(ask.reason.clone())))
        .child(
            div()
                .relative()
                .child(
                    div()
                        .id("split-parts")
                        .max_h(size(theme::SPLIT_PARTS_HEIGHT))
                        .overflow_y_scroll()
                        .track_scroll(&ask.scroll)
                        .flex()
                        .flex_col()
                        .gap(size(theme::SPACE_10))
                        .children(parts)
                        .test_support(),
                )
                .child(ask.bar),
        )
        .child(line())
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(div().text_color(color(theme::MUTED)).child("Mode"))
                .child(mode_chip(&ask.draft, &ask.modes, ask.menu, {
                    let toggle = ask_toggle(shell, &ask.from, ask.request, SplitMenu::Mode);
                    let list = mode_menu(shell, &ask.from, ask.request, &ask.draft, &ask.modes);
                    (toggle, list)
                }))
                .child(div().flex_1())
                .child(
                    small("from")
                        .flex()
                        .gap(size(theme::SPACE_4))
                        .child(on(short(&ask.draft.commit)))
                        .children((ask.draft.base != ask.draft.commit).then_some("on"))
                        .children(
                            (ask.draft.base != ask.draft.commit).then(|| on(&ask.draft.base)),
                        ),
                ),
        )
        .children(uncommitted.map(|text| {
            warning(text.clone())
                .id("split-uncommitted")
                .aria_label(text)
                .test_support()
        }))
        .child(small(
            "Each runs in its own worktree and uses the plan of its agent. When all are done, their results come back here and start a turn.",
        ))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(size(theme::SPACE_8))
                .child(start.test_support())
                .child(deny.test_support()),
        )
        .test_support()
        .into_any_element()
}

fn title(ix: usize, part: &DraftPart) -> Stateful<Div> {
    div()
        .id(part_id("split-title", ix))
        .aria_label(part.title.clone())
        .flex_1()
        .min_w(size(theme::SPLIT_TITLE_WIDTH))
        .child(part.title.clone())
}

fn number(ix: usize) -> Div {
    div()
        .w(size(theme::SPLIT_NUMBER_WIDTH))
        .flex_shrink_0()
        .text_color(color(theme::MUTED))
        .child((ix + 1).to_string())
}

/// "3 ~~Refund docs~~ Removed Undo".
fn removed(ask: &Ask, ix: usize, part: &DraftPart, shell: &WeakEntity<Shell>) -> AnyElement {
    let undo = ask.change(shell, move |_, draft| draft.parts[ix].removed = false);
    div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(number(ix))
        .child(
            title(ix, part)
                .line_through()
                .text_color(color(theme::MUTED))
                .test_support(),
        )
        .child(small("Removed"))
        .child(
            action(part_id("split-undo", ix), "Undo")
                .on_click(move |_, window, cx| undo(window, cx))
                .test_support(),
        )
        .into_any_element()
}

type Press = Box<dyn Fn(&mut Window, &mut App)>;

fn ask_toggle(
    shell: &WeakEntity<Shell>,
    from: &SessionId,
    request: RequestId,
    menu: SplitMenu,
) -> Press {
    let (shell, from) = (shell.clone(), from.clone());
    Box::new(move |_, cx| {
        shell
            .update(cx, |this, cx| {
                this.agents.update(cx, |a, cx| {
                    a.edit_split(&from, request, cx, |call, _| {
                        call.menu = (call.menu != Some(menu)).then_some(menu)
                    })
                })
            })
            .ok();
    })
}

/// A chip that opens a menu under it.
fn menu_chip(
    id: ElementId,
    label: String,
    name: String,
    open: bool,
    toggle: Press,
    list: Option<AnyElement>,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(format!("{id}-box").into()))
        .flex_shrink_0()
        .child(
            chip()
                .id(id)
                .role(Role::Button)
                .aria_label(name)
                .aria_expanded(open)
                .tab_index(0)
                .cursor_pointer()
                .child(label)
                .child(codicon(
                    Codicon::ChevronDown,
                    theme::ICON_SIZE_SMALL,
                    theme::MUTED,
                ))
                .on_click(move |_, window, cx| toggle(window, cx))
                .test_support(),
        )
        .children(list.filter(|_| open))
}

fn mode_chip(
    draft: &Draft,
    modes: &[Mode],
    menu: Option<SplitMenu>,
    (toggle, list): (Press, AnyElement),
) -> AnyElement {
    let label = mode_label(draft.mode).to_owned();
    if modes.len() < 2 {
        return chip()
            .id("split-mode")
            .aria_label(format!("Mode: {label}"))
            .child(label)
            .test_support()
            .into_any_element();
    }
    menu_chip(
        "split-mode".into(),
        label.clone(),
        format!("Mode: {label}"),
        menu == Some(SplitMenu::Mode),
        toggle,
        Some(list),
    )
    .into_any_element()
}

/// The frame of a menu of the card. A press beside it closes it.
fn menu(
    id: &'static str,
    shell: &WeakEntity<Shell>,
    from: &SessionId,
    request: RequestId,
    rows: Vec<AnyElement>,
) -> AnyElement {
    let (shell, from) = (shell.clone(), from.clone());
    let list = div()
        .id(id)
        .w(size(theme::SPLIT_MENU_WIDTH))
        .py(size(theme::SPACE_5))
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .shadow_lg()
        .occlude()
        .on_mouse_down_out(move |_, _, cx| {
            shell
                .update(cx, |this, cx| {
                    this.agents.update(cx, |a, cx| {
                        a.edit_split(&from, request, cx, |call, _| call.menu = None)
                    })
                })
                .ok();
        })
        .children(rows);
    deferred(
        anchored()
            .snap_to_window()
            .child(div().pt(size(theme::SPACE_4)).child(list.test_support())),
    )
    .into_any_element()
}

fn menu_row(id: String, label: String, current: bool, why: Option<&'static str>) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .aria_label(match why {
            Some(why) => format!("{label}, {why}"),
            None => label.clone(),
        })
        .h(theme::room(theme::ROW_HEIGHT_COMPACT, theme::TEXT_BASE))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .text_color(color(match why {
            Some(_) => theme::SUBTLE,
            None => theme::FOREGROUND_BRIGHT,
        }))
        .when(why.is_none(), |r| {
            r.role(Role::Button)
                .tab_index(0)
                .cursor_pointer()
                .hover(|r| r.bg(color(theme::BORDER_STRONG)))
        })
        .child(
            div()
                .w(size(theme::ICON_SIZE_SMALL))
                .flex_shrink_0()
                .children(
                    current
                        .then(|| codicon(Codicon::Check, theme::ICON_SIZE_SMALL, theme::PRIMARY)),
                ),
        )
        .child(div().flex_1().min_w_0().truncate().child(label))
        .children(why.map(|why| div().text_size(theme::text(theme::TEXT_SM)).child(why)))
}

fn mode_menu(
    shell: &WeakEntity<Shell>,
    from: &SessionId,
    request: RequestId,
    draft: &Draft,
    modes: &[Mode],
) -> AnyElement {
    let rows = modes
        .iter()
        .map(|mode| {
            let (mode, from, shell) = (*mode, from.clone(), shell.clone());
            let label = mode_label(mode);
            menu_row(
                format!("split-mode-{}", mode.key()),
                label.to_owned(),
                mode == draft.mode,
                None,
            )
            .on_click(act(&shell, move |this, _, cx| {
                this.agents.update(cx, |a, cx| {
                    a.edit_split(&from, request, cx, |call, draft| {
                        draft.mode = mode;
                        call.menu = None;
                    })
                })
            }))
            .test_support()
            .into_any_element()
        })
        .collect();
    menu("split-mode-menu", shell, from, request, rows)
}

/// The agents a part can be given to (card 2).
fn agent_menu(ask: &Ask, ix: usize, shell: &WeakEntity<Shell>) -> AnyElement {
    let rows = ask
        .agents
        .iter()
        .map(|agent| {
            let current = agent.id == ask.draft.parts[ix].agent.id;
            let why = agent.cannot.map(|c| c.word());
            let to = agent.clone();
            let give = ask.change(shell, move |call, draft| {
                draft.parts[ix].agent = to.clone();
                call.menu = None;
            });
            menu_row(
                format!("split-agent-{}-{}", ix + 1, agent.id),
                agent.name.clone(),
                current,
                why,
            )
            .when(why.is_none(), |r| {
                r.on_click(move |_, window, cx| give(window, cx))
            })
            .test_support()
            .into_any_element()
        })
        .collect();
    menu("split-agent-menu", shell, &ask.from, ask.request, rows)
}

/// A part: its title, agent and branch, and its whole prompt.
fn one(ask: &Ask, ix: usize, part: &DraftPart, shell: &WeakEntity<Shell>) -> AnyElement {
    let (from, request) = (ask.from.clone(), ask.request);
    let editing = (ask.edit.as_ref()).and_then(|(p, input)| (*p == ix).then(|| input.clone()));
    let open = ask.menu == Some(SplitMenu::Agent(ix));
    let problem = part.agent.problem();
    let agent = menu_chip(
        part_id("split-agent", ix),
        part.agent.name.clone(),
        format!("Agent of {}: {}", part.title, part.agent.name),
        open,
        ask_toggle(shell, &ask.from, ask.request, SplitMenu::Agent(ix)),
        open.then(|| agent_menu(ask, ix, shell)),
    );
    let remove = move |call: &mut SplitCall, draft: &mut Draft| {
        draft.parts[ix].removed = true;
        call.menu = None;
        call.edit.take_if(|e| e.part == ix);
    };
    let (by_press, by_key) = (ask.change(shell, remove), ask.change(shell, remove));
    let leave = ask.change(shell, |call, _| call.edit = None);
    let is_edited = editing.is_some();
    let sunken = div()
        .ml(size(theme::SPACE_20))
        .py(size(theme::SPACE_7))
        .px(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .bg(color(theme::SUNKEN))
        .text_color(color(theme::FOREGROUND_BRIGHT));
    let id = part_id("split-prompt", ix);
    let prompt = match editing {
        // The field brings its own space around the text, which then stays
        // where it was.
        Some(input) => sunken
            .id(id)
            .p_0()
            .border_color(color(theme::PRIMARY))
            .child(
                Textarea::new(&input)
                    .appearance(false)
                    .text_size(theme::text(theme::TEXT_BASE))
                    .line_height(gpui_kit::phi()),
            ),
        None => sunken
            .id(id)
            .role(Role::Button)
            .aria_label(part.prompt.clone())
            .tab_index(0)
            .cursor_text()
            .border_color(color(theme::SUNKEN))
            .child(part.prompt.clone())
            .on_click(act(shell, move |this, window, cx| {
                this.edit_part(&from, request, ix, window, cx)
            })),
    };
    div()
        .id(part_id("split-part", ix))
        .role(Role::Group)
        .aria_label(format!("Part {}: {}", ix + 1, part.title))
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(size(theme::SPACE_6))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            match event.keystroke.key.as_str() {
                "escape" if is_edited => leave(window, cx),
                "delete" | "backspace" if !is_edited => by_key(window, cx),
                _ => return,
            }
            cx.stop_propagation();
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(number(ix))
                .child(
                    title(ix, part)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .test_support(),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .child(agent.when(problem.is_some(), |chip| {
                            chip.rounded(size(theme::RADIUS_ICON_BUTTON))
                                .border_1()
                                .border_color(color(theme::DANGER))
                        }))
                        .child(
                            div()
                                .id(part_id("split-remove", ix))
                                .role(Role::Button)
                                .aria_label("Remove this part")
                                .tab_index(0)
                                .size(size(theme::SESSIONS_ICON_BUTTON))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(size(theme::RADIUS_ICON_BUTTON))
                                .cursor_pointer()
                                .hover(|b| b.bg(color(theme::BORDER_STRONG)))
                                .child(codicon(
                                    Codicon::Close,
                                    theme::ICON_SIZE_SMALL,
                                    theme::MUTED,
                                ))
                                .tooltip(|window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new("Remove this part")
                                        .build(window, cx)
                                })
                                .on_click(move |_, window, cx| by_press(window, cx))
                                .test_support(),
                        ),
                ),
        )
        .child(
            div()
                .ml(size(theme::SPACE_20))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .text_color(color(theme::MUTED))
                .child(codicon(
                    Codicon::GitBranch,
                    theme::ICON_SIZE_SMALL,
                    theme::MUTED,
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(ask.mono.clone())
                        .text_size(theme::code(theme::TEXT_SM))
                        .child(part.branch.clone()),
                ),
        )
        .child(prompt.test_support())
        .children(problem.map(|text| {
            div()
                .id(part_id("split-problem", ix))
                .aria_label(text.clone())
                .ml(size(theme::SPACE_20))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::DANGER))
                .child(text)
                .test_support()
        }))
        .test_support()
        .into_any_element()
}

/// The dot or the turning ring of a part.
pub(crate) fn state_icon(state: &PartState) -> AnyElement {
    let token = match state {
        PartState::Done => theme::SUCCESS,
        PartState::NeedsUser => theme::WARNING,
        PartState::Failed(_) | PartState::NotStarted(_) => theme::DANGER,
        PartState::Stopped => theme::MUTED,
        PartState::Starting | PartState::SettingUp { .. } | PartState::Working => {
            return spinning(
                codicon(Codicon::Loading, theme::ICON_SIZE_SMALL, theme::AGENT),
                "split-working",
            );
        }
    };
    dot(token, theme::DOT_SIZE).into_any_element()
}

/// What a part wants of the user.
fn wants(agents: &AgentSessions, session: &SessionView) -> &'static str {
    if session.pending_question().is_some() {
        return "Asks a question";
    }
    match session.pending_request() {
        Some(r) if r.command.is_some() || r.kind == PermissionKind::Command => {
            "Wants to run a command"
        }
        Some(r) if r.kind == PermissionKind::Edit => "Wants to change a file",
        Some(r) if r.kind == PermissionKind::Plan => "Its plan waits for you",
        Some(_) => "Waits for your answer",
        None if agents.waiting_call(&session.info.id).is_some() => "Waits for your answer",
        None => "The setup of its worktree needs you",
    }
}

/// "Working · 2m", "Wants to run a command".
fn words(agents: &AgentSessions, state: &PartState, session: Option<&SessionView>) -> String {
    match (state, session) {
        (PartState::NeedsUser, Some(s)) => wants(agents, s).to_owned(),
        (PartState::Working, Some(s)) => match s.running_since {
            Some(since) => format!(
                "Working \u{b7} {}",
                duration_text(since.elapsed().as_secs())
            ),
            None => state.word(),
        },
        (PartState::Failed(why) | PartState::NotStarted(why), _) => {
            format!("{}: {why}", state.word())
        }
        _ => state.word(),
    }
}

/// "3 parts · 1 done, 1 working, 1 needs you" over the message box of the
/// session that proposed them (cards 4, 10). Nothing when neither of its
/// actions is left.
pub(crate) fn status(
    agents: &AgentSessions,
    id: &SessionId,
    shell: &WeakEntity<Shell>,
) -> Option<AnyElement> {
    let session = agents.session(id)?;
    let split = session.info.split.as_ref()?;
    let states = agents.parts_of(id);
    let send = agents.can_send_results(id);
    let stop = agents.can_stop_parts(id);
    if !send && !stop {
        return None;
    }
    let text = split.line(&states);
    let mut counts = div()
        .id("split-line")
        .role(Role::Button)
        .aria_label(text)
        .aria_expanded(session.split_open)
        .tab_index(0)
        .flex_1()
        .min_w_0()
        .flex()
        .flex_wrap()
        .cursor_pointer()
        .child(format!(
            "{} part{} \u{b7}\u{a0}",
            split.parts.len(),
            if split.parts.len() == 1 { "" } else { "s" }
        ));
    let groups = split.counts(&states);
    for (n, (text, needs)) in groups.iter().enumerate() {
        let end = if n + 1 == groups.len() { "" } else { ",\u{a0}" };
        counts = counts.child(
            div()
                .flex()
                .child(
                    div()
                        .when(*needs, |d| d.text_color(color(theme::WARNING)))
                        .child(text.clone()),
                )
                .child(end),
        );
    }
    let toggle = id.clone();
    let counts = counts.on_click(act(shell, move |this, _, cx| {
        this.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(&toggle) {
                s.split_open = !s.split_open;
            }
            cx.notify();
        })
    }));
    let (sender, stopper) = (id.clone(), id.clone());
    let list = session.split_open.then(|| {
        let rows = split.parts.iter().zip(&states).enumerate();
        div()
            .pt(size(theme::SPACE_8))
            .w_full()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .children(rows.map(|(ix, (part, state))| {
                let to = part.session.clone();
                let theirs = to.as_ref().and_then(|id| agents.session(id));
                let text = words(agents, state, theirs);
                div()
                    .id(part_id("split-row", ix))
                    .aria_label(format!("{}: {text}", part.title))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .child(state_icon(state))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(part.title.clone()),
                    )
                    .child(
                        small(text)
                            .min_w_0()
                            .truncate()
                            .when(*state == PartState::NeedsUser, |d| {
                                d.text_color(color(theme::WARNING))
                            }),
                    )
                    .children(to.filter(|_| theirs.is_some()).map(|to| {
                        action(part_id("split-open", ix), "Open")
                            .on_click(act(shell, move |this, window, cx| {
                                this.show_session(&to, window, cx)
                            }))
                            .test_support()
                    }))
                    .test_support()
            }))
    });
    Some(
        div()
            .py(size(theme::SPACE_7))
            .px(size(theme::SPACE_12))
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::PANEL))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_y(size(theme::SPACE_4))
            .gap_x(size(theme::SPACE_12))
            .child(codicon(
                Codicon::ListTree,
                theme::ICON_SIZE_SMALL,
                theme::MUTED,
            ))
            .child(counts.test_support())
            .children(send.then(|| {
                action("split-send", "Send Results Now")
                    .on_click(act(shell, move |this, _, cx| {
                        this.agents.update(cx, |a, cx| a.send_results(&sender, cx))
                    }))
                    .test_support()
            }))
            .children(stop.then(|| {
                action("split-stop", "Stop All Parts")
                    .on_click(act(shell, move |this, _, cx| {
                        this.agents.update(cx, |a, cx| a.stop_parts(&stopper, cx))
                    }))
                    .test_support()
            }))
            .children(list)
            .into_any_element(),
    )
}

/// What the lead gave a part to do (card 5): not a bubble of the user's.
pub(crate) fn prompt(
    at: &Place,
    message: &OutgoingMessage,
    part: Option<&PartOf>,
    when: u64,
    state: &SendState,
    font: f32,
    tools: Option<AnyElement>,
) -> Stateful<Div> {
    let by = message.proposed_by.as_ref();
    let by = by.map_or(String::new(), |p| p.agent.clone());
    let who = format!("Prompt by {by}, started by you");
    let (time, _) = turn_time(when, &jiff::tz::TimeZone::system());
    div()
        .id(eid("entry", at.ix))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_8))
        .children(part.map(|part| {
            muted()
                .id("part-of")
                .aria_label(format!(
                    "Part {} of {} of \u{201c}{}\u{201d}",
                    part.number, part.of, part.lead.title
                ))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(size(theme::SPACE_6))
                .child(codicon(
                    Codicon::ListTree,
                    theme::ICON_SIZE_SMALL,
                    theme::MUTED,
                ))
                .child(format!("Part {} of {} of", part.number, part.of))
                .child(name_link(
                    "part-lead".into(),
                    &part.lead.title,
                    &part.lead.id,
                    at.shell,
                ))
                .test_support()
        }))
        .child(
            block()
                .id("part-prompt")
                .aria_label(format!("{who}. {}", message.text))
                .when(*state == SendState::Sending, |b| {
                    b.opacity(theme::OPACITY_SENDING)
                })
                .child(head(who, time))
                .child(
                    div()
                        .text_size(size(font))
                        .child(gpui_kit::base::SelectableText::new(
                            eid("part-prompt-text", at.ix),
                            message.text.clone(),
                        )),
                )
                .test_support(),
        )
        .children(tools)
        .children(not_read(at, "Not sent", state))
}

fn block() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_8))
        .py(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
}

/// [`small`] around more than a text.
fn muted() -> Div {
    div()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
}

fn head(text: String, time: String) -> Div {
    muted()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_7))
        .child(codicon(
            Codicon::ListTree,
            theme::ICON_SIZE_SMALL,
            theme::MUTED,
        ))
        .child(div().flex_1().min_w_0().child(text))
        .child(time)
}

/// "Results of 3 parts · sent by you": over the parts and in the queue.
pub(crate) fn results_title(results: &Results) -> String {
    match results.by_user {
        true => format!("{} \u{b7} sent by you", results.title()),
        false => results.title(),
    }
}

/// What the parts did, in the chat of the session that proposed them (cards
/// 6, 7): not a bubble of the user's.
pub(crate) fn results(
    at: &Place,
    results: &Results,
    when: u64,
    state: &SendState,
    mono: &SharedString,
    font: f32,
    tools: Option<AnyElement>,
) -> Stateful<Div> {
    let ix = at.ix;
    let (time, _) = turn_time(when, &jiff::tz::TimeZone::system());
    let title = results_title(results);
    let mut card = block()
        .id(eid("results", ix))
        .aria_label(title.clone())
        .when(*state == SendState::Sending, |b| {
            b.opacity(theme::OPACITY_SENDING)
        })
        .child(head(title, time));
    for (n, part) in results.parts.iter().enumerate() {
        if n > 0 {
            card = card.child(line());
        }
        card = card.child(result(at, n, part, mono, font));
    }
    if !results.shared.is_empty() {
        card = card.child(line());
    }
    for (n, (file, by)) in results.shared.iter().enumerate() {
        let text = format!("{} was changed by {}.", file.display(), titles(by));
        card = card.child(
            warning(text.clone())
                .id(ElementId::Name(format!("results-{ix}-shared-{n}").into()))
                .aria_label(text)
                .test_support(),
        );
    }
    if let Some(text) = still_works(&results.working) {
        card = card.child(
            small(text.clone())
                .id(ElementId::Name(format!("results-{ix}-working").into()))
                .aria_label(text)
                .test_support(),
        );
    }
    div()
        .id(eid("entry", ix))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_4))
        .child(card.test_support())
        .children(tools)
        .children(not_read(at, "Not read yet", state))
}

/// One part of the results.
fn result(at: &Place, n: usize, part: &PartResult, mono: &SharedString, font: f32) -> AnyElement {
    let id = |what: &str| ElementId::Name(format!("results-{}-{what}-{}", at.ix, n + 1).into());
    let token = match part.outcome {
        Outcome::Done => theme::SUCCESS,
        Outcome::Stopped => theme::MUTED,
        Outcome::Failed(_) | Outcome::NotStarted(_) => theme::DANGER,
    };
    let to = part.session.clone();
    let title = match to.clone() {
        Some(to) => link(id("open"), part.title.clone())
            .role(Role::Button)
            .tab_index(0)
            .aria_label(part.title.clone())
            .on_click(act(at.shell, move |this, window, cx| {
                this.show_session(&to, window, cx)
            })),
        None => div().id(id("open")).child(part.title.clone()),
    };
    let size_of = &part.size;
    let change = match size_of.files {
        0 => div().child("No changes"),
        files => div()
            .flex()
            .flex_wrap()
            .gap_x(size(theme::SPACE_4))
            .child(
                div()
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_SM))
                    .child(part.branch.clone()),
            )
            .child("\u{b7}")
            .children((size_of.added > 0).then(|| {
                div()
                    .text_color(color(theme::SUCCESS))
                    .child(format!("+{}", size_of.added))
            }))
            .children((size_of.removed > 0).then(|| {
                div()
                    .text_color(color(theme::DANGER))
                    .child(format!("\u{2212}{}", size_of.removed))
            }))
            .child(format!(
                "\u{b7} {files} file{}",
                if files == 1 { "" } else { "s" }
            )),
    };
    let started = !matches!(part.outcome, Outcome::NotStarted(_));
    let review = (to.clone()).filter(|_| size_of.files > 0 || size_of.uncommitted > 0);
    let whole = to.filter(|_| part.cut);
    div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_4))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(dot(token, theme::DOT_SIZE))
                .child(title.flex_1().min_w_0().test_support())
                .child(small(format!(
                    "{} \u{b7} {}",
                    part.agent,
                    part.outcome.word()
                ))),
        )
        .child(
            div()
                .pl(size(theme::DOT_SIZE + theme::SPACE_8))
                .flex()
                .flex_col()
                .items_start()
                .gap(size(theme::SPACE_4))
                .children(part.outcome.reason().map(|why| small(why.to_owned())))
                .children(started.then(|| muted().child(change)))
                .children((!part.answer.is_empty()).then(|| {
                    div()
                        .w_full()
                        .text_size(size(font))
                        .child(gpui_kit::base::SelectableText::new(
                            id("answer"),
                            part.answer.clone(),
                        ))
                }))
                .children(whole.map(|to| {
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .child(small("Shortened for the message").flex_1())
                        .child(
                            action(id("whole"), "Whole answer")
                                .on_click(act(at.shell, move |this, window, cx| {
                                    this.show_session(&to, window, cx)
                                }))
                                .test_support(),
                        )
                }))
                .children(size_of.uncommitted_text().map(|text| {
                    small(text.clone())
                        .id(id("uncommitted"))
                        .aria_label(text)
                        .text_color(color(theme::WARNING))
                        .test_support()
                }))
                .children(review.map(|to| {
                    action(id("review"), "Review Changes")
                        .on_click(act(at.shell, move |this, window, cx| {
                            this.show_session(&to, window, cx);
                            this.open_review(&to, window, cx)
                        }))
                        .test_support()
                })),
        )
        .into_any_element()
}
