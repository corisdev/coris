//! The Search tab (`specs/010-search`): a field, options, the include and
//! exclude patterns (`specs/055-find-in-folder`) and the results of
//! `coris_project::search`, grouped by folder and file, which can be replaced
//! (`specs/072-replace-in-files`). `coris_project::results` holds the list;
//! `crate::replacing` does the replacing.
//!
//! The search runs on the background executor 200 ms after the last key and
//! streams one file at a time into the list. Each run has a generation;
//! results of an older run are dropped, and its walk is told to stop.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use coris_project::listing::Listing;
pub(crate) use coris_project::listing::group;
use coris_project::replace::Replacement;
use coris_project::results::{FileLines, ResultList, Row, Settled, View};
use coris_project::search::{FileResult, Folder, LineMatch, Matcher, Plan, Query, Request};
use futures::FutureExt as _;
use gpui_kit::base::POPUP_PRIORITY;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, ClipboardItem, Context, DismissEvent, Div,
    ElementId, Entity, EventEmitter, FocusHandle, Focusable as _, HighlightStyle,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, Point, Render, Role, ScrollStrategy, Stateful,
    StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, StyledText, Subscription,
    Task, TestSupportExt as _, UniformListScrollHandle, WeakEntity, Window, anchored, deferred,
    div, point, px, uniform_list,
};

use crate::editor::Editors;
use crate::icons::{self, Codicon, codicon};
use crate::searching::{
    DismissSelected, LIST_CONTEXT, PANEL_CONTEXT as CONTEXT, ReplaceAll, ReplaceSelected,
};
use crate::sidebar;
use crate::theme::{self, color, size};

/// How long typing must pause before the search runs.
pub const DEBOUNCE: Duration = Duration::from_millis(200);

/// How often found files are taken into the list while the search runs.
const FLUSH: Duration = Duration::from_millis(50);

/// A match to show in the editor.
#[derive(Clone, Debug)]
pub struct OpenMatch {
    pub path: PathBuf,
    pub line: u32,
    pub column: u32,
    pub matcher: Matcher,
    /// A double click: the tab stays open instead of being a preview.
    pub keep: bool,
    /// The file takes the focus; else the list keeps it.
    pub leave: bool,
}

/// Matches to replace, as the list held them.
#[derive(Clone, Debug)]
pub struct ReplaceRequest {
    /// The search they are of: a later one is not touched.
    pub generation: u64,
    pub with: Replacement,
    pub files: Vec<FileLines>,
    /// One line, by its own button: its message is shown only when it was
    /// not replaced, and the next match opens.
    pub one: bool,
    /// Ask first.
    pub ask: bool,
    /// The list is cut at the limit, and these are all of its matches.
    pub first: bool,
}

/// What the summary line says while files are replaced or put back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub undo: bool,
    pub done: usize,
    pub total: usize,
}

pub enum SearchEvent {
    Open(OpenMatch),
    /// A new search started: the highlights of the last one go.
    Cleared,
    Replace(ReplaceRequest),
    /// Cancel in the summary line.
    StopReplacing,
    /// The link to the files that failed.
    ShowFailures,
    /// "Send to agent": the list, or what is under a row of it (`080`).
    Send(Listing),
    /// "Open in editor".
    OpenTab(Listing),
    /// "Open New Search Editor".
    NewTab,
    /// The same for the only match of a listing.
    SendMatch(Listing),
}

/// The open menu of a row.
struct RowMenu {
    at: Point<Pixels>,
    popup: Entity<PopupMenu>,
    _closed: Subscription,
}

pub struct SearchPanel {
    pub(crate) input: Entity<InputState>,
    /// "files to include" and "files to exclude".
    pub(crate) include: Entity<InputState>,
    exclude: Entity<InputState>,
    match_case: bool,
    whole_word: bool,
    regex: bool,
    /// "Search only in Open Editors".
    open_only: bool,
    /// "Use Exclude Settings and Ignore Files".
    use_ignore: bool,
    /// The open files, for "Search only in Open Editors".
    editors: Option<WeakEntity<Editors>>,
    pub(crate) replace_open: bool,
    /// What the matches become (`072`).
    pub(crate) replace: Entity<InputState>,
    preserve_case: bool,
    /// A replacement or its Undo runs.
    busy: bool,
    progress: Option<Progress>,
    /// The link to the files the last one left alone.
    failures: Option<String>,
    details_open: bool,
    folders: Vec<Folder>,
    pub(crate) list: ResultList,
    /// Of the result list.
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    menu: Option<RowMenu>,
    truncated: bool,
    skipped_ignored: bool,
    searched: bool,
    error: Option<String>,
    matcher: Option<Matcher>,
    generation: u64,
    /// What gave the list.
    asked: Request,
    cancel: Arc<AtomicBool>,
    running: Option<Task<()>>,
    debounce: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SearchEvent> for SearchPanel {}

/// The files open in tabs, for "Search only in Open Editors".
pub(crate) fn open_files(editors: Option<&WeakEntity<Editors>>, cx: &App) -> Vec<PathBuf> {
    let Some(editors) = editors.and_then(|e| e.upgrade()) else {
        return Vec::new();
    };
    let docs = editors.read(cx).docs().iter();
    docs.map(|d| d.path.clone()).collect()
}

/// Runs `plan` in the background and hands what it finds to `take` in
/// batches; the last one says whether the search stopped at its limit. Setting
/// `cancel` stops the walk, dropping the task the batches.
pub(crate) fn stream<V: 'static>(
    plan: Plan,
    cancel: Arc<AtomicBool>,
    cx: &mut Context<V>,
    take: impl Fn(&mut V, Vec<(usize, FileResult)>, Option<bool>, &mut Context<V>) + 'static,
) -> Task<()> {
    // The walk's threads put what they find here; the interface takes it in
    // batches, so ten thousand matches do not mean ten thousand renders, and
    // no foreign thread wakes the interface.
    let found: Arc<Mutex<Vec<(usize, FileResult)>>> = Arc::default();
    let sink = found.clone();
    let walk = cx.background_spawn(async move {
        let push = |ix: usize, result: FileResult| {
            if let Ok(mut found) = sink.lock() {
                found.push((ix, result));
            }
        };
        plan.run(&cancel, &push).truncated
    });
    cx.spawn(async move |this, cx| {
        let batch = || std::mem::take(&mut *found.lock().unwrap_or_else(|e| e.into_inner()));
        let mut walk = walk.fuse();
        loop {
            let mut tick = cx.background_executor().timer(FLUSH).fuse();
            let done = futures::select_biased! {
                truncated = walk => Some(truncated),
                _ = tick => None,
            };
            let batch = batch();
            let alive = this.update(cx, |this, cx| take(this, batch, done, cx));
            if alive.is_err() || done.is_some() {
                return;
            }
        }
    })
}

