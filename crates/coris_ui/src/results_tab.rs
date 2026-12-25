//! Results kept in a center tab (`specs/080-search-results-out` US3,
//! `SearchResults.dc.html` @ `46d598a`, card 3): a copy of a list, or a
//! search of its own. The lists and their texts are
//! `coris_project::listing`'s.

use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use coris_project::listing::{Around, Listing, SheetRow, Subject, around};
use coris_project::references::Asked;
use coris_project::search::{FileResult, Matcher, Query, Request};
use coris_workspace::command::FileTarget;
use gpui_kit::base::{SelectableText, TextSelection, VirtualListScrollHandle, v_virtual_list};
use gpui_kit::component::input::{Copy, Input, InputEvent, InputState, Search};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, ClipboardItem, Context, Div, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable as _, HighlightStyle, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Render,
    Role, ScrollStrategy, SharedString, Size, Stateful, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, TestSupportExt as _, WeakEntity, Window, div, px,
};

use crate::icons::{self, Codicon, codicon};
use crate::search::{
    DEBOUNCE, OpenMatch, SEARCHING, SearchPanel, counted, field, key, open_files, stream,
    summary_link, toggle,
};
use crate::sidebar;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{CenterTab, Shell};

pub(crate) const CONTEXT: &str = "ResultsTab";
/// Files whose lines are read between two chances to stop.
const READ_AT_ONCE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResultsTabId(pub usize);

/// What a tab bar shows of a results tab.
pub struct ResultsTabInfo {
    pub id: ResultsTabId,
    pub name: String,
}

pub(crate) enum ResultsEvent {
    Open {
        path: PathBuf,
        line: u32,
        column: u32,
        /// What to mark there; none on a context line.
        matcher: Option<Matcher>,
        keep: bool,
    },
    Send(Listing),
    /// A list of places: ask the language server again.
    AskAgain(Asked),
}

/// The find row over the rows.
struct Find {
    input: Entity<InputState>,
    matcher: Option<Matcher>,
    /// The rows with it.
    hits: Vec<usize>,
    _changes: Subscription,
}

pub(crate) struct ResultsTab {
    id: ResultsTabId,
    listing: Listing,
    /// Of a list of places, for Refresh.
    asked: Option<Asked>,
    query: Entity<InputState>,
    include: Entity<InputState>,
    exclude: Entity<InputState>,
    /// What gave the list, or runs.
    request: Request,
    /// Whose folders and open files a search here covers.
    search: WeakEntity<SearchPanel>,
    rows: Vec<SheetRow>,
    heights: Rc<Vec<Size<Pixels>>>,
    show_context: bool,
    /// The lines around the matches, by file; none while off or being read.
    context: Option<Vec<Vec<Around>>>,
    selected: Option<SheetRow>,
    find: Option<Find>,
    scroll: VirtualListScrollHandle,
    /// Of the rows.
    pub(crate) focus: FocusHandle,
    /// The list is whole: copied, or its search ended.
    done: bool,
    error: Option<String>,
    cancel: Arc<AtomicBool>,
    running: Option<Task<()>>,
    reading: Option<Task<()>>,
    debounce: Option<Task<()>>,
    _changes: Vec<Subscription>,
}

impl EventEmitter<ResultsEvent> for ResultsTab {}

