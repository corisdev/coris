//! Sub-agents in the chat (`049`; `Subagents.dc.html` and `Main.dc.html` @
//! `adafc19`): a block where each started, the header over a turn that
//! started several, its transcript beside the chat, and the rows of the
//! Agent map and the sessions list.

use coris_agent::plan::plain_head;
use coris_agent::{
    Conversation, PermissionKind, PermissionRequest, SessionId, SubagentState, ToolCall, ToolKind,
    ToolStatus,
};
use gpui_kit::component::text::{MarkdownExtensions, TextView};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ElementId, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    WeakEntity, div, px, rgba,
};

use crate::Shell;
use crate::chat::{act, agent_markdown, chevron, eid};
use crate::diagrams::Place;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::{dot, spinning};

/// What a sub-agent's block, transcript and rows show, read from the
/// conversation.
#[derive(Clone, Debug)]
pub(crate) struct Subagent {
    pub id: String,
    /// Its type (`Explore`, `general-purpose`, …); empty when not given.
    pub kind: String,
    pub task: String,
    pub prompt: String,
    pub state: SubagentState,
    /// It can be stopped alone; else Stop stops the turn.
    pub cancel: bool,
    pub returned: Option<String>,
    pub error: Option<String>,
    /// The calls it made, oldest first.
    pub steps: Vec<ToolCall>,
    pub messages: Vec<String>,
    /// Its pending permission request.
    pub request: Option<PermissionRequest>,
    /// The other ways to approve its plan are listed (`069`).
    pub plan_menu: bool,
    /// Unix milliseconds.
    pub started_at: u64,
    pub ended_at: Option<u64>,
    /// The block shows its steps: while it runs, unless the user folded it.
    pub open: bool,
}

impl Subagent {
    /// `toggled`: the user folded or opened the block against its default.
    pub fn of(call: &ToolCall, conversation: &Conversation, toggled: bool) -> Option<Self> {
        let agent = call.subagent.as_ref()?;
        let state = conversation.subagent_state(call)?;
        Some(Subagent {
            id: call.id.clone(),
            kind: agent.kind.clone(),
            task: if agent.task.is_empty() {
                call.title.clone()
            } else {
                agent.task.clone()
            },
            prompt: agent.prompt.clone(),
            state,
            cancel: agent.cancel,
            returned: call.subagent_returned(),
            error: agent.error.clone(),
            steps: conversation
                .calls_of(&call.id)
                .into_iter()
                .cloned()
                .collect(),
            messages: agent
                .messages
                .iter()
                .map(|m| m.text.trim().to_owned())
                .filter(|t| !t.is_empty())
                .collect(),
            request: conversation.subagent_request(&call.id).cloned(),
            plan_menu: false,
            started_at: call.started_at,
            ended_at: call.ended_at,
            open: state.is_live() != toggled,
        })
    }

    /// How long it has run, in seconds.
    pub fn secs(&self, now: u64) -> u64 {
        self.ended_at.unwrap_or(now).saturating_sub(self.started_at) / 1000
    }

    /// "4 tools · 1m 12s".
    pub fn counts(&self, now: u64) -> String {
        let tools = match self.steps.len() {
            1 => "1 tool".to_owned(),
            n => format!("{n} tools"),
        };
        format!(
            "{tools} \u{b7} {}",
            crate::agent_sessions::duration_text(self.secs(now))
        )
    }

    /// What it does now: its running step, waiting, or how it ended.
    pub fn doing(&self) -> String {
        match self.state {
            SubagentState::Waiting => "waiting for you".into(),
            SubagentState::Running => self
                .steps
                .iter()
                .rev()
                .find(|s| !s.status.is_finished())
                .map_or_else(|| "working".into(), step_label),
            SubagentState::Done => "done".into(),
            SubagentState::Stopped => "stopped".into(),
            SubagentState::Failed => "failed".into(),
            SubagentState::Unknown => "state unknown".into(),
        }
    }

    /// "Explore · Find every caller", or the task alone.
    pub fn line(&self) -> String {
        if self.kind.is_empty() {
            self.task.clone()
        } else {
            format!("{} \u{b7} {}", self.kind, self.task)
        }
    }
}

