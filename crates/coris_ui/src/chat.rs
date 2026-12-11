//! Center column: the tab bar, then the chat, the terminal or the open file.

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FontWeight, HighlightStyle,
    InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, StyledText, TestSupportExt as _, div,
};

use crate::sample;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot, heading};
use crate::{CenterTab, RightTab, Shell, composer};

pub fn render(
    tab: CenterTab,
    input: &Entity<InputState>,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let content: AnyElement = match tab {
        CenterTab::Chat => chat(input, cx).into_any_element(),
        CenterTab::Terminal => terminal(cx).into_any_element(),
        CenterTab::File => file(cx).into_any_element(),
    };
    div()
        .id("center")
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(tab_bar(tab, cx))
        .child(content)
        .test_support()
}

fn tab_bar(active: CenterTab, cx: &mut Context<Shell>) -> impl IntoElement {
    let (status, status_color) = sample::OPEN_FILE_STATUS;
    div()
        .h(size(theme::TAB_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .bg(color(theme::PANEL))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .text_size(size(theme::TEXT_TAB))
        .child(
            center_tab(CenterTab::Chat, active, cx)
                .child(dot(theme::AGENT, theme::DOT_SIZE))
                .child("Chat")
                .test_support(),
        )
        .child(
            center_tab(CenterTab::Terminal, active, cx)
                .child("Terminal")
                .test_support(),
        )
        .child(
            center_tab(CenterTab::File, active, cx)
                .child(sample::OPEN_FILE)
                .child(div().text_color(color(status_color)).child(status))
                .test_support(),
        )
        .child(
            div()
                .flex()
                .items_center()
                .px(size(theme::SPACE_14))
                .border_r_1()
                .border_color(color(theme::BORDER))
                .text_color(color(theme::MUTED))
                .child("Git Graph"),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_12))
                .px(size(theme::SPACE_14))
                .text_color(color(theme::MUTED))
                .child("Split right")
                .child("+"),
        )
}

/// A tab of the center column: bright with a top bar when active.
fn center_tab(
    tab: CenterTab,
    active: CenterTab,
    cx: &mut Context<Shell>,
) -> gpui_kit::Stateful<Div> {
    let is_active = tab == active;
    div()
        .id(ElementId::Name(format!("center-tab-{tab:?}").into()))
        .relative()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_14))
        .border_r_1()
        .border_color(color(theme::BORDER))
        .cursor_pointer()
        .text_color(color(if is_active {
            theme::FOREGROUND_BRIGHT
        } else {
            theme::MUTED
        }))
        .when(is_active, |this| {
            this.bg(color(theme::BACKGROUND)).child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(size(theme::INDICATOR_THICKNESS))
                    .bg(color(theme::PRIMARY)),
            )
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_center(tab, cx)))
}

