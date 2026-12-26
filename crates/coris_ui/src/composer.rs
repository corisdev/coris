//! Composer: one rounded field with the session's agent, model and mode on
//! its bottom row (`027` contracts/ui.md, R15). ⏎ sends, ⇧⏎ adds a line;
//! while a turn runs, Send is Stop. The model and mode buttons open their
//! popups (`Main.dc.html` @ `c31c1b2`); ⇧⇥ switches to the next mode.
//! A slash, or the Commands button, opens the agent's commands and skills.

use coris_agent::{
    ConfigChoice, ConfigKind, ModeChoice, OwnControl, QueueKind, SessionId, SessionInfo,
    SessionState, SlashCommand, matching_commands,
};
use std::collections::BTreeSet;

use gpui_kit::component::input::{Position, Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClickEvent, Context, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, deferred, div,
};

use crate::Shell;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, dot};

const STARTING: &str = "Starting\u{2026}";

/// Why the composer does not take a message, if it does not.
pub fn disabled_reason(info: &SessionInfo) -> Option<&'static str> {
    if info.in_terminal {
        return Some(crate::agent_sessions::CONTINUING_IN_TERMINAL);
    }
    match &info.state {
        // Opened again: what is sent waits for the agent (`088` US2.7).
        SessionState::Starting if info.agent_session_id.is_some() => None,
        SessionState::Starting => Some(STARTING),
        SessionState::Failed { .. } => Some("The session failed: retry it from its row"),
        _ => None,
    }
}

gpui_kit::actions!(
    composer,
    [
        NextMode,
        SteerSend,
        SendAndFollow,
        CommandUp,
        CommandDown,
        PickCommand,
        CompleteCommand,
        CloseCommands
    ]
);

/// Shift Tab in the composer switches modes. Bound in the composer's own
/// context, after the input's bindings, so it wins over the input's
/// outdent there and nowhere else. While the commands menu is open, the
/// arrows move in it, ⏎ and ⇥ pick, Esc closes it.
pub fn init(cx: &mut gpui_kit::App) {
    use gpui_kit::KeyBinding;
    const MENU: Option<&str> = Some("Commands > Input");
    cx.bind_keys([
        KeyBinding::new("shift-tab", NextMode, Some("Composer > Input")),
        KeyBinding::new("alt-enter", SteerSend, Some("Composer > Input")),
        // Turns following on, then sends (`030` R6).
        KeyBinding::new("ctrl-enter", SendAndFollow, Some("Composer > Input")),
        KeyBinding::new("up", CommandUp, MENU),
        KeyBinding::new("down", CommandDown, MENU),
        KeyBinding::new("enter", PickCommand, MENU),
        KeyBinding::new("tab", CompleteCommand, MENU),
        KeyBinding::new("escape", CloseCommands, MENU),
    ]);
}

/// The Agent map (`049` US6): the main agent with its context, then each
/// running sub-agent with what it does now; a row opens Context or the
/// sub-agent's transcript.
fn agent_map(
    info: &SessionInfo,
    agents: &[crate::subagents::Subagent],
    in_context: Option<u64>,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let now = coris_agent::now_millis();
    let id = info.id.clone();
    let row = |row_id: gpui_kit::SharedString| {
        div()
            .id(row_id)
            .relative()
            .py(size(theme::SPACE_7))
            .pr(size(theme::SPACE_12))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_10))
            .rounded(size(theme::RADIUS_BUTTON))
            .cursor_pointer()
            .hover(|r| r.bg(color(theme::SELECTED)))
    };
    let lines = |first: String, second: String| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_2))
            .child(
                div()
                    .truncate()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(first),
            )
            .child(
                div()
                    .truncate()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(second),
            )
    };
    let side = |value: String, label: String| {
        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_end()
            .text_size(theme::text(theme::TEXT_SM))
            .child(
                div()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(value),
            )
            .child(div().text_color(color(theme::MUTED)).child(label))
    };
    let main_state = if info.state == SessionState::NeedsApproval {
        "waiting for you"
    } else if info.state.is_live_turn() {
        "working"
    } else {
        "idle"
    };
    let context_id = id.clone();
    let main = row("agent-map-main".into())
        .pl(size(theme::SPACE_14))
        .child(dot(theme::AGENT, theme::SUBAGENT_STATE_DOT))
        .child(lines(
            info.title.clone(),
            format!("Main agent \u{b7} {} \u{b7} {main_state}", info.agent_name),
        ))
        .children(
            in_context.map(|n| side(crate::context_panel::context_tokens(n), "in context".into())),
        )
        .child(codicon(
            Codicon::ChevronRight,
            theme::ICON_SIZE_SMALL,
            theme::SUBTLE,
        ))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.agents
                .update(cx, |a, cx| a.open_context(&context_id, cx));
        }))
        .test_support();
    let rows = agents.iter().enumerate().map(|(n, agent)| {
        let (sid, child) = (id.clone(), agent.id.clone());
        row(format!("agent-map-{n}").into())
            .pl(size(theme::AGENT_MAP_INDENT))
            // The tree line from the main agent.
            .child(
                div()
                    .absolute()
                    .left(size(theme::AGENT_MAP_TREE_X))
                    .top(size(-14.))
                    .w(size(theme::SPACE_12))
                    .h(size(30.))
                    .border_l_1()
                    .border_b_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .rounded_bl(size(theme::RADIUS_BUTTON)),
            )
            .child(crate::subagents::state_icon(agent.state))
            .child(lines(
                agent.task.clone(),
                if agent.kind.is_empty() {
                    agent.doing()
                } else {
                    format!("{} \u{b7} {}", agent.kind, agent.doing())
                },
            ))
            .child(side(
                crate::agent_sessions::duration_text(agent.secs(now)),
                match agent.steps.len() {
                    1 => "1 tool".to_owned(),
                    n => format!("{n} tools"),
                },
            ))
            .child(codicon(
                Codicon::ChevronRight,
                theme::ICON_SIZE_SMALL,
                theme::SUBTLE,
            ))
            .aria_label(agent.line())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.agents
                    .update(cx, |a, cx| a.open_subagent(&sid, &child, cx));
            }))
            .test_support()
    });
    let close = id.clone();
    let n = agents.len();
    deferred(
        popup("agent-map", theme::AGENT_MAP_WIDTH)
            .left_0()
            .bottom_full()
            .mb(size(theme::COMPOSER_MENU_GAP))
            .py_0()
            .rounded(size(theme::AGENT_MAP_RADIUS))
            .child(
                div()
                    .pt(size(theme::SPACE_12))
                    .pr(size(theme::SPACE_10))
                    .pb(size(theme::SPACE_2))
                    .pl(size(theme::SPACE_14))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_size(theme::text(theme::AGENT_MAP_TITLE))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child("Agent map"),
                    )
                    .child(
                        crate::subagents::icon_button(
                            "agent-map-close".into(),
                            Codicon::Close,
                            theme::ICON_SIZE_SMALL,
                            "Close",
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.close_composer_menu(&close, cx);
                        }))
                        .test_support(),
                    ),
            )
            .child(
                div()
                    .id("agent-map-subtitle")
                    .px(size(theme::SPACE_14))
                    .pb(size(theme::SPACE_6))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(if n == 1 {
                        "Main agent and 1 subagent running".to_owned()
                    } else {
                        format!("Main agent and {n} subagents running")
                    })
                    .test_support(),
            )
            .child(
                div()
                    .id("agent-map-rows")
                    .px(size(theme::SPACE_4))
                    .pb(size(theme::SPACE_6))
                    .max_h(size(theme::SUBAGENTS_MENU_MAX_HEIGHT))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(main)
                    .children(rows),
            )
            .test_support(),
    )
}

/// Applies a list edit (`coris_agent::lists`) at the composer's caret, when
/// the composer has the focus and `edit` has one to make there.
pub(crate) fn edit_list(
    composer: &Entity<TextareaState>,
    edit: fn(&str, usize) -> Option<coris_agent::lists::DraftEdit>,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) -> bool {
    use gpui_kit::Focusable as _;
    if !composer.read(cx).focus_handle(cx).is_focused(window) {
        return false;
    }
    let found = {
        let c = composer.read(cx);
        edit(&c.value(), c.cursor())
    };
    let Some(found) = found else {
        return false;
    };
    composer.update(cx, |c, cx| {
        c.set_selected_range(found.range, cx);
        c.replace(found.text, window, cx);
        c.set_selected_range(found.caret..found.caret, cx);
    });
    true
}

/// The commands the menu lists: those the slash being typed matches, else
/// all of them.
pub(crate) fn listed_commands<'a>(info: &'a SessionInfo, text: &str) -> Vec<&'a SlashCommand> {
    matching_commands(&info.commands, text).unwrap_or_else(|| info.commands.iter().collect())
}

/// What the commands menu filters by: the slash word at the caret, else
/// nothing (every command is listed).
pub(crate) fn skill_text(composer: &Entity<TextareaState>, cx: &gpui_kit::App) -> String {
    let c = composer.read(cx);
    match coris_agent::trigger_at(&c.value(), c.cursor()) {
        Some(t) if t.kind == coris_agent::TriggerKind::Skill => format!("/{}", t.query),
        _ => String::new(),
    }
}

/// What the `/mcp` command adds to the composer (`052`): the popover
/// above it, and the slash menu typed with "/mcp" in place of the usual one.
pub struct McpParts {
    pub popover: Option<gpui_kit::AnyElement>,
    pub slash: Option<gpui_kit::Div>,
}

/// What background tasks add to the composer (`073`): the chip while one
/// runs, and the list the chip opens.
pub struct TaskParts {
    pub chip: Option<gpui_kit::AnyElement>,
    pub list: Option<gpui_kit::AnyElement>,
}

/// What the session's folders add to the composer (`085` US4): the button
/// once there is more than one, and the menu "+" or the button opens.
#[derive(Default)]
pub struct FolderParts {
    pub chip: Option<gpui_kit::AnyElement>,
    pub menu: Option<gpui_kit::AnyElement>,
}

