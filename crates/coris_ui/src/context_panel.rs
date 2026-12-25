//! The Context popover (`048` US2, `ContextUsage.dc.html` @ `adafc19`):
//! opened from the composer's ring, it shows what fills the window as the
//! agent's hidden `/context` said, and the total of its usage report. It
//! never adds to the transcript.

use coris_agent::{Category, ContextReport, SessionId};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, div,
};

use crate::Shell;
use crate::agent_sessions::{ContextGroup, ContextResult};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// The colour of a category's swatch and bar segment.
pub fn category_color(category: &Category) -> u32 {
    match category {
        Category::Messages => theme::CONTEXT_MESSAGES,
        Category::SystemTools => theme::CONTEXT_TOOLS,
        Category::McpTools => theme::CONTEXT_MCP,
        Category::AutocompactBuffer | Category::Free => theme::CONTEXT_BUFFER,
        _ => theme::CONTEXT_OTHER,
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
        Category::McpInstructions => "MCP server instructions".into(),
        Category::McpToolsDeferred => "MCP tools (deferred)".into(),
        Category::SystemToolsDeferred => "System tools (deferred)".into(),
        Category::Other(name) => name.clone(),
    }
}

/// Tokens as the design writes them: "950", "3.6K", "48.2K", "200K", "1.2M".
pub fn context_tokens(n: u64) -> String {
    let tenths = |n: u64, unit: u64| {
        let t = (n * 10 + unit / 2) / unit;
        if t.is_multiple_of(10) {
            format!("{}", t / 10)
        } else {
            format!("{}.{}", t / 10, t % 10)
        }
    };
    match n {
        0..1_000 => n.to_string(),
        1_000..100_000 => format!("{}K", tenths(n, 1_000)),
        100_000..1_000_000 => format!("{}K", (n + 500) / 1_000),
        _ => format!("{}M", tenths(n, 1_000_000)),
    }
}

/// The share of `size` that `used` is, in whole percent.
pub fn percent(used: u64, size: u64) -> u8 {
    (used.saturating_mul(100) / size.max(1)).min(100) as u8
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

/// What the popover needs of a session, copied out so the render holds no
/// borrow.
pub struct PopoverData {
    pub id: SessionId,
    pub agent: String,
    /// Used and size: the usage report's, else the last `/context`'s.
    pub total: Option<(u64, u64)>,
    pub loading: bool,
    pub busy: bool,
    pub result: Option<ContextResult>,
    pub at: Option<u64>,
    pub open: Vec<ContextGroup>,
    /// The conversation has a finished compaction.
    pub compacted: bool,
    /// The cache clock's words, when the session has a clock (`027` US10.6).
    pub cache: Option<String>,
}

pub fn render(data: PopoverData, cx: &mut Context<Shell>) -> AnyElement {
    let report = match &data.result {
        Some(ContextResult::Report(r)) => Some(r),
        _ => None,
    };
    let session = data.id.clone();
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(theme::text(theme::CONTEXT_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child("Context"),
        )
        .child(
            div()
                .id("context-close")
                .size(size(theme::NAV_BUTTON_SIZE - 2.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .cursor_pointer()
                .hover(|b| b.bg(color(theme::ELEVATED)))
                .aria_label("Close")
                .child(codicon(Codicon::Close, theme::SPACE_14, theme::MUTED))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.close_composer_menu(&session, cx);
                }))
                .test_support(),
        );
    let total = data.total.map(|(used, window)| {
        let share = format!("{}% used", percent(used, window));
        let of = format!("{} / {}", context_tokens(used), context_tokens(window));
        div()
            .flex()
            .items_baseline()
            .justify_between()
            .child(
                div()
                    .id("context-total")
                    .text_size(theme::text(theme::CONTEXT_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .aria_label(share.clone())
                    .child(share)
                    .test_support(),
            )
            .child(
                div()
                    .id("context-of")
                    .text_color(color(theme::MUTED))
                    .aria_label(of.clone())
                    .child(of)
                    .test_support(),
            )
    });
    let bar = data.total.map(|(used, window)| bar(report, used, window));
    let cache = data.cache.clone().map(|words| {
        div()
            .id("context-cache")
            .flex()
            .justify_between()
            .text_color(color(theme::MUTED))
            .aria_label(format!("Cache {words}"))
            .child("Cache")
            .child(words)
            .test_support()
    });
    let state = match &data.result {
        _ if data.loading => Some(note("context-loading", "Reading the context\u{2026}")),
        _ if data.busy && report.is_none() => {
            Some(note("context-busy", "Updates when the turn ends"))
        }
        Some(ContextResult::NotReported) => Some(note(
            "context-not-reported",
            format!("Not reported by {}", data.agent),
        )),
        Some(ContextResult::Text(text)) => Some(
            div()
                .id("context-plain")
                .max_h(size(theme::CONTEXT_LIST_MAX))
                .overflow_y_scroll()
                .font_family("monospace")
                .text_size(theme::code(theme::TEXT_SM))
                .text_color(color(theme::FOREGROUND))
                .child(text.clone())
                .test_support()
                .into_any_element(),
        ),
        _ => None,
    };
    let footer = div()
        .id("context-footer")
        .pt(size(theme::SPACE_8))
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .text_size(theme::text(theme::TEXT_TAB))
        .text_color(color(theme::MUTED))
        .child(div().flex_1().child(
            match (data.compacted, data.at, data.busy && report.is_some()) {
                (_, _, true) => "Updates when the turn ends".to_owned(),
                (compacted, at, _) => {
                    let first = if compacted {
                        "Compacted earlier"
                    } else {
                        "Not compacted yet"
                    };
                    match at {
                        Some(at) => format!("{first} \u{b7} as of {}", clock(at)),
                        None => first.to_owned(),
                    }
                }
            },
        ))
        .child({
            let session = data.id.clone();
            div()
                .id("context-refresh")
                .cursor_pointer()
                .aria_label("Refresh")
                .child(codicon(
                    Codicon::Refresh,
                    theme::SPACE_14 - 1.,
                    theme::MUTED,
                ))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.agents
                        .update(cx, |a, cx| a.refresh_context(&session, cx));
                }))
                .test_support()
        })
        .test_support();
    div()
        .id("context-popover")
        .absolute()
        .bottom(size(theme::CONTROL_HEIGHT + theme::COMPOSER_MENU_GAP))
        .right_0()
        .w(size(theme::CONTEXT_POPOVER_WIDTH))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_10))
        .pt(size(theme::SPACE_14))
        .px(size(theme::SPACE_14))
        .pb(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_POPOVER))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .shadow_lg()
        .occlude()
        .text_size(theme::text(theme::TEXT_BASE))
        .text_color(color(theme::FOREGROUND))
        .child(header)
        .children(total)
        .children(bar)
        .children(cache)
        .children(report.and_then(autocompact))
        .children(state)
        .children(report.map(|r| breakdown(r, &data, cx)))
        .child(footer)
        .test_support()
        .into_any_element()
}

