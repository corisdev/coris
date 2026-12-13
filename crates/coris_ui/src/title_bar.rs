//! Title bar: the Coris mark, the workspace, the command field and the
//! counters of running agents and pending approvals.

use std::sync::Arc;

use gpui_kit::component::TitleBar;
use gpui_kit::{
    ClickEvent, Context, Entity, Image, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, img,
};

use coris_workspace::Workspace;

use crate::Shell;
use crate::agent_sessions::AgentSessions;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot, icon};

pub fn render(
    mark: &Arc<Image>,
    workspace: &Workspace,
    agents: &Entity<AgentSessions>,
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
                            .id("command-field")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.toggle_palette(window, cx)
                            }))
                            .w(size(theme::COMMAND_FIELD_WIDTH))
                            .h(size(theme::FIELD_HEIGHT))
                            .px(size(theme::SPACE_10))
                            .flex()
                            .items_center()
                            .justify_between()
                            .rounded(size(theme::RADIUS_BUTTON))
                            .bg(color(theme::SUNKEN))
                            .border_1()
                            .border_color(color(theme::BORDER))
                            .text_size(size(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child("Jump to a session, file or command")
                            .child(
                                div()
                                    .font_family(Fonts::mono(cx))
                                    .text_size(size(theme::TEXT_XS))
                                    .child("Ctrl K"),
                            )
                            .test_support(),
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

/// What follows the workspace's name in the chip.
fn chip_text(workspace: &Workspace) -> String {
    match workspace.projects.len() {
        0 => "No folder open ▾".into(),
        1 => "workspace · 1 folder ▾".into(),
        n => format!("workspace · {n} folders ▾"),
    }
}