/// Which composer popup is open; one at a time (`Main.dc.html` @ `c31c1b2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerMenu {
    Model,
    Mode,
    /// The Context popover of the ring (`048`).
    Context,
    /// The "⋯" menu of the chat header.
    Session,
    /// The agent's commands and skills, opened by a slash or the Commands
    /// button.
    Commands,
    /// The "@" menu: files, sessions, changes, terminals, a URL.
    Mention,
    /// The Agent map: the main agent and its running sub-agents (`049`).
    AgentMap,
    /// The background tasks of the session (`073`).
    Tasks,
    /// The "+" menu: what to add (`085`).
    Plus,
    /// The folders the session works in (`085`).
    Folders,
    /// The MCP servers popover of `/mcp` (`052`).
    Mcp,
    /// The agent control's menu: another agent takes the draft to a New
    /// session (`012`).
    Agent,
}

/// A size for a chip: "480 B", "12.3 KB", "1.5 MB".
pub(crate) fn size_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.),
    }
}

/// The files and images attached to the draft, above it: a chip each with a
/// way to remove it, in the warning colour when the agent does not take it
/// and in `danger` when it cannot be read; the first problem's reason under
/// them (US4).
/// The ring's colour and tooltip: grey below 60%, yellow from 60%, red from
/// 80% (`ContextUsage.dc.html` card 3).
pub fn ring_style(percent: u8) -> (u32, String) {
    match percent {
        0..60 => (theme::MUTED, format!("{percent}% used")),
        60..80 => (theme::WARNING, format!("{percent}% used")),
        _ => (
            theme::DANGER,
            format!("{percent}% used \u{b7} Compacts soon"),
        ),
    }
}

/// The ring: a track, and an arc from the top, clockwise, for `fraction`.
fn ring_canvas(fraction: f32, token: u32) -> impl IntoElement {
    gpui_kit::canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let stroke = gpui_kit::px(theme::CONTEXT_RING_STROKE);
            let centre = bounds.center();
            let radius = (bounds.size.width.min(bounds.size.height) - stroke) / 2.;
            let at = |turn: f32| {
                let angle = turn * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                gpui_kit::point(
                    centre.x + radius * angle.cos(),
                    centre.y + radius * angle.sin(),
                )
            };
            let mut arc = |to: f32, paint: u32| {
                let steps = (to * 64.).ceil().max(1.) as usize;
                let mut path = gpui_kit::PathBuilder::stroke(stroke);
                path.move_to(at(0.));
                for step in 1..=steps {
                    path.line_to(at(to * step as f32 / steps as f32));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color(paint));
                }
            };
            arc(1., theme::BORDER_STRONG);
            if fraction > 0. {
                arc(fraction, token);
            }
        },
    )
    .size(size(theme::CONTEXT_RING))
}

/// What continuing a reopened session costs, centered above the composer
/// until the first send (`040` US6). Hidden once the agent is connected
/// again (a send, or a new usage report) and for a copy that is read-only.
pub fn reopen_notice(info: &SessionInfo) -> Option<impl IntoElement + use<>> {
    if info.connected || info.read_only || info.state.is_live_turn() {
        return None;
    }
    let notice = coris_agent::reopen_notice(&info.usage)?;
    let (first, second) = notice.lines(coris_agent::session_cache_clock(
        info,
        coris_agent::now_millis(),
    ));
    Some(
        div()
            .id("reopen-notice")
            .aria_label(first.clone())
            .mx_auto()
            .max_w(size(theme::REOPEN_NOTICE_WIDTH))
            .mb(size(theme::SPACE_6))
            .flex()
            .flex_col()
            .items_center()
            .gap(size(theme::SPACE_2))
            .text_center()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .child(codicon(Codicon::Dashboard, theme::TEXT_BASE, theme::SUBTLE))
            .child(first)
            .children(second)
            .test_support(),
    )
}

/// "Context 91% full · Compact now": shown from 85% (FR-017); Compact now
/// only when the agent has a `compact` command.
pub fn context_notice(
    info: &SessionInfo,
    cx: &mut Context<Shell>,
) -> Option<impl IntoElement + use<>> {
    let fill = coris_agent::context_fill(&info.usage)?;
    let can_compact = info.commands.iter().any(|c| c.name == "compact")
        && !info.state.is_live_turn()
        && !info.read_only;
    let id = info.id.clone();
    Some(
        div()
            .id("context-notice")
            .aria_label(format!("Context {fill}% full"))
            .mx(size(theme::SPACE_12))
            .mb(size(theme::SPACE_6))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(if fill >= 95 {
                theme::DANGER
            } else {
                theme::WARNING
            }))
            .child(format!("Context {fill}% full"))
            .when(can_compact, |d| {
                d.child(
                    div()
                        .id("context-compact-now")
                        .aria_label("Compact now")
                        .cursor_pointer()
                        .text_color(color(theme::PRIMARY))
                        .child("Compact now")
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.run_session_item(
                                &id,
                                crate::session_menu::Item::Compact,
                                window,
                                cx,
                            )
                        }))
                        .test_support(),
                )
            })
            .test_support(),
    )
}

pub fn attachments(
    info: &SessionInfo,
    attached: &[coris_agent::Attachment],
    open: Option<u32>,
    cx: &mut Context<Shell>,
) -> Option<impl IntoElement + use<>> {
    use coris_agent::{AttachmentSource, AttachmentState};
    if attached.is_empty() {
        return None;
    }
    let mut reason: Option<String> = None;
    let chips: Vec<_> = attached
        .iter()
        .enumerate()
        .map(|(ix, a)| {
            let state = coris_agent::attachment_state(a, info.caps.prompt, &info.agent_name);
            let (tone, why) = match &state {
                AttachmentState::Ok => (theme::BORDER_STRONG, None),
                AttachmentState::Unsupported { agent } => (
                    theme::WARNING,
                    Some(format!("{} is not supported by {agent}", a.name)),
                ),
                AttachmentState::Unreadable { reason } => (theme::DANGER, Some(reason.clone())),
                AttachmentState::Missing => (theme::DANGER, Some(format!("{} is missing", a.name))),
            };
            if reason.is_none() {
                reason = why;
            }
            let (id, att) = (info.id.clone(), a.id);
            let remove = cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                // The chip of a text takes the keys, and it is about to go.
                if let Some(session) = this.agents.read(cx).session(&id) {
                    let input = session.composer.read(cx);
                    window.focus(&gpui_kit::Focusable::focus_handle(input, cx), cx);
                }
                this.agents
                    .update(cx, |a, cx| a.remove_attachment(&id, att, cx));
            });
            // An image the agent cannot take stays a warning chip.
            if let Some(thumb) = (state == AttachmentState::Ok)
                .then(|| crate::widgets::thumbnail(eid("attachment-thumb", ix), a))
                .flatten()
            {
                return thumb
                    .child(
                        crate::widgets::thumbnail_remove(eid("attachment-remove", ix))
                            .on_click(remove)
                            .test_support(),
                    )
                    .test_support()
                    .into_any_element();
            }
            crate::widgets::chip()
                .id(eid("attachment", ix))
                .aria_label(format!("{} {}", a.name, size_text(a.size)))
                .border_color(color(tone))
                .when(matches!(a.source, AttachmentSource::Text { .. }), |c| {
                    let id = info.id.clone();
                    c.role(Role::Button)
                        .aria_expanded(open == Some(att))
                        .tab_index(0)
                        .cursor_pointer()
                        .hover(|c| c.bg(color(theme::SELECTED)))
                        .focus_visible(|c| c.border_color(color(theme::PRIMARY)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.agents
                                .update(cx, |a, cx| a.toggle_attached_text(&id, att, cx));
                        }))
                })
                .child(a.name.clone())
                .child(
                    div()
                        .text_color(color(theme::SUBTLE))
                        .child(size_text(a.size)),
                )
                .child(
                    div()
                        .id(eid("attachment-remove", ix))
                        .aria_label("Remove attachment")
                        .cursor_pointer()
                        .child(codicon(
                            Codicon::Close,
                            theme::ICON_SIZE_SMALL,
                            theme::MUTED,
                        ))
                        .on_click(remove)
                        .test_support(),
                )
                .test_support()
                .into_any_element()
        })
        .collect();
    let text = attached.iter().find(|a| Some(a.id) == open);
    let text = text.and_then(|a| match &a.source {
        AttachmentSource::Text { content } => Some(gpui_kit::SharedString::from(content.clone())),
        _ => None,
    });
    Some(
        div()
            .id("attachments")
            .w_full()
            .max_w(theme::chat_width())
            .px(size(theme::SPACE_24))
            .pb(size(theme::SPACE_8))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_4))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(size(theme::SPACE_6))
                    .children(chips),
            )
            // Exactly what the agent gets (`PullRequest.dc.html` card 3).
            .children(text.map(|text| {
                div()
                    .id("attachment-text")
                    .aria_label(text.clone())
                    .max_h(size(theme::ATTACHED_TEXT_HEIGHT))
                    .overflow_y_scroll()
                    .py(size(theme::SPACE_8))
                    .px(size(theme::SPACE_10))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .bg(color(theme::SUNKEN))
                    .font_family(Fonts::mono(cx))
                    .text_size(theme::code(theme::TEXT_SM))
                    .child(text)
                    .test_support()
            }))
            .children(reason.map(|reason| {
                div()
                    .id("attachment-reason")
                    .aria_label(reason.clone())
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::WARNING))
                    .child(reason)
                    .test_support()
            }))
            .test_support(),
    )
}

