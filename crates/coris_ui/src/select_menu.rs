//! The select menu of the Appearance page (`016`, `Menus.dc.html`): a few
//! choices under the chip that opened it, the one in use ticked. That of a
//! font also turns into a list of the installed ones, with a search field.
//! It reports a choice; the page saves it.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use coris_settings::{FontNote, FontRow, FontUse};
use gpui_kit::AppContext as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, Bounds, ClickEvent, Context, ElementId, Entity, EventEmitter,
    FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels,
    Render, Role, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, TestSupportExt as _, UniformListScrollHandle, Window, anchored, div, point, px,
    uniform_list,
};

use crate::icons::{Codicon, codicon};
use crate::scrollbars;
use crate::theme::{self, color, size};
use crate::widgets::{InstalledFonts, family_of};

/// A chip that opens a menu: what has the focus again when it closes, and
/// where the chip was last drawn.
#[derive(Clone)]
pub(crate) struct Opener {
    pub focus: FocusHandle,
    pub at: Rc<Cell<Bounds<Pixels>>>,
}

impl Opener {
    pub fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            at: Rc::default(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Row {
    pub name: SharedString,
    pub note: Option<SharedString>,
    pub chosen: bool,
    /// Shown, but it cannot be picked.
    disabled: bool,
    /// The family the name is drawn in.
    font: Option<SharedString>,
}

impl Row {
    pub fn new(
        name: impl Into<SharedString>,
        note: Option<impl Into<SharedString>>,
        chosen: bool,
    ) -> Self {
        Self {
            name: name.into(),
            note: note.map(Into::into),
            chosen,
            disabled: false,
            font: None,
        }
    }

    fn of_font(font: FontUse, row: FontRow) -> Self {
        let missing = row.note == Some(FontNote::NotInstalled);
        Self {
            font: (!missing).then(|| family_of(font, &row.name)),
            name: row.name.into(),
            note: row.note.map(|note| match note {
                FontNote::Default => "Default".into(),
                FontNote::NotInstalled => "Not installed".into(),
            }),
            chosen: row.chosen,
            disabled: missing,
        }
    }
}

pub(crate) enum Choices {
    Fixed(Vec<Row>),
    /// The fonts for a use, with the one the settings name.
    Fonts(FontUse, Option<String>),
}

pub(crate) enum SelectEvent {
    /// The row at this place, with this name.
    Choose(usize, SharedString),
    Close,
}

/// The installed fonts, in place of the short menu.
struct FontList {
    query: Entity<InputState>,
    scroll: UniformListScrollHandle,
    _typed: Subscription,
}

pub(crate) struct SelectMenu {
    label: &'static str,
    choices: Choices,
    list: Option<FontList>,
    /// The row Enter takes; "Choose a font…" is the one after the last.
    at: Option<usize>,
    /// The start of a name typed so far, in the short menu.
    typed: String,
    pub focus: FocusHandle,
    _fonts: Subscription,
}

impl EventEmitter<SelectEvent> for SelectMenu {}

impl SelectMenu {
    pub fn new(
        label: &'static str,
        choices: Choices,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // The page reads them again when it opens; the list may be faster.
        let fonts = cx.observe_global::<InstalledFonts>(|this, cx| {
            if this.list.is_some() {
                this.found(cx);
            }
            cx.notify();
        });
        let mut menu = Self {
            label,
            choices,
            list: None,
            at: None,
            typed: String::new(),
            focus,
            _fonts: fonts,
        };
        menu.at = menu.first(cx);
        menu
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        let (font, chosen) = match &self.choices {
            Choices::Fixed(rows) => return rows.clone(),
            Choices::Fonts(font, chosen) => (*font, chosen.as_deref()),
        };
        let installed = cx.global::<InstalledFonts>();
        let rows = match &self.list {
            None => font.menu(chosen, &installed.names),
            Some(list) => {
                let query = list.query.read(cx).value();
                font.search(chosen, installed.choices(font), &query)
            }
        };
        rows.into_iter().map(|r| Row::of_font(font, r)).collect()
    }

    /// "Choose a font…" follows the rows.
    fn has_more(&self) -> bool {
        self.list.is_none() && matches!(self.choices, Choices::Fonts(..))
    }

    /// The row to start from: the one in use, else the first to pick.
    fn first(&self, cx: &App) -> Option<usize> {
        let rows = self.rows(cx);
        let find = |ok: fn(&Row) -> bool| rows.iter().position(|r| !r.disabled && ok(r));
        find(|r| r.chosen).or_else(|| find(|_| true))
    }

    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let count = rows.len() + usize::from(self.has_more());
        let Some(from) = self.at.filter(|at| *at < count) else {
            return;
        };
        let next = |at: usize| if down { at + 1 } else { at + count - 1 } % count;
        let mut at = next(from);
        while rows.get(at).is_some_and(|r| r.disabled) {
            at = next(at);
        }
        self.at = Some(at);
        self.typed.clear();
        if let Some(list) = &self.list {
            list.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    /// Goes to the first name that starts with what was typed, or with its
    /// last letter when none does.
    fn jump(&mut self, letter: &str, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let letter = letter.to_lowercase();
        for start in [format!("{}{letter}", self.typed), letter] {
            let is = |r: &Row| !r.disabled && r.name.to_lowercase().starts_with(&start);
            if let Some(at) = rows.iter().position(is) {
                self.at = Some(at);
                self.typed = start;
                cx.notify();
                return;
            }
        }
    }

    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.rows(cx).get(at) {
            Some(row) if row.disabled => {}
            Some(row) => cx.emit(SelectEvent::Choose(at, row.name.clone())),
            None if self.has_more() => self.open_list(window, cx),
            None => {}
        }
    }

    pub fn open_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search installed fonts"));
        let typed = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.found(cx);
            }
        });
        query.update(cx, |query, cx| query.focus(window, cx));
        self.list = Some(FontList {
            query,
            scroll: UniformListScrollHandle::new(),
            _typed: typed,
        });
        self.found(cx);
    }

    /// Other rows are listed: Enter takes the first match, or the font in use
    /// while nothing is searched for.
    fn found(&mut self, cx: &mut Context<Self>) {
        let Some(list) = &self.list else {
            return;
        };
        let searching = !list.query.read(cx).value().trim().is_empty();
        let scroll = list.scroll.clone();
        self.at = if searching { Some(0) } else { self.first(cx) };
        scroll.scroll_to_item(self.at.unwrap_or_default(), ScrollStrategy::Center);
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        match stroke.key.as_str() {
            "up" => self.step(false, cx),
            "down" => self.step(true, cx),
            "enter" => {
                if let Some(at) = self.at {
                    self.pick(at, window, cx);
                }
            }
            "escape" if self.list.take().is_some() => {
                self.at = self.first(cx);
                self.focus.focus(window, cx);
                cx.notify();
            }
            "escape" => cx.emit(SelectEvent::Close),
            // The field has them.
            _ if self.list.is_some() => return,
            // The focus stays while the menu is open.
            "tab" => {}
            _ => {
                let of_a_shortcut =
                    stroke.modifiers.control || stroke.modifiers.alt || stroke.modifiers.platform;
                match &stroke.key_char {
                    Some(letter) if !of_a_shortcut => self.jump(letter, cx),
                    _ => return,
                }
            }
        }
        cx.stop_propagation();
    }

    /// The row at `at` with a tick, its name and its note.
    fn row(&self, at: usize, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let tint = |token| if row.disabled { theme::SUBTLE } else { token };
        div()
            .id(ElementId::Name(format!("select-row-{at}").into()))
            .role(Role::MenuItemRadio)
            .h(theme::room(theme::MENU_ITEM_HEIGHT, theme::TEXT_BASE))
            .w_full()
            .flex_shrink_0()
            .pl(size(theme::SPACE_10))
            .pr(size(theme::SPACE_12))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .whitespace_nowrap()
            .when(self.at == Some(at), |r| r.bg(color(theme::BORDER_STRONG)))
            .aria_label(row.name.clone())
            .aria_selected(row.chosen)
            .when_some(row.note.clone(), |r, note| r.aria_description(note))
            .child(
                div()
                    .w(size(theme::SELECT_TICK))
                    .flex_shrink_0()
                    .when(row.chosen, |tick| {
                        tick.child(codicon(Codicon::Check, theme::SELECT_TICK, theme::SUCCESS))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(color(tint(theme::FOREGROUND_BRIGHT)))
                    .when_some(row.font, |name, font| name.font_family(font))
                    .child(row.name),
            )
            .children(row.note.map(|note| {
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(tint(theme::MUTED)))
                    .child(note)
            }))
            .when(!row.disabled, |r| {
                r.cursor_pointer()
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if *over && this.at != Some(at) {
                            this.at = Some(at);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.pick(at, window, cx)
                    }))
            })
            .test_support()
            .into_any_element()
    }

    /// The search field and the fonts, seven high at the most.
    fn list(&self, list: &FontList, cx: &mut Context<Self>) -> AnyElement {
        let count = self.rows(cx).len();
        // Before the fonts are read there is nothing to say yet.
        let read = cx.global::<InstalledFonts>().fixed.is_some();
        let height = theme::room(theme::MENU_ITEM_HEIGHT, theme::TEXT_BASE)
            * count.min(theme::SELECT_ROWS) as f32;
        let rows = uniform_list(
            "select-fonts",
            count,
            cx.processor(|this, range: Range<usize>, _, cx| {
                let rows = this.rows(cx).into_iter().enumerate();
                rows.skip(range.start)
                    .take(range.len())
                    .map(|(at, row)| this.row(at, row, cx))
                    .collect()
            }),
        )
        .track_scroll(&list.scroll)
        .h(height);
        let bar = list.scroll.0.borrow().base_handle.clone();
        div()
            .child(
                div()
                    .pt(size(theme::SELECT_FIELD_TOP))
                    .px(size(theme::SPACE_8))
                    .pb(size(theme::SPACE_6))
                    .child(
                        div()
                            .id("select-search")
                            .h(theme::room(theme::FIELD_HEIGHT, theme::TEXT_TAB))
                            .px(size(theme::SPACE_8))
                            .flex()
                            .items_center()
                            .rounded(size(theme::RADIUS_BUTTON))
                            .border_1()
                            .border_color(color(theme::PRIMARY))
                            .bg(color(theme::SUNKEN))
                            .child(
                                Input::new(&list.query)
                                    .appearance(false)
                                    .px_0()
                                    .text_size(theme::text(theme::TEXT_TAB)),
                            )
                            .test_support(),
                    ),
            )
            .when(count == 0 && read, |list| {
                list.child(
                    div()
                        .id("select-empty")
                        .py(size(theme::SPACE_5))
                        .px(size(theme::SPACE_12))
                        .text_color(color(theme::MUTED))
                        .child("No matching fonts")
                        .test_support(),
                )
            })
            .child(
                div()
                    .relative()
                    .child(rows)
                    .child(scrollbars::top_dropdown(&bar, cx)),
            )
            .into_any_element()
    }
}

