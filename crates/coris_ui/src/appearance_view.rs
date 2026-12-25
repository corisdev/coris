//! The Appearance page of Settings (`016`, `SettingsAppearance.dc.html`):
//! the themes, how code is coloured, and a preview. A choice is saved in the
//! user's settings at once and draws the whole window, the preview with it.

use std::ops::Range;

use coris_settings::ColorTheme;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, BoxShadow, ClickEvent, Context, Div, FontWeight, HighlightStyle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, StyledText, TestSupportExt as _, div, point, px,
    relative, rgb,
};

use crate::Shell;
use crate::general_view::switch;
use crate::icons::{Codicon, codicon};
use crate::keymap_view::scope_line;
use crate::settings_view::section_head;
use crate::theme::{self, color, size};
use crate::theme_picker::CodeStyle;
use crate::themes;
use crate::widgets::Fonts;

/// The cards: a theme, its short name and what sets it apart. The other
/// themes are chips.
const CARDS: [(ColorTheme, &str, &str); 5] = [
    (ColorTheme::OneDarkPro, "One Dark Pro", "Lighter icon bar"),
    (ColorTheme::OneDarkProFlat, "Flat", "No panel tint"),
    (ColorTheme::OneDarkProDarker, "Darker", "Deeper tones"),
    (ColorTheme::OneDarkProMix, "Mix", "Default"),
    (ColorTheme::OneDarkProNightFlat, "Night Flat", "Near black"),
];

/// The code of the preview, each part with its style in the highlight theme.
/// The last three of `syntax_tokens`' names are brackets by depth.
const CODE: &[(&str, &str)] = {
    const B1: &str = "enum";
    const B2: &str = "primary";
    const B3: &str = "predictive";
    const PARAMETER: &str = "hint";
    &[
        ("// Refunds an order that was paid.", "comment"),
        ("\n", ""),
        ("async fn", "keyword"),
        (" ", ""),
        ("refund", "function"),
        ("(", B1),
        ("id", PARAMETER),
        (": ", ""),
        ("Uuid", "type"),
        (")", B1),
        (" ", ""),
        ("->", "operator"),
        (" ", ""),
        ("Result", "type"),
        ("<", ""),
        ("()", B1),
        ("> ", ""),
        ("{", B1),
        ("\n    ", ""),
        ("let", "keyword"),
        (" ", ""),
        ("order", "variable"),
        (" ", ""),
        ("=", "operator"),
        (" ", ""),
        ("find", "function"),
        ("(", B2),
        ("id", PARAMETER),
        (")", B2),
        ("?", "operator"),
        (";\n    ", ""),
        ("if", "keyword"),
        (" ", ""),
        ("order", "variable"),
        (".", ""),
        ("state", "property"),
        (" ", ""),
        ("!=", "operator"),
        (" ", ""),
        ("Paid", "type"),
        (" ", ""),
        ("{", B2),
        ("\n        ", ""),
        ("log", "function"),
        ("(", B3),
        ("&", "operator"),
        ("[", B1),
        ("\"skip\"", "string"),
        (", ", ""),
        ("&", "operator"),
        ("key", "function"),
        ("(", B2),
        ("id", PARAMETER),
        (")", B2),
        ("]", B1),
        (")", B3),
        (";\n    ", ""),
        ("}", B2),
        ("\n    ", ""),
        ("Ok", "type"),
        ("(", B2),
        ("()", B3),
        (")", B2),
        ("\n", ""),
        ("}", B1),
    ]
};

fn caption(text: &'static str) -> Div {
    div()
        .mb(size(theme::GENERAL_CAPTION_GAP))
        .text_size(theme::text(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text)
}

/// The mark on the swatch of the theme in use.
fn check(across: f32, glyph: f32) -> Div {
    div()
        .absolute()
        .size(size(across))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(color(theme::PRIMARY))
        .child(codicon(Codicon::Check, glyph, theme::PANEL))
}

/// What a card and a chip share: the outline and fill of the one in use, 2 px
/// drawn without moving what is around it, and the click.
fn choice(theme: ColorTheme, on: bool, cx: &mut Context<Shell>) -> Stateful<Div> {
    let ring = BoxShadow {
        color: color(theme::PRIMARY).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: false,
    };
    div()
        .id(SharedString::from(format!(
            "appearance-theme-{}",
            theme.name()
        )))
        .border_1()
        .border_color(color(if on {
            theme::PRIMARY
        } else {
            theme::BORDER_STRONG
        }))
        .bg(color(if on { theme::SELECTED } else { theme::PANEL }))
        .when(on, |c| c.shadow(vec![ring]))
        .cursor_pointer()
        .role(Role::RadioButton)
        .aria_label(theme.name())
        .aria_selected(on)
        .on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.choose_theme(theme, window, cx)
            }),
        )
}

