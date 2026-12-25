//! The find bar of a terminal (`specs/071-terminal-links-find-split`, R6 to
//! R8). The search itself is `coris_terminal::Finder`; the current match is
//! the terminal's selection.

use std::time::Duration;

use coris_project::search::{Matcher, Query, seed};
use coris_terminal::{Finder, Found, Step};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, ClickEvent, Context, Entity, InteractiveElement as _, IntoElement,
    KeyBinding, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TestSupportExt as _,
    WeakEntity, Window, div, relative,
};

use crate::graph_view::strip_button;
use crate::icons::Codicon;
use crate::search::toggle;
use crate::terminal_view::{self, Find, TerminalPane};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

pub const CONTEXT: &str = "TerminalFind";
/// Ctrl F belongs to the shell and its programs.
pub(crate) const FIND_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-f"
} else {
    "ctrl-shift-f"
};
/// The time between two counts while output arrives.
const COUNT_EVERY: Duration = Duration::from_millis(100);
/// Above this the bar does not say how many, as Search (`010`).
const MANY: usize = 10_000;

/// After `searching::init`: in the bar's own field this key would otherwise
/// be Find in Files' on Linux. The last binding is the one Settings shows.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(FIND_KEY, Find, Some("TerminalFind > Input")),
        KeyBinding::new(FIND_KEY, Find, Some(terminal_view::CONTEXT)),
    ]);
}

pub struct FindBar {
    pane: WeakEntity<TerminalPane>,
    finder: Finder,
    input: Entity<InputState>,
    query: Query,
    /// `None` while the field is empty; else the query, or what is wrong
    /// with the expression.
    matcher: Option<Result<Matcher, String>>,
    found: Found,
    /// The count that runs, then the pause after it. Dropping it stops it.
    counting: Option<Task<()>>,
    /// Output arrived since it started.
    stale: bool,
    _changes: Subscription,
}

