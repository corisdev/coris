//! Title bar: the Coris mark, the workspace, the command center (Back,
//! Forward and the box that opens the quick pick) and the counters of
//! running agents and pending approvals.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::TitleBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Entity, Image, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div,
    img,
};

use coris_workspace::Workspace;
use coris_workspace::palette::binding_label;

use crate::Shell;
use crate::agent_sessions::AgentSessions;
use crate::icons::{Codicon, codicon};
use crate::palette::{BACK_KEY, FORWARD_KEY};
use crate::theme::{self, color, size};
use crate::widgets::{chip, dot, icon};

pub fn render(
    mark: &Arc<Image>,
    workspace: &Workspace,
    agents: &Entity<AgentSessions>,
    (can_back, can_forward): (bool, bool),
    (sessions_shown, right_shown): (bool, bool),
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let (running, approvals) = {
        let agents = agents.read(cx);
        (agents.running_count(), agents.approval_count())
    };
    TitleBar::new()
        .h(size(theme::TITLE_BAR_HEIGHT))
        .bg(color(theme::PANEL))
        .border_color(color(theme::BORDER))
        .pr(size(theme::SPACE_12))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_12))
                .child(
                    img(mark.clone())
                        .flex_shrink_0()
                        .size(size(theme::MARK_SIZE)),
                )
                .child(
                    chip()
                        .h(size(theme::FIELD_HEIGHT))
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .id("workspace-chip")
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_menu(cx)))
                        .child(workspace.name())
                        .child(
                            div()
                                .text_color(color(theme::MUTED))
                                .child(chip_text(workspace)),
                        )
                        .test_support(),
                )
                .child(
                    div().flex_1().min_w_0().flex().justify_center().child(
                        div()
                            .id("command-center")
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_2))
                            .child(nav_button(
                                "nav-back",
                                IconName::ArrowLeft,
                                "Go Back",
                                BACK_KEY,
                                can_back,
                                cx,
                                |this, window, cx| this.go_back(window, cx),
                            ))
                            .child(nav_button(
                                "nav-forward",
                                IconName::ArrowRight,
                                "Go Forward",
                                FORWARD_KEY,
                                can_forward,
                                cx,
                                |this, window, cx| this.go_forward(window, cx),
                            ))
                            .child(command_box(workspace, cx)),
                    ),
                )
                .child(
                    chip()
                        .id("running-counter")
                        .child(dot(theme::AGENT, theme::DOT_SIZE))
                        .child(if running == 1 {
                            "1 agent running".to_owned()
                        } else {
                            format!("{running} agents running")
                        })
                        .test_support(),
                )
                .child(
                    chip()
                        .id("approval-counter")
                        .cursor_pointer()
                        .border_color(color(theme::APPROVAL_BORDER))
                        .text_color(color(theme::AGENT))
                        .child(format!("{approvals} needs approval"))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.select_oldest_waiting(window, cx)
                        }))
                        .test_support(),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_2))
                        .child(layout_button(
                            "toggle-sessions-sidebar",
                            if sessions_shown {
                                Codicon::LayoutSidebarLeft
                            } else {
                                Codicon::LayoutSidebarLeftOff
                            },
                            "Toggle Sessions Sidebar",
                            crate::SESSIONS_SIDEBAR_KEY,
                            cx,
                            |this, cx| this.toggle_sessions_sidebar(cx),
                        ))
                        .child(layout_button(
                            "toggle-right-sidebar",
                            if right_shown {
                                Codicon::LayoutSidebarRight
                            } else {
                                Codicon::LayoutSidebarRightOff
                            },
                            "Toggle Right Sidebar",
                            crate::RIGHT_SIDEBAR_KEY,
                            cx,
                            |this, cx| this.toggle_right_sidebar(cx),
                        )),
                )
                .child(
                    div()
                        .id("title-settings")
                        .flex()
                        .cursor_pointer()
                        .aria_label("Settings")
                        .child(icon(
                            gpui_kit::assets::IconName::Settings,
                            theme::TITLE_BAR_ICON_SIZE,
                            theme::MUTED,
                        ))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_settings(cx)))
                        .test_support(),
                ),
        )
}

/// A button that hides or shows a sidebar, drawn filled while it shows, as
/// VS Code's layout controls are; for a sidebar dragged closed (`003` US6).
fn layout_button(
    id: &'static str,
    glyph: Codicon,
    label: &'static str,
    key: &'static str,
    cx: &mut Context<Shell>,
    toggle: impl Fn(&mut Shell, &mut Context<Shell>) + 'static,
) -> AnyElement {
    let tip = format!("{label} ({})", binding_label(key));
    div()
        .id(id)
        .size(size(theme::NAV_BUTTON_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .aria_label(label)
        .cursor_pointer()
        .hover(|style| style.bg(color(theme::ELEVATED)))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| toggle(this, cx)))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .child(codicon(glyph, theme::NAV_ICON_SIZE, theme::MUTED))
        .test_support()
        .into_any_element()
}

/// A Go Back or Go Forward button: dimmed, and not acting, when there is no
/// place that way (US4.1).
fn nav_button(
    id: &'static str,
    glyph: IconName,
    label: &'static str,
    key: &'static str,
    enabled: bool,
    cx: &mut Context<Shell>,
    go: impl Fn(&mut Shell, &mut gpui_kit::Window, &mut Context<Shell>) + 'static,
) -> AnyElement {
    let tip = format!("{label} ({})", binding_label(key));
    div()
        .id(id)
        .size(size(theme::NAV_BUTTON_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .aria_label(label)
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|style| style.bg(color(theme::ELEVATED)))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| go(this, window, cx)))
        })
        .when(!enabled, |this| this.opacity(theme::NAV_DISABLED_OPACITY))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .child(icon(
            glyph,
            theme::NAV_ICON_SIZE,
            if enabled { theme::MUTED } else { theme::SUBTLE },
        ))
        .test_support()
        .into_any_element()
}

/// The 420-wide box with the name of the open folder or workspace; a click
/// opens the quick pick in Files mode.
fn command_box(workspace: &Workspace, cx: &mut Context<Shell>) -> AnyElement {
    let name = command_center_name(workspace);
    div()
        .id("command-center-box")
        .ml(size(theme::SPACE_4))
        .w(size(theme::COMMAND_FIELD_WIDTH))
        .h(size(theme::FIELD_HEIGHT))
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .justify_center()
        .gap(size(theme::SPACE_7))
        .cursor_pointer()
        .rounded(size(theme::RADIUS_BUTTON))
        .bg(color(theme::SUNKEN))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND))
        .whitespace_nowrap()
        .aria_label(name.clone())
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_palette(window, cx)))
        .child(icon(
            IconName::Search,
            theme::SEARCH_ICON_SIZE,
            theme::MUTED,
        ))
        .child(div().min_w_0().truncate().child(name))
        .test_support()
        .into_any_element()
}

/// What the command center names: "<name> (Workspace)" for a saved
/// workspace file, the folder's name for one folder, and a line saying so
/// with none (FR-015).
fn command_center_name(workspace: &Workspace) -> String {
    if workspace.projects.is_empty() {
        "No workspace open".into()
    } else if workspace.file.is_some() {
        format!("{} (Workspace)", workspace.name())
    } else {
        workspace.name()
    }
}

/// What follows the workspace's name in the chip.
fn chip_text(workspace: &Workspace) -> String {
    match workspace.projects.len() {
        0 => "No folder open ▾".into(),
        1 => "workspace · 1 folder ▾".into(),
        n => format!("workspace · {n} folders ▾"),
    }
}
