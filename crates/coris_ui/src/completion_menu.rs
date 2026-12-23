//! Completion with imports and placeholders (`specs/075-lsp-code-edits` US4).
//! The list is Coris's own, as the editor component's can neither tell the
//! selected item nor add an import (R13): the component only says when a
//! character that opens it was typed.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use coris_lsp::Edit;
use coris_lsp::completion::{CompletionItem, CompletionList, Resolved, filter};
use coris_lsp::snippet::{Placeholders, parse};
use coris_project::doc::SavedMark;
use coris_project::edit::Sel;
use gpui_kit::base::input::{Enter, Escape, IndentInline, MoveDown, MoveUp, OutdentInline};
use gpui_kit::component::input::{
    EditorState, InputEditsEvent, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, Context, Div, Entity, Focusable as _, HighlightStyle,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Role, ScrollStrategy,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, Subscription, Task,
    TestSupportExt as _, UniformListScrollHandle, Window, div, point, px, uniform_list,
};

use crate::Shell;
use crate::code_actions::{below, place_of, server_docs, settle};
use crate::editor::DocId;
use crate::lsp::word_at;
use crate::theme::{self, color, size};
use crate::toast::{self, Toast};
use crate::widgets::Fonts;

/// The most items listed after filtering.
const ITEMS: usize = 200;
/// How long an item is selected before the server is asked about it.
const REST: Duration = Duration::from_millis(100);
/// How long accepting an item waits for its import (FR-013).
const IMPORT: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(crate) struct Completing {
    /// A character that opens the list was typed: set by the component's
    /// hook, until [`Shell::complete`] has run.
    pub(crate) typed: Rc<Cell<bool>>,
    /// Where the list belongs. Another place, or text, closes it.
    at: Option<Place>,
    asking: Option<Task<()>>,
    /// The last answer: a longer word is narrowed from it.
    answer: Option<Answer>,
    menu: Option<Menu>,
    resolving: Option<Resolving>,
    accepting: Option<Accepting>,
    placing: Option<Placing>,
}

/// A cursor in a text of this length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) doc: DocId,
    pub(crate) cursor: usize,
    len: usize,
}

struct Answer {
    doc: DocId,
    /// Where the word begins.
    start: usize,
    list: Rc<CompletionList>,
    /// What the server said of single items, by their place in the list.
    resolved: HashMap<usize, Result<Resolved, String>>,
}

struct Menu {
    query: String,
    /// Places in the answer's list, best first; never empty.
    shown: Vec<usize>,
    selected: usize,
    scroll: UniformListScrollHandle,
    _blur: Subscription,
}

/// The server is asked about one item of the answer.
struct Resolving {
    item: usize,
    /// It has rested long enough.
    sent: bool,
    _task: Task<()>,
}

/// An item was accepted before the server said what it brings.
struct Accepting {
    item: usize,
    _late: Task<()>,
    _keys: Subscription,
}

/// The placeholders of the last item accepted.
struct Placing {
    doc: DocId,
    set: Placeholders,
    /// The text without the item: once Undo is back at it, they are gone.
    before: SavedMark,
    marks: RangeDecorationCollection,
    _edits: Subscription,
}

/// The keys that the list, the parameter popover and the placeholders take
/// before the text does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Enter,
    Tab,
    BackTab,
    Up,
    Down,
    Escape,
}

impl Shell {
    /// `key` in the text of `id`; one press goes to the first that is open.
    /// `false`: to the text itself.
    pub(crate) fn take_key(
        &mut self,
        id: DocId,
        key: Key,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let composing = |d: &crate::editor::OpenDoc| d.state.read(cx).is_composing();
        if self.editors.read(cx).doc(id).is_none_or(composing) {
            return false;
        }
        self.list_key(id, key, window, cx)
            || self.hint_key(id, key, cx)
            || self.place_key(id, key, cx)
    }

    fn list_key(
        &mut self,
        id: DocId,
        key: Key,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.completing.at.is_none_or(|at| at.doc != id) {
            return false;
        }
        let Some(menu) = &self.completing.menu else {
            return false;
        };
        let (at, count) = (menu.selected, menu.shown.len());
        match key {
            Key::Enter | Key::Tab => self.accept(window, cx),
            Key::Up => self.select_item((at + count - 1) % count, window, cx),
            Key::Down => self.select_item((at + 1) % count, window, cx),
            Key::Escape => self.close_list(cx),
            Key::BackTab => return false,
        }
        true
    }

    fn place_key(&mut self, id: DocId, key: Key, cx: &mut Context<Self>) -> bool {
        let Some(placing) = self.completing.placing.as_mut().filter(|p| p.doc == id) else {
            return false;
        };
        let (places, on) = match key {
            Key::Tab => placing.set.step(true),
            Key::BackTab => placing.set.step(false),
            Key::Escape => {
                self.end_placing(cx);
                return true;
            }
            Key::Enter | Key::Up | Key::Down => return false,
        };
        if !on {
            self.end_placing(cx);
        }
        self.editors.update(cx, |editors, cx| {
            if let Some(doc) = editors.doc(id) {
                let places = places.into_iter().map(|place| (place, false)).collect();
                doc.state
                    .update(cx, |state, cx| state.set_selections(places, cx));
            }
        });
        self.mark_places(cx);
        true
    }

    pub(crate) fn place(&self, id: DocId, cx: &App) -> Option<(Place, Entity<EditorState>)> {
        let state = self.editors.read(cx).doc(id)?.state.clone();
        let text = state.read(cx);
        let place = Place {
            doc: id,
            cursor: text.cursor(),
            len: text.text().len(),
        };
        Some((place, state))
    }