impl Drop for ResultsTab {
    /// A closed tab stops its search.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl ResultsTab {
    fn new(
        id: ResultsTabId,
        listing: Listing,
        asked: Option<Asked>,
        search: WeakEntity<SearchPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let request = match &listing.subject {
            Subject::Search(request) => request.clone(),
            Subject::Symbol { .. } => Request::default(),
        };
        let mut input = |placeholder: &'static str, text: &str| {
            let text = text.to_owned();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(text)
            })
        };
        let query = input("Search", &request.query.text);
        let include = input("files to include", &request.include);
        let exclude = input("files to exclude", &request.exclude);
        // As in the Search view: 200 ms after the last key, at once on Enter.
        let changes = [&query, &include, &exclude].map(|field| {
            cx.subscribe(field, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => this.schedule(cx),
                InputEvent::PressEnter { .. } => this.run(cx),
                _ => {}
            })
        });
        let mut this = Self {
            id,
            listing,
            asked,
            query,
            include,
            exclude,
            request,
            search,
            rows: Vec::new(),
            heights: Rc::default(),
            show_context: false,
            context: None,
            selected: None,
            find: None,
            scroll: VirtualListScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true).tab_index(0),
            done: true,
            error: None,
            cancel: Arc::default(),
            running: None,
            reading: None,
            debounce: None,
            _changes: changes.into(),
        };
        this.lay_out(cx);
        this
    }

    /// "Search: refund", "References: refund", "Search" while empty.
    fn title(&self) -> String {
        let (what, name) = match &self.listing.subject {
            Subject::Search(_) => ("Search", self.request.query.text.as_str()),
            Subject::Symbol { heading, name } => {
                let what = heading.rsplit_once(' ').map_or(*heading, |(what, _)| what);
                (what, name.as_str())
            }
        };
        match name.is_empty() {
            true => what.to_owned(),
            false => format!("{what}: {name}"),
        }
    }

    /// Searches for `query`, with context lines, for a screenshot.
    #[cfg(feature = "visual-test")]
    pub(crate) fn show(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let query = query.to_owned();
        self.query
            .update(cx, |input, cx| input.set_value(query, window, cx));
        self.show_context = true;
        self.run(cx);
    }

    fn schedule(&mut self, cx: &mut Context<Self>) {
        self.debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| this.run(cx)).ok();
        }));
    }

    /// Changes an option of the search and searches again.
    fn set_option(&mut self, set: fn(&mut Query), cx: &mut Context<Self>) {
        set(&mut self.request.query);
        self.run(cx);
    }

    /// Refresh, and every change at the top: searches again, in this tab
    /// only (US3.4).
    pub(crate) fn run(&mut self, cx: &mut Context<Self>) {
        if let Some(asked) = self.asked.clone() {
            cx.emit(ResultsEvent::AskAgain(asked));
            return;
        }
        self.cancel.store(true, Ordering::Relaxed);
        self.running = None;
        self.debounce = None;
        self.error = None;
        self.done = true;
        let text = |input: &Entity<InputState>| input.read(cx).value().to_string();
        self.request.query.text = text(&self.query);
        self.request.include = text(&self.include);
        self.request.exclude = text(&self.exclude);
        let plan = match self.search.upgrade() {
            Some(search) => {
                let (folders, editors) = search.read(cx).sources();
                self.request.plan(folders, &open_files(editors, cx))
            }
            None => Ok(None),
        };
        let subject = Subject::Search(self.request.clone());
        let plan = plan.unwrap_or_else(|e| {
            self.error = Some(e);
            None
        });
        let folders = plan.as_ref().map(|p| p.folders()).unwrap_or_default();
        self.set_listing(Listing::new(subject, folders), cx);
        let Some(plan) = plan else {
            return;
        };
        self.done = false;
        self.cancel = Arc::default();
        // Dropping the task of a search drops what it still has to say.
        self.running = Some(stream(
            plan,
            self.cancel.clone(),
            cx,
            |this: &mut Self, batch, done, cx| this.take(batch, done, cx),
        ));
    }

    /// Another list: nothing of the last one stays.
    fn set_listing(&mut self, listing: Listing, cx: &mut Context<Self>) {
        self.listing = listing;
        self.selected = None;
        self.context = None;
        self.reading = None;
        if self.done {
            self.read_context(cx);
        }
        self.lay_out(cx);
    }

    fn take(
        &mut self,
        batch: Vec<(usize, FileResult)>,
        done: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        if !batch.is_empty() {
            let selected = self.selected.and_then(|row| {
                let (folder, file) = &self.listing.files[file_of(row)?];
                Some((row, *folder, file.path.clone()))
            });
            self.listing.add(batch);
            // The files before the selected one may be more now.
            self.selected = selected.and_then(|(row, folder, path)| {
                let mut files = self.listing.files.iter();
                let f = files.position(|(d, file)| *d == folder && file.path == path)?;
                Some(match row {
                    SheetRow::Match(_, m) => SheetRow::Match(f, m),
                    _ => SheetRow::File(f),
                })
            });
        }
        if let Some(first) = done {
            self.listing.first = first;
            self.done = true;
            self.read_context(cx);
        }
        self.lay_out(cx);
    }

    /// The places the language server gave to Refresh.
    pub(crate) fn answer(&mut self, listing: Option<Listing>, cx: &mut Context<Self>) {
        self.done = true;
        if let Some(listing) = listing {
            self.set_listing(listing, cx);
        }
        cx.notify();
    }

    /// Waits for `asking`, a new answer to what the list was asked by.
    pub(crate) fn wait_for(&mut self, asking: Task<()>, cx: &mut Context<Self>) {
        self.done = false;
        self.running = Some(asking);
        cx.notify();
    }

    /// Makes the rows of what there is, at the code size in use.
    pub(crate) fn lay_out(&mut self, cx: &mut Context<Self>) {
        self.rows = self.listing.rows(self.context.as_deref());
        if !self.selected.is_some_and(|row| self.rows.contains(&row)) {
            self.selected = None;
        }
        let height = |row: &SheetRow| match row {
            SheetRow::File(_) => size(theme::RESULTS_FILE_HEIGHT),
            SheetRow::Space => size(theme::SPACE_6),
            _ => theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE),
        };
        let heights = self
            .rows
            .iter()
            .map(|row| gpui_kit::size(px(0.), height(row)));
        self.heights = Rc::new(heights.collect());
        self.count_hits(cx);
        cx.notify();
    }

    fn toggle_context(&mut self, cx: &mut Context<Self>) {
        self.show_context = !self.show_context;
        self.context = None;
        self.reading = None;
        if self.done {
            self.read_context(cx);
        }
        self.lay_out(cx);
    }

    /// Reads the lines around the matches in the background (US3.3). Another
    /// list, or Context Lines off, drops the task.
    fn read_context(&mut self, cx: &mut Context<Self>) {
        if !self.show_context {
            return;
        }
        let files = self.listing.files.iter().enumerate();
        let files: Vec<_> = files
            .map(|(f, (_, file))| (self.listing.path(f), file.matches.clone()))
            .collect();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let mut context = Vec::with_capacity(files.len());
            let mut files = files.into_iter();
            loop {
                let some: Vec<_> = files.by_ref().take(READ_AT_ONCE).collect();
                if some.is_empty() {
                    break;
                }
                let read = cx.background_spawn(async move {
                    let read = |(path, matches): &(PathBuf, Vec<_>)| around(path, matches);
                    some.iter().map(read).collect::<Vec<_>>()
                });
                context.extend(read.await);
            }
            this.update(cx, |this, cx| {
                this.context = Some(context);
                this.lay_out(cx);
                this.show_selected();
            })
            .ok();
        }));
    }

    /// The list, once it can be sent or copied.
    fn whole(&self) -> Option<&Listing> {
        (self.done && !self.listing.is_empty()).then_some(&self.listing)
    }

    fn selected_at(&self) -> Option<usize> {
        self.rows.iter().position(|row| Some(*row) == self.selected)
    }

    fn show_selected(&self) {
        if let Some(at) = self.selected_at() {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    fn select_at(&mut self, at: usize, cx: &mut Context<Self>) {
        self.selected = self.rows.get(at).copied();
        self.show_selected();
        cx.notify();
    }

    /// Moves the selection `by` rows, on to the next one that is a file or a
    /// line.
    fn move_by(&mut self, by: isize, cx: &mut Context<Self>) {
        let last = self.rows.len().saturating_sub(1);
        let target = match self.selected_at() {
            Some(at) => at.saturating_add_signed(by).min(last),
            None => 0,
        };
        let stop = |at: &usize| !matches!(self.rows[*at], SheetRow::Gap | SheetRow::Space);
        let found = match by > 0 {
            true => (target..self.rows.len()).find(stop),
            false => (0..self.rows.len().min(target + 1)).rev().find(stop),
        };
        if let Some(at) = found {
            self.select_at(at, cx);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let page = f32::from(self.scroll.bounds().size.height)
            / f32::from(theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE));
        let page = (page as isize - 1).max(1);
        match event.keystroke.key.as_str() {
            "down" => self.move_by(1, cx),
            "up" => self.move_by(-1, cx),
            "pagedown" => self.move_by(page, cx),
            "pageup" => self.move_by(-page, cx),
            "home" => self.move_by(isize::MIN, cx),
            "end" => self.move_by(isize::MAX, cx),
            "enter" => self.open_selected(false, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Enter, or a double click, which keeps the file's tab (US3.2).
    fn open_selected(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some((row, f)) = self.selected.and_then(|row| Some((row, file_of(row)?))) else {
            return;
        };
        let matches = &self.listing.files[f].1.matches;
        let (line, column, matcher) = match row {
            SheetRow::Around(_, a) => {
                let context = self.context.as_ref().and_then(|c| c.get(f)?.get(a));
                let Some(line) = context else { return };
                (line.line, 0, None)
            }
            SheetRow::Match(_, m) => (matches[m].line, matches[m].column, self.matcher(f, m)),
            // A file: its first match.
            _ => match matches.first() {
                Some(first) => (first.line, first.column, self.matcher(f, 0)),
                None => return,
            },
        };
        cx.emit(ResultsEvent::Open {
            path: self.listing.path(f),
            line,
            column,
            matcher,
            keep,
        });
    }

    /// What to mark in the file of a match: what was searched, or the symbol
    /// at a place.
    fn matcher(&self, f: usize, m: usize) -> Option<Matcher> {
        if self.asked.is_none() {
            return self.request.query.matcher().ok();
        }
        let found = &self.listing.files[f].1.matches[m];
        let query = Query {
            text: found.text.get(found.ranges.first()?.clone())?.to_owned(),
            match_case: true,
            whole_word: true,
            regex: false,
        };
        query.matcher().ok()
    }

    /// The text of a row, as Find and Copy take it.
    fn text_of(&self, row: SheetRow) -> String {
        match row {
            SheetRow::File(f) => key(&self.listing.files[f].1.path),
            SheetRow::Match(f, m) => self.listing.files[f].1.matches[m].text.clone(),
            SheetRow::Around(f, a) => {
                let line = self.context.as_ref().and_then(|c| c.get(f)?.get(a));
                line.map(|line| line.text.clone()).unwrap_or_default()
            }
            SheetRow::Gap | SheetRow::Space => String::new(),
        }
    }

    /// Copy: the selected text, which the window copies, else the selected
    /// line.
    fn copy(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected {
            Some(row) if !TextSelection::has_selection(window, cx) => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.text_of(row)));
            }
            _ => cx.propagate(),
        }
    }

    fn copy_all(&mut self, cx: &mut Context<Self>) {
        if let Some(listing) = self.whole() {
            cx.write_to_clipboard(ClipboardItem::new_string(listing.text()));
        }
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if let Some(listing) = self.whole().cloned() {
            cx.emit(ResultsEvent::Send(listing));
        }
    }

    /// Puts the focus in the search field, its text selected.
    pub(crate) fn focus_query(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn open_find(&mut self, _: &Search, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
            let changes = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = Query {
                        text: input.read(cx).value().to_string(),
                        ..Query::default()
                    };
                    let matcher = (!query.text.is_empty()).then(|| query.matcher().ok());
                    if let Some(find) = &mut this.find {
                        find.matcher = matcher.flatten();
                    }
                    this.count_hits(cx);
                    // The first one from the selected row on.
                    let from = this.selected_at().unwrap_or(0);
                    let hits = this.find.as_ref().map_or(&[][..], |f| &f.hits);
                    let hit = hits.iter().find(|at| **at >= from).or(hits.first());
                    if let Some(at) = hit.copied() {
                        this.select_at(at, cx);
                    }
                }
            });
            self.find = Some(Find {
                input,
                matcher: None,
                hits: Vec::new(),
                _changes: changes,
            });
        }
        if let Some(find) = &self.find {
            find.input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        }
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn count_hits(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        let hits = match &find.matcher {
            Some(matcher) => {
                let rows = self.rows.iter().enumerate();
                rows.filter(|(_, row)| !matcher.ranges(&self.text_of(**row)).is_empty())
                    .map(|(at, _)| at)
                    .collect()
            }
            None => Vec::new(),
        };
        if let Some(find) = &mut self.find {
            find.hits = hits;
        }
        cx.notify();
    }

    /// The next or previous row with what Find looks for, around the ends.
    fn step_find(&mut self, forward: bool, cx: &mut Context<Self>) {
        let hits = self.find.as_ref().map_or(&[][..], |f| &f.hits);
        let at = self.selected_at();
        let next = match forward {
            true => (hits.iter().find(|hit| Some(**hit) > at)).or(hits.first()),
            false => (hits
                .iter()
                .rev()
                .find(|hit| at.is_some_and(|at| **hit < at)))
            .or(hits.last()),
        };
        if let Some(at) = next.copied() {
            self.select_at(at, cx);
        }
    }

    /// "11 results in 4 files · in api", or what is wrong with the
    /// expression; nothing while the field is empty.
    fn counts(&self) -> Option<(String, bool)> {
        if let Some(error) = &self.error {
            return Some((error.clone(), true));
        }
        if self.asked.is_none() && self.request.query.text.is_empty() {
            return None;
        }
        let total = self.listing.count();
        let mut text = match (total, self.done) {
            (0, true) => return Some(("No results".into(), false)),
            (0, false) => "Searching\u{2026}".into(),
            _ => counted(total, self.listing.files.len(), self.listing.first),
        };
        if total > 0 && !self.done {
            text.push('\u{2026}');
        }
        if let Some(scope) = self.listing.scope() {
            text.push_str(&format!(" \u{b7} {scope}"));
        }
        Some((text, false))
    }

    fn render_fields(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let input = |name: &'static str, state: &Entity<InputState>, cx: &App| {
            let focused = state.read(cx).focus_handle(cx).is_focused(window);
            field(theme::SEARCH_INPUT_HEIGHT)
                .when(focused, |this| this.border_color(color(theme::PRIMARY)))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(
                    div()
                        .id(name)
                        .flex_1()
                        .min_w_0()
                        .child(
                            Input::new(state)
                                .appearance(false)
                                .px_0()
                                .text_size(theme::text(theme::TEXT_BASE)),
                        )
                        .test_support(),
                )
        };
        let query = &self.request.query;
        type Set = fn(&mut Query);
        let options: [(_, _, _, _, Set); 3] = [
            (
                "results-case",
                "Match Case",
                Codicon::CaseSensitive,
                query.match_case,
                |q| q.match_case = !q.match_case,
            ),
            (
                "results-word",
                "Match Whole Word",
                Codicon::WholeWord,
                query.whole_word,
                |q| q.whole_word = !q.whole_word,
            ),
            (
                "results-regex",
                "Use Regular Expression",
                Codicon::Regex,
                query.regex,
                |q| q.regex = !q.regex,
            ),
        ];
        let options = options.map(|(name, label, icon, on, set)| {
            toggle(name, label, icon, on)
                .tab_index(0)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_option(set, cx)))
                .test_support()
        });
        let narrow = |field: Div| field.w(size(theme::RESULTS_FIELD_WIDTH)).flex_shrink_0();
        div()
            .flex()
            .gap(size(theme::SPACE_8))
            .child(
                input("results-query", &self.query, cx)
                    .flex_1()
                    .min_w_0()
                    .children(options),
            )
            .child(narrow(input("results-include", &self.include, cx)))
            .child(narrow(input("results-exclude", &self.exclude, cx)))
    }

    fn render_counts(&self, cx: &mut Context<Self>) -> Div {
        let row = div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_4))
            .min_h(size(theme::ICON_BUTTON_SIZE_SMALL))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED));
        let row = row.child(match self.counts() {
            Some((text, error)) => div()
                .id("results-counts")
                .flex_1()
                .min_w_0()
                .truncate()
                .when(error, |this| this.text_color(color(theme::DANGER)))
                .aria_label(text.clone())
                .child(text)
                .test_support()
                .into_any_element(),
            None => div().flex_1().into_any_element(),
        });
        let button = |name: &'static str, label: &'static str, icon| {
            sidebar::action(name, label, icon).tab_index(0)
        };
        let why = (!self.done).then_some(SEARCHING);
        row.when(!self.listing.is_empty(), |row| {
            let link = summary_link("results-send", "Send to agent", theme::AGENT, why);
            row.child(
                link.flex_shrink_0()
                    .mr(size(theme::SPACE_8))
                    .when(why.is_none(), |link| {
                        link.tab_index(0)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send(cx)))
                    })
                    .test_support(),
            )
        })
        .child(
            toggle(
                "results-context",
                "Context Lines",
                Codicon::ListSelection,
                self.show_context,
            )
            .tab_index(0)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_context(cx)))
            .test_support(),
        )
        .child(match self.whole() {
            Some(_) => button("results-copy", "Copy All", Codicon::Copy)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_all(cx)))
                .test_support()
                .into_any_element(),
            None => {
                let why = why.unwrap_or("no results");
                sidebar::disabled_action("results-copy", "Copy All", Codicon::Copy, why)
                    .into_any_element()
            }
        })
        .child(
            button("results-refresh", "Refresh", Codicon::Refresh)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.run(cx)))
                .test_support(),
        )
    }

    fn render_find(&self, find: &Find, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let at = self.selected_at();
        let count: SharedString = match find.hits.iter().position(|hit| Some(*hit) == at) {
            _ if find.matcher.is_none() => "".into(),
            _ if find.hits.is_empty() => "No results".into(),
            Some(n) => format!("{} of {}", n + 1, find.hits.len()).into(),
            None => format!("{} rows", find.hits.len()).into(),
        };
        let button = |name, label, icon| sidebar::action(name, label, icon).tab_index(0);
        div()
            .id("results-find")
            .flex()
            .items_center()
            .gap(size(theme::SPACE_4))
            .text_size(theme::text(theme::TEXT_SM))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "enter" => this.step_find(!event.keystroke.modifiers.shift, cx),
                    "escape" => this.close_find(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                div().w(size(theme::TERMINAL_FIND_WIDTH)).min_w_0().child(
                    Input::new(&find.input)
                        .id("results-find-input")
                        .h(size(theme::SEARCH_INPUT_HEIGHT)),
                ),
            )
            .child(
                div()
                    .id("results-find-count")
                    .w(size(theme::TERMINAL_FIND_COUNT_WIDTH))
                    .text_color(color(theme::MUTED))
                    .aria_label(count.clone())
                    .child(count)
                    .test_support(),
            )
            .child(
                button(
                    "results-find-prev",
                    "Previous Match (Shift Enter)",
                    Codicon::ChevronUp,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_find(false, cx))),
            )
            .child(
                button(
                    "results-find-next",
                    "Next Match (Enter)",
                    Codicon::ChevronDown,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_find(true, cx))),
            )
            .child(
                button("results-find-close", "Close (Escape)", Codicon::Close).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.close_find(window, cx)),
                ),
            )
            .test_support()
    }

    fn render_row(&self, at: usize, mono: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let row = self.rows[at];
        let line = |number: String, bright: bool| {
            div()
                .h(theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE))
                .flex()
                .font_family(mono.clone())
                .font_features(theme::ligatures())
                .text_size(theme::code(theme::TEXT_BASE))
                .line_height(theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE))
                .child(
                    div()
                        .w(size(theme::GUTTER_WIDTH))
                        .mr(size(theme::RESULTS_NUMBER_GAP))
                        .flex_shrink_0()
                        .text_right()
                        .text_color(color(match bright {
                            true => theme::MUTED,
                            false => theme::LINE_NUMBER,
                        }))
                        .child(number),
                )
        };
        let (label, body) = match row {
            SheetRow::Space => return div().h(size(theme::SPACE_6)).into_any_element(),
            SheetRow::Gap => return line("\u{22ef}".into(), false).into_any_element(),
            SheetRow::File(f) => self.render_file(f),
            SheetRow::Match(f, m) => {
                let found = &self.listing.files[f].1.matches[m];
                let number = (found.line + 1).to_string();
                let code = self.code(at, &found.text, &found.ranges);
                let label = format!("{number}: {}", found.text);
                (label, line(number, true).child(code))
            }
            SheetRow::Around(f, a) => {
                let context = self.context.as_ref().and_then(|c| c.get(f)?.get(a));
                let Some(around) = context else {
                    return line(String::new(), false).into_any_element();
                };
                let number = (around.line + 1).to_string();
                let code = self.code(at, &around.text, &[]);
                let label = format!("{number}: {}", around.text);
                (label, line(number, false).child(code))
            }
        };
        let selected = self.selected == Some(row);
        body.id(ElementId::Name(format!("results-row-{at}").into()))
            .pr(size(theme::SPACE_14))
            .overflow_hidden()
            .whitespace_nowrap()
            .aria_label(label)
            .aria_selected(selected)
            .when(selected, |this| this.bg(color(theme::SELECTED)))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.selected = Some(row);
                if event.click_count() == 2 {
                    this.open_selected(true, cx);
                }
                cx.notify();
            }))
            .test_support()
            .into_any_element()
    }

    /// The text of a line, which can be selected over rows.
    fn code(&self, at: usize, text: &str, hits: &[Range<usize>]) -> Div {
        let style = |background, foreground: Option<u32>| HighlightStyle {
            background_color: Some(color(background).into()),
            color: foreground.map(|c| color(c).into()),
            ..HighlightStyle::default()
        };
        let hit = style(theme::MATCH_HIGHLIGHT, Some(theme::FOREGROUND_BRIGHT));
        let marks = hits.iter().map(|r| (r.clone(), hit));
        let found = self.find.as_ref().and_then(|f| f.matcher.as_ref());
        let found = found.map(|m| m.ranges(text)).unwrap_or_default();
        let look = style(theme::RESULTS_FOUND, None);
        let found = found.into_iter().map(|r| (r, look));
        let id = ElementId::Name(format!("results-code-{}-{at}", self.id.0).into());
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .cursor_text()
            .child(
                SelectableText::new(id, text.to_owned())
                    .document_order(at as u64)
                    .highlights(gpui_kit::combine_highlights(marks, found).collect::<Vec<_>>()),
            )
    }

    /// The row of a file: icon, name, directory and count.
    fn render_file(&self, f: usize) -> (String, Div) {
        let (folder, file) = &self.listing.files[f];
        let name = file.path.file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        let mut dir = file.path.parent().map(key).unwrap_or_default();
        if self.listing.has_many_folders() {
            let folder = &self.listing.folders[*folder].0;
            dir = match dir.is_empty() {
                true => folder.clone(),
                false => format!("{folder}/{dir}"),
            };
        }
        let count: usize = file.matches.iter().map(|m| m.count).sum();
        let word = if count == 1 { "result" } else { "results" };
        let count = format!("{} {word}", coris_project::listing::group(count));
        let small = || {
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
        };
        let label = format!("{name}, {dir}, {count}");
        let row = div()
            .h(size(theme::RESULTS_FILE_HEIGHT))
            .pl(size(theme::SPACE_14))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .child(icons::material(icons::file_icon(&name)))
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(name),
            )
            .child(small().min_w_0().truncate().child(dir))
            .child(small().flex_shrink_0().child(count));
        (label, row)
    }
}

