//! The Appearance page of Settings (`016`, `SettingsAppearance.dc.html`):
//! the themes, how code is coloured, fonts, layout, and a preview. A choice
//! is saved in the user's settings at once and draws the whole window, the
//! preview with it.

use std::ops::Range;

use coris_settings::{ChatWidth, ColorTheme, Density, FontUse, ReduceMotion};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, BoxShadow, ClickEvent, Context, Div, Entity, FontWeight,
    HighlightStyle, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, StyledText, Task,
    TestSupportExt as _, Window, canvas, div, point, px, relative, rgb,
};
use serde_json::Value;

use crate::general_view::{arrow, row_hint, segments, setting_row, stepper, switch};
use crate::icons::{Codicon, codicon};
use crate::keymap_view::scope_line;
use crate::select_menu::{self, Choices, Opener, Row, SelectEvent, SelectMenu};
use crate::settings_view::{SettingsSection, section_head};
use crate::theme::{self, color, size};
use crate::theme_picker::CodeStyle;
use crate::widgets::{Fonts, InstalledFonts, chip as plain_chip, system_motion};
use crate::{CenterTab, Shell, themes};

/// The cards: a theme, its short name and what sets it apart. The other
/// themes are chips.
const CARDS: [(ColorTheme, &str, &str); 5] = [
    (ColorTheme::OneDarkPro, "One Dark Pro", "Lighter icon bar"),
    (ColorTheme::OneDarkProFlat, "Flat", "No panel tint"),
    (ColorTheme::OneDarkProDarker, "Darker", "Deeper tones"),
    (ColorTheme::OneDarkProMix, "Mix", "Default"),
    (ColorTheme::OneDarkProNightFlat, "Night Flat", "Near black"),
];

/// The chips that open a menu: of this page, and the project formatter of
/// General.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Select {
    InterfaceFont,
    CodeFont,
    ChatWidth,
    ReduceMotion,
    ProjectFormatter,
}

impl Select {
    const fn font(font: FontUse) -> Self {
        match font {
            FontUse::Interface => Self::InterfaceFont,
            FontUse::Code => Self::CodeFont,
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::InterfaceFont => "appearance-ui-font",
            Self::CodeFont => "appearance-code-font",
            Self::ChatWidth => "appearance-chat-width",
            Self::ReduceMotion => "appearance-reduce-motion",
            Self::ProjectFormatter => "general-project-formatter",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::InterfaceFont => "Interface font",
            Self::CodeFont => "Code font",
            Self::ChatWidth => "Chat column width",
            Self::ReduceMotion => "Reduce motion",
            Self::ProjectFormatter => "Project formatter",
        }
    }

    /// The page it is on.
    fn section(self) -> SettingsSection {
        match self {
            Self::ProjectFormatter => SettingsSection::General,
            _ => SettingsSection::Appearance,
        }
    }
}

const MOTIONS: [(ReduceMotion, &str); 3] = [
    (ReduceMotion::System, "System"),
    (ReduceMotion::On, "On"),
    (ReduceMotion::Off, "Off"),
];

/// The menus of the page: one is open at a time.
pub(crate) struct Selects {
    chips: [Opener; 5],
    pub(crate) open: Option<(Select, Entity<SelectMenu>)>,
    /// Reading the installed fonts.
    fonts: Option<Task<()>>,
}

impl Selects {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            chips: std::array::from_fn(|_| Opener::new(cx)),
            open: None,
            fonts: None,
        }
    }

    pub(crate) fn chip(&self, which: Select) -> &Opener {
        &self.chips[which as usize]
    }
}

fn width_name(width: ChatWidth) -> String {
    let px = width.px();
    px.map_or_else(|| "Full width".into(), |px| format!("{px} px"))
}