    /// Opens the list for the word before the cursor: from the last answer
    /// while that still holds, else the server is asked.
    pub(crate) fn complete(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        self.completing.typed.set(false);
        self.close_list(cx);
        let Some((place, state)) = self.place(id, cx) else {
            return;
        };
        if self.active_doc() != Some(id) || !state.focus_handle(cx).is_focused(window) {
            return;
        }
        let text = state.read(cx).value();
        let start = word_at(&text, place.cursor).start.min(place.cursor);
        self.completing.at = Some(place);
        // A server that is still reading the project may say nothing at first.
        let whole = |l: &CompletionList| !l.incomplete && !l.items.is_empty();
        let same = |a: &Answer| (a.doc, a.start) == (id, start) && whole(&a.list);
        if self.completing.answer.as_ref().is_some_and(same) {
            return self.show_list(window, cx);
        }
        self.completing.answer = None;
        let path = self.editors.read(cx).doc(id).map(|d| d.path.clone());
        let path = path.unwrap_or_default();
        // The edit that asks has not reached the servers yet.
        self.lsp.update(cx, |lsp, _| lsp.tell(&path, &text));
        let registry = &self.lsp.read(cx).registry;
        let trigger = text[..start].chars().next_back().map(String::from);
        let trigger = trigger
            .filter(|c| start == place.cursor && registry.completion_triggers(&path).contains(c));
        let Some(asked) = registry.completion(&path, place.cursor, trigger.as_deref()) else {
            return;
        };
        self.completing.asking = Some(cx.spawn_in(window, async move |this, cx| {
            let list = asked.await.unwrap_or_default();
            this.update_in(cx, |this, window, cx| {
                let now = this.place(id, cx).map(|(place, _)| place);
                if now != this.completing.at || !state.focus_handle(cx).is_focused(window) {
                    return;
                }
                this.completing.answer = Some(Answer {
                    doc: id,
                    start,
                    list: Rc::new(list),
                    resolved: HashMap::new(),
                });
                this.show_list(window, cx);
            })
            .ok();
        }));
    }

