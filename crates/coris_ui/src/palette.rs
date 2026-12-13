//! The command palette (`specs/008-command-palette`): one field to jump to a
//! session, file or symbol, or run a command.
//!
//! Matching, ranking and the recent list live in `coris_workspace::palette`;
//! the file walk in `coris_project::files`. This module turns the shell's
//! sessions, files, symbols and commands into candidates, draws the overlay
//! and acts on the chosen item.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use coris_agent::{SessionId, SessionState};
use coris_workspace::palette::{
    Candidate, Group, ItemKey, PALETTE_RECENT_LIMIT, Query, Ranked, Scope, binding_label, rank,
    recent_order,
};
use futures::StreamExt as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, EventEmitter,
    FocusHandle, InteractiveElement as _, IntoElement, KeyBinding, KeyContext, KeyDownEvent,
    ParentElement as _, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, actions, div,
};

use crate::git_panel::unique_names;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};
use crate::{Shell, editing, graph_view, searching, settings_view, split, terminals};

actions!(palette, [TogglePalette, OpenCommands, GoToFile]);

/// ⌘K on macOS, Ctrl K elsewhere (research R8).
pub const TOGGLE_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-k"
} else {
    "ctrl-k"
};

/// ⌘⇧P on macOS, Ctrl Shift P elsewhere: the palette on `>`, as in VS Code.
pub const COMMANDS_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-shift-p"
} else {
    "ctrl-shift-p"
};

/// ⌘P on macOS, Ctrl P elsewhere: the palette listing files only (`017`).
pub const FILES_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-p"
} else {
    "ctrl-p"
};

/// With no key context, so both keys work from the editor and the composer.
/// A focused terminal keeps them on Linux (`terminals::KEYS_FOR_PROGRAMS`).
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(TOGGLE_KEY, TogglePalette, None),
        KeyBinding::new(COMMANDS_KEY, OpenCommands, None),
        KeyBinding::new(FILES_KEY, GoToFile, None),
    ]);
}

/// A command the palette can run (research R7).
struct PaletteCommand {
    id: &'static str,
    area: &'static str,
    name: &'static str,
    /// The action whose key binding the row shows, if it has one.
    action: Option<fn() -> Box<dyn Action>>,
    available: fn(&Shell, &App) -> bool,
    run: fn(&mut Shell, &mut Window, &mut Context<Shell>),
}

fn always(_: &Shell, _: &App) -> bool {
    true
}

fn has_folder(shell: &Shell, _: &App) -> bool {
    !shell.workspace.projects.is_empty()
}

const COMMANDS: &[PaletteCommand] = &[
    PaletteCommand {
        id: "agent.new_session",
        area: "Agent",
        name: "New session",
        action: Some(|| Box::new(crate::agent_sessions::NewSession)),
        available: always,
        run: |shell, window, cx| shell.open_new_session(window, cx),
    },
    PaletteCommand {
        id: "app.open_settings",
        area: "App",
        name: "Open settings",
        action: Some(|| Box::new(settings_view::OpenSettings)),
        available: always,
        run: |shell, _, cx| shell.open_settings(cx),
    },
    PaletteCommand {
        id: "app.open_folder",
        area: "App",
        name: "Open folder\u{2026}",
        action: None,
        available: always,
        run: |shell, window, cx| shell.open_folder_dialog(window, cx),
    },
    PaletteCommand {
        id: "git.show_graph",
        area: "Git",
        name: "Show Git Graph",
        action: Some(|| Box::new(graph_view::ShowGraph)),
        available: |shell, cx| !shell.git.read(cx).repos.is_empty(),
        run: |shell, window, cx| shell.show_graph(window, cx),
    },
    PaletteCommand {
        id: "search.find_in_workspace",
        area: "Search",
        name: "Find in workspace",
        action: Some(|| Box::new(searching::FindInWorkspace)),
        available: has_folder,
        run: |shell, window, cx| shell.find_in_workspace(&searching::FindInWorkspace, window, cx),
    },
    PaletteCommand {
        id: "terminal.new_terminal",
        area: "Terminal",
        name: "New terminal",
        action: Some(|| Box::new(terminals::NewTerminal)),
        available: has_folder,
        run: |shell, window, cx| shell.new_terminal(window, cx),
    },
    PaletteCommand {
        id: "view.split_right",
        area: "View",
        name: "Split right",
        action: Some(|| Box::new(split::SplitRight)),
        available: |shell, _| shell.split.is_none(),
        run: |shell, _, cx| shell.split_right(cx),
    },
];

/// A symbol for the SYMBOLS group. Language servers give these from
/// `019-lsp`; until then only tests fill the list (Clarification Q2).
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone)]
pub struct PaletteSymbol {
    /// `fn`, `struct` and so on.
    pub kind: String,
    pub name: String,
    /// Absolute.
    pub path: PathBuf,
    /// Starts at 1.
    pub line: u32,
}

/// What a result row shows (US1.4).
#[derive(Debug, Clone)]
struct Row {
    kind: SharedString,
    name: SharedString,
    detail: SharedString,
}

/// One folder's files: what is shown, and the new walk's files while an
/// older list is shown (research R4).
struct FolderFiles {
    root: PathBuf,
    name: SharedString,
    chunks: Vec<Arc<Vec<Candidate>>>,
    fresh: Option<Vec<Arc<Vec<Candidate>>>>,
}