impl FindBar {
    /// A bar over `pane`, filled with its selection when that is one line.
    pub fn new(
        pane: WeakEntity<TerminalPane>,
        finder: Finder,
        selected: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = selected.and_then(|s| seed(&s, 0..s.len(), false));
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder("Find");
            if let Some(text) = text {
                input.set_value(text, window, cx);
            }
            input
        });
        let changes = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search(cx);
            }
        });
        // The pane, which opens this bar, cannot be asked before it is done.
        cx.defer_in(window, |this, _, cx| this.search(cx));
        Self {
            pane,
            finder,
            input,
            query: Query::default(),
            matcher: None,
            found: Found::default(),
            counting: None,
            stale: false,
            _changes: changes,
        }
    }

    /// Puts the focus in the field, its text selected.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    /// What the terminal highlights.
    pub fn matcher(&self) -> Option<&Matcher> {
        self.matcher.as_ref()?.as_ref().ok()
    }

    /// The query changed: the match nearest the bottom becomes current.
    fn search(&mut self, cx: &mut Context<Self>) {
        self.query.text = self.input.read(cx).value().to_string();
        self.matcher = (!self.query.text.is_empty()).then(|| self.query.matcher());
        self.found = Found::default();
        self.step(Step::Bottom, cx);
    }

    fn step(&mut self, step: Step, cx: &mut Context<Self>) {
        let from = self.found.current;
        let on_match = self
            .matcher()
            .is_some_and(|m| self.finder.step(&|line| m.ranges(line), step, from));
        self.pane
            .update(cx, |pane, cx| {
                if !on_match && step == Step::Bottom {
                    // What the query before selected.
                    pane.terminal.clear_selection();
                }
                pane.terminal.hold_view(on_match);
                cx.notify();
            })
            .ok();
        self.counting = None;
        self.count(cx);
        cx.notify();
    }

    /// Counts again: one count at a time, and a pause after each.
    pub fn count(&mut self, cx: &mut Context<Self>) {
        if self.counting.is_some() {
            self.stale = true;
            return;
        }
        self.stale = false;
        let Some(matcher) = self.matcher().cloned() else {
            return;
        };
        let finder = self.finder.clone();
        self.counting = Some(cx.spawn(async move |this, cx| {
            let count = async move { finder.count(&|line| matcher.ranges(line)) };
            let found = cx.background_spawn(count).await;
            let shown = this.update(cx, |this, cx| {
                // Without a selected match the number stays, within the total.
                let current = found.current.or(this.found.current);
                this.found = Found {
                    total: found.total,
                    current: current.map(|k| k.min(found.total)).filter(|k| *k > 0),
                };
                cx.notify();
            });
            if shown.is_err() {
                return;
            }
            cx.background_executor().timer(COUNT_EVERY).await;
            this.update(cx, |this, cx| {
                this.counting = None;
                if this.stale {
                    this.count(cx);
                }
            })
            .ok();
        }));
    }

    fn counter(&self) -> SharedString {
        let Found { total, current } = self.found;
        match current {
            _ if self.matcher().is_none() => "".into(),
            _ if total > MANY => "10,000+".into(),
            _ if total == 0 => "No results".into(),
            k => format!("{} of {total}", k.unwrap_or(total)).into(),
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pane
            .update(cx, |pane, cx| pane.close_find(window, cx))
            .ok();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" if event.keystroke.modifiers.shift => self.step(Step::Below, cx),
            "enter" => self.step(Step::Above, cx),
            "escape" => self.close(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let error = match &self.matcher {
            Some(Err(error)) => Some(SharedString::from(error.clone())),
            _ => None,
        };
        let counter = self.counter();
        let button = |id, glyph, label: &'static str| {
            strip_button(id, glyph, false)
                .flex_shrink_0()
                .aria_label(label)
                .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        };
        let row = div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_4))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.input)
                        .id("terminal-find-input")
                        .h(theme::room(theme::DIFF_CHIP_HEIGHT, theme::TEXT_BASE)),
                ),
            )
            .child(
                toggle(
                    "terminal-find-case",
                    "Match Case",
                    Codicon::CaseSensitive,
                    self.query.match_case,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.query.match_case = !this.query.match_case;
                    this.search(cx);
                }))
                .test_support(),
            )
            .child(
                toggle(
                    "terminal-find-word",
                    "Match Whole Word",
                    Codicon::WholeWord,
                    self.query.whole_word,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.query.whole_word = !this.query.whole_word;
                    this.search(cx);
                }))
                .test_support(),
            )
            .child(
                toggle(
                    "terminal-find-regex",
                    "Use Regular Expression",
                    Codicon::Regex,
                    self.query.regex,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.query.regex = !this.query.regex;
                    this.search(cx);
                }))
                .test_support(),
            )
            .child(
                div()
                    .id("terminal-find-count")
                    .aria_label(counter.clone())
                    .w(size(theme::TERMINAL_FIND_COUNT_WIDTH))
                    .flex_shrink_0()
                    .text_color(color(theme::MUTED))
                    .child(counter)
                    .test_support(),
            )
            .child(
                button(
                    "terminal-find-prev",
                    Some(Codicon::ChevronUp),
                    "Previous Match (Enter)",
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step(Step::Above, cx)))
                .test_support(),
            )
            .child(
                button(
                    "terminal-find-next",
                    Some(Codicon::ChevronDown),
                    "Next Match (Shift Enter)",
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step(Step::Below, cx)))
                .test_support(),
            )
            .child(
                button("terminal-find-close", None, "Close (Escape)")
                    .child("\u{2715}")
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.close(window, cx)),
                    )
                    .test_support(),
            );
        div()
            .id("terminal-find")
            .key_context(CONTEXT)
            .absolute()
            .top_0()
            .right_0()
            .w(size(theme::TERMINAL_FIND_WIDTH))
            .max_w(relative(1.))
            .p(size(theme::SPACE_4))
            .rounded(size(theme::RADIUS_FIELD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .font_family(cx.global::<Fonts>().ui.clone())
            .text_size(theme::text(theme::TEXT_SM))
            .on_key_down(cx.listener(Self::key_down))
            .child(row)
            .when_some(error, |el, error| {
                el.child(
                    div()
                        .id("terminal-find-error")
                        .aria_label(error.clone())
                        .text_color(color(theme::DANGER))
                        .child(error)
                        .test_support(),
                )
            })
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::input::Search;
    use gpui_kit::{ClipboardItem, TestAppContext};

    use super::*;
    use crate::edit_commands::tests::{act, open, press, run, type_in};
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present};
    use crate::terminals::tests::{open_terminal, pane, use_program, wait_text, wait_until};

    /// A terminal that ran `script`, which prints "done" last, and its bar
    /// opened by the key.
    fn searching(cx: &mut TestAppContext, script: &'static str) -> (Opened, Entity<TerminalPane>) {
        let o = open_proj(cx, |proj| {
            write(proj, "script.sh", script);
            write(proj, "a.rs", "one one\n");
        });
        let p = terminal(cx, &o);
        press(cx, &o, FIND_KEY);
        assert!(present(cx, o.window, "terminal-find"));
        (o, p)
    }

    fn terminal(cx: &mut TestAppContext, o: &Opened) -> Entity<TerminalPane> {
        use_program(cx, o, "/bin/sh", &["script.sh"]);
        open_terminal(cx, o.window);
        let p = pane(cx, o);
        wait_text(cx, &p, "done");
        cx.run_until_parked();
        p
    }

    fn count(cx: &mut TestAppContext, o: &Opened) -> String {
        label(cx, o.window, "terminal-find-count")
    }

    fn counts(cx: &mut TestAppContext, o: &Opened, expected: &str) {
        let start = std::time::Instant::now();
        while count(cx, o) != expected {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{:?} is not {expected:?}",
                count(cx, o)
            );
            std::thread::sleep(Duration::from_millis(5));
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
        }
    }

    fn selected(cx: &mut TestAppContext, p: &Entity<TerminalPane>) -> Option<String> {
        cx.update(|cx| p.read(cx).terminal.selected_text())
    }

    fn first_line(cx: &mut TestAppContext, p: &Entity<TerminalPane>) -> String {
        let text = cx.update(|cx| p.read(cx).terminal.screen().text());
        text.lines().next().unwrap_or_default().to_owned()
    }

    fn highlights(cx: &mut TestAppContext, p: &Entity<TerminalPane>) -> usize {
        cx.update(|cx| {
            let p = p.read(cx);
            let find = p.find.as_ref().unwrap().read(cx);
            let m = find.matcher().unwrap();
            let screen = p.terminal.screen_with(Some(&|line| m.ranges(line)));
            screen.matches.len()
        })
    }

    #[gpui_kit::test]
    fn the_history_is_searched_and_enter_goes_up(cx: &mut TestAppContext) {
        let (o, p) = searching(cx, "seq 1 5000; echo done; exec cat");
        assert_eq!(count(cx, &o), "");
        type_in(cx, &o, "1234");
        counts(cx, &o, "1 of 1");
        assert_eq!(selected(cx, &p).as_deref(), Some("1234"));
        assert_eq!(highlights(cx, &p), 1, "in view");
        press(cx, &o, "backspace");
        // 123, 1123, 1230 to 1239, 2123, 3123 and 4123.
        counts(cx, &o, "15 of 15");
        press(cx, &o, "enter");
        counts(cx, &o, "14 of 15");
        press(cx, &o, "shift-enter");
        press(cx, &o, "shift-enter");
        counts(cx, &o, "1 of 15");
        click(cx, o.window, "terminal-find-prev");
        counts(cx, &o, "15 of 15");
        click(cx, o.window, "terminal-find-next");
        counts(cx, &o, "1 of 15");
        type_in(cx, &o, "x");
        counts(cx, &o, "No results");
        assert_eq!(selected(cx, &p), None);

        press(cx, &o, "backspace");
        counts(cx, &o, "15 of 15");
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "terminal-find"));
        assert_eq!(selected(cx, &p).as_deref(), Some("123"), "stays selected");
        let focused = act(cx, &o, |_, window, cx| p.read(cx).focus.is_focused(window));
        assert!(focused);
    }

    #[gpui_kit::test]
    fn the_options_change_the_matches_and_a_bad_pattern_says_so(cx: &mut TestAppContext) {
        let (o, _) = searching(cx, "echo Foo foo food; echo done; exec cat");
        type_in(cx, &o, "foo");
        counts(cx, &o, "3 of 3");
        click(cx, o.window, "terminal-find-case");
        counts(cx, &o, "2 of 2");
        click(cx, o.window, "terminal-find-word");
        counts(cx, &o, "1 of 1");
        click(cx, o.window, "terminal-find-regex");
        type_in(cx, &o, "(");
        assert!(present(cx, o.window, "terminal-find-error"));
        assert_eq!(count(cx, &o), "");
        press(cx, &o, "backspace");
        assert!(!present(cx, o.window, "terminal-find-error"));
        counts(cx, &o, "1 of 1");
    }

    #[gpui_kit::test]
    fn output_changes_the_count_and_not_the_view(cx: &mut TestAppContext) {
        let (o, p) = searching(
            cx,
            "seq 1 100; echo find me; echo done; read x; seq 200 400; echo find me; echo end; exec cat",
        );
        type_in(cx, &o, "find me");
        counts(cx, &o, "1 of 1");
        let first = first_line(cx, &p);
        act(cx, &o, |_, _, cx| p.read(cx).terminal.write(b"\r"));
        counts(cx, &o, "1 of 2");
        assert_eq!(first_line(cx, &p), first);
        assert_eq!(selected(cx, &p).as_deref(), Some("find me"));
        press(cx, &o, "escape");
        // Typing goes to the bottom, as before.
        type_in(cx, &o, "x");
        wait_text(cx, &p, "end");
    }

    #[gpui_kit::test]
    fn clear_leaves_the_bar_open_with_no_results(cx: &mut TestAppContext) {
        let (o, p) = searching(cx, "seq 1 100; echo done; printf 'ask> '; exec cat");
        type_in(cx, &o, "5");
        counts(cx, &o, "20 of 20");
        act(cx, &o, |_, window, cx| {
            TerminalPane::focus_pane(&p, window, cx)
        });
        press(cx, &o, terminal_view::CLEAR_KEY);
        counts(cx, &o, "No results");
        assert!(present(cx, o.window, "terminal-find"));
    }

    #[gpui_kit::test]
    fn nothing_typed_in_the_bar_reaches_the_program(cx: &mut TestAppContext) {
        let (o, p) = searching(cx, "echo done; exec cat -v");
        let before = cx.update(|cx| p.read(cx).terminal.screen().text());
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("pasted".into())));
        type_in(cx, &o, "typed");
        let (copy, paste) = if cfg!(target_os = "macos") {
            ("cmd-c", "cmd-v")
        } else {
            ("ctrl-c", "ctrl-v")
        };
        for key in ["enter", "shift-enter", paste, FIND_KEY, copy, "tab"] {
            press(cx, &o, key);
        }
        let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(
            copied.as_deref(),
            Some("typedpasted"),
            "the Find key selects"
        );
        std::thread::sleep(Duration::from_millis(50));
        cx.run_until_parked();
        let after = cx.update(|cx| p.read(cx).terminal.screen().text());
        assert_eq!(after, before);
        // The Find key in the bar did not open Search (`010`) either.
        let right = cx.update(|cx| o.shell.read(cx).right);
        assert_ne!(right, crate::RightTab::Search);
    }

    #[gpui_kit::test]
    fn the_bar_starts_with_the_selection_and_each_terminal_has_its_own(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(proj, "script.sh", "echo alpha beta; echo done; exec cat")
        });
        let one = terminal(cx, &o);
        act(cx, &o, |_, _, cx| {
            let term = &one.read(cx).terminal;
            term.select_start(
                coris_terminal::Point { row: 0, col: 1 },
                coris_terminal::SelectKind::Word,
            );
        });
        run(cx, &o, Search);
        counts(cx, &o, "1 of 1");
        assert_eq!(selected(cx, &one).as_deref(), Some("alpha"));
        click(cx, o.window, "terminal-new");
        let two = pane(cx, &o);
        wait_text(cx, &two, "done");
        assert!(!present(cx, o.window, "terminal-find"));
        press(cx, &o, FIND_KEY);
        type_in(cx, &o, "none");
        counts(cx, &o, "No results");
        click(cx, o.window, "terminal-chip-0");
        assert_eq!(count(cx, &o), "1 of 1");
    }

    #[gpui_kit::test]
    fn an_ended_program_can_be_searched(cx: &mut TestAppContext) {
        let (o, _) = searching(cx, "echo x; echo done; exit 3");
        type_in(cx, &o, "x");
        counts(cx, &o, "1 of 1");
    }

    #[gpui_kit::test]
    fn above_ten_thousand_the_bar_says_many(cx: &mut TestAppContext) {
        let (o, _) = searching(cx, "yes 'a a' | head -6000; echo done; exec cat");
        type_in(cx, &o, "a");
        counts(cx, &o, "10,000+");
    }

    /// FR-008, also when the terminal's own key was changed.
    #[gpui_kit::test]
    fn find_in_an_editor_stays_the_editors(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(proj, "script.sh", "echo done; exec cat");
            write(proj, "a.rs", "one one\n");
            let user = proj.parent().unwrap().join("user");
            let keys = r#"[{ "keys": "f9", "action": "terminal::Find", "when": "Terminal" }]"#;
            write(&user, "keymap.json", keys);
        });
        open(cx, &o, "a.rs");
        let text = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let id = shell.active_doc().unwrap();
            shell.editors.read(cx).doc(id).unwrap().state.clone()
        });
        press(
            cx,
            &o,
            if cfg!(target_os = "macos") {
                "cmd-f"
            } else {
                "ctrl-f"
            },
        );
        type_in(cx, &o, "one");
        assert_eq!(
            cx.update(|cx| text.read(cx).value().to_string()),
            "one one\n"
        );
        assert!(!present(cx, o.window, "terminal-find"));
        terminal(cx, &o);
        press(cx, &o, "f9");
        assert!(present(cx, o.window, "terminal-find"));
    }

    #[gpui_kit::test]
    fn a_wrapped_line_matches_as_one(cx: &mut TestAppContext) {
        let (o, p) = searching(
            cx,
            "head -c 5000 /dev/zero | tr '\\0' x; echo needle; echo done; exec cat",
        );
        type_in(cx, &o, "xneedle");
        counts(cx, &o, "1 of 1");
        wait_until(cx, "the selection", |cx| {
            selected(cx, &p).as_deref() == Some("xneedle")
        });
    }
}