impl Render for SelectMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.list {
            Some(list) => self.list(list, cx),
            None => {
                let rows = self.rows(cx);
                let count = rows.len();
                let rows: Vec<AnyElement> = rows
                    .into_iter()
                    .enumerate()
                    .map(|(at, row)| self.row(at, row, cx))
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .children(rows)
                    .when(self.has_more(), |menu| {
                        menu.child(
                            div()
                                .h(px(1.))
                                .my(size(theme::MENU_PADDING))
                                .bg(color(theme::BORDER_STRONG)),
                        )
                        .child(self.row(
                            count,
                            Row::new("Choose a font\u{2026}", None::<SharedString>, false),
                            cx,
                        ))
                    })
                    .into_any_element()
            }
        };
        div()
            .id("select-menu")
            .role(Role::Menu)
            .aria_label(self.label)
            .track_focus(&self.focus)
            .occlude()
            .w(size(theme::SELECT_WIDTH))
            .py(size(theme::MENU_PADDING))
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .text_size(theme::text(theme::TEXT_BASE))
            .capture_key_down(
                cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.on_key(event, window, cx)
                }),
            )
            .child(body)
            .test_support()
    }
}

/// `menu` over the window, below the chip at `chip` or above it when there is
/// no room. A click beside it or a scroll closes it, and a click does nothing
/// else.
pub(crate) fn overlay(menu: &Entity<SelectMenu>, chip: Bounds<Pixels>) -> AnyElement {
    let close = |menu: &Entity<SelectMenu>| {
        let menu = menu.clone();
        move |cx: &mut App| menu.update(cx, |_, cx| cx.emit(SelectEvent::Close))
    };
    let (click, scroll) = (close(menu), close(menu));
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id("select-backdrop")
                .absolute()
                .inset_0()
                .block_mouse_except_scroll()
                .on_any_mouse_down(move |_, _, cx| click(cx))
                .on_scroll(move |_, _, cx| scroll(cx))
                .test_support(),
        )
        .child(
            anchored()
                .attach(chip, Anchor::BottomRight)
                .anchor(Anchor::TopRight)
                .offset(point(px(0.), size(theme::SPACE_4)))
                .child(menu.clone()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{ScrollDelta, TestAppContext};

    use super::*;
    use crate::appearance_view::Select;
    use crate::appearance_view::tests::{bounds, install, look, open_page, saved};
    use crate::edit_commands::tests::{act, press, type_in};
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::user_text;

    const FONTS: [&str; 6] = [
        "Fira Code",
        "Inter",
        "Iosevka Mono",
        "JetBrains Mono",
        "Noto Sans",
        "Zed Mono",
    ];

    fn page(cx: &mut TestAppContext) -> Opened {
        let o = open_page(cx);
        install(cx, &FONTS);
        o
    }

    fn is_open(cx: &mut TestAppContext, o: &Opened) -> bool {
        present(cx, o.window, "select-menu")
    }

    /// The names listed, with their notes, "*" after the one in use and ">"
    /// before the one Enter takes.
    fn rows(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        act(cx, o, |shell, _, cx| {
            let menu = shell.selects.open.as_ref().unwrap().1.read(cx);
            let mut rows = menu.rows(cx);
            if menu.has_more() {
                rows.push(Row::new("Choose\u{2026}", None::<SharedString>, false));
            }
            let rows = rows.into_iter().enumerate().map(|(at, row)| {
                let note = row.note.map(|n| format!(" ({n})")).unwrap_or_default();
                let to = if menu.at == Some(at) { ">" } else { "" };
                let used = if row.chosen { "*" } else { "" };
                format!("{to}{}{note}{used}", row.name)
            });
            rows.collect()
        })
    }

    fn at(cx: &mut TestAppContext, o: &Opened) -> String {
        let rows = rows(cx, o);
        let at = rows.iter().find(|r| r.starts_with('>'));
        at.map(|r| r[1..].to_owned()).unwrap_or_default()
    }

    fn focused(cx: &mut TestAppContext, o: &Opened, which: Select) -> bool {
        act(cx, o, |shell, window, _| {
            shell.selects.chip(which).focus.is_focused(window)
        })
    }

    /// `016` US2.5, US2.6, US2.9: a click opens it, a choice is saved and
    /// closes it.
    #[gpui_kit::test]
    fn a_width_is_chosen_from_the_menu(cx: &mut TestAppContext) {
        let o = page(cx);
        let id = "appearance-chat-width";
        assert_eq!(label(cx, o.window, id), "960 px");
        click(cx, o.window, id);
        assert_eq!(
            rows(cx, &o),
            ["640 px", "760 px", ">960 px (Default)*", "Full width"]
        );
        let (chip, menu) = (
            bounds(cx, o.window, id),
            bounds(cx, o.window, "select-menu"),
        );
        assert_eq!(menu.right(), chip.right());
        assert_eq!(menu.size.width, px(240.));
        let row = bounds(cx, o.window, "select-row-0").size.height;
        assert_eq!(row, px(28.));
        click(cx, o.window, "select-row-3");
        assert_eq!(saved(&o)["chat_width"], "full");
        assert_eq!(label(cx, o.window, id), "Full width");
        assert!(!is_open(cx, &o));
        click(cx, o.window, id);
        click(cx, o.window, "select-row-0");
        assert_eq!(saved(&o)["chat_width"], 640);
    }

    /// `016` US2.10: a test has no system to say what it asks for.
    #[gpui_kit::test]
    fn reduce_motion_says_what_the_system_does_when_it_knows(cx: &mut TestAppContext) {
        let o = page(cx);
        click(cx, o.window, "appearance-reduce-motion");
        assert_eq!(rows(cx, &o), [">System*", "On", "Off"]);
        press(cx, &o, "down");
        press(cx, &o, "enter");
        assert_eq!(saved(&o)["reduce_motion"], "on");
        assert_eq!(label(cx, o.window, "appearance-reduce-motion"), "On");
    }

    #[gpui_kit::test]
    fn the_keys_move_jump_and_close(cx: &mut TestAppContext) {
        let o = page(cx);
        for key in ["enter", "space", "down"] {
            act(cx, &o, |shell, window, cx| {
                shell.open_select(Select::ChatWidth, window, cx);
                shell.close_select(window, cx);
            });
            assert!(focused(cx, &o, Select::ChatWidth) && !is_open(cx, &o));
            press(cx, &o, key);
            assert!(is_open(cx, &o), "{key} opens it");
            press(cx, &o, "escape");
            assert!(!is_open(cx, &o));
            assert!(
                focused(cx, &o, Select::ChatWidth),
                "the chip has the focus again"
            );
        }
        press(cx, &o, "down");
        for (key, there) in [
            ("down", "Full width"),
            ("down", "640 px"),
            ("up", "Full width"),
            ("7", "760 px"),
            ("6", "760 px"),
            ("x", "760 px"),
            ("f", "Full width"),
            ("6", "640 px"),
            ("4", "640 px"),
        ] {
            press(cx, &o, key);
            assert!(at(cx, &o).starts_with(there), "{key}: {}", at(cx, &o));
        }
        assert_eq!(user_text(&o), "", "nothing is saved on the way");
    }

    #[gpui_kit::test]
    fn one_menu_is_open_and_anything_else_closes_it(cx: &mut TestAppContext) {
        let o = page(cx);
        let menu = |cx: &mut TestAppContext| label(cx, o.window, "select-menu");
        click(cx, o.window, "appearance-chat-width");
        assert_eq!(menu(cx), "Chat column width");
        act(cx, &o, |shell, window, cx| {
            shell.open_select(Select::ReduceMotion, window, cx)
        });
        assert_eq!(menu(cx), "Reduce motion");
        // A click beside it only closes it.
        click(cx, o.window, "appearance-theme-Nord");
        assert!(!is_open(cx, &o));
        assert_eq!(user_text(&o), "", "the theme under the click");

        click(cx, o.window, "appearance-chat-width");
        with(cx, o.window, |w, cx| {
            let by = ScrollDelta::Pixels(point(px(0.), px(-4.)));
            w.scroll("appearance-theme-Nord", by, cx)
        });
        cx.run_until_parked();
        assert!(!is_open(cx, &o), "a scroll");

        click(cx, o.window, "appearance-chat-width");
        act(cx, &o, |shell, window, cx| {
            shell.open_theme_picker(window, cx)
        });
        assert!(!is_open(cx, &o), "a picker");
        press(cx, &o, "escape");

        click(cx, o.window, "appearance-chat-width");
        act(cx, &o, |shell, _, cx| {
            shell.select_center(crate::CenterTab::Chat, cx)
        });
        act(cx, &o, |shell, _, cx| shell.open_settings(cx));
        assert!(!is_open(cx, &o), "another tab");
    }

    #[gpui_kit::test]
    fn it_is_above_the_chip_without_room_below(cx: &mut TestAppContext) {
        let o = page(cx);
        let id = "appearance-reduce-motion";
        // How far the menu is under the chip, and over it.
        let gaps = |cx: &mut TestAppContext| {
            click(cx, o.window, id);
            let chip = bounds(cx, o.window, id);
            let menu = bounds(cx, o.window, "select-menu");
            press(cx, &o, "escape");
            let [under, over] = [menu.top() - chip.bottom(), chip.top() - menu.bottom()];
            (under.as_f32(), over.as_f32())
        };
        let high = |cx: &mut TestAppContext, height: f32| {
            let size = gpui_kit::size(px(1440.), px(height));
            cx.simulate_window_resize(o.window.into(), size);
            gaps(cx)
        };
        let (under, _) = high(cx, 1200.);
        assert!((under - 4.).abs() <= 0.5, "{under}");
        let end = bounds(cx, o.window, id).bottom().as_f32();
        let (_, over) = high(cx, end + 60.);
        assert!((over - 4.).abs() <= 0.5, "{over}");
    }

    /// `016` US2.7: the short menu has what is installed, and what was chosen.
    #[gpui_kit::test]
    fn the_short_menu_of_a_font(cx: &mut TestAppContext) {
        let o = page(cx);
        let chip = "appearance-code-font";
        assert_eq!(label(cx, o.window, chip), "JetBrains Mono");
        click(cx, o.window, chip);
        assert_eq!(
            rows(cx, &o),
            [
                ">JetBrains Mono (Default)*",
                "Fira Code",
                "System monospace",
                "Choose\u{2026}"
            ]
        );
        press(cx, &o, "f");
        press(cx, &o, "enter");
        assert_eq!(saved(&o)["code_font"], "Fira Code");
        assert_eq!(label(cx, o.window, chip), "Fira Code");

        // One that is not there is kept, and cannot be picked.
        look(cx, &o, serde_json::json!({ "code_font": "Berkeley Mono" }));
        assert_eq!(label(cx, o.window, chip), "Berkeley Mono");
        let warning = |cx: &mut TestAppContext, id: &'static str| {
            with(cx, o.window, |w, _| {
                w.find(id).description().map(str::to_owned)
            })
        };
        assert_eq!(
            warning(cx, chip).as_deref(),
            Some("Berkeley Mono is not installed. Using JetBrains Mono.")
        );
        click(cx, o.window, chip);
        assert_eq!(
            rows(cx, &o)[3..],
            ["Berkeley Mono (Not installed)*", "Choose\u{2026}"]
        );
        click(cx, o.window, "select-row-3");
        assert!(is_open(cx, &o));
        assert_eq!(saved(&o)["code_font"], "Berkeley Mono");
        press(cx, &o, "up");
        press(cx, &o, "up");
        assert_eq!(at(cx, &o), "System monospace", "the keys pass over it");
        press(cx, &o, "escape");

        // Without a choice there is nothing to warn of.
        look(cx, &o, serde_json::json!({}));
        install(cx, &["Noto Sans"]);
        let chip = "appearance-ui-font";
        assert_eq!(label(cx, o.window, chip), "System UI");
        assert_eq!(warning(cx, chip), None);
        click(cx, o.window, chip);
        assert_eq!(rows(cx, &o), [">System UI*", "Choose\u{2026}"]);
    }

    /// `016` US2.8.
    #[gpui_kit::test]
    fn a_font_is_searched_in_the_list(cx: &mut TestAppContext) {
        let o = page(cx);
        look(cx, &o, serde_json::json!({ "code_font": "Iosevka Mono" }));
        let chip = "appearance-code-font";
        click(cx, o.window, chip);
        let short = rows(cx, &o);
        assert_eq!(short[3], ">Iosevka Mono*", "it stands under the others");
        press(cx, &o, "down");
        press(cx, &o, "enter");
        let all = [
            "Fira Code",
            ">Iosevka Mono*",
            "JetBrains Mono (Default)",
            "Zed Mono",
        ];
        assert_eq!(rows(cx, &o), all, "those for code, from the one in use");
        type_in(cx, &o, "MONO");
        assert_eq!(at(cx, &o), "Iosevka Mono*");
        type_in(cx, &o, "x");
        assert!(rows(cx, &o).is_empty());
        assert!(present(cx, o.window, "select-empty"));
        press(cx, &o, "enter");
        assert!(is_open(cx, &o), "there is nothing to take");
        press(cx, &o, "escape");
        assert_eq!(rows(cx, &o), short, "back to the short menu");
        press(cx, &o, "escape");
        assert!(!is_open(cx, &o));
        assert!(focused(cx, &o, Select::CodeFont));

        press(cx, &o, "down");
        press(cx, &o, "down");
        press(cx, &o, "enter");
        type_in(cx, &o, "zed");
        press(cx, &o, "enter");
        assert_eq!(saved(&o)["code_font"], "Zed Mono");
        assert!(!is_open(cx, &o));
        click(cx, o.window, chip);
        assert_eq!(rows(cx, &o)[3], ">Zed Mono*");
    }

    /// The list opens before the fonts are read, and fills when they are.
    #[gpui_kit::test]
    fn the_list_waits_for_the_fonts(cx: &mut TestAppContext) {
        let o = page(cx);
        cx.update(|cx| {
            let names = FONTS.map(str::to_owned).into();
            cx.set_global(InstalledFonts { names, fixed: None })
        });
        click(cx, o.window, "appearance-code-font");
        press(cx, &o, "up");
        press(cx, &o, "enter");
        assert!(rows(cx, &o).is_empty());
        assert!(!present(cx, o.window, "select-empty"));
        install(cx, &FONTS);
        assert_eq!(at(cx, &o), "JetBrains Mono (Default)*");
    }

    /// A font installed while Coris runs is found when the page opens.
    #[gpui_kit::test]
    fn a_font_that_came_since_is_in_use(cx: &mut TestAppContext) {
        let o = page(cx);
        look(cx, &o, serde_json::json!({ "code_font": "Berkeley Mono" }));
        let mono = |cx: &mut TestAppContext| cx.update(|cx| crate::widgets::Fonts::mono(cx));
        assert_eq!(mono(cx), "JetBrains Mono");
        act(cx, &o, |shell, _, cx| {
            let names = vec!["Berkeley Mono".to_owned()];
            let fixed = Some(names.clone());
            shell.fonts_read(InstalledFonts { names, fixed }, cx)
        });
        assert_eq!(mono(cx), "Berkeley Mono");
        // Opening the page reads them: a test has none.
        click(cx, o.window, "settings-nav-general");
        click(cx, o.window, "settings-nav-appearance");
        assert_eq!(mono(cx), theme::MONO_FONT_FALLBACK);
    }
}