/// Lines standing for text, each a share of the width in a colour.
fn lines<const N: usize>(all: [(f32, u32); N]) -> [Div; N] {
    all.map(|(share, c)| {
        div()
            .h(size(theme::APPEARANCE_SWATCH_LINE))
            .w(relative(share))
            .rounded(size(theme::SPACE_2))
            .bg(rgb(c))
    })
}

fn card(
    (theme, label, hint): (ColorTheme, &'static str, &'static str),
    on: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let p = themes::palette(theme);
    let part = || {
        div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_5))
            .py(size(theme::SPACE_7))
    };
    let swatch = div()
        .h(size(theme::APPEARANCE_SWATCH_HEIGHT))
        .flex()
        .rounded_t(size(theme::RADIUS_CARD - 1.))
        .overflow_hidden()
        .bg(rgb(p.background))
        .child(
            div()
                .w(size(theme::APPEARANCE_SWATCH_ACTIVITY))
                .flex_shrink_0()
                .bg(rgb(p.activity_bar)),
        )
        .child(
            part()
                .w(relative(theme::APPEARANCE_SWATCH_PANEL))
                .flex_shrink_0()
                .px(size(theme::SPACE_5))
                .bg(rgb(p.panel))
                .border_r_1()
                .border_color(rgb(p.border))
                .children(lines([
                    (0.8, p.subtle),
                    (0.55, theme::AGENT),
                    (0.7, p.subtle),
                ])),
        )
        .child(
            part()
                .flex_1()
                .min_w_0()
                .px(size(theme::SPACE_7))
                .children(lines([
                    (0.35, theme::PURPLE),
                    (0.7, theme::PRIMARY),
                    (0.5, theme::SUCCESS),
                    (0.6, p.foreground),
                ])),
        );
    choice(theme, on, cx)
        .relative()
        .flex_1()
        .min_w(size(theme::APPEARANCE_CARD_MIN))
        .rounded(size(theme::RADIUS_CARD))
        .child(swatch)
        .child(
            div()
                .pt(size(theme::SPACE_5))
                .px(size(theme::SPACE_8))
                .pb(size(theme::SPACE_6))
                .border_t_1()
                .border_color(color(theme::BORDER))
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .line_height(size(16.))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .truncate()
                        .child(label),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_XS))
                        .line_height(size(14.))
                        .text_color(color(theme::MUTED))
                        .truncate()
                        .child(hint),
                ),
        )
        .when(on, |c| {
            c.child(
                check(theme::APPEARANCE_CHECK, theme::SPACE_12)
                    .top(size(theme::SPACE_5))
                    .right(size(theme::SPACE_5)),
            )
        })
        .test_support()
}

fn chip(theme: ColorTheme, on: bool, cx: &mut Context<Shell>) -> impl IntoElement {
    let p = themes::palette(theme);
    choice(theme, on, cx)
        .h(size(theme::APPEARANCE_CHIP_HEIGHT))
        .pl(size(theme::QUOTE_BAR_WIDTH))
        .pr(size(theme::SPACE_8))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_7))
        .rounded(size(theme::RADIUS_BUTTON))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(if on {
            theme::FOREGROUND_BRIGHT
        } else {
            theme::FOREGROUND
        }))
        .child(
            div()
                .relative()
                .w(size(theme::APPEARANCE_CHIP_SWATCH_WIDTH))
                .h(size(theme::APPEARANCE_CHIP_SWATCH_HEIGHT))
                .flex()
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .rounded(size(theme::RADIUS_FIELD))
                .bg(rgb(p.background))
                .child(
                    div()
                        .w(size(theme::APPEARANCE_SWATCH_ACTIVITY))
                        .h_full()
                        .rounded_l(size(theme::SPACE_2))
                        .bg(rgb(p.panel)),
                )
                .when(on, |s| {
                    s.child(
                        check(theme::APPEARANCE_CHIP_CHECK, theme::SPACE_10)
                            .top_0()
                            .right_0(),
                    )
                }),
        )
        .child(theme.name())
        .test_support()
}