    fn show_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(at), Some(answer)) = (self.completing.at, &self.completing.answer) else {
            return;
        };
        let Some((_, state)) = self.place(at.doc, cx) else {
            return;
        };
        let query = state.read(cx).value()[answer.start..at.cursor].to_owned();
        let mut shown = filter(&answer.list.items, &query);
        shown.truncate(ITEMS);
        if shown.is_empty() {
            return;
        }
        let focus = state.focus_handle(cx);
        self.completing.menu = Some(Menu {
            query,
            shown,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            _blur: cx.on_blur(&focus, window, |this, _, cx| this.close_list(cx)),
        });
        self.select_item(0, window, cx);
    }

    fn select_item(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.completing.menu else {
            return;
        };
        menu.selected = row;
        menu.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        let item = menu.shown[row];
        self.resolve(item, REST, window, cx);
        cx.notify();
    }

    /// Asks the server about `item` after `rest`, unless it was asked.
    fn resolve(
        &mut self,
        item: usize,
        rest: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(answer) = &self.completing.answer else {
            return;
        };
        if answer.resolved.contains_key(&item) {
            self.completing.resolving = None;
            return;
        }
        let (doc, list) = (answer.doc, answer.list.clone());
        let task = cx.spawn_in(window, async move |this, cx| {
            if !rest.is_zero() {
                cx.background_executor().timer(rest).await;
            }
            let asked = this.update(cx, |this, cx| {
                let path = this.editors.read(cx).doc(doc)?.path.clone();
                if let Some(resolving) = &mut this.completing.resolving {
                    resolving.sent = true;
                }
                let registry = &this.lsp.read(cx).registry;
                registry.resolve_completion(&path, &list.items[item])
            });
            let Ok(Some(asked)) = asked else { return };
            let resolved = asked.await;
            this.update_in(cx, |this, window, cx| {
                if let Some(answer) = &mut this.completing.answer {
                    answer.resolved.insert(item, resolved);
                }
                if (this.completing.accepting.as_ref()).is_some_and(|a| a.item == item) {
                    this.insert_accepted(window, cx);
                }
                cx.notify();
            })
            .ok();
        });
        self.completing.resolving = Some(Resolving {
            item,
            sent: rest.is_zero(),
            _task: task,
        });
    }

    fn close_list(&mut self, cx: &mut Context<Self>) {
        self.completing.asking = None;
        self.completing.accepting = None;
        self.completing.resolving = None;
        if self.completing.menu.take().is_some() {
            cx.notify();
        }
    }

    /// Enter or Tab on the selected item: it goes in once the server has said
    /// what it brings, or after [`IMPORT`] without that.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.completing.menu.take() else {
            return;
        };
        cx.notify();
        let item = menu.shown[menu.selected];
        let Some(answer) = &self.completing.answer else {
            return;
        };
        if answer.resolved.contains_key(&item) {
            return self.insert(item, window, cx);
        }
        let asked = |r: &Resolving| r.item == item && r.sent;
        if !self.completing.resolving.as_ref().is_some_and(asked) {
            self.resolve(item, Duration::ZERO, window, cx);
        }
        let late = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(IMPORT).await;
            this.update_in(cx, |this, window, cx| this.insert_accepted(window, cx))
                .ok();
        });
        // Typing goes on behind the item, not in the middle of the wait.
        let shell = cx.entity().downgrade();
        let keys = cx.intercept_keystrokes(move |_, window, cx| {
            shell
                .update(cx, |this, cx| this.insert_accepted(window, cx))
                .ok();
        });
        self.completing.accepting = Some(Accepting {
            item,
            _late: late,
            _keys: keys,
        });
    }

    fn insert_accepted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(accepting) = self.completing.accepting.take() {
            self.insert(accepting.item, window, cx);
        }
    }

    /// Puts `item` of the last answer in: its text, its import and its
    /// placeholders as one undo step (US4.1).
    fn insert(&mut self, item: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.completing.resolving = None;
        let (Some(at), Some(mut answer)) =
            (self.completing.at.take(), self.completing.answer.take())
        else {
            return;
        };
        let Some((now, state)) = self.place(at.doc, cx) else {
            return;
        };
        if now != at {
            return;
        }
        let resolved = answer.resolved.remove(&item);
        let item = &answer.list.items[item];
        let text = state.read(cx).value();
        let from = item.replace.as_ref().map_or(answer.start, |r| r.start);
        let from = from.min(answer.start);
        let extra = match resolved {
            Some(Ok(resolved)) => split_extra(resolved.extra, &text, from..at.cursor),
            Some(Err(why)) => Err(why),
            None => Err(format!("{} did not answer in time", answer.list.server)),
        };
        let (above, below) = extra.clone().unwrap_or_default();

        let line = text[..from].rfind('\n').map_or(0, |at| at + 1);
        let indent = text[line..].len() - text[line..].trim_start_matches([' ', '\t']).len();
        let indent = &text[line..(line + indent).min(from)];
        let snippet = item.snippet.then(|| {
            let unit = self.editors.read(cx).doc(at.doc).map(|d| d.indent);
            match unit.filter(|unit| !unit.tabs) {
                Some(unit) => parse(&item.insert.replace('\t', &" ".repeat(unit.size)), indent),
                None => parse(&item.insert, indent),
            }
        });
        let snippet = snippet.flatten();
        let new = match &snippet {
            Some(snippet) => snippet.text.clone(),
            None => item.insert.replace("\r\n", "\n"),
        };
        let added: usize = above.iter().map(|e| e.text.len()).sum();
        let removed: usize = above.iter().map(|e| e.range.len()).sum();
        let start = from + added - removed;
        let set = snippet.as_ref().and_then(|s| Placeholders::new(s, start));
        let end = start + new.len();
        let selections = match (&set, &snippet) {
            (Some(set), _) => set.active().to_vec(),
            (None, Some(snippet)) => {
                let last = snippet.stops.iter().flat_map(|s| &s.ranges);
                last.map(|r| start + r.start..start + r.end).collect()
            }
            _ => std::iter::once(end..end).collect(),
        };
        let main = above.len();
        let whole = std::iter::once(Edit {
            range: from..at.cursor,
            text: new,
        });
        let edits: Vec<Edit> = above.into_iter().chain(whole).chain(below).collect();

        // The editor makes one edit of all; the outer places follow the real
        // ones, from the last to the first.
        let mut outer = self.completing.placing.take().filter(|p| p.doc == at.doc);
        let back: Vec<Edit> = edits.iter().rev().cloned().collect();
        outer.take_if(|outer| !outer.set.edited(&back));
        let edits: Vec<_> = edits.into_iter().map(|e| (e.range, e.text)).collect();
        let selections = selections.into_iter().map(|r| Sel::new(r, false)).collect();
        self.editors.update(cx, |editors, cx| {
            editors.insert_item(at.doc, &edits, main, selections, window, cx)
        });
        let set = match (outer.map(|o| o.set), set) {
            (Some(outer), Some(set)) => Some(outer.nest(set)),
            (outer, set) => set.or(outer),
        };
        if let Some(set) = set {
            self.start_placing(at.doc, set, SavedMark::new(&text), &state, cx);
        }
        if let Err(why) = extra {
            let message = Toast::warning("Inserted without its import");
            toast::show(message.detail(why).wrap(), window, cx);
        }
        cx.notify();
    }

    fn start_placing(
        &mut self,
        doc: DocId,
        set: Placeholders,
        before: SavedMark,
        state: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) {
        let marks = state.update(cx, |state, cx| {
            state.create_range_decorations_collection(Vec::new(), cx)
        });
        let edits = cx.subscribe(state, |this, state, event: &InputEditsEvent, cx| {
            let edits = event.edits().iter().map(|(edit, after)| Edit {
                range: edit.start_byte..edit.old_end_byte,
                text: after.slice(edit.start_byte..edit.new_end_byte).to_string(),
            });
            let edits: Vec<Edit> = edits.collect();
            let Some(placing) = &mut this.completing.placing else {
                return;
            };
            let undone = !placing.before.is_modified(&state.read(cx).value());
            if undone || !placing.set.edited(&edits) {
                this.end_placing(cx);
            }
            this.mark_places(cx);
        });
        self.completing.placing = Some(Placing {
            doc,
            set,
            before,
            marks,
            _edits: edits,
        });
        self.mark_places(cx);
    }

    fn end_placing(&mut self, cx: &mut Context<Self>) {
        if let Some(placing) = self.completing.placing.take() {
            placing.marks.dispose(cx);
            cx.notify();
        }
    }

    /// Paints the active places, and the waiting ones with an outline.
    fn mark_places(&self, cx: &mut Context<Self>) {
        let Some(placing) = &self.completing.placing else {
            return;
        };
        let mark = |range: &Range<usize>, style, tint| {
            let mark = RangeDecoration::new(range.clone()).with_style(style);
            mark.with_color(color(tint).into())
        };
        let mut marks = Vec::new();
        for place in placing.set.waiting() {
            marks.push(mark(place, RangeDecorationStyle::Fill, theme::SELECTED));
            marks.push(mark(
                place,
                RangeDecorationStyle::Frame,
                theme::BORDER_STRONG,
            ));
        }
        for place in placing.set.active() {
            marks.push(mark(place, RangeDecorationStyle::Fill, theme::PRIMARY_TINT));
        }
        placing.marks.set(marks, cx);
    }

    /// The text, a cursor or the tab may have changed: a list of another
    /// place closes, and placeholders the cursor left are gone (US4.3).
    pub(crate) fn follow_completion(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.completing.at
            && !self.completing.typed.get()
        {
            let now = self.place(at.doc, cx).map(|(place, _)| place);
            if now != Some(at) || self.active_doc() != Some(at.doc) {
                self.completing.at = None;
                self.completing.answer = None;
                self.close_list(cx);
            }
        }
        let Some(placing) = &mut self.completing.placing else {
            return;
        };
        let doc = self.editors.read(cx).doc(placing.doc);
        let cursors = doc.map(|d| d.state.read(cx).selections());
        let cursors = cursors.unwrap_or_default().into_iter().map(|(r, _)| r);
        let cursors: Vec<_> = cursors.collect();
        if cursors.is_empty() || !placing.set.moved(&cursors) {
            self.end_placing(cx);
        } else {
            self.mark_places(cx);
        }
    }

    /// The list under the word, with the docs of the selected item beside it.
    pub(crate) fn render_completions(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let completing = &self.completing;
        let (Some(menu), Some(at), Some(answer)) =
            (&completing.menu, completing.at, &completing.answer)
        else {
            return Vec::new();
        };
        let Some((_, state)) = self.place(at.doc, cx) else {
            return Vec::new();
        };
        let place = place_of(&state, answer.start, cx);
        let settle = settle(&state, answer.start, place.map(|p| p.origin), cx);
        let mut out = vec![settle.into_any_element()];
        let Some(place) = place else { return out };

        let font = self.editors.read(cx).font_size();
        let scaled = |token| theme::scaled(token, font);
        let rows = menu.shown.len().min(theme::COMPLETION_ROWS);
        let height = scaled(theme::COMPLETION_ROW_HEIGHT) * rows as f32;
        let list = uniform_list(
            "completions",
            menu.shown.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.filter_map(|row| this.render_item(row, cx)).collect()
            }),
        )
        .track_scroll(&menu.scroll)
        .h(height);
        let frame = |id: &'static str| {
            div()
                .id(id)
                .py(px(theme::SPACE_4))
                .rounded(size(theme::RADIUS_CARD))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::ELEVATED))
                .shadow_lg()
                .occlude()
        };
        let list = frame("completion-list")
            .role(Role::ListBox)
            .aria_label("Completions")
            .w(scaled(theme::COMPLETION_WIDTH))
            .child(list)
            .test_support();

        let item = menu.shown[menu.selected];
        let docs = match answer.resolved.get(&item) {
            Some(Ok(resolved)) => resolved.docs.clone(),
            _ => None,
        };
        let docs = docs.or_else(|| answer.list.items[item].documentation.clone());
        let docs = docs.filter(|docs| !docs.trim().is_empty());
        let view = window.viewport_size();
        let gap = px(theme::SPACE_4);
        let beside =
            place.left() + scaled(theme::COMPLETION_WIDTH + theme::COMPLETION_DOCS_WIDTH) + gap
                <= view.width;
        let docs = docs.map(|docs| {
            // Below the list only the first line has room.
            let docs = match beside {
                true => docs,
                false => docs.lines().next().unwrap_or_default().to_owned(),
            };
            frame("completion-docs")
                .aria_label(docs.clone())
                .w(scaled(theme::COMPLETION_DOCS_WIDTH))
                .max_h(scaled(theme::COMPLETION_ROW_HEIGHT) * theme::COMPLETION_ROWS as f32)
                .overflow_y_scroll()
                .px(size(theme::SPACE_10))
                .text_color(color(theme::FOREGROUND))
                .child(server_docs(
                    SharedString::from(format!("completion-docs-{item}")),
                    docs,
                    font,
                    cx,
                ))
                .test_support()
        });
        let popup = div()
            .flex()
            .items_start()
            .gap(gap)
            .when(!beside, |row| row.flex_col())
            .child(list)
            .children(docs)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_list(cx)));
        // Above the line when there is no room below it.
        let tall = height + px(theme::SPACE_4 * 2. + theme::SPACE_8);
        let up = place.bottom() + tall > view.height && place.top() > tall;
        let top = if up {
            place.top() - tall
        } else {
            place.bottom()
        };
        let left = place.left() - px(theme::SPACE_10) - scaled(theme::COMPLETION_KIND_WIDTH);
        out.push(below(point(left.max(px(0.)), top), popup));
        out
    }

    fn render_item(&self, row: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (menu, answer) = (
            self.completing.menu.as_ref()?,
            self.completing.answer.as_ref()?,
        );
        let item: &CompletionItem = answer.list.items.get(*menu.shown.get(row)?)?;
        let selected = row == menu.selected;
        let font = self.editors.read(cx).font_size();
        let scaled = |token| theme::scaled(token, font);
        let name = match item.kind.is_empty() {
            true => item.label.clone(),
            false => format!("{}, {}", item.label, item.kind),
        };
        let matched = HighlightStyle::color(color(theme::PRIMARY).into());
        let matched = matches(&item.label, &menu.query)
            .into_iter()
            .map(|range| (range, matched));
        let from = item.from.clone().or_else(|| item.detail.clone());
        let el = div()
            .id(SharedString::from(format!("completion-{row}")))
            .role(Role::ListBoxOption)
            .aria_label(name)
            .aria_selected(selected)
            .w_full()
            .h(scaled(theme::COMPLETION_ROW_HEIGHT))
            .px(px(theme::SPACE_10))
            .flex()
            .items_center()
            .gap(px(theme::SPACE_8))
            .cursor_pointer()
            .when(selected, |el| el.bg(color(theme::SELECTED)))
            .child(
                div()
                    .w(scaled(theme::COMPLETION_KIND_WIDTH))
                    .flex_shrink_0()
                    .text_size(scaled(theme::TEXT_XS))
                    .text_color(color(theme::MUTED))
                    .child(item.kind.clone()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(gpui_kit::relative(0.7))
                    .truncate()
                    .font_family(Fonts::mono(cx))
                    .text_size(px(font))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(StyledText::new(item.label.clone()).with_highlights(matched)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_right()
                    .text_size(scaled(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .children(from),
            )
            // The text keeps the focus.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    if let Some(menu) = &mut this.completing.menu {
                        menu.selected = row;
                    }
                    this.accept(window, cx);
                }),
            )
            .test_support();
        Some(el.into_any_element())
    }
}

