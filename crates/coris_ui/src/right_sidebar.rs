//! Right sidebar: Files, Changes and Search tabs.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, div, px,
};

use crate::sample::{self, Change, TreeRow};
use crate::theme::{self, color, size};
use crate::widgets::{chip, dot};
use crate::{RightTab, Shell};

pub fn render(tab: RightTab, cx: &mut Context<Shell>) -> impl IntoElement {
    let content: AnyElement = match tab {
        RightTab::Files => files().into_any_element(),
        RightTab::Changes => changes().into_any_element(),
        RightTab::Search => search().into_any_element(),
    };
    div()
        .id("right-sidebar")
        .w(size(theme::RIGHT_SIDEBAR_WIDTH))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(color(theme::PANEL))
        .border_l_1()
        .border_color(color(theme::BORDER))
        .child(
            div()
                .h(size(theme::TAB_BAR_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(18.))
                .px(px(14.))
                .border_b_1()
                .border_color(color(theme::BORDER))
                .text_size(size(theme::TEXT_TAB))
                .child(
                    right_tab(RightTab::Files, tab, cx)
                        .child("Files")
                        .test_support(),
                )
                .child(
                    right_tab(RightTab::Changes, tab, cx)
                        .child("Changes")
                        .child(chip().h(px(17.)).child(sample::CHANGES.len().to_string()))
                        .test_support(),
                )
                .child(
                    right_tab(RightTab::Search, tab, cx)
                        .child("Search")
                        .test_support(),
                ),
        )
        .child(content)
        .test_support()
}

/// A tab of the right sidebar: bright with a bottom bar when active.
fn right_tab(tab: RightTab, active: RightTab, cx: &mut Context<Shell>) -> gpui_kit::Stateful<Div> {
    let is_active = tab == active;
    div()
        .id(ElementId::Name(format!("right-tab-{tab:?}").into()))
        .relative()
        .h(size(theme::TAB_BAR_HEIGHT))
        .flex()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_color(color(if is_active {
            theme::FOREGROUND_BRIGHT
        } else {
            theme::MUTED
        }))
        .when(is_active, |this| {
            this.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(2.))
                    .bg(color(theme::PRIMARY)),
            )
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_right(tab, cx)))
}

fn row() -> Div {
    div()
        .h(size(theme::ROW_HEIGHT))
        .flex()
        .items_center()
        .gap(px(6.))
        .pr(px(10.))
        .whitespace_nowrap()
        .text_size(size(theme::TEXT_BASE))
}

fn files() -> impl IntoElement {
    let mut tree = div().id("files-view").pt(px(6.)).flex().flex_col();
    for (index, folder) in sample::FOLDERS.iter().enumerate() {
        let (lsp_dot, lsp_label) = if folder.lsp_on {
            (theme::SUCCESS, "LSP on")
        } else {
            (theme::SUBTLE, "LSP off")
        };
        tree = tree.child(
            row()
                .pl(px(8.))
                .when(index > 0, |this| this.mt(px(6.)))
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    div()
                        .text_color(color(theme::MUTED))
                        .child(if folder.expanded { "▾" } else { "▸" }),
                )
                .child(folder.name)
                .child(div().flex_1())
                .child(
                    chip()
                        .font_weight(FontWeight::NORMAL)
                        .child(dot(lsp_dot, 6.))
                        .child(lsp_label),
                ),
        );
        if folder.expanded {
            for entry in folder.tree {
                tree = tree.child(tree_row(entry));
            }
        }
    }
    tree.child(
        row()
            .pl(px(8.))
            .mt(px(6.))
            .text_color(color(theme::MUTED))
            .child("+ Add folder to workspace"),
    )
    .test_support()
}

fn tree_row(entry: &TreeRow) -> impl IntoElement {
    let depth = f32::from(entry.depth);
    // Directories carry an arrow, so their names line up with files 6 px in.
    let indent = match entry.dir {
        Some(_) => 8. + 16. * depth,
        None => 14. + 16. * depth,
    };
    let mut item = row().pl(px(indent));
    if entry.selected {
        item = item.bg(color(theme::SELECTED));
    }
    if let Some((_, token)) = entry.status {
        item = item.text_color(color(token));
    } else if entry.ignored {
        item = item.text_color(color(theme::MUTED));
    }
    if let Some(expanded) = entry.dir {
        item = item.child(div().text_color(color(theme::MUTED)).child(if expanded {
            "▾"
        } else {
            "▸"
        }));
    }
    item = item.child(entry.name).child(div().flex_1());
    if entry.by_agent {
        item = item.child(
            chip()
                .h(px(17.))
                .border_color(color(theme::APPROVAL_BORDER))
                .text_color(color(theme::AGENT))
                .child("agent"),
        );
    }
    if let Some((letter, _)) = entry.status {
        item = item.child(letter);
    }
    item
}

fn changes() -> impl IntoElement {
    let staged: Vec<&Change> = sample::CHANGES.iter().filter(|c| c.staged).collect();
    let unstaged: Vec<&Change> = sample::CHANGES.iter().filter(|c| !c.staged).collect();
    div()
        .id("changes-view")
        .pt(px(4.))
        .flex()
        .flex_col()
        .child(change_group("Staged Changes", &staged))
        .child(change_group("Changes", &unstaged))
        .test_support()
}

fn change_group(title: &'static str, changes: &[&Change]) -> impl IntoElement {
    let mut group = div().flex().flex_col().child(
        div()
            .h(size(theme::ROW_HEIGHT_COMPACT))
            .pl(px(20.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().text_color(color(theme::MUTED)).child("▾"))
            .child(
                div()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(title),
            )
            .child(div().flex_1())
            .child(
                div()
                    .min_w(px(18.))
                    .h(px(16.))
                    .px(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(color(theme::BORDER_STRONG))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .text_size(size(theme::TEXT_XS))
                    .child(changes.len().to_string()),
            ),
    );
    for change in changes {
        group = group.child(
            div()
                .h(size(theme::ROW_HEIGHT_COMPACT))
                .pl(px(34.))
                .pr(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .whitespace_nowrap()
                .child(div().text_color(color(change.color)).child(change.name))
                .child(
                    div()
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(change.dir),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .w(px(12.))
                        .flex()
                        .justify_end()
                        .text_color(color(change.color))
                        .child(change.status),
                ),
        );
    }
    group
}

fn search() -> impl IntoElement {
    div()
        .id("search-view")
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .h(px(28.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(size(theme::RADIUS_CHIP))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::SUNKEN))
                .text_size(size(theme::TEXT_TAB))
                .text_color(color(theme::SUBTLE))
                .child("Search the workspace"),
        )
        .child(
            div()
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child("Search arrives with the editor."),
        )
        .test_support()
}