impl Shell {
    pub(crate) fn appearance_page(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("appearance-page")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_GAP))
            .child(scope_line())
            .child(section_head(
                "Appearance",
                "Theme and code colors. Changes apply immediately; the preview on the right uses your settings.",
            ))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(size(theme::GENERAL_COLUMN_GAP))
                    .child(
                        div()
                            .id("appearance-choices")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            // Room for the outline of the theme in use.
                            .p(size(theme::SPACE_2))
                            .m(size(-theme::SPACE_2))
                            .flex()
                            .flex_col()
                            .gap(size(theme::GENERAL_GAP))
                            .child(self.theme_choices(cx))
                            .child(self.code_switches(cx)),
                    )
                    .child(self.appearance_preview(cx)),
            )
            .test_support()
            .into_any_element()
    }

    fn theme_choices(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.appearance.theme;
        let cards = CARDS.map(|c| card(c, c.0 == current, cx).into_any_element());
        let chips: Vec<AnyElement> = ColorTheme::ALL
            .into_iter()
            .filter(|t| CARDS.iter().all(|c| c.0 != *t))
            .map(|t| chip(t, t == current, cx).into_any_element())
            .collect();
        div()
            .id("appearance-themes")
            .role(Role::RadioGroup)
            .aria_label("Theme")
            .child(caption("THEME"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(size(theme::SPACE_8))
                    .children(cards),
            )
            .child(
                div()
                    .mt(size(theme::SPACE_8))
                    .flex()
                    .flex_wrap()
                    .gap(size(theme::SPACE_6))
                    .children(chips),
            )
    }

    fn code_switches(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let now = &self.appearance;
        let switches = [
            (
                "Vivid colors",
                "Brighter syntax colors",
                now.vivid,
                CodeStyle::Vivid,
            ),
            ("Bold", "Functions and headings", now.bold, CodeStyle::Bold),
            (
                "Italic",
                "Parameters and comments",
                now.italic,
                CodeStyle::Italic,
            ),
        ];
        let cells = switches
            .into_iter()
            .enumerate()
            .map(|(i, (name, hint, on, style))| {
                div()
                    .flex_1()
                    .min_w_0()
                    .py(size(theme::SPACE_6))
                    .px(size(theme::SPACE_12))
                    .when(i > 0, |c| c.border_l_1().border_color(color(theme::BORDER)))
                    .child(
                        div()
                            .h(size(theme::GENERAL_SWITCH_HEIGHT))
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_8))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_size(theme::text(theme::TEXT_SM))
                                    .text_color(color(theme::MUTED))
                                    .child(if on { "On" } else { "Off" }),
                            )
                            .child(
                                switch(format!("appearance-switch-{i}"), on)
                                    .cursor_pointer()
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.toggle_code_style(style, window, cx)
                                        },
                                    ))
                                    .test_support(),
                            ),
                    )
                    .child(
                        div()
                            .mt(size(theme::SPACE_2))
                            .text_size(theme::text(theme::TEXT_SM))
                            .line_height(size(16.))
                            .text_color(color(theme::MUTED))
                            .truncate()
                            .child(hint),
                    )
            });
        div().child(caption("CODE COLORS")).child(
            div()
                .flex()
                .rounded(size(theme::RADIUS_CARD))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::PANEL))
                .children(cells),
        )
    }

    /// A small window: a chat with an edit. Its colours are the window's own.
    fn appearance_preview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mono = Fonts::mono(cx);
        let code_size: Pixels = size(f32::from(self.editor_settings().font_size.px()));
        let bar = || {
            div()
                .h(size(theme::TAB_BAR_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .border_color(color(theme::BORDER))
        };
        let tabs = bar()
            .bg(color(theme::PANEL))
            .border_b_1()
            .child(
                div()
                    .h_full()
                    .px(size(theme::SPACE_12))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_7))
                    .border_t_2()
                    .border_color(color(theme::PRIMARY))
                    .bg(color(theme::BACKGROUND))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(
                        div()
                            .size(size(theme::DOT_SIZE))
                            .rounded_full()
                            .bg(color(theme::AGENT)),
                    )
                    .child("Chat"),
            )
            .child(
                div()
                    .px(size(theme::SPACE_12))
                    .text_color(color(theme::MUTED))
                    .child("orders.rs"),
            );
        let edit = div()
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .overflow_hidden()
            .child(
                bar()
                    .px(size(theme::SPACE_10))
                    .gap(size(theme::SPACE_8))
                    .border_b_1()
                    .child(codicon(
                        Codicon::Check,
                        theme::ICON_SIZE_SMALL,
                        theme::SUCCESS,
                    ))
                    .child("Edit")
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child("src/routes/orders.rs"),
                    ),
            )
            .child(
                div()
                    .py(size(theme::SPACE_8))
                    .px(size(theme::SPACE_10))
                    .bg(color(theme::SUNKEN))
                    .font_family(mono.clone())
                    .text_size(code_size)
                    .line_height(relative(1.6))
                    .whitespace_nowrap()
                    .child(preview_code(cx)),
            );
        div()
            .w(size(theme::APPEARANCE_PREVIEW_WIDTH))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .child(caption("PREVIEW"))
            .child(
                div()
                    .id("appearance-preview")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .rounded(size(theme::RADIUS_CARD))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .bg(color(theme::BACKGROUND))
                    .overflow_hidden()
                    .child(tabs)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .p(size(theme::SPACE_14))
                            .flex()
                            .flex_col()
                            .gap(size(theme::SPACE_12))
                            .child(
                                div()
                                    .self_end()
                                    .max_w(relative(0.84))
                                    .py(size(theme::SPACE_8))
                                    .px(size(theme::SPACE_10))
                                    .rounded(size(theme::RADIUS_CARD))
                                    .bg(color(theme::ELEVATED))
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .child("Add a refund endpoint to orders."),
                            )
                            .child("I\u{2019}ll add the route and a handler, then run the tests.")
                            .child(edit),
                    )
                    .child(
                        bar()
                            .px(size(theme::SPACE_10))
                            .gap(size(theme::SPACE_12))
                            .border_t_1()
                            .bg(color(theme::PANEL))
                            .text_size(theme::text(theme::TEXT_SM))
                            .child(
                                div()
                                    .flex_1()
                                    .font_family(mono)
                                    .text_size(theme::code(theme::TEXT_SM))
                                    .child("agent/refund"),
                            )
                            .child(self.appearance.theme.name()),
                    )
                    .aria_label(self.appearance.theme.name())
                    .test_support(),
            )
    }
}