impl Drop for SearchPanel {
    /// A closed window stops its search.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl SearchPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let include = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. *.rs, src/**"));
        let exclude = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. target, *.lock"));
        let replace = cx.new(|cx| InputState::new(window, cx).placeholder("Replace"));
        // Each field searches 200 ms after the last key, or at once on Enter.
        let mut subscriptions: Vec<Subscription> = [&input, &include, &exclude]
            .into_iter()
            .map(|field| {
                cx.subscribe_in(
                    field,
                    window,
                    |this, _, event: &InputEvent, _, cx| match event {
                        InputEvent::Change => this.schedule(cx),
                        InputEvent::PressEnter { .. } => this.run(cx),
                        _ => {}
                    },
                )
            })
            .collect();
        // This one only changes what the list shows.
        subscriptions.push(cx.subscribe(&replace, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        }));
        Self {
            input,
            include,
            exclude,
            match_case: false,
            whole_word: false,
            regex: false,
            open_only: false,
            use_ignore: true,
            editors: None,
            replace_open: true,
            replace,
            preserve_case: false,
            busy: false,
            progress: None,
            failures: None,
            details_open: true,
            folders: Vec::new(),
            list: ResultList::default(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            menu: None,
            truncated: false,
            skipped_ignored: false,
            searched: false,
            error: None,
            matcher: None,
            generation: 0,
            asked: Request::default(),
            cancel: Arc::new(AtomicBool::new(false)),
            running: None,
            debounce: None,
            _subscriptions: subscriptions,
        }
    }

    /// The open files "Search only in Open Editors" reads.
    pub(crate) fn set_editors(&mut self, editors: WeakEntity<Editors>) {
        self.editors = Some(editors);
    }

    /// The folders a search covers, and the open files.
    pub(crate) fn sources(&self) -> (&[Folder], Option<&WeakEntity<Editors>>) {
        (&self.folders, self.editors.as_ref())
    }

    /// The folders of the workspace that can be searched; a change re-runs.
    pub fn set_folders(&mut self, folders: Vec<Folder>, cx: &mut Context<Self>) {
        if folders == self.folders {
            return;
        }
        self.folders = folders;
        self.run(cx);
    }

    /// Whether "Use Regular Expression" is on.
    pub(crate) fn regex(&self) -> bool {
        self.regex
    }

    /// "Find in Folder…": `text` in "files to include", the details shown.
    pub(crate) fn set_include(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.include
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.details_open = true;
        self.run(cx);
    }

    /// Puts the focus in the field with its text selected.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn schedule(&mut self, cx: &mut Context<Self>) {
        self.debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| this.run(cx)).ok();
        }));
    }

    /// What the fields and toggles ask for now.
    fn request(&self, cx: &App) -> Request {
        Request {
            query: Query {
                text: self.input.read(cx).value().to_string(),
                match_case: self.match_case,
                whole_word: self.whole_word,
                regex: self.regex,
            },
            include: self.include.read(cx).value().to_string(),
            exclude: self.exclude.read(cx).value().to_string(),
            open_only: self.open_only,
            use_ignore: self.use_ignore,
        }
    }

    /// Stops the running search, if any.
    pub fn stop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.running = None;
    }

    /// Starts the search for what the field holds now.
    pub fn run(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.debounce = None;
        self.generation += 1;
        self.list = ResultList::new(Vec::new(), self.list.view());
        self.truncated = false;
        self.error = None;
        self.matcher = None;
        self.searched = false;
        cx.emit(SearchEvent::Cleared);
        self.asked = self.request(cx);
        let open = open_files(self.editors.as_ref(), cx);
        let plan = match self.asked.plan(&self.folders, &open) {
            Ok(Some(plan)) => plan,
            Ok(None) => {
                cx.notify();
                return;
            }
            Err(e) => {
                self.error = Some(e);
                cx.notify();
                return;
            }
        };
        self.skipped_ignored = plan.skips_ignored();
        self.list = ResultList::new(plan.folders(), self.list.view());
        self.matcher = Some(plan.matcher().clone());
        self.cancel = Arc::default();
        let generation = self.generation;
        self.running = Some(stream(
            plan,
            self.cancel.clone(),
            cx,
            move |this, batch, done, cx| {
                this.add(generation, batch, cx);
                if let Some(truncated) = done
                    && this.generation == generation
                {
                    this.truncated = truncated;
                    this.searched = true;
                    cx.notify();
                }
            },
        ));
        cx.notify();
    }

    /// Takes in a batch of found files.
    fn add(&mut self, generation: u64, batch: Vec<(usize, FileResult)>, cx: &mut Context<Self>) {
        if generation == self.generation && !batch.is_empty() {
            self.list.add(batch);
            cx.notify();
        }
    }

    fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.list.set_view(view);
        cx.notify();
    }

    /// Whether the list has no result.
    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    fn toggle_option(&mut self, which: u8, cx: &mut Context<Self>) {
        match which {
            0 => self.match_case = !self.match_case,
            1 => self.whole_word = !self.whole_word,
            _ => self.regex = !self.regex,
        }
        self.run(cx);
    }

    fn toggle_open_only(&mut self, cx: &mut Context<Self>) {
        self.open_only = !self.open_only;
        self.run(cx);
    }

    fn toggle_use_ignore(&mut self, cx: &mut Context<Self>) {
        self.use_ignore = !self.use_ignore;
        self.run(cx);
    }

    /// Puts `query` in the field and searches for it.
    pub fn set_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let query = query.to_string();
        self.input
            .update(cx, |input, cx| input.set_value(query, window, cx));
        self.run(cx);
    }

    /// Empties the field, which clears the results.
    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.run(cx);
    }

    fn open(&mut self, row: Row, keep: bool, leave: bool, cx: &mut Context<Self>) {
        let (Row::Match(fi, i, m), Some(matcher)) = (row, self.matcher.clone()) else {
            return;
        };
        self.list.select(row);
        self.show_selected();
        let (folder, file) = (self.list.folder(fi), self.list.file(fi, i));
        let line = &file.lines[m].found;
        cx.emit(SearchEvent::Open(OpenMatch {
            path: folder.root.join(&file.rel),
            line: line.line,
            column: line.column,
            matcher,
            keep,
            leave,
        }));
        cx.notify();
    }

    fn show_selected(&self) {
        let selected = self.list.selected();
        let mut rows = self.list.rows().iter();
        if let Some(at) = rows.position(|(row, _)| Some(*row) == selected) {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    /// The keys of the list, as those of the References list. Replace and
    /// Dismiss are actions.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if key == "menu" || key == "f10" && event.keystroke.modifiers.shift {
            // Under the selected row.
            let selected = self.list.selected();
            let mut rows = self.list.rows().iter();
            if let Some(at) = rows.position(|(row, _)| Some(*row) == selected) {
                let list = self.scroll.0.borrow().base_handle.clone();
                let depth = self.list.rows()[at].1;
                let below = point(
                    size(theme::TREE_INDENT * (depth + 1) as f32),
                    theme::room(theme::TREE_ROW_HEIGHT, theme::TEXT_BASE) * (at + 1) as f32,
                );
                let at = list.bounds().origin + list.offset() + below;
                self.open_menu(at, window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        match (event.keystroke.key.as_str(), self.list.selected()) {
            ("down", _) => self.list.select_beside(true),
            ("up", _) => self.list.select_beside(false),
            ("left", Some(_)) => self.list.fold_selected(false),
            ("right", Some(_)) => self.list.fold_selected(true),
            ("enter", Some(row @ Row::Match(..))) => self.open(row, false, true, cx),
            ("enter", Some(row)) => self.list.toggle(row),
            _ => return,
        }
        self.show_selected();
        cx.stop_propagation();
        cx.notify();
    }

    /// As while a search runs, or after it.
    #[cfg(test)]
    pub(crate) fn set_searched(&mut self, searched: bool, cx: &mut Context<Self>) {
        self.searched = searched;
        cx.notify();
    }

    /// Whether the search ended with results.
    pub(crate) fn has_listing(&self) -> bool {
        self.searched && !self.list.is_empty()
    }

    /// A copy of what is under `row`, or of the whole list, once the search
    /// ended with results (`080`).
    pub(crate) fn listing(&self, row: Option<Row>) -> Option<Listing> {
        self.has_listing()
            .then(|| self.list.listing(row, &self.asked, self.truncated))
    }

    /// The menu of the selected row (`080` US2), at `at` in the window. Its
    /// items act on the row selected then, which stays the same when the
    /// list changes under the menu.
    fn open_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.list.selected() else {
            return;
        };
        window.focus(&self.focus, cx);
        let ready = self.searched;
        let panel = cx.entity().downgrade();
        type Act = fn(&mut SearchPanel, Row, &mut Context<SearchPanel>);
        let item = move |label: &'static str, on: bool, act: Act| {
            let panel = panel.clone();
            PopupMenuItem::new(label)
                .disabled(!on)
                .on_click(move |_, _, cx| {
                    let act = |this: &mut Self, cx: &mut Context<Self>| {
                        if let Some(row) = this.list.selected() {
                            act(this, row, cx);
                        }
                    };
                    panel.update(cx, act).ok();
                })
        };
        let before = self.focus.clone();
        let popup = PopupMenu::build(window, cx, |menu, _, _| {
            menu.action_context(before)
                .when(matches!(row, Row::File(..) | Row::Match(..)), |menu| {
                    menu.item(item("Open", true, |this, row, cx| {
                        let row = match row {
                            Row::File(fi, i) => Row::Match(fi, i, 0),
                            row => row,
                        };
                        this.open(row, false, true, cx);
                    }))
                })
                .item(item("Send to Agent", ready, |this, row, cx| {
                    if let Some(listing) = this.listing(Some(row)) {
                        cx.emit(match row {
                            Row::Match(..) => SearchEvent::SendMatch(listing),
                            _ => SearchEvent::Send(listing),
                        });
                    }
                }))
                .item(item("Copy", ready, |this, row, cx| {
                    let text = this.listing(Some(row)).and_then(|listing| match row {
                        Row::Match(..) => listing.first_line(),
                        _ => Some(listing.text()),
                    });
                    if let Some(text) = text {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }))
                .separator()
                .item(item("Dismiss", true, |this, row, cx| this.dismiss(row, cx)))
        });
        let closed = cx.subscribe(&popup, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        popup.focus_handle(cx).focus(window, cx);
        self.menu = Some(RowMenu {
            at,
            popup,
            _closed: closed,
        });
        cx.notify();
    }

    /// Takes a row and what is under it off the list (`072` US2).
    fn dismiss(&mut self, row: Row, cx: &mut Context<Self>) {
        self.list.dismiss(row);
        self.show_selected();
        cx.notify();
    }

    /// Whether Replace All and Replace can act.
    fn can_replace(&self) -> bool {
        self.replace_open && self.searched && !self.busy && !self.list.is_empty()
    }

    /// Asks the shell to replace what is under `row`, or the whole list.
    fn replace_rows(&mut self, row: Option<Row>, cx: &mut Context<Self>) {
        let Some(matcher) = self.matcher.clone().filter(|_| self.can_replace()) else {
            return;
        };
        if let Some(row) = row {
            self.list.select(row);
        }
        cx.emit(SearchEvent::Replace(ReplaceRequest {
            generation: self.generation,
            with: Replacement {
                matcher,
                with: self.replace.read(cx).value().to_string(),
                preserve_case: self.preserve_case,
            },
            files: self.list.listed(row),
            one: matches!(row, Some(Row::Match(..))),
            ask: !matches!(row, Some(Row::File(..) | Row::Match(..))),
            first: self.truncated && row.is_none(),
        }));
        cx.notify();
    }

    /// A replacement or an Undo started.
    pub(crate) fn replacing_started(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.failures = None;
        cx.notify();
    }

    pub(crate) fn set_progress(&mut self, progress: Progress, cx: &mut Context<Self>) {
        self.progress = Some(progress);
        cx.notify();
    }

    /// What a replacement did, unless another search ran since.
    pub(crate) fn settle(&mut self, generation: u64, files: &[Settled], cx: &mut Context<Self>) {
        if generation == self.generation {
            self.list.settle(files);
            cx.notify();
        }
    }

    /// The replacement or Undo ended. `again` runs the search anew;
    /// `failures` is the text of the link to the files left alone.
    pub(crate) fn replacing_ended(
        &mut self,
        generation: Option<u64>,
        again: bool,
        failures: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        self.progress = None;
        self.failures = failures;
        if again || (self.truncated && generation == Some(self.generation)) {
            self.run(cx);
        }
        cx.notify();
    }

    /// The number of the search whose results are listed.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Opens the selected match and keeps the focus where it is.
    pub(crate) fn open_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.list.selected() {
            self.open(row, false, false, cx);
        }
    }

    /// Opens the next (or previous) result, wrapping at the ends.
    pub fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(row) = self.list.step(forward) {
            self.open(row, false, true, cx);
        }
    }

    /// The summary line, or the error of the expression.
    fn summary(&self) -> Option<(String, bool)> {
        if let Some(error) = &self.error {
            return Some((error.clone(), true));
        }
        self.matcher.as_ref()?;
        let (files, total) = (self.list.file_count(), self.list.total());
        if total == 0 {
            return self.searched.then(|| ("No results".to_string(), false));
        }
        let mut text = counted(total, files, self.truncated);
        if !self.searched {
            text.push('\u{2026}');
        } else if self.skipped_ignored {
            text.push_str(" \u{b7} ignored files skipped");
        }
        Some((text, false))
    }
}

/// "11 results in 4 files"; "10,000+" of a list that stopped at its limit.
pub(crate) fn counted(total: usize, files: usize, truncated: bool) -> String {
    let count = group(total);
    let (more, results) = match (truncated, total) {
        (true, _) => ("+", "results"),
        (false, 1) => ("", "result"),
        (false, _) => ("", "results"),
    };
    let in_files = if files == 1 { "file" } else { "files" };
    format!("{count}{more} {results} in {files} {in_files}")
}

pub(crate) fn key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A toggle inside a field (`.sb`): 20 px, filled when on.
pub(crate) fn toggle(
    name: &'static str,
    label: &'static str,
    icon: Codicon,
    on: bool,
) -> Stateful<Div> {
    toggle_box(name, label, icon, on)
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
}

fn toggle_box(name: &'static str, label: &'static str, icon: Codicon, on: bool) -> Stateful<Div> {
    div()
        .id(name)
        .size(size(theme::SEARCH_TOGGLE_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_FIELD))
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(on)
        .when(on, |this| {
            this.bg(color(theme::SEARCH_TOGGLE_ON))
                .border_1()
                .border_color(color(theme::PRIMARY))
        })
        .child(codicon(
            icon,
            theme::TREE_ICON_SIZE,
            if on {
                theme::FOREGROUND_BRIGHT
            } else {
                theme::MUTED
            },
        ))
}

/// A field's box (`.si`).
pub(crate) fn field(height: f32) -> Div {
    div()
        .h(size(height))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_2))
        .pl(size(theme::SPACE_7))
        .pr(size(3.))
        .rounded(size(theme::RADIUS_FIELD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::SUNKEN))
        .text_size(theme::text(theme::TEXT_BASE))
}

/// Why the links wait.
pub(crate) const SEARCHING: &str = "available when the search ends";