/// The file a row is of.
fn file_of(row: SheetRow) -> Option<usize> {
    match row {
        SheetRow::File(f) | SheetRow::Match(f, _) | SheetRow::Around(f, _) => Some(f),
        SheetRow::Gap | SheetRow::Space => None,
    }
}

impl Render for ResultsTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let top = match &self.listing.subject {
            Subject::Search(_) => self.render_fields(window, cx).into_any_element(),
            Subject::Symbol { heading, name } => {
                let heading = format!("{heading} {name}");
                div()
                    .id("results-heading")
                    .truncate()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .aria_label(heading.clone())
                    .child(heading)
                    .test_support()
                    .into_any_element()
            }
        };
        let empty = self.asked.is_none() && self.request.query.text.is_empty();
        let mono = Fonts::mono(cx);
        let rows = v_virtual_list(
            cx.entity(),
            "results-list",
            self.heights.clone(),
            move |this, range, _, cx| {
                let rows = range.filter(|at| *at < this.rows.len());
                rows.map(|at| this.render_row(at, &mono, cx)).collect()
            },
        )
        .track_scroll(&self.scroll);
        div()
            .id(ElementId::Name(format!("results-tab-{}", self.id.0).into()))
            .key_context(CONTEXT)
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .on_action(cx.listener(Self::open_find))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .gap(size(theme::SPACE_10))
                    .p(size(theme::SPACE_14))
                    .pb(size(theme::SPACE_10))
                    .child(top)
                    .child(self.render_counts(cx))
                    .children(self.find.as_ref().map(|find| self.render_find(find, cx))),
            )
            .child(
                div()
                    .id("results-rows")
                    .role(Role::List)
                    .aria_label(self.title())
                    .track_focus(&self.focus)
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .pt(size(theme::SPACE_6))
                    .border_t_1()
                    .border_color(color(theme::BORDER))
                    .on_action(cx.listener(Self::copy))
                    .on_key_down(
                        cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_key(event, cx)),
                    )
                    .map(|this| match empty {
                        true => this.child(
                            div()
                                .p(size(theme::SPACE_14))
                                .text_color(color(theme::MUTED))
                                .child("Type to search in the workspace"),
                        ),
                        false => this.child(rows),
                    })
                    .test_support(),
            )
            .test_support()
    }
}

