//! Right sidebar: Files, Changes and Search tabs.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div,
};

use crate::files::FilesPanel;
use crate::git_panel::GitPanel;
use crate::theme::{self, color, size};
use crate::widgets::chip;
use crate::{RightTab, Shell};

pub fn render(
    tab: RightTab,
    git: &Entity<GitPanel>,
    files: &Entity<FilesPanel>,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let changed = git.read(cx).changed_paths();
    let content: AnyElement = match tab {
        RightTab::Files => files.clone().into_any_element(),
        RightTab::Changes => git.clone().into_any_element(),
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
                .gap(size(theme::SPACE_18))
                .px(size(theme::SPACE_14))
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
                        .child(
                            chip()
                                .h(size(theme::CHIP_HEIGHT_SMALL))
                                .child(changed.to_string()),
                        )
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
        .gap(size(theme::SPACE_6))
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
                    .h(size(theme::INDICATOR_THICKNESS))
                    .bg(color(theme::PRIMARY)),
            )
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_right(tab, cx)))
}

fn search() -> impl IntoElement {
    div()
        .id("search-view")
        .p(size(theme::SPACE_12))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_10))
        .child(
            div()
                .h(size(theme::CONTROL_HEIGHT))
                .px(size(theme::SPACE_8))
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
