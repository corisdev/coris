//! The Search tab (`specs/010-search`): a field, options, a folder scope and
//! the results of `coris_project::search`, grouped by folder and file.
//!
//! The search runs on the background executor 200 ms after the last key and
//! streams one file at a time into the list. Each run has a generation;
//! results of an older run are dropped, and its walk is told to stop.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use coris_project::search::{
    FileResult, LIMIT, LineMatch, Matcher, Query, SearchOptions, search_folder,
};
use coris_workspace::ProjectId;
use futures::FutureExt as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Div, ElementId, Entity, EventEmitter,
    Focusable as _, HighlightStyle, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Role, Stateful, StatefulInteractiveElement as _, Styled as _, StyledText, Subscription,
    Task, TestSupportExt as _, Window, div, uniform_list,
};

use crate::icons::{self, Codicon, codicon};
use crate::theme::{self, color, size};
use crate::{sidebar, workspace_menu};

/// How long typing must pause before the search runs.
pub const DEBOUNCE: Duration = Duration::from_millis(200);

/// How often found files are taken into the list while the search runs.
const FLUSH: Duration = Duration::from_millis(50);

/// A folder the search can cover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchFolder {
    pub id: ProjectId,
    pub name: String,
    pub root: PathBuf,
    pub hide_ignored: bool,
}

/// A match to show in the editor.
#[derive(Clone, Debug)]
pub struct OpenMatch {
    pub path: PathBuf,
    pub line: u32,
    pub column: u32,
    pub matcher: Matcher,
}

pub enum SearchEvent {
    Open(OpenMatch),
    /// A new search started: the highlights of the last one go.
    Cleared,
}

struct FileRow {
    rel: PathBuf,
    matches: Vec<LineMatch>,
    collapsed: bool,
}

struct FolderRows {
    name: String,
    root: PathBuf,
    files: Vec<FileRow>,
    collapsed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Folder(usize),
    File(usize, usize),
    Match(usize, usize, usize),
}

/// Where a match sits in the results: folder, file, match.
type At = (usize, usize, usize);

pub struct SearchPanel {
    pub(crate) input: Entity<InputState>,
    match_case: bool,
    whole_word: bool,
    regex: bool,
    scope: Option<ProjectId>,
    menu_open: bool,
    replace_open: bool,
    details_open: bool,
    folders: Vec<SearchFolder>,
    results: Vec<FolderRows>,
    rows: Vec<Row>,
    total: usize,
    truncated: bool,
    skipped_ignored: bool,
    searched: bool,
    error: Option<String>,
    /// "References to <name>" while the list is a language server's
    /// answer rather than a search (`019` US5).
    title: Option<String>,
    matcher: Option<Matcher>,
    generation: u64,
    cancel: Arc<AtomicBool>,
    running: Option<Task<()>>,
    debounce: Option<Task<()>>,
    selected: Option<At>,
    _subscription: Subscription,
}

impl EventEmitter<SearchEvent> for SearchPanel {}