impl Shell {
    pub(crate) fn results_tab(&self, id: ResultsTabId) -> Option<&Entity<ResultsTab>> {
        let tab = self.results_tabs.iter().find(|(t, _)| *t == id);
        tab.map(|(_, view)| view)
    }

    pub(crate) fn results_tab_infos(&self, cx: &App) -> Vec<ResultsTabInfo> {
        let info = |(id, view): &(ResultsTabId, Entity<ResultsTab>)| ResultsTabInfo {
            id: *id,
            name: view.read(cx).title(),
        };
        self.results_tabs.iter().map(info).collect()
    }

    /// "Open in editor": a copy of a list in a tab of its own (US3.1).
    pub(crate) fn open_results(
        &mut self,
        listing: Listing,
        asked: Option<Asked>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ResultsTab> {
        let id = ResultsTabId(self.next_results_tab);
        self.next_results_tab += 1;
        let search = self.search.downgrade();
        let tab = cx.new(|cx| ResultsTab::new(id, listing, asked, search, window, cx));
        // Its name is in the tab bar.
        cx.observe(&tab, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&tab, window, |this, tab, event, window, cx| match event {
            ResultsEvent::Send(listing) => this.send_results(listing, window, cx),
            ResultsEvent::AskAgain(asked) => this.ask_for_tab(tab, asked, window, cx),
            ResultsEvent::Open { .. } => this.open_result(tab, event, window, cx),
        })
        .detach();
        self.results_tabs.push((id, tab.clone()));
        self.select_center(CenterTab::Results(id), cx);
        window.focus(&tab.read(cx).focus.clone(), cx);
        tab
    }

    /// Open New Search Editor (US3.5).
    pub(crate) fn new_search_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut request = Request::default();
        request.query.text = self.search_seed(false, window, cx).unwrap_or_default();
        let listing = Listing::new(Subject::Search(request), Vec::new());
        let tab = self.open_results(listing, None, window, cx);
        tab.update(cx, |tab, cx| {
            tab.focus_query(window, cx);
            tab.run(cx);
        });
    }

