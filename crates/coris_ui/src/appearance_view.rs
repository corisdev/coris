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
                        .line_height(theme::line(16., theme::TEXT_SM))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .truncate()
                        .child(label),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_XS))
                        .line_height(theme::line(14., theme::TEXT_XS))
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
        .h(theme::room(theme::APPEARANCE_CHIP_HEIGHT, theme::TEXT_SM))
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
                            .line_height(theme::line(16., theme::TEXT_SM))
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
                .h(theme::height(theme::TAB_BAR_HEIGHT))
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
pub(crate) mod tests {
    use coris_project::FsEvent;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{ListOffset, TestAppContext, WindowHandle};

    use super::*;
    use crate::agent_sessions::window_tests::git;
    use crate::edit_commands::tests::{act, press};
    use crate::files::tests::{Opened, open_proj, right_click, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::user_text;
    use crate::widgets::InstalledFonts;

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

    /// Writes `appearance` in the user's file, as by hand.
    pub(crate) fn look(cx: &mut TestAppContext, o: &Opened, appearance: serde_json::Value) {
        let user = o.dir.path().join("user");
        let text = serde_json::json!({ "appearance": appearance }).to_string();
        write(&user, "settings.json", &text);
        crate::tests::deliver(cx, o.window, &o.shell, FsEvent::DirChanged(user));
    }

    fn heights(cx: &mut TestAppContext, o: &Opened, ids: &[&str]) -> Vec<f32> {
        let height = |id: &&str| bounds(cx, o.window, id).size.height.as_f32();
        ids.iter().map(height).collect()
    }

    fn repo(cx: &mut TestAppContext, lines: usize) -> Opened {
        open_proj(cx, |proj| {
            write(proj, "a.rs", "fn main() {}\n");
            git(proj, &["init", "-q", "-b", "main"]);
            git(proj, &["add", "."]);
            git(proj, &["commit", "-q", "-m", "init"]);
            let text: String = (0..lines).map(|n| format!("line {n}\n")).collect();
            write(proj, "a.rs", &text);
        })
    }

    /// `016` US3.3: the parts of the table follow the density, a tree row and
    /// the status bar do not.
    #[gpui_kit::test]
    fn compact_makes_tabs_and_rows_lower(cx: &mut TestAppContext) {
        let o = repo(cx, 1);
        // A tab is as high as its bar less the border.
        let ids = [
            "center-tab-Graph",
            "session-group-0",
            "graph-row-0",
            "right-icon-bar",
            "files-root-proj",
            "status-bar",
        ];
        // The title has no name; the tree starts where it ends.
        let title = |cx: &mut TestAppContext| {
            let tree = bounds(cx, o.window, "files-root-proj").origin.y;
            (tree - bounds(cx, o.window, "right-sidebar").origin.y).as_f32()
        };
        let terminal = |cx: &mut TestAppContext| {
            crate::terminals::tests::open_terminal(cx, o.window);
            let bar = heights(cx, &o, &["terminal-bar"])[0];
            click(cx, o.window, "center-tab-Graph");
            bar
        };
        let comfortable = [35., 26., 28., 36., 22., 26.];
        assert_eq!(terminal(cx), 30.);
        assert_eq!(heights(cx, &o, &ids), comfortable);
        assert_eq!(title(cx), 35.);
        look(cx, &o, serde_json::json!({ "density": "compact" }));
        assert_eq!(heights(cx, &o, &ids), [29., 22., 24., 30., 22., 26.]);
        assert_eq!(terminal(cx), 26.);
        assert_eq!(title(cx), 30.);
        look(cx, &o, serde_json::json!({}));
        assert_eq!(heights(cx, &o, &ids), comfortable);
    }

    /// `016` US3.3: a box of one line holds its text at 18, for either font.
    #[gpui_kit::test]
    fn large_text_has_room(cx: &mut TestAppContext) {
        let o = repo(cx, 1);
        click(cx, o.window, "center-tab-Graph");
        for size in ["interface_font_size", "code_font_size"] {
            look(
                cx,
                &o,
                serde_json::json!({ size: 18, "density": "compact" }),
            );
            let ids = ["files-root-proj", "session-group-0", "graph-row-0"];
            assert_eq!(heights(cx, &o, &ids), [26., 26., 26.], "{size}");
        }
        assert!(
            cx.update(|cx| cx.theme().mono_font_size) == px(18.),
            "the library's code too"
        );
        let both = serde_json::json!({ "interface_font_size": 18, "code_font_size": 18 });
        look(cx, &o, both);
        right_click(cx, o.window, "files-root-proj");
        let menu = heights(cx, &o, &["files-menu-new-file"])[0];
        assert!(menu >= 26., "{menu}");
        press(cx, &o, "escape");
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-agents");
        let chip = heights(cx, &o, &["adapters-check"])[0];
        assert!(chip >= 16. + 8., "{chip}");
        click(cx, o.window, "settings-nav-general");
        let row = heights(cx, &o, &["general-row-wrap"])[0];
        assert!(row >= 18. * 1.6 + 17. * 1.6, "two lines: {row}");
    }

    /// `016` R12: a font that is not installed leaves the default in use, and
    /// without that one the system's.
    #[gpui_kit::test]
    fn the_fonts_in_use_are_chosen_from_the_installed_ones(cx: &mut TestAppContext) {
        let o = repo(cx, 1);
        let fonts = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let used = cx.global::<Fonts>();
                (used.ui.to_string(), used.mono.to_string())
            })
        };
        let system = (
            theme::UI_FONT_FALLBACK.to_owned(),
            theme::MONO_FONT_FALLBACK.to_owned(),
        );
        assert_eq!(fonts(cx), system, "a test has no fonts");
        let installed = ["Inter", "JetBrains Mono", "Noto Sans"].map(str::to_owned);
        cx.update(|cx| cx.set_global(InstalledFonts(installed.into())));
        look(
            cx,
            &o,
            serde_json::json!({ "interface_font": "Noto Sans", "code_font": "Berkeley Mono" }),
        );
        let used = ("Noto Sans".to_owned(), "JetBrains Mono".to_owned());
        assert_eq!(fonts(cx), used);
        let library = cx.update(|cx| {
            let theme = cx.theme();
            let (ui, mono) = (&theme.font_family, &theme.mono_font_family);
            (ui.to_string(), mono.to_string())
        });
        assert_eq!(library, used, "the library's parts too");
        look(
            cx,
            &o,
            serde_json::json!({ "interface_font": "System UI", "code_font": "System monospace" }),
        );
        assert_eq!(fonts(cx), system);
    }

    /// `016` R10: what keeps its rows' heights measures them again when the
    /// text may wrap elsewhere, from where it was read, and not for a colour.
    #[gpui_kit::test]
    fn a_long_view_is_measured_again_only_for_text(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            git(proj, &["init", "-q", "-b", "main"]);
            for _ in 0..120 {
                git(proj, &["commit", "-q", "--allow-empty", "-m", "a commit"]);
            }
        });
        click(cx, o.window, "center-tab-Graph");
        let list = cx.update(|cx| o.shell.read(cx).graph.read(cx).list.clone());
        // Reading to the end and back measures every row.
        let last = list.item_count() - 1;
        let read = |cx: &mut TestAppContext, at: usize| {
            list.scroll_to(ListOffset {
                item_ix: at,
                offset_in_item: px(0.),
            });
            with(cx, o.window, |_, _| ());
        };
        let read_all = |cx: &mut TestAppContext| {
            for at in (0..last).step_by(20).chain([30]) {
                read(cx, at);
            }
        };
        let measured = || list.bounds_for_item(last - 5).is_some();
        read_all(cx);
        assert!(measured());

        act(cx, &o, |shell, window, cx| {
            shell.open_theme_picker(window, cx)
        });
        let was = color(theme::BACKGROUND);
        press(cx, &o, "down");
        assert_ne!(color(theme::BACKGROUND), was, "a preview");
        assert!(measured(), "colours measure nothing");
        press(cx, &o, "escape");
        look(
            cx,
            &o,
            serde_json::json!({ "theme": "Nord", "bold": false }),
        );
        assert!(measured());

        cx.update(|cx| cx.set_global(InstalledFonts(vec!["Fira Code".into()])));
        for change in [
            serde_json::json!({ "code_font": "Fira Code" }),
            serde_json::json!({ "code_font_size": 15 }),
            serde_json::json!({ "interface_font_size": 15 }),
            serde_json::json!({ "ligatures": false }),
            serde_json::json!({ "density": "compact" }),
            serde_json::json!({ "chat_width": 640 }),
        ] {
            look(cx, &o, change.clone());
            assert!(!measured(), "{change}");
            assert_eq!(list.logical_scroll_top().item_ix, 30, "{change}");
            read_all(cx);
        }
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
