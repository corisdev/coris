//! Composer: the message input with its attachment and the agent, model and
//! permission controls. Only the input reacts; the controls are placeholders.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{Entity, FontWeight, IntoElement, ParentElement as _, Styled as _, div};

use crate::sample;
use crate::theme::{self, color, size};
use crate::widgets::{chip, dot, icon};

pub fn render(input: &Entity<InputState>, agent: &'static str) -> impl IntoElement {
    div()
        .w_full()
        .max_w(size(theme::CHAT_MAX_WIDTH))
        .flex_shrink_0()
        .px(size(theme::SPACE_24))
        .pb(size(theme::SPACE_18))
        .child(
            div()
                .flex()
                .flex_col()
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .rounded(size(theme::RADIUS_COMPOSER))
                .bg(color(theme::SUNKEN))
                .child(
                    div()
                        .flex()
                        .gap(size(theme::SPACE_6))
                        .pt(size(theme::SPACE_10))
                        .px(size(theme::SPACE_12))
                        .child(
                            chip()
                                .child(sample::ATTACHED_FILE)
                                .child(div().text_color(color(theme::MUTED)).child("×")),
                        ),
                )
                .child(
                    div()
                        .pt(size(theme::SPACE_8))
                        .pb(size(theme::SPACE_4))
                        .px(size(theme::SPACE_14))
                        .child(
                            Input::new(input)
                                .appearance(false)
                                .h(size(theme::FIELD_HEIGHT))
                                .text_size(size(theme::TEXT_INPUT)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_4))
                        .pt(size(theme::SPACE_6))
                        .px(size(theme::SPACE_8))
                        .pb(size(theme::SPACE_8))
                        .text_size(size(theme::TEXT_BASE))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(icon_button(IconName::Plus))
                        .child(icon_button(IconName::SquareSlash))
                        .child(
                            control()
                                .bg(color(theme::ELEVATED))
                                .child(dot(theme::AGENT, theme::DOT_SIZE))
                                .child(agent)
                                .child(div().text_color(color(theme::MUTED)).child("▾")),
                        )
                        .child(
                            control()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(sample::MODEL_NAME),
                                )
                                .child(
                                    div()
                                        .text_color(color(theme::MUTED))
                                        .child(sample::MODEL_EFFORT),
                                ),
                        )
                        .child(div().flex_1())
                        .child(icon_button(IconName::MicOff))
                        .child(
                            control()
                                .child(
                                    div()
                                        .size(size(theme::BADGE_SIZE))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded_full()
                                        .border_1()
                                        .border_color(color(theme::MUTED))
                                        .text_size(size(theme::TEXT_BADGE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("A"),
                                )
                                .child(sample::PERMISSION_MODE),
                        )
                        .child(
                            div()
                                .size(size(theme::SEND_BUTTON_SIZE))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(size(theme::RADIUS_CARD))
                                .bg(color(theme::AGENT))
                                .child(icon(IconName::ArrowUp, theme::ICON_SIZE, theme::PANEL)),
                        ),
                ),
        )
}

/// A 28 px square button holding one icon.
fn icon_button(name: IconName) -> impl IntoElement {
    div()
        .size(size(theme::ICON_BUTTON_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .child(icon(name, theme::ICON_SIZE, theme::MUTED))
}

/// A 28 px high labelled control, such as the agent selector.
fn control() -> gpui_kit::Div {
    div()
        .h(size(theme::CONTROL_HEIGHT))
        .px(size(theme::SPACE_8))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_BUTTON))
        .whitespace_nowrap()
}