/// "2 running · 1 waiting for you · 1 done" over a turn's sub-agents.
pub(crate) fn group_text(agents: &[Subagent]) -> String {
    let count = |f: fn(SubagentState) -> bool| agents.iter().filter(|a| f(a.state)).count();
    let parts = [
        (count(|s| s == SubagentState::Running), "running"),
        (count(|s| s == SubagentState::Waiting), "waiting for you"),
        (count(|s| s == SubagentState::Done), "done"),
        (count(|s| s == SubagentState::Stopped), "stopped"),
        (count(|s| s == SubagentState::Failed), "failed"),
    ];
    parts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, what)| format!("{n} {what}"))
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// A step's one line: its title's first line.
fn step_label(call: &ToolCall) -> String {
    if let Some(mcp) = &call.mcp {
        return format!("{} {}", mcp.label(), mcp.detail).trim_end().into();
    }
    call.title
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// The state's icon (`Subagents.dc.html` card 5).
pub(crate) fn state_icon(state: SubagentState) -> AnyElement {
    let side = theme::SUBAGENT_STATE_ICON;
    let frame = || {
        div()
            .size(size(side))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
    };
    match state {
        SubagentState::Running => spinning(
            codicon(Codicon::Loading, side, theme::SUBAGENT),
            "subagent-spinner",
        ),
        SubagentState::Waiting => frame()
            .child(dot(theme::AGENT, theme::SUBAGENT_STATE_DOT))
            .into_any_element(),
        SubagentState::Done => codicon(Codicon::Check, side, theme::SUCCESS).into_any_element(),
        SubagentState::Stopped => frame()
            .child(codicon(
                Codicon::DebugStop,
                theme::SUBAGENT_STOP_ICON,
                theme::MUTED,
            ))
            .into_any_element(),
        SubagentState::Failed => codicon(Codicon::Close, side, theme::DANGER).into_any_element(),
        SubagentState::Unknown => {
            codicon(Codicon::CircleLarge, side, theme::SUBTLE).into_any_element()
        }
    }
}

/// The type as a purple chip.
fn kind_chip(kind: &str) -> AnyElement {
    div()
        .flex_shrink_0()
        .h(theme::room(theme::SUBAGENT_CHIP_HEIGHT, theme::TEXT_XS))
        .px(size(theme::SPACE_6))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_CHIP))
        .border_1()
        .border_color(color(theme::SUBAGENT_CHIP_BORDER))
        .text_size(theme::text(theme::TEXT_XS))
        .text_color(color(theme::SUBAGENT))
        .whitespace_nowrap()
        .child(kind.to_owned())
        .into_any_element()
}

/// A 24 px icon button (`.ib`).
pub(crate) fn icon_button(
    id: SharedString,
    name: Codicon,
    side: f32,
    tip: &'static str,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .size(size(theme::SUBAGENT_BUTTON))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .cursor_pointer()
        .hover(|s| s.bg(color(theme::BORDER_STRONG)))
        .child(codicon(name, side, theme::MUTED))
        .aria_label(tip)
        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
}

/// The Stop button of a sub-agent: alone, or the whole turn when the agent
/// cannot stop it alone.
fn stop_button(
    id: SharedString,
    agent: &Subagent,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
) -> AnyElement {
    let (sid, child) = (sid.clone(), agent.id.clone());
    icon_button(
        id,
        Codicon::DebugStop,
        theme::SUBAGENT_STOP_ICON,
        if agent.cancel {
            "Stop this subagent"
        } else {
            "Stop the turn"
        },
    )
    .on_click(act(shell, move |this, _, cx| {
        cx.stop_propagation();
        this.agents.read(cx).stop_subagent(&sid, Some(&child));
    }))
    .test_support()
    .into_any_element()
}

