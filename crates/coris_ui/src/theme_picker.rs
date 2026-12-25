//! The picker of colour themes (`016`), as "Preferences: Color Theme" of
//! VS Code: a filter field over the themes. The windows are drawn with the
//! highlighted one while it is open; Enter saves it as `appearance.theme` in
//! the user's settings, and anything else brings the saved one back.

use coris_settings::{AppearanceSettings, ColorTheme};
use gpui_kit::AppContext as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, ParentElement as _, Render,
    ScrollHandle, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    Window, actions, div,
};

use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{Shell, scrollbars, themes};

actions!(theme, [SelectTheme]);

/// As in VS Code: ⌘K ⌘T / Ctrl K Ctrl T.
pub(crate) const KEY: &str = if cfg!(target_os = "macos") {
    "cmd-k cmd-t"
} else {
    "ctrl-k ctrl-t"
};
/// A focused terminal clears at the first of the two keys.
pub(crate) const CONTEXT: &str = "Shell && !Terminal";

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(KEY, SelectTheme, Some(CONTEXT))]);
}

/// A switch of `appearance` for how code is coloured.
#[derive(Debug, Clone, Copy)]
pub(crate) enum CodeStyle {
    Vivid,
    Bold,
    Italic,
}

pub(crate) enum PickerEvent {
    Close,
    Choose(ColorTheme),
}

pub struct ThemePicker {
    query: Entity<InputState>,
    /// The saved appearance.
    pub(crate) saved: AppearanceSettings,
    highlighted: ColorTheme,
    scroll: ScrollHandle,
    /// Closed by the shell, not with its window.
    closed: bool,
    /// Focused before the picker.
    restore: Option<FocusHandle>,
    _subscription: Subscription,
}

impl EventEmitter<PickerEvent> for ThemePicker {}

impl ThemePicker {
    fn new(
        saved: AppearanceSettings,
        restore: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Select a color theme (Up and Down keys to preview)")
        });
        let subscription = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.filtered(cx);
            }
        });
        query.update(cx, |query, cx| query.focus(window, cx));
        // The other windows are not left with a theme only looked at.
        cx.on_release(|this, cx| {
            if !this.closed {
                crate::apply_theme(&this.saved, cx);
            }
        })
        .detach();
        let picker = Self {
            query,
            highlighted: saved.theme,
            saved,
            scroll: ScrollHandle::new(),
            closed: false,
            restore,
            _subscription: subscription,
        };
        picker.reveal(cx);
        picker
    }

    /// The themes whose name has the text of the field.
    fn themes(&self, cx: &App) -> Vec<ColorTheme> {
        let filter = self.query.read(cx).value().trim().to_lowercase();
        ColorTheme::ALL
            .into_iter()
            .filter(|t| t.name().to_lowercase().contains(&filter))
            .collect()
    }

    fn reveal(&self, cx: &App) {
        if let Some(at) = self.themes(cx).iter().position(|t| *t == self.highlighted) {
            self.scroll.scroll_to_item(at);
        }
    }

    /// The highlight stays on its theme while that is listed.
    fn filtered(&mut self, cx: &mut Context<Self>) {
        let themes = self.themes(cx);
        match themes.first() {
            Some(first) if !themes.contains(&self.highlighted) => self.preview(*first, cx),
            _ => self.reveal(cx),
        }
        cx.notify();
    }

    fn preview(&mut self, theme: ColorTheme, cx: &mut Context<Self>) {
        self.highlighted = theme;
        self.reveal(cx);
        crate::apply_theme(
            &AppearanceSettings {
                theme,
                ..self.saved.clone()
            },
            cx,
        );
        cx.notify();
    }

    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let themes = self.themes(cx);
        let count = themes.len();
        let Some(at) = themes.iter().position(|t| *t == self.highlighted) else {
            return;
        };
        let next = if down { at + 1 } else { at + count - 1 } % count;
        self.preview(themes[next], cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => self.step(false, cx),
            "down" => self.step(true, cx),
            "enter" => {
                if self.themes(cx).contains(&self.highlighted) {
                    cx.emit(PickerEvent::Choose(self.highlighted));
                }
            }
            "escape" => cx.emit(PickerEvent::Close),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn row(&self, theme: ColorTheme, cx: &mut Context<Self>) -> AnyElement {
        let id = format!("theme-row-{}", theme.name());
        div()
            .id(ElementId::Name(id.into()))
            .h(size(theme::MENU_ITEM_HEIGHT))
            .flex_shrink_0()
            .px(size(theme::SPACE_10))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .cursor_pointer()
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .when(self.highlighted == theme, |this| {
                this.bg(color(theme::SELECTED))
            })
            .hover(|style| style.bg(color(theme::SELECTED)))
            .child(div().flex_1().min_w_0().truncate().child(theme.name()))
            .when(self.saved.theme == theme, |this| {
                this.child(codicon(
                    Codicon::Check,
                    theme::ICON_SIZE_SMALL,
                    theme::SUCCESS,
                ))
            })
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(PickerEvent::Choose(theme));
            }))
            .test_support()
            .into_any_element()
    }
}