/// Gives the shell the keys of the text of `id` first ([`Shell::take_key`]).
pub(crate) fn over_text(el: Div, id: DocId, cx: &mut Context<Shell>) -> Div {
    fn first<A: Action>(el: Div, id: DocId, key: Key, cx: &mut Context<Shell>) -> Div {
        el.capture_action(cx.listener(move |this, action: &A, window, cx| {
            let plain = key != Key::Enter || Enter::is_primary(action);
            if plain && this.take_key(id, key, window, cx) {
                cx.stop_propagation();
            }
        }))
    }
    let el = first::<Enter>(el, id, Key::Enter, cx);
    let el = first::<IndentInline>(el, id, Key::Tab, cx);
    let el = first::<OutdentInline>(el, id, Key::BackTab, cx);
    let el = first::<MoveUp>(el, id, Key::Up, cx);
    let el = first::<MoveDown>(el, id, Key::Down, cx);
    first::<Escape>(el, id, Key::Escape, cx)
}

/// The extra edits above the item and below it, in text order. `Err`: one is
/// in its way. On the rest of the line nothing is sure, as the word grew
/// since the server was asked.
fn split_extra(
    extra: Vec<Edit>,
    text: &str,
    main: Range<usize>,
) -> Result<(Vec<Edit>, Vec<Edit>), String> {
    let line_end = text[main.end..]
        .find('\n')
        .map_or(text.len(), |at| main.end + at);
    let (above, below): (Vec<_>, Vec<_>) =
        (extra.into_iter()).partition(|e| e.range.end <= main.start);
    let crossed = |edits: &[Edit]| {
        let mut pairs = edits.windows(2);
        pairs.any(|pair| pair[1].range.start < pair[0].range.end)
    };
    if below.iter().any(|e| e.range.start <= line_end) || crossed(&above) || crossed(&below) {
        return Err("Its edits overlap the inserted text".into());
    }
    Ok((above, below))
}

