//! Right sidebar in the VS Code layout (`Main.dc.html` @ `fc62caf`): the
//! active view (Explorer, Search or Source Control), which draws its own
//! title row, and the icon bar at the bottom that switches between them.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, ElementId, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, div,
};

use crate::files::FilesPanel;
use crate::git_panel::GitPanel;
use crate::icons::{Codicon, codicon};
use crate::search::SearchPanel;
use crate::theme::{self, color, size};
use crate::{RightTab, Shell};

pub fn render(
    tab: RightTab,
    git: &Entity<GitPanel>,
    files: &Entity<FilesPanel>,
    search: &Entity<SearchPanel>,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let changed = git.read(cx).changed_paths();
    let content: AnyElement = match tab {
        RightTab::Files => files.clone().into_any_element(),
        RightTab::Changes => git.clone().into_any_element(),
        RightTab::Search => search.clone().into_any_element(),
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
        .child(div().flex_1().min_h_0().flex().flex_col().child(content))
        .child(
            div()
                .id("right-icon-bar")
                .h(size(theme::SIDEBAR_ICON_BAR_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .px(size(theme::SPACE_8))
                .border_t_1()
                .border_color(color(theme::BORDER))
                .role(Role::TabList)
                .aria_label("Right sidebar views")
                .child(view_button(
                    RightTab::Files,
                    tab,
                    "Explorer",
                    Codicon::Files,
                    0,
                    cx,
                ))
                .child(view_button(
                    RightTab::Search,
                    tab,
                    "Search",
                    Codicon::Search,
                    0,
                    cx,
                ))
                .child(view_button(
                    RightTab::Changes,
                    tab,
                    "Source Control",
                    Codicon::SourceControl,
                    changed,
                    cx,
                ))
                .test_support(),
        )
        .test_support()
}

/// An icon of the bar: bright with a 2 px line on top when its view is shown,
/// and the count of changed files on Source Control.
fn view_button(
    tab: RightTab,
    active: RightTab,
    label: &'static str,
    icon: Codicon,
    count: usize,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let is_active = tab == active;
    div()
        .id(ElementId::Name(format!("right-tab-{tab:?}").into()))
        .relative()
        .w(size(theme::SIDEBAR_ICON_BUTTON_WIDTH))
        .h(size(theme::SIDEBAR_ICON_BAR_HEIGHT - 1.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(color(if is_active {
            theme::FOREGROUND_BRIGHT
        } else {
            theme::MUTED
        }))
        .hover(|style| style.text_color(color(theme::FOREGROUND_BRIGHT)))
        .role(Role::Tab)
        .aria_label(label)
        .aria_selected(is_active)
        .when(is_active, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(size(theme::INDICATOR_THICKNESS))
                    .bg(color(theme::PRIMARY)),
            )
        })
        .child(codicon(
            icon,
            theme::SIDEBAR_ICON_SIZE,
            if is_active {
                theme::FOREGROUND_BRIGHT
            } else {
                theme::MUTED
            },
        ))
        .when(count > 0, |this| {
            this.child(
                div()
                    .absolute()
                    .right_0()
                    .top(size(theme::SPACE_4))
                    .min_w(size(theme::SIDEBAR_BADGE_SIZE))
                    .h(size(theme::SIDEBAR_BADGE_SIZE))
                    .px(gpui_kit::px(3.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(color(theme::PRIMARY))
                    .text_color(color(theme::PANEL))
                    .text_size(size(theme::TEXT_SIDEBAR_BADGE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(count.to_string()),
            )
        })
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.select_right(tab, cx);
            if tab == RightTab::Search {
                this.focus_search(window, cx);
            }
        }))
        .test_support()
}