fn note(id: &'static str, text: impl Into<gpui_kit::SharedString>) -> AnyElement {
    div()
        .id(id)
        .text_color(color(theme::MUTED))
        .child(text.into())
        .test_support()
        .into_any_element()
}

/// One segment per category in the window, in its colour; free space is the
/// track.
fn bar(report: Option<&ContextReport>, used: u64, window: u64) -> AnyElement {
    let share = |tokens: u64| gpui_kit::relative(tokens as f32 / window.max(1) as f32);
    let track = div()
        .id("context-bar")
        .h(size(theme::CONTEXT_BAR_HEIGHT))
        .flex()
        .gap(gpui_kit::px(1.))
        .rounded(size(theme::CONTEXT_BAR_HEIGHT / 2.))
        .overflow_hidden()
        .bg(color(theme::BORDER_STRONG));
    let track = match report {
        Some(r) => r
            .categories
            .iter()
            .filter(|(c, t)| *t > 0 && !c.deferred() && *c != Category::Free)
            .fold(track, |bar, (c, t)| {
                bar.child(div().h_full().w(share(*t)).bg(color(category_color(c))))
            }),
        None => track.child(
            div()
                .h_full()
                .w(share(used))
                .bg(color(theme::CONTEXT_MESSAGES)),
        ),
    };
    track.test_support().into_any_element()
}

/// "Auto-compact at · Auto · about N", read from the buffer row (`048`
/// Clarifications: shown, not changed).
fn autocompact(report: &ContextReport) -> Option<AnyElement> {
    let at = report.autocompact_at?;
    Some(
        div()
            .id("context-autocompact")
            .flex()
            .items_center()
            .justify_between()
            .child("Auto-compact at")
            .child(
                div()
                    .text_color(color(theme::MUTED))
                    .child(format!("Auto \u{b7} about {}", context_tokens(at))),
            )
            .test_support()
            .into_any_element(),
    )
}

fn row(swatch: Option<Div>, name: String, tokens: String, share: String) -> Div {
    div()
        .h(size(theme::CONTEXT_ROW_HEIGHT))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .children(swatch)
        .child(div().flex_1().min_w_0().truncate().child(name))
        .child(
            div()
                .w(size(theme::CONTEXT_TOKENS_WIDTH))
                .flex()
                .justify_end()
                .text_color(color(theme::MUTED))
                .child(tokens),
        )
        .child(
            div()
                .w(size(theme::CONTEXT_SHARE_WIDTH))
                .flex()
                .justify_end()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(share),
        )
}

fn swatch(category: &Category) -> Div {
    let s = div()
        .size(size(theme::CONTEXT_SWATCH))
        .flex_shrink_0()
        .rounded(size(theme::SPACE_2 + 1.));
    match category {
        Category::Free => s.border_1().border_color(color(theme::CONTEXT_BUFFER)),
        other => s.bg(color(category_color(other))),
    }
}

