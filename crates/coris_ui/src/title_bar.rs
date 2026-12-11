//! Title bar: the Coris mark, the workspace, the command field and the
//! counters of running agents and pending approvals.

use std::sync::Arc;

use gpui_kit::component::TitleBar;
use gpui_kit::{App, Image, IntoElement, ParentElement as _, Styled as _, div, img};

use crate::sample;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot, icon};

pub fn render(mark: &Arc<Image>, cx: &App) -> impl IntoElement {
    let running = sample::running_count();
    let approvals = sample::approval_count();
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
                        .child(sample::WORKSPACE_NAME)
                        .child(
                            div()
                                .text_color(color(theme::MUTED))
                                .child(format!("workspace · {} folders ▾", sample::FOLDERS.len())),
                        ),
                )
                .child(
                    div().flex_1().min_w_0().flex().justify_center().child(
                        div()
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
                            ),
                    ),
                )
                .child(
                    chip()
                        .child(dot(theme::AGENT, theme::DOT_SIZE))
                        .child(format!("{running} agents running")),
                )
                .child(
                    chip()
                        .border_color(color(theme::APPROVAL_BORDER))
                        .text_color(color(theme::AGENT))
                        .child(format!("{approvals} needs approval")),
                )
                .child(icon(
                    gpui_kit::assets::IconName::Settings,
                    theme::TITLE_BAR_ICON_SIZE,
                    theme::MUTED,
                )),
        )
}