impl Drop for SearchPanel {
    /// A closed window stops its search.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl SearchPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => this.schedule(cx),
                    InputEvent::PressEnter { .. } => this.run(cx),
                    _ => {}
                },
            );
        Self {
            input,
            match_case: false,
            whole_word: false,
            regex: false,
            scope: None,
            menu_open: false,
            replace_open: true,
            details_open: true,
            folders: Vec::new(),
            results: Vec::new(),
            rows: Vec::new(),
            total: 0,
            truncated: false,
            skipped_ignored: false,
            title: None,
            searched: false,
            error: None,
            matcher: None,
            generation: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            running: None,
            debounce: None,
            selected: None,
            _subscription: subscription,
        }
    }

    /// The folders of the workspace that can be searched. A scope on a
    /// folder that left falls back to all folders; a change re-runs.
    pub fn set_folders(&mut self, folders: Vec<SearchFolder>, cx: &mut Context<Self>) {
        if folders == self.folders {
            return;
        }
        self.folders = folders;
        if self
            .scope
            .is_some_and(|id| !self.folders.iter().any(|f| f.id == id))
        {
            self.scope = None;
        }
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

    fn query(&self, cx: &Context<Self>) -> Query {
        Query {
            text: self.input.read(cx).value().to_string(),
            match_case: self.match_case,
            whole_word: self.whole_word,
            regex: self.regex,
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
        self.results.clear();
        self.rows.clear();
        self.total = 0;
        self.truncated = false;
        self.selected = None;
        self.error = None;
        self.title = None;
        self.matcher = None;
        self.searched = false;
        cx.emit(SearchEvent::Cleared);
        let query = self.query(cx);
        if query.text.is_empty() {
            cx.notify();
            return;
        }
        let matcher = match query.matcher() {
            Ok(m) => m,
            Err(e) => {
                self.error = Some(e);
                cx.notify();
                return;
            }
        };
        let folders: Vec<SearchFolder> = self
            .folders
            .iter()
            .filter(|f| self.scope.is_none_or(|id| id == f.id))
            .cloned()
            .collect();
        self.skipped_ignored = folders.iter().any(|f| f.hide_ignored);
        self.results = folders
            .iter()
            .map(|f| FolderRows {
                name: f.name.clone(),
                root: f.root.clone(),
                files: Vec::new(),
                collapsed: false,
            })
            .collect();
        self.matcher = Some(matcher.clone());
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        let generation = self.generation;
        // The walk's threads put what they find here; the interface takes it
        // in batches, so ten thousand matches do not mean ten thousand
        // renders, and no foreign thread wakes the interface.
        let found: Arc<Mutex<Vec<(usize, FileResult)>>> = Arc::default();
        let sink = found.clone();
        let walk = cx.background_spawn(async move {
            let count = AtomicUsize::new(0);
            let mut truncated = false;
            for (ix, folder) in folders.iter().enumerate() {
                let options = SearchOptions {
                    hide_ignored: folder.hide_ignored,
                    limit: LIMIT,
                };
                let push = |result: FileResult| {
                    if let Ok(mut found) = sink.lock() {
                        found.push((ix, result));
                    }
                };
                let outcome =
                    search_folder(&folder.root, &matcher, &options, &cancel, &count, &push);
                truncated |= outcome.truncated;
                if outcome.cancelled || outcome.truncated {
                    break;
                }
            }
            truncated
        });
        self.running = Some(cx.spawn(async move |this, cx| {
            let take = || std::mem::take(&mut *found.lock().unwrap_or_else(|e| e.into_inner()));
            let mut walk = walk.fuse();
            loop {
                let mut tick = cx.background_executor().timer(FLUSH).fuse();
                let done = futures::select_biased! {
                    truncated = walk => Some(truncated),
                    _ = tick => None,
                };
                let batch = take();
                let alive = this.update(cx, |this, cx| {
                    this.add(generation, batch, cx);
                    if let Some(truncated) = done
                        && this.generation == generation
                    {
                        this.truncated = truncated;
                        this.searched = true;
                        cx.notify();
                    }
                });
                if alive.is_err() || done.is_some() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    /// Takes in a batch of found files, each in path order in its folder.
    fn add(&mut self, generation: u64, batch: Vec<(usize, FileResult)>, cx: &mut Context<Self>) {
        if generation != self.generation || batch.is_empty() {
            return;
        }
        for (ix, result) in batch {
            let Some(folder) = self.results.get_mut(ix) else {
                continue;
            };
            self.total += result.matches.iter().map(|m| m.ranges.len()).sum::<usize>();
            let at = folder
                .files
                .binary_search_by(|f| f.rel.cmp(&result.path))
                .unwrap_or_else(|at| at);
            folder.files.insert(
                at,
                FileRow {
                    rel: result.path,
                    matches: result.matches,
                    collapsed: false,
                },
            );
            // A selection after the insertion point moves down with it.
            if let Some((f, file, m)) = self.selected
                && f == ix
                && file >= at
            {
                self.selected = Some((f, file + 1, m));
            }
        }
        self.rebuild();
        cx.notify();
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        for (fi, folder) in self.results.iter().enumerate() {
            if folder.files.is_empty() {
                continue;
            }
            self.rows.push(Row::Folder(fi));
            if folder.collapsed {
                continue;
            }
            for (i, file) in folder.files.iter().enumerate() {
                self.rows.push(Row::File(fi, i));
                if !file.collapsed {
                    for m in 0..file.matches.len() {
                        self.rows.push(Row::Match(fi, i, m));
                    }
                }
            }
        }
    }

    fn file_count(&self) -> usize {
        self.results.iter().map(|f| f.files.len()).sum()
    }

    fn toggle_option(&mut self, which: u8, cx: &mut Context<Self>) {
        match which {
            0 => self.match_case = !self.match_case,
            1 => self.whole_word = !self.whole_word,
            _ => self.regex = !self.regex,
        }
        self.run(cx);
    }

    pub(crate) fn set_scope(&mut self, scope: Option<ProjectId>, cx: &mut Context<Self>) {
        self.menu_open = false;
        self.scope = scope;
        self.run(cx);
    }

    fn toggle_folder(&mut self, fi: usize, cx: &mut Context<Self>) {
        if let Some(folder) = self.results.get_mut(fi) {
            folder.collapsed = !folder.collapsed;
            self.rebuild();
            cx.notify();
        }
    }

    /// Folds every file to its row.
    fn collapse_all(&mut self, cx: &mut Context<Self>) {
        for file in self.results.iter_mut().flat_map(|f| f.files.iter_mut()) {
            file.collapsed = true;
        }
        self.rebuild();
        cx.notify();
    }

    /// Puts `query` in the field and searches for it.
    pub fn set_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let query = query.to_string();
        self.input
            .update(cx, |input, cx| input.set_value(query, window, cx));
        self.run(cx);
    }

    /// A language server's list (`019` US5): `title` over the places,
    /// grouped by folder and file, `matcher` highlighting the name in each
    /// line. `places` are (folder name, folder root, file under it, line).
    pub fn show_references(
        &mut self,
        title: String,
        matcher: Matcher,
        places: Vec<(String, PathBuf, PathBuf, LineMatch)>,
        cx: &mut Context<Self>,
    ) {
        self.stop();
        self.debounce = None;
        self.generation += 1;
        self.results.clear();
        self.selected = None;
        self.error = None;
        self.truncated = false;
        self.skipped_ignored = false;
        self.total = places.len();
        for (name, root, rel, line) in places {
            let fi = match self.results.iter().position(|f| f.root == root) {
                Some(fi) => fi,
                None => {
                    self.results.push(FolderRows {
                        name,
                        root,
                        files: Vec::new(),
                        collapsed: false,
                    });
                    self.results.len() - 1
                }
            };
            let files = &mut self.results[fi].files;
            match files.iter_mut().find(|f| f.rel == rel) {
                Some(file) => file.matches.push(line),
                None => files.push(FileRow {
                    rel,
                    matches: vec![line],
                    collapsed: false,
                }),
            }
        }
        self.title = Some(title);
        self.matcher = Some(matcher);
        self.searched = true;
        cx.emit(SearchEvent::Cleared);
        self.rebuild();
        cx.notify();
    }

    /// Empties the field, which clears the results.
    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.run(cx);
    }

    fn toggle_file(&mut self, fi: usize, i: usize, cx: &mut Context<Self>) {
        if let Some(file) = self.results.get_mut(fi).and_then(|f| f.files.get_mut(i)) {
            file.collapsed = !file.collapsed;
            self.rebuild();
            cx.notify();
        }
    }

    fn open(&mut self, at: At, cx: &mut Context<Self>) {
        let (fi, i, m) = at;
        let Some(matcher) = self.matcher.clone() else {
            return;
        };
        let Some(folder) = self.results.get(fi) else {
            return;
        };
        let Some(file) = folder.files.get(i) else {
            return;
        };
        let Some(line) = file.matches.get(m) else {
            return;
        };
        self.selected = Some(at);
        cx.emit(SearchEvent::Open(OpenMatch {
            path: folder.root.join(&file.rel),
            line: line.line,
            column: line.column,
            matcher,
        }));
        cx.notify();
    }

    /// Every match line in list order.
    fn all_matches(&self) -> Vec<At> {
        let mut out = Vec::new();
        for (fi, folder) in self.results.iter().enumerate() {
            for (i, file) in folder.files.iter().enumerate() {
                for m in 0..file.matches.len() {
                    out.push((fi, i, m));
                }
            }
        }
        out
    }

    /// Opens the next (or previous) result, wrapping at the ends.
    pub fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let all = self.all_matches();
        if all.is_empty() {
            return;
        }
        let next = match self.selected.and_then(|s| all.iter().position(|a| *a == s)) {
            None if forward => 0,
            None => all.len() - 1,
            Some(at) if forward => (at + 1) % all.len(),
            Some(at) => (at + all.len() - 1) % all.len(),
        };
        let at = all[next];
        // Show it: a collapsed file opens.
        if let Some(folder) = self.results.get_mut(at.0)
            && let Some(file) = folder.files.get_mut(at.1)
            && (folder.collapsed || file.collapsed)
        {
            folder.collapsed = false;
            file.collapsed = false;
            self.rebuild();
        }
        self.open(at, cx);
    }

    /// The summary line, or the error of the expression.
    fn summary(&self) -> Option<(String, bool)> {
        if let Some(error) = &self.error {
            return Some((error.clone(), true));
        }
        self.matcher.as_ref()?;
        let files = self.file_count();
        if self.total == 0 {
            return self.searched.then(|| ("No results".to_string(), false));
        }
        let count = if self.truncated {
            format!("{}+", group(LIMIT))
        } else {
            group(self.total)
        };
        let results = if self.total == 1 && !self.truncated {
            "result"
        } else {
            "results"
        };
        let in_files = if files == 1 { "file" } else { "files" };
        let mut text = format!("{count} {results} in {files} {in_files}");
        if let Some(title) = &self.title {
            text = format!("{title} \u{b7} {text}");
        }
        if self.skipped_ignored {
            text.push_str(" \u{b7} ignored files skipped");
        }
        Some((text, false))
    }
}

/// 10000 → "10,000".
fn group(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn id(text: String) -> ElementId {
    ElementId::Name(text.into())
}

fn key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A toggle inside a field (`.sb`): 20 px, filled when on.
fn toggle(name: &'static str, label: &'static str, icon: Codicon, on: bool) -> Stateful<Div> {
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

/// A toggle that does nothing yet: faded, the reason in its tooltip.
fn inert_toggle(name: &'static str, label: &'static str, icon: Codicon, on: bool) -> Stateful<Div> {
    toggle_box(name, label, icon, on)
        .opacity(theme::DISABLED_OPACITY)
        .aria_description(NOT_YET)
        .tooltip(move |window, cx| Tooltip::new(format!("{label} ({NOT_YET})")).build(window, cx))
}

/// Why a drawn control does nothing (`specs/010-search`, Deviations).
const NOT_YET: &str = "not available yet";

/// A field's box (`.si`).
fn field(height: f32) -> Div {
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
        .text_size(size(theme::TEXT_BASE))
}

/// A field that takes no text yet: its placeholder, faded.
fn inert_field(name: &'static str, height: f32, placeholder: &'static str) -> Stateful<Div> {
    field(height)
        .id(name)
        .aria_label(placeholder)
        .aria_description(NOT_YET)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .opacity(theme::DISABLED_OPACITY)
                .text_color(color(theme::SUBTLE))
                .child(placeholder),
        )
}

/// A link in the summary line that does nothing yet.
fn inert_link(name: &'static str, label: &'static str, token: u32) -> Stateful<Div> {
    div()
        .id(name)
        .text_color(color(token))
        .opacity(theme::DISABLED_OPACITY)
        .role(Role::Button)
        .aria_label(label)
        .aria_description(NOT_YET)
        .child(label)
        .tooltip(move |window, cx| Tooltip::new(format!("{label} ({NOT_YET})")).build(window, cx))
}

fn highlighted(text: &str, ranges: &[Range<usize>]) -> StyledText {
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
fn trimmed(text: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let end = text.trim_end().len();
    let start = text[..end].len() - text[..end].trim_start().len();
    let ranges = ranges
        .iter()
        .filter(|r| r.end > start && r.start < end)
        .map(|r| r.start.max(start) - start..r.end.min(end) - start)
        .collect();
    (text[start..end].to_string(), ranges)
}

fn hits(file: &FileRow) -> usize {
    file.matches.iter().map(|m| m.ranges.len()).sum()
}

impl SearchPanel {
    fn render_row(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        match self.rows[at] {
            Row::Folder(fi) => {
                let folder = &self.results[fi];
                let open = !folder.collapsed;
                let count: usize = folder.files.iter().map(hits).sum();
                sidebar::tree_row(0)
                    .id(id(format!("search-folder-{}", folder.name)))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(theme::ELEVATED)))
                    .aria_expanded(open)
                    .child(sidebar::twisty(Some(open)))
                    .child(icons::material(icons::root_icon(&folder.name, open)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(folder.name.clone()),
                    )
                    .child(sidebar::badge(count.to_string()))
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_folder(fi, cx)),
                    )
                    .test_support()
                    .into_any_element()
            }
            Row::File(fi, i) => {
                let folder = &self.results[fi];
                let file = &folder.files[i];
                let name = file
                    .rel
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let dir = file.rel.parent().map(key).unwrap_or_default();
                sidebar::tree_row(1)
                    .id(id(format!(
                        "search-file-{}-{}",
                        folder.name,
                        key(&file.rel)
                    )))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(theme::ELEVATED)))
                    .aria_expanded(!file.collapsed)
                    .child(sidebar::twisty(Some(!file.collapsed)))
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
                            .text_size(size(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(dir),
                    )
                    .child(sidebar::badge(hits(file).to_string()))
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_file(fi, i, cx)),
                    )
                    .test_support()
                    .into_any_element()
            }
            Row::Match(fi, i, m) => {
                let folder = &self.results[fi];
                let file = &folder.files[i];
                let line = &file.matches[m];
                let selected = self.selected == Some((fi, i, m));
                let (text, ranges) = trimmed(&line.text, &line.ranges);
                sidebar::tree_row(2)
                    .id(id(format!(
                        "search-match-{}-{}-{m}",
                        folder.name,
                        key(&file.rel)
                    )))
                    .pl(size(theme::SEARCH_LINE_INSET))
                    .pr(size(theme::SPACE_4))
                    .cursor_pointer()
                    .text_color(color(theme::FOREGROUND))
                    .map(|this| {
                        if selected {
                            this.bg(color(theme::SELECTED))
                        } else {
                            this.hover(|style| style.bg(color(theme::ELEVATED)))
                        }
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .truncate()
                            .child(highlighted(&text, &ranges)),
                    )
                    .when(selected, |this| {
                        this.child(sidebar::disabled_action(
                            "search-match-replace",
                            "Replace",
                            Codicon::Replace,
                            NOT_YET,
                        ))
                        .child(sidebar::disabled_action(
                            "search-match-dismiss",
                            "Dismiss",
                            Codicon::Close,
                            NOT_YET,
                        ))
                    })
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.open((fi, i, m), cx)),
                    )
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
            sidebar::disabled_action(
                "search-new-editor",
                "Open New Search Editor",
                Codicon::NewFile,
                NOT_YET,
            )
            .into_any_element(),
            sidebar::disabled_action(
                "search-view-list",
                "View as List",
                Codicon::ListFlat,
                NOT_YET,
            )
            .into_any_element(),
            sidebar::action("search-collapse", "Collapse All", Codicon::CollapseAll)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.collapse_all(cx)))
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
                            .text_size(size(theme::TEXT_BASE)),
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
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .child(
                    inert_field("search-replace", theme::SEARCH_INPUT_HEIGHT, "Replace")
                        .flex_1()
                        .min_w_0()
                        .child(inert_toggle(
                            "search-preserve-case",
                            "Preserve Case",
                            Codicon::PreserveCase,
                            false,
                        ))
                        .test_support(),
                )
                .child(inert_toggle(
                    "search-replace-all",
                    "Replace All",
                    Codicon::ReplaceAll,
                    false,
                ))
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

    /// The include and exclude fields, and the folder scope.
    fn render_details(&self, cx: &mut Context<Self>) -> Div {
        let scope_label = self
            .scope
            .and_then(|id| self.folders.iter().find(|f| f.id == id))
            .map_or("All folders".to_string(), |f| f.name.clone());
        let label = |text: &'static str| {
            div()
                .h(size(theme::SEARCH_LABEL_HEIGHT))
                .flex()
                .items_center()
                .child(text)
        };
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(size(3.))
            .pl(size(theme::SEARCH_DETAILS_INSET))
            .pr(size(theme::SPACE_10))
            .text_size(size(theme::TEXT_XS))
            .text_color(color(theme::FOREGROUND))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(label("files to include"))
                    .child(div().flex_1())
                    .when(self.folders.len() > 1, |this| {
                        this.child(
                            div()
                                .id("search-scope")
                                .h(size(theme::SEARCH_LABEL_HEIGHT))
                                .flex()
                                .items_center()
                                .gap(size(theme::SPACE_2))
                                .cursor_pointer()
                                .text_color(color(theme::MUTED))
                                .hover(|style| style.text_color(color(theme::FOREGROUND_BRIGHT)))
                                .role(Role::Button)
                                .aria_label(format!("Search in: {scope_label}"))
                                .aria_expanded(self.menu_open)
                                .child(scope_label)
                                .child(codicon(Codicon::ChevronDown, theme::TEXT_XS, theme::MUTED))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.menu_open = !this.menu_open;
                                    cx.notify();
                                }))
                                .test_support(),
                        )
                    }),
            )
            .child(
                inert_field(
                    "search-include",
                    theme::SEARCH_DETAIL_INPUT_HEIGHT,
                    "e.g. *.rs, src/**",
                )
                .child(inert_toggle(
                    "search-open-editors",
                    "Search only in Open Editors",
                    Codicon::Book,
                    false,
                ))
                .test_support(),
            )
            .child(label("files to exclude").mt(size(3.)))
            .child(
                inert_field(
                    "search-exclude",
                    theme::SEARCH_DETAIL_INPUT_HEIGHT,
                    "e.g. target, *.lock",
                )
                .child(inert_toggle(
                    "search-use-ignore",
                    "Use Exclude Settings and Ignore Files",
                    Codicon::Exclude,
                    true,
                ))
                .test_support(),
            )
    }

    /// Where the scope menu opens: under the "files to include" line.
    fn menu_top(&self) -> f32 {
        theme::SIDEBAR_TITLE_HEIGHT
            + theme::SPACE_2
            + self.fields_height()
            + theme::SEARCH_DETAILS_HEIGHT
            + theme::SEARCH_LABEL_HEIGHT
            + theme::SPACE_2
    }

    fn render_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut menu = div()
            .id("search-scope-menu")
            .absolute()
            .top(size(self.menu_top()))
            .right(size(theme::SPACE_10))
            .w(size(theme::MENU_WIDTH))
            .py(size(theme::MENU_PADDING))
            .flex()
            .flex_col()
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .rounded(size(theme::RADIUS_CARD))
            .shadow_lg()
            .text_size(size(theme::TEXT_BASE))
            .child(workspace_menu::item(
                "search-scope-all",
                "All folders",
                true,
                cx.listener(|this, _: &ClickEvent, _, cx| this.set_scope(None, cx)),
            ));
        for folder in &self.folders {
            let fid = folder.id;
            menu = menu.child(workspace_menu::item(
                &format!("search-scope-{}", folder.name),
                &folder.name,
                true,
                cx.listener(move |this, _: &ClickEvent, _, cx| this.set_scope(Some(fid), cx)),
            ));
        }
        div()
            .id("search-scope-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.menu_open = false;
                cx.notify();
            }))
            .child(menu.test_support())
            .test_support()
            .into_any_element()
    }
}