/// A caption over a card of rows.
fn section(text: &'static str, rows: impl IntoIterator<Item = AnyElement>) -> Div {
    div().child(caption(text)).child(
        div()
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::PANEL))
            .overflow_hidden()
            .children(rows),
    )
}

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
                "Theme, code colors, fonts and density. Changes apply immediately; the preview on the right uses your settings.",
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
                            .child(self.code_switches(cx))
                            .child(self.fonts_section(cx))
                            .child(self.layout_section(cx)),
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

    /// Saves `value` as `appearance.<key>`.
    fn write_appearance(
        &mut self,
        key: &str,
        label: &str,
        value: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.write_user_setting(&format!("appearance.{key}"), label, value, window, cx);
    }

    fn fonts_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let now = &self.appearance;
        let sizes = [
            (
                FontUse::Interface,
                "Menus, lists, chat text",
                &now.interface_font,
                now.interface_font_size,
                "appearance-ui-size",
                "interface_font_size",
            ),
            (
                FontUse::Code,
                "Editor, terminal, diffs, paths",
                &now.code_font,
                now.code_font_size,
                "appearance-code-size",
                "code_font_size",
            ),
        ];
        let mut rows = Vec::new();
        for (font, hint, chosen, px, id, key) in sizes {
            let which = Select::font(font);
            let name = SharedString::from(format!("{} size", which.label()));
            let write = {
                let name = name.clone();
                move |this: &mut Self, px: u16, window: &mut Window, cx: &mut Context<Self>| {
                    this.write_appearance(key, &name, px.into(), window, cx)
                }
            };
            rows.push(
                setting_row(
                    format!("{}-row", which.id()),
                    rows.is_empty(),
                    div().child(which.label()),
                    row_hint(hint),
                )
                .child(self.font_chip(font, chosen.as_deref(), cx))
                .child(stepper(id, &name, px, Some(write), cx))
                .test_support()
                .into_any_element(),
            );
        }
        let on = now.ligatures;
        let label = "Ligatures in code";
        let ligatures = setting_row(
            "appearance-ligatures-row".into(),
            false,
            div().child(label),
            row_hint("Draw -> and != as single glyphs"),
        )
        .child(
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(if on { "On" } else { "Off" }),
        )
        .child(
            switch("appearance-ligatures".into(), on)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.write_appearance("ligatures", label, (!on).into(), window, cx)
                }))
                .test_support(),
        );
        rows.push(ligatures.test_support().into_any_element());
        section("FONTS", rows)
    }

    fn layout_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let now = &self.appearance;
        let (chosen, hint) = match now.density {
            Density::Comfortable => (0, "Rows 26 px, tabs 36 px"),
            Density::Compact => (1, "Rows 22 px, tabs 30 px"),
        };
        let pick = |this: &mut Self, at: usize, window: &mut Window, cx: &mut Context<Self>| {
            let density = ["comfortable", "compact"][at];
            this.write_appearance("density", "Density", density.into(), window, cx)
        };
        let labels = ["Comfortable", "Compact"];
        let density = setting_row(
            "appearance-density-row".into(),
            true,
            div().child("Density"),
            row_hint(hint),
        )
        .aria_label(hint)
        .child(segments(
            "appearance-density",
            &labels,
            chosen,
            Some(pick),
            cx,
        ));

        let motion = MOTIONS.iter().find(|m| m.0 == now.reduce_motion);
        let menus = [
            (
                Select::ChatWidth,
                "Maximum width of messages in the center",
                width_name(now.chat_width),
            ),
            (
                Select::ReduceMotion,
                "Follows the system setting unless changed here",
                motion.map_or("", |m| m.1).to_owned(),
            ),
        ]
        .map(|(which, hint, value)| {
            setting_row(
                format!("{}-row", which.id()),
                false,
                div().child(which.label()),
                row_hint(hint),
            )
            .child(self.select_chip(which, value, None, cx))
        });
        let rows = [density].into_iter().chain(menus);
        section(
            "LAYOUT",
            rows.map(|row| row.test_support().into_any_element()),
        )
    }

    /// The chip names the font the settings do, with a warning when it is not
    /// installed; without one, the font in use.
    fn font_chip(&self, font: FontUse, chosen: Option<&str>, cx: &mut Context<Self>) -> AnyElement {
        let used = font.in_use(chosen, &cx.global::<InstalledFonts>().names);
        let name = chosen.unwrap_or(&used.name).to_owned();
        let warning = used
            .missing
            .then(|| format!("{name} is not installed. Using {}.", used.name).into());
        self.select_chip(Select::font(font), name, warning, cx)
    }

    /// A chip that opens the menu of `which`, and remembers where it is for
    /// that.
    pub(crate) fn select_chip(
        &self,
        which: Select,
        value: String,
        warning: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let opener = self.selects.chip(which).clone();
        let open = matches!(&self.selects.open, Some((o, _)) if *o == which);
        let chip = plain_chip()
            .id(which.id())
            .track_focus(&opener.focus)
            .h(theme::room(theme::FIELD_HEIGHT, theme::TEXT_SM))
            .px(size(theme::SPACE_10))
            .rounded(size(theme::RADIUS_BUTTON))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .when(open, |c| c.border_color(color(theme::PRIMARY)))
            .focus_visible(|c| c.border_color(color(theme::PRIMARY)))
            .cursor_pointer()
            .role(Role::ComboBox)
            .aria_label(value.clone())
            .when_some(warning, |c, text| {
                c.child(codicon(
                    Codicon::Warning,
                    theme::SELECT_TICK,
                    theme::WARNING,
                ))
                .aria_description(text.clone())
                .tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
            })
            .child(
                div()
                    .max_w(theme::column(theme::APPEARANCE_FONT_NAME))
                    .truncate()
                    .child(value),
            )
            .child(arrow())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.open_select(which, window, cx)
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "down" && !event.keystroke.modifiers.modified() {
                    this.open_select(which, window, cx);
                    cx.stop_propagation();
                }
            }))
            .test_support();
        div()
            .relative()
            .flex_shrink_0()
            .child(chip)
            .child(
                canvas(move |bounds, _, _| opener.at.set(bounds), |_, _, _, _| ())
                    .absolute()
                    .inset_0(),
            )
            .into_any_element()
    }

    pub(crate) fn open_select(
        &mut self,
        which: Select,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_top_dropdowns(window, cx);
        let now = &self.appearance;
        let choices = match which {
            Select::InterfaceFont => Choices::Fonts(FontUse::Interface, now.interface_font.clone()),
            Select::CodeFont => Choices::Fonts(FontUse::Code, now.code_font.clone()),
            Select::ChatWidth => {
                let row = |width: ChatWidth| {
                    let note = (width == ChatWidth::default()).then_some("Default");
                    Row::new(width_name(width), note, width == now.chat_width)
                };
                Choices::Fixed(ChatWidth::ALL.map(row).into())
            }
            Select::ReduceMotion => {
                let system = match system_motion(now.reduce_motion, cx) {
                    Some(true) => Some("Currently on"),
                    Some(false) => Some("Currently off"),
                    None => None,
                };
                let row = |(motion, name): (ReduceMotion, &'static str)| {
                    let note = system.filter(|_| motion == ReduceMotion::System);
                    Row::new(name, note, motion == now.reduce_motion)
                };
                Choices::Fixed(MOTIONS.map(row).into())
            }
            Select::ProjectFormatter => Choices::Fixed(self.formatter_choices()),
        };
        let menu = cx.new(|cx| SelectMenu::new(which.label(), choices, window, cx));
        cx.subscribe_in(&menu, window, move |this, _, event, window, cx| {
            if let SelectEvent::Choose(at, name) = event {
                this.choose_select(which, *at, name, window, cx);
            }
            this.close_select(window, cx);
        })
        .detach();
        self.selects.open = Some((which, menu));
        cx.notify();
    }

    fn choose_select(
        &mut self,
        which: Select,
        at: usize,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (key, value) = match which {
            Select::InterfaceFont => ("interface_font", name.into()),
            Select::CodeFont => ("code_font", name.into()),
            Select::ChatWidth => ("chat_width", ChatWidth::ALL[at].into()),
            Select::ReduceMotion => ("reduce_motion", MOTIONS[at].1.to_lowercase().into()),
            Select::ProjectFormatter => return self.choose_formatter(at, window, cx),
        };
        self.write_appearance(key, which.label(), value, window, cx);
    }

    /// Closes the menu that is open; its chip has the focus again.
    pub(crate) fn close_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((which, _)) = self.selects.open.take() {
            self.selects.chip(which).focus.focus(window, cx);
            cx.notify();
        }
    }

    /// The open menu, over the window. It closes when the page is left.
    pub(crate) fn select_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (which, menu) = self.selects.open.as_ref()?;
        let shown = self.center == CenterTab::Settings && self.settings_section == which.section();
        if !shown {
            self.selects.open = None;
            cx.defer_in(window, |this, window, cx| this.focus.focus(window, cx));
            return None;
        }
        Some(select_menu::overlay(
            menu,
            self.selects.chip(*which).at.get(),
        ))
    }

    /// Reads the installed fonts again: one may have come since the start,
    /// and it is in use at once when the settings name it.
    pub(crate) fn read_fonts(&mut self, cx: &mut Context<Self>) {
        let read = InstalledFonts::read(cx);
        self.selects.fonts = Some(cx.spawn(async move |this, cx| {
            let fonts = read.await;
            this.update(cx, |this, cx| this.fonts_read(fonts, cx)).ok();
        }));
    }

    pub(crate) fn fonts_read(&mut self, fonts: InstalledFonts, cx: &mut Context<Self>) {
        cx.set_global(fonts);
        // A preview of a theme is left alone; closing it does the same.
        let same = Fonts::of(&self.appearance, cx) == *cx.global::<Fonts>();
        if !same && self.theme_picker.is_none() {
            crate::apply_theme(&self.appearance, cx);
        }
        cx.notify();
    }

    /// A small window: a chat with an edit. Its colours are the window's own.
    fn appearance_preview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mono = Fonts::mono(cx);
        let bar = || {
            div()
                .h(theme::height(theme::TAB_BAR_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .border_color(color(theme::BORDER))
        };
        let tabs = bar()
            .id("appearance-preview-tabs")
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
            )
            .test_support();
        let edit = div()
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .overflow_hidden()
            .child(
                bar()
                    .id("appearance-preview-edit")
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
                            .id("appearance-preview-path")
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child("src/routes/orders.rs")
                            .test_support(),
                    )
                    .test_support(),
            )
            .child(
                div()
                    .py(size(theme::SPACE_8))
                    .px(size(theme::SPACE_10))
                    .bg(color(theme::SUNKEN))
                    .font_family(mono.clone())
                    .font_features(theme::ligatures())
                    .text_size(theme::code(theme::TEXT_BASE))
                    .line_height(relative(1.6))
                    .whitespace_nowrap()
                    .child(
                        div()
                            .id("appearance-preview-code")
                            .child(preview_code(cx))
                            .test_support(),
                    ),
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
                                    .id("appearance-preview-message")
                                    .self_end()
                                    .max_w(relative(0.84))
                                    .py(size(theme::SPACE_8))
                                    .px(size(theme::SPACE_10))
                                    .rounded(size(theme::RADIUS_CARD))
                                    .bg(color(theme::ELEVATED))
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .child("Add a refund endpoint to orders.")
                                    .test_support(),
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
    use gpui_kit::{ListOffset, Pixels, TestAppContext, WindowHandle};

    use super::*;
    use crate::agent_sessions::window_tests::git;
    use crate::edit_commands::tests::{act, press};
    use crate::files::tests::{Opened, open_proj, right_click, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::user_text;

    pub(crate) fn open_page(cx: &mut TestAppContext) -> Opened {
        let o = open_proj(cx, |p| write(p, "a.rs", "fn main() {}\n"));
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-appearance");
        o
    }

    pub(crate) fn saved(o: &Opened) -> serde_json::Value {
        serde_json::from_str::<serde_json::Value>(&user_text(o)).unwrap()["appearance"].clone()
    }

    pub(crate) fn bounds(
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

    /// Fonts found when the page opened, those with "Mono" or "Code" in the
    /// name for code. A test has none.
    pub(crate) fn install(cx: &mut TestAppContext, names: &[&str]) {
        let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
        let fixed = names
            .iter()
            .filter(|n| n.contains("Mono") || n.contains("Code"));
        let fixed = Some(fixed.cloned().collect());
        cx.update(|cx| cx.set_global(InstalledFonts { names, fixed }));
        cx.run_until_parked();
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
        install(cx, &["Inter", "JetBrains Mono", "Noto Sans"]);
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

        install(cx, &["Fira Code"]);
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

    /// `016` US2.1 to US2.4.
    #[gpui_kit::test]
    fn fonts_and_layout_are_saved_by_their_controls(cx: &mut TestAppContext) {
        let o = open_page(cx);
        let rows = [
            "appearance-ui-font-row",
            "appearance-code-font-row",
            "appearance-ligatures-row",
            "appearance-density-row",
            "appearance-chat-width-row",
            "appearance-reduce-motion-row",
        ];
        assert_eq!(heights(cx, &o, &rows), [44.; 6]);
        for (id, key) in [
            ("appearance-ui-size", "interface_font_size"),
            ("appearance-code-size", "code_font_size"),
        ] {
            let (less, more) = (format!("{id}-decrease"), format!("{id}-increase"));
            click(cx, o.window, &more);
            assert_eq!(saved(&o)[key], 14);
            assert_eq!(label(cx, o.window, id), "14");
            for (step, end) in [(&more, 18), (&less, 11)] {
                for _ in 0..9 {
                    click(cx, o.window, step);
                }
                assert_eq!(saved(&o)[key], end, "it stops there");
                assert_eq!(label(cx, o.window, id), end.to_string());
            }
            look(cx, &o, serde_json::json!({}));
        }
        assert_eq!(label(cx, o.window, "appearance-ligatures"), "On");
        click(cx, o.window, "appearance-ligatures");
        assert_eq!(label(cx, o.window, "appearance-ligatures"), "Off");
        assert_eq!(saved(&o)["ligatures"], false);

        let hint = |cx: &mut TestAppContext| label(cx, o.window, "appearance-density-row");
        assert_eq!(hint(cx), "Rows 26 px, tabs 36 px");
        click(cx, o.window, "appearance-density-1");
        assert_eq!(saved(&o)["density"], "compact");
        assert_eq!(hint(cx), "Rows 22 px, tabs 30 px");
        click(cx, o.window, "appearance-density-0");
        assert_eq!(saved(&o)["density"], "comfortable");
        assert_eq!(hint(cx), "Rows 26 px, tabs 36 px");
        assert!(present(cx, o.window, "status-saved"));
    }

    /// SC-003: the preview is drawn with what the page chooses.
    #[gpui_kit::test]
    fn the_preview_follows_fonts_and_layout(cx: &mut TestAppContext) {
        let o = open_page(cx);
        let ids = [
            "appearance-preview-message",
            "appearance-preview-code",
            "appearance-preview-path",
            "appearance-preview-tabs",
            "appearance-preview-edit",
        ];
        let line = |size: f32| (size * std::f32::consts::GOLDEN_RATIO).round();
        // The message has 8 above and below; the code eight lines.
        let expected = |ui: f32, code: f32, bar: f32| {
            [
                line(ui) + 16.,
                (code * 1.6).round() * 8.,
                line(code - 1.),
                bar,
                bar,
            ]
        };
        let check = |cx: &mut TestAppContext, ui, code, bar| {
            let drawn = heights(cx, &o, &ids);
            for ((id, is), wanted) in ids.iter().zip(drawn).zip(expected(ui, code, bar)) {
                assert!((is - wanted).abs() <= 1.5, "{id}: {is}, not {wanted}");
            }
        };
        check(cx, 13., 13., 36.);
        click(cx, o.window, "appearance-ui-size-increase");
        check(cx, 14., 13., 36.);
        click(cx, o.window, "appearance-code-size-increase");
        click(cx, o.window, "appearance-code-size-increase");
        check(cx, 14., 15., 36.);
        click(cx, o.window, "appearance-density-1");
        check(cx, 14., 15., 30.);
        click(cx, o.window, "appearance-ligatures");
        let off = gpui_kit::FontFeatures::disable_ligatures();
        assert_eq!(with(cx, o.window, |_, _| theme::ligatures()), off);
    }

    /// `016` US3.6: a test has no system to ask, which counts as off.
    #[gpui_kit::test]
    fn reduce_motion_is_put_in_use(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", ""));
        let reduced = |cx: &mut TestAppContext| cx.update(|cx| cx.reduce_motion());
        assert!(!reduced(cx));
        for (choice, wanted) in [
            ("on", true),
            ("system", false),
            ("on", true),
            ("off", false),
        ] {
            look(cx, &o, serde_json::json!({ "reduce_motion": choice }));
            assert_eq!(reduced(cx), wanted, "{choice}");
        }
    }

    /// The heights of a row of the sessions and of the right icon bar, and of
    /// a line of the file in front.
    fn drawn(cx: &mut TestAppContext, o: &Opened) -> [f32; 3] {
        let editors = cx.update(|cx| o.shell.read(cx).editors.clone());
        let [row, bar] = ["session-group-0", "right-icon-bar"]
            .map(|id| bounds(cx, o.window, id).size.height.as_f32());
        let line = cx.update(|cx| {
            let id = o.shell.read(cx).active_doc().unwrap();
            let state = editors.read(cx).doc(id).unwrap().state.clone();
            state.read(cx).line_height().unwrap().as_f32()
        });
        [row, bar, line]
    }

    /// The independent test of `016` US3, then the same file read by a new
    /// window.
    #[gpui_kit::test]
    fn compact_and_a_code_size_apply_everywhere_and_stay(cx: &mut TestAppContext) {
        let o = open_page(cx);
        click(cx, o.window, "appearance-density-1");
        click(cx, o.window, "appearance-code-size-increase");
        click(cx, o.window, "appearance-code-size-increase");
        assert_eq!(
            saved(&o),
            serde_json::json!({ "density": "compact", "code_font_size": 15 })
        );
        crate::edit_commands::tests::open(cx, &o, "a.rs");
        // A line is one and a half times the text.
        assert_eq!(drawn(cx, &o), [22., 30., (15.0_f32 * 1.5).round()]);
        crate::terminals::tests::open_terminal(cx, o.window);
        let pane = crate::terminals::tests::pane(cx, &o);
        with(cx, o.window, |_, _| ());
        let cell = cx.update(|cx| pane.read(cx).terminal.size().cell_height);
        assert!(cell > theme::LINE_HEIGHT_CODE as u16, "{cell}");

        // As after a restart: nothing is in use but what the file says.
        cx.update(|cx| crate::apply_theme(&Default::default(), cx));
        let again = second(cx, &o);
        crate::edit_commands::tests::open(cx, &again, "a.rs");
        assert_eq!(drawn(cx, &again), [22., 30., (15.0_f32 * 1.5).round()]);
    }

    /// Another window over the same folder and the same settings.
    fn second(cx: &mut TestAppContext, o: &Opened) -> Opened {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("proj"), "a.rs", "fn main() {}\n");
        let (window, shell) = crate::tests::open_second(
            cx,
            &o.shell,
            coris_workspace::Workspace::single(dir.path().join("proj")),
            &o.dir.path().join("user"),
        );
        Opened { window, shell, dir }
    }

    /// SC-004: both windows are drawn with a change in the first frame after
    /// it; and a change of the file by hand applies.
    #[gpui_kit::test]
    fn every_window_follows_in_its_next_frame(cx: &mut TestAppContext) {
        let first = open_page(cx);
        let other = second(cx, &first);
        let row = |cx: &mut TestAppContext, o: &Opened| heights(cx, o, &["session-group-0"])[0];
        assert_eq!([row(cx, &first), row(cx, &other)], [26.; 2]);
        // No task runs between the click and the frames.
        with(cx, first.window, |w, cx| {
            w.click("appearance-density-1", cx)
        });
        assert_eq!([row(cx, &first), row(cx, &other)], [22.; 2]);
        cx.run_until_parked();

        look(cx, &first, serde_json::json!({ "interface_font_size": 18 }));
        assert_eq!([row(cx, &first), row(cx, &other)], [26.; 2]);
        assert_eq!(label(cx, first.window, "appearance-ui-size"), "18");
        let text = cx.update(|cx| cx.theme().font_size);
        assert_eq!(text, px(18.));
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