fn chat(input: &Entity<InputState>, cx: &mut Context<Shell>) -> impl IntoElement {
    let session = sample::selected_session();
    let mono = Fonts::mono(cx);

    let mut chips = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(chip().child(session.agent))
        .child(chip().child(session.folder));
    if let Some(branch) = session.branch {
        chips = chips.child(chip().font_family(mono.clone()).child(branch));
    }
    if session.own_worktree {
        chips = chips.child(chip().child("own worktree"));
    }

    let mut tools = div()
        .flex()
        .flex_col()
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_CARD))
        .overflow_hidden()
        .text_size(size(theme::TEXT_BASE));
    let last = sample::TOOL_CALLS.len() - 1;
    for (index, (verb, path, added)) in sample::TOOL_CALLS.iter().enumerate() {
        let mut row = div()
            .id(ElementId::Name(format!("tool-call-{index}").into()))
            .h(size(theme::CARD_ROW_HEIGHT))
            .pl(size(theme::SPACE_12))
            .pr(size(theme::SPACE_10))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .whitespace_nowrap()
            .when(index > 0, |this| {
                this.border_t_1().border_color(color(theme::BORDER))
            })
            .child(div().text_color(color(theme::SUCCESS)).child("✓"))
            .child(*verb)
            .child(
                div()
                    .font_family(mono.clone())
                    .text_color(color(theme::MUTED))
                    .child(*path),
            )
            .child(div().flex_1())
            .child(div().text_color(color(theme::SUCCESS)).child(*added));
        if index == last {
            // The last edit opens the file, as in the design.
            row = row
                .cursor_pointer()
                .child(div().text_color(color(theme::MUTED)).child("Open"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.select_center(CenterTab::File, cx)
                }));
        }
        tools = tools.child(row);
    }

    let mut buttons = div().flex().flex_wrap().gap(size(theme::SPACE_8));
    for (index, label) in sample::PERMISSION_CHOICES.iter().enumerate() {
        let button = div()
            .h(size(theme::CONTROL_HEIGHT))
            .px(size(theme::SPACE_12))
            .flex()
            .items_center()
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .text_size(size(theme::TEXT_SM))
            .font_weight(FontWeight::MEDIUM)
            .child(*label);
        buttons = buttons.child(if index == 0 {
            button
                .bg(color(theme::AGENT))
                .border_color(color(theme::AGENT))
                .text_color(color(theme::PANEL))
        } else {
            button
                .bg(color(theme::ELEVATED))
                .border_color(color(theme::BORDER_STRONG))
                .text_color(color(theme::FOREGROUND_BRIGHT))
        });
    }

    let (files, added, removed) = sample::CHANGE_SUMMARY;

    let messages = div()
        .w_full()
        .max_w(size(theme::CHAT_MAX_WIDTH))
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_14))
        .py(size(theme::SPACE_18))
        .px(size(theme::SPACE_24))
        .text_size(size(theme::TEXT_MESSAGE))
        .line_height(size(theme::LINE_HEIGHT_MESSAGE))
        .child(
            div().flex().justify_end().child(
                div()
                    .max_w(size(theme::MESSAGE_MAX_WIDTH))
                    .py(size(theme::SPACE_10))
                    .px(size(theme::SPACE_14))
                    .rounded(size(theme::RADIUS_INPUT))
                    .bg(color(theme::SELECTED))
                    .child(sample::USER_PROMPT),
            ),
        )
        .child(div().child(sample::AGENT_REPLY))
        .child(tools)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .p(size(theme::SPACE_14))
                .border_1()
                .border_color(color(theme::APPROVAL_BORDER))
                .rounded(size(theme::RADIUS_CARD))
                .bg(color(theme::APPROVAL_BACKGROUND))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(format!("{} wants to run a command", session.agent)),
                )
                .child(
                    div()
                        .py(size(theme::SPACE_8))
                        .px(size(theme::SPACE_10))
                        .rounded(size(theme::RADIUS_BUTTON))
                        .bg(color(theme::SUNKEN))
                        .font_family(mono.clone())
                        .text_size(size(theme::TEXT_BASE))
                        .child(sample::PENDING_COMMAND),
                )
                .child(buttons),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_10))
                .py(size(theme::SPACE_10))
                .px(size(theme::SPACE_14))
                .rounded(size(theme::RADIUS_CARD))
                .bg(color(theme::ELEVATED))
                .text_size(size(theme::TEXT_BASE))
                .child(format!("{files} files changed"))
                .child(
                    div()
                        .text_color(color(theme::SUCCESS))
                        .child(format!("+{added}")),
                )
                .child(
                    div()
                        .text_color(color(theme::DANGER))
                        .child(format!("-{removed}")),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("show-changes")
                        .cursor_pointer()
                        .text_color(color(theme::PRIMARY))
                        .child("Show changes")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.select_right(RightTab::Changes, cx)
                        }))
                        .test_support(),
                )
                .child(div().text_color(color(theme::PRIMARY)).child("Review diff")),
        );

    div()
        .id("chat-view")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .items_center()
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .max_w(size(theme::CHAT_MAX_WIDTH))
                .pt(size(theme::SPACE_16))
                .px(size(theme::SPACE_24))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(
                    div()
                        .text_size(size(theme::TEXT_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(session.title),
                )
                .child(div().flex_1())
                .child(chips),
        )
        .child(messages)
        .child(composer::render(input, session.agent))
        .test_support()
}