/// A link in the summary line, faded with the reason while it cannot act.
pub(crate) fn summary_link(
    name: &'static str,
    label: &'static str,
    token: u32,
    why: Option<&'static str>,
) -> Stateful<Div> {
    let link = div()
        .id(name)
        .text_color(color(token))
        .role(Role::Button)
        .aria_label(label)
        .child(label);
    match why {
        None => link.cursor_pointer(),
        Some(why) => link
            .opacity(theme::DISABLED_OPACITY)
            .aria_description(why)
            .tooltip(move |window, cx| Tooltip::new(format!("{label} ({why})")).build(window, cx)),
    }
}

pub(crate) fn highlighted(text: &str, ranges: &[Range<usize>]) -> StyledText {
    let style = HighlightStyle {
        background_color: Some(color(theme::MATCH_HIGHLIGHT).into()),
        color: Some(color(theme::FOREGROUND_BRIGHT).into()),
        ..HighlightStyle::default()
    };
    StyledText::new(text.to_string()).with_highlights(
        ranges
            .iter()
            .map(|r| (r.clone(), style))
            .collect::<Vec<_>>(),
    )
}

/// A match line without its indent and line end, the hits moved to match.
pub(crate) fn trimmed(text: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let end = text.trim_end().len();
    let start = text[..end].len() - text[..end].trim_start().len();
    let ranges = ranges
        .iter()
        .filter(|r| r.end > start && r.start < end)
        .map(|r| r.start.max(start) - start..r.end.min(end) - start)
        .collect();
    (text[start..end].to_string(), ranges)
}

/// The group of a row and its buttons, for hovering.
const ROW: &str = "search-row";

/// A match line with what each match becomes after it (`None`: too long to
/// preview): the text, and the ranges of the old and the new in it. The indent
/// goes, but for a match in it.
fn previewed(
    line: &str,
    ranges: &[Range<usize>],
    news: &[Option<String>],
) -> (String, Vec<Range<usize>>, Vec<Range<usize>>) {
    let indent = line.len() - line.trim_start().len();
    let mut at = ranges.first().map_or(indent, |r| r.start.min(indent));
    let (mut text, mut old, mut new) = (String::new(), Vec::new(), Vec::new());
    let put = |text: &mut String, part: &str| {
        let start = text.len();
        text.push_str(part);
        start..text.len()
    };
    for (range, becomes) in ranges.iter().zip(news) {
        put(&mut text, &line[at..range.start]);
        old.push(put(&mut text, &line[range.clone()]));
        // One row: a line break is drawn as a sign.
        let becomes = becomes.as_deref().unwrap_or("\u{2026}");
        new.push(put(&mut text, &becomes.replace('\n', "\u{21b5}")));
        at = range.end;
    }
    put(&mut text, line[at..].trim_end());
    (text, old, new)
}

impl SearchPanel {
    /// Replace and Dismiss at the right of a row (`072` US2): on the
    /// selected row and under the pointer.
    fn row_actions(&self, id: &str, row: Row, cx: &mut Context<Self>) -> Div {
        let selected = self.list.selected() == Some(row);
        let replace = self.replace_open.then(|| {
            let (label, icon) = match row {
                Row::Match(..) => ("Replace", Codicon::Replace),
                _ => ("Replace All", Codicon::ReplaceAll),
            };
            let id = ElementId::Name(format!("{id}-replace").into());
            if self.can_replace() {
                sidebar::action(id, label, icon).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus, cx);
                        this.replace_rows(Some(row), cx);
                    },
                ))
            } else {
                sidebar::disabled_action(id, label, icon, self.why_not())
            }
            .test_support()
        });
        let dismiss = sidebar::action(
            ElementId::Name(format!("{id}-dismiss").into()),
            "Dismiss",
            Codicon::Close,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            window.focus(&this.focus, cx);
            this.dismiss(row, cx);
        }))
        .test_support();
        div()
            .flex()
            .flex_shrink_0()
            .ml_auto()
            // Over the end of the row, so at rest the text has all of it.
            .when(!selected, |this| {
                this.absolute()
                    .right(size(theme::SPACE_4))
                    .bg(color(theme::ELEVATED))
                    .opacity(0.)
                    .group_hover(ROW, |s| s.opacity(1.))
            })
            .children(replace)
            .child(dismiss)
    }

    /// Why Replace and Replace All are faded.
    fn why_not(&self) -> &'static str {
        if self.busy {
            "a replacement is running"
        } else if self.matcher.is_some() && !self.searched {
            "the search is running"
        } else {
            "no results"
        }
    }

    /// The text of a match line: with a replacement typed, each match struck
    /// through and followed by what it becomes. Also the row's name then.
    fn match_text(&self, line: &LineMatch, cx: &App) -> (StyledText, Option<String>) {
        let with = self.replace.read(cx).value();
        let matcher = match &self.matcher {
            Some(matcher) if self.replace_open && !with.is_empty() => matcher,
            _ => {
                let (text, ranges) = trimmed(&line.text, &line.ranges);
                return (highlighted(&text, &ranges), None);
            }
        };
        let news: Vec<Option<String>> = (0..line.ranges.len())
            .map(|i| matcher.preview(line, i, &with, self.preserve_case))
            .collect();
        let (text, old, new) = previewed(&line.text, &line.ranges, &news);
        let named: Vec<&str> = new.iter().map(|r| &text[r.clone()]).collect();
        let plain = trimmed(&line.text, &[]).0;
        let mut name = format!("{plain}, replaced by {}", named.join(", "));
        if news.contains(&None) {
            name.push_str(". Too long to preview");
        }
        let style = |token: u32| HighlightStyle {
            background_color: Some(color(token).into()),
            color: Some(color(theme::FOREGROUND_BRIGHT).into()),
            ..HighlightStyle::default()
        };
        let struck = HighlightStyle {
            strikethrough: Some(StrikethroughStyle {
                thickness: size(1.),
                color: None,
            }),
            ..style(theme::REMOVED_BACKGROUND)
        };
        let marks = old.into_iter().zip(new).flat_map(|(old, new)| {
            [(old, struck), (new, style(theme::ADDED_BACKGROUND))]
                .into_iter()
                .filter(|(range, _)| !range.is_empty())
        });
        let marks: Vec<_> = marks.collect();
        (StyledText::new(text).with_highlights(marks), Some(name))
    }

    fn render_row(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let (row, depth) = self.list.rows()[at];
        let selected = self.list.selected() == Some(row);
        let open = self.list.is_open(row);
        let panel = cx.entity();
        let line = |id: String| {
            sidebar::tree_row(depth)
                .id(ElementId::Name(id.into()))
                .group(ROW)
                .cursor_pointer()
                .aria_selected(selected)
                .map(|this| {
                    if selected {
                        this.bg(color(theme::SELECTED))
                    } else {
                        this.hover(|style| style.bg(color(theme::ELEVATED)))
                    }
                })
                .on_mouse_down(MouseButton::Right, {
                    let panel = panel.clone();
                    move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                        panel.update(cx, |this, cx| {
                            this.list.select(row);
                            this.open_menu(event.position, window, cx);
                        });
                        // The list would take the keys from the menu.
                        window.prevent_default();
                    }
                })
        };
        let bright = |text: String| {
            div()
                .min_w_0()
                .truncate()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(text)
        };
        // A click selects the row and folds or opens it.
        let toggle = cx.listener(move |this, _: &ClickEvent, window, cx| {
            window.focus(&this.focus, cx);
            this.list.select(row);
            this.list.toggle(row);
            cx.notify();
        });
        match row {
            Row::Folder(fi) => {
                let folder = self.list.folder(fi);
                let count: usize = folder.files.iter().map(|f| f.count()).sum();
                let id = format!("search-folder-{}", folder.name);
                let actions = self.row_actions(&id, row, cx);
                line(id)
                    .aria_expanded(open)
                    .child(sidebar::twisty(Some(open)))
                    .child(icons::material(icons::root_icon(&folder.name, open)))
                    .child(bright(folder.name.clone()))
                    .child(sidebar::badge(count.to_string()))
                    .child(actions)
                    .on_click(toggle)
                    .test_support()
                    .into_any_element()
            }
            Row::Dir(ix) => {
                let dir = self.list.dir(ix);
                let folder = self.list.folder(dir.folder);
                let name = dir
                    .rel
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let id = format!("search-dir-{}-{}", folder.name, key(&dir.rel));
                let actions = self.row_actions(&id, row, cx);
                line(id)
                    .aria_expanded(open)
                    .child(sidebar::twisty(Some(open)))
                    .child(icons::material(icons::folder_icon(&name, open)))
                    .child(bright(dir.label.clone()))
                    .child(sidebar::badge(dir.count.to_string()))
                    .child(actions)
                    .on_click(toggle)
                    .test_support()
                    .into_any_element()
            }
            Row::File(fi, i) => {
                let file = self.list.file(fi, i);
                let name = file
                    .rel
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                // In the tree the directory rows say where the file is.
                let dir = match self.list.view() {
                    View::List => file.rel.parent().map(key).unwrap_or_default(),
                    View::Tree => String::new(),
                };
                let folder = &self.list.folder(fi).name;
                let id = format!("search-file-{folder}-{}", key(&file.rel));
                let actions = self.row_actions(&id, row, cx);
                line(id)
                    .aria_expanded(open)
                    .child(sidebar::twisty(Some(open)))
                    .child(icons::material(icons::file_icon(&name)))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(name),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(dir),
                    )
                    .child(sidebar::badge(file.count().to_string()))
                    .child(actions)
                    .on_click(toggle)
                    .test_support()
                    .into_any_element()
            }
            Row::Match(fi, i, m) => {
                let file = self.list.file(fi, i);
                let (text, name) = self.match_text(&file.lines[m].found, cx);
                let inset = theme::SEARCH_LINE_INSET + theme::TREE_INDENT * (depth - 2) as f32;
                let folder = &self.list.folder(fi).name;
                let id = format!("search-match-{folder}-{}-{m}", key(&file.rel));
                let actions = self.row_actions(&id, row, cx);
                line(id)
                    .pl(size(inset))
                    .pr(size(theme::SPACE_4))
                    .text_color(color(theme::FOREGROUND))
                    .when_some(name, |this, name| this.aria_label(name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .truncate()
                            .child(text),
                    )
                    .child(actions)
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        let double = event.click_count() == 2;
                        window.focus(&this.focus, cx);
                        this.open(row, double, double, cx)
                    }))
                    .test_support()
                    .into_any_element()
            }
        }
    }

    fn title_actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            sidebar::action("search-refresh", "Refresh", Codicon::Refresh)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.run(cx)))
                .test_support()
                .into_any_element(),
            sidebar::action("search-clear", "Clear Search Results", Codicon::ClearAll)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear(window, cx)))
                .test_support()
                .into_any_element(),
            sidebar::action(
                "search-new-editor",
                "Open New Search Editor",
                Codicon::NewFile,
            )
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SearchEvent::NewTab)))
            .test_support()
            .into_any_element(),
            match self.list.view() {
                View::List => {
                    sidebar::action("search-view-tree", "View as Tree", Codicon::ListTree).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.set_view(View::Tree, cx)),
                    )
                }
                View::Tree => {
                    sidebar::action("search-view-list", "View as List", Codicon::ListFlat).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.set_view(View::List, cx)),
                    )
                }
            }
            .test_support()
            .into_any_element(),
            if self.list.rows().is_empty() || self.list.any_open() {
                sidebar::action("search-collapse", "Collapse All", Codicon::CollapseAll).on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.list.collapse_all();
                        cx.notify();
                    }),
                )
            } else {
                sidebar::action("search-expand", "Expand All", Codicon::ExpandAll).on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.list.expand_all();
                        cx.notify();
                    }),
                )
            }
            .test_support()
            .into_any_element(),
        ]
    }

    /// The search field, and the replace field under it when open.
    fn render_fields(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let height = self.fields_height();
        let search = field(theme::SEARCH_INPUT_HEIGHT)
            .when(focused, |this| this.border_color(color(theme::PRIMARY)))
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .child(
                div()
                    .id("search-field")
                    .flex_1()
                    .min_w_0()
                    .child(
                        Input::new(&self.input)
                            .appearance(false)
                            .px_0()
                            .text_size(theme::text(theme::TEXT_BASE)),
                    )
                    .test_support(),
            )
            .child(
                toggle(
                    "search-case",
                    "Match Case",
                    Codicon::CaseSensitive,
                    self.match_case,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_option(0, cx)))
                .test_support(),
            )
            .child(
                toggle(
                    "search-word",
                    "Match Whole Word",
                    Codicon::WholeWord,
                    self.whole_word,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_option(1, cx)))
                .test_support(),
            )
            .child(
                toggle(
                    "search-regex",
                    "Use Regular Expression",
                    Codicon::Regex,
                    self.regex,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_option(2, cx)))
                .test_support(),
            );
        let replace = self.replace_open.then(|| {
            let focused = self.replace.read(cx).focus_handle(cx).is_focused(window);
            let all = if self.can_replace() {
                toggle(
                    "search-replace-all",
                    "Replace All",
                    Codicon::ReplaceAll,
                    false,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.replace_rows(None, cx)))
            } else {
                let why = self.why_not();
                toggle_box(
                    "search-replace-all",
                    "Replace All",
                    Codicon::ReplaceAll,
                    false,
                )
                .opacity(theme::DISABLED_OPACITY)
                .aria_description(why)
                .tooltip(move |window, cx| {
                    Tooltip::new(format!("Replace All ({why})")).build(window, cx)
                })
            };
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .child(
                    field(theme::SEARCH_INPUT_HEIGHT)
                        .flex_1()
                        .min_w_0()
                        .when(focused, |this| this.border_color(color(theme::PRIMARY)))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(
                            div()
                                .id("search-replace")
                                .flex_1()
                                .min_w_0()
                                .child(
                                    Input::new(&self.replace)
                                        .appearance(false)
                                        .px_0()
                                        .text_size(theme::text(theme::TEXT_BASE)),
                                )
                                .test_support(),
                        )
                        .child(
                            toggle(
                                "search-preserve-case",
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
                .child(all.test_support())
        });
        div()
            .flex()
            .flex_shrink_0()
            .gap(size(theme::SPACE_2))
            .pt(size(theme::SPACE_2))
            .pr(size(theme::SPACE_10))
            .pl(size(theme::SPACE_2))
            .child(
                div()
                    .id("search-toggle-replace")
                    .w(size(theme::SEARCH_REPLACE_TOGGLE_WIDTH))
                    .h(size(height))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(size(theme::RADIUS_FIELD))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(theme::BORDER_STRONG)))
                    .role(Role::Button)
                    .aria_label("Toggle Replace")
                    .aria_expanded(self.replace_open)
                    .child(codicon(
                        if self.replace_open {
                            Codicon::ChevronDown
                        } else {
                            Codicon::ChevronRight
                        },
                        theme::TREE_CHEVRON_SIZE,
                        theme::MUTED,
                    ))
                    .tooltip(|window, cx| Tooltip::new("Toggle Replace").build(window, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.replace_open = !this.replace_open;
                        cx.notify();
                    }))
                    .test_support(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(size(theme::SPACE_4))
                    .child(search)
                    .children(replace),
            )
    }

    fn fields_height(&self) -> f32 {
        if self.replace_open {
            theme::SEARCH_INPUT_HEIGHT * 2. + theme::SPACE_4
        } else {
            theme::SEARCH_INPUT_HEIGHT
        }
    }

    /// The include and exclude fields with their toggles.
    fn render_details(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let label = |text: &'static str| {
            div()
                .h(theme::room(theme::SEARCH_LABEL_HEIGHT, theme::TEXT_BASE))
                .flex()
                .items_center()
                .child(text)
        };
        let input = |name: &'static str, state: &Entity<InputState>, cx: &App| {
            let focused = state.read(cx).focus_handle(cx).is_focused(window);
            field(theme::SEARCH_DETAIL_INPUT_HEIGHT)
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
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(size(3.))
            .pl(size(theme::SEARCH_DETAILS_INSET))
            .pr(size(theme::SPACE_10))
            .text_size(theme::text(theme::TEXT_XS))
            .text_color(color(theme::FOREGROUND))
            .child(label("files to include"))
            .child(
                input("search-include", &self.include, cx).child(
                    toggle(
                        "search-open-editors",
                        "Search only in Open Editors",
                        Codicon::Book,
                        self.open_only,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_open_only(cx)))
                    .test_support(),
                ),
            )
            .child(label("files to exclude").mt(size(3.)))
            .child(
                input("search-exclude", &self.exclude, cx).child(
                    toggle(
                        "search-use-ignore",
                        "Use Exclude Settings and Ignore Files",
                        Codicon::Exclude,
                        self.use_ignore,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_use_ignore(cx)))
                    .test_support(),
                ),
            )
    }
}