/// The messages waiting for a turn to end: "QUEUED · n", a row each with its
/// chip and a way out, "Resume queue" when paused, and the keys' hint
/// (contracts/ui.md, Queue). Nothing while the queue is empty.
pub fn queue(
    info: &SessionInfo,
    shown_row: Option<u32>,
    input: &Entity<TextareaState>,
    cx: &mut Context<Shell>,
) -> Option<impl IntoElement + use<>> {
    let queue = &info.queue;
    if queue.is_empty() {
        return None;
    }
    let id = info.id.clone();
    let steering = info.caps.steering;
    let rows: Vec<_> = queue
        .rows()
        .iter()
        .enumerate()
        .map(|(ix, row)| {
            let (row_id, kind, sending) = (row.id, row.kind, row.sending);
            let label = match kind {
                QueueKind::AfterTurn => "After this turn",
                QueueKind::Steer => "Steer: next step",
            };
            let (edit, up, remove, flip) = (id.clone(), id.clone(), id.clone(), id.clone());
            let (text, composer) = (row.message.text.clone(), input.clone());
            let findings = row.message.findings.clone();
            let shown = shown_row == Some(row_id);
            // A message of another session and the results of a split are not
            // the user's to edit or to steer with (`089`, `090`).
            let from = row.message.from.as_ref();
            let results = row.message.results.as_ref();
            let theirs = from.is_some() || results.is_some();
            if let Some(why) = row.kept.as_ref().filter(|_| theirs && !sending) {
                return crate::session_messages::kept(&info.id, ix, row, why, cx);
            }
            let text_shown = match (from, results) {
                (Some(from), _) => format!("{}: {}", from.peer.title, row.message.text),
                (_, Some(results)) => crate::split_view::results_title(results),
                _ => row.message.text.clone(),
            };
            div()
                .id(eid("queue-row", ix))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .h(theme::height(theme::QUEUE_ROW_HEIGHT))
                .when(sending, |b| b.opacity(theme::OPACITY_SENDING))
                .when(shown, |b| b.bg(color(theme::SELECTED)))
                .test_support()
                .when(theirs, |b| {
                    let icon = match row.message.results {
                        Some(_) => Codicon::ListTree,
                        None => Codicon::Mail,
                    };
                    b.child(codicon(icon, theme::ICON_SIZE_SMALL, theme::MUTED))
                })
                .child(
                    div()
                        .id(eid("queue-text", ix))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(theme::text(theme::TEXT_SM))
                        .when(!sending && !theirs, |b| {
                            // Editing takes the row back into the composer.
                            b.cursor_pointer().on_click(cx.listener(
                                move |this, _: &ClickEvent, window, cx| {
                                    let (text, findings) = (text.clone(), findings.clone());
                                    this.agents
                                        .update(cx, |a, cx| a.queue_remove(&edit, row_id, cx));
                                    composer.update(cx, |c, cx| c.set_value(text, window, cx));
                                    this.agents.update(cx, |a, _| {
                                        if let Some(s) = a.session_mut(&edit) {
                                            s.review_views.edited = findings;
                                        }
                                    });
                                },
                            ))
                        })
                        .child(text_shown)
                        .test_support(),
                )
                .child(
                    crate::widgets::chip()
                        .id(eid("queue-kind", ix))
                        .when(steering && !sending && !theirs, |b| {
                            b.cursor_pointer().on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    let to = match kind {
                                        QueueKind::AfterTurn => QueueKind::Steer,
                                        QueueKind::Steer => QueueKind::AfterTurn,
                                    };
                                    this.agents.update(cx, |a, cx| {
                                        a.queue_set_kind(&flip, row_id, to, cx)
                                    });
                                },
                            ))
                        })
                        .aria_label(label)
                        .child(label)
                        .test_support(),
                )
                .when(ix > 0 && !sending, |b| {
                    b.child(
                        div()
                            .id(eid("queue-up", ix))
                            .aria_label("Move up")
                            .cursor_pointer()
                            .child(codicon(
                                Codicon::ArrowUp,
                                theme::ICON_SIZE_SMALL,
                                theme::MUTED,
                            ))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.agents
                                    .update(cx, |a, cx| a.queue_move(&up, row_id, ix - 1, cx));
                            }))
                            .test_support(),
                    )
                })
                .when(!sending, |b| {
                    b.child(
                        div()
                            .id(eid("queue-remove", ix))
                            .aria_label("Remove")
                            .cursor_pointer()
                            .child(codicon(
                                Codicon::Close,
                                theme::ICON_SIZE_SMALL,
                                theme::MUTED,
                            ))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.agents
                                    .update(cx, |a, cx| a.queue_remove(&remove, row_id, cx));
                            }))
                            .test_support(),
                    )
                })
                .into_any_element()
        })
        .collect();
    let kept = queue.rows().first().is_some_and(|r| r.kept.is_some());
    let resume = id.clone();
    Some(
        div()
            .id("queue")
            .w_full()
            .max_w(theme::chat_width())
            .px(size(theme::SPACE_24))
            .pb(size(theme::SPACE_8))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .text_size(theme::text(theme::TEXT_XS))
                    .text_color(color(theme::SUBTLE))
                    .child(
                        div()
                            .id("queue-title")
                            .font_weight(FontWeight::SEMIBOLD)
                            .aria_label(format!("QUEUED \u{b7} {}", queue.rows().len()))
                            .child(format!("QUEUED \u{b7} {}", queue.rows().len()))
                            .test_support(),
                    )
                    .when(queue.paused() && !kept, |b| {
                        b.child(
                            div()
                                .id("queue-resume")
                                .cursor_pointer()
                                .text_color(color(theme::AGENT))
                                .child("Resume queue")
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.agents.update(cx, |a, cx| a.resume_queue(&resume, cx));
                                }))
                                .test_support(),
                        )
                    })
                    .child(div().flex_1())
                    .when(steering, |b| {
                        b.child(
                            div()
                                .id("queue-hint")
                                .child("Enter queue \u{b7} Alt Enter steer")
                                .test_support(),
                        )
                    }),
            )
            .children(rows)
            .test_support(),
    )
}

fn eid(prefix: &str, ix: usize) -> ElementId {
    ElementId::Name(format!("{prefix}-{ix}").into())
}

/// The text of a composer input: one pixel over the messages, as designed;
/// the rows keep the library's 1.25 rem at 15 px in proportion at any size.
/// The chat and the New session tab both use it, so they read alike.
pub fn styled_input(input: Textarea, chat_font_size: f32) -> Textarea {
    input
        .text_size(size(chat_font_size + 1.))
        .line_height(gpui_kit::relative(
            1.25 * theme::TEXT_BASE / theme::TEXT_INPUT,
        ))
}

