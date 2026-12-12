//! Status bar: branch, sync state, problems, language server and agent link.

use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, div,
};

use crate::sample;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, dot};

/// `position` is the active file's cursor, one-based, when a file tab is
/// active.
pub fn render(position: Option<(u32, u32)>, cx: &App) -> impl IntoElement {
    let session = sample::selected_session();
    let errors = sample::PROBLEMS.iter().filter(|p| p.error).count();
    let warnings = sample::PROBLEMS.len() - errors;
    let (ahead, behind) = sample::AHEAD_BEHIND;
    div()
        .id("status-bar")
        .h(size(theme::STATUS_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_16))
        .px(size(theme::SPACE_12))
        .bg(color(theme::PANEL))
        .border_t_1()
        .border_color(color(theme::BORDER))
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND))
        .whitespace_nowrap()
        .child(
            div()
                .font_family(Fonts::mono(cx))
                .child(session.branch.unwrap_or("main")),
        )
        .child(format!("↑{ahead} ↓{behind}"))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .child(div().text_color(color(theme::DANGER)).child("●"))
                .child(errors.to_string())
                .child(
                    div()
                        .pl(size(theme::SPACE_8))
                        .text_color(color(theme::WARNING))
                        .child("▲"),
                )
                .child(warnings.to_string()),
        )
        .child(div().flex_1())
        .children(position.map(|(line, column)| {
            div()
                .id("cursor-position")
                .aria_label(format!("Ln {line}, Col {column}"))
                .child(format!("Ln {line}, Col {column}"))
                .test_support()
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .child(dot(theme::SUCCESS, theme::DOT_SIZE))
                .child(sample::LSP_STATUS),
        )
        .child(format!("{} · {}", session.agent, sample::AGENT_PROTOCOL))
        .test_support()
}
