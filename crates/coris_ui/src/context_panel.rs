//! The context panel (`040` US7): what fills the window, by category, and
//! which tools put what in it. It shows what the agent's `/context` said and
//! what the transcript holds; it never adds to the transcript.

use coris_agent::{Category, ContextReport, SessionId, Square, Tip, ToolUsage};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div,
};

use crate::Shell;
use crate::agent_sessions::{ContextResult, ContextTab};
use crate::chat::compact_tokens;
use crate::theme::{self, color, size};
use crate::widgets::icon;
use gpui_kit::assets::IconName;

/// The colour of a category's swatch and squares.
pub fn category_color(category: &Category) -> u32 {
    match category {
        Category::SystemPrompt => theme::CONTEXT_SYSTEM,
        Category::SystemTools => theme::CONTEXT_TOOLS,
        Category::McpTools => theme::CONTEXT_MCP,
        Category::MemoryFiles => theme::CONTEXT_MEMORY,
        Category::Skills => theme::CONTEXT_SKILLS,
        Category::Messages => theme::CONTEXT_MESSAGES,
        Category::Free | Category::AutocompactBuffer => theme::BORDER_STRONG,
        Category::Other(_) => theme::SUBTLE,
    }
}

fn category_name(category: &Category) -> String {
    match category {
        Category::SystemPrompt => "System prompt".into(),
        Category::SystemTools => "System tools".into(),
        Category::McpTools => "MCP tools".into(),
        Category::MemoryFiles => "Memory files".into(),
        Category::Skills => "Skills".into(),
        Category::Messages => "Messages".into(),
        Category::Free => "Free space".into(),
        Category::AutocompactBuffer => "Autocompact buffer".into(),
        Category::Other(name) => name.clone(),
    }
}

/// "hh:mm" of a Unix-millisecond time, in the local zone.
fn clock(ms: u64) -> String {
    jiff::Timestamp::from_millisecond(ms as i64)
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// What the panel needs of a session, copied out so the render holds no borrow.
pub struct PanelData {
    pub id: SessionId,
    pub title: String,
    pub agent: String,
    pub tab: ContextTab,
    pub loading: bool,
    pub busy: bool,
    pub result: Option<ContextResult>,
    pub at: Option<u64>,
    pub usage: ToolUsage,
    pub tip: Option<Tip>,
    pub can_compact: bool,
}

fn button(
    id: &'static str,
    label: impl Into<gpui_kit::SharedString>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .h(size(theme::CONTROL_HEIGHT))
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .cursor_pointer()
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .child(label.into())
}

fn heading(text: &str) -> gpui_kit::Div {
    div()
        .text_size(size(theme::TEXT_XS))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color(theme::SUBTLE))
        .child(text.to_uppercase())
}

fn row(left: impl IntoElement, right: impl IntoElement) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(size(theme::SPACE_8))
        .text_size(size(theme::TEXT_SM))
        .child(left)
        .child(right)
}

pub fn render(data: PanelData, cx: &mut Context<Shell>) -> AnyElement {
    let id = data.id.clone();
    let tabs = [
        (ContextTab::Overview, "Overview", "context-tab-overview"),
        (ContextTab::ToolsUsed, "Tools used", "context-tab-tools"),
    ]
    .map(|(tab, label, eid)| {
        let session = id.clone();
        div()
            .id(eid)
            .px(size(theme::SPACE_8))
            .py(size(theme::SPACE_4))
            .cursor_pointer()
            .text_size(size(theme::TEXT_SM))
            .border_b_2()
            .border_color(color(if tab == data.tab {
                theme::PRIMARY
            } else {
                theme::PANEL
            }))
            .text_color(color(if tab == data.tab {
                theme::FOREGROUND_BRIGHT
            } else {
                theme::MUTED
            }))
            .child(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.agents.update(cx, |a, cx| {
                    if let Some(s) = a.session_mut(&session).and_then(|s| s.context.as_mut()) {
                        s.tab = tab;
                    }
                    cx.notify();
                });
            }))
            .test_support()
    });
    let refresh = {
        let session = id.clone();
        button(
            "context-refresh",
            if data.loading {
                "Reading\u{2026}"
            } else {
                "Refresh"
            },
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.agents
                .update(cx, |a, cx| a.refresh_context(&session, cx));
        }))
        .test_support()
    };
    let close = {
        let session = id.clone();
        div()
            .id("context-close")
            .cursor_pointer()
            .child(icon(IconName::X, theme::ICON_SIZE, theme::MUTED))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.agents
                    .update(cx, |a, cx| a.close_context(&session, cx));
            }))
            .test_support()
    };
    let body: AnyElement = match &data.result {
        _ if data.loading && data.result.is_none() => div()
            .id("context-loading")
            .text_color(color(theme::MUTED))
            .child("Reading the context\u{2026}")
            .test_support()
            .into_any_element(),
        None => div()
            .text_color(color(theme::MUTED))
            .child("Nothing read yet.")
            .into_any_element(),
        Some(ContextResult::NotReported) => div()
            .id("context-not-reported")
            .text_color(color(theme::MUTED))
            .child(format!("Not reported by {}", data.agent))
            .test_support()
            .into_any_element(),
        Some(ContextResult::Text(text)) => div()
            .id("context-plain")
            .font_family("monospace")
            .text_size(size(theme::TEXT_SM))
            .text_color(color(theme::FOREGROUND))
            .child(text.clone())
            .test_support()
            .into_any_element(),
        Some(ContextResult::Report(report)) => match data.tab {
            ContextTab::Overview => overview(report, &data, cx),
            ContextTab::ToolsUsed => tools_used(&data, cx),
        },
    };
    div()
        .id("context-panel")
        .absolute()
        .top(size(theme::SPACE_24))
        .left_0()
        .right_0()
        .mx_auto()
        .w(size(theme::CONTEXT_PANEL_WIDTH))
        .max_w_full()
        .max_h_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_12))
        .p(size(theme::SPACE_16))
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .shadow_lg()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(size(theme::SPACE_8))
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child("Context"),
                        )
                        .child(
                            div()
                                .text_size(size(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(format!("{} \u{b7} {}", data.title, data.agent)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .children(data.at.map(|at| {
                            div()
                                .text_size(size(theme::TEXT_XS))
                                .text_color(color(theme::SUBTLE))
                                .child(format!("as of {}", clock(at)))
                        }))
                        .child(refresh)
                        .child(close),
                ),
        )
        .child(div().flex().gap(size(theme::SPACE_4)).children(tabs))
        .when(data.busy, |d| {
            d.child(
                div()
                    .id("context-busy")
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::WARNING))
                    .child("A turn is running: this is the last report. Refresh after this turn.")
                    .test_support(),
            )
        })
        .child(body)
        .test_support()
        .into_any_element()
}