pub fn render(
    info: &SessionInfo,
    input: &Entity<TextareaState>,
    // The open popup, the running sub-agents, the Context popover's data,
    // and what `/mcp`, background tasks and the session's folders add.
    (menu, subagents, context, mcp, tasks, folders): (
        Option<ComposerMenu>,
        &[crate::subagents::Subagent],
        Option<crate::context_panel::PopoverData>,
        McpParts,
        TaskParts,
        FolderParts,
    ),
    (pick, scroll): (usize, &gpui_kit::ScrollHandle),
    (mention, gone): (Option<&crate::mention_menu::MentionMenu>, &BTreeSet<String>),
    // Whether it is a side chat, `chat.font_size`, the agent menu's rows
    // while it is open, the suggested next message while it shows (`059`),
    // and of the model menu the option whose values it lists and its
    // button's focus (`085`).
    (side, chat_font_size, agents, suggestion, (unfolded, model_focus)): (
        bool,
        f32,
        Vec<crate::new_session::AgentCard>,
        Option<String>,
        ModelMenuState,
    ),
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let id = info.id.clone();
    let commands_open = menu == Some(ComposerMenu::Commands);
    let mention_open = menu == Some(ComposerMenu::Mention) && mention.is_some();
    let live = info.state.is_live_turn();
    let reason = disabled_reason(info);
    let hint = match &info.state {
        SessionState::Done => Some("Send a message to continue"),
        SessionState::Starting => Some(STARTING),
        _ => reason,
    };
    let options = coris_agent::shown_options(&info.config);
    let modes = info.modes.clone();
    let send = {
        let id = id.clone();
        let input = input.clone();
        div()
            .id("composer-send")
            .size(size(theme::SEND_BUTTON_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(size(theme::RADIUS_CARD))
            .bg(color(theme::fill(theme::AGENT)))
            .cursor_pointer()
            .when(reason.is_some(), |b| b.opacity(theme::DISABLED_OPACITY))
            .child(if live {
                codicon(Codicon::DebugStop, theme::ICON_SIZE_SMALL, theme::ON_FILL)
            } else {
                codicon(Codicon::ArrowUp, theme::ICON_SIZE, theme::ON_FILL)
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if live {
                    this.agents.read(cx).cancel(&id);
                } else {
                    this.send_from(&input, window, cx);
                }
            }))
            .test_support()
    };
    let in_context = context.as_ref().and_then(|c| c.total).map(|(used, _)| used);
    // Whether the prompt cache is likely still warm (`027` US10); it is
    // redrawn with the idle check, once a minute.
    let cache_clock =
        coris_agent::session_cache_clock(info, coris_agent::now_millis()).map(|clock| {
            let token = match clock {
                coris_agent::CacheClock::Expired => theme::SUBTLE,
                _ if clock.is_ending() => theme::WARNING,
                _ => theme::MUTED,
            };
            let tip = clock.tooltip();
            div()
                .id("cache-clock")
                .size(size(theme::CONTEXT_RING_BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .aria_label(tip.clone())
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .child(codicon(Codicon::Watch, theme::ICON_SIZE_SMALL, token))
                .test_support()
        });
    let ring = context.map(|data| {
        let open = menu == Some(ComposerMenu::Context);
        let share = data
            .total
            .map(|(used, window)| (crate::context_panel::percent(used, window), used, window));
        let (token, tip, label) = match share {
            Some((percent, used, window)) => {
                let (token, tip) = ring_style(percent);
                let (used, window) = (
                    crate::context_panel::context_tokens(used),
                    crate::context_panel::context_tokens(window),
                );
                (
                    token,
                    format!("{tip} \u{b7} {used} / {window}"),
                    format!("Context: {percent}% used, {used} of {window} tokens"),
                )
            }
            None => (theme::MUTED, "Context".to_owned(), "Context".to_owned()),
        };
        let fraction = share.map_or(0., |(p, ..)| f32::from(p) / 100.);
        let session = id.clone();
        div()
            .relative()
            .child(
                div()
                    .id("context-ring")
                    .size(size(theme::CONTEXT_RING_BUTTON))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(size(theme::RADIUS_BUTTON))
                    .cursor_pointer()
                    .when(open, |b| b.bg(color(theme::ELEVATED)))
                    .hover(|b| b.bg(color(theme::ELEVATED)))
                    .aria_label(label)
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .child(ring_canvas(fraction, token))
                    // Not the backdrop's: a second press closes the popover.
                    .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation()
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if open {
                            this.close_composer_menu(&session, cx);
                        } else {
                            this.agents.update(cx, |a, cx| a.open_context(&session, cx));
                        }
                    }))
                    .test_support(),
            )
            .when(open, |this| {
                this.child(deferred(crate::context_panel::render(data, cx)))
            })
    });
    let model_control = (!options.is_empty()).then(|| {
        let open = menu == Some(ComposerMenu::Model);
        let toggle = id.clone();
        div()
            .relative()
            .child(
                model_button("composer-model", &options, "Model", open, model_focus)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_composer_menu(&toggle, ComposerMenu::Model, cx)
                    }))
                    .test_support(),
            )
            .when(open, |this| {
                let shell = cx.entity().downgrade();
                let id = id.clone();
                let pick: OnModelPick = std::rc::Rc::new(move |pick, window, cx| {
                    shell
                        .update(cx, |this, cx| this.pick_option(&id, pick, window, cx))
                        .ok();
                });
                this.child(deferred(
                    popup("model-menu", theme::MODEL_MENU_WIDTH)
                        .left_0()
                        .child(model_menu(&options, &info.agent_name, unfolded, pick))
                        .test_support(),
                ))
            })
    });
    let mode_control = (!modes.available.is_empty()).then(|| {
        let open = menu == Some(ComposerMenu::Mode);
        let toggle = id.clone();
        let current = modes.current_choice().cloned();
        let danger = current.as_ref().is_some_and(|m| m.skips_permissions);
        div()
            .relative()
            .child(
                control()
                    .id("composer-mode")
                    .cursor_pointer()
                    .when(open, |c| c.bg(color(theme::ELEVATED)))
                    .when(danger, |c| c.text_color(color(theme::DANGER)))
                    .child(letter(
                        current.as_ref().map_or("?".to_owned(), mode_letter),
                        theme::MUTED,
                    ))
                    .child(current.map_or_else(|| "Mode".to_owned(), |m| m.name))
                    .child(div().text_color(color(theme::MUTED)).child("\u{25be}"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_composer_menu(&toggle, ComposerMenu::Mode, cx)
                    }))
                    .test_support(),
            )
            .when(open, |this| {
                this.child(deferred(
                    popup("mode-menu", theme::MODE_MENU_WIDTH)
                        .right_0()
                        .child(mode_menu(info, cx))
                        .test_support(),
                ))
            })
    });
    // A side chat keeps its session's agent (`029` US1.3).
    let agent_control = {
        let open = menu == Some(ComposerMenu::Agent);
        let toggle = id.clone();
        div()
            .relative()
            .child(
                control()
                    .id("composer-agent")
                    .bg(color(theme::ELEVATED))
                    .child(dot(theme::AGENT, theme::DOT_SIZE))
                    .child(info.agent_name.clone())
                    .when(!side, |c| {
                        c.cursor_pointer().on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.toggle_composer_menu(&toggle, ComposerMenu::Agent, cx)
                            },
                        ))
                    })
                    .test_support(),
            )
            .when(open && !side, |this| {
                this.child(deferred(
                    popup("composer-agent-menu", theme::AGENT_MENU_WIDTH)
                        .left_0()
                        .child(agent_menu(info, &agents, cx))
                        .test_support(),
                ))
            })
    };
    let attach_control = {
        let session = id.clone();
        let open = menu == Some(ComposerMenu::Plus);
        div()
            .id("composer-attach")
            .size(size(theme::CONTROL_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(size(theme::RADIUS_BUTTON))
            .cursor_pointer()
            .tab_index(0)
            .role(Role::Button)
            .aria_label(if side {
                "Attach file"
            } else {
                "Add to the message"
            })
            .when(open, |c| c.bg(color(theme::ELEVATED)))
            .hover(|c| c.bg(color(theme::ELEVATED)))
            .child(codicon(Codicon::Add, theme::ICON_SIZE, theme::MUTED))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // A side chat keeps its session's folders: only files are
                // left to add.
                if side {
                    this.pick_attachments(&session, window, cx)
                } else {
                    this.toggle_composer_menu(&session, ComposerMenu::Plus, cx)
                }
            }))
            .test_support()
    };
    let commands_control = (!info.commands.is_empty()).then(|| {
        let toggle = id.clone();
        div()
            .id("composer-commands")
            .size(size(theme::CONTROL_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(size(theme::RADIUS_BUTTON))
            .cursor_pointer()
            .aria_label("Commands")
            .when(commands_open, |c| c.bg(color(theme::ELEVATED)))
            .hover(|c| c.bg(color(theme::ELEVATED)))
            .child(codicon(Codicon::Commands, theme::ICON_SIZE, theme::MUTED))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.toggle_commands(&toggle, window, cx)
            }))
            .test_support()
    });
    // The commands menu opens above the whole field, so the text being
    // typed stays in view while it filters.
    let McpParts {
        popover: mcp_popover,
        slash: mcp_slash,
    } = mcp;
    let commands_popup = commands_open.then(|| {
        let text = skill_text(input, cx);
        let shell = cx.entity().downgrade();
        let sid = id.clone();
        if let Some(slash) = mcp_slash {
            return commands_popup(slash).into_any_element();
        }
        commands_popup(commands_menu(
            &listed_commands(info, &text),
            pick,
            scroll,
            format!(
                "Commands and skills from {}. This session only.",
                info.agent_name
            ),
            std::rc::Rc::new(move |i, window, cx| {
                shell
                    .update(cx, |this, cx| {
                        this.pick_command(&sid, Some(i), window, cx);
                    })
                    .ok();
            }),
        ))
        .into_any_element()
    });
    // "N agents" after the agent picker while sub-agents run (`049` US6).
    let map_open = menu == Some(ComposerMenu::AgentMap) && !subagents.is_empty();
    let agent_map_control = (!subagents.is_empty()).then(|| {
        let toggle = id.clone();
        let n = subagents.len();
        control()
            .id("composer-agent-map")
            .cursor_pointer()
            .aria_label(if n == 1 {
                "Agent map: 1 subagent running".to_owned()
            } else {
                format!("Agent map: {n} subagents running")
            })
            .tooltip(|window, cx| Tooltip::new("Agent map").build(window, cx))
            .when(map_open, |c| c.bg(color(theme::ELEVATED)))
            .hover(|c| c.bg(color(theme::ELEVATED)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_2))
                    .child(dot(theme::SUBAGENT, theme::SUBAGENT_CHIP_DOT_SMALL).opacity(0.5))
                    .child(dot(theme::SUBAGENT, theme::SUBAGENT_CHIP_DOT)),
            )
            .child(if n == 1 {
                "1 agent".to_owned()
            } else {
                format!("{n} agents")
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.toggle_composer_menu(&toggle, ComposerMenu::AgentMap, cx)
            }))
            .test_support()
    });
    // VS Code's pill: it opens the session's page on claude.ai (`040`).
    let remote_control = info.remote_control.as_ref().map(|remote| {
        let tip = match remote.url {
            Some(_) => {
                "Remote Control is active \u{b7} Click to open claude.ai/code \u{b7} Run /remote-control off to turn off"
            }
            None => "Remote Control is active \u{b7} Run /remote-control off to turn off",
        };
        div()
            .id("composer-remote-control")
            .h(theme::room(theme::REMOTE_CONTROL_HEIGHT, theme::TEXT_SM))
            .px(size(theme::SPACE_8))
            .flex()
            .flex_shrink_0()
            .items_center()
            .rounded_full()
            .whitespace_nowrap()
            .bg(color(theme::fill(theme::AGENT)))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::ON_FILL))
            .aria_label("Remote Control")
            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            .child("Remote Control")
            .when_some(remote.url.clone(), |tag, url| {
                tag.cursor_pointer()
                    .on_click(move |_: &ClickEvent, _, cx| cx.open_url(&url))
            })
            .test_support()
    });
    let agent_map_popup = map_open.then(|| agent_map(info, subagents, in_context, cx));
    let mention_popup = mention.filter(|_| mention_open).map(|m| {
        deferred(
            popup("mention-menu", theme::COMMANDS_MENU_WIDTH)
                .left_0()
                .bottom_full()
                .mb(size(theme::COMPOSER_MENU_GAP))
                .child(crate::mention_menu::menu(m, &id, cx))
                .test_support(),
        )
    });
    let gone = gone.clone();
    div()
        .id("composer")
        .w_full()
        .max_w(theme::chat_width())
        .flex_shrink_0()
        .px(size(theme::SPACE_24))
        .pb(size(theme::SPACE_18))
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .rounded(size(theme::RADIUS_COMPOSER))
                .bg(color(theme::SUNKEN))
                .children(commands_popup)
                .children(mcp_popover)
                .children(agent_map_popup)
                .children(tasks.list)
                .children(mention_popup)
                .child(
                    div()
                        .key_context(if commands_open || mention_open {
                            "Composer Commands"
                        } else {
                            "Composer"
                        })
                        .relative()
                        .children(
                            suggestion
                                .map(|text| suggestion_line(&id, input, text, chat_font_size, cx)),
                        )
                        .pt(size(theme::SPACE_8))
                        .pb(size(theme::SPACE_4))
                        .px(size(theme::SPACE_14))
                        .child(styled_input(
                            Textarea::new(input)
                                .token(move |ctx, _, _| {
                                    crate::mention_menu::token_element(
                                        ctx.token(),
                                        ctx.is_selected(),
                                        &gone,
                                    )
                                })
                                .on_paste(paste_handler(&id, cx))
                                .appearance(false)
                                .disabled(reason.is_some()),
                            chat_font_size,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_4))
                        .pt(size(theme::SPACE_6))
                        .px(size(theme::SPACE_8))
                        .pb(size(theme::SPACE_8))
                        .text_size(theme::text(theme::TEXT_BASE))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .relative()
                        .child(attach_control)
                        .children(folders.menu)
                        .children(folders.chip)
                        .children(commands_control)
                        // A side chat reads only, in the session's agent and
                        // model (`029` US1.3).
                        .when(side, |b| {
                            b.child(
                                control()
                                    .id("composer-read-only")
                                    .bg(color(theme::ELEVATED))
                                    .child(codicon(
                                        Codicon::Lock,
                                        theme::ICON_SIZE_SMALL,
                                        theme::MUTED,
                                    ))
                                    .child("Read only")
                                    .test_support(),
                            )
                        })
                        .child(agent_control)
                        .children(agent_map_control)
                        .children(tasks.chip)
                        .children(remote_control)
                        .children(model_control.filter(|_| !side))
                        .child(div().flex_1())
                        .children(hint.map(|hint| {
                            div()
                                .id("composer-hint")
                                .aria_label(hint)
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(hint)
                                .test_support()
                        }))
                        .when(info.in_terminal, |row| {
                            row.child(
                                control()
                                    .id("composer-show-terminal")
                                    .cursor_pointer()
                                    .child("Show Terminal")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.show_session_cli(window, cx)
                                    }))
                                    .test_support(),
                            )
                        })
                        .children(mode_control.filter(|_| !side))
                        .children(cache_clock.filter(|_| !side))
                        .children(ring.filter(|_| !side))
                        .child(send),
                ),
        )
        .test_support()
}

