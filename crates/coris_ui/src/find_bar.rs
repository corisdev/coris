//! The find bar of a file (`specs/010-search` US5), laid out as VS Code's.
//! The current match is the editor's selection, so moving the cursor away
//! leaves none; the search and the replacement text are `coris_project`'s.

use std::ops::Range;

use coris_project::search::{Matcher, Query, seed};
use gpui_kit::component::input::{
    EditorState, Enter, IndentInline, Input, InputEvent, InputState, OutdentInline,
    RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, TextDecoration,
    TextDecorationCollection,
};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, ClickEvent, Context, Div, Empty, Entity, Focusable as _, HighlightStyle,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div,
    relative,
};

use crate::editor::center;
use crate::icons::{Codicon, codicon};
use crate::search::toggle;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

/// Every match is counted and stepped through; at most this many around the
/// current one are painted.
const PAINTED: usize = 10_000;

pub struct FindBar {
    state: Entity<EditorState>,
    find: Entity<InputState>,
    replacement: Entity<InputState>,
    open: bool,
    /// The Replace row shows.
    replacing: bool,
    query: Query,
    preserve_case: bool,
    /// `None` while the field is empty; else the query, or what is wrong
    /// with the expression.
    matcher: Option<Result<Matcher, String>>,
    ranges: Vec<Range<usize>>,
    /// The match that is the editor's selection.
    current: Option<usize>,
    marks: TextDecorationCollection,
    current_mark: RangeDecorationCollection,
    /// Find in Selection: the ranges searched, which follow edits.
    scope: Option<TextDecorationCollection>,
    _subscriptions: [Subscription; 3],
}

/// Where `offset` goes when `edits`, in text order, are made.
fn moved(offset: usize, edits: &[(Range<usize>, String)]) -> usize {
    let (mut removed, mut added) = (0, 0);
    for (range, new) in edits {
        if range.end <= offset {
            removed += range.len();
            added += new.len();
        } else if range.start < offset {
            return range.start - removed + added + new.len();
        }
    }
    offset - removed + added
}