/// The categories in use, largest first, then the buffer and free space;
/// the deferred rows; and the groups that open.
fn breakdown(report: &ContextReport, data: &PopoverData, cx: &mut Context<Shell>) -> AnyElement {
    let unused = [Category::AutocompactBuffer, Category::Free];
    let mut rows: Vec<&(Category, u64)> = report
        .categories
        .iter()
        .filter(|(c, _)| !c.deferred() && !unused.contains(c))
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1));
    for last in &unused {
        rows.extend(report.categories.iter().filter(|(c, _)| c == last));
    }
    let share = |t: u64| {
        let tenths = t * 1000 / report.size.max(1);
        format!("{}.{}%", tenths / 10, tenths % 10)
    };
    let mut list = div().flex().flex_col();
    for (n, (category, tokens)) in rows.into_iter().enumerate() {
        list = list.child(
            row(
                Some(swatch(category)),
                category_name(category),
                context_tokens(*tokens),
                share(*tokens),
            )
            .id(ElementId::Name(format!("context-row-{n}").into()))
            .test_support(),
        );
    }
    let deferred: Vec<&(Category, u64)> = report
        .categories
        .iter()
        .filter(|(c, _)| c.deferred())
        .collect();
    if !deferred.is_empty() {
        list = list.child(
            div()
                .my(size(theme::SPACE_4))
                .h(gpui_kit::px(1.))
                .bg(color(theme::BORDER_STRONG)),
        );
        for (n, (category, tokens)) in deferred.into_iter().enumerate() {
            list = list.child(
                row(
                    Some(div().size(size(theme::CONTEXT_SWATCH)).flex_shrink_0()),
                    category_name(category),
                    context_tokens(*tokens),
                    "\u{2014}".into(),
                )
                .id(ElementId::Name(format!("context-deferred-{n}").into()))
                .text_color(color(theme::MUTED))
                .test_support(),
            );
        }
    }
    let mcp: Vec<(String, u64)> = report
        .mcp_tools
        .iter()
        .map(|t| (format!("{} \u{b7} {}", t.server, t.tool), t.tokens))
        .collect();
    for (group, name, items) in [
        (ContextGroup::Mcp, "MCP tools", mcp),
        (ContextGroup::Skills, "Skills", report.skills.clone()),
        (
            ContextGroup::Memory,
            "Memory files",
            report.memory_files.clone(),
        ),
    ] {
        if !items.is_empty() {
            list = list.child(group_rows(group, name, items, data, cx));
        }
    }
    list.into_any_element()
}

fn group_rows(
    group: ContextGroup,
    name: &'static str,
    items: Vec<(String, u64)>,
    data: &PopoverData,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let open = data.open.contains(&group);
    let session = data.id.clone();
    let key = group.key();
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .id(ElementId::Name(format!("context-group-{key}").into()))
                .h(size(theme::CONTEXT_ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .cursor_pointer()
                .aria_label(name)
                .child(
                    div()
                        .w(size(theme::CONTEXT_SWATCH))
                        .flex()
                        .justify_center()
                        .child(codicon(
                            if open {
                                Codicon::ChevronDown
                            } else {
                                Codicon::ChevronRight
                            },
                            theme::SPACE_12 + 1.,
                            theme::MUTED,
                        )),
                )
                .child(div().flex_1().child(name))
                .child(
                    div()
                        .text_color(color(theme::MUTED))
                        .child(items.len().to_string()),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.agents
                        .update(cx, |a, cx| a.toggle_context_group(&session, group, cx));
                }))
                .test_support(),
        )
        .when(open, |d| {
            d.child(
                div()
                    .id(ElementId::Name(format!("context-items-{key}").into()))
                    .max_h(size(theme::CONTEXT_LIST_MAX))
                    .overflow_y_scroll()
                    .pl(size(theme::CONTEXT_SWATCH + theme::SPACE_12))
                    .flex()
                    .flex_col()
                    .children(items.into_iter().map(|(item, tokens)| {
                        div()
                            .h(theme::room(theme::CONTEXT_ITEM_HEIGHT, theme::TEXT_TAB))
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_8))
                            .text_size(theme::text(theme::TEXT_TAB))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(color(theme::FOREGROUND))
                                    .child(item),
                            )
                            .child(
                                div()
                                    .text_color(color(theme::MUTED))
                                    .child(context_tokens(tokens)),
                            )
                    }))
                    .test_support(),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{context_tokens, percent};

    #[test]
    fn tokens_read_as_in_the_design() {
        assert_eq!(context_tokens(950), "950");
        assert_eq!(context_tokens(3_600), "3.6K");
        assert_eq!(context_tokens(48_200), "48.2K");
        assert_eq!(context_tokens(29_000), "29K");
        assert_eq!(context_tokens(200_000), "200K");
        assert_eq!(context_tokens(337_700), "338K");
        assert_eq!(context_tokens(1_250_000), "1.3M");
    }

    #[test]
    fn the_share_is_whole_percent_and_never_above_100() {
        assert_eq!(percent(48_200, 200_000), 24);
        assert_eq!(percent(1, 0), 100);
        assert_eq!(percent(0, 0), 0);
    }
}