/// One step: its kind's icon, or a spinner while it runs, and its title.
fn step_row(ix: usize, n: usize, call: &ToolCall, mono: &SharedString) -> AnyElement {
    let running = !call.status.is_finished();
    let glyph = match call.kind {
        ToolKind::Search => Codicon::Search,
        ToolKind::Fetch => Codicon::Globe,
        ToolKind::Run => Codicon::Terminal,
        ToolKind::Edit | ToolKind::Create | ToolKind::Delete | ToolKind::Move => Codicon::Edit,
        _ => Codicon::File,
    };
    let label = step_label(call);
    div()
        .id(SharedString::from(format!("subagent-step-{ix}-{n}")))
        .h(theme::room(theme::SUBAGENT_STEP_HEIGHT, theme::TEXT_BASE))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(if running {
            spinning(
                codicon(Codicon::Loading, theme::SUBAGENT_STEP_ICON, theme::SUBAGENT),
                "subagent-step-spinner",
            )
        } else {
            codicon(glyph, theme::SUBAGENT_STEP_ICON, theme::MUTED).into_any_element()
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(mono.clone())
                .text_size(theme::code(theme::TEXT_SM))
                .text_color(color(if running {
                    theme::FOREGROUND_BRIGHT
                } else {
                    theme::FOREGROUND
                }))
                .when(call.status == ToolStatus::Failed, |d| {
                    d.text_color(color(theme::DANGER))
                })
                .child(if running { label + "\u{2026}" } else { label }),
        )
        .aria_label(step_label(call))
        .test_support()
        .into_any_element()
}

/// A sub-agent's permission request, inside its block (US3).
fn request_box(
    ix: usize,
    agent: &Subagent,
    request: &PermissionRequest,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    let who = if agent.kind.is_empty() {
        "The subagent".to_owned()
    } else {
        agent.kind.clone()
    };
    let what = match &request.command {
        Some(command) => div()
            .flex()
            .flex_wrap()
            .gap(size(theme::SPACE_4))
            .child(format!("{who} wants to run"))
            .child(
                div()
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_BASE))
                    .text_color(color(theme::WARNING))
                    .child(command.lines().next().unwrap_or_default().to_owned()),
            ),
        None => div().child(format!("{who}: {}", request.title)),
    };
    let allow = request.options.iter().find(|o| o.kind.allows()).cloned();
    let deny = request.options.iter().find(|o| !o.kind.allows()).cloned();
    let answer = |option: coris_agent::PermissionOption, primary: bool, name: &str| {
        let (sid, request) = (sid.clone(), request.id);
        div()
            .id(SharedString::from(format!("subagent-{name}-{ix}")))
            .px(size(theme::SPACE_10))
            .py(size(3.))
            .rounded(size(theme::RADIUS_ICON_BUTTON))
            .cursor_pointer()
            .text_size(theme::text(theme::TEXT_SM))
            .when(primary, |b| {
                b.bg(color(theme::fill(theme::AGENT)))
                    .text_color(color(theme::ON_FILL))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!primary, |b| {
                b.border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .text_color(color(theme::FOREGROUND))
            })
            .child(if primary { "Allow once" } else { "Deny" })
            .on_click(act(shell, move |this, _, cx| {
                this.agents.read(cx).decide(&sid, request, &option.id);
            }))
            .test_support()
    };
    div()
        .id(eid("subagent-request", ix))
        .mt(size(theme::SPACE_6))
        .mb(size(theme::SPACE_2))
        .px(size(theme::SPACE_10))
        .py(size(theme::SPACE_8))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_7))
        .rounded(size(theme::SUBAGENT_REQUEST_RADIUS))
        .border_1()
        .border_color(color(theme::SUBAGENT_WAITING_BORDER))
        .bg(rgba(theme::SUBAGENT_REQUEST_BG))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .child(what)
        .when(request.kind == PermissionKind::Plan, |b| {
            let refuse = deny.as_ref().map(|o| o.label.clone());
            let menu = agent.plan_menu;
            b.child(crate::plan_card::answer_buttons(
                ix, request, refuse, menu, shell, sid,
            ))
        })
        .when(request.kind != PermissionKind::Plan, |b| {
            b.child(
                div()
                    .flex()
                    .gap(size(theme::SPACE_6))
                    .children(allow.map(|o| answer(o, true, "allow")))
                    .children(deny.map(|o| answer(o, false, "deny"))),
            )
        })
        .test_support()
        .into_any_element()
}

/// The header over the first of a turn's sub-agents when it started two or
/// more: their number, their states, and Stop all while any runs.
pub(crate) fn group_header(
    ix: usize,
    agents: &[Subagent],
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
) -> AnyElement {
    let live = agents.iter().any(|a| a.state.is_live());
    let sid = sid.clone();
    div()
        .id(eid("subagents-header", ix))
        .mb(size(theme::SPACE_6))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(
            div()
                .text_size(theme::text(theme::TEXT_XS))
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("{} SUBAGENTS", agents.len())),
        )
        .child(div().min_w_0().truncate().child(group_text(agents)))
        .child(div().flex_1())
        .when(live, |d| {
            d.child(
                div()
                    .id(eid("subagents-stop-all", ix))
                    .cursor_pointer()
                    .hover(|s| s.text_color(color(theme::FOREGROUND_BRIGHT)))
                    .child("Stop all")
                    .on_click(act(shell, move |this, _, cx| {
                        this.agents.read(cx).stop_subagent(&sid, None);
                    }))
                    .test_support(),
            )
        })
        .aria_label(group_text(agents))
        .test_support()
        .into_any_element()
}