fn terminal(cx: &App) -> impl IntoElement {
    let mono = Fonts::mono(cx);
    let mut tabs = div()
        .h(size(theme::TERMINAL_TAB_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_16))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::MUTED));
    for (index, name) in sample::TERMINAL_TABS.iter().enumerate() {
        tabs = tabs.child(if index == 0 {
            chip()
                .border_color(color(theme::PRIMARY))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(*name)
        } else {
            chip().child(*name)
        });
    }
    tabs = tabs
        .child("+")
        .child(div().flex_1())
        .child("Same session as Chat, shown as the raw CLI");

    let mut body = div()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .py(size(theme::SPACE_14))
        .px(size(theme::SPACE_18))
        .font_family(mono)
        .text_size(size(theme::TEXT_BASE))
        .line_height(size(theme::LINE_HEIGHT_CODE));
    for line in sample::TERMINAL_LINES {
        body = body.child(terminal_line(line));
    }
    body = body.child(
        div()
            .w(size(theme::TERMINAL_CURSOR_WIDTH))
            .h(size(theme::TERMINAL_CURSOR_HEIGHT))
            .bg(color(theme::FOREGROUND_BRIGHT)),
    );

    div()
        .id("terminal-view")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(tabs)
        .child(body)
        .test_support()
}

/// Colors a terminal line the way the agent's CLI does.
fn terminal_line(line: &'static str) -> impl IntoElement {
    let row = div()
        .h(size(theme::LINE_HEIGHT_CODE))
        .flex()
        .whitespace_nowrap();
    if let Some((prompt, command)) = line.split_once(" $ ") {
        let (folder, branch) = prompt.split_once(' ').unwrap_or((prompt, ""));
        row.child(div().text_color(color(theme::SUCCESS)).child(folder))
            .child(
                div()
                    .pl(size(theme::SPACE_8))
                    .text_color(color(theme::MUTED))
                    .child(branch),
            )
            .child(div().pl(size(theme::SPACE_8)).child(format!("$ {command}")))
    } else if let Some(rest) = line.strip_prefix("● ") {
        let (call, added) = rest.split_once("  ").unwrap_or((rest, ""));
        row.child(div().text_color(color(theme::SUCCESS)).child("●"))
            .child(div().pl(size(theme::SPACE_8)).child(call))
            .child(
                div()
                    .pl(size(theme::SPACE_16))
                    .text_color(color(theme::SUCCESS))
                    .child(added),
            )
    } else if line.starts_with("Bash command") {
        row.text_color(color(theme::AGENT)).child(line)
    } else if line.contains(" · ") {
        row.text_color(color(theme::MUTED)).child(line)
    } else {
        row.child(line)
    }
}

