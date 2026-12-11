//! Small pieces shared by the regions: chips, dots, icons, headings, fonts.

use gpui_kit::{
    App, Div, FontWeight, Global, IntoElement, ParentElement as _, SharedString, Styled as _, Svg,
    div, svg,
};

use crate::theme::{self, color, size};

/// Font families in use, resolved once at start: the design's fonts when
/// they are installed, the platform's otherwise.
#[derive(Clone)]
pub struct Fonts {
    pub ui: SharedString,
    pub mono: SharedString,
}

impl Global for Fonts {}

impl Fonts {
    pub fn install(cx: &mut App) {
        let installed = cx.text_system().all_font_names();
        let pick = |wanted: &str, fallback: &str| -> SharedString {
            if installed.iter().any(|name| name == wanted) {
                wanted.to_owned().into()
            } else {
                fallback.to_owned().into()
            }
        };
        let fonts = Self {
            ui: pick(theme::UI_FONT, theme::UI_FONT_FALLBACK),
            mono: pick(theme::MONO_FONT, theme::MONO_FONT_FALLBACK),
        };
        cx.set_global(fonts);
    }

    pub fn mono(cx: &App) -> SharedString {
        cx.global::<Self>().mono.clone()
    }
}

/// A rounded label with an outline, as the design's `.chip`.
pub fn chip() -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(size(theme::SPACE_5))
        .h(size(theme::CHIP_HEIGHT))
        .px(size(theme::SPACE_7))
        .rounded(size(theme::RADIUS_CHIP))
        .bg(color(theme::ELEVATED))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(size(theme::TEXT_XS))
        .text_color(color(theme::FOREGROUND))
        .whitespace_nowrap()
}

/// A filled circle, for agent activity and language server state.
pub fn dot(token: u32, diameter: f32) -> Div {
    div()
        .flex_shrink_0()
        .size(size(diameter))
        .rounded_full()
        .bg(color(token))
}

/// A one-color icon from the asset source.
pub fn icon(name: gpui_kit::assets::IconName, side: f32, token: u32) -> Svg {
    svg()
        .path(name.path())
        .flex_shrink_0()
        .size(size(side))
        .text_color(color(token))
}

/// Panel heading: 11 px, semibold, muted, in capitals.
pub fn heading(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .text_size(size(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text.into())
}