/// The suggested next message over the empty composer's first line: one
/// line cut with "…", all of it on hover, and the Tab key at the right
/// (`059` R7). It takes the line's place, so nothing moves.
fn suggestion_line(
    id: &SessionId,
    input: &Entity<TextareaState>,
    text: String,
    chat_font_size: f32,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let tip = gpui_kit::SharedString::from(text.clone());
    let (id, input) = (id.clone(), input.clone());
    // Where the textarea draws its first line inside the same box: its own
    // inset in gpui-kit's default size (a window test holds them equal).
    const TEXT_INSET_X: f32 = 10.;
    const TEXT_INSET_Y: f32 = 7.;
    div()
        .absolute()
        .top(size(theme::SPACE_8 + TEXT_INSET_Y))
        .left(size(theme::SPACE_14 + TEXT_INSET_X))
        .right(size(theme::SPACE_14))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .text_size(size(chat_font_size + 1.))
        .line_height(gpui_kit::relative(
            1.25 * theme::TEXT_BASE / theme::TEXT_INPUT,
        ))
        .child(
            div()
                .id("composer-suggestion")
                .flex_1()
                .min_w_0()
                .text_ellipsis()
                .whitespace_nowrap()
                .overflow_hidden()
                .text_color(color(theme::SUBTLE))
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .child(coris_agent::one_line(&text))
                .test_support(),
        )
        .child(
            keycap("Tab")
                .id("composer-suggestion-tab")
                .flex_shrink_0()
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.use_suggestion(&id, &input, window, cx);
                }))
                .test_support(),
        )
}

/// Paste: images and copied files attach; anything else with text stays text.
fn paste_handler(
    id: &SessionId,
    cx: &mut Context<Shell>,
) -> impl Fn(&gpui_kit::ClipboardItem, &mut gpui_kit::Window, &mut gpui_kit::App) -> bool + 'static
{
    use gpui_kit::ClipboardEntry;
    let (id, shell) = (id.clone(), cx.entity().downgrade());
    move |item, window, cx| {
        let mut handled = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(image) => {
                    let (mime, bytes) = (image.format.mime_type().to_owned(), image.bytes.clone());
                    let id = id.clone();
                    shell
                        .update(cx, |this, cx| {
                            this.agents
                                .update(cx, |a, cx| a.attach_image(&id, &mime, bytes, cx))
                        })
                        .ok();
                    handled = true;
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    let (paths, id) = (paths.paths().to_vec(), id.clone());
                    shell
                        .update(cx, |this, cx| {
                            this.agents
                                .update(cx, |a, cx| a.attach_paths(&id, &paths, cx))
                        })
                        .ok();
                    handled = true;
                }
                _ => {}
            }
        }
        if handled {
            return true;
        }
        // Text copied from an open editor's selection becomes a range chip.
        // Checked after files and images: a file copied in Finder also
        // carries its name as text.
        item.text().is_some_and(|text| {
            shell
                .update(cx, |this, cx| this.paste_as_range(&id, &text, window, cx))
                .unwrap_or(false)
        })
    }
}

/// The frame of a composer popup, opening upward from its button.
pub(crate) fn popup(id: &'static str, width: f32) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .absolute()
        .bottom(size(theme::CONTROL_HEIGHT + theme::COMPOSER_MENU_GAP))
        .w(size(width))
        .py(size(theme::SPACE_6))
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .shadow_lg()
        .occlude()
        .text_size(theme::text(theme::TEXT_BASE))
        .text_color(color(theme::FOREGROUND))
}

/// A popup row: a name with the agent's line under it, a tick on the
/// current one.
fn menu_row(
    id: ElementId,
    lead: Option<gpui_kit::AnyElement>,
    name: String,
    hint: Option<String>,
    current: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .items_start()
        .gap(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_6))
        .cursor_pointer()
        .when(current, |r| r.bg(color(theme::SELECTED)))
        .hover(|r| r.bg(color(theme::BORDER_STRONG)))
        .children(lead)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(name),
                )
                .children(hint.map(|hint| {
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(hint)
                })),
        )
        .child(
            div()
                .w(size(theme::SPACE_14))
                .text_color(color(theme::SUCCESS))
                .child(if current { "\u{2713}" } else { "" }),
        )
}

pub(crate) fn menu_heading(text: &'static str) -> gpui_kit::Div {
    div()
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_6))
        .text_size(theme::text(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text)
}

fn menu_footer(text: String) -> gpui_kit::Div {
    div()
        .h(size(theme::COMPOSER_MENU_FOOTER_HEIGHT))
        .mt(size(theme::SPACE_4))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(text)
}

/// What a press in the model menu asks for.
pub(crate) enum ModelPick {
    /// `value` for an option of the agent.
    Set {
        option: String,
        value: String,
        /// The model: the menu closes on it.
        model: bool,
    },
    /// Shows or hides the values of an option that has many.
    Unfold(String),
}

/// The option whose values the model menu lists, and its button's focus.
type ModelMenuState<'a> = (Option<&'a str>, Option<&'a FocusHandle>);

pub(crate) type OnModelPick = std::rc::Rc<dyn Fn(ModelPick, &mut Window, &mut App)>;

/// The model button of a session and of the draft: the model, its effort,
/// and a rocket while the agent works faster than its slowest speed, as that
/// can cost more (`085` US2.4).
pub(crate) fn model_button(
    id: &'static str,
    config: &[ConfigChoice],
    unnamed: &'static str,
    open: bool,
    focus: Option<&FocusHandle>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let of = |kind| config.iter().find(|c| c.kind == kind);
    let name = of(ConfigKind::Model).map_or(unnamed, |m| m.current_name());
    let effort = of(ConfigKind::Effort).map(|e| e.current_name().to_owned());
    let faster: Vec<String> = config
        .iter()
        .filter(|c| c.is_faster())
        .map(|c| format!("{}: {}", c.name, c.current_name()))
        .collect();
    let faster = (!faster.is_empty()).then(|| faster.join(" \u{b7} "));
    let label: Vec<&str> = std::iter::once(name)
        .chain(effort.as_deref())
        .chain(faster.as_deref())
        .collect();
    control()
        .id(id)
        .cursor_pointer()
        .tab_index(0)
        .role(Role::Button)
        .when_some(focus, |c, focus| c.track_focus(focus))
        .aria_label(format!("Model: {}", label.join(", ")))
        .aria_expanded(open)
        // A press leaves the focus in the message.
        .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, _| {
            window.prevent_default()
        })
        .when(open, |c| c.bg(color(theme::ELEVATED)))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name.to_owned()),
        )
        .children(effort.map(|e| div().text_color(color(theme::MUTED)).child(e)))
        .when_some(faster, |c, tip| {
            c.child(
                div()
                    .id(ElementId::Name(format!("{id}-faster").into()))
                    .aria_label(tip.clone())
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .child(codicon(
                        Codicon::Rocket,
                        theme::ICON_SIZE_SMALL,
                        theme::WARNING,
                    ))
                    .test_support(),
            )
        })
}

/// Makes an element of the model menu act on a press, and on the keyboard.
fn picks(
    el: gpui_kit::Stateful<gpui_kit::Div>,
    pick: &OnModelPick,
    what: impl Fn() -> ModelPick + 'static,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let pick = pick.clone();
    el.cursor_pointer()
        .tab_index(0)
        .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, _| {
            window.prevent_default()
        })
        .on_click(move |_: &ClickEvent, window, cx| pick(what(), window, cx))
}