impl FindBar {
    pub fn new(state: Entity<EditorState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
        let replacement = cx.new(|cx| InputState::new(window, cx).placeholder("Replace"));
        let (marks, current_mark) = state.update(cx, |state, cx| {
            (
                state.create_decorations_collection(Vec::new(), cx),
                state.create_range_decorations_collection(Vec::new(), cx),
            )
        });
        let subscriptions = [
            cx.subscribe(&find, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.search(cx);
                }
            }),
            cx.subscribe(&state, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) && this.open {
                    this.refresh(cx);
                }
            }),
            // The selection may have moved.
            cx.observe(&state, |this, _, cx| {
                if this.open {
                    this.follow_selection(false, cx);
                    cx.notify();
                }
            }),
        ];
        Self {
            state,
            find,
            replacement,
            open: false,
            replacing: false,
            query: Query::default(),
            preserve_case: false,
            matcher: None,
            ranges: Vec::new(),
            current: None,
            marks,
            current_mark,
            scope: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the bar, or goes back to its field, filled with the selection
    /// or the word at the cursor when the text has the focus.
    pub fn show(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.replacing = replace || (self.open && self.replacing);
        self.open = true;
        let state = self.state.read(cx);
        let seed = state
            .focus_handle(cx)
            .is_focused(window)
            .then(|| seed(&state.value(), state.selected_range(), self.query.regex))
            .flatten();
        self.find.update(cx, |find, cx| {
            if let Some(text) = seed {
                find.set_value(text, window, cx);
            }
            find.focus(window, cx);
            find.select_all(window, cx);
        });
        self.compile(cx);
        self.refresh(cx);
    }

    /// Closes the bar; the text has the focus, the current match selected.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.ranges.clear();
        self.current = None;
        self.marks.clear(cx);
        self.current_mark.clear(cx);
        self.unscope(cx);
        self.state.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn compile(&mut self, cx: &mut Context<Self>) {
        self.query.text = self.find.read(cx).value().to_string();
        self.matcher = (!self.query.text.is_empty()).then(|| self.query.matcher());
    }

    /// The query changed: shows the first match from the selection on.
    fn search(&mut self, cx: &mut Context<Self>) {
        self.compile(cx);
        self.refresh(cx);
        let from = self.state.read(cx).selected_range().start;
        self.reveal_from(from, cx);
    }

    /// The file was read again from the disk.
    pub fn reloaded(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.refresh(cx);
        }
    }

    /// Finds the matches again; the view stays.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.ranges = match &self.matcher {
            Some(Ok(matcher)) => matcher.ranges(&self.state.read(cx).value()),
            _ => Vec::new(),
        };
        if let Some(scope) = &self.scope {
            let scope = scope.get_ranges(cx);
            self.ranges
                .retain(|r| scope.iter().any(|s| s.start <= r.start && r.end <= s.end));
        }
        self.follow_selection(true, cx);
        cx.notify();
    }

    /// The current match is the one selected. Paints when it changed, or
    /// when the matches did (`repaint`).
    fn follow_selection(&mut self, repaint: bool, cx: &mut Context<Self>) {
        let selected = self.state.read(cx).selected_range();
        let current = self
            .ranges
            .binary_search_by_key(&selected.start, |r| r.start)
            .ok()
            .filter(|k| self.ranges[*k] == selected);
        if !repaint && current == self.current {
            return;
        }
        self.current = current;
        if repaint || self.ranges.len() > PAINTED {
            let at = self.ranges.partition_point(|r| r.start < selected.start);
            let from = at.saturating_sub(PAINTED / 2);
            let style = HighlightStyle {
                background_color: Some(color(theme::MATCH_HIGHLIGHT).into()),
                color: Some(color(theme::FOREGROUND_BRIGHT).into()),
                ..HighlightStyle::default()
            };
            let marks = self.ranges[from..]
                .iter()
                .take(PAINTED)
                .map(|r| TextDecoration::new(r.clone(), style))
                .collect();
            self.marks.set(marks, cx);
        }
        let frame = current.map(|k| {
            RangeDecoration::new(self.ranges[k].clone())
                .with_style(RangeDecorationStyle::Frame)
                .with_color(color(theme::WARNING).into())
        });
        self.current_mark.set(frame.into_iter().collect(), cx);
    }

    /// Selects match `k` and puts its line in the middle of the view.
    fn reveal(&mut self, k: usize, cx: &mut Context<Self>) {
        let Some(range) = self.ranges.get(k).cloned() else {
            return;
        };
        self.state.update(cx, |state, cx| {
            state.set_selected_range(range.clone(), cx);
            center(state, range.start, cx);
        });
        self.follow_selection(false, cx);
        cx.notify();
    }

    /// The first match from `offset` on, else the first of the file.
    fn reveal_from(&mut self, offset: usize, cx: &mut Context<Self>) {
        let k = self.ranges.partition_point(|r| r.start < offset);
        self.reveal(if k < self.ranges.len() { k } else { 0 }, cx);
    }

    /// The match after or before the selection, around the ends.
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let selected = self.state.read(cx).selected_range();
        if forward {
            self.reveal_from(selected.end, cx);
        } else {
            let before = self.ranges.partition_point(|r| r.end <= selected.start);
            let k = before.checked_sub(1);
            self.reveal(k.unwrap_or(self.ranges.len().saturating_sub(1)), cx);
        }
    }

    fn can_replace(&self, cx: &Context<Self>) -> bool {
        self.state.read(cx).is_replaceable()
    }

    /// Replaces the current match and goes to the next one; with none
    /// current it only goes to the next.
    fn replace_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_replace(cx) {
            return;
        }
        if let Some(k) = self.current {
            let range = self.ranges[k].clone();
            let end = range.end;
            let caret = self.replace(&[range], end, window, cx);
            self.reveal_from(caret, cx);
        } else {
            self.step(true, cx);
        }
    }

    /// Replaces every match in one step of Undo; the view stays.
    fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_replace(cx) || self.ranges.is_empty() {
            return;
        }
        let state = self.state.read(cx);
        let (caret, scroll) = (state.selected_range().end, state.scroll_offset());
        let ranges = std::mem::take(&mut self.ranges);
        self.replace(&ranges, caret, window, cx);
        self.state
            .update(cx, |state, cx| state.set_scroll_offset(scroll, cx));
    }

    /// Replaces `ranges` as one edit and puts the cursor where `caret` went,
    /// which it returns.
    fn replace(
        &mut self,
        ranges: &[Range<usize>],
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let (Some(Ok(matcher)), Some(first), Some(last)) =
            (&self.matcher, ranges.first(), ranges.last())
        else {
            return caret;
        };
        let text = self.state.read(cx).value();
        let with = self.replacement.read(cx).value();
        let edits: Vec<(Range<usize>, String)> = ranges
            .iter()
            .map(|r| {
                let new = matcher.replacement(&text, r, &with, self.preserve_case);
                (r.clone(), new)
            })
            .collect();
        let span = first.start..last.end;
        let mut new = String::new();
        let mut at = span.start;
        for (range, part) in &edits {
            new.push_str(&text[at..range.start]);
            new.push_str(part);
            at = range.end;
        }
        let caret = moved(caret, &edits);
        let scope = self.scope.as_ref().map(|s| s.get_ranges(cx));
        self.state.update(cx, |state, cx| {
            state.set_selected_range(span, cx);
            state.replace(new, window, cx);
            state.set_selected_range(caret..caret, cx);
        });
        if let Some(scope) = scope {
            let scope = scope
                .into_iter()
                .map(|r| moved(r.start, &edits)..moved(r.end, &edits))
                .collect();
            self.set_scope(scope, cx);
        }
        self.refresh(cx);
        caret
    }

    /// Find in Selection: on for the selected text, or off.
    fn toggle_scope(&mut self, cx: &mut Context<Self>) {
        if self.scope.is_some() {
            self.unscope(cx);
        } else {
            let selected: Vec<_> = self
                .state
                .read(cx)
                .selections()
                .into_iter()
                .map(|(range, _)| range)
                .filter(|r| !r.is_empty())
                .collect();
            if selected.is_empty() {
                return;
            }
            self.set_scope(selected, cx);
        }
        self.refresh(cx);
    }

    fn set_scope(&mut self, ranges: Vec<Range<usize>>, cx: &mut Context<Self>) {
        let style = HighlightStyle {
            background_color: Some(color(theme::ELEVATED).into()),
            ..HighlightStyle::default()
        };
        let marks = ranges
            .into_iter()
            .map(|r| TextDecoration::new(r, style))
            .collect();
        match &self.scope {
            Some(scope) => scope.set(marks, cx),
            None => {
                self.scope = Some(self.state.update(cx, |state, cx| {
                    state.create_decorations_collection(marks, cx)
                }))
            }
        }
    }

    fn unscope(&mut self, cx: &mut Context<Self>) {
        if let Some(scope) = self.scope.take() {
            scope.clear(cx);
        }
    }

    fn toggle_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replacing = !self.replacing;
        let field = if self.replacing {
            &self.replacement
        } else {
            &self.find
        };
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    fn enter(&mut self, action: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if !self.replacement.focus_handle(cx).is_focused(window) {
            self.step(!action.shift, cx);
        } else if action.secondary {
            self.replace_all(window, cx);
        } else {
            self.replace_one(window, cx);
        }
    }

    /// Tab goes between the two fields.
    fn tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.replacing || !self.can_replace(cx) {
            return;
        }
        let field = if self.find.focus_handle(cx).is_focused(window) {
            &self.replacement
        } else {
            &self.find
        };
        field.update(cx, |field, cx| field.focus(window, cx));
    }

    fn counter(&self) -> SharedString {
        match (self.current, self.ranges.len()) {
            (_, 0) => "No results".into(),
            (Some(k), total) => format!("{} of {total}", k + 1).into(),
            (None, total) => format!("? of {total}").into(),
        }
    }
}