    /// Open Search Results in Editor.
    pub(crate) fn open_search_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(listing) = self.search.read(cx).listing(None) {
            self.open_results(listing, None, window, cx);
        }
    }

    fn open_result(
        &mut self,
        tab: &Entity<ResultsTab>,
        event: &ResultsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ResultsEvent::Open {
            path,
            line,
            column,
            matcher,
            keep,
        } = event
        else {
            return;
        };
        // A place outside every folder is read only, as from the References
        // tab.
        let inside = (self.workspace.projects.iter()).any(|p| path.starts_with(&p.root));
        let asked = tab.read(cx).asked.as_ref().filter(|_| !inside);
        let from = asked.map(|asked| asked.path.clone());
        if let Some(from) = &from {
            self.lsp_adopt(from, path, cx);
        }
        match matcher {
            Some(matcher) => {
                let found = OpenMatch {
                    path: path.clone(),
                    line: *line,
                    column: *column,
                    matcher: matcher.clone(),
                    keep: *keep,
                    leave: true,
                };
                self.open_match(found, window, cx);
            }
            None => {
                let file = FileTarget {
                    path: path.clone(),
                    line: Some(line + 1),
                    column: None,
                };
                let _ = self.open_file_at(&file, true, window, cx);
            }
        }
        if from.is_some()
            && let Some(id) = self.active_doc()
            && self
                .editors
                .read(cx)
                .doc(id)
                .is_some_and(|d| d.path == *path)
        {
            self.editors.update(cx, |e, cx| e.set_read_only(id, cx));
        }
    }

    pub(crate) fn close_results_tab(&mut self, id: ResultsTabId, cx: &mut Context<Self>) {
        let Some(ix) = self.results_tabs.iter().position(|(t, _)| *t == id) else {
            return;
        };
        self.results_tabs.remove(ix);
        if self.center == CenterTab::Results(id) {
            self.center = self.live_tab(self.previous, cx);
        }
        self.groups_follow(cx);
        cx.notify();
    }
}