/// The model menu of a session and of the draft: the agent's models, effort,
/// and its options for speed and the model's settings, in its words.
/// `unfolded` is the option whose values are listed.
pub(crate) fn model_menu(
    config: &[ConfigChoice],
    agent: &str,
    unfolded: Option<&str>,
    pick: OnModelPick,
) -> gpui_kit::Div {
    let of = |kind| config.iter().find(|c| c.kind == kind);
    let (model, effort) = (of(ConfigKind::Model), of(ConfigKind::Effort));
    let set = |option: &ConfigChoice, value: &str| {
        let (option, value) = (option.clone(), value.to_owned());
        move || ModelPick::Set {
            option: option.id.clone(),
            value: value.clone(),
            model: option.kind == ConfigKind::Model,
        }
    };
    let line = || {
        div()
            .h(size(1.))
            .my(size(theme::SPACE_6))
            .bg(color(theme::BORDER_STRONG))
    };
    let mut body = div().flex().flex_col();
    if let Some(model) = model {
        body = body.child(menu_heading("MODEL"));
        for (i, value) in model.values.iter().enumerate() {
            let current = value.value == model.current;
            let row = menu_row(
                ElementId::Name(format!("model-{i}").into()),
                None,
                value.name.clone(),
                value.description.clone(),
                current,
            )
            .role(Role::RadioButton)
            .aria_label(value.name.clone())
            .aria_selected(current);
            body = body.child(picks(row, &pick, set(model, &value.value)).test_support());
        }
    }
    if let Some(effort) = effort {
        let at = effort
            .values
            .iter()
            .position(|v| v.value == effort.current)
            .unwrap_or(0);
        let mut track = div()
            .id("effort")
            .h(size(theme::EFFORT_TRACK_HEIGHT))
            .px(size(theme::SPACE_2))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_2))
            .rounded(size(theme::EFFORT_TRACK_HEIGHT / 2.))
            .bg(color(theme::SUNKEN))
            .border_1()
            .border_color(color(theme::BORDER_STRONG));
        for (i, value) in effort.values.iter().enumerate() {
            let (side, token) = match i.cmp(&at) {
                std::cmp::Ordering::Equal => (theme::EFFORT_DOT_CURRENT, theme::FOREGROUND_BRIGHT),
                std::cmp::Ordering::Less => (theme::EFFORT_DOT, theme::MUTED),
                std::cmp::Ordering::Greater => (theme::EFFORT_DOT, theme::SUBTLE),
            };
            let step = div()
                .id(ElementId::Name(format!("effort-{i}").into()))
                .size(size(theme::EFFORT_STEP))
                .flex()
                .items_center()
                .justify_center()
                .role(Role::RadioButton)
                .aria_label(value.name.clone())
                .aria_selected(i == at)
                .child(div().size(size(side)).rounded_full().bg(color(token)));
            track = track.child(picks(step, &pick, set(effort, &value.value)).test_support());
        }
        if model.is_some() {
            body = body.child(line());
        }
        body = body.child(
            div()
                .h(size(theme::COMPOSER_MENU_ROW_HEIGHT))
                .px(size(theme::SPACE_12))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(effort.name.clone()),
                )
                .child(
                    div()
                        .text_color(color(theme::MUTED))
                        .child(format!("({})", effort.current_name())),
                )
                .child(div().flex_1())
                .child(track.test_support()),
        );
    }
    let others: Vec<&ConfigChoice> = config
        .iter()
        .filter(|c| matches!(c.kind, ConfigKind::Speed | ConfigKind::ModelSetting))
        .collect();
    if model.is_some() && effort.is_none() && !others.is_empty() {
        body = body.child(line());
    }
    for option in others {
        body = body.child(option_row(option, unfolded, &pick, &set));
    }
    body.child(menu_footer(format!(
        "The list comes from {agent}. This session only."
    )))
}

/// One option of the agent under Effort (`085` US2.2): a switch, up to four
/// values in a row, or more in a list that unfolds.
fn option_row<F: Fn() -> ModelPick + 'static>(
    option: &ConfigChoice,
    unfolded: Option<&str>,
    pick: &OnModelPick,
    set: &impl Fn(&ConfigChoice, &str) -> F,
) -> gpui_kit::Div {
    let id = |part: &str| ElementId::Name(format!("option-{}{part}", option.id).into());
    let open = unfolded == Some(option.id.as_str());
    let mut rows = div().flex().flex_col();
    let row = div()
        .id(id(""))
        .min_h(size(theme::COMPOSER_MENU_ROW_HEIGHT))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_4))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_baseline()
                .gap_x(size(theme::SPACE_6))
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(option.name.clone()),
                )
                .children(option.description.clone().map(|text| {
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(text)
                })),
        );
    let label = match &option.description {
        Some(text) => format!("{}. {text}", option.name),
        None => option.name.clone(),
    };
    if option.switch {
        let on = option.current == coris_agent::SWITCH_ON;
        let next = if on {
            coris_agent::SWITCH_OFF
        } else {
            coris_agent::SWITCH_ON
        };
        let row = row
            .role(Role::Switch)
            .aria_label(format!("{label}, {}", if on { "on" } else { "off" }))
            .aria_selected(on)
            .hover(|r| r.bg(color(theme::BORDER_STRONG)))
            .child(crate::lsp_settings_view::switch(on));
        return rows.child(picks(row, pick, set(option, next)).test_support());
    }
    if option.values.len() <= 4 {
        let choices = option.values.iter().enumerate().map(|(i, value)| {
            let current = value.value == option.current;
            let choice = div()
                .id(id(&format!("-{i}")))
                .px(size(theme::SPACE_8))
                .py(size(theme::SPACE_2))
                .role(Role::RadioButton)
                .aria_label(format!("{}: {}", option.name, value.name))
                .aria_selected(current)
                .when(i > 0, |c| {
                    c.border_l_1().border_color(color(theme::BORDER_STRONG))
                })
                .when(current, |c| {
                    c.bg(color(theme::BORDER_STRONG))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                })
                .child(value.name.clone());
            picks(choice, pick, set(option, &value.value)).test_support()
        });
        return rows.child(
            row.child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .rounded(size(theme::RADIUS_BUTTON))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(theme::text(theme::TEXT_SM))
                    .children(choices),
            )
            .test_support(),
        );
    }
    let unfold = option.id.clone();
    let row = row
        .role(Role::ComboBox)
        .aria_label(format!("{label}, {}", option.current_name()))
        .aria_expanded(open)
        .hover(|r| r.bg(color(theme::BORDER_STRONG)))
        .child(
            div()
                .text_color(color(theme::MUTED))
                .child(option.current_name().to_owned()),
        )
        .child(codicon(
            if open {
                Codicon::ChevronUp
            } else {
                Codicon::ChevronDown
            },
            theme::ICON_SIZE_SMALL,
            theme::MUTED,
        ));
    rows = rows.child(picks(row, pick, move || ModelPick::Unfold(unfold.clone())).test_support());
    if open {
        for (i, value) in option.values.iter().enumerate() {
            let current = value.value == option.current;
            let row = menu_row(
                id(&format!("-{i}")),
                None,
                value.name.clone(),
                value.description.clone(),
                current,
            )
            .pl(size(theme::SPACE_24))
            .role(Role::RadioButton)
            .aria_label(value.name.clone())
            .aria_selected(current);
            rows = rows.child(picks(row, pick, set(option, &value.value)).test_support());
        }
    }
    rows
}

/// A line over the composer: the agent did not take a choice (`085` US1.5).
pub(crate) fn refused_line(
    agent: &str,
    refused: &crate::agent_sessions::Refused,
    on_choose: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_default: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
) -> gpui_kit::AnyElement {
    let text = refused.line(agent);
    let reason = refused.reason.clone();
    div()
        .id("choice-refused")
        .mb(size(theme::SPACE_6))
        .px(size(theme::SPACE_14))
        .py(size(theme::SPACE_10))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_CARD))
        .bg(color(theme::ELEVATED))
        .role(Role::Alert)
        .aria_label(text.clone())
        .child(codicon(Codicon::Warning, theme::ICON_SIZE, theme::WARNING))
        .child(
            div()
                .id("choice-refused-text")
                .flex_1()
                .min_w_0()
                .tooltip(move |window, cx| Tooltip::new(reason.clone()).build(window, cx))
                .child(text),
        )
        .child(
            crate::chat::link("choice-refused-choose".into(), "Choose a Model")
                .tab_index(0)
                .role(Role::Button)
                .whitespace_nowrap()
                .on_click(on_choose)
                .test_support(),
        )
        .children(on_default.map(|on_default| {
            crate::chat::link("choice-refused-default".into(), "Send with Default")
                .tab_index(0)
                .role(Role::Button)
                .whitespace_nowrap()
                .on_click(on_default)
                .test_support()
        }))
        .test_support()
        .into_any_element()
}