/// What the palette reports; the shell acts on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteEvent {
    Close,
    Choose(ItemKey),
}

pub struct Palette {
    pub(crate) query: Entity<InputState>,
    seen: Option<String>,
    sessions: Arc<Vec<Candidate>>,
    commands: Arc<Vec<Candidate>>,
    symbols: Arc<Vec<Candidate>>,
    /// Rows of sessions, commands and symbols; file rows are made from
    /// their key.
    rows: HashMap<ItemKey, Row>,
    files: Vec<FolderFiles>,
    recents: Vec<ItemKey>,
    results: Vec<Ranked>,
    highlighted: Option<ItemKey>,
    /// Results of an older ranking than this are dropped (FR-006).
    generation: u64,
    ranking: bool,
    /// The query or the files changed while a ranking ran.
    dirty: bool,
    scroll: ScrollHandle,
    /// Where focus goes back on close (US1.6).
    pub(crate) restore: Option<FocusHandle>,
    cancel: Arc<AtomicBool>,
    /// Go to file: a query with no prefix searches files only.
    pub(crate) only_files: bool,
    _subscription: Subscription,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Drop for Palette {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct Sources {
    sessions: Vec<(Candidate, Row)>,
    commands: Vec<(Candidate, Row)>,
    symbols: Vec<(Candidate, Row)>,
    files: Vec<FolderFiles>,
    recents: Vec<ItemKey>,
}

impl Palette {
    fn new(
        initial: &str,
        sources: Sources,
        restore: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscription = cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.refresh(cx);
            }
        });
        let initial = initial.to_owned();
        query.update(cx, |query, cx| {
            query.set_value(initial, window, cx);
            query.focus(window, cx);
        });
        let mut rows = HashMap::new();
        let mut split = |items: Vec<(Candidate, Row)>| {
            Arc::new(
                items
                    .into_iter()
                    .map(|(candidate, row)| {
                        rows.insert(candidate.key.clone(), row);
                        candidate
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let sessions = split(sources.sessions);
        let commands = split(sources.commands);
        let symbols = split(sources.symbols);
        let mut palette = Self {
            query,
            seen: None,
            sessions,
            commands,
            symbols,
            rows,
            files: sources.files,
            recents: sources.recents,
            results: Vec::new(),
            highlighted: None,
            generation: 0,
            ranking: false,
            dirty: false,
            scroll: ScrollHandle::new(),
            restore,
            cancel: Arc::new(AtomicBool::new(false)),
            only_files: false,
            _subscription: subscription,
        };
        palette.refresh(cx);
        palette
    }

    fn text(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    pub(crate) fn set_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.query.update(cx, |query, cx| {
            query.set_value(text, window, cx);
            query.focus(window, cx);
        });
        self.refresh(cx);
    }

    /// Whether a recent item still exists and can be opened now.
    fn available(&self, key: &ItemKey) -> bool {
        match key {
            ItemKey::File { folder, path } => {
                self.files.iter().any(|f| &f.root == folder) && folder.join(path).is_file()
            }
            _ => self.rows.contains_key(key),
        }
    }

    /// `text` as a query; with no prefix, Go to file keeps files only.
    fn query_of(&self, text: &str) -> Query {
        let mut query = Query::parse(text);
        if self.only_files && query.scope == Scope::All {
            query.scope = Scope::Files;
        }
        query
    }

    /// Recomputes the results for the current query: the recents at once,
    /// a ranking on a worker thread otherwise.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        self.seen = Some(text.clone());
        let query = self.query_of(&text);
        if query.text.is_empty() && query.scope != Scope::Commands {
            self.generation += 1;
            let results = recent_order(query.scope, &self.recents, |k| self.available(k));
            self.set_results(results, cx);
            return;
        }
        if self.ranking {
            self.dirty = true;
            return;
        }
        self.ranking = true;
        self.generation += 1;
        let generation = self.generation;
        let mut sources: Vec<(Group, Arc<Vec<Candidate>>)> = vec![
            (Group::Sessions, self.sessions.clone()),
            (Group::Symbols, self.symbols.clone()),
            (Group::Commands, self.commands.clone()),
        ];
        for folder in &self.files {
            sources.extend(folder.chunks.iter().map(|c| (Group::Files, c.clone())));
        }
        let task = cx.background_executor().spawn(async move {
            let refs: Vec<(Group, &[Candidate])> =
                sources.iter().map(|(g, c)| (*g, c.as_slice())).collect();
            rank(&query, &refs)
        });
        cx.spawn(async move |this, cx| {
            let results = task.await;
            this.update(cx, |this, cx| {
                this.ranking = false;
                if this.generation == generation {
                    this.set_results(results, cx);
                }
                if std::mem::take(&mut this.dirty) {
                    this.refresh(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Shows `results`, keeping the highlight on its item when it is still
    /// listed, else on the first row (FR-006).
    fn set_results(&mut self, results: Vec<Ranked>, cx: &mut Context<Self>) {
        let kept = self
            .highlighted
            .as_ref()
            .is_some_and(|key| results.iter().any(|r| &r.key == key));
        if !kept {
            self.highlighted = results.first().map(|r| r.key.clone());
        }
        self.results = results;
        self.scroll_to_highlight();
        cx.notify();
    }

    fn highlighted_index(&self) -> Option<usize> {
        let key = self.highlighted.as_ref()?;
        self.results.iter().position(|r| &r.key == key)
    }

    /// The highlighted row's index among the list's children, which
    /// include one heading per group.
    fn scroll_to_highlight(&self) {
        let Some(at) = self.highlighted_index() else {
            return;
        };
        let headings = 1 + self.results[..at]
            .windows(2)
            .filter(|w| w[0].group != w[1].group)
            .count();
        self.scroll.scroll_to_item(at + headings);
    }

    fn move_highlight(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(at) = self.highlighted_index() else {
            return;
        };
        let next = if down {
            (at + 1).min(self.results.len() - 1)
        } else {
            at.saturating_sub(1)
        };
        self.highlighted = Some(self.results[next].key.clone());
        self.scroll_to_highlight();
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => self.move_highlight(false, cx),
            "down" => self.move_highlight(true, cx),
            "enter" => {
                if let Some(key) = self.highlighted.clone() {
                    cx.emit(PaletteEvent::Choose(key));
                }
            }
            "escape" => cx.emit(PaletteEvent::Close),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// A batch of `root`'s files from the walk.
    pub(crate) fn add_files(&mut self, root: &Path, batch: Vec<Candidate>, cx: &mut Context<Self>) {
        let Some(folder) = self.files.iter_mut().find(|f| f.root == root) else {
            return;
        };
        let batch = Arc::new(batch);
        match &mut folder.fresh {
            Some(fresh) => fresh.push(batch),
            None => {
                folder.chunks.push(batch);
                self.refresh(cx);
            }
        }
    }

    /// `root`'s walk ended: its new list replaces the old one, and is
    /// returned for the next open.
    pub(crate) fn files_done(
        &mut self,
        root: &Path,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Arc<Vec<Candidate>>>> {
        let folder = self.files.iter_mut().find(|f| f.root == root)?;
        let replaced = folder.fresh.take().map(|fresh| folder.chunks = fresh);
        let chunks = folder.chunks.clone();
        if replaced.is_some() {
            self.refresh(cx);
        }
        Some(chunks)
    }

    fn row(&self, key: &ItemKey) -> Option<Row> {
        match key {
            ItemKey::File { folder, path } => {
                let name = self.files.iter().find(|f| &f.root == folder)?.name.clone();
                let file = path.file_name()?.to_string_lossy().into_owned();
                let detail = match path.parent() {
                    Some(parent) if !parent.as_os_str().is_empty() => {
                        format!("{}{}", parent.display(), std::path::MAIN_SEPARATOR)
                    }
                    _ => String::new(),
                };
                Some(Row {
                    kind: name,
                    name: file.into(),
                    detail: detail.into(),
                })
            }
            _ => self.rows.get(key).cloned(),
        }
    }

    fn row_element(&self, at: usize, key: &ItemKey, cx: &mut Context<Self>) -> AnyElement {
        let row = self.row(key).unwrap_or(Row {
            kind: "".into(),
            name: "".into(),
            detail: "".into(),
        });
        let highlighted = self.highlighted.as_ref() == Some(key);
        let chosen = key.clone();
        div()
            .id(ElementId::Name(format!("palette-row-{at}").into()))
            .h(size(theme::PALETTE_ROW_HEIGHT))
            .flex_shrink_0()
            .px(size(theme::SPACE_14))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_10))
            .cursor_pointer()
            .text_color(color(theme::FOREGROUND))
            .when(highlighted, |this| this.bg(color(theme::SELECTED)))
            .aria_label(row.name.clone())
            .child(
                div()
                    .id(ElementId::Name(format!("palette-kind-{at}").into()))
                    .w(size(theme::PALETTE_KIND_WIDTH))
                    .flex_shrink_0()
                    .truncate()
                    .text_size(size(theme::TEXT_XS))
                    .text_color(color(theme::MUTED))
                    .aria_label(row.kind.clone())
                    .child(row.kind)
                    .test_support(),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(row.name),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id(ElementId::Name(format!("palette-detail-{at}").into()))
                    .flex_shrink_0()
                    .font_family(Fonts::mono(cx))
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .aria_label(row.detail.clone())
                    .child(row.detail)
                    .test_support(),
            )
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(PaletteEvent::Choose(chosen.clone()))
            }))
            .test_support()
            .into_any_element()
    }
}

fn heading(group: Group) -> impl IntoElement {
    let (id, text) = match group {
        Group::Sessions => ("palette-heading-sessions", "SESSIONS"),
        Group::Files => ("palette-heading-files", "FILES"),
        Group::Symbols => ("palette-heading-symbols", "SYMBOLS"),
        Group::Commands => ("palette-heading-commands", "COMMANDS"),
    };
    div()
        .id(id)
        .flex_shrink_0()
        .pt(size(theme::SPACE_10))
        .px(size(theme::SPACE_14))
        .pb(size(theme::SPACE_4))
        .text_size(size(theme::TEXT_XS))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text)
        .test_support()
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A value set before the subscription saw it (`set_value` in tests).
        if self.seen.as_deref() != Some(self.text(cx).as_str()) {
            self.refresh(cx);
        }
        let query = self.query_of(&self.text(cx));
        let searching = !query.text.is_empty() || query.scope == Scope::Commands;
        let results = self.results.clone();
        let mut list = div()
            .id("palette-list")
            .flex()
            .flex_col()
            .max_h(size(theme::PALETTE_LIST_MAX_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        let mut group = None;
        for (at, ranked) in results.iter().enumerate() {
            if group != Some(ranked.group) {
                group = Some(ranked.group);
                list = list.child(heading(ranked.group));
            }
            list = list.child(self.row_element(at, &ranked.key, cx));
        }
        let footer_item = |text: &'static str| div().child(text);
        div()
            .id("palette")
            // Clicks in the palette must not reach the backdrop under it.
            .occlude()
            .w(size(theme::PALETTE_WIDTH))
            .flex()
            .flex_col()
            .bg(color(theme::PANEL))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .rounded(size(theme::RADIUS_POPOVER))
            .overflow_hidden()
            .text_size(size(theme::TEXT_BASE))
            .capture_key_down(
                cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.on_key(event, window, cx)
                }),
            )
            .child(
                div()
                    .id("palette-input")
                    .h(size(theme::PALETTE_INPUT_HEIGHT))
                    .flex_shrink_0()
                    .px(size(theme::SPACE_14))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_10))
                    .border_b_1()
                    .border_color(color(theme::BORDER))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.query)
                                .appearance(false)
                                .px_0()
                                .text_size(size(theme::TEXT_INPUT)),
                        ),
                    )
                    .child(
                        chip()
                            .id("palette-esc")
                            .font_family(Fonts::mono(cx))
                            .child("Esc")
                            .test_support(),
                    )
                    .test_support(),
            )
            .when(!results.is_empty(), |this| this.child(list.test_support()))
            .when(results.is_empty() && searching, |this| {
                this.child(
                    div()
                        .id("palette-empty")
                        .h(size(theme::PALETTE_ROW_HEIGHT))
                        .px(size(theme::SPACE_14))
                        .flex()
                        .items_center()
                        .text_color(color(theme::MUTED))
                        .child("Nothing matches")
                        .test_support(),
                )
            })
            .child(
                div()
                    .id("palette-footer")
                    .flex()
                    .gap(size(theme::SPACE_16))
                    .py(size(theme::SPACE_8))
                    .px(size(theme::SPACE_14))
                    .border_t_1()
                    .border_color(color(theme::BORDER))
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(footer_item("\u{2191}\u{2193} move"))
                    .child(footer_item("Enter open"))
                    .child(footer_item("> commands only"))
                    .child(footer_item("@ symbols only"))
                    .test_support(),
            )
            .test_support()
    }
}