/// A field with what sits at its right end, in one box.
fn field(
    id: &'static str,
    input: &Entity<InputState>,
    window: &Window,
    cx: &Context<FindBar>,
) -> Stateful<Div> {
    let focused = input.focus_handle(cx).is_focused(window);
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h(size(theme::SEARCH_INPUT_HEIGHT))
        .pl(size(theme::SPACE_6))
        .pr(size(theme::SPACE_2))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_2))
        .bg(color(theme::SUNKEN))
        .border_1()
        .border_color(color(if focused {
            theme::PRIMARY
        } else {
            theme::BORDER_STRONG
        }))
        .rounded(size(theme::RADIUS_FIELD))
        .child(
            div().flex_1().min_w_0().child(
                Input::new(input)
                    .appearance(false)
                    .px_0()
                    .h(size(theme::SEARCH_INPUT_HEIGHT - 4.))
                    .text_size(size(theme::TEXT_SM)),
            ),
        )
}

/// An icon button; faded and inert unless `enabled`.
fn button(
    id: &'static str,
    icon: Codicon,
    label: &'static str,
    enabled: bool,
    cx: &mut Context<FindBar>,
    run: impl Fn(&mut FindBar, &mut Window, &mut Context<FindBar>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(size(theme::ICON_BUTTON_SIZE_SMALL))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .aria_label(label)
        .child(codicon(icon, theme::ICON_SIZE_SMALL, theme::FOREGROUND))
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .map(|el| {
            if enabled {
                el.cursor_pointer()
                    .hover(|el| el.bg(color(theme::SELECTED)))
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, window, cx| run(this, window, cx)),
                    )
            } else {
                el.opacity(theme::DISABLED_OPACITY)
            }
        })
        .test_support()
}