fn overview(report: &ContextReport, data: &PanelData, cx: &mut Context<Shell>) -> AnyElement {
    let percent = (report.used * 100).checked_div(report.size).unwrap_or(0);
    let mut grid = div()
        .flex()
        .flex_wrap()
        .w(size(theme::CONTEXT_GRID))
        .gap(size(2.));
    for (n, square) in coris_agent::squares(report).into_iter().enumerate() {
        let cell = div()
            .id(ElementId::Name(format!("context-square-{n}").into()))
            .size(size((theme::CONTEXT_GRID - 18.) / 10.))
            .rounded(size(2.));
        grid = grid.child(match square {
            Square::Used(category) => cell.bg(color(category_color(&category))),
            Square::Free => cell.border_1().border_color(color(theme::BORDER_STRONG)),
            Square::Buffer => cell
                .border_1()
                .border_color(color(theme::SUBTLE))
                .bg(color(theme::ELEVATED)),
        });
    }
    let categories = report
        .categories
        .iter()
        .filter(|(c, _)| {
            !matches!(c, Category::Other(n) if n.to_ascii_lowercase().contains("deferred"))
        })
        .fold(div().flex().flex_col().gap(size(theme::SPACE_4)), |list, (category, tokens)| {
            let share = if report.size == 0 { 0. } else { *tokens as f64 * 100. / report.size as f64 };
            list.child(row(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_6))
                    .child(
                        div()
                            .size(size(theme::DOT_SIZE))
                            .rounded(size(2.))
                            .bg(color(category_color(category))),
                    )
                    .child(category_name(category)),
                format!("{} \u{b7} {share:.1}%", compact_tokens(*tokens)),
            ))
        });
    let total = format!(
        "{} of {} tokens \u{b7} {percent}%",
        compact_tokens(report.used),
        compact_tokens(report.size)
    );
    let left = div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_10))
        .child(
            div()
                .id("context-total")
                .aria_label(total.clone())
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(total)
                .test_support(),
        )
        .children(report.autocompact_at.map(|at| {
            div()
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(format!(
                    "Compacts automatically at about {}",
                    compact_tokens(at)
                ))
        }))
        .child(grid)
        .child(categories);
    let used = |server: &str| {
        let prefix = format!("mcp__{server}__");
        data.usage
            .tools
            .iter()
            .filter(|t| t.name.starts_with(&prefix))
            .map(|t| t.calls)
            .sum::<u32>()
    };
    let servers = report.mcp_servers.iter().fold(
        div().flex().flex_col().gap(size(theme::SPACE_6)),
        |list, s| {
            let calls = used(&s.name);
            let usage = if calls == 0 {
                format!("{} tools \u{b7} not used yet", s.tools.len())
            } else {
                format!("used {calls}\u{d7}")
            };
            list.child(
                div()
                    .id(ElementId::Name(format!("context-server-{}", s.name).into()))
                    .flex()
                    .flex_col()
                    .child(row(s.name.clone(), compact_tokens(s.tokens)))
                    .child(
                        div()
                            .text_size(size(theme::TEXT_XS))
                            .text_color(color(theme::SUBTLE))
                            .child(format!(
                                "{usage} \u{b7} {}",
                                s.tools
                                    .iter()
                                    .take(3)
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )),
                    )
                    .test_support(),
            )
        },
    );
    let memory = report.memory_files.iter().fold(
        div().flex().flex_col().gap(size(theme::SPACE_4)),
        |list, (path, tokens)| list.child(row(path.clone(), compact_tokens(*tokens))),
    );
    let right = div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_12))
        .when(!report.mcp_servers.is_empty(), |d| {
            d.child(heading("MCP tools")).child(servers)
        })
        .when(!report.memory_files.is_empty(), |d| {
            d.child(heading("Memory files")).child(memory)
        })
        .children(report.skills.map(|(count, tokens)| {
            div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_4))
                .child(heading("Skills"))
                .child(row(format!("{count} skills"), compact_tokens(tokens)))
                .child(
                    div()
                        .text_size(size(theme::TEXT_XS))
                        .text_color(color(theme::SUBTLE))
                        .child("descriptions only, until one runs"),
                )
        }));
    let tip = data.tip.as_ref().map(|tip| tip_box(tip, data, cx));
    div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_12))
        .child(
            div()
                .flex()
                .gap(size(theme::SPACE_24))
                .child(left)
                .child(right),
        )
        .children(tip)
        .into_any_element()
}