fn file(cx: &mut Context<Shell>) -> impl IntoElement {
    let mono = Fonts::mono(cx);
    let mut crumbs = div()
        .h(size(theme::PATH_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .px(size(theme::SPACE_16))
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::MUTED));
    for (index, part) in sample::OPEN_FILE_PATH.iter().enumerate() {
        if index > 0 {
            crumbs = crumbs.child("›");
        }
        crumbs = crumbs.child(if *part == sample::OPEN_FILE {
            div()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(*part)
        } else {
            div().child(*part)
        });
    }
    crumbs = crumbs
        .child(div().flex_1())
        .child("Green bar: lines the agent added");

    let mut code = div()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .py(size(theme::SPACE_6))
        .font_family(mono)
        .text_size(size(theme::TEXT_BASE));
    let (error_line, error_message) = sample::ERROR_LINE;
    for (index, line) in sample::CODE_LINES.iter().enumerate() {
        let number = index + 1;
        let is_comment = line.trim_start().starts_with("//");
        code = code.child(
            div()
                .relative()
                .h(size(theme::LINE_HEIGHT_CODE))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .when(number == error_line, |this| {
                    this.bg(color(theme::REMOVED_BACKGROUND))
                })
                .when(number >= sample::AGENT_LINES_FROM, |this| {
                    this.child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .bottom_0()
                            .w(size(theme::AGENT_LINE_BAR_WIDTH))
                            .bg(color(theme::SUCCESS)),
                    )
                })
                .child(
                    div()
                        .w(size(theme::GUTTER_WIDTH))
                        .mr(size(theme::SPACE_18))
                        .flex()
                        .justify_end()
                        .text_color(color(theme::LINE_NUMBER))
                        .child(number.to_string()),
                )
                .child(if is_comment {
                    div()
                        .italic()
                        .text_color(color(theme::COMMENT))
                        .child(*line)
                } else {
                    div().child(highlight(line))
                })
                .when(number == error_line, |this| {
                    this.child(
                        div()
                            .ml(size(theme::SPACE_24))
                            .text_size(size(theme::TEXT_SM))
                            .text_color(color(theme::DANGER))
                            .child(error_message),
                    )
                }),
        );
    }

    let mut problems = div()
        .flex_shrink_0()
        .border_t_1()
        .border_color(color(theme::BORDER))
        .bg(color(theme::PANEL))
        .py(size(theme::SPACE_8))
        .px(size(theme::SPACE_16))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_2))
        .child(
            div()
                .h(size(theme::PROBLEMS_HEADING_HEIGHT))
                .flex()
                .items_center()
                .child(heading(format!("PROBLEMS · {}", sample::PROBLEMS.len()))),
        );
    for (index, problem) in sample::PROBLEMS.iter().enumerate() {
        let (mark, token) = if problem.error {
            ("●", theme::DANGER)
        } else {
            ("▲", theme::WARNING)
        };
        problems = problems.child(
            div()
                .h(size(theme::ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .whitespace_nowrap()
                .child(div().text_color(color(token)).child(mark))
                .child(problem.message)
                .child(
                    div()
                        .text_color(color(theme::MUTED))
                        .child(problem.location),
                )
                .when(index == 0, |this| {
                    this.child(div().flex_1()).child(
                        chip()
                            .id("send-to-agent")
                            .cursor_pointer()
                            .child("Send to agent")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.select_center(CenterTab::Chat, cx)
                            })),
                    )
                }),
        );
    }

    div()
        .id("file-view")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(crumbs)
        .child(code)
        .child(problems)
        .test_support()
}

const KEYWORDS: &[&str] = &["use", "pub", "async", "fn", "let", "await"];
const TYPES: &[&str] = &["u64", "Order", "RefundRequest"];

/// A small Rust highlighter for the sample file: keywords, types and the
/// names of called or defined functions, in the design's colors.
fn highlight(line: &'static str) -> StyledText {
    let mut highlights = Vec::new();
    let bytes = line.as_bytes();
    let mut start = None;
    for index in 0..=bytes.len() {
        let is_word =
            index < bytes.len() && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_');
        match (start, is_word) {
            (None, true) => start = Some(index),
            (Some(from), false) => {
                let word = &line[from..index];
                let token = if KEYWORDS.contains(&word) {
                    Some(theme::PURPLE)
                } else if TYPES.contains(&word) {
                    Some(theme::WARNING)
                } else if bytes.get(index) == Some(&b'(')
                    && word.starts_with(|c: char| c.is_ascii_lowercase())
                {
                    Some(theme::PRIMARY)
                } else {
                    None
                };
                if let Some(token) = token {
                    highlights.push((
                        from..index,
                        HighlightStyle {
                            color: Some(color(token).into()),
                            ..Default::default()
                        },
                    ));
                }
                start = None;
            }
            _ => {}
        }
    }
    StyledText::new(line).with_highlights(highlights)
}
