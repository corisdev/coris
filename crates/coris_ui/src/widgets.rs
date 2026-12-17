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

/// A key cap of the quick pick (`.kbd`): one key of a binding.
pub fn key_cap(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .min_w(size(theme::KEY_CAP_MIN_WIDTH))
        .h(size(theme::KEYCAP_HEIGHT))
        .px(size(theme::SPACE_4))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .bg(color(theme::ELEVATED))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .font_family(Fonts::mono(cx))
        .text_size(size(theme::TEXT_KEY_CAP))
        .text_color(color(theme::FOREGROUND))
        .child(text.into())
}

/// The key caps of a binding as `palette::binding_label` writes it: one cap
/// per word, 4 apart ("Ctrl Shift P" is three).
pub fn key_caps(label: &str, cx: &App) -> Div {
    let mut row = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(size(theme::SPACE_4));
    for key in label.split_whitespace() {
        row = row.child(key_cap(key.to_owned(), cx));
    }
    row
}

/// A filled circle, for agent activity and language server state.
pub fn dot(token: u32, diameter: f32) -> Div {
    div()
        .flex_shrink_0()
        .size(size(diameter))
        .rounded_full()
        .bg(color(token))
}

/// `glyph` turning, once every 900 ms. Painted once: the window turns it in
/// the scene it has, so the view is not drawn again each frame. Still under
/// reduced motion.
pub fn turning(glyph: Svg) -> Svg {
    glyph.with_timed_transformation(gpui_kit::TimedTransformation::rotation(
        std::time::Duration::from_millis(900),
        gpui_kit::Transformation::default(),
    ))
}

/// `glyph` turning: a git call or a turn is running.
pub fn spinning(glyph: Svg, id: &'static str) -> gpui_kit::AnyElement {
    use gpui_kit::{InteractiveElement as _, TestSupportExt as _};
    div()
        .id(id)
        .flex_none()
        .flex()
        .child(turning(glyph))
        .test_support()
        .into_any_element()
}

/// A thin bar sliding along the bottom of its parent, which must be
/// `relative`: VS Code's progress bar while a call runs.
pub fn progress_bar(id: &'static str) -> gpui_kit::AnyElement {
    use gpui_kit::{InteractiveElement as _, TestSupportExt as _};
    div()
        .id(id)
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(gpui_kit::px(2.))
        .overflow_hidden()
        .child(gpui_kit::AnimationExt::with_animation(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(gpui_kit::relative(0.3))
                .bg(color(theme::PRIMARY)),
            id,
            gpui_kit::Animation::new(std::time::Duration::from_millis(1200)).repeat(),
            |bar, delta| bar.left(gpui_kit::relative(delta * 1.3 - 0.3)),
        ))
        .test_support()
        .into_any_element()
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

/// Markdown tables, in the chat and in a file preview (`050`): no fill,
/// `BORDER_STRONG` lines around every cell, a semibold header in
/// `FOREGROUND_BRIGHT`, cells padded 6 × 13, and sideways scrolling when
/// wider than the text. Returns the table, header and cell refinements.
pub fn markdown_table() -> (
    gpui_kit::StyleRefinement,
    gpui_kit::StyleRefinement,
    gpui_kit::StyleRefinement,
) {
    use gpui_kit::{FontWeight, StyleRefinement, Styled as _};
    let mut table = StyleRefinement::default()
        .bg(gpui_kit::transparent_black())
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(0.));
    table.overflow.x = Some(gpui_kit::Overflow::Scroll);
    let head = StyleRefinement::default()
        .bg(gpui_kit::transparent_black())
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .font_weight(FontWeight::SEMIBOLD);
    let cell = StyleRefinement::default()
        .px(size(MARKDOWN_CELL_X))
        .py(size(MARKDOWN_CELL_Y));
    (table, head, cell)
}

/// Markdown inline code, in the chat and in a file preview (`050`): mono at
/// 0.9em in `FOREGROUND_BRIGHT` on `ELEVATED`, radius 3.
pub fn markdown_inline_code(mono: gpui_kit::SharedString) -> gpui_kit::StyleRefinement {
    use gpui_kit::{StyleRefinement, Styled as _, rems};
    StyleRefinement::default()
        .font_family(mono)
        .text_size(rems(0.9))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .bg(color(theme::ELEVATED))
        .rounded(size(3.))
        .px(size(4.))
        .py(size(1.))
}

/// A Markdown table cell's padding (VS Code: `6px 13px`).
const MARKDOWN_CELL_X: f32 = 13.;
const MARKDOWN_CELL_Y: f32 = 6.;