fn tip_box(tip: &Tip, data: &PanelData, cx: &mut Context<Shell>) -> AnyElement {
    let session = data.id.clone();
    let (text, action) = match tip {
        Tip::TurnOff { server, tokens } => (
            format!(
                "{server} has not been used and holds about {} tokens.",
                compact_tokens(*tokens)
            ),
            {
                let server = server.clone();
                Some(
                    button("context-turn-off", "Turn off for this session")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let (session, server) = (session.clone(), server.clone());
                            this.agents
                                .update(cx, |a, cx| a.disable_mcp(&session, &server, cx));
                        }))
                        .test_support()
                        .into_any_element(),
                )
            },
        ),
        Tip::Compact { frees } => (
            "The window is filling up.".to_owned(),
            data.can_compact.then(|| {
                let session = session.clone();
                button(
                    "context-compact",
                    format!(
                        "Compact now \u{b7} frees \u{2248} {}",
                        compact_tokens(*frees)
                    ),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.run_session_item(&session, crate::session_menu::Item::Compact, window, cx)
                }))
                .test_support()
                .into_any_element()
            }),
        ),
    };
    div()
        .id("context-tip")
        .flex()
        .items_center()
        .justify_between()
        .gap(size(theme::SPACE_8))
        .p(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_BUTTON))
        .bg(color(theme::SUNKEN))
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND))
        .child(text)
        .children(action)
        .test_support()
        .into_any_element()
}

fn tools_used(data: &PanelData, cx: &mut Context<Shell>) -> AnyElement {
    let session = data.id.clone();
    let calls = data.usage.tools.iter().fold(
        div().flex().flex_col().gap(size(theme::SPACE_4)),
        |list, tool| {
            let (session, name) = (session.clone(), tool.name.clone());
            list.child(
                row(
                    tool.name.clone(),
                    format!(
                        "{}\u{d7} \u{b7} \u{2248} {}",
                        tool.calls,
                        compact_tokens(tool.tokens)
                    ),
                )
                .id(ElementId::Name(
                    format!("context-tool-{}", tool.name).into(),
                ))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.agents.update(cx, |a, cx| {
                        a.set_context_filter(&session, Some(name.clone()), cx)
                    });
                }))
                .test_support(),
            )
        },
    );
    let largest = data.usage.largest.iter().fold(
        div().flex().flex_col().gap(size(theme::SPACE_4)),
        |list, (ix, title, tokens)| {
            let (session, ix) = (session.clone(), *ix);
            list.child(
                row(
                    title.clone(),
                    format!("\u{2248} {}", compact_tokens(*tokens)),
                )
                .id(ElementId::Name(format!("context-largest-{ix}").into()))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.agents.update(cx, |a, cx| {
                        a.set_context_filter(&session, None, cx);
                        if let Some(s) = a.session_mut(&session) {
                            s.list.scroll_to_reveal_item(ix);
                            s.context_open = false;
                        }
                        cx.notify();
                    });
                }))
                .test_support(),
            )
        },
    );
    let before = data.usage.before_compaction.iter().fold(
        div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_4))
            .opacity(theme::OPACITY_COMPACTED),
        |list, tool| {
            list.child(row(
                tool.name.clone(),
                format!(
                    "{}\u{d7} \u{b7} \u{2248} {}",
                    tool.calls,
                    compact_tokens(tool.tokens)
                ),
            ))
        },
    );
    div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_12))
        .child(heading("Tool calls in context"))
        .child(calls)
        .child(heading("Largest results"))
        .child(largest)
        .when(!data.usage.before_compaction.is_empty(), |d| {
            d.child(heading("Before compaction")).child(before)
        })
        .into_any_element()
}