impl Render for SearchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let summary = self.summary().map(|(text, error)| {
            let links = !error && !self.list.is_empty();
            let why = (!self.searched).then_some(SEARCHING);
            div()
                .flex()
                .flex_wrap()
                .flex_shrink_0()
                .pt(size(theme::SPACE_8))
                .pr(size(theme::SPACE_10))
                .pb(size(theme::SPACE_4))
                .pl(size(theme::SEARCH_DETAILS_INSET))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(if error { theme::DANGER } else { theme::MUTED }))
                .child(
                    div()
                        .id("search-summary")
                        .aria_label(text.clone())
                        .child(text)
                        .test_support(),
                )
                .when(links, |this| {
                    this.child("\u{a0}-\u{a0}")
                        .child(
                            summary_link(
                                "search-open-in-editor",
                                "Open in editor",
                                theme::PRIMARY,
                                why,
                            )
                            .when(why.is_none(), |link| {
                                link.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    if let Some(listing) = this.listing(None) {
                                        cx.emit(SearchEvent::OpenTab(listing));
                                    }
                                }))
                            })
                            .test_support(),
                        )
                        .child("\u{a0}-\u{a0}")
                        .child(
                            summary_link(
                                "search-send-to-agent",
                                "Send to agent",
                                theme::AGENT,
                                why,
                            )
                            .when(why.is_none(), |link| {
                                link.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    if let Some(listing) = this.listing(None) {
                                        cx.emit(SearchEvent::Send(listing));
                                    }
                                }))
                            })
                            .test_support(),
                        )
                })
        });
        let link = |id: &'static str, label: String| {
            div()
                .id(id)
                .cursor_pointer()
                .text_color(color(theme::PRIMARY))
                .role(Role::Button)
                .aria_label(label.clone())
                .child(label)
        };
        // The files being replaced, or those that were left alone.
        let files = if let Some(Progress { undo, done, total }) = self.progress {
            let verb = if undo { "Undoing" } else { "Replacing" };
            let text = format!("{verb}\u{2026} {} of {} files", group(done), group(total));
            Some((
                div()
                    .id("search-progress")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .child(text)
                    .test_support()
                    .into_any_element(),
                link("search-progress-cancel", "Cancel".into())
                    .on_click(
                        cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SearchEvent::StopReplacing)),
                    )
                    .test_support(),
            ))
        } else {
            self.failures.clone().map(|text| {
                (
                    div().into_any_element(),
                    link("search-failures", text)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(SearchEvent::ShowFailures)
                        }))
                        .test_support(),
                )
            })
        };
        let files = files.map(|(text, link)| {
            div()
                .flex()
                .flex_shrink_0()
                .gap(size(theme::SPACE_4))
                .pt(size(theme::SPACE_4))
                .pr(size(theme::SPACE_10))
                .pl(size(theme::SEARCH_DETAILS_INSET))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(text)
                .child(link)
        });
        let details_toggle = div()
            .h(size(theme::SEARCH_DETAILS_HEIGHT))
            .flex()
            .flex_shrink_0()
            .justify_end()
            .px(size(theme::SPACE_10))
            .child(
                div()
                    .id("search-details")
                    .w(size(theme::SEARCH_TOGGLE_SIZE))
                    .h(size(theme::SEARCH_DETAILS_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(size(theme::RADIUS_FIELD))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(theme::BORDER_STRONG)))
                    .role(Role::Button)
                    .aria_label("Toggle Search Details")
                    .aria_expanded(self.details_open)
                    .child(codicon(
                        Codicon::Ellipsis,
                        theme::TREE_ICON_SIZE,
                        theme::MUTED,
                    ))
                    .tooltip(|window, cx| Tooltip::new("Toggle Search Details").build(window, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.details_open = !this.details_open;
                        cx.notify();
                    }))
                    .test_support(),
            );
        let actions = self.title_actions(cx);
        let fields = self.render_fields(window, cx);
        let details = self.details_open.then(|| self.render_details(window, cx));
        div()
            .id("search-view")
            .key_context(CONTEXT)
            .when(self.can_replace(), |this| {
                this.on_action(
                    cx.listener(|this, _: &ReplaceAll, _, cx| this.replace_rows(None, cx)),
                )
                .when(self.list.selected().is_some(), |this| {
                    this.on_action(cx.listener(|this, _: &ReplaceSelected, _, cx| {
                        this.replace_rows(this.list.selected(), cx)
                    }))
                })
            })
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(sidebar::title_row("Search", actions))
            .child(fields)
            .child(details_toggle)
            .children(details)
            .children(summary)
            .children(files)
            .child(
                div()
                    .id("search-results")
                    .key_context(LIST_CONTEXT)
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        this.on_key(event, window, cx)
                    }))
                    .when(self.list.selected().is_some(), |this| {
                        this.on_action(cx.listener(|this, _: &DismissSelected, _, cx| {
                            if let Some(row) = this.list.selected() {
                                this.dismiss(row, cx);
                            }
                        }))
                    })
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        uniform_list(
                            "search-list",
                            self.list.rows().len(),
                            cx.processor(|this, range: Range<usize>, _, cx| {
                                range.map(|at| this.render_row(at, cx)).collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.scroll)
                        .flex_1()
                        .min_h_0(),
                    ),
            )
            .children(self.menu.as_ref().map(|menu| {
                let popup = anchored()
                    .position(menu.at)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu.popup.clone());
                deferred(div().absolute().child(popup)).with_priority(POPUP_PRIORITY)
            }))
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use coris_workspace::Workspace;
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, WindowHandle};

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::startup::Boot;
    use crate::{CenterTab, RightTab, Shell};

    fn sample(proj: &Path) {
        write(proj, ".gitignore", "target/\n");
        write(proj, "a.rs", "let foo = 1;\nfoo();\n");
        write(proj, "src/b.rs", "fn Foo() {}\nfoo\n");
        write(proj, "target/c.rs", "foo\n");
    }

    fn panel(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        shell: &Entity<Shell>,
    ) -> Entity<SearchPanel> {
        let panel = cx.update(|cx| shell.read(cx).search.clone());
        click(cx, window, "right-tab-Search");
        panel
    }

    /// Types `text` over the field's text and waits out the pause.
    fn search_for(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        panel: &Entity<SearchPanel>,
        text: &str,
    ) {
        let input = cx.update(|cx| panel.read(cx).input.clone());
        fill(cx, window, &input, text);
    }

    /// Types `text` over a field's text and waits out the pause.
    fn fill(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        input: &Entity<InputState>,
        text: &str,
    ) {
        let text = text.to_string();
        cx.update_window(window.into(), |_, window, cx| {
            input.update(cx, |input, cx| {
                input.set_value("", window, cx);
                input.insert(text, window, cx);
            })
        })
        .unwrap();
        cx.executor().advance_clock(DEBOUNCE);
        cx.run_until_parked();
        with(cx, window, |_, _| {});
    }

    fn summary(cx: &mut TestAppContext, o: &Opened) -> String {
        label(cx, o.window, "search-summary")
    }

    fn act(cx: &mut TestAppContext, o: &Opened, action: Box<dyn gpui_kit::Action>) {
        cx.update_window(o.window.into(), |_, window, cx| {
            window.dispatch_action(action, cx)
        })
        .unwrap();
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    fn counter(cx: &mut TestAppContext, o: &Opened) -> String {
        label(cx, o.window, "match-counter")
    }

    #[gpui_kit::test]
    fn typing_finds_matches_by_folder_and_file_and_skips_ignored_files(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        assert!(present(cx, o.window, "search-field"));
        search_for(cx, o.window, &p, "foo");
        assert!(present(cx, o.window, "search-folder-proj"));
        assert!(present(cx, o.window, "search-file-proj-a.rs"));
        assert!(present(cx, o.window, "search-match-proj-a.rs-0"));
        assert!(present(cx, o.window, "search-match-proj-a.rs-1"));
        assert!(present(cx, o.window, "search-file-proj-src/b.rs"));
        assert!(!present(cx, o.window, "search-file-proj-target/c.rs"));
        assert_eq!(
            summary(cx, &o),
            "4 results in 2 files \u{b7} ignored files skipped"
        );
    }

    #[gpui_kit::test]
    fn ignored_files_are_searched_when_use_ignore_files_is_off(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample(proj);
            write(
                proj,
                ".coris/settings.json",
                r#"{ "search": { "use_ignore_files": false } }"#,
            );
        });
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        assert!(present(cx, o.window, "search-file-proj-target/c.rs"));
        assert_eq!(summary(cx, &o), "5 results in 3 files");
    }

    #[gpui_kit::test]
    fn each_option_runs_the_search_again(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "Foo");
        assert!(summary(cx, &o).starts_with("4 results"));
        click(cx, o.window, "search-case");
        assert!(summary(cx, &o).starts_with("1 result in 1 file"));
        click(cx, o.window, "search-case");
        search_for(cx, o.window, &p, "fo");
        assert!(summary(cx, &o).starts_with("4 results"));
        click(cx, o.window, "search-word");
        assert_eq!(summary(cx, &o), "No results");
        click(cx, o.window, "search-word");
        click(cx, o.window, "search-regex");
        // "foo();" and, ignoring case, "fn Foo() {}".
        search_for(cx, o.window, &p, "foo\\(\\)");
        assert!(summary(cx, &o).starts_with("2 results in 2 files"));
        search_for(cx, o.window, &p, "foo(");
        let error = summary(cx, &o);
        assert!(
            !error.contains("result"),
            "an invalid regex says why: {error}"
        );
        assert!(!present(cx, o.window, "search-folder-proj"));
    }

    #[gpui_kit::test]
    fn a_file_collapses_and_a_new_query_replaces_the_results(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        click(cx, o.window, "search-file-proj-a.rs");
        assert!(!present(cx, o.window, "search-match-proj-a.rs-0"));
        click(cx, o.window, "search-file-proj-a.rs");
        assert!(present(cx, o.window, "search-match-proj-a.rs-0"));
        search_for(cx, o.window, &p, "fn Foo");
        assert!(!present(cx, o.window, "search-file-proj-a.rs"));
        assert!(present(cx, o.window, "search-file-proj-src/b.rs"));
        search_for(cx, o.window, &p, "nothing like this");
        assert_eq!(summary(cx, &o), "No results");
        search_for(cx, o.window, &p, "");
        assert!(!present(cx, o.window, "search-summary"));

        // A folder that leaves the workspace takes its results along.
        search_for(cx, o.window, &p, "foo");
        let cancel = cx.update(|cx| p.read(cx).cancel.clone());
        cx.update(|cx| p.update(cx, |p, cx| p.set_folders(Vec::new(), cx)));
        cx.run_until_parked();
        assert!(
            cancel.load(Ordering::Relaxed),
            "the last search was stopped"
        );
        assert!(!present(cx, o.window, "search-folder-proj"));
    }

    /// Two folders, `one` and `two`, each with a file holding "needle".
    fn two_folders(cx: &mut TestAppContext) -> (WindowHandle<Root>, Entity<Shell>) {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        write(&one, "x.txt", "needle\n");
        write(&two, "y.txt", "needle\n");
        write(&two, "src/z.txt", "needle\n");
        let mut workspace = Workspace::single(one);
        workspace.add_folder(two).unwrap();
        let boot = Boot::for_test(workspace, &dir.path().join("user"));
        // The folders outlive the test's window.
        std::mem::forget(dir);
        crate::tests::open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot)
    }

    fn include(cx: &mut TestAppContext, p: &Entity<SearchPanel>) -> Entity<InputState> {
        cx.update(|cx| p.read(cx).include.clone())
    }

    fn exclude(cx: &mut TestAppContext, p: &Entity<SearchPanel>) -> Entity<InputState> {
        cx.update(|cx| p.read(cx).exclude.clone())
    }

    #[gpui_kit::test]
    fn a_folder_name_in_files_to_include_limits_the_search_to_it(cx: &mut TestAppContext) {
        let (window, shell) = two_folders(cx);
        let p = panel(cx, window, &shell);
        search_for(cx, window, &p, "needle");
        assert!(present(cx, window, "search-folder-one"));
        assert!(present(cx, window, "search-folder-two"));
        assert!(!present(cx, window, "search-scope"), "no scope menu (055)");
        let inc = include(cx, &p);
        fill(cx, window, &inc, "./two");
        assert!(!present(cx, window, "search-folder-one"));
        assert!(present(cx, window, "search-file-two-y.txt"));
        assert!(label(cx, window, "search-summary").starts_with("2 results in 2 files"));
        fill(cx, window, &inc, "");
        assert!(present(cx, window, "search-folder-one"));
        assert!(present(cx, window, "search-folder-two"));
    }

    #[gpui_kit::test]
    fn include_and_exclude_patterns_filter_the_files(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample(proj);
            write(proj, "notes.md", "foo\n");
        });
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        assert!(present(cx, o.window, "search-file-proj-notes.md"));
        let (inc, exc) = (include(cx, &p), exclude(cx, &p));
        fill(cx, o.window, &inc, "*.rs");
        assert!(!present(cx, o.window, "search-file-proj-notes.md"));
        assert!(present(cx, o.window, "search-file-proj-a.rs"));
        assert!(present(cx, o.window, "search-file-proj-src/b.rs"));
        // Exclude wins over include.
        fill(cx, o.window, &exc, "src");
        assert!(present(cx, o.window, "search-file-proj-a.rs"));
        assert!(!present(cx, o.window, "search-file-proj-src/b.rs"));
        // The filter applies with the details hidden.
        click(cx, o.window, "search-details");
        assert!(!present(cx, o.window, "search-include"));
        search_for(cx, o.window, &p, "foo");
        assert!(!present(cx, o.window, "search-file-proj-src/b.rs"));
        click(cx, o.window, "search-details");
        // An invalid pattern says why and lists nothing.
        fill(cx, o.window, &inc, "src/[a");
        let error = summary(cx, &o);
        assert!(error.starts_with("files to include: `src/[a`"), "{error}");
        assert!(!present(cx, o.window, "search-folder-proj"));
    }

    #[gpui_kit::test]
    fn a_field_runs_at_once_on_enter(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        let exc = exclude(cx, &p);
        cx.update_window(o.window.into(), |_, window, cx| {
            exc.update(cx, |input, cx| {
                input.focus(window, cx);
                input.insert("src".to_string(), window, cx);
            })
        })
        .unwrap();
        cx.simulate_keystrokes(o.window.into(), "enter");
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        assert!(!present(cx, o.window, "search-file-proj-src/b.rs"));
    }

    #[gpui_kit::test]
    fn the_ignore_toggle_searches_ignored_files_when_off(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        assert!(!present(cx, o.window, "search-file-proj-target/c.rs"));
        assert!(cx.update(|cx| p.read(cx).use_ignore), "on by default");
        click(cx, o.window, "search-use-ignore");
        assert!(present(cx, o.window, "search-file-proj-target/c.rs"));
        assert_eq!(summary(cx, &o), "5 results in 3 files");
        assert!(!cx.update(|cx| p.read(cx).use_ignore));
        click(cx, o.window, "search-use-ignore");
        assert!(!present(cx, o.window, "search-file-proj-target/c.rs"));
    }

    #[gpui_kit::test]
    fn open_editors_only_searches_the_open_files(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "nothing like this");
        click(cx, o.window, "search-open-editors");
        search_for(cx, o.window, &p, "foo");
        assert_eq!(summary(cx, &o), "No results", "no file is open");
        click(cx, o.window, "search-open-editors");
        // Opening a match opens its file.
        click(cx, o.window, "search-match-proj-a.rs-0");
        click(cx, o.window, "search-open-editors");
        assert!(present(cx, o.window, "search-file-proj-a.rs"));
        assert!(!present(cx, o.window, "search-file-proj-src/b.rs"));
        click(cx, o.window, "search-open-editors");
        assert!(present(cx, o.window, "search-file-proj-src/b.rs"));
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn a_match_line_loses_its_indent_and_keeps_its_hits() {
        let (text, ranges) = trimmed("    let foo = 1;\n", &[8..11]);
        assert_eq!(text, "let foo = 1;");
        assert_eq!(ranges, vec![4..7]);
        // A hit in the indent is cut to what is left of it.
        let (text, ranges) = trimmed("  foo  \n", &[0..4, 5..7]);
        assert_eq!(text, "foo");
        assert_eq!(ranges, vec![0..2]);
    }

    #[gpui_kit::test]
    fn the_view_folds_files_and_folders_and_clears(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        click(cx, o.window, "search-collapse");
        assert!(present(cx, o.window, "search-file-proj-a.rs"));
        assert!(!present(cx, o.window, "search-match-proj-a.rs-0"));
        click(cx, o.window, "search-file-proj-a.rs");
        assert!(present(cx, o.window, "search-match-proj-a.rs-0"));
        click(cx, o.window, "search-folder-proj");
        assert!(!present(cx, o.window, "search-file-proj-a.rs"));
        // F4 opens what holds the next match.
        act(cx, &o, Box::new(crate::searching::NextMatch));
        assert!(present(cx, o.window, "search-match-proj-a.rs-0"));
        click(cx, o.window, "search-clear");
        assert!(!present(cx, o.window, "search-folder-proj"));
        assert!(!present(cx, o.window, "search-summary"));
        let text = cx.update(|cx| p.read(cx).input.read(cx).value().to_string());
        assert_eq!(text, "");

        // The replace field and the details fold away.
        assert!(present(cx, o.window, "search-replace"));
        click(cx, o.window, "search-toggle-replace");
        assert!(!present(cx, o.window, "search-replace"));
        assert!(present(cx, o.window, "search-include"));
        click(cx, o.window, "search-details");
        assert!(!present(cx, o.window, "search-include"));
    }

    fn nested(proj: &Path) {
        write(proj, "src/ui/a.rs", "needle\n");
        write(proj, "src/ui/b.rs", "needle\nneedle\n");
        write(proj, "docs/c.md", "needle\n");
        write(proj, "top.rs", "needle\n");
    }

    #[gpui_kit::test]
    fn view_as_tree_shows_directory_rows_and_view_as_list_goes_back(cx: &mut TestAppContext) {
        let o = open_proj(cx, nested);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "needle");
        // List, the default: files with their directory, no directory rows.
        assert!(present(cx, o.window, "search-view-tree"));
        assert!(present(cx, o.window, "search-file-proj-src/ui/a.rs"));
        assert!(!present(cx, o.window, "search-dir-proj-docs"));

        click(cx, o.window, "search-view-tree");
        assert!(present(cx, o.window, "search-view-list"));
        assert!(present(cx, o.window, "search-dir-proj-docs"));
        // `src` holds only `ui`: one row for both.
        assert!(present(cx, o.window, "search-dir-proj-src/ui"));
        assert!(!present(cx, o.window, "search-dir-proj-src"));
        assert!(present(cx, o.window, "search-file-proj-src/ui/a.rs"));
        // Rows on screen: directories first, then files, each by name.
        let y = |cx: &mut TestAppContext, id: &str| {
            let id = id.to_owned();
            with(cx, o.window, |w, _| w.find(id).bounds().origin.y)
        };
        assert!(y(cx, "search-dir-proj-docs") < y(cx, "search-dir-proj-src/ui"));
        assert!(y(cx, "search-file-proj-src/ui/b.rs") < y(cx, "search-file-proj-top.rs"));

        // A directory row folds what is under it.
        click(cx, o.window, "search-dir-proj-src/ui");
        assert!(!present(cx, o.window, "search-file-proj-src/ui/a.rs"));
        assert!(present(cx, o.window, "search-file-proj-top.rs"));
        click(cx, o.window, "search-dir-proj-src/ui");
        assert!(present(cx, o.window, "search-file-proj-src/ui/a.rs"));

        click(cx, o.window, "search-view-list");
        assert!(!present(cx, o.window, "search-dir-proj-docs"));
        assert!(present(cx, o.window, "search-file-proj-src/ui/a.rs"));
    }

    #[gpui_kit::test]
    fn collapse_all_folds_one_level_per_click_in_the_tree(cx: &mut TestAppContext) {
        let o = open_proj(cx, nested);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "needle");
        click(cx, o.window, "search-view-tree");
        // First click: the files fold, the directories stay open.
        click(cx, o.window, "search-collapse");
        assert!(present(cx, o.window, "search-file-proj-docs/c.md"));
        assert!(!present(cx, o.window, "search-match-proj-docs/c.md-0"));
        assert!(!present(cx, o.window, "search-match-proj-top.rs-0"));
        assert!(present(cx, o.window, "search-collapse"));
        // Second click, one folder: the top level folds and that is all.
        click(cx, o.window, "search-collapse");
        assert!(present(cx, o.window, "search-folder-proj"));
        assert!(present(cx, o.window, "search-dir-proj-docs"));
        assert!(!present(cx, o.window, "search-file-proj-docs/c.md"));
        assert!(present(cx, o.window, "search-file-proj-top.rs"));
        assert!(!present(cx, o.window, "search-collapse"));
        click(cx, o.window, "search-expand");
        assert!(present(cx, o.window, "search-match-proj-docs/c.md-0"));
        assert!(present(cx, o.window, "search-match-proj-src/ui/b.rs-1"));
        assert!(present(cx, o.window, "search-collapse"));

        // F4 follows the rows of the tree and opens what holds the match.
        click(cx, o.window, "search-collapse");
        click(cx, o.window, "search-collapse");
        act(cx, &o, Box::new(crate::searching::NextMatch));
        assert!(present(cx, o.window, "search-match-proj-docs/c.md-0"));
        act(cx, &o, Box::new(crate::searching::NextMatch));
        assert!(present(cx, o.window, "search-match-proj-src/ui/a.rs-0"));
        assert!(present(cx, o.window, "search-collapse"));
        // A new search opens every row.
        click(cx, o.window, "search-collapse");
        search_for(cx, o.window, &p, "needle");
        assert!(present(cx, o.window, "search-match-proj-top.rs-0"));
    }

    #[gpui_kit::test]
    fn collapse_all_takes_three_clicks_in_a_tree_of_two_folders(cx: &mut TestAppContext) {
        let (window, shell) = two_folders(cx);
        let p = panel(cx, window, &shell);
        search_for(cx, window, &p, "needle");
        click(cx, window, "search-view-tree");
        click(cx, window, "search-collapse");
        assert!(present(cx, window, "search-dir-two-src"));
        assert!(present(cx, window, "search-file-two-src/z.txt"));
        assert!(!present(cx, window, "search-match-two-src/z.txt-0"));
        click(cx, window, "search-collapse");
        assert!(present(cx, window, "search-dir-two-src"));
        assert!(!present(cx, window, "search-file-two-src/z.txt"));
        assert!(present(cx, window, "search-file-one-x.txt"));
        assert!(present(cx, window, "search-collapse"));
        click(cx, window, "search-collapse");
        assert!(present(cx, window, "search-folder-one"));
        assert!(!present(cx, window, "search-file-one-x.txt"));
        assert!(!present(cx, window, "search-dir-two-src"));
        assert!(present(cx, window, "search-expand"));
    }

    #[gpui_kit::test]
    fn collapse_all_in_a_list_of_two_folders_folds_files_then_folders(cx: &mut TestAppContext) {
        let (window, shell) = two_folders(cx);
        let p = panel(cx, window, &shell);
        search_for(cx, window, &p, "needle");
        click(cx, window, "search-collapse");
        assert!(present(cx, window, "search-file-one-x.txt"));
        assert!(!present(cx, window, "search-match-one-x.txt-0"));
        click(cx, window, "search-collapse");
        assert!(present(cx, window, "search-folder-one"));
        assert!(!present(cx, window, "search-file-one-x.txt"));
        assert!(present(cx, window, "search-expand"));
        click(cx, window, "search-folder-two");
        assert!(present(cx, window, "search-file-two-y.txt"));
        assert!(
            !present(cx, window, "search-match-two-y.txt-0"),
            "files stay folded"
        );
    }

    #[gpui_kit::test]
    fn collapse_all_in_a_list_of_one_folder_folds_at_once(cx: &mut TestAppContext) {
        let o = open_proj(cx, nested);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "needle");
        click(cx, o.window, "search-collapse");
        assert!(present(cx, o.window, "search-file-proj-top.rs"));
        assert!(!present(cx, o.window, "search-match-proj-top.rs-0"));
        assert!(present(cx, o.window, "search-expand"));
    }

    #[gpui_kit::test]
    fn a_match_opens_its_file_with_the_matches_highlighted(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        click(cx, o.window, "search-match-proj-a.rs-1");
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            assert!(matches!(shell.center, CenterTab::File(_)));
        });
        assert_eq!(counter(cx, &o), "Match 2 of 2");
        assert_eq!(label(cx, o.window, "cursor-position"), "Ln 2, Col 1");
        let ranges = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let id = shell.active_doc().unwrap();
            let editors = shell.editors.read(cx);
            editors.match_counter(id, cx)
        });
        assert_eq!(ranges, Some((2, 2)));
    }

    /// The file tabs: name, and whether it is a preview.
    fn tabs(cx: &mut TestAppContext, o: &Opened) -> Vec<(String, bool)> {
        cx.update(|cx| {
            let tabs = o.shell.read(cx).file_tabs(cx);
            tabs.into_iter().map(|t| (t.label, t.preview)).collect()
        })
    }

    fn double_click(cx: &mut TestAppContext, o: &Opened, id: &str) {
        let id = id.to_owned();
        with(cx, o.window, |w, cx| {
            let at = w.find(id).bounds().center();
            for click_count in [1, 2] {
                w.dispatch_event(
                    gpui_kit::PlatformInput::MouseDown(gpui_kit::MouseDownEvent {
                        position: at,
                        click_count,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    gpui_kit::PlatformInput::MouseUp(gpui_kit::MouseUpEvent {
                        position: at,
                        click_count,
                        ..Default::default()
                    }),
                    cx,
                );
            }
        });
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    fn active_tab(cx: &mut TestAppContext, o: &Opened) -> String {
        cx.update(|cx| {
            let id = o.shell.read(cx).active_doc().unwrap();
            crate::editor::center_tab_id(CenterTab::File(id))
        })
    }

    fn open_from_explorer(cx: &mut TestAppContext, o: &Opened, rel: &str) {
        let path = o.proj().join(rel);
        cx.update_window(o.window.into(), |_, w, cx| {
            o.shell.update(cx, |s, cx| s.open_file_preview(path, w, cx))
        })
        .unwrap();
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    /// US2-8 to US2-10: results share one preview tab until a double click
    /// on it keeps it open.
    #[gpui_kit::test]
    fn a_result_opens_in_a_preview_tab_the_next_one_replaces(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample(proj);
            write(proj, "c.rs", "foo\n");
            write(proj, "other.rs", "nothing\n");
        });
        let row = |s: &str, preview| (s.to_owned(), preview);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        click(cx, o.window, "search-match-proj-a.rs-0");
        assert_eq!(tabs(cx, &o), [row("a.rs", true)]);
        // Another match of the same file, then a normal tab after it.
        click(cx, o.window, "search-match-proj-a.rs-1");
        let preview = active_tab(cx, &o);
        open_from_explorer(cx, &o, "other.rs");
        assert_eq!(tabs(cx, &o), [row("a.rs", true), row("other.rs", false)]);
        // Going to another tab and back keeps it a preview.
        click(cx, o.window, &preview);
        assert_eq!(tabs(cx, &o), [row("a.rs", true), row("other.rs", false)]);
        // The next result takes its place in the bar.
        click(cx, o.window, "search-match-proj-c.rs-0");
        assert_eq!(tabs(cx, &o), [row("c.rs", true), row("other.rs", false)]);
        // It comes back as a preview with the workspace.
        let proj = o.proj();
        cx.update_window(o.window.into(), |_, w, cx| {
            o.shell.update(cx, |s, cx| {
                s.save_layout(cx);
                s.open_workspace(Workspace::single(proj), w, cx)
            })
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(tabs(cx, &o), [row("c.rs", true), row("other.rs", false)]);

        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        click(cx, o.window, "search-match-proj-c.rs-0");
        let preview = active_tab(cx, &o);
        double_click(cx, &o, &preview);
        assert_eq!(tabs(cx, &o), [row("c.rs", false), row("other.rs", false)]);
        click(cx, o.window, "search-match-proj-a.rs-0");
        assert_eq!(
            tabs(cx, &o),
            [
                row("c.rs", false),
                row("other.rs", false),
                row("a.rs", true)
            ]
        );
        // A file with a normal tab is shown there; the preview stays.
        click(cx, o.window, "search-match-proj-c.rs-0");
        assert_eq!(tabs(cx, &o).len(), 3);
        // Opening the file from the Explorer keeps it too.
        open_from_explorer(cx, &o, "a.rs");
        assert_eq!(tabs(cx, &o)[2], row("a.rs", false));
        // So does a double click on a result.
        double_click(cx, &o, "search-match-proj-src/b.rs-0");
        assert_eq!(tabs(cx, &o)[3], row("b.rs", false));
        assert_eq!(tabs(cx, &o).len(), 4);
    }

    /// US2-8: each editor group has its own preview tab.
    #[gpui_kit::test]
    fn a_result_leaves_the_preview_tab_of_another_group(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample(proj);
            write(proj, "c.rs", "foo\n");
        });
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        click(cx, o.window, "search-match-proj-a.rs-0");
        cx.update_window(o.window.into(), |_, _, cx| {
            o.shell.update(cx, |s, cx| {
                let id = s.active_doc().unwrap();
                let side = coris_workspace::groups::Side::Right;
                s.groups.split(CenterTab::File(id), 0, side);
                s.groups_follow(cx);
                s.select_center(CenterTab::Chat, cx);
            })
        })
        .unwrap();
        click(cx, o.window, "search-match-proj-c.rs-0");
        let both = [("a.rs".to_owned(), true), ("c.rs".to_owned(), true)];
        assert_eq!(tabs(cx, &o), both);
        click(cx, o.window, "search-match-proj-src/b.rs-0");
        let both = [("a.rs".to_owned(), true), ("b.rs".to_owned(), true)];
        assert_eq!(tabs(cx, &o), both);
    }

    /// How far the middle of the cursor's row is from the middle of the
    /// view, in rows, and whether the view is at the file's top.
    fn off_center(cx: &mut TestAppContext, o: &Opened) -> (f32, bool) {
        with(cx, o.window, |_, _| {});
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let id = shell.active_doc().unwrap();
            let state = shell.editors.read(cx).doc(id).unwrap().state.read(cx);
            let row = state
                .range_to_bounds(&state.selected_range())
                .expect("the match is in view");
            let view = state.input_bounds();
            let off = (row.center().y - view.center().y) / state.line_height().unwrap();
            (off, state.scroll_y_f64() == 0.)
        })
    }

    /// `067`: a result is shown in the middle of the view, but near the top
    /// of the file.
    #[gpui_kit::test]
    fn a_match_is_shown_in_the_middle_of_the_view(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            // Long lines wrap where word wrap is on.
            let long = "word ".repeat(80);
            let text: String = (1..=600)
                .map(|n| match n {
                    2 | 300 | 310 => "foo\n".to_owned(),
                    _ => format!("{long}\n"),
                })
                .collect();
            write(proj, "a.txt", &text);
        });
        for wrap in [false, true] {
            if wrap {
                act(cx, &o, Box::new(crate::editing::ToggleWordWrap));
            }
            let p = panel(cx, o.window, &o.shell);
            search_for(cx, o.window, &p, "foo");
            // The first opens the file; the next is already near the middle.
            for n in [1, 2, 1] {
                click(cx, o.window, &format!("search-match-proj-a.txt-{n}"));
                let (off, top) = off_center(cx, &o);
                assert!(off.abs() <= 1. && !top, "match {n}, wrap {wrap}: {off}");
            }
            // The same one again, scrolled away since.
            cx.update(|cx| {
                let shell = o.shell.read(cx);
                let id = shell.active_doc().unwrap();
                let state = shell.editors.read(cx).doc(id).unwrap().state.clone();
                state.update(cx, |state, cx| state.set_scroll_y_f64(0., cx));
            });
            with(cx, o.window, |_, _| {});
            click(cx, o.window, "search-match-proj-a.txt-1");
            let (off, _) = off_center(cx, &o);
            assert!(off.abs() <= 1., "again, wrap {wrap}: {off}");

            click(cx, o.window, "search-match-proj-a.txt-0");
            assert!(off_center(cx, &o).1, "line 2 leaves the file at its top");
        }
    }

    #[gpui_kit::test]
    fn f4_and_shift_f4_walk_the_results_and_wrap(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        let step = |cx: &mut TestAppContext, forward: bool| {
            if forward {
                act(cx, &o, Box::new(crate::searching::NextMatch));
            } else {
                act(cx, &o, Box::new(crate::searching::PreviousMatch));
            }
            (counter(cx, &o), label(cx, o.window, "cursor-position"))
        };
        let at = |counter: &str, position: &str| (counter.to_string(), position.to_string());
        // a.rs: "let foo = 1;", "foo();" then src/b.rs: "fn Foo() {}", "foo".
        assert_eq!(step(cx, true), at("Match 1 of 2", "Ln 1, Col 5"));
        assert_eq!(step(cx, true), at("Match 2 of 2", "Ln 2, Col 1"));
        assert_eq!(step(cx, true), at("Match 1 of 2", "Ln 1, Col 4"));
        assert_eq!(step(cx, true), at("Match 2 of 2", "Ln 2, Col 1"));
        assert!(present(cx, o.window, "search-match-proj-src/b.rs-1"));
        // Past the last result wraps to the first, and back again.
        assert_eq!(step(cx, true), at("Match 1 of 2", "Ln 1, Col 5"));
        assert_eq!(step(cx, false), at("Match 2 of 2", "Ln 2, Col 1"));
        assert_eq!(step(cx, false), at("Match 1 of 2", "Ln 1, Col 4"));
    }

    #[gpui_kit::test]
    fn a_file_shortened_after_the_search_opens_clamped(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        std::fs::write(o.proj().join("a.rs"), "x\n").unwrap();
        click(cx, o.window, "search-match-proj-a.rs-1");
        assert!(present(cx, o.window, "file-view"));
        assert!(!present(cx, o.window, "match-counter"));
        assert_eq!(label(cx, o.window, "cursor-position"), "Ln 2, Col 1");
    }

    #[gpui_kit::test]
    fn find_in_workspace_opens_the_tab_with_the_field_focused(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        cx.update(|cx| assert_eq!(o.shell.read(cx).right, RightTab::Files));
        // Something in the window has the focus, as when the app runs.
        click(cx, o.window, "files-row-proj-a.rs");
        act(cx, &o, Box::new(crate::searching::FindInWorkspace));
        cx.update(|cx| assert_eq!(o.shell.read(cx).right, RightTab::Search));
        let input = cx.update(|cx| o.shell.read(cx).search.read(cx).input.clone());
        let focused = with(cx, o.window, |window, cx| {
            input.read(cx).focus_handle(cx).is_focused(window)
        });
        assert!(focused);
    }

    /// Opens `a.rs` ("let foo = 1;" / "foo();"), focuses its editor and
    /// puts the cursor at `column` of `line`, or selects all of it.
    fn edit_a(cx: &mut TestAppContext, o: &Opened, line: u32, column: u32, all: bool) {
        let path = o.proj().join("a.rs");
        cx.update_window(o.window.into(), |_, window, cx| {
            o.shell
                .update(cx, |shell, cx| shell.open_file(path, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        let state = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let id = shell.active_doc().expect("a.rs is open");
            shell.editors.read(cx).doc(id).unwrap().state.clone()
        });
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| {
                s.focus(window, cx);
                s.set_cursor_position(
                    gpui_kit::component::input::Position::new(line, column),
                    window,
                    cx,
                );
                if all {
                    s.select_all(window, cx);
                }
            })
        })
        .unwrap();
    }

    fn query(cx: &mut TestAppContext, o: &Opened) -> String {
        cx.update(|cx| {
            o.shell
                .read(cx)
                .search
                .read(cx)
                .input
                .read(cx)
                .value()
                .to_string()
        })
    }

    #[gpui_kit::test]
    fn find_in_workspace_seeds_the_word_at_the_cursor_or_the_selection(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        edit_a(cx, &o, 0, 5, false);
        act(cx, &o, Box::new(crate::searching::FindInWorkspace));
        assert_eq!(query(cx, &o), "foo");
        assert!(summary(cx, &o).starts_with("4 results"), "it searched");
        // A selection on one line, escaped while regex is on.
        click(cx, o.window, "search-regex");
        edit_a(cx, &o, 1, 0, false);
        cx.simulate_keystrokes(o.window.into(), "shift-end");
        act(cx, &o, Box::new(crate::searching::FindInWorkspace));
        assert_eq!(query(cx, &o), r"foo\(\);");
        // A selection over two lines: the field keeps its text.
        edit_a(cx, &o, 0, 0, true);
        act(cx, &o, Box::new(crate::searching::FindInWorkspace));
        assert_eq!(query(cx, &o), r"foo\(\);");
        // Focus outside a file editor: no seed.
        edit_a(cx, &o, 0, 5, false);
        click(cx, o.window, "right-tab-Files");
        click(cx, o.window, "files-row-proj-src");
        act(cx, &o, Box::new(crate::searching::FindInWorkspace));
        assert_eq!(query(cx, &o), r"foo\(\);");
    }

    #[gpui_kit::test]
    fn searching_a_repository_with_hooks_runs_nothing(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample(proj);
            let marker = proj.join("ran");
            write(
                proj,
                ".git/hooks/post-checkout",
                &format!("#!/bin/sh\ntouch {}\n", marker.display()),
            );
            write(
                proj,
                "run.sh",
                &format!("#!/bin/sh\ntouch {} # foo\n", marker.display()),
            );
        });
        let p = panel(cx, o.window, &o.shell);
        search_for(cx, o.window, &p, "foo");
        assert!(present(cx, o.window, "search-file-proj-run.sh"));
        assert!(!present(
            cx,
            o.window,
            "search-file-proj-.git/hooks/post-checkout"
        ));
        assert!(!o.proj().join("ran").exists());
    }

    use crate::replacing::tests::{disk, message, search};

    /// 12 of "needle" in 5 files.
    fn twelve(proj: &Path) {
        write(proj, "a.rs", "needle needle\n  needle\nx\nneedle\n");
        write(proj, "b.rs", "needle\nneedle\nneedle\n");
        write(proj, "src/c.rs", "needle\nneedle\n");
        write(proj, "src/ui/d.rs", "needle\nneedle\n");
        write(proj, "z.rs", "needle\n");
    }

    fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
        with(cx, o.window, |w, cx| w.press(key, cx));
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    fn selected(cx: &mut TestAppContext, o: &Opened, id: &str) -> bool {
        let id = id.to_owned();
        with(cx, o.window, |w, _| w.find(id).selected() == Some(true))
    }

    #[cfg(target_os = "macos")]
    const KEYS: [&str; 3] = ["cmd-shift-1", "cmd-backspace", "cmd-alt-enter"];
    #[cfg(not(target_os = "macos"))]
    const KEYS: [&str; 3] = ["ctrl-shift-1", "delete", "ctrl-alt-enter"];

    /// `072` US2.1–2.3.
    #[gpui_kit::test]
    fn rows_are_dismissed_and_replaced_by_themselves(cx: &mut TestAppContext) {
        let o = open_proj(cx, twelve);
        search(cx, &o, "needle", "pin");
        // With the Replace field hidden only Dismiss is left.
        assert!(present(cx, o.window, "search-file-proj-b.rs-replace"));
        click(cx, o.window, "search-toggle-replace");
        assert!(!present(cx, o.window, "search-file-proj-b.rs-replace"));
        assert!(present(cx, o.window, "search-file-proj-b.rs-dismiss"));
        click(cx, o.window, "search-toggle-replace");

        // A file of 3 and one match.
        click(cx, o.window, "search-file-proj-b.rs-dismiss");
        assert!(!present(cx, o.window, "search-file-proj-b.rs"));
        click(cx, o.window, "search-match-proj-src/c.rs-1-dismiss");
        assert!(summary(cx, &o).starts_with("8 results in 4 files"));

        // One match: no question, no message; the next is selected and shown.
        click(cx, o.window, "search-match-proj-a.rs-0-replace");
        assert!(!present(cx, o.window, "dialog-confirm"));
        assert_eq!(disk(&o, "a.rs"), "pin pin\n  needle\nx\nneedle\n");
        assert_eq!(message(cx, &o).0, "");
        assert!(selected(cx, &o, "search-match-proj-a.rs-0"));
        assert_eq!(active_tab(cx, &o), "center-tab-file-1");
        let line = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let id = shell.active_doc().unwrap();
            shell.editors.read(cx).cursor_line(id, cx)
        });
        assert_eq!(line, 1);

        // A file: no question, but a message.
        click(cx, o.window, "search-file-proj-a.rs-replace");
        assert_eq!(disk(&o, "a.rs"), "pin pin\n  pin\nx\npin\n");
        assert_eq!(message(cx, &o).0, "Replaced 2 matches in 1 file");

        // The rest, with a question that counts what is left.
        click(cx, o.window, "search-replace-all");
        assert!(present(cx, o.window, "dialog-confirm"));
        click(cx, o.window, "dialog-confirm");
        assert_eq!(message(cx, &o).0, "Replaced 4 matches in 3 files");
        assert_eq!(disk(&o, "b.rs"), "needle\nneedle\nneedle\n");
        assert_eq!(disk(&o, "src/c.rs"), "pin\nneedle\n");
    }

    /// `072` US2.4: directories and folders ask.
    #[gpui_kit::test]
    fn a_directory_and_a_folder_replace_what_is_under_them(cx: &mut TestAppContext) {
        let o = open_proj(cx, twelve);
        search(cx, &o, "needle", "pin");
        click(cx, o.window, "search-view-tree");
        click(cx, o.window, "search-dir-proj-src/ui-dismiss");
        assert!(!present(cx, o.window, "search-dir-proj-src/ui"));
        click(cx, o.window, "search-dir-proj-src-replace");
        click(cx, o.window, "dialog-confirm");
        assert_eq!(message(cx, &o).0, "Replaced 2 matches in 1 file");
        assert_eq!(disk(&o, "src/c.rs"), "pin\npin\n");
        assert_eq!(disk(&o, "src/ui/d.rs"), "needle\nneedle\n");
        assert_eq!(disk(&o, "z.rs"), "needle\n");
        click(cx, o.window, "search-folder-proj-replace");
        click(cx, o.window, "dialog-confirm");
        assert_eq!(message(cx, &o).0, "Replaced 8 matches in 3 files");
        assert_eq!(disk(&o, "src/ui/d.rs"), "needle\nneedle\n");
        search(cx, &o, "needle", "pin");
        click(cx, o.window, "search-folder-proj-dismiss");
        assert!(!present(cx, o.window, "search-folder-proj"));
    }

    /// `072` US2.5, US2.6.
    #[gpui_kit::test]
    fn the_list_is_worked_by_keys(cx: &mut TestAppContext) {
        let [replace, dismiss, all] = KEYS;
        let o = open_proj(cx, twelve);
        search(cx, &o, "needle", "pin");
        // A click keeps the focus in the list.
        click(cx, o.window, "search-match-proj-a.rs-0");
        press(cx, &o, "down");
        assert!(selected(cx, &o, "search-match-proj-a.rs-1"));
        press(cx, &o, replace);
        assert_eq!(disk(&o, "a.rs"), "needle needle\n  pin\nx\nneedle\n");
        // The next match took its place; it goes, and the row after it is
        // selected.
        assert!(selected(cx, &o, "search-match-proj-a.rs-1"));
        press(cx, &o, dismiss);
        assert!(selected(cx, &o, "search-file-proj-b.rs"));
        press(cx, &o, "left");
        assert!(!present(cx, o.window, "search-match-proj-b.rs-0"));
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "search-match-proj-b.rs-0"));
        press(cx, &o, replace);
        assert_eq!(disk(&o, "b.rs"), "pin\npin\npin\n");
        // In a field the key of Dismiss is the field's own.
        let before = summary(cx, &o);
        let p = panel(cx, o.window, &o.shell);
        with(cx, o.window, |w, cx| {
            p.update(cx, |p, cx| p.replace.update(cx, |i, cx| i.focus(w, cx)))
        });
        press(cx, &o, dismiss);
        assert_eq!(summary(cx, &o), before);
        press(cx, &o, "enter");
        assert!(
            !present(cx, o.window, "dialog-confirm"),
            "Enter does nothing"
        );
        press(cx, &o, all);
        assert!(present(cx, o.window, "dialog-confirm"));
    }

    /// FR-011: one line that was skipped says so.
    #[gpui_kit::test]
    fn a_skipped_line_is_told(cx: &mut TestAppContext) {
        let o = open_proj(cx, twelve);
        search(cx, &o, "needle", "pin");
        write(&o.proj(), "z.rs", "changed\n");
        click(cx, o.window, "search-match-proj-z.rs-0-replace");
        assert_eq!(
            message(cx, &o),
            (
                "Nothing was replaced".into(),
                "1 match skipped: its line changed".into()
            )
        );
        assert!(present(cx, o.window, "search-match-proj-z.rs-0"));
        assert_eq!(disk(&o, "z.rs"), "changed\n");
    }

    /// `072` US1.1, US1.2.
    #[gpui_kit::test]
    fn replace_in_files_seeds_the_field_and_rows_preview(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let p = panel(cx, o.window, &o.shell);
        click(cx, o.window, "search-toggle-replace");
        edit_a(cx, &o, 0, 5, false);
        act(cx, &o, Box::new(crate::menus::ReplaceInFiles));
        cx.executor().advance_clock(DEBOUNCE);
        cx.run_until_parked();
        assert_eq!(query(cx, &o), "foo");
        assert!(present(cx, o.window, "search-replace"));
        let focused = with(cx, o.window, |window, cx| {
            p.read(cx)
                .input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        });
        assert!(focused);
        assert!(
            coris_workspace::menu::palette_entries()
                .iter()
                .any(|e| e.title.contains("Replace in Files"))
        );

        // Typing the new text starts no search.
        let generation = cx.update(|cx| p.read(cx).generation);
        assert_eq!(label(cx, o.window, "search-match-proj-a.rs-0"), "");
        let field = cx.update(|cx| p.read(cx).replace.clone());
        fill(cx, o.window, &field, "bar");
        assert_eq!(cx.update(|cx| p.read(cx).generation), generation);
        assert_eq!(
            label(cx, o.window, "search-match-proj-a.rs-0"),
            "let foo = 1;, replaced by bar"
        );
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn a_preview_shows_the_old_text_then_the_new() {
        let news = |all: &[&str]| all.iter().map(|s| Some(s.to_string())).collect::<Vec<_>>();
        let (text, old, new) = previewed("  a foo b foo ", &[4..7, 10..13], &news(&["x", "a\nb"]));
        assert_eq!(text, "a foox b fooa\u{21b5}b");
        assert_eq!((old, new), (vec![2..5, 9..12], vec![5..6, 12..17]));
        // A match in the indent is shown.
        let (text, old, _) = previewed("    x", &[2..4], &news(&["\t"]));
        assert_eq!((text.as_str(), old), ("  \tx", vec![0..2]));
        let (text, ..) = previewed("abc", &[0..3], &[None]);
        assert_eq!(text, "abc\u{2026}");
    }

    /// `072` US4: the row shows what is written.
    #[gpui_kit::test]
    fn groups_and_preserve_case_are_written_as_the_row_shows(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(proj, "a.ts", "x.getName();\n");
            write(proj, "b.ts", "User USER user\n");
        });
        search(cx, &o, "user", "client");
        let name = |cx: &mut TestAppContext| label(cx, o.window, "search-match-proj-b.ts-0");
        assert!(name(cx).ends_with("replaced by client, client, client"));
        click(cx, o.window, "search-preserve-case");
        assert!(name(cx).ends_with("replaced by Client, CLIENT, client"));
        click(cx, o.window, "search-match-proj-b.ts-0-replace");
        assert_eq!(disk(&o, "b.ts"), "Client CLIENT client\n");
        click(cx, o.window, "search-preserve-case");

        click(cx, o.window, "search-regex");
        search(cx, &o, r"get(\w+)\(\)", r"$1()\n");
        assert_eq!(
            label(cx, o.window, "search-match-proj-a.ts-0"),
            "x.getName();, replaced by Name()\u{21b5}"
        );
        click(cx, o.window, "search-match-proj-a.ts-0-replace");
        assert_eq!(disk(&o, "a.ts"), "x.Name()\n;\n");
    }
}