/// A sub-agent's block in the transcript (US1), and what it returned under
/// it once it ended.
pub(crate) fn block(
    ix: usize,
    agent: &Subagent,
    column: Pixels,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    let now = coris_agent::now_millis();
    let live = agent.state.is_live();
    let waiting = agent.state == SubagentState::Waiting;
    let (toggle_sid, toggle_id) = (sid.clone(), agent.id.clone());
    let (open_sid, open_id) = (sid.clone(), agent.id.clone());
    let header = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .pl(size(theme::SPACE_8))
        .pr(size(theme::SPACE_6))
        .py(size(theme::SPACE_2))
        .child(
            div()
                .id(eid("subagent-toggle", ix))
                .flex_1()
                .min_w_0()
                .h(theme::room(theme::SUBAGENT_BUTTON, theme::TEXT_BASE))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .cursor_pointer()
                .child(chevron(agent.open))
                .child(state_icon(agent.state))
                .child(codicon(
                    Codicon::Robot,
                    theme::SUBAGENT_BOT,
                    theme::SUBAGENT,
                ))
                .when(!agent.kind.is_empty(), |d| d.child(kind_chip(&agent.kind)))
                .child(
                    div()
                        .id(eid("subagent-task", ix))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(agent.task.clone())
                        .test_support(),
                )
                .aria_label("Show the subagent\u{2019}s steps")
                .on_click(act(shell, move |this, _, cx| {
                    this.agents
                        .update(cx, |a, cx| a.toggle_subagent(&toggle_sid, &toggle_id, cx));
                }))
                .test_support(),
        )
        .child(
            div()
                .id(eid("subagent-counts", ix))
                .flex_shrink_0()
                .font_family(mono.clone())
                .text_size(theme::code(theme::SUBAGENT_COUNTS_TEXT))
                .text_color(color(theme::MUTED))
                .child(agent.counts(now))
                .aria_label(agent.counts(now))
                .test_support(),
        )
        .when(live, |h| {
            h.child(stop_button(
                format!("subagent-stop-{ix}").into(),
                agent,
                shell,
                sid,
            ))
        })
        .child(
            icon_button(
                format!("subagent-open-{ix}").into(),
                Codicon::LinkExternal,
                theme::TEXT_BASE,
                "Open the subagent\u{2019}s transcript",
            )
            .on_click(act(shell, move |this, _, cx| {
                this.agents
                    .update(cx, |a, cx| a.open_subagent(&open_sid, &open_id, cx));
            }))
            .test_support(),
        );
    let shown = agent.steps.len().min(theme::SUBAGENT_STEPS_SHOWN);
    let earlier = agent.steps.len() - shown;
    let insets = theme::SUBAGENT_EDGE + theme::SUBAGENT_STEPS_INSET + theme::SPACE_12;
    let column = column - size(insets) - px(1.);
    let body =
        ((agent.open && !agent.steps.is_empty())
            || agent.request.is_some()
            || (agent.state == SubagentState::Failed && agent.error.is_some()))
        .then(|| {
            let (all_sid, all_id) = (sid.clone(), agent.id.clone());
            div()
                .id(eid("subagent-steps", ix))
                .border_t_1()
                .border_color(color(theme::SELECTED))
                .pt(size(theme::SPACE_2))
                .pb(size(theme::SPACE_8))
                .pl(size(theme::SUBAGENT_STEPS_INSET))
                .pr(size(theme::SPACE_12))
                .flex()
                .flex_col()
                .gap(size(1.))
                .when(agent.open, |d| {
                    d.children(agent.steps.iter().enumerate().skip(earlier).flat_map(
                        |(n, call)| {
                            let at = crate::tool_pictures::Place {
                                row: format!("{ix}-{n}"),
                                column,
                                shell,
                                sid,
                            };
                            let pictures = crate::tool_pictures::under([call], &at);
                            std::iter::once(step_row(ix, n, call, mono)).chain(pictures)
                        },
                    ))
                    .when(earlier > 0, |d| {
                        d.child(
                            div()
                                .id(eid("subagent-all-steps", ix))
                                .mt(size(theme::SPACE_2))
                                .cursor_pointer()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .hover(|s| s.text_color(color(theme::FOREGROUND_BRIGHT)))
                                .child(format!("Show all {} steps", agent.steps.len()))
                                .on_click(act(shell, move |this, _, cx| {
                                    this.agents
                                        .update(cx, |a, cx| a.open_subagent(&all_sid, &all_id, cx));
                                }))
                                .test_support(),
                        )
                    })
                })
                .children(
                    agent
                        .request
                        .as_ref()
                        .map(|r| request_box(ix, agent, r, shell, sid, mono)),
                )
                .children(
                    agent
                        .error
                        .as_ref()
                        .filter(|_| agent.state == SubagentState::Failed)
                        .map(|e| {
                            div()
                                .pt(size(theme::SPACE_4))
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::DANGER))
                                .child(e.clone())
                        }),
                )
                .test_support()
        });
    // The purple left edge: the frame's color behind a 2 px inset.
    let frame = div()
        .rounded(size(theme::RADIUS_CARD))
        .bg(color(theme::SUBAGENT))
        .pl(size(theme::SUBAGENT_EDGE))
        .child(
            div()
                .rounded_r(size(theme::RADIUS_CARD))
                .rounded_l(size(theme::RADIUS_CARD - theme::SUBAGENT_EDGE))
                .border_t_1()
                .border_r_1()
                .border_b_1()
                .border_color(color(if waiting {
                    theme::SUBAGENT_WAITING_BORDER
                } else {
                    theme::BORDER_STRONG
                }))
                .bg(color(theme::SUBAGENT_BLOCK))
                .flex()
                .flex_col()
                .text_size(theme::text(theme::TEXT_BASE))
                .child(header)
                .children(body),
        );
    // Folded, it is three lines of plain words, and a click opens the block.
    // Open, it is all of it as the agent's Markdown, whose text and links take
    // the clicks: the header folds it.
    let (returned_sid, returned_id) = (sid.clone(), agent.id.clone());
    let returned = agent.returned.as_ref().filter(|_| !live).map(|text| {
        let returned = div()
            .id(eid("subagent-returned", ix))
            .ml(size(theme::SUBAGENT_RETURNED_INSET))
            .mt(size(theme::SPACE_4))
            .py(size(theme::SPACE_6))
            .px(size(theme::SPACE_10))
            .border_l_2()
            .border_color(color(theme::SELECTED))
            .text_size(theme::text(theme::SUBAGENT_RETURNED_TEXT))
            .text_color(color(theme::MUTED));
        if agent.open {
            return returned
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_4))
                .child("Returned:")
                .child(answer(
                    eid("subagent-returned-text", ix),
                    text.trim().to_owned(),
                    Some(ix),
                    (shell, sid, mono),
                ))
                .test_support();
        }
        let words = plain_head(text, theme::SUBAGENT_RETURNED_CHARS);
        let line = format!("Returned: \u{201c}{words}\u{201d}");
        returned
            .cursor_pointer()
            .text_ellipsis()
            .line_clamp(3)
            .aria_label(line.clone())
            .child(line)
            .on_click(act(shell, move |this, _, cx| {
                this.agents.update(cx, |a, cx| {
                    a.toggle_subagent(&returned_sid, &returned_id, cx)
                });
            }))
            .test_support()
    });
    div()
        .id(eid("subagent", ix))
        .flex()
        .flex_col()
        .child(frame)
        .children(returned)
        .aria_label(agent.line())
        .test_support()
        .into_any_element()
}