/// A line over the composer: `typed` was not sent, as Coris has a control for
/// it (`085` US5.1).
pub(crate) fn own_line(
    agent: &str,
    typed: &str,
    control: OwnControl,
    on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui_kit::AnyElement {
    let text = format!("{agent} has no {typed} here. Coris has its own.");
    let button = match control {
        OwnControl::Model => "Choose Model\u{2026}",
        OwnControl::Login => "Log In\u{2026}",
        OwnControl::Logout => "Log Out\u{2026}",
        OwnControl::Folders => "Add Folder\u{2026}",
    };
    info_line("own-control", "own-control-open", text, button, on_open)
}

/// A line over the composer that says why something is not there, with the
/// button that helps.
pub(crate) fn info_line(
    id: &'static str,
    button_id: &'static str,
    text: String,
    button: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui_kit::AnyElement {
    div()
        .id(id)
        .mb(size(theme::SPACE_6))
        .px(size(theme::SPACE_14))
        .py(size(theme::SPACE_10))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_CARD))
        .bg(color(theme::ELEVATED))
        .role(Role::Alert)
        .aria_label(text.clone())
        .child(codicon(Codicon::Info, theme::ICON_SIZE, theme::PRIMARY))
        .child(div().flex_1().min_w_0().child(text))
        .child(
            crate::chat::link(button_id.into(), button)
                .tab_index(0)
                .role(Role::Button)
                .whitespace_nowrap()
                .on_click(on_click)
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// The agents to move the draft to: a tick on the session's, the missing
/// ones dimmed (`012` FR-011).
fn agent_menu(
    info: &SessionInfo,
    agents: &[crate::new_session::AgentCard],
    cx: &mut Context<Shell>,
) -> gpui_kit::Div {
    let mut body = div().flex().flex_col().child(menu_heading("AGENT"));
    for card in agents {
        let current = card.id == info.agent_id;
        let kinds = match (card.chat, card.terminal) {
            (true, true) => "chat + terminal",
            (true, false) => "chat",
            _ => "terminal",
        };
        let (sid, agent) = (info.id.clone(), card.id.clone());
        body = body.child(
            div()
                .id(ElementId::Name(
                    format!("composer-agent-{}", card.id).into(),
                ))
                .h(size(theme::AGENT_MENU_ROW_HEIGHT))
                .px(size(theme::SPACE_12))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .aria_label(card.name.clone())
                .child(
                    div()
                        .w(size(theme::SPACE_14))
                        .text_color(color(theme::SUCCESS))
                        .child(if current { "\u{2713}" } else { "" }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(color(if card.found {
                            theme::FOREGROUND_BRIGHT
                        } else {
                            theme::SUBTLE
                        }))
                        .child(card.name.clone()),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(if card.found {
                            theme::MUTED
                        } else {
                            theme::SUBTLE
                        }))
                        .child(if card.found { kinds } else { "Not installed" }),
                )
                .when(card.found, |row| {
                    row.cursor_pointer()
                        .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.close_composer_menu(&sid, cx);
                            if !current {
                                this.move_draft_to_agent(&sid, &agent, window, cx);
                            }
                        }))
                })
                .test_support(),
        );
    }
    let sid = info.id.clone();
    body.child(
        div()
            .h(size(1.))
            .my(size(theme::SPACE_4))
            .bg(color(theme::BORDER)),
    )
    .child(
        div()
            .id("composer-add-agent")
            .h(size(theme::AGENT_MENU_ROW_HEIGHT))
            .px(size(theme::SPACE_12))
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|r| r.bg(color(theme::BORDER_STRONG)))
            .text_color(color(theme::MUTED))
            .child("Add Agent\u{2026}")
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.close_composer_menu(&sid, cx);
                this.open_agent_settings(cx);
            }))
            .test_support(),
    )
}

fn mode_menu(info: &SessionInfo, cx: &mut Context<Shell>) -> gpui_kit::Div {
    let mut body = div().flex().flex_col().child(
        div()
            .px(size(theme::SPACE_12))
            .pt(size(theme::SPACE_4))
            .pb(size(theme::SPACE_6))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_4))
            .child(
                div()
                    .flex_1()
                    .text_size(theme::text(theme::TEXT_XS))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::MUTED))
                    .child("MODE"),
            )
            .child(keycap("Shift"))
            .child(keycap("Tab"))
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child("to switch"),
            ),
    );
    for (i, mode) in info.modes.available.iter().enumerate() {
        let (sid, mode_id) = (info.id.clone(), mode.id.clone());
        let lead = match mode_icon(mode) {
            Some(name) => codicon(name, theme::MODE_ICON_SIZE, theme::MUTED).into_any_element(),
            None => letter(mode_letter(mode), theme::MUTED).into_any_element(),
        };
        body = body.child(
            menu_row(
                ElementId::Name(format!("mode-{i}").into()),
                Some(
                    div()
                        .pt(size(theme::SPACE_2))
                        .child(lead)
                        .into_any_element(),
                ),
                mode.name.clone(),
                mode.description.clone(),
                Some(&mode.id) == info.modes.current.as_ref(),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.pick_mode(&sid, &mode_id, window, cx)
            }))
            .test_support(),
        );
    }
    body.child(menu_footer("This session only".into()))
}

/// What a click on row `i` of the commands menu runs.
pub(crate) type PickCommandFn =
    std::rc::Rc<dyn Fn(usize, &mut gpui_kit::Window, &mut gpui_kit::App)>;

/// The commands menu above a composer: `menu` in the popup, over the
/// whole field so the text being typed stays in view.
pub(crate) fn commands_popup(menu: gpui_kit::Div) -> impl IntoElement {
    deferred(
        popup("commands-menu", theme::COMMANDS_MENU_WIDTH)
            .left_0()
            .bottom_full()
            .mb(size(theme::COMPOSER_MENU_GAP))
            .child(menu)
            .test_support(),
    )
}

/// The agent's commands and skills that match the slash being typed
/// (`listed`); the highlighted row is what ⏎ picks, a click picks its own
/// with `on_pick`.
pub(crate) fn commands_menu(
    listed: &[&SlashCommand],
    pick: usize,
    scroll: &gpui_kit::ScrollHandle,
    footer: String,
    on_pick: PickCommandFn,
) -> gpui_kit::Div {
    let mut rows = div()
        .id("commands-list")
        .max_h(size(theme::COMMANDS_MENU_MAX_HEIGHT))
        .overflow_y_scroll()
        .track_scroll(scroll)
        .flex()
        .flex_col();
    if listed.is_empty() {
        rows = rows.child(
            div()
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_6))
                .text_color(color(theme::MUTED))
                .child("No command matches"),
        );
    }
    for (i, command) in listed.iter().enumerate() {
        let on_pick = on_pick.clone();
        rows = rows.child(
            div()
                .id(ElementId::Name(format!("command-{i}").into()))
                .flex()
                .flex_col()
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_6))
                .cursor_pointer()
                .when(i == pick, |r| r.bg(color(theme::SELECTED)))
                .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                .child(
                    div()
                        .flex()
                        .gap(size(theme::SPACE_8))
                        .child(
                            div()
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(format!("/{}", command.name)),
                        )
                        .children(
                            command
                                .hint
                                .clone()
                                .map(|hint| div().text_color(color(theme::SUBTLE)).child(hint)),
                        ),
                )
                .when(!command.description.is_empty(), |r| {
                    r.child(
                        div()
                            .truncate()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(command.description.clone()),
                    )
                })
                .on_click(move |_: &ClickEvent, window, cx| on_pick(i, window, cx))
                .test_support(),
        );
    }
    div()
        .flex()
        .flex_col()
        .child(menu_heading("COMMANDS"))
        .child(rows)
        .child(menu_footer(footer))
}

pub(crate) fn keycap(text: &'static str) -> gpui_kit::Div {
    div()
        .h(theme::room(theme::KEYCAP_HEIGHT, theme::TEXT_XS))
        .px(size(theme::SPACE_4))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_CHIP))
        .bg(color(theme::PANEL))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(theme::text(theme::TEXT_XS))
        .child(text)
}

/// A letter in a ring: the mode button's mark, and the mark of a mode
/// without an icon.
fn letter(text: String, token: u32) -> gpui_kit::Div {
    div()
        .size(theme::room(
            theme::MODE_LETTER_SIZE,
            theme::MODE_LETTER_TEXT,
        ))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border(gpui_kit::px(theme::MODE_LETTER_BORDER))
        .border_color(color(token))
        .text_size(theme::text(theme::MODE_LETTER_TEXT))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

/// The design's icons for the usual modes, found by the agent's id or name.
fn mode_icon(mode: &ModeChoice) -> Option<Codicon> {
    let both = format!("{} {}", mode.id, mode.name).to_lowercase();
    if both.contains("plan") {
        Some(Codicon::Checklist)
    } else if both.contains("accept") || both.contains("edit") {
        Some(Codicon::Code)
    } else if both.contains("default") || both.contains("ask") {
        Some(Codicon::Shield)
    } else {
        None
    }
}

/// The mode button's letter: "?" for asking, "E" for accepting edits, "P"
/// for planning, else the name's first letter.
fn mode_letter(mode: &ModeChoice) -> String {
    match mode_icon(mode) {
        Some(Codicon::Shield) => "?".into(),
        Some(Codicon::Code) => "E".into(),
        Some(Codicon::Checklist) => "P".into(),
        _ => mode
            .name
            .chars()
            .next()
            .map_or("?".into(), |c| c.to_uppercase().collect()),
    }
}

/// A 28 px high labelled control, such as the agent selector.
pub(crate) fn control() -> gpui_kit::Div {
    div()
        .h(size(theme::CONTROL_HEIGHT))
        .px(size(theme::SPACE_8))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_BUTTON))
        .whitespace_nowrap()
}