/// The parts of `label` that `query` was found by: in one piece, or letter by
/// letter.
fn matches(label: &str, query: &str) -> Vec<Range<usize>> {
    let same = |a: char, b: char| a.to_lowercase().eq(b.to_lowercase());
    let whole = label.char_indices().find_map(|(start, _)| {
        let mut rest = label[start..].char_indices();
        let all = query
            .chars()
            .all(|q| rest.next().is_some_and(|(_, c)| same(c, q)));
        let end = rest.next().map_or(label.len(), |(at, _)| start + at);
        all.then_some(start..end)
    });
    if let Some(whole) = whole {
        return if whole.is_empty() {
            Vec::new()
        } else {
            vec![whole]
        };
    }
    let mut query = query.chars().peekable();
    let mut found = Vec::new();
    for (at, c) in label.char_indices() {
        if query.next_if(|q| same(*q, c)).is_some() {
            found.push(at..at + c.len_utf8());
        }
    }
    found
}

#[cfg(test)]
pub(crate) mod tests {
    use coris_lsp::testing::Script;
    use gpui_kit::TestAppContext;
    use gpui_kit::component::input::Undo;
    use serde_json::{Value, json};

    use super::*;
    use crate::changing::tests::{caps, put, text_edit};
    use crate::edit_commands::tests::{act, open, press, run, select, shown, type_in};
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::{open_lsp, received, relaunch, settings_on, wait};
    use crate::replacing::tests::message;

    pub(crate) const COMPLETE: &str = "textDocument/completion";
    const RESOLVE: &str = "completionItem/resolve";

    fn item(label: &str, sort: &str) -> Value {
        json!({ "label": label, "kind": 2, "detail": format!("fn {label}()"),
                "documentation": { "kind": "markdown", "value": "**doc**" },
                "sortText": sort })
    }

    pub(crate) fn snippet(label: &str, text: &str) -> Value {
        json!({ "label": label, "kind": 3, "insertText": text, "insertTextFormat": 2 })
    }

    /// `m.txt` with `text` in front and the cursor at `at`, with a server
    /// that lists `items`, and resolves them when `resolves`.
    pub(crate) fn open_items(
        cx: &mut TestAppContext,
        (text, at): (&str, usize),
        items: Vec<Value>,
        resolves: bool,
        script: Script,
    ) -> (Opened, Script) {
        let o = open_lsp(cx, settings_on(), true, &Script::default());
        put(&o, &[("m.txt", text), ("n.txt", "n\n")]);
        let mut caps = script.capabilities.clone().unwrap_or_else(caps);
        caps["completionProvider"] =
            json!({ "triggerCharacters": ["."], "resolveProvider": resolves });
        let script = Script {
            capabilities: Some(caps),
            ..script.reply(COMPLETE, json!({ "isIncomplete": false, "items": items }))
        };
        relaunch(cx, &o, &script);
        open(cx, &o, "m.txt");
        received(cx, &script, "textDocument/didOpen", 1);
        wait(cx, "a server", |cx| {
            act(cx, &o, |s, _, cx| {
                let path = s.active_path(cx).unwrap();
                s.lsp.read(cx).registry.offers(&path).rename
            })
        });
        select(cx, &o, &[(at..at, false)]);
        (o, script)
    }

    /// The labels in the list, while it is open.
    pub(crate) fn listed(cx: &mut TestAppContext, o: &Opened) -> Option<Vec<String>> {
        act(cx, o, |s, _, _| {
            let (menu, answer) = (s.completing.menu.as_ref()?, s.completing.answer.as_ref()?);
            let rows = menu.shown.iter();
            Some(
                rows.map(|ix| answer.list.items[*ix].label.clone())
                    .collect(),
            )
        })
    }