/// What a sub-agent said, with its diagrams, in `row` of the chat or in its
/// pane.
fn answer(
    id: ElementId,
    text: String,
    row: Option<usize>,
    (shell, sid, mono): (&WeakEntity<Shell>, &SessionId, &SharedString),
) -> TextView {
    let place = Place::Fixed {
        session: sid.clone(),
        row,
        name: id.clone(),
    };
    let base = MarkdownExtensions::default();
    crate::diagrams::drawn(agent_markdown(id, text, mono), base, place, mono, shell)
}

/// The sub-agent's transcript beside the chat (US4): read only, with Stop
/// while it runs and ×.
pub(crate) fn pane(
    agent: &Subagent,
    tasks: &[crate::background_tasks::Shown],
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    let close_sid = sid.clone();
    let (started, _) = crate::chat::turn_time(agent.started_at, &jiff::tz::TimeZone::system());
    let header = div()
        .relative()
        .h(size(theme::SUBAGENT_PANE_HEADER))
        .flex_shrink_0()
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_8))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .border_b_1()
        .border_color(color(theme::BORDER))
        // The purple top line keeps it apart from a side chat.
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(size(theme::SUBAGENT_EDGE))
                .bg(color(theme::SUBAGENT)),
        )
        .child(codicon(
            Codicon::Robot,
            theme::SUBAGENT_BOT,
            theme::SUBAGENT,
        ))
        .when(!agent.kind.is_empty(), |h| {
            h.child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(agent.kind.clone()),
            )
        })
        .child(
            div()
                .id("subagent-pane-task")
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(color(theme::MUTED))
                .child(agent.task.clone())
                .test_support(),
        )
        .when(agent.state.is_live(), |h| {
            h.child(stop_button("subagent-pane-stop".into(), agent, shell, sid))
        })
        .child(
            icon_button(
                "subagent-pane-close".into(),
                Codicon::Close,
                theme::ICON_SIZE_SMALL,
                "Close",
            )
            .on_click(act(shell, move |this, _, cx| {
                this.agents
                    .update(cx, |a, cx| a.close_subagent(&close_sid, cx));
            }))
            .test_support(),
        );
    let messages = agent.messages.iter().enumerate().map(|(n, text)| {
        div()
            .id(SharedString::from(format!("subagent-pane-message-{n}")))
            .flex()
            .gap(size(theme::SPACE_8))
            .child(
                div()
                    .mt(size(theme::SPACE_7))
                    .child(dot(theme::SUBTLE, theme::SUBAGENT_STATE_DOT)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(theme::text(theme::SUBAGENT_RETURNED_TEXT))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(answer(
                        ElementId::Name(format!("subagent-pane-{}-{n}", agent.id).into()),
                        text.clone(),
                        None,
                        (shell, sid, mono),
                    )),
            )
            .test_support()
    });
    let body =
        div()
            .id("subagent-pane-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(size(theme::SPACE_12))
            .py(size(theme::SPACE_10))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_8))
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::SUBTLE))
                    .child(format!("Started at {started} \u{b7} own context")),
            )
            .when(!agent.prompt.is_empty(), |b| {
                b.child(
                    div()
                        .id("subagent-pane-prompt")
                        .px(size(theme::SPACE_10))
                        .py(size(theme::SPACE_7))
                        .rounded(size(theme::RADIUS_CARD))
                        .bg(color(theme::ELEVATED))
                        .flex()
                        .flex_col()
                        .gap(size(theme::SPACE_4))
                        .text_size(theme::text(theme::SUBAGENT_RETURNED_TEXT))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(
                            div()
                                .text_size(theme::text(theme::TEXT_XS))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color(theme::MUTED))
                                .child("TASK FROM THE MAIN AGENT"),
                        )
                        .child(agent_markdown(
                            "subagent-pane-prompt-text".into(),
                            agent.prompt.clone(),
                            mono,
                        ))
                        .test_support(),
                )
            })
            .child(div().flex().flex_col().gap(size(1.)).children(
                agent.steps.iter().enumerate().map(|(n, call)| {
                    match tasks.iter().find(|t| t.call.as_ref() == Some(&call.id)) {
                        Some(task) => div()
                            .py(size(theme::SPACE_4))
                            .child(crate::background_tasks::card(task, shell, sid, mono))
                            .into_any_element(),
                        None => {
                            let at = crate::tool_pictures::Place {
                                row: format!("pane-{n}"),
                                column: size(theme::SIDE_CHAT_WIDTH - 2. * theme::SPACE_12)
                                    - px(1.),
                                shell,
                                sid,
                            };
                            div()
                                .child(step_row(usize::MAX, n, call, mono))
                                .children(crate::tool_pictures::under([call], &at))
                                .into_any_element()
                        }
                    }
                }),
            ))
            .children(messages)
            .children(agent.error.as_ref().map(|e| {
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::DANGER))
                    .child(e.clone())
            }));
    div()
        .id("subagent-pane")
        .size_full()
        .flex()
        .flex_col()
        .text_size(theme::text(theme::TEXT_BASE))
        .child(header)
        .child(body)
        .child(
            div()
                .id("subagent-pane-note")
                .mx(size(theme::SPACE_12))
                .mb(size(theme::SPACE_12))
                .px(size(theme::SPACE_10))
                .py(size(theme::SPACE_8))
                .rounded(size(theme::RADIUS_CARD))
                .bg(color(theme::SUNKEN))
                .border_1()
                .border_dashed()
                .border_color(color(theme::BORDER_STRONG))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::SUBTLE))
                .child(
                    "Subagents take instructions only from the main agent. Ask the main \
                     agent to change its task.",
                )
                .test_support(),
        )
        .test_support()
        .into_any_element()
}