impl Shell {
    /// Opens `menu` for the session, or closes it when it is open; one
    /// popup at a time.
    pub(crate) fn toggle_composer_menu(
        &mut self,
        id: &SessionId,
        menu: ComposerMenu,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.menu = (s.menu != Some(menu)).then_some(menu);
            }
            cx.notify();
        });
    }

    /// Closes the session's popup; false when none was open.
    pub(crate) fn close_composer_menu(&mut self, id: &SessionId, cx: &mut Context<Self>) -> bool {
        self.agents.update(cx, |a, cx| {
            if a.mcp_back(id) {
                cx.notify();
                return true;
            }
            let open = a
                .session_mut(id)
                .and_then(|s| {
                    s.mention = None;
                    s.menu.take()
                })
                .is_some();
            if open {
                cx.notify();
            }
            open
        })
    }

    /// The composer's text changed: an "@" being typed opens the mention
    /// menu, a slash the commands menu, each at its first row; other text
    /// closes them.
    pub(crate) fn composer_changed(
        &mut self,
        composer: &Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) {
        use coris_agent::TriggerKind;
        let Some(id) = self
            .agents
            .read(cx)
            .by_composer(composer)
            .map(|s| s.info.id.clone())
        else {
            return;
        };
        let (text, caret) = {
            let c = composer.read(cx);
            (c.value().to_string(), c.cursor())
        };
        let kind = coris_agent::trigger_at(&text, caret).map(|t| t.kind);
        if kind == Some(TriggerKind::Mention) {
            self.update_mention(&id, cx);
            return;
        }
        self.agents.update(cx, |a, cx| {
            let Some(s) = a.session_mut(&id) else { return };
            if text.is_empty() {
                s.review_views.edited.clear();
                s.handed = false;
            }
            let typing = !s.info.commands.is_empty() && kind == Some(TriggerKind::Skill);
            if typing {
                s.menu = Some(ComposerMenu::Commands);
                s.mention = None;
                s.command_pick = 0;
                s.command_scroll.scroll_to_item(0);
                cx.notify();
                // The servers listed under "/mcp" are read, at no cost.
                if text.starts_with("/mcp") && a.mcp_wants_read(&id) {
                    a.mcp_run(&id, Vec::new(), cx);
                }
            } else if matches!(
                s.menu,
                Some(ComposerMenu::Commands) | Some(ComposerMenu::Mention)
            ) {
                s.menu = None;
                s.mention = None;
                cx.notify();
            }
        });
    }

    /// The Commands button: closes an open menu; else opens it, typing the
    /// slash into an empty composer.
    fn toggle_commands(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(composer) = self.agents.read(cx).session(id).map(|s| s.composer.clone()) else {
            return;
        };
        let open = self.agents.update(cx, |a, cx| {
            let s = a.session_mut(id)?;
            let open = s.menu != Some(ComposerMenu::Commands);
            s.menu = open.then_some(ComposerMenu::Commands);
            s.command_pick = 0;
            cx.notify();
            Some(open)
        });
        composer.update(cx, |c, cx| {
            if open == Some(true) && c.value().is_empty() {
                c.set_value("/", window, cx);
                c.set_cursor_position(Position::new(0, 1), window, cx);
            }
            c.focus(window, cx);
        });
    }

    /// Moves the commands menu's highlight by `delta`, wrapping.
    pub(crate) fn move_command_pick(
        &mut self,
        id: &SessionId,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        if self.agents.read(cx).session(id).and_then(|s| s.menu) == Some(ComposerMenu::Mention) {
            self.move_mention_pick(id, delta, cx);
            return;
        }
        self.agents.update(cx, |a, cx| {
            let Some(text) = a.session(id).map(|s| skill_text(&s.composer, cx)) else {
                return;
            };
            let mcp = a.mcp_slash_rows(id, &text).map(|r| r.len());
            let Some(s) = a.session_mut(id) else { return };
            let count = mcp.unwrap_or_else(|| listed_commands(&s.info, &text).len());
            if count == 0 {
                return;
            }
            s.command_pick = (s.command_pick as isize + delta).rem_euclid(count as isize) as usize;
            s.command_scroll.scroll_to_item(s.command_pick);
            cx.notify();
        });
    }

    /// Puts the listed command at `ix` (the highlighted one when `None`)
    /// into the composer, after a slash being typed is removed, and closes
    /// the menu; false when no command is listed there.
    /// Whether ⏎ in the commands menu would pick a command that takes no
    /// text while the composer holds nothing but its slash word: then the
    /// command is sent at once, as typed in a terminal.
    pub(crate) fn picks_a_whole_command(&self, id: &SessionId, cx: &gpui_kit::App) -> bool {
        let Some(s) = self.agents.read(cx).session(id) else {
            return false;
        };
        if s.menu != Some(ComposerMenu::Commands) {
            return false;
        }
        if self
            .agents
            .read(cx)
            .mcp_slash_rows(id, &skill_text(&s.composer, cx))
            .is_some()
        {
            return false;
        }
        let value = s.composer.read(cx).value().to_string();
        let word = value.trim();
        if !word.starts_with('/') || word.contains(char::is_whitespace) {
            return false;
        }
        listed_commands(&s.info, &skill_text(&s.composer, cx))
            .get(s.command_pick)
            .is_some_and(|c| c.hint.is_none())
    }

    pub(crate) fn pick_command(
        &mut self,
        id: &SessionId,
        ix: Option<usize>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.agents.read(cx).session(id).and_then(|s| s.menu) == Some(ComposerMenu::Mention) {
            return self.pick_mention(id, ix, window, cx);
        }
        if self.pick_mcp_slash(id, ix, window, cx) {
            return true;
        }
        let picked = self.agents.update(cx, |a, cx| {
            let s = a.session_mut(id)?;
            s.menu = None;
            cx.notify();
            let text = skill_text(&s.composer, cx);
            let name = listed_commands(&s.info, &text)
                .get(ix.unwrap_or(s.command_pick))?
                .name
                .clone();
            let (value, caret) = {
                let c = s.composer.read(cx);
                (c.value().to_string(), c.cursor())
            };
            // The slash word being typed is replaced; from the button, the
            // token goes before the text.
            let range = coris_agent::trigger_at(&value, caret)
                .filter(|t| t.kind == coris_agent::TriggerKind::Skill)
                .map_or(0..0, |t| t.start..caret);
            Some((s.composer.clone(), range, name))
        });
        let Some((composer, range, name)) = picked else {
            return false;
        };
        let token = gpui_kit::component::input::InlineToken::new(
            format!("skill:{name}"),
            format!("/{name}"),
        );
        composer.update(cx, |c, cx| {
            if c.replace_range_with_token(range, token, window, cx).is_ok() {
                c.insert(" ", window, cx);
            }
        });
        true
    }

    /// Opens the model menu of the session, the focus on its button.
    pub(crate) fn open_model_menu(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.menu = Some(ComposerMenu::Model);
                let focus = cx.focus_handle().tab_stop(true).tab_index(0);
                s.model_focus.get_or_insert(focus).focus(window, cx);
            }
            cx.notify();
        });
    }

    /// "Choose Model…": the menu of the draft or of the session shown.
    pub(crate) fn choose_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_center(crate::CenterTab::Chat, cx);
        if let Some(draft) = self.draft.clone().filter(|_| self.draft_shown(cx)) {
            draft.update(cx, |d, cx| d.open_model(window, cx));
        } else if let Some(id) = self.agents.read(cx).selected_id().cloned() {
            self.open_model_menu(&id, window, cx);
        }
    }

    /// Whether the draft or the session shown has a model menu.
    pub(crate) fn has_models(&self, cx: &App) -> bool {
        if self.draft_shown(cx) {
            let draft = self.draft.as_ref().map(|d| d.read(cx).options(cx));
            return matches!(draft, Some(crate::agent_sessions::DraftOptions::Known(_)));
        }
        let session = self.agents.read(cx).selected();
        session.is_some_and(|s| !coris_agent::shown_options(&s.info.config).is_empty())
    }

    fn pick_option(
        &mut self,
        id: &SessionId,
        pick: ModelPick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let composer = self.agents.update(cx, |a, cx| {
            cx.notify();
            let close = match pick {
                ModelPick::Set {
                    option,
                    value,
                    model,
                } => {
                    a.set_config(id, &option, &value, cx);
                    model
                }
                ModelPick::Unfold(option) => {
                    let s = a.session_mut(id)?;
                    s.unfolded = (s.unfolded.as_ref() != Some(&option)).then_some(option);
                    false
                }
            };
            let s = a.session_mut(id).filter(|_| close)?;
            s.menu = None;
            Some(s.composer.clone())
        });
        // The menu is gone: the focus goes back to the message.
        if let Some(composer) = composer {
            composer.update(cx, |c, cx| c.focus(window, cx));
        }
    }

    /// Shift Tab: the next of the agent's modes.
    pub(crate) fn next_mode(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let next = self
            .agents
            .read(cx)
            .session(id)
            .and_then(|s| s.info.modes.next().map(|m| m.id.clone()));
        match next {
            Some(mode) => {
                self.pick_mode(id, &mode, window, cx);
                true
            }
            None => false,
        }
    }

    /// Switches to `mode`; one that skips permissions is confirmed once per
    /// session (R6).
    pub(crate) fn pick_mode(
        &mut self,
        id: &SessionId,
        mode: &str,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.agents.update(cx, |a, cx| {
            let s = a.session_mut(id)?;
            s.menu = None;
            cx.notify();
            let choice = s.info.modes.available.iter().find(|m| m.id == mode)?;
            Some((
                choice.name.clone(),
                choice.skips_permissions,
                s.skip_confirmed,
            ))
        });
        let Some((name, skips, confirmed)) = found else {
            return;
        };
        if !skips || confirmed {
            self.agents.update(cx, |a, cx| a.set_mode(id, mode, cx));
            return;
        }
        let shell = cx.entity().downgrade();
        let (id, mode) = (id.clone(), mode.to_owned());
        crate::dialog::destructive(
            crate::dialog::Destructive {
                typed: None,
                title: format!("Switch to {name}?").into(),
                names: Vec::new(),
                consequence: "The agent will act without asking you first.".into(),
                confirm: "Switch".into(),
                on_confirm: std::rc::Rc::new(move |_, cx| {
                    let (id, mode) = (id.clone(), mode.clone());
                    shell
                        .update(cx, |this, cx| {
                            this.agents.update(cx, |a, cx| {
                                if let Some(s) = a.session_mut(&id) {
                                    s.skip_confirmed = true;
                                }
                                a.set_mode(&id, &mode, cx);
                            })
                        })
                        .ok();
                }),
            },
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod ring_tests {
    use super::*;

    #[test]
    fn the_ring_changes_colour_at_60_and_80() {
        assert_eq!(ring_style(59), (theme::MUTED, "59% used".into()));
        assert_eq!(ring_style(60).0, theme::WARNING);
        assert_eq!(ring_style(79).0, theme::WARNING);
        assert_eq!(ring_style(80).0, theme::DANGER);
        assert!(ring_style(80).1.contains("Compacts soon"));
        assert!(!ring_style(79).1.contains("Compacts soon"));
    }
}