/// A file of `root` as something to match: its relative path, with the
/// file name marked for the bonus (research R3).
fn file_candidate(root: &Path, path: PathBuf) -> Candidate {
    let text = path.to_string_lossy().into_owned();
    let name_len = path.file_name().map_or(0, |n| n.to_string_lossy().len());
    Candidate {
        name_start: text.len() - name_len,
        text,
        key: ItemKey::File {
            folder: root.to_path_buf(),
            path,
        },
    }
}

fn state_word(state: &SessionState) -> &'static str {
    match state {
        SessionState::Starting => "starting",
        SessionState::Idle => "idle",
        SessionState::Running => "running",
        SessionState::NeedsApproval => "needs approval",
        SessionState::Done => "done",
        SessionState::Failed { .. } => "failed",
    }
}

/// `binding`'s keys as `cmd-shift-p`, the form `binding_label` reads.
fn keystrokes_text(binding: &KeyBinding) -> String {
    binding
        .keystrokes()
        .iter()
        .map(|k| {
            let k = k.inner();
            let m = &k.modifiers;
            let mut text = String::new();
            for (on, name) in [
                (m.function, "fn-"),
                (m.control, "ctrl-"),
                (m.alt, "alt-"),
                (m.shift, "shift-"),
                (m.platform, "cmd-"),
            ] {
                if on {
                    text.push_str(name);
                }
            }
            text.push_str(&k.key);
            text
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Shell {
    /// Ctrl K and the title bar's field: opens the palette, or closes it.
    pub(crate) fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
        } else {
            self.open_palette("", window, cx);
        }
    }

    /// Ctrl Shift P: the palette on `>`, open or not.
    pub(crate) fn open_palette_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.palette.clone() {
            Some(palette) => palette.update(cx, |p, cx| p.set_query(">", window, cx)),
            None => self.open_palette(">", window, cx),
        }
    }

    /// Ctrl P: the palette listing files only (`017`).
    pub(crate) fn open_palette_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        self.open_palette("", window, cx);
        if let Some(palette) = &self.palette {
            palette.update(cx, |p, cx| {
                p.only_files = true;
                p.refresh(cx);
            });
        }
    }

    pub(crate) fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = self.palette.take()
            && let Some(handle) = palette.read(cx).restore.clone()
        {
            handle.focus(window, cx);
        }
        cx.notify();
    }

    fn palette_sources(&self, window: &Window, cx: &App) -> Sources {
        let projects: Vec<_> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .collect();
        let names = unique_names(projects.iter().map(|p| p.name.as_str()));
        let folder_name = |root: &Path| -> SharedString {
            projects
                .iter()
                .zip(&names)
                .find(|(p, _)| p.root == root)
                .map(|(_, n)| n.clone())
                .or_else(|| root.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_default()
                .into()
        };
        let sessions = self
            .agents
            .read(cx)
            .sessions()
            .iter()
            .filter(|s| !s.info.closed)
            .map(|s| {
                let info = &s.info;
                (
                    Candidate {
                        key: ItemKey::Session(info.id.0.clone()),
                        text: info.title.clone(),
                        name_start: 0,
                    },
                    Row {
                        kind: folder_name(&info.folder),
                        name: info.title.clone().into(),
                        detail: format!("{} · {}", info.agent_name, state_word(&info.state)).into(),
                    },
                )
            })
            .collect();
        let shell_context = KeyContext::parse(editing::CONTEXT).ok();
        let commands = COMMANDS
            .iter()
            .filter(|c| (c.available)(self, cx))
            .map(|c| {
                let binding = c
                    .action
                    .zip(shell_context.clone())
                    .and_then(|(action, context)| {
                        window.highest_precedence_binding_for_action_in_context(&*action(), context)
                    });
                (
                    Candidate {
                        key: ItemKey::Command(c.id.into()),
                        text: c.name.into(),
                        name_start: 0,
                    },
                    Row {
                        kind: c.area.into(),
                        name: c.name.into(),
                        detail: binding
                            .map(|b| binding_label(&keystrokes_text(&b)))
                            .unwrap_or_default()
                            .into(),
                    },
                )
            })
            .collect();
        let symbols = self
            .palette_symbols
            .iter()
            .map(|s| {
                let file = s
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (
                    Candidate {
                        key: ItemKey::Symbol {
                            path: s.path.clone(),
                            line: s.line,
                            name: s.name.clone(),
                        },
                        text: s.name.clone(),
                        name_start: 0,
                    },
                    Row {
                        kind: s.kind.clone().into(),
                        name: s.name.clone().into(),
                        detail: format!("{file}:{}", s.line).into(),
                    },
                )
            })
            .collect();
        let files = projects
            .iter()
            .map(|p| {
                let cached = self
                    .file_index
                    .iter()
                    .find(|(root, _)| root == &p.root)
                    .map(|(_, chunks)| chunks.clone());
                FolderFiles {
                    root: p.root.clone(),
                    name: folder_name(&p.root),
                    fresh: cached.as_ref().map(|_| Vec::new()),
                    chunks: cached.unwrap_or_default(),
                }
            })
            .collect();
        let recents = match self.workspace.key() {
            Some(key) => self.state.palette_recents(&key).unwrap_or_default(),
            None => self.palette_recent.clone(),
        };
        Sources {
            sessions,
            commands,
            symbols,
            files,
            recents,
        }
    }

    fn open_palette(&mut self, initial: &str, window: &mut Window, cx: &mut Context<Self>) {
        let restore = window.focused(cx).or_else(|| Some(self.focus.clone()));
        let sources = self.palette_sources(window, cx);
        let palette = cx.new(|cx| Palette::new(initial, sources, restore, window, cx));
        cx.subscribe_in(
            &palette,
            window,
            |this, _, event: &PaletteEvent, window, cx| match event {
                PaletteEvent::Close => this.close_palette(window, cx),
                PaletteEvent::Choose(key) => this.choose_palette_item(key.clone(), window, cx),
            },
        )
        .detach();
        let cancel = palette.read(cx).cancel.clone();
        let folders: Vec<(PathBuf, bool)> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| {
                let hide = self.settings.resolve(Some(&p.root)).files.hide_ignored;
                (p.root.clone(), hide)
            })
            .collect();
        for (root, hide) in folders {
            self.walk_for_palette(root, hide, &palette, cancel.clone(), window, cx);
        }
        self.palette = Some(palette);
        cx.notify();
    }

    /// Lists `root`'s files on worker threads and hands them to the palette
    /// in batches; the full list is kept for the next open (research R4).
    fn walk_for_palette(
        &self,
        root: PathBuf,
        hide_ignored: bool,
        palette: &Entity<Palette>,
        cancel: Arc<AtomicBool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<Vec<Candidate>>();
        let walk_root = root.clone();
        cx.background_executor()
            .spawn(async move {
                coris_project::files::list_files(&walk_root, hide_ignored, &cancel, &|paths| {
                    let batch = paths
                        .into_iter()
                        .map(|p| file_candidate(&walk_root, p))
                        .collect();
                    tx.unbounded_send(batch).ok();
                });
            })
            .detach();
        let palette = palette.downgrade();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(batch) = rx.next().await {
                if palette
                    .update(cx, |p, cx| p.add_files(&root, batch, cx))
                    .is_err()
                {
                    return;
                }
            }
            let Ok(Some(chunks)) = palette.update(cx, |p, cx| p.files_done(&root, cx)) else {
                return;
            };
            this.update(cx, |shell, _| {
                shell.file_index.retain(|(r, _)| r != &root);
                shell.file_index.push((root, chunks));
            })
            .ok();
        })
        .detach();
    }

    /// Closes the palette, remembers the item, and opens it.
    pub(crate) fn choose_palette_item(
        &mut self,
        key: ItemKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The item takes the focus it needs; the shell holds it meanwhile,
        // as the place focus was may not be shown any more (Settings).
        self.palette = None;
        self.focus.focus(window, cx);
        cx.notify();
        match self.workspace.key() {
            Some(workspace) => {
                if let Err(e) = self.state.touch_palette_recent(&workspace, &key) {
                    self.notices
                        .push(format!("Could not save the recent item: {e}"));
                }
            }
            None => {
                self.palette_recent.retain(|k| k != &key);
                self.palette_recent.insert(0, key.clone());
                self.palette_recent.truncate(PALETTE_RECENT_LIMIT);
            }
        }
        match key {
            ItemKey::Session(id) => self.select_session(&SessionId(id), window, cx),
            ItemKey::File { folder, path } => self.open_file(folder.join(path), window, cx),
            ItemKey::Symbol { path, line, .. } => {
                let opened = self
                    .editors
                    .update(cx, |editors, cx| editors.open(&path, window, cx));
                match opened {
                    Ok(id) => {
                        self.editors.update(cx, |editors, _| {
                            editors.set_pending_line(id, line.saturating_sub(1))
                        });
                        self.select_doc(id, window, cx);
                    }
                    Err(e) => window.push_notification(Notification::warning(e.to_string()), cx),
                }
            }
            ItemKey::Command(id) => {
                if let Some(command) = COMMANDS.iter().find(|c| c.id == id) {
                    (command.run)(self, window, cx);
                }
            }
        }
    }

    pub(crate) fn palette_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let palette = self.palette.clone()?;
        let mut dim = color(theme::BACKDROP);
        dim.a = theme::BACKDROP_ALPHA;
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("palette-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(dim)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.close_palette(window, cx)
                        }))
                        .test_support(),
                )
                .child(
                    div()
                        .absolute()
                        .top(size(theme::PALETTE_TOP))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(palette),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use coris_agent::testing::Script;
    use coris_workspace::Workspace;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use super::*;
    use crate::CenterTab;
    use crate::agent_sessions::window_tests::{open_with, repo, selected, start, wait_until};
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::startup::Boot;
    use crate::tests::open_boot;

    fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
        let key = key.to_owned();
        with(cx, o.window, move |w, cx| w.press(&key, cx));
        cx.run_until_parked();
    }

    fn palette(cx: &mut TestAppContext, o: &Opened) -> Entity<Palette> {
        cx.update(|cx| {
            o.shell
                .read(cx)
                .palette
                .clone()
                .expect("the palette is open")
        })
    }

    fn type_query(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let palette = palette(cx, o);
        let text = text.to_owned();
        with(cx, o.window, move |w, cx| {
            palette.update(cx, |p, cx| p.set_query(&text, w, cx))
        });
        cx.run_until_parked();
    }

    fn query_text(cx: &mut TestAppContext, o: &Opened) -> String {
        let palette = palette(cx, o);
        cx.update(|cx| palette.read(cx).text(cx))
    }

    /// The rows' names, top to bottom.
    fn rows(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        let mut names = Vec::new();
        while present(cx, o.window, &format!("palette-row-{}", names.len())) {
            let id = format!("palette-row-{}", names.len());
            names.push(label(cx, o.window, &id));
        }
        names
    }

    fn headings(cx: &mut TestAppContext, o: &Opened) -> Vec<&'static str> {
        ["sessions", "files", "symbols", "commands"]
            .into_iter()
            .filter(|g| present(cx, o.window, &format!("palette-heading-{g}")))
            .collect()
    }

    fn center(cx: &mut TestAppContext, o: &Opened) -> CenterTab {
        cx.update(|cx| o.shell.read(cx).center)
    }

    /// The path of the file shown in the center.
    fn shown_file(cx: &mut TestAppContext, o: &Opened) -> PathBuf {
        let CenterTab::File(id) = center(cx, o) else {
            panic!("no file is shown");
        };
        cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .path
                .clone()
        })
    }

    fn open_file(cx: &mut TestAppContext, o: &Opened, path: PathBuf) {
        let shell = o.shell.clone();
        cx.update_window(o.window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_file(path, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn editor_focused(cx: &mut TestAppContext, o: &Opened) -> bool {
        let CenterTab::File(id) = center(cx, o) else {
            return false;
        };
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            let state = shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone();
            gpui_kit::Focusable::focus_handle(state.read(cx), cx).is_focused(w)
        })
    }

    fn input_focused(cx: &mut TestAppContext, o: &Opened) -> bool {
        let query = palette(cx, o).read_with(cx, |p, _| p.query.clone());
        with(cx, o.window, move |w, cx| {
            gpui_kit::Focusable::focus_handle(query.read(cx), cx).is_focused(w)
        })
    }

    fn project(proj: &Path) {
        write(proj, "src/refund.rs", "fn refund() {}\n");
        write(proj, "src/other.rs", "");
        let body: String = (1..=20).map(|i| format!("// line {i}\n")).collect();
        write(proj, "orders.rs", &body);
        write(proj, "models.rs", &body);
        write(proj, ".gitignore", "target/\n");
        write(proj, "target/refund_build.rs", "");
    }

    /// Gives the shell the design's sample symbols, in `proj`.
    fn with_symbols(cx: &mut TestAppContext, o: &Opened) {
        let proj = o.proj();
        cx.update(|cx| {
            o.shell.update(cx, |shell, _| {
                shell.palette_symbols = crate::sample::SYMBOLS
                    .iter()
                    .map(|s| PaletteSymbol {
                        kind: s.kind.into(),
                        name: s.name.into(),
                        path: proj.join(s.file),
                        line: s.line,
                    })
                    .collect();
            })
        });
    }

    fn open(cx: &mut TestAppContext) -> Opened {
        let o = open_proj(cx, project);
        with_symbols(cx, &o);
        o
    }

    #[gpui_kit::test]
    fn ctrl_k_opens_the_palette_and_escape_gives_focus_back(cx: &mut TestAppContext) {
        let o = open(cx);
        open_file(cx, &o, o.proj().join("orders.rs"));
        assert!(editor_focused(cx, &o));
        press(cx, &o, TOGGLE_KEY);
        assert!(present(cx, o.window, "palette"));
        assert!(input_focused(cx, &o));
        let (panel, input) = with(cx, o.window, |w, _| {
            (w.find("palette").bounds(), w.find("palette-input").bounds())
        });
        assert_eq!(panel.size.width, gpui_kit::px(theme::PALETTE_WIDTH));
        assert_eq!(panel.origin.y, gpui_kit::px(theme::PALETTE_TOP));
        let centre = (gpui_kit::px(theme::WINDOW_WIDTH) - panel.size.width) / 2.;
        assert!((panel.origin.x - centre).abs() <= gpui_kit::px(1.));
        assert_eq!(input.size.height, gpui_kit::px(theme::PALETTE_INPUT_HEIGHT));
        assert!(present(cx, o.window, "palette-esc"));
        assert!(present(cx, o.window, "palette-footer"));

        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "palette"));
        assert!(editor_focused(cx, &o), "focus is back in the editor");

        press(cx, &o, TOGGLE_KEY);
        press(cx, &o, TOGGLE_KEY);
        assert!(!present(cx, o.window, "palette"), "Ctrl K again closes");
    }

    #[gpui_kit::test]
    fn the_command_field_opens_it_and_the_backdrop_closes_it(cx: &mut TestAppContext) {
        let o = open(cx);
        click(cx, o.window, "command-field");
        assert!(present(cx, o.window, "palette"));
        click(cx, o.window, "palette-backdrop");
        assert!(!present(cx, o.window, "palette"));
    }

    #[gpui_kit::test]
    fn typing_filters_into_ordered_groups_and_enter_opens_the_file(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "refund");
        assert_eq!(headings(cx, &o), ["files", "symbols"]);
        assert_eq!(rows(cx, &o), ["refund.rs", "refund_order", "RefundRequest"]);
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(label(cx, o.window, "palette-kind-0"), "proj");
        assert_eq!(label(cx, o.window, "palette-detail-0"), format!("src{sep}"));
        assert_eq!(label(cx, o.window, "palette-detail-1"), "orders.rs:11");
        let row = with(cx, o.window, |w, _| w.find("palette-row-0").bounds());
        assert_eq!(row.size.height, gpui_kit::px(theme::PALETTE_ROW_HEIGHT));

        press(cx, &o, "down");
        press(cx, &o, "up");
        press(cx, &o, "enter");
        assert!(!present(cx, o.window, "palette"));
        assert_eq!(shown_file(cx, &o), o.proj().join("src/refund.rs"));
    }

    #[gpui_kit::test]
    fn the_arrows_cross_groups_and_a_symbol_opens_at_its_line(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "refund");
        press(cx, &o, "down");
        press(cx, &o, "enter");
        assert_eq!(shown_file(cx, &o), o.proj().join("orders.rs"));
        let position = cx.update(|cx| o.shell.read(cx).cursor_position(cx));
        assert_eq!(position, Some((11, 1)));
    }

    #[gpui_kit::test]
    fn a_click_on_a_row_opens_it(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "other");
        click(cx, o.window, "palette-row-0");
        assert!(!present(cx, o.window, "palette"));
        assert_eq!(shown_file(cx, &o), o.proj().join("src/other.rs"));
    }

    #[gpui_kit::test]
    fn an_empty_query_shows_the_recent_items_newest_first(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, TOGGLE_KEY);
        assert_eq!(rows(cx, &o), Vec::<String>::new());
        assert!(!present(cx, o.window, "palette-empty"));
        for name in ["other", "refund.rs", "set"] {
            if name == "set" {
                type_query(cx, &o, ">set");
            } else {
                type_query(cx, &o, name);
            }
            press(cx, &o, "enter");
            press(cx, &o, TOGGLE_KEY);
        }
        assert_eq!(headings(cx, &o), ["files", "commands"]);
        assert_eq!(rows(cx, &o), ["refund.rs", "other.rs", "Open settings"]);
    }

    #[gpui_kit::test]
    fn nothing_matches_shows_one_line(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "zzzqqq");
        assert!(present(cx, o.window, "palette-empty"));
        assert_eq!(rows(cx, &o), Vec::<String>::new());
    }

    #[gpui_kit::test]
    fn the_highlighted_row_stays_in_view(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            for i in 0..40 {
                write(proj, &format!("many/item{i:02}.rs"), "");
            }
        });
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "item");
        assert_eq!(rows(cx, &o).len(), 40);
        for _ in 0..30 {
            press(cx, &o, "down");
        }
        let (list, row) = with(cx, o.window, |w, _| {
            (
                w.find("palette-list").bounds(),
                w.find("palette-row-30").bounds(),
            )
        });
        assert!(row.origin.y >= list.origin.y, "{row:?} in {list:?}");
        assert!(
            row.bottom() <= list.bottom() + gpui_kit::px(1.),
            "{row:?} in {list:?}"
        );
    }

    #[gpui_kit::test]
    fn enter_on_a_session_selects_it(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", project);
        let id = start(cx, &o, "Add refund endpoint");
        let other = start(cx, &o, "Fix flaky cart test");
        assert_eq!(selected(cx, &o), other);
        open_file(cx, &o, o.proj().join("orders.rs"));
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "add ref");
        assert_eq!(headings(cx, &o)[0], "sessions");
        assert_eq!(rows(cx, &o)[0], "Add refund endpoint");
        assert!(label(cx, o.window, "palette-detail-0").starts_with("Fake"));
        press(cx, &o, "enter");
        assert_eq!(selected(cx, &o), id);
        assert_eq!(center(cx, &o), CenterTab::Chat);
    }

    #[gpui_kit::test]
    fn the_prefixes_keep_one_group(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, ">set");
        assert_eq!(headings(cx, &o), ["commands"]);
        assert_eq!(rows(cx, &o), ["Open settings"]);
        assert_eq!(
            label(cx, o.window, "palette-detail-0"),
            binding_label(settings_view::SETTINGS_KEY)
        );
        type_query(cx, &o, "@ref");
        assert_eq!(headings(cx, &o), ["symbols"]);
        type_query(cx, &o, ">set");
        press(cx, &o, "enter");
        assert_eq!(center(cx, &o), CenterTab::Settings);
    }

    #[gpui_kit::test]
    fn ctrl_shift_p_opens_on_the_commands(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, COMMANDS_KEY);
        assert!(present(cx, o.window, "palette"));
        assert_eq!(query_text(cx, &o), ">");
        assert_eq!(headings(cx, &o), ["commands"]);
        assert_eq!(
            rows(cx, &o),
            [
                "New session",
                "Open settings",
                "Open folder\u{2026}",
                "Find in workspace",
                "New terminal",
                "Split right",
            ],
            "no Show Git Graph without a repository"
        );
        type_query(cx, &o, "abc");
        press(cx, &o, COMMANDS_KEY);
        assert!(present(cx, o.window, "palette"));
        assert_eq!(query_text(cx, &o), ">");
    }

    #[gpui_kit::test]
    fn show_git_graph_is_listed_in_a_repository(cx: &mut TestAppContext) {
        let o = open_proj(cx, repo);
        wait_until(cx, "the git panel to find the repository", |cx| {
            cx.update(|cx| !o.shell.read(cx).git.read(cx).repos.is_empty())
        });
        press(cx, &o, COMMANDS_KEY);
        type_query(cx, &o, ">graph");
        assert_eq!(rows(cx, &o), ["Show Git Graph"]);
        press(cx, &o, "enter");
        assert_eq!(center(cx, &o), CenterTab::Graph);
    }

    /// `api` and `web`, both with `src/lib.rs`; `web` alone has `checkout.rs`.
    fn open_two(cx: &mut TestAppContext) -> Opened {
        let dir = tempfile::tempdir().unwrap();
        let api = dir.path().join("api");
        let web = dir.path().join("web");
        write(&api, "src/lib.rs", "");
        write(&web, "src/lib.rs", "");
        write(&web, "src/checkout.rs", "");
        let mut workspace = Workspace::single(api);
        workspace.add_folder(web).unwrap();
        let boot = Boot::for_test(workspace, &dir.path().join("user"));
        let (window, shell) = open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        Opened { window, shell, dir }
    }

    #[gpui_kit::test]
    fn files_come_from_every_folder_and_tell_their_folder(cx: &mut TestAppContext) {
        let o = open_two(cx);
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "checkout");
        assert_eq!(rows(cx, &o), ["checkout.rs"]);
        assert_eq!(label(cx, o.window, "palette-kind-0"), "web");
        press(cx, &o, "enter");
        let web = std::fs::canonicalize(o.dir.path().join("web")).unwrap();
        assert_eq!(shown_file(cx, &o), web.join("src/checkout.rs"));

        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "lib.rs");
        assert_eq!(rows(cx, &o), ["lib.rs", "lib.rs"]);
        let mut kinds = vec![
            label(cx, o.window, "palette-kind-0"),
            label(cx, o.window, "palette-kind-1"),
        ];
        kinds.sort();
        assert_eq!(kinds, ["api", "web"]);
    }

    #[gpui_kit::test]
    fn ignored_files_are_not_listed(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "refund_build");
        assert_eq!(rows(cx, &o), Vec::<String>::new());
        assert!(present(cx, o.window, "palette-empty"));
    }

    #[gpui_kit::test]
    fn a_late_batch_keeps_the_highlight_on_its_item(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "rs");
        press(cx, &o, "down");
        let palette = palette(cx, &o);
        let before = palette.read_with(cx, |p, _| p.highlighted.clone()).unwrap();
        let root = o.proj();
        cx.update(|cx| {
            palette.update(cx, |p, cx| {
                p.add_files(&root, vec![file_candidate(&root, "rs".into())], cx)
            })
        });
        cx.run_until_parked();
        let (first, after) =
            palette.read_with(cx, |p, _| (p.results[0].key.clone(), p.highlighted.clone()));
        assert_eq!(
            first,
            ItemKey::File {
                folder: root,
                path: "rs".into()
            },
            "the better match is first"
        );
        assert_eq!(after, Some(before), "the highlight did not move");
    }

    #[gpui_kit::test]
    fn the_next_open_reuses_the_last_walk(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, TOGGLE_KEY);
        press(cx, &o, "escape");
        let cached = cx.update(|cx| o.shell.read(cx).file_index.len());
        assert_eq!(cached, 1);
        write(&o.proj(), "src/added.rs", "");
        press(cx, &o, TOGGLE_KEY);
        type_query(cx, &o, "added");
        assert_eq!(rows(cx, &o), ["added.rs"], "the new walk replaced the list");
    }
}