fn preview_code(cx: &Context<Shell>) -> StyledText {
    let highlight = &cx.theme().highlight_theme;
    let mut text = String::new();
    let mut styles: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for (part, name) in CODE {
        let from = text.len();
        text.push_str(part);
        if let Some(style) = highlight.style(name) {
            styles.push((from..text.len(), style));
        }
    }
    StyledText::new(text).with_highlights(styles)
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, WindowHandle};

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::user_text;

    fn open_page(cx: &mut TestAppContext) -> Opened {
        let o = open_proj(cx, |p| write(p, "a.rs", "fn main() {}\n"));
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-appearance");
        o
    }

    fn saved(o: &Opened) -> serde_json::Value {
        serde_json::from_str::<serde_json::Value>(&user_text(o)).unwrap()["appearance"].clone()
    }

    fn bounds(
        cx: &mut TestAppContext,
        window: WindowHandle<gpui_kit::base::Root>,
        id: &str,
    ) -> gpui_kit::Bounds<Pixels> {
        let id = SharedString::from(id.to_owned());
        with(cx, window, |w, _| w.find(id).bounds())
    }

    #[gpui_kit::test]
    fn a_card_or_a_chip_changes_and_saves_the_theme(cx: &mut TestAppContext) {
        let o = open_page(cx);
        for theme in ColorTheme::ALL {
            let id = format!("appearance-theme-{}", theme.name());
            assert!(present(cx, o.window, &id), "{id}");
        }
        assert_eq!(
            label(cx, o.window, "appearance-preview"),
            "One Dark Pro Mix"
        );
        let before = bounds(cx, o.window, "appearance-theme-Nord");
        click(cx, o.window, "appearance-theme-Nord");
        assert_eq!(saved(&o), serde_json::json!({ "theme": "Nord" }));
        assert_eq!(color(theme::BACKGROUND), rgb(0x2e3440));
        assert_eq!(label(cx, o.window, "appearance-preview"), "Nord");
        let after = bounds(cx, o.window, "appearance-theme-Nord");
        assert_eq!(before, after, "the outline moves nothing");
        assert!(present(cx, o.window, "status-saved"));

        click(cx, o.window, "appearance-theme-One Dark Pro Flat");
        assert_eq!(saved(&o)["theme"], "One Dark Pro Flat");
        assert_eq!(color(theme::PANEL), rgb(0x282c34));
    }

    #[gpui_kit::test]
    fn the_switches_are_saved_and_flip(cx: &mut TestAppContext) {
        let o = open_page(cx);
        for (i, key) in ["vivid", "bold", "italic"].into_iter().enumerate() {
            let id = format!("appearance-switch-{i}");
            assert_eq!(label(cx, o.window, &id), "On");
            click(cx, o.window, &id);
            assert_eq!(label(cx, o.window, &id), "Off");
            assert_eq!(saved(&o)[key], false);
        }
    }

    #[gpui_kit::test]
    fn the_preview_is_as_wide_as_in_the_design(cx: &mut TestAppContext) {
        let o = open_page(cx);
        let preview = bounds(cx, o.window, "appearance-preview");
        assert_eq!(preview.size.width, px(theme::APPEARANCE_PREVIEW_WIDTH));
        let highlight = cx.update(|cx| cx.theme().highlight_theme.clone());
        for (part, name) in CODE.iter().filter(|c| !c.1.is_empty()) {
            assert!(highlight.style(name).is_some(), "{part}: {name}");
        }
    }
}