impl Render for SearchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let summary = self.summary().map(|(text, error)| {
            let links = !error && self.total > 0;
            div()
                .flex()
                .flex_wrap()
                .flex_shrink_0()
                .pt(size(theme::SPACE_8))
                .pr(size(theme::SPACE_10))
                .pb(size(theme::SPACE_4))
                .pl(size(theme::SEARCH_DETAILS_INSET))
                .text_size(size(theme::TEXT_SM))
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
                        .child(inert_link(
                            "search-open-in-editor",
                            "Open in editor",
                            theme::MUTED,
                        ))
                        .child("\u{a0}-\u{a0}")
                        .child(inert_link(
                            "search-send-to-agent",
                            "Send to agent",
                            theme::AGENT,
                        ))
                })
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
                        if !this.details_open {
                            this.menu_open = false;
                        }
                        cx.notify();
                    }))
                    .test_support(),
            );
        let actions = self.title_actions(cx);
        let fields = self.render_fields(window, cx);
        let details = self.details_open.then(|| self.render_details(cx));
        let menu = (self.menu_open && self.details_open).then(|| self.render_menu(cx));
        div()
            .id("search-view")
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
            .child(
                uniform_list(
                    "search-list",
                    self.rows.len(),
                    cx.processor(|this, range: Range<usize>, _, cx| {
                        range.map(|at| this.render_row(at, cx)).collect::<Vec<_>>()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
            .children(menu)
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use coris_workspace::Workspace;
    use gpui_kit::component::Root;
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
    fn ignored_files_are_searched_when_hide_ignored_is_off(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample(proj);
            write(
                proj,
                ".coris/settings.json",
                r#"{ "files": { "hide_ignored": false } }"#,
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

    #[gpui_kit::test]
    fn the_scope_limits_the_search_to_one_folder(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        write(&one, "x.txt", "needle\n");
        write(&two, "y.txt", "needle\n");
        let mut workspace = Workspace::single(one);
        workspace.add_folder(two).unwrap();
        let boot = Boot::for_test(workspace, &dir.path().join("user"));
        let (window, shell) =
            crate::tests::open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        let p = panel(cx, window, &shell);
        search_for(cx, window, &p, "needle");
        assert!(present(cx, window, "search-folder-one"));
        assert!(present(cx, window, "search-folder-two"));
        click(cx, window, "search-scope");
        click(cx, window, "search-scope-two");
        assert!(!present(cx, window, "search-folder-one"));
        assert!(present(cx, window, "search-file-two-y.txt"));
        assert!(label(cx, window, "search-summary").starts_with("1 result in 1 file"));
        click(cx, window, "search-scope");
        click(cx, window, "search-scope-all");
        assert!(present(cx, window, "search-folder-one"));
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
}