    /// Types `text` and waits for the list.
    pub(crate) fn list(cx: &mut TestAppContext, o: &Opened, text: &str) {
        type_in(cx, o, text);
        wait(cx, "the list", |cx| listed(cx, o).is_some());
    }

    /// Types `text`, accepts the first item and waits until it is in.
    fn accept(cx: &mut TestAppContext, o: &Opened, text: &str) {
        list(cx, o, text);
        press(cx, o, "enter");
        wait(cx, "the item", |cx| {
            act(cx, o, |s, _, _| s.completing.accepting.is_none())
        });
    }

    fn chosen(cx: &mut TestAppContext, o: &Opened) -> Vec<Range<usize>> {
        shown(cx, o).1.into_iter().map(|s| s.range).collect()
    }

    fn placing(cx: &mut TestAppContext, o: &Opened) -> bool {
        act(cx, o, |s, _, _| s.completing.placing.is_some())
    }

    fn toasts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, cx| toast::texts(w, cx))
    }

    /// `019` US8.
    #[gpui_kit::test]
    fn completion_opens_on_a_trigger_narrows_locally_and_inserts(cx: &mut TestAppContext) {
        let items = vec![
            item("refund", "1"),
            item("reference", "0"),
            item("total", "2"),
        ];
        let (o, script) = open_items(cx, ("order\n", 5), items, false, Script::default());
        list(cx, &o, ".");
        assert_eq!(listed(cx, &o).unwrap(), ["reference", "refund", "total"]);
        let context = &received(cx, &script, COMPLETE, 1)[0]["params"]["context"];
        assert_eq!(context["triggerKind"], 2);
        assert_eq!(context["triggerCharacter"], ".");
        assert_eq!(label(cx, o.window, "completion-docs"), "**doc**");

        // Narrowed here: no new request.
        type_in(cx, &o, "refu");
        assert_eq!(listed(cx, &o).unwrap(), ["refund"]);
        assert_eq!(script.recorder.with(COMPLETE).len(), 1);

        press(cx, &o, "enter");
        assert_eq!(shown(cx, &o).0, "order.refund\n");
        assert!(listed(cx, &o).is_none());
        // One undo takes the item back to what was typed.
        run(cx, &o, Undo);
        assert_eq!(shown(cx, &o).0, "order.refu\n");

        // Esc closes an open list.
        list(cx, &o, "n");
        press(cx, &o, "escape");
        assert!(listed(cx, &o).is_none());
        // With no list, Enter is a new line again.
        press(cx, &o, "enter");
        assert_eq!(shown(cx, &o).0, "order.refun\n\n");
    }

    #[gpui_kit::test]
    fn the_list_goes_by_keys_and_mouse_and_leaves_with_the_cursor(cx: &mut TestAppContext) {
        let items = vec![item("aa", "0"), item("ab", "1"), item("ac", "2")];
        let (o, _) = open_items(cx, ("x \n", 2), items, false, Script::default());
        list(cx, &o, "a");
        assert_eq!(label(cx, o.window, "completion-list"), "Completions");
        assert_eq!(label(cx, o.window, "completion-1"), "ab, fn");
        press(cx, &o, "down");
        press(cx, &o, "tab");
        assert_eq!(shown(cx, &o).0, "x ab\n");
        type_in(cx, &o, " ");
        list(cx, &o, "a");
        press(cx, &o, "up");
        press(cx, &o, "enter");
        assert_eq!(shown(cx, &o).0, "x ab ac\n");
    }

    #[gpui_kit::test]
    fn a_press_takes_an_item_and_a_move_closes_the_list(cx: &mut TestAppContext) {
        let items = vec![item("aa", "0"), item("ab", "1")];
        let (o, _) = open_items(cx, ("\n", 0), items, false, Script::default());
        list(cx, &o, "a");
        click(cx, o.window, "completion-1");
        assert_eq!(shown(cx, &o).0, "ab\n");
        type_in(cx, &o, " ");
        for key in ["left", "backspace", "escape"] {
            list(cx, &o, "a");
            press(cx, &o, key);
            assert!(listed(cx, &o).is_none(), "{key}");
            type_in(cx, &o, " ");
        }
        list(cx, &o, "a");
        open(cx, &o, "n.txt");
        assert!(listed(cx, &o).is_none());
    }

    /// US4.1: the import and the item are one step, and the text at the
    /// cursor stays where it is.
    #[gpui_kit::test]
    fn an_import_comes_with_its_item_in_one_step(cx: &mut TestAppContext) {
        let lines: String = (0..200).map(|n| format!("line {n}\n")).collect();
        let at = lines.find("\nline 150").unwrap();
        let mut whole = snippet("refund", "refund(${1:order}, ${2:amount})");
        whole["additionalTextEdits"] = json!([text_edit(0, 0, 0, "use a;\nuse b;\n")]);
        let script = Script::default().reply(RESOLVE, whole);
        let items = vec![snippet("refund", "refund(${1:order}, ${2:amount})")];
        let (o, script) = open_items(cx, (&lines, 0), items, true, script);
        act(cx, &o, |s, w, cx| {
            s.jump_to(s.active_doc().unwrap(), 150, 1, w, cx)
        });
        select(cx, &o, &[(at..at, false)]);
        let top = |cx: &mut TestAppContext| {
            act(cx, &o, |s, _, cx| {
                let (at, state) = s.place(s.active_doc().unwrap(), cx).unwrap();
                place_of(&state, at.cursor, cx).expect("on screen").top()
            })
        };
        list(cx, &o, " ref");
        let before = top(cx);
        press(cx, &o, "enter");
        let new = lines.replacen("\nline 150", " refund(order, amount)\nline 150", 1);
        let new = format!("use a;\nuse b;\n{new}");
        wait(cx, "the item", |cx| shown(cx, &o).0 == new);
        let order = new.find("order").unwrap();
        assert_eq!(chosen(cx, &o), vec![order..order + 5]);
        assert_eq!(top(cx), before);
        assert_eq!(script.recorder.with(RESOLVE).len(), 1);
        assert!(toasts(cx, &o).is_empty());
        run(cx, &o, Undo);
        let typed = lines.replacen("\nline 150", " ref\nline 150", 1);
        assert_eq!(shown(cx, &o).0, typed);
        assert!(!placing(cx, &o));
    }

    /// FR-013.
    #[gpui_kit::test]
    fn a_late_import_is_left_out_and_said(cx: &mut TestAppContext) {
        let script = Script {
            hang: vec![RESOLVE.into()],
            ..Script::default()
        };
        let (o, _) = open_items(cx, ("\n", 0), vec![item("refund", "0")], true, script);
        list(cx, &o, "ref");
        press(cx, &o, "enter");
        cx.executor().advance_clock(IMPORT / 2);
        cx.run_until_parked();
        assert_eq!(shown(cx, &o).0, "ref\n");
        wait(cx, "the item", |cx| shown(cx, &o).0 == "refund\n");
        let (what, why) = message(cx, &o);
        assert_eq!(what, "Inserted without its import");
        assert!(why.ends_with("did not answer in time"), "{why}");

        // A key goes behind the item, not into the wait.
        type_in(cx, &o, " ");
        list(cx, &o, "ref");
        press(cx, &o, "enter");
        type_in(cx, &o, ";");
        assert_eq!(shown(cx, &o).0, "refund refund;\n");
    }

    #[gpui_kit::test]
    fn an_import_in_the_way_of_its_item_is_left_out(cx: &mut TestAppContext) {
        let mut near = item("refund", "0");
        near["additionalTextEdits"] = json!([text_edit(0, 0, 3, "x")]);
        let (o, _) = open_items(cx, ("a \n", 2), vec![near], false, Script::default());
        accept(cx, &o, "r");
        assert_eq!(shown(cx, &o).0, "a refund\n");
        assert_eq!(message(cx, &o).1, "Its edits overlap the inserted text");
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn extra_edits_are_split_around_the_item() {
        let edit = |range: Range<usize>| Edit {
            range,
            text: "x".into(),
        };
        let text = "one\ntwo ref end\nfour\n";
        let split = |edits: Vec<Range<usize>>| {
            split_extra(edits.into_iter().map(edit).collect(), text, 8..11)
        };
        let (above, below) = split(vec![0..0, 8..8, 16..17]).unwrap();
        assert_eq!((above.len(), below.len()), (2, 1));
        for wrong in [vec![7..9], vec![12..12], vec![0..2, 1..3]] {
            assert!(split(wrong.clone()).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn the_typed_letters_are_marked_in_a_label() {
        assert_eq!(matches("RefundRequest", "ref"), vec![0..3]);
        assert_eq!(matches("get_refund", "ref"), vec![4..7]);
        assert_eq!(matches("RefundRequest", "rr"), vec![0..1, 6..7]);
        assert_eq!(matches("été", "É"), vec![0..2]);
        assert!(matches("a", "").is_empty());
    }

    /// An item whose only stop is its end puts the cursor there.
    #[gpui_kit::test]
    fn an_item_that_only_has_an_end_starts_no_places(cx: &mut TestAppContext) {
        let items = vec![snippet("foo", "foo($0)")];
        let (o, _) = open_items(cx, ("\n", 0), items, false, Script::default());
        accept(cx, &o, "f");
        assert_eq!(shown(cx, &o).0, "foo()\n");
        assert_eq!(chosen(cx, &o), vec![4..4]);
        assert!(!placing(cx, &o));
    }

    /// US4.2, US4.3.
    #[gpui_kit::test]
    fn tab_goes_through_the_places_and_then_indents_again(cx: &mut TestAppContext) {
        let items = vec![snippet("foo", "foo(${1:a}, ${2:b})")];
        let (o, _) = open_items(cx, ("\n", 0), items, false, Script::default());
        accept(cx, &o, "f");
        assert_eq!(chosen(cx, &o), vec![4..5]);
        type_in(cx, &o, "1 ");
        press(cx, &o, "tab");
        assert_eq!(chosen(cx, &o), vec![8..9]);
        press(cx, &o, "shift-tab");
        assert_eq!(chosen(cx, &o), vec![4..6]);
        press(cx, &o, "tab");
        type_in(cx, &o, "2 ");
        press(cx, &o, "tab");
        assert_eq!(shown(cx, &o).0, "foo(1 , 2 )\n");
        assert_eq!(chosen(cx, &o), vec![11..11]);
        assert!(!placing(cx, &o));
        press(cx, &o, "tab");
        assert_ne!(shown(cx, &o).0, "foo(1 , 2 )\n", "Tab indents");
    }

    #[gpui_kit::test]
    fn escape_or_leaving_ends_the_places(cx: &mut TestAppContext) {
        let items = vec![snippet("foo", "foo(${1:a}, ${2:b})")];
        let (o, _) = open_items(cx, ("\n\n", 0), items, false, Script::default());
        accept(cx, &o, "f");
        press(cx, &o, "escape");
        assert!(!placing(cx, &o));
        assert_eq!(chosen(cx, &o), vec![4..5], "the text stays selected");
        press(cx, &o, "tab");
        assert_ne!(shown(cx, &o).0, "foo(a, b)\n\n", "Tab indents");

        let end = shown(cx, &o).0.len();
        select(cx, &o, &[(end..end, false)]);
        accept(cx, &o, "f");
        assert!(placing(cx, &o));
        select(cx, &o, &[(0..0, false)]);
        assert!(!placing(cx, &o));
    }

    #[gpui_kit::test]
    fn one_place_in_several_parts_is_typed_at_once(cx: &mut TestAppContext) {
        let items = vec![snippet("let", "let ${1:x} = f(${1:x});")];
        let (o, _) = open_items(cx, ("\n", 0), items, false, Script::default());
        accept(cx, &o, "le");
        assert_eq!(chosen(cx, &o).len(), 2);
        type_in(cx, &o, "1 2");
        assert_eq!(shown(cx, &o).0, "let 1 2 = f(1 2);\n");
        assert!(placing(cx, &o));
        press(cx, &o, "tab");
        assert_eq!(chosen(cx, &o), vec![17..17]);
    }

    /// US4.4: Tab takes the item; the places stay, also around the places
    /// the item brings.
    #[gpui_kit::test]
    fn an_item_in_a_place_leaves_the_places_active(cx: &mut TestAppContext) {
        let items = vec![
            snippet("foo", "foo(${1:a}, ${2:b})"),
            snippet("get", "get(${1:id})"),
            snippet("plain", "plain"),
        ];
        let (o, _) = open_items(cx, ("\n", 0), items, false, Script::default());
        accept(cx, &o, "f");
        list(cx, &o, "pl");
        press(cx, &o, "tab");
        assert_eq!(shown(cx, &o).0, "foo(plain, b)\n");
        press(cx, &o, "tab");
        assert_eq!(chosen(cx, &o), vec![11..12]);

        list(cx, &o, "ge");
        press(cx, &o, "tab");
        assert_eq!(shown(cx, &o).0, "foo(plain, get(id))\n");
        assert_eq!(chosen(cx, &o), vec![15..17]);
        press(cx, &o, "tab");
        assert_eq!(chosen(cx, &o), vec![18..18], "the end of the inner one");
        assert!(placing(cx, &o));
        press(cx, &o, "tab");
        assert_eq!(chosen(cx, &o), vec![19..19]);
        assert!(!placing(cx, &o));
    }

    /// Escape closes one at a time.
    #[gpui_kit::test]
    fn the_list_has_the_keys_before_the_places(cx: &mut TestAppContext) {
        let items = vec![snippet("foo", "foo(${1:a}, ${2:b})")];
        let (o, _) = open_items(cx, ("\n", 0), items, false, Script::default());
        accept(cx, &o, "f");
        list(cx, &o, "f");
        press(cx, &o, "escape");
        assert!(listed(cx, &o).is_none());
        assert!(placing(cx, &o));
        press(cx, &o, "escape");
        assert!(!placing(cx, &o));
        assert!(!present(cx, o.window, "completion-list"));
    }

    #[gpui_kit::test]
    fn later_lines_take_the_files_indentation(cx: &mut TestAppContext) {
        let items = vec![snippet("if", "if ${1:c} {\n\t$0\n}")];
        let text = "a\n    b\n        c\n    \n";
        let (o, _) = open_items(cx, (text, text.len() - 1), items, false, Script::default());
        accept(cx, &o, "i");
        let new = "a\n    b\n        c\n    if c {\n        \n    }\n";
        assert_eq!(shown(cx, &o).0, new);
    }

    /// US4 and US5 with the real one. By hand, with `rust-analyzer` in the
    /// PATH.
    #[gpui_kit::test]
    #[ignore = "runs rust-analyzer"]
    fn rust_analyzer_gives_imports_places_and_parameters(cx: &mut TestAppContext) {
        use crate::rename_symbol::tests::{open_rust, wait_long};
        let main = "mod pay;\n\nfn main() {\n    \n}\n";
        let pay = "pub fn refund(order: u32, amount: u32) -> u32 {\n    order + amount\n}\n";
        let o = open_rust(cx, &[("src/main.rs", main), ("src/pay.rs", pay)]);
        open(cx, &o, "src/main.rs");
        wait_long(cx, "rust-analyzer", |cx| {
            act(cx, &o, |s, _, cx| s.can_hint(cx))
        });
        let at = main.find("    \n}").unwrap() + 4;
        select(cx, &o, &[(at..at, false)]);
        wait_long(cx, "refund in the list", |cx| {
            let found = listed(cx, &o).is_some_and(|l| l[0].starts_with("refund"));
            // Asked again only once it has answered.
            let idle = act(cx, &o, |s, _, _| {
                s.completing.asking.is_none() || s.completing.answer.is_some()
            });
            if !found && idle {
                let end = shown(cx, &o).1[0].range.end;
                select(cx, &o, &[(at..end, false)]);
                type_in(cx, &o, "refu");
            }
            found
        });
        type_in(cx, &o, "n");
        wait_long(cx, "its import", |cx| {
            act(cx, &o, |s, _, _| {
                let answer = s.completing.answer.as_ref();
                answer.is_some_and(|a| !a.resolved.is_empty())
            })
        });
        let from = act(cx, &o, |s, _, _| {
            let answer = s.completing.answer.as_ref().unwrap();
            let ix = s.completing.menu.as_ref().unwrap().shown[0];
            answer.list.items[ix].from.clone()
        });
        assert_eq!(from.as_deref(), Some("use crate::pay::refund"));
        press(cx, &o, "enter");
        type_in(cx, &o, "1");
        press(cx, &o, "tab");
        type_in(cx, &o, "2");
        press(cx, &o, "tab");
        type_in(cx, &o, ";");
        let new = "use crate::pay::refund;\n\nmod pay;\n\nfn main() {\n    refund(1, 2);\n}\n";
        assert_eq!(shown(cx, &o).0, new);
        assert!(toasts(cx, &o).is_empty());

        type_in(cx, &o, "refund(");
        wait_long(cx, "the parameters", |cx| {
            present(cx, o.window, "parameter-hints")
        });
        let said = label(cx, o.window, "parameter-hints");
        assert!(said.ends_with("parameter 1 of 2: `order`"), "{said}");
        type_in(cx, &o, "1, ");
        wait_long(cx, "the second", |cx| {
            label(cx, o.window, "parameter-hints").ends_with("parameter 2 of 2: `amount`")
        });
    }
}