impl Render for FindBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return Empty.into_any_element();
        }
        let found = !self.ranges.is_empty();
        let can_replace = self.can_replace(cx);
        let replacing = self.replacing && can_replace;
        let can_scope = self.scope.is_some() || !self.state.read(cx).selected_range().is_empty();
        let error = match &self.matcher {
            Some(Err(error)) => Some(SharedString::from(error.clone())),
            _ => None,
        };
        let counter = self.counter();
        let missing = self.matcher.is_some() && !found;

        let find = field("file-find-box", &self.find, window, cx)
            .child(
                toggle(
                    "file-find-case",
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
                    "file-find-word",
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
                    "file-find-regex",
                    "Use Regular Expression",
                    Codicon::Regex,
                    self.query.regex,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.query.regex = !this.query.regex;
                    this.search(cx);
                }))
                .test_support(),
            );
        // As wide in both rows, so the two fields line up.
        let side = || {
            div()
                .w(size(theme::FILE_FIND_SIDE_WIDTH))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_2))
        };
        let row = || div().flex().items_center().gap(size(theme::SPACE_6));
        let find_row = row().child(find).child(
            side()
                .child(
                    div()
                        .id("file-find-count")
                        .aria_label(counter.clone())
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(color(if missing {
                            theme::DANGER
                        } else {
                            theme::FOREGROUND
                        }))
                        .child(counter)
                        .test_support(),
                )
                .child(button(
                    "file-find-prev",
                    Codicon::ArrowUp,
                    "Previous Match (Shift Enter)",
                    found,
                    cx,
                    |this, _, cx| this.step(false, cx),
                ))
                .child(button(
                    "file-find-next",
                    Codicon::ArrowDown,
                    "Next Match (Enter)",
                    found,
                    cx,
                    |this, _, cx| this.step(true, cx),
                ))
                .child(if can_scope {
                    toggle(
                        "file-find-scope",
                        "Find in Selection",
                        Codicon::ListSelection,
                        self.scope.is_some(),
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_scope(cx)))
                    .test_support()
                    .into_any_element()
                } else {
                    button(
                        "file-find-scope",
                        Codicon::ListSelection,
                        "Find in Selection",
                        false,
                        cx,
                        |_, _, _| {},
                    )
                    .into_any_element()
                })
                .child(button(
                    "file-find-close",
                    Codicon::Close,
                    "Close (Escape)",
                    true,
                    cx,
                    |this, window, cx| this.close(window, cx),
                )),
        );
        let replace_row = replacing.then(|| {
            row()
                .child(
                    field("file-replace-box", &self.replacement, window, cx).child(
                        toggle(
                            "file-replace-case",
                            "Preserve Case",
                            Codicon::PreserveCase,
                            self.preserve_case,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.preserve_case = !this.preserve_case;
                            cx.notify();
                        }))
                        .test_support(),
                    ),
                )
                .child(
                    side()
                        .child(button(
                            "file-replace-one",
                            Codicon::Replace,
                            "Replace (Enter)",
                            found,
                            cx,
                            |this, window, cx| this.replace_one(window, cx),
                        ))
                        .child(button(
                            "file-replace-all",
                            Codicon::ReplaceAll,
                            if cfg!(target_os = "macos") {
                                "Replace All (\u{2318} Enter)"
                            } else {
                                "Replace All (Ctrl Enter)"
                            },
                            found,
                            cx,
                            |this, window, cx| this.replace_all(window, cx),
                        )),
                )
        });
        let chevron = can_replace.then(|| {
            div()
                .id("file-find-toggle-replace")
                .w(size(theme::FILE_FIND_CHEVRON_WIDTH))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_FIELD))
                .cursor_pointer()
                .hover(|el| el.bg(color(theme::SELECTED)))
                .aria_label("Toggle Replace")
                .child(codicon(
                    if replacing {
                        Codicon::ChevronDown
                    } else {
                        Codicon::ChevronRight
                    },
                    theme::ICON_SIZE_SMALL,
                    theme::FOREGROUND,
                ))
                .tooltip(|window, cx| Tooltip::new("Toggle Replace").build(window, cx))
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_replace(window, cx)),
                )
                .test_support()
        });
        div()
            .id("file-find")
            .absolute()
            .top_0()
            .right(size(theme::SPACE_16))
            .w(size(theme::FILE_FIND_WIDTH))
            .max_w(relative(1.))
            .p(size(theme::SPACE_4))
            .flex()
            .gap(size(theme::SPACE_4))
            .rounded_b(size(theme::RADIUS_FIELD))
            .border_1()
            .border_t_0()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .font_family(cx.global::<Fonts>().ui.clone())
            .text_size(size(theme::TEXT_SM))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(|this, _: &IndentInline, window, cx| this.tab(window, cx)))
            .on_action(cx.listener(|this, _: &OutdentInline, window, cx| this.tab(window, cx)))
            .children(chevron)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(size(theme::SPACE_4))
                    .child(find_row)
                    .when_some(error, |el, error| {
                        el.child(
                            div()
                                .id("file-find-error")
                                .aria_label(error.clone())
                                .text_color(color(theme::DANGER))
                                .child(error)
                                .test_support(),
                        )
                    })
                    .children(replace_row),
            )
            .test_support()
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use gpui_kit::base::input::{Replace, Search};

    use crate::edit_commands::tests::{
        act, numbered, open, open_read_only, press, ranges, run, select, text, type_in,
    };
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present};

    fn count(cx: &mut TestAppContext, o: &Opened) -> String {
        label(cx, o.window, "file-find-count")
    }

    /// `a.rs` holding `body`, with the bar opened from its start.
    fn finding(cx: &mut TestAppContext, body: &str) -> Opened {
        let body = body.to_owned();
        let o = open_proj(cx, move |p| write(p, "a.rs", &body));
        open(cx, &o, "a.rs");
        select(cx, &o, &[(0..0, false)]);
        run(cx, &o, Search);
        assert!(present(cx, o.window, "file-find"));
        o
    }

    /// Types `text` over what the find field holds.
    fn query(cx: &mut TestAppContext, o: &Opened, text: &str) {
        run(cx, o, Search);
        type_in(cx, o, text);
    }

    /// How far the cursor's line is from the middle of the view, in lines.
    fn off_middle(cx: &mut TestAppContext, o: &Opened) -> f64 {
        act(cx, o, |s, _, cx| {
            let editors = s.editors.read(cx);
            let state = editors.doc(s.active_doc().unwrap()).unwrap().state.read(cx);
            let line = f64::from(state.line_height().unwrap().as_f32());
            let view = f64::from(state.input_bounds().size.height.as_f32());
            let top = f64::from(state.scroll_offset().y.as_f32());
            let row = f64::from(state.cursor_position().line);
            (row + 0.5) + (top - view / 2.) / line
        })
    }

    #[gpui_kit::test]
    #[allow(clippy::single_range_in_vec_init)]
    fn typing_counts_and_enter_steps_around(cx: &mut TestAppContext) {
        let o = finding(cx, "foo bar\nfoo\nFoo\n");
        query(cx, &o, "foo");
        assert_eq!(count(cx, &o), "1 of 3");
        assert_eq!(ranges(cx, &o), [0..3]);
        press(cx, &o, "enter");
        press(cx, &o, "enter");
        assert_eq!(count(cx, &o), "3 of 3");
        press(cx, &o, "enter");
        assert_eq!(count(cx, &o), "1 of 3", "around the end");
        press(cx, &o, "shift-enter");
        assert_eq!(count(cx, &o), "3 of 3");
        click(cx, o.window, "file-find-prev");
        assert_eq!(count(cx, &o), "2 of 3");
        click(cx, o.window, "file-find-next");
        assert_eq!(ranges(cx, &o), [12..15]);
        type_in(cx, &o, "x");
        assert_eq!(count(cx, &o), "No results");
        assert_eq!(text(cx, &o), "foo bar\nfoo\nFoo\n", "the file is as it was");
        // Away from a match there is no current one.
        query(cx, &o, "foo");
        select(cx, &o, &[(5..5, false)]);
        assert_eq!(count(cx, &o), "? of 3");
    }

    #[gpui_kit::test]
    #[allow(clippy::single_range_in_vec_init)]
    fn escape_closes_from_the_field_and_from_the_text(cx: &mut TestAppContext) {
        let o = finding(cx, "foo bar\nfoo\n");
        query(cx, &o, "foo");
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "file-find"));
        assert_eq!(ranges(cx, &o), [0..3], "the match stays selected");
        type_in(cx, &o, "x");
        assert_eq!(text(cx, &o), "x bar\nfoo\n", "the text has the focus");
        run(cx, &o, Search);
        select(cx, &o, &[(0..0, false)]);
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "file-find"));
        run(cx, &o, Search);
        click(cx, o.window, "file-find-close");
        assert!(!present(cx, o.window, "file-find"));
    }

    #[gpui_kit::test]
    fn the_match_is_in_the_middle_of_the_view(cx: &mut TestAppContext) {
        let o = finding(cx, &numbered(400).replace("200", "200 here"));
        query(cx, &o, "here");
        assert_eq!(count(cx, &o), "1 of 1");
        assert!(off_middle(cx, &o).abs() < 1., "{}", off_middle(cx, &o));
        query(cx, &o, "30");
        for _ in 0..3 {
            press(cx, &o, "enter");
            assert!(off_middle(cx, &o).abs() < 1., "{}", off_middle(cx, &o));
        }
    }

    #[gpui_kit::test]
    fn it_opens_with_the_selection_or_the_word(cx: &mut TestAppContext) {
        let o = finding(cx, "one two\ntwo\n");
        press(cx, &o, "escape");
        select(cx, &o, &[(5..5, false)]);
        run(cx, &o, Search);
        assert_eq!(count(cx, &o), "? of 2", "the cursor stays in its word");
        press(cx, &o, "escape");
        select(cx, &o, &[(0..3, false)]);
        run(cx, &o, Search);
        assert_eq!(count(cx, &o), "1 of 1");
    }

    #[gpui_kit::test]
    fn the_options_narrow_the_matches(cx: &mut TestAppContext) {
        let o = finding(cx, "foo food Foo f.o\n");
        query(cx, &o, "foo");
        assert_eq!(count(cx, &o), "1 of 3");
        click(cx, o.window, "file-find-case");
        assert_eq!(count(cx, &o), "1 of 2");
        click(cx, o.window, "file-find-word");
        assert_eq!(count(cx, &o), "1 of 1");
        click(cx, o.window, "file-find-regex");
        query(cx, &o, "f.o");
        // "f" alone went to the last word already.
        assert_eq!(count(cx, &o), "2 of 2");
        query(cx, &o, "(");
        assert!(present(cx, o.window, "file-find-error"));
        assert_eq!(count(cx, &o), "No results");
    }

    #[gpui_kit::test]
    #[allow(clippy::single_range_in_vec_init)]
    fn replace_goes_on_and_replace_all_is_one_undo(cx: &mut TestAppContext) {
        let o = finding(cx, "foo Foo\nfoo\n");
        query(cx, &o, "foo");
        assert!(!present(cx, o.window, "file-replace-box"));
        click(cx, o.window, "file-find-toggle-replace");
        type_in(cx, &o, "quux");
        press(cx, &o, "enter");
        assert_eq!(text(cx, &o), "quux Foo\nfoo\n");
        assert_eq!(count(cx, &o), "1 of 2");
        assert_eq!(ranges(cx, &o), [5..8]);
        click(cx, o.window, "file-replace-case");
        click(cx, o.window, "file-replace-all");
        assert_eq!(text(cx, &o), "quux Quux\nquux\n");
        assert_eq!(count(cx, &o), "No results");
        let modified = act(cx, &o, |s, _, cx| {
            !s.editors.read(cx).modified_ids().is_empty()
        });
        assert!(modified);
        press(cx, &o, "escape");
        run(cx, &o, gpui_kit::base::input::Undo);
        assert_eq!(text(cx, &o), "quux Foo\nfoo\n");
        run(cx, &o, gpui_kit::base::input::Undo);
        assert_eq!(text(cx, &o), "foo Foo\nfoo\n");
    }

    #[gpui_kit::test]
    fn tab_goes_between_the_fields(cx: &mut TestAppContext) {
        let o = finding(cx, "ab ab\n");
        run(cx, &o, Replace);
        type_in(cx, &o, "ab");
        press(cx, &o, "tab");
        type_in(cx, &o, "c");
        press(cx, &o, "shift-tab");
        press(cx, &o, "enter");
        assert_eq!(count(cx, &o), "2 of 2");
        press(cx, &o, "tab");
        press(cx, &o, "secondary-enter");
        assert_eq!(text(cx, &o), "c c\n");
    }

    #[gpui_kit::test]
    fn find_in_selection_keeps_to_it(cx: &mut TestAppContext) {
        let o = finding(cx, "ab ab\nab ab\nab\n");
        query(cx, &o, "ab");
        select(cx, &o, &[(6..11, false)]);
        click(cx, o.window, "file-find-scope");
        assert_eq!(count(cx, &o), "? of 2");
        click(cx, o.window, "file-find-toggle-replace");
        type_in(cx, &o, "xyz");
        click(cx, o.window, "file-replace-all");
        assert_eq!(text(cx, &o), "ab ab\nxyz xyz\nab\n");
        click(cx, o.window, "file-find-scope");
        assert!(count(cx, &o).ends_with("of 3"));
    }

    #[gpui_kit::test]
    fn a_read_only_file_is_searched_but_not_replaced(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "ab ab\n"));
        open_read_only(cx, &o, "a.rs");
        select(cx, &o, &[(0..2, false)]);
        run(cx, &o, Replace);
        assert_eq!(count(cx, &o), "1 of 2");
        assert!(!present(cx, o.window, "file-replace-box"));
        assert!(!present(cx, o.window, "file-find-toggle-replace"));
    }

    #[gpui_kit::test]
    fn a_file_read_again_is_searched_again(cx: &mut TestAppContext) {
        let o = finding(cx, "ab ab ab ab\n");
        query(cx, &o, "ab");
        assert_eq!(count(cx, &o), "1 of 4");
        act(cx, &o, |s, window, cx| {
            let id = s.active_doc().unwrap();
            s.editors.update(cx, |e, cx| {
                std::fs::write(&e.doc(id).unwrap().path, "ab\n").unwrap();
                e.reload(id, window, cx);
            })
        });
        assert!(count(cx, &o).ends_with("of 1"), "{}", count(cx, &o));
    }
}