impl Render for ThemePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let themes = self.themes(cx);
        let rows: Vec<AnyElement> = themes.iter().map(|t| self.row(*t, cx)).collect();
        div()
            .id("theme-picker")
            // Clicks in the picker must not reach the backdrop under it.
            .occlude()
            .w(size(theme::PICKER_WIDTH))
            .flex()
            .flex_col()
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .rounded(size(theme::RADIUS_CARD))
            .shadow_lg()
            .overflow_hidden()
            .text_size(theme::text(theme::TEXT_BASE))
            .capture_key_down(
                cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_key(event, cx)),
            )
            .child(
                div().p(size(theme::SPACE_8)).child(
                    div()
                        .id("theme-picker-input")
                        .h(size(theme::CONTROL_HEIGHT))
                        .px(size(theme::SPACE_8))
                        .flex()
                        .items_center()
                        .rounded(size(theme::RADIUS_BUTTON))
                        .border_1()
                        .border_color(color(theme::PRIMARY))
                        .bg(color(theme::BACKGROUND))
                        .child(
                            Input::new(&self.query)
                                .appearance(false)
                                .px_0()
                                .text_size(theme::text(theme::TEXT_BASE)),
                        )
                        .test_support(),
                ),
            )
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id("theme-picker-list")
                            .flex()
                            .flex_col()
                            .max_h(size(theme::PICKER_LIST_HEIGHT))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .pb(size(theme::MENU_PADDING))
                            .children(rows)
                            .when(themes.is_empty(), |this| {
                                this.child(
                                    div()
                                        .id("theme-picker-empty")
                                        .h(size(theme::MENU_ITEM_HEIGHT))
                                        .px(size(theme::SPACE_10))
                                        .flex()
                                        .items_center()
                                        .text_color(color(theme::MUTED))
                                        .child("No matching themes")
                                        .test_support(),
                                )
                            })
                            .test_support(),
                    )
                    .child(scrollbars::top_dropdown(&self.scroll, cx)),
            )
            .test_support()
    }
}

