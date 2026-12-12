//! Center column: the tab bar, then the chat, the terminal or the open file.

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, ElementId, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, div,
};

use crate::diff_view::DiffTabInfo;
use crate::editor::{self, FileView, TabInfo, file_view};
use crate::graph_view::GraphParts;
use crate::sample;
use crate::terminals::{self, TerminalList};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot, icon};
use crate::{CenterTab, RightTab, Shell, composer};
use gpui_kit::assets::IconName;

#[allow(clippy::too_many_arguments)]
pub fn render(
    tab: CenterTab,
    tabs: &[TabInfo],
    diff_tabs: &[DiffTabInfo],
    diff_body: Option<AnyElement>,
    graph: Option<GraphParts>,
    rebase_tab: bool,
    rebase_body: Option<AnyElement>,
    scroll: &ScrollHandle,
    file: Option<&FileView>,
    input: &Entity<InputState>,
    terminals: &TerminalList,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let graph_body = graph.map(|parts| parts.body);
    let content: AnyElement = match (tab, file) {
        (CenterTab::Rebase, _) if rebase_body.is_some() => {
            rebase_body.expect("checked by the guard")
        }
        (CenterTab::Graph, _) if graph_body.is_some() => graph_body.expect("checked by the guard"),
        (CenterTab::Terminal, _) => terminals::render(terminals, cx).into_any_element(),
        (CenterTab::Diff(_), _) if diff_body.is_some() => diff_body.expect("checked by the guard"),
        (CenterTab::File(_), Some(view)) => file_view(view, cx),
        _ => chat(input, cx).into_any_element(),
    };
    div()
        .id("center")
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(tab_bar(tab, tabs, diff_tabs, scroll, rebase_tab, cx))
        .child(content)
        .test_support()
}

fn tab_bar(
    active: CenterTab,
    tabs: &[TabInfo],
    diff_tabs: &[DiffTabInfo],
    scroll: &ScrollHandle,
    rebase: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let mut files = div()
        .id("file-tabs")
        .min_w_0()
        .flex()
        .overflow_x_scroll()
        .track_scroll(scroll);
    for tab in tabs {
        files = files.child(file_tab(tab, active, cx));
    }
    for tab in diff_tabs {
        files = files.child(diff_tab(tab, active, cx));
    }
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
            center_tab(CenterTab::Graph, active, cx)
                .child("Git Graph")
                .test_support(),
        )
        .when(rebase, |bar| {
            bar.child(
                center_tab(CenterTab::Rebase, active, cx)
                    .child(icon(
                        IconName::List,
                        theme::ICON_SIZE_SMALL - 1.,
                        theme::MUTED,
                    ))
                    .child("Interactive Rebase")
                    .child(
                        div()
                            .id("center-tab-Rebase-close")
                            .ml(size(theme::SPACE_4))
                            .text_color(color(theme::MUTED))
                            .cursor_pointer()
                            .child("\u{d7}")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.close_rebase_tab(cx);
                            }))
                            .test_support(),
                    )
                    .test_support(),
            )
        })
        .child(files)
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(size(theme::SPACE_12))
                .px(size(theme::SPACE_14))
                .text_color(color(theme::MUTED))
                .child("Split right")
                .child("+"),
        )
}

/// The tab of an open file: its name, a dot while it has unsaved changes,
/// and a close mark.
fn file_tab(tab: &TabInfo, active: CenterTab, cx: &mut Context<Shell>) -> impl IntoElement {
    let id = tab.id;
    let is_active = active == CenterTab::File(id);
    div()
        .relative()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(size(theme::SPACE_8))
        .pl(size(theme::SPACE_14))
        .pr(size(theme::SPACE_10))
        .border_r_1()
        .border_color(color(theme::BORDER))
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
        .child(
            div()
                .id(ElementId::Name(
                    editor::center_tab_id(CenterTab::File(id)).into(),
                ))
                .h_full()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .cursor_pointer()
                .child(tab.label.clone())
                .when(tab.modified, |this| {
                    this.child(
                        dot(theme::WARNING, theme::DOT_SIZE)
                            .id(ElementId::Name(format!("tab-dot-{}", id.0).into()))
                            .test_support(),
                    )
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select_doc(id, window, cx)
                }))
                .test_support(),
        )
        .child(
            div()
                .id(ElementId::Name(format!("close-tab-{}", id.0).into()))
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.request_close(id, window, cx)
                }))
                .test_support(),
        )
}

/// The tab of an open diff: its label and a close mark.
fn diff_tab(tab: &DiffTabInfo, active: CenterTab, cx: &mut Context<Shell>) -> impl IntoElement {
    let id = tab.id;
    let is_active = active == CenterTab::Diff(id);
    div()
        .relative()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(size(theme::SPACE_8))
        .pl(size(theme::SPACE_14))
        .pr(size(theme::SPACE_10))
        .border_r_1()
        .border_color(color(theme::BORDER))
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
        .child(
            div()
                .id(ElementId::Name(
                    editor::center_tab_id(CenterTab::Diff(id)).into(),
                ))
                .h_full()
                .flex()
                .items_center()
                .cursor_pointer()
                .child(tab.label.clone())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.select_center(CenterTab::Diff(id), cx)
                }))
                .test_support(),
        )
        .child(
            div()
                .id(ElementId::Name(format!("close-diff-{}", id.0).into()))
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.close_diff(id, cx)))
                .test_support(),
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
        .id(ElementId::Name(editor::center_tab_id(tab).into()))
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
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            if tab == CenterTab::Terminal {
                this.show_terminal(window, cx);
            } else if tab == CenterTab::Graph {
                this.show_graph(window, cx);
            } else {
                this.select_center(tab, cx);
            }
        }))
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
            // The design opens the file from here; the sample path is not
            // a real file, so the link is only drawn.
            row = row.child(div().text_color(color(theme::MUTED)).child("Open"));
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
                .child(
                    div()
                        .id("review-diff")
                        .cursor_pointer()
                        .text_color(color(theme::PRIMARY))
                        .child("Review diff")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.show_graph(window, cx)
                        }))
                        .test_support(),
                ),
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