pub(crate) fn tab(
    info: &ResultsTabInfo,
    base: Stateful<Div>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let id = info.id;
    let tab = CenterTab::Results(id);
    base.flex_shrink_0()
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _, _, cx| this.close_results_tab(id, cx)),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.open_tab_menu(tab, event.position, cx)
            }),
        )
        .child(codicon(Codicon::Search, theme::SPACE_14, theme::MUTED))
        .child(
            div()
                .max_w(size(theme::PLAN_MENU_WIDTH))
                .truncate()
                .child(info.name.clone()),
        )
        .child(
            div()
                .id(crate::chat::eid("close-results", id.0))
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.close_results_tab(id, cx)
                }))
                .test_support(),
        )
        .map(|el| crate::groups_view::draggable_tab(el, tab, &info.name))
        .aria_label(info.name.clone())
        .test_support()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use super::*;
    use crate::edit_commands::tests::{act, can, press, run, type_in};
    use crate::files::tests::{Opened, open_proj, right_click, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::searching::{NewSearchEditor, OpenResultsInEditor};

    fn sample(proj: &Path) {
        write(
            proj,
            "a.rs",
            "one\ntwo\nlet foo = 1;\nfour\nfive\nsix\nseven\nfoo();\n",
        );
        write(proj, "src/b.rs", "fn Foo() {}\n  foo\n");
        write(proj, ".gitignore", "target/\n");
        write(proj, "target/c.rs", "foo\n");
    }

    fn wait(cx: &mut TestAppContext, what: &str, done: impl Fn(&mut TestAppContext) -> bool) {
        crate::agent_sessions::window_tests::wait_until(cx, what, done);
        with(cx, crate_window(cx), |_, _| {});
    }

    fn crate_window(cx: &TestAppContext) -> gpui_kit::WindowHandle<gpui_kit::component::Root> {
        cx.windows()[0].downcast().unwrap()
    }

    /// Searches for `query` in the Search view.
    fn search(cx: &mut TestAppContext, o: &Opened, query: &str) {
        click(cx, o.window, "right-tab-Search");
        act(cx, o, |s, w, cx| {
            s.search.update(cx, |p, cx| p.set_query(query, w, cx))
        });
        wait(cx, "the search", |cx| {
            cx.update(|cx| o.shell.read(cx).search.read(cx).has_listing())
        });
    }

    fn open(cx: &mut TestAppContext, o: &Opened, query: &str) -> Entity<ResultsTab> {
        search(cx, o, query);
        click(cx, o.window, "search-open-in-editor");
        last(cx, o)
    }

    fn last(cx: &mut TestAppContext, o: &Opened) -> Entity<ResultsTab> {
        cx.update(|cx| o.shell.read(cx).results_tabs.last().unwrap().1.clone())
    }

    fn settled(cx: &mut TestAppContext, tab: &Entity<ResultsTab>) {
        cx.executor().advance_clock(DEBOUNCE);
        cx.run_until_parked();
        wait(cx, "the tab's search", |cx| {
            cx.update(|cx| {
                let tab = tab.read(cx);
                tab.done && (!tab.show_context || tab.context.is_some())
            })
        });
    }

    fn rows(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        let count = |cx: &mut TestAppContext| {
            let tab = last(cx, o);
            cx.update(|cx| tab.read(cx).rows.len())
        };
        (0..count(cx))
            .map(|n| format!("results-row-{n}"))
            .filter_map(|id| present(cx, o.window, &id).then(|| label(cx, o.window, &id)))
            .collect()
    }

    fn fill(cx: &mut TestAppContext, o: &Opened, input: &Entity<InputState>, text: &str) {
        let text = text.to_owned();
        with(cx, o.window, |w, cx| {
            input.update(cx, |input, cx| {
                input.set_value("", w, cx);
                input.insert(text, w, cx);
            })
        });
    }

    fn center(cx: &mut TestAppContext, o: &Opened) -> CenterTab {
        cx.update(|cx| o.shell.read(cx).center)
    }

    fn shown_file(cx: &mut TestAppContext, o: &Opened) -> (String, u32) {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let id = shell.active_doc().expect("a file");
            let editors = shell.editors.read(cx);
            let name = editors.doc(id).unwrap().path.file_name().unwrap();
            (
                name.to_string_lossy().into_owned(),
                editors.cursor_line(id, cx),
            )
        })
    }

    fn copied(cx: &mut TestAppContext) -> String {
        let item = cx.update(|cx| cx.read_from_clipboard());
        item.and_then(|item| item.text()).unwrap_or_default()
    }

    const FOO: [&str; 6] = [
        "a.rs, , 2 results",
        "3: let foo = 1;",
        "8: foo();",
        "b.rs, src, 2 results",
        "1: fn Foo() {}",
        "2:   foo",
    ];

    /// US3.1: the copy keeps its rows while the view searches for more, and a
    /// second tab has its own.
    #[gpui_kit::test]
    fn a_tab_keeps_its_list_while_the_view_goes_on(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        assert!(!can(cx, &o, &OpenResultsInEditor));
        let tab = open(cx, &o, "foo");
        let id = cx.update(|cx| tab.read(cx).id);
        assert_eq!(center(cx, &o), CenterTab::Results(id));
        assert_eq!(label(cx, o.window, "center-tab-results-0"), "Search: foo");
        assert_eq!(
            label(cx, o.window, "results-counts"),
            "4 results in 2 files"
        );
        assert_eq!(rows(cx, &o), FOO);

        search(cx, &o, "seven");
        assert_eq!(rows(cx, &o), FOO);
        run(cx, &o, OpenResultsInEditor);
        assert_eq!(rows(cx, &o), ["a.rs, , 1 result", "7: seven"]);
        assert_eq!(label(cx, o.window, "center-tab-results-1"), "Search: seven");
        click(cx, o.window, "center-tab-results-0");
        assert_eq!(center(cx, &o), CenterTab::Results(id));
        // The first tab again, as it was.
        assert_eq!(cx.update(|cx| tab.read(cx).listing.count()), 4);
    }

    /// US3.2, US3.7: Enter and a double click open the line; Go Back returns
    /// to the row. A changed file shows the nearest match.
    #[gpui_kit::test]
    fn enter_opens_the_line_and_back_returns(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let tab = open(cx, &o, "foo");
        for _ in 0..3 {
            press(cx, &o, "down");
        }
        press(cx, &o, "enter");
        assert_eq!(shown_file(cx, &o), ("a.rs".into(), 7));
        act(cx, &o, |s, w, cx| s.go_back(w, cx));
        assert!(matches!(center(cx, &o), CenterTab::Results(_)));
        let selected = cx.update(|cx| tab.read(cx).selected);
        assert_eq!(selected, Some(SheetRow::Match(0, 1)));
        // The keys are in the rows again, past the space between two files.
        press(cx, &o, "down");
        press(cx, &o, "enter");
        assert_eq!(
            shown_file(cx, &o),
            ("b.rs".into(), 0),
            "a file: its first match"
        );

        write(&o.proj(), "a.rs", "new\nnew\none\ntwo\nlet foo = 1;\n");
        act(cx, &o, |s, w, cx| s.go_back(w, cx));
        with(cx, o.window, |w, cx| w.double_click("results-row-1", cx));
        cx.run_until_parked();
        let (name, _) = shown_file(cx, &o);
        assert_eq!(name, "a.rs");
        assert_eq!(rows_of(cx, &tab), 4, "the text stays until Refresh");
    }

    fn rows_of(cx: &mut TestAppContext, tab: &Entity<ResultsTab>) -> usize {
        cx.update(|cx| tab.read(cx).listing.count())
    }

    /// US3.3, US3.6: two lines around each match, not sent and not copied.
    #[gpui_kit::test]
    fn context_lines_show_and_are_not_sent(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let tab = open(cx, &o, "let foo");
        click(cx, o.window, "results-context");
        settled(cx, &tab);
        let around = [
            "a.rs, , 1 result",
            "1: one",
            "2: two",
            "3: let foo = 1;",
            "4: four",
            "5: five",
        ];
        assert_eq!(rows(cx, &o), around);
        click(cx, o.window, "results-copy");
        let text =
            "Results for \u{201c}let foo\u{201d}: 1 in 1 file\n\n```\na.rs\n3: let foo = 1;\n```\n";
        assert_eq!(copied(cx), text);

        // Enter on a line around a match goes to that line.
        click(cx, o.window, "results-row-1");
        press(cx, &o, "end");
        press(cx, &o, "enter");
        assert_eq!(shown_file(cx, &o), ("a.rs".into(), 4));
        act(cx, &o, |s, w, cx| s.go_back(w, cx));

        // Refresh reads them again.
        write(&o.proj(), "a.rs", "let foo = 2;\nafter\n");
        click(cx, o.window, "results-refresh");
        settled(cx, &tab);
        assert_eq!(
            rows(cx, &o),
            ["a.rs, , 1 result", "1: let foo = 2;", "2: after"]
        );
        click(cx, o.window, "results-context");
        assert_eq!(rows(cx, &o), ["a.rs, , 1 result", "1: let foo = 2;"]);

        click(cx, o.window, "results-send");
        assert!(present(cx, o.window, "new-session-draft"));
        let sent = cx.update(|cx| {
            let draft = o.shell.read(cx).draft.clone().unwrap();
            draft.read(cx).task.read(cx).value().to_string()
        });
        assert!(
            sent.ends_with("```\na.rs\n1: let foo = 2;\n```\n"),
            "{sent}"
        );
    }

    /// US3.4: the search at the top is the tab's own, with the rules of the
    /// view (FR-008).
    #[gpui_kit::test]
    fn the_search_at_the_top_runs_in_this_tab_only(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let tab = open(cx, &o, "foo");
        let (query, include) = cx.update(|cx| {
            let tab = tab.read(cx);
            (tab.query.clone(), tab.include.clone())
        });
        click(cx, o.window, "results-case");
        settled(cx, &tab);
        assert_eq!(
            label(cx, o.window, "results-counts"),
            "3 results in 2 files"
        );
        fill(cx, &o, &include, "src");
        settled(cx, &tab);
        assert_eq!(rows(cx, &o), ["b.rs, src, 1 result", "2:   foo"]);
        fill(cx, &o, &query, "Foo");
        settled(cx, &tab);
        assert_eq!(rows(cx, &o), ["b.rs, src, 1 result", "1: fn Foo() {}"]);
        assert_eq!(label(cx, o.window, "center-tab-results-0"), "Search: Foo");
        assert!(label(cx, o.window, "search-summary").starts_with("4 results"));

        click(cx, o.window, "results-regex");
        fill(cx, &o, &query, "foo(");
        settled(cx, &tab);
        let error = label(cx, o.window, "results-counts");
        assert!(!error.contains("result"), "{error}");
        assert!(!present(cx, o.window, "results-send"));
        fill(cx, &o, &query, "nothing (like|as) it");
        settled(cx, &tab);
        assert_eq!(label(cx, o.window, "results-counts"), "No results");
        fill(cx, &o, &query, "");
        settled(cx, &tab);
        assert!(!present(cx, o.window, "results-counts"));
        assert_eq!(label(cx, o.window, "center-tab-results-0"), "Search");
    }

    /// US3.5: an empty tab, or one with the word at the cursor.
    #[gpui_kit::test]
    fn a_new_tab_starts_from_the_word_at_the_cursor(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        click(cx, o.window, "right-tab-Search");
        click(cx, o.window, "search-new-editor");
        let tab = last(cx, &o);
        assert_eq!(label(cx, o.window, "center-tab-results-0"), "Search");
        type_in(cx, &o, "seven");
        settled(cx, &tab);
        assert_eq!(rows(cx, &o), ["a.rs, , 1 result", "7: seven"]);

        let path = o.proj().join("src/b.rs");
        act(cx, &o, |s, w, cx| s.open_file(path, w, cx));
        cx.run_until_parked();
        act(cx, &o, |s, w, cx| s.focus_center(w, cx));
        run(cx, &o, NewSearchEditor);
        let tab = last(cx, &o);
        settled(cx, &tab);
        assert_eq!(label(cx, o.window, "center-tab-results-1"), "Search: fn");
        assert_eq!(rows(cx, &o), ["b.rs, src, 1 result", "1: fn Foo() {}"]);
    }

    /// FR-007: Find goes through the rows, and Copy takes the line.
    #[gpui_kit::test]
    fn find_and_copy_work_by_the_keys(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let tab = open(cx, &o, "foo");
        press(cx, &o, crate::graph_view::FIND_KEY);
        assert!(present(cx, o.window, "results-find"));
        type_in(cx, &o, "foo");
        assert_eq!(label(cx, o.window, "results-find-count"), "1 of 4");
        press(cx, &o, "enter");
        press(cx, &o, "enter");
        assert_eq!(label(cx, o.window, "results-find-count"), "3 of 4");
        press(cx, &o, "shift-enter");
        assert_eq!(label(cx, o.window, "results-find-count"), "2 of 4");
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "results-find"));
        press(cx, &o, "secondary-c");
        assert_eq!(copied(cx), "foo();");

        // From the search field too, which keeps its text.
        act(cx, &o, |_, w, cx| {
            tab.update(cx, |t, cx| t.focus_query(w, cx))
        });
        press(cx, &o, crate::graph_view::FIND_KEY);
        assert!(present(cx, o.window, "results-find"));

        // Text selected over rows.
        press(cx, &o, "escape");
        with(cx, o.window, |w, cx| {
            let from = w.find("results-row-1").bounds();
            let to = w.find("results-row-2").bounds();
            let start = gpui_kit::point(from.left() + px(53.), from.center().y);
            w.drag(
                start,
                gpui_kit::point(to.right() - px(1.), to.center().y),
                cx,
            );
        });
        cx.run_until_parked();
        press(cx, &o, "secondary-c");
        let text = copied(cx);
        assert!(text.contains("foo = 1;\nfoo();"), "{text:?}");
    }

    /// Closing stops the search; the tab's menu and groups treat it as any
    /// other; another workspace takes it away.
    #[gpui_kit::test]
    fn a_tab_closes_moves_and_goes_with_its_workspace(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let tab = open(cx, &o, "foo");
        click(cx, o.window, "results-refresh");
        let cancel = cx.update(|cx| tab.read(cx).cancel.clone());
        drop(tab);
        assert!(can(cx, &o, &crate::editing::CloseTab));
        run(cx, &o, crate::editing::CloseTab);
        assert!(!present(cx, o.window, "center-tab-results-0"));
        with(cx, o.window, |_, _| {});
        cx.run_until_parked();
        assert!(cancel.load(Ordering::Relaxed), "the search was stopped");

        open(cx, &o, "foo");
        let id = ResultsTabId(1);
        click(cx, o.window, "split-right");
        let group = cx.update(|cx| {
            let groups = &o.shell.read(cx).groups;
            groups.owner(&CenterTab::Results(id))
        });
        assert_eq!(group, 1);
        assert_eq!(rows(cx, &o), FOO);
        right_click(cx, o.window, "center-tab-results-1");
        click(cx, o.window, "tab-menu-close");
        assert!(!present(cx, o.window, "center-tab-results-1"));

        open(cx, &o, "foo");
        let other = o.dir.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        act(cx, &o, |s, w, cx| {
            s.open_workspace(coris_workspace::Workspace::single(other), w, cx)
        });
        cx.run_until_parked();
        assert!(cx.update(|cx| o.shell.read(cx).results_tabs.is_empty()));
        assert_eq!(center(cx, &o), CenterTab::Chat);
    }

    /// SC-005, FR-009. `cargo test --release -p coris_ui ten_thousand_results
    /// -- --ignored --nocapture`
    #[gpui_kit::test]
    #[ignore = "timing; run with --release -- --ignored --nocapture"]
    fn ten_thousand_results(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            for n in 0..500 {
                let text = "before\nbefore\nlet needle = 1;\nafter\nafter\nother\n".repeat(20);
                write(proj, &format!("src/dir{}/file{n}.rs", n % 20), &text);
            }
        });
        search(cx, &o, "needle");
        let start = std::time::Instant::now();
        click(cx, o.window, "search-open-in-editor");
        eprintln!("open: {:?}", start.elapsed());
        let tab = last(cx, &o);
        assert_eq!(rows_of(cx, &tab), 10_000);
        let start = std::time::Instant::now();
        click(cx, o.window, "results-context");
        settled(cx, &tab);
        let count = cx.update(|cx| tab.read(cx).rows.len());
        eprintln!("context: {:?}, {count} rows", start.elapsed());
        let start = std::time::Instant::now();
        let steps = 200;
        for n in 0..steps {
            act(cx, &o, |_, _, cx| {
                tab.update(cx, |t, cx| t.select_at(n * count / steps, cx))
            });
            with(cx, o.window, |_, _| {});
        }
        eprintln!(
            "a frame while scrolling: {:?}",
            start.elapsed() / steps as u32
        );
    }
}