impl Shell {
    pub(crate) fn open_theme_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.theme_picker.is_some() {
            return;
        }
        self.close_top_dropdowns(window, cx);
        let (saved, restore) = (self.appearance.clone(), window.focused(cx));
        let picker = cx.new(|cx| ThemePicker::new(saved, restore, window, cx));
        cx.subscribe_in(
            &picker,
            window,
            |this, _, event: &PickerEvent, window, cx| {
                if let PickerEvent::Choose(theme) = event {
                    this.choose_theme(*theme, window, cx);
                }
                this.close_theme_picker(window, cx);
            },
        )
        .detach();
        self.theme_picker = Some(picker);
        cx.notify();
    }

    /// Saves `theme`, which draws every window with it.
    pub(crate) fn choose_theme(
        &mut self,
        theme: ColorTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = theme.name().into();
        self.write_user_setting("appearance.theme", "Color Theme", name, window, cx);
    }

    /// Closes the picker and draws with the saved theme: the one chosen, or
    /// the one before when none was or it could not be saved.
    pub(crate) fn close_theme_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.theme_picker.take() else {
            return;
        };
        crate::apply_theme(&self.appearance, cx);
        let restore = picker.update(cx, |picker, _| {
            picker.closed = true;
            picker.restore.clone()
        });
        if let Some(restore) = restore {
            restore.focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn theme_picker_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.theme_picker.clone()?;
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("theme-picker-backdrop")
                        .absolute()
                        .inset_0()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.close_theme_picker(window, cx)
                        }))
                        .test_support(),
                )
                .child(
                    div()
                        .absolute()
                        .top(size(theme::TITLE_BAR_HEIGHT + theme::SPACE_6))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(picker),
                )
                .into_any_element(),
        )
    }

    /// Flips one of the switches of `appearance` in the user's settings.
    pub(crate) fn toggle_code_style(
        &mut self,
        style: CodeStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = &self.appearance;
        let (key, label, on) = match style {
            CodeStyle::Vivid => ("appearance.vivid", "Vivid Code Colors", now.vivid),
            CodeStyle::Bold => ("appearance.bold", "Bold Functions in Code", now.bold),
            CodeStyle::Italic => ("appearance.italic", "Italic Comments in Code", now.italic),
        };
        self.write_user_setting(key, label, (!on).into(), window, cx);
    }

    /// Gives the theme in use to what keeps its colours instead of asking
    /// for them at each draw.
    pub(crate) fn recolor(&mut self, cx: &mut Context<Self>) {
        for tab in &self.terminals.tabs {
            tab.pane.update(cx, |pane, cx| pane.recolor(cx));
        }
        self.task_outputs.recolor(cx);
        self.editors.update(cx, |editors, cx| editors.recolor(cx));
        self.diffs.update(cx, |diffs, cx| diffs.recolor(cx));
        for (_, merge) in &self.merges {
            merge.update(cx, |merge, cx| merge.relayout(cx));
        }
        let layout = (cx.global::<Fonts>().clone(), themes::metrics());
        if layout != self.drawn_with {
            self.drawn_with = layout;
            self.remeasure(cx);
        }
        cx.notify();
    }

    /// Measures again what keeps the height of its rows. The first row shown
    /// stays where it is.
    fn remeasure(&mut self, cx: &mut Context<Self>) {
        self.agents.update(cx, |agents, _| agents.remeasure());
        self.graph.read(cx).list.remeasure();
        self.diffs.update(cx, |diffs, _| diffs.remeasure());
        self.remeasure_plan_tabs();
        for (_, results) in &self.results_tabs {
            results.update(cx, |results, cx| results.lay_out(cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use coris_project::FsEvent;
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{Rgba, TestAppContext, rgb};

    use super::*;
    use crate::edit_commands::tests::{act, open, press, type_in};
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, present};
    use crate::lsp::tests::user_text;

    fn project(cx: &mut TestAppContext) -> Opened {
        open_proj(cx, |p| write(p, "a.rs", "fn main() {}\n"))
    }

    fn saved(o: &Opened) -> serde_json::Value {
        let text = user_text(o);
        if text.is_empty() {
            return serde_json::Value::Null;
        }
        serde_json::from_str::<serde_json::Value>(&text).unwrap()["appearance"].clone()
    }

    fn background() -> Rgba {
        color(theme::BACKGROUND)
    }

    const MIX: u32 = 0x282c34;
    const NORD: u32 = 0x2e3440;

    /// `083` US2: the scrollbar moves the list and chooses no theme.
    #[gpui_kit::test]
    fn its_list_has_a_scrollbar(cx: &mut TestAppContext) {
        let o = project(cx);
        act(cx, &o, |s, w, cx| s.open_theme_picker(w, cx));
        let first = format!("theme-row-{}", ColorTheme::ALL[0].name());
        crate::scrollbars::tests::drag_scrolls(cx, o.window, "theme-picker-list", &first);
        assert!(present(cx, o.window, "theme-picker"));
        assert_eq!(saved(&o), serde_json::Value::Null);
        type_in(cx, &o, "nord");
        assert!(present(cx, o.window, "theme-row-Nord"), "typing goes on");
    }

    #[gpui_kit::test]
    fn the_keys_open_it_and_moving_previews(cx: &mut TestAppContext) {
        let o = project(cx);
        open(cx, &o, "a.rs");
        for key in KEY.split(' ') {
            press(cx, &o, key);
        }
        assert!(present(cx, o.window, "theme-picker"));
        press(cx, &o, "down");
        assert_eq!(background(), rgb(0x16191d), "Night Flat is under Mix");
        let component = cx.update(|cx| cx.theme().background);
        assert_eq!(component, background().into(), "its parts too");
        assert_eq!(saved(&o), serde_json::Value::Null, "nothing is saved yet");

        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "theme-picker"));
        assert_eq!(background(), rgb(MIX));
        type_in(cx, &o, "x");
        let text = act(cx, &o, |s, _, cx| {
            let doc = s.active_doc().unwrap();
            let editors = s.editors.read(cx);
            editors.doc(doc).unwrap().state.read(cx).value().to_string()
        });
        assert_eq!(text, "xfn main() {}\n", "the text has the focus again");
    }

    #[gpui_kit::test]
    fn typing_filters_and_enter_saves(cx: &mut TestAppContext) {
        let o = project(cx);
        act(cx, &o, |s, w, cx| s.open_theme_picker(w, cx));
        type_in(cx, &o, "nor");
        assert_eq!(background(), rgb(NORD), "the first match is previewed");
        assert!(!present(cx, o.window, "theme-row-Ayu"));
        type_in(cx, &o, "zz");
        assert!(present(cx, o.window, "theme-picker-empty"));
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "theme-picker"), "nothing to choose");
        press(cx, &o, "backspace");
        press(cx, &o, "backspace");
        press(cx, &o, "enter");
        assert!(!present(cx, o.window, "theme-picker"));
        assert_eq!(saved(&o), serde_json::json!({ "theme": "Nord" }));
        assert_eq!(background(), rgb(NORD));

        // A click chooses; one outside goes back to the saved one.
        act(cx, &o, |s, w, cx| s.open_theme_picker(w, cx));
        press(cx, &o, "up");
        assert_ne!(background(), rgb(NORD));
        click(cx, o.window, "theme-picker-backdrop");
        assert_eq!(background(), rgb(NORD));
        act(cx, &o, |s, w, cx| s.open_theme_picker(w, cx));
        click(cx, o.window, "theme-row-Ocean");
        assert_eq!(saved(&o)["theme"], "Ocean");
        assert_eq!(background(), rgb(0x111720));
    }

    #[gpui_kit::test]
    fn the_settings_file_applies_when_it_changes(cx: &mut TestAppContext) {
        let o = project(cx);
        let user = o.dir.path().join("user");
        let change = |cx: &mut TestAppContext, text: &str| {
            write(&user, "settings.json", text);
            let event = FsEvent::DirChanged(user.clone());
            act(cx, &o, move |s, w, cx| s.on_fs_event(event, w, cx));
        };
        change(cx, r#"{ "appearance": { "theme": "Nord" } }"#);
        assert_eq!(background(), rgb(NORD));
        // Another change does not end a preview.
        act(cx, &o, |s, w, cx| s.open_theme_picker(w, cx));
        press(cx, &o, "down");
        let previewed = background();
        assert_ne!(previewed, rgb(NORD));
        change(
            cx,
            r#"{ "appearance": { "theme": "Nord" }, "editor": { "font_size": 15 } }"#,
        );
        assert_eq!(background(), previewed);
        press(cx, &o, "escape");
        change(cx, "{}");
        assert_eq!(background(), rgb(MIX));
    }

    #[gpui_kit::test]
    fn a_window_closed_while_previewing_leaves_the_saved_theme(cx: &mut TestAppContext) {
        let o = project(cx);
        act(cx, &o, |s, w, cx| s.open_theme_picker(w, cx));
        type_in(cx, &o, "nord");
        assert_eq!(background(), rgb(NORD));
        let Opened { window, shell, dir } = o;
        drop(shell);
        cx.update_window(window.into(), |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
        assert_eq!(background(), rgb(MIX));
        drop(dir);
    }

    #[gpui_kit::test]
    fn the_switches_change_how_code_looks(cx: &mut TestAppContext) {
        let o = project(cx);
        let style = |cx: &mut TestAppContext, name: &str| {
            cx.update(|cx| cx.theme().highlight_theme.style(name).unwrap())
        };
        assert_eq!(style(cx, "keyword").color, Some(rgb(0xd55fde).into()));
        assert!(style(cx, "function").font_weight.is_some());
        assert!(style(cx, "comment").font_style.is_some());
        for switch in [CodeStyle::Vivid, CodeStyle::Bold, CodeStyle::Italic] {
            act(cx, &o, move |s, w, cx| s.toggle_code_style(switch, w, cx));
        }
        assert_eq!(
            saved(&o),
            serde_json::json!({ "vivid": false, "bold": false, "italic": false })
        );
        assert_eq!(style(cx, "keyword").color, Some(rgb(0xc678dd).into()));
        assert!(style(cx, "function").font_weight.is_none());
        assert!(style(cx, "comment").font_style.is_none());
        act(cx, &o, |s, w, cx| {
            s.toggle_code_style(CodeStyle::Vivid, w, cx)
        });
        assert_eq!(style(cx, "keyword").color, Some(rgb(0xd55fde).into()));
    }

    /// A terminal keeps its colours: it gets the new ones.
    #[gpui_kit::test]
    fn open_terminals_follow(cx: &mut TestAppContext) {
        let o = project(cx);
        act(cx, &o, |s, w, cx| s.show_terminal(w, cx));
        act(cx, &o, |s, w, cx| s.open_theme_picker(w, cx));
        type_in(cx, &o, "nord");
        let drawn = act(cx, &o, |s, _, cx| {
            let pane = s.terminals.tabs[0].pane.read(cx);
            pane.terminal.screen().rows[0][0].bg
        });
        assert_eq!(drawn, coris_terminal::Rgb::new(0x2e, 0x34, 0x40));
    }

    /// ⌘K alone clears a focused terminal, at once.
    #[gpui_kit::test]
    fn a_focused_terminal_keeps_the_first_key(cx: &mut TestAppContext) {
        let o = project(cx);
        act(cx, &o, |s, w, cx| s.show_terminal(w, cx));
        press(cx, &o, crate::terminal_view::CLEAR_KEY);
        press(cx, &o, "t");
        assert!(!present(cx, o.window, "theme-picker"));
    }
}
