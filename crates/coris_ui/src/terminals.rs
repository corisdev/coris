//! The terminals of a window (`specs/020-terminal`): the list on `Shell`, the
//! bar of chips, starting and closing, and the keys that belong to Coris
//! rather than to the program.

use std::path::{Path, PathBuf};
use std::time::Duration;

use coris_settings::TabsLocation;
use coris_terminal::{
    ExitState, Group, MIN_COLUMNS, OutputTap, ShellProbe, SpawnCommand, TerminalGroups, TerminalId,
    folder_of, resolve_shell,
};
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::resizable::resize_handle;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Axis, ClickEvent, Context, DragMoveEvent, ElementId, Entity,
    FocusHandle, InteractiveElement as _, IntoElement, KeyBinding, MouseButton, MouseDownEvent,
    NoAction, ParentElement as _, Pixels, Point, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, Window, actions,
    anchored, deferred, div, point, px, relative,
};

use crate::graph_view::menu_item;
use crate::menus::SplitTerminal;
use crate::terminal_view::{self, Factory, PaneEvent, TerminalPane};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};
use crate::{CenterTab, Shell, dialog, editing};

actions!(
    terminals,
    [
        ShowTerminal,
        NewTerminal,
        FocusPreviousTerminal,
        FocusNextTerminal
    ]
);

/// The key context of a terminal that has another beside it; without one its
/// program gets these keys (`071` R10).
pub const SPLIT_CONTEXT: &str = "TerminalSplit > Terminal";
pub(crate) const SPLIT_KEY: &str = "ctrl-shift-5";
#[cfg(target_os = "macos")]
const FOCUS_KEYS: [&str; 2] = ["cmd-alt-left", "cmd-alt-right"];
#[cfg(not(target_os = "macos"))]
const FOCUS_KEYS: [&str; 2] = ["alt-left", "alt-right"];

#[cfg(target_os = "macos")]
const SHOW_KEY: &str = "ctrl-`";
#[cfg(target_os = "macos")]
const NEW_KEY: &str = "ctrl-shift-`";
#[cfg(not(target_os = "macos"))]
const SHOW_KEY: &str = "ctrl-`";
#[cfg(not(target_os = "macos"))]
const NEW_KEY: &str = "ctrl-shift-`";

/// Chords Coris binds with Ctrl on Linux that a program in a terminal needs.
/// Any later `ctrl-*` binding above the `Terminal` context belongs here too
/// (research R13).
pub const KEYS_FOR_PROGRAMS: &[&str] = &[
    "ctrl-s",
    "ctrl-w",
    "ctrl-shift-g",
    "ctrl-enter",
    "ctrl-shift-p",
    "ctrl-p",
    "ctrl-shift-o",
    "ctrl-t",
    "ctrl-r",
    "ctrl-alt--",
    // Ctrl Shift - (Go Forward): readline's undo.
    "ctrl-_",
    "ctrl-b",
    "ctrl-alt-b",
    "ctrl-n",
    "ctrl-q",
    "ctrl-shift-h",
];

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(SHOW_KEY, ShowTerminal, Some(editing::CONTEXT)),
        KeyBinding::new(NEW_KEY, NewTerminal, Some(editing::CONTEXT)),
        // Tab completes in the shell; it does not move focus out (`037`).
        KeyBinding::new("tab", NoAction, Some(terminal_view::CONTEXT)),
        KeyBinding::new("shift-tab", NoAction, Some(terminal_view::CONTEXT)),
        // How GPUI reports the chord; the one shown is the last.
        KeyBinding::new("ctrl-%", SplitTerminal, Some(terminal_view::CONTEXT)),
        KeyBinding::new(SPLIT_KEY, SplitTerminal, Some(terminal_view::CONTEXT)),
        KeyBinding::new(FOCUS_KEYS[0], FocusPreviousTerminal, Some(SPLIT_CONTEXT)),
        KeyBinding::new(FOCUS_KEYS[1], FocusNextTerminal, Some(SPLIT_CONTEXT)),
    ]);
    if cfg!(target_os = "macos") {
        // Open Recent is ⌃R on every platform (`008`), and a shell uses ⌃R for
        // its reverse search.
        cx.bind_keys([KeyBinding::new(
            "ctrl-r",
            NoAction,
            Some(terminal_view::CONTEXT),
        )]);
    } else {
        for key in KEYS_FOR_PROGRAMS {
            cx.bind_keys([KeyBinding::new(key, NoAction, Some(terminal_view::CONTEXT))]);
        }
    }
    terminal_view::init(cx);
}

pub struct TerminalTab {
    pub pane: Entity<TerminalPane>,
    pub id: TerminalId,
    /// The program in the foreground, refreshed once a second.
    pub label: SharedString,
    /// The folder its shell is in, refreshed with the label.
    pub folder: Option<PathBuf>,
    /// A program other than the shell is running.
    pub busy: bool,
    /// The terminal session this tab runs, if any (`011` R2), or the chat
    /// session whose CLI it is (`bound`).
    pub session: Option<coris_agent::SessionId>,
    /// A chat session's own CLI, opened from its Terminal tab (`012` US1).
    pub bound: bool,
    /// The session selected when this shell was opened: the shell started in
    /// its directory, and its Terminal tab comes back to it (`012` US1).
    pub opened_for: Option<coris_agent::SessionId>,
    /// What the right of the bar says while this tab is active.
    pub note: Option<SharedString>,
    /// A name kept over the foreground program's ("Run", `065`).
    pub fixed_label: bool,
}

impl TerminalTab {
    /// The folder's name, beside the program's on the chip.
    fn folder_name(&self) -> Option<SharedString> {
        let folder = self.folder.as_deref()?;
        // The root has no name of its own.
        let name = folder.file_name().unwrap_or(folder.as_os_str());
        Some(name.to_string_lossy().into_owned().into())
    }

    /// The full paths of the program that was started and of the folder.
    fn paths(&self, cx: &App) -> SharedString {
        let program = self.pane.read(cx).terminal.program_path();
        let paths: Vec<String> = [program, self.folder.as_deref()]
            .into_iter()
            .flatten()
            .map(|p| p.display().to_string())
            .collect();
        paths.join("\n").into()
    }
}

pub struct TerminalList {
    /// In the order of `groups`.
    pub tabs: Vec<TerminalTab>,
    /// Which show side by side (`071` US3).
    pub(crate) groups: TerminalGroups,
    /// The focus of the pane closed last, and who gets it.
    beside_closed: Option<(FocusHandle, TerminalId)>,
    pub active: Option<TerminalId>,
    /// The terminals in the order they were last shown, the latest at the end.
    recent: Vec<TerminalId>,
    /// A terminal was started in this window; after the last one closes, only
    /// the user starts the next.
    pub started_once: bool,
    pub bar_scroll: ScrollHandle,
    /// Where the menu of the tabs is open.
    tabs_menu: Option<Point<Pixels>>,
    poll: Option<Task<()>>,
    pub factory: Factory,
    /// Why the selected session's CLI did not start (`012` US1): its folder
    /// is gone, or a turn runs. Cleared when a terminal opens.
    pub notice: Option<SharedString>,
}

impl TerminalList {
    pub fn new() -> Self {
        #[cfg(test)]
        let factory = terminal_view::cat_factory();
        #[cfg(not(test))]
        let factory = terminal_view::real_factory();
        Self {
            tabs: Vec::new(),
            groups: TerminalGroups::default(),
            beside_closed: None,
            active: None,
            recent: Vec::new(),
            started_once: false,
            bar_scroll: ScrollHandle::new(),
            tabs_menu: None,
            poll: None,
            factory,
            notice: None,
        }
    }

    pub fn active_tab(&self) -> Option<&TerminalTab> {
        self.tabs.iter().find(|t| Some(t.id) == self.active)
    }

    /// The next or previous terminal beside the active one.
    pub(crate) fn neighbour(&self, forward: bool) -> Option<TerminalId> {
        self.groups.neighbour(self.active?, forward)
    }

    /// Scrolls the bar to the chips of `id`'s group.
    fn show_chip(&self, id: TerminalId) {
        let groups = self.groups.groups();
        if let Some(at) = groups.iter().position(|g| g.ids().contains(&id)) {
            self.bar_scroll.scroll_to_item(at);
        }
    }

    pub(crate) fn activate(&mut self, id: TerminalId) {
        self.active = Some(id);
        self.recent.retain(|t| *t != id);
        self.recent.push(id);
    }

    /// The terminal of `session` that was shown last.
    fn latest_of(&self, session: &coris_agent::SessionId) -> Option<TerminalId> {
        self.recent.iter().rev().copied().find(|id| {
            self.tabs.iter().any(|t| {
                t.id == *id
                    && (t.session.as_ref() == Some(session)
                        || t.opened_for.as_ref() == Some(session))
            })
        })
    }

    fn index(&self, id: TerminalId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }
}

impl Default for TerminalList {
    fn default() -> Self {
        Self::new()
    }
}

/// The folder a new terminal starts in: the workspace folder that holds the
/// active file, else the first folder, else none (the home directory).
pub fn start_folder(roots: &[PathBuf], active_file: Option<&Path>) -> Option<PathBuf> {
    active_file
        .and_then(|file| {
            roots
                .iter()
                .filter(|root| file.starts_with(root))
                .max_by_key(|root| root.components().count())
        })
        .or_else(|| roots.first())
        .cloned()
}

/// `coris` in the terminal reaches this Coris and `window`, with nothing
/// installed (`058` research R10).
/// What a task's terminal runs.
pub(crate) struct TaskTerminal {
    pub command: String,
    pub dir: PathBuf,
    /// Over the environment of the user's terminals.
    pub env: Vec<(String, String)>,
    /// Gets a copy of the output (`076`).
    pub tap: Option<OutputTap>,
    /// Opened without showing it.
    pub behind: bool,
}

/// What a new terminal tab is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    /// Closes when its shell ends well.
    Shell,
    Task,
    /// A task's that is not shown.
    Behind,
}

fn add_command_environment(command: &mut SpawnCommand, window: &Window) {
    let path = command.env.get("PATH").map(Into::into);
    let vars = coris_workspace::command::environment(
        window.window_handle().window_id().as_u64(),
        false,
        path.or_else(|| std::env::var_os("PATH")),
    );
    for (key, value) in vars {
        let (Ok(key), Ok(value)) = (key.into_string(), value.into_string()) else {
            continue;
        };
        if key == "PATH" {
            command.env.insert(key, value);
        } else {
            // An agent's CLI has its own.
            command.env.entry(key).or_insert(value);
        }
    }
}

impl Shell {
    /// The Terminal tab on the selected session's latest terminal, or a new
    /// shell in its directory when it has none (`012` US1). With no session,
    /// or its directory gone, the terminal that was active.
    pub(crate) fn show_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_center(CenterTab::Terminal, cx);
        let session = self
            .agents
            .read(cx)
            .selected()
            .map(|s| (s.info.id.clone(), s.info.workdir.dir().is_dir()));
        if let Some((session, has_dir)) = session {
            if let Some(id) = self.terminals.latest_of(&session) {
                self.select_terminal(id, window, cx);
                return;
            }
            if has_dir {
                self.new_terminal(window, cx);
                return;
            }
        }
        if self.terminals.tabs.is_empty() && !self.terminals.started_once {
            self.new_terminal(window, cx);
        } else if let Some(tab) = self.terminals.active_tab() {
            TerminalPane::focus_pane(&tab.pane.clone(), window, cx);
        }
    }

    /// The Terminal tab on the selected chat session's CLI, opened when it
    /// has none; only when asked, never by selecting the tab (`012` US1).
    pub(crate) fn show_session_cli(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open_session_cli(false, window, cx) {
            self.show_terminal(window, cx);
        }
    }

    pub(crate) fn new_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_center(CenterTab::Terminal, cx);
        self.terminals.started_once = true;
        let roots: Vec<PathBuf> = self
            .workspace
            .projects
            .iter()
            .map(|p| p.root.clone())
            .collect();
        let active_file = self.active_doc().and_then(|id| {
            self.editors
                .read(cx)
                .docs()
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.path.clone())
        });
        let settings = self
            .settings
            .resolve(roots.first().map(PathBuf::as_path))
            .terminal;
        let mut command = spawn_command(&settings, &roots, active_file.as_deref());
        command.shell = true;
        // In the selected session's directory (`012` US1).
        let session = self
            .agents
            .read(cx)
            .selected()
            .map(|s| (s.info.id.clone(), s.info.workdir.dir().to_path_buf()))
            .filter(|(_, dir)| dir.is_dir());
        let (opened_for, dir) = session.unzip();
        if dir.is_some() {
            command.cwd = dir;
        }
        if self.open_terminal_with(command, window, cx).is_some()
            && let Some(tab) = self.terminals.tabs.last_mut()
        {
            tab.opened_for = opened_for;
        }
    }

    /// The columns each half of a split of the active terminal would have,
    /// its padding counted.
    fn columns_of_half(&self, cx: &App) -> u16 {
        let Some(tab) = self.terminals.active_tab() else {
            return 0;
        };
        let pane = tab.pane.read(cx);
        let padding = size(theme::SPACE_18) * 2.;
        let half = (pane.grid.size.width + padding) / 2. - padding;
        (half / pane.cell.width).max(0.) as u16
    }

    /// The Chat tab's session split shows one session in each pane: its
    /// terminals do not split.
    pub(crate) fn can_split_terminal(&self, cx: &App) -> bool {
        let in_session_split = self.center == CenterTab::Chat && self.split.is_some();
        !in_session_split
            && self.terminals.active.is_some_and(|id| {
                self.terminals
                    .groups
                    .can_split(id, self.columns_of_half(cx))
            })
    }

    /// A new shell to the right of the active terminal, in the folder that
    /// one is in now (`071` US3).
    pub(crate) fn split_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_split_terminal(cx) {
            return;
        }
        let columns = self.columns_of_half(cx);
        let Some(source) = self.terminals.active_tab() else {
            return;
        };
        let source_id = source.id;
        let opened_for = source.opened_for.clone().or_else(|| source.session.clone());
        let dir = {
            let terminal = &source.pane.read(cx).terminal;
            folder_of(terminal.shell_pid())
                .or_else(|| terminal.start_folder().map(Path::to_path_buf))
        };
        let roots: Vec<PathBuf> = self
            .workspace
            .projects
            .iter()
            .map(|p| p.root.clone())
            .collect();
        let root = start_folder(&roots, dir.as_deref());
        let settings = self.settings.resolve(root.as_deref()).terminal;
        let mut command = spawn_command(&settings, &[], None);
        command.cwd = dir;
        command.shell = true;
        if self.open_terminal_with(command, window, cx).is_none() {
            return;
        }
        // Opened at the end like any other, then moved beside its source.
        let list = &mut self.terminals;
        let Some(mut tab) = list.tabs.pop() else {
            return;
        };
        tab.opened_for = opened_for;
        let id = tab.id;
        list.groups.close(id);
        list.groups.split(source_id, id, columns);
        let at = list.index(source_id).map_or(list.tabs.len(), |ix| ix + 1);
        list.tabs.insert(at, tab);
        list.show_chip(id);
        cx.notify();
    }

    pub(crate) fn focus_neighbour(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.terminals.neighbour(forward) {
            self.select_center(CenterTab::Terminal, cx);
            self.select_terminal(id, window, cx);
        }
    }

    /// A closed terminal had the focus: the one beside it gets it.
    pub(crate) fn focus_beside_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = &mut self.terminals;
        let had_focus = |closed: &mut (FocusHandle, TerminalId)| closed.0.is_focused(window);
        if let Some((_, id)) = list.beside_closed.take_if(had_focus)
            && let Some(ix) = self.terminals.index(id)
        {
            let pane = self.terminals.tabs[ix].pane.clone();
            TerminalPane::focus_pane(&pane, window, cx);
        }
    }

    /// The widths follow the pointer; each side keeps room for the least
    /// columns, and its padding.
    fn drag_divider(
        &mut self,
        event: &DragMoveEvent<DividerDrag>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.terminals.active_tab() else {
            return;
        };
        let (id, cell) = (tab.id, tab.pane.read(cx).cell.width);
        let width = event.bounds.size.width;
        let at = (event.event.position.x - event.bounds.left()) / width;
        let least = cell * f32::from(MIN_COLUMNS) + size(theme::SPACE_18) * 2.;
        let divider = event.drag(cx).0;
        self.terminals.groups.drag(id, divider, at, least / width);
        cx.notify();
    }

    /// Tells the panes what they need of the window: where links are looked
    /// for, and whether they can be split.
    pub(crate) fn sync_terminal_panes(&self, cx: &mut Context<Self>) {
        let projects = &self.workspace.projects;
        let can_split = self.can_split_terminal(cx);
        for tab in &self.terminals.tabs {
            tab.pane.update(cx, |pane, _| {
                pane.can_split = can_split && Some(tab.id) == self.terminals.active;
                if !pane.folders.iter().eq(projects.iter().map(|p| &p.root)) {
                    pane.folders = projects.iter().map(|p| p.root.clone()).collect();
                }
            });
        }
    }

    /// The Explorer's Open in Integrated Terminal: a new terminal starting
    /// in `dir`.
    pub(crate) fn new_terminal_in(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let roots: Vec<PathBuf> = self
            .workspace
            .projects
            .iter()
            .map(|p| p.root.clone())
            .collect();
        let root = start_folder(&roots, Some(&dir));
        let settings = self.settings.resolve(root.as_deref()).terminal;
        let mut command = spawn_command(&settings, &[], None);
        command.cwd = Some(dir);
        command.shell = true;
        self.open_terminal_with(command, window, cx);
    }

    /// Opens a terminal tab running `command` and shows it; `None` when the
    /// program could not start (the user was told).
    pub(crate) fn open_terminal_with(
        &mut self,
        command: SpawnCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalPane>> {
        self.open_terminal_tab(command, Tab::Shell, window, cx)
    }

    /// A terminal for a task (`033` FR-008): its command run by the shell the
    /// folder's settings name, in its directory. Its tab stays open when it ends.
    pub(crate) fn open_task_terminal(
        &mut self,
        task: TaskTerminal,
        folder: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalPane>> {
        let settings = self.settings.resolve(Some(folder)).terminal;
        let mut spawn = spawn_command(&settings, &[], None);
        spawn.args.extend(["-c".to_string(), task.command]);
        spawn.cwd = Some(task.dir);
        spawn.env.extend(task.env);
        spawn.tap = task.tap;
        let kind = if task.behind { Tab::Behind } else { Tab::Task };
        self.open_terminal_tab(spawn, kind, window, cx)
    }

    /// A `[run]` command of a worktree config (`065` US2.3): a task
    /// terminal named "Run", with `env` over the login environment.
    pub(crate) fn open_run_terminal(
        &mut self,
        command: &str,
        folder: &Path,
        dir: PathBuf,
        env: &[(String, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalPane>> {
        let settings = self.settings.resolve(Some(folder)).terminal;
        let mut spawn = spawn_command(&settings, &[], None);
        spawn.args.extend(["-c".to_string(), command.to_string()]);
        spawn.cwd = Some(dir);
        spawn.env.extend(env.iter().cloned());
        let pane = self.open_terminal_tab(spawn, Tab::Task, window, cx)?;
        let id = pane.read(cx).terminal.id();
        if let Some(tab) = self.terminals.tabs.iter_mut().find(|t| t.id == id) {
            tab.label = "Run".into();
            tab.fixed_label = true;
        }
        Some(pane)
    }

    fn open_terminal_tab(
        &mut self,
        command: SpawnCommand,
        kind: Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalPane>> {
        // Nothing moves under the user for a task that starts by itself.
        let show = kind != Tab::Behind;
        if show {
            self.select_center(CenterTab::Terminal, cx);
        }
        self.terminals.started_once = true;
        let mut command = command;
        add_command_environment(&mut command, window);
        let factory = self.terminals.factory.clone();
        let pane = match TerminalPane::start(&factory, command, window, cx) {
            Ok(pane) => pane,
            Err(e) => {
                crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx);
                cx.notify();
                return None;
            }
        };
        let font_size = f32::from(self.settings.resolve(None).terminal.font_size.px());
        pane.update(cx, |p, cx| p.set_font_size(font_size, cx));
        let (id, label, folder) = {
            let t = &pane.read(cx).terminal;
            let folder = t.start_folder().map(Path::to_path_buf);
            (t.id(), t.foreground().name, folder)
        };
        if kind == Tab::Shell {
            cx.observe(&pane, move |this, pane, cx| {
                // A shell that ended cleanly closes its terminal.
                if pane.read(cx).terminal.exit() == Some(ExitState::Code(0)) {
                    this.remove_terminal(id, cx);
                }
            })
            .detach();
        }
        cx.subscribe_in(&pane, window, |this, _, event, window, cx| match event {
            PaneEvent::Open(target) => this.open_link(target, window, cx),
            PaneEvent::Split => this.split_terminal(window, cx),
        })
        .detach();
        if show {
            TerminalPane::focus_pane(&pane, window, cx);
        }
        self.terminals.tabs.push(TerminalTab {
            pane: pane.clone(),
            id,
            label: label.into(),
            folder,
            busy: false,
            session: None,
            bound: false,
            opened_for: None,
            note: None,
            fixed_label: false,
        });
        self.terminals.groups.open(id);
        self.terminals.notice = None;
        if show || self.terminals.active.is_none() {
            self.terminals.activate(id);
            self.terminals.show_chip(id);
        }
        self.start_polling(window, cx);
        cx.notify();
        Some(pane)
    }

    pub(crate) fn select_terminal(
        &mut self,
        id: TerminalId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.terminals.index(id) {
            self.terminals.activate(id);
            self.terminals.show_chip(id);
            let pane = self.terminals.tabs[index].pane.clone();
            TerminalPane::focus_pane(&pane, window, cx);
            cx.notify();
        }
    }

    /// Closes a terminal, asking first when a program other than the shell
    /// is running in it.
    pub(crate) fn request_close_terminal(
        &mut self,
        id: TerminalId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.terminals.index(id).map(|i| &self.terminals.tabs[i]) else {
            return;
        };
        let fg = tab.pane.read(cx).terminal.foreground();
        let running = tab.pane.read(cx).terminal.exit().is_none() && !fg.is_shell;
        if !running {
            self.remove_terminal(id, cx);
            return;
        }
        let handle = cx.entity().downgrade();
        dialog::close_terminal(
            fg.name,
            std::rc::Rc::new(move |_, cx| {
                handle
                    .update(cx, |this, cx| this.remove_terminal(id, cx))
                    .ok();
            }),
            window,
            cx,
        );
    }

    pub(crate) fn remove_terminal(&mut self, id: TerminalId, cx: &mut Context<Self>) {
        let Some(index) = self.terminals.index(id) else {
            return;
        };
        let tab = self.terminals.tabs.remove(index);
        self.terminals.recent.retain(|t| *t != id);
        // Closing a session's CLI gives the session back to the chat.
        if tab.bound
            && let Some(session) = tab.session
        {
            self.agents.update(cx, |a, cx| a.release_cli(&session, cx));
        }
        self.task_terminal_closed(id.0, cx);
        let grouped = self.terminals.groups.neighbour(id, true).is_some();
        let next = self.terminals.groups.close(id);
        if self.terminals.active == Some(id) {
            self.terminals.active = next;
            if let Some(next) = next.filter(|_| grouped) {
                let closed = tab.pane.read(cx).focus.clone();
                self.terminals.beside_closed = Some((closed, next));
            }
        }
        if self.terminals.tabs.is_empty() {
            self.terminals.poll = None;
        }
        cx.notify();
    }

    /// Terminals with a program other than the shell in the foreground.
    pub(crate) fn busy_terminals(&self, cx: &App) -> usize {
        self.terminals
            .tabs
            .iter()
            .filter(|t| {
                let term = &t.pane.read(cx).terminal;
                term.exit().is_none() && !term.foreground().is_shell
            })
            .count()
    }

    fn start_polling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.terminals.poll.is_some() {
            return;
        }
        self.terminals.poll = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(pids) = this.update(cx, |this, cx| {
                    this.refresh_terminal_labels(cx);
                    let tabs = this.terminals.tabs.iter();
                    tabs.map(|t| (t.id, t.pane.read(cx).terminal.shell_pid()))
                        .collect::<Vec<_>>()
                }) else {
                    break;
                };
                // Looks at the disk, which may be slow.
                let folders = cx
                    .background_executor()
                    .spawn(async move {
                        pids.into_iter()
                            .filter_map(|(id, pid)| Some((id, folder_of(pid)?)))
                            .collect::<Vec<_>>()
                    })
                    .await;
                if this
                    .update(cx, |this, cx| this.set_terminal_folders(folders, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn set_terminal_folders(
        &mut self,
        folders: Vec<(TerminalId, PathBuf)>,
        cx: &mut Context<Self>,
    ) {
        for (id, folder) in folders {
            if let Some(ix) = self.terminals.index(id)
                && self.terminals.tabs[ix].folder.as_ref() != Some(&folder)
            {
                self.terminals.tabs[ix].folder = Some(folder);
                cx.notify();
            }
        }
    }

    fn close_terminal_tabs_menu(&mut self, cx: &mut Context<Self>) {
        self.terminals.tabs_menu = None;
        cx.notify();
    }

    /// The menu a right-click on the tabs opens: the other sides they can
    /// move to, with VS Code's labels.
    pub(crate) fn render_terminal_tabs_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.terminals.tabs_menu?;
        let now = self.settings.resolve(None).terminal.tabs_location;
        let mut list = div()
            .id("terminal-tabs-menu")
            .w(size(theme::TAB_MENU_WIDTH))
            .py(size(theme::SPACE_4))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_POPOVER))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .text_size(theme::text(theme::TEXT_BASE));
        for (location, value, label) in [
            (TabsLocation::Left, "left", "Move Tabs Left"),
            (TabsLocation::Right, "right", "Move Tabs Right"),
            (TabsLocation::Top, "top", "Move Tabs Top"),
            (TabsLocation::Bottom, "bottom", "Move Tabs Bottom"),
        ] {
            if location == now {
                continue;
            }
            list = list.child(
                menu_item(format!("terminal-tabs-{value}"), label.into(), false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.close_terminal_tabs_menu(cx);
                        let key = "terminal.tabs_location";
                        if this.write_user_setting(key, "Move Tabs", value.into(), window, cx) {
                            // The bar may scroll the other way now.
                            this.terminals.bar_scroll.set_offset(point(px(0.), px(0.)));
                            if let Some(id) = this.terminals.active {
                                this.terminals.show_chip(id);
                            }
                        }
                    }))
                    .test_support(),
            );
        }
        let menu =
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("terminal-tabs-menu-backdrop")
                        .absolute()
                        .inset_0()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.close_terminal_tabs_menu(cx)
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| this.close_terminal_tabs_menu(cx)),
                        )
                        .test_support(),
                )
                .child(deferred(anchored().position(at).child(list.test_support())));
        Some(menu.into_any_element())
    }

    pub(crate) fn refresh_terminal_labels(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        for tab in &mut self.terminals.tabs {
            let fg = tab.pane.read(cx).terminal.foreground();
            let label: SharedString = if tab.fixed_label {
                tab.label.clone()
            } else {
                fg.name.into()
            };
            let busy = !fg.is_shell;
            if tab.label != label || tab.busy != busy {
                tab.label = label;
                tab.busy = busy;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }
}

/// The Terminal tab: the bar, then the active terminal or the empty state.
/// `tabs` is the side the bar is on; left and right, it is a column.
/// `reopen` labels the button that opens the selected session's CLI.
pub fn render(
    list: &TerminalList,
    tabs: TabsLocation,
    reopen: Option<SharedString>,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let column = matches!(tabs, TabsLocation::Left | TabsLocation::Right);
    let mut chips = div()
        .id("terminal-chips")
        .min_w_0()
        .flex()
        .gap(size(theme::SPACE_8))
        .map(|c| match column {
            true => c.w_full().min_h_0().flex_col().overflow_y_scroll(),
            false => c.items_center().overflow_x_scroll(),
        })
        .track_scroll(&list.bar_scroll);
    let mut n = 0;
    for group in list.groups.groups() {
        // Chips of one split touch and share their borders.
        let mut joined = div()
            .flex()
            .flex_shrink_0()
            .when(column, |j| j.w_full().flex_col());
        let last = group.ids().len() - 1;
        for (place, id) in group.ids().iter().enumerate() {
            if let Some(tab) = list.tabs.iter().find(|t| t.id == *id) {
                let active = Some(tab.id) == list.active;
                let touches = (place > 0, place < last);
                joined = joined.child(tab_chip(tab, n, active, touches, column, cx));
                n += 1;
            }
        }
        chips = chips.child(joined);
    }

    let bar = div()
        .id("terminal-bar")
        .flex_shrink_0()
        .flex()
        .gap(size(theme::SPACE_8))
        .map(|bar| match column {
            true => bar
                .w(size(theme::TERMINAL_TABS_WIDTH))
                .h_full()
                .flex_col()
                .p(size(theme::SPACE_8))
                .overflow_hidden(),
            false => bar
                .h(theme::height(theme::TERMINAL_TAB_BAR_HEIGHT))
                .items_center()
                .px(size(theme::SPACE_16)),
        })
        .map(|bar| match tabs {
            TabsLocation::Left => bar.border_r_1(),
            TabsLocation::Right => bar.border_l_1(),
            TabsLocation::Top => bar.border_b_1(),
            TabsLocation::Bottom => bar.border_t_1(),
        })
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.terminals.tabs_menu = Some(event.position);
                cx.notify();
            }),
        )
        .border_color(color(theme::BORDER))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(chips)
        .child(div().flex_1())
        .children(
            list.active_tab()
                .and_then(|t| t.note.clone())
                .or_else(|| list.notice.clone())
                .map(|note| {
                    div()
                        .id("terminal-legend")
                        .flex_shrink_0()
                        .aria_label(note.clone())
                        .child(note)
                        .test_support()
                }),
        )
        .children(reopen.map(|label| {
            chip()
                .id("terminal-reopen")
                .aria_label(label.clone())
                .flex_shrink_0()
                .cursor_pointer()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(label)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.show_session_cli(window, cx)
                    }),
                )
                .test_support()
        }))
        .child(
            div()
                .id("terminal-new")
                .cursor_pointer()
                .child("+")
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.new_terminal(window, cx)),
                )
                .test_support(),
        )
        .test_support();

    let group = list.active.and_then(|id| list.groups.group_of(id));
    let body: AnyElement =
        match group {
            Some(group) => panes(list, group, cx),
            None => div()
                .id("terminal-empty")
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(size(theme::SPACE_12))
                .text_color(color(theme::MUTED))
                .child("No terminal")
                .child(
                    chip()
                        .id("terminal-empty-new")
                        .cursor_pointer()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child("New terminal")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.new_terminal(window, cx)
                        }))
                        .test_support(),
                )
                .test_support()
                .into_any_element(),
        };

    div()
        .id("terminal-view")
        .flex_1()
        .min_h_0()
        .flex()
        .map(|view| match tabs {
            TabsLocation::Left => view.flex_row(),
            TabsLocation::Right => view.flex_row_reverse(),
            TabsLocation::Top => view.flex_col(),
            TabsLocation::Bottom => view.flex_col_reverse(),
        })
        .child(bar)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .child(body),
        )
        .test_support()
}

/// The chip of terminal number `n`. `joined`: another chip touches it before
/// it, after it; chips are one under the other in a `column`.
fn tab_chip(
    tab: &TerminalTab,
    n: usize,
    active: bool,
    joined: (bool, bool),
    column: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let id = tab.id;
    let group: SharedString = format!("terminal-chip-group-{n}").into();
    let paths = tab.paths(cx);
    chip()
        .id(ElementId::Name(format!("terminal-chip-{n}").into()))
        .group(group.clone())
        .cursor_pointer()
        .map(|c| match column {
            true => c
                .w_full()
                .when(joined.0, |c| c.rounded_t_none().mt(px(-1.)))
                .when(joined.1, |c| c.rounded_b_none()),
            false => c
                .when(joined.0, |c| c.rounded_l_none().ml(px(-1.)))
                .when(joined.1, |c| c.rounded_r_none()),
        })
        .when(active, |c| {
            c.border_color(color(theme::PRIMARY))
                .text_color(color(theme::FOREGROUND_BRIGHT))
        })
        .on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select_terminal(id, window, cx)
            }),
        )
        .tooltip(move |window, cx| Tooltip::new(paths.clone()).build(window, cx))
        .child(div().flex_shrink_0().child(tab.label.clone()))
        .children(tab.folder_name().map(|name| {
            div()
                .id(ElementId::Name(format!("terminal-chip-folder-{n}").into()))
                .min_w_0()
                .truncate()
                .map(|f| match column {
                    true => f.flex_1(),
                    false => f.max_w(size(theme::TERMINAL_CHIP_FOLDER_WIDTH)),
                })
                .text_color(color(theme::MUTED))
                .child(name)
                .test_support()
        }))
        .child(
            div()
                .id(ElementId::Name(format!("terminal-chip-close-{n}").into()))
                .opacity(0.)
                .group_hover(group, |s| s.opacity(1.))
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.request_close_terminal(id, window, cx)
                }))
                .test_support(),
        )
        .test_support()
}

/// Divider number `.0` of the active group is dragged.
struct DividerDrag(usize);

/// The terminals of `group` side by side.
fn panes(list: &TerminalList, group: &Group, cx: &mut Context<Shell>) -> AnyElement {
    let mut row = div()
        .id("terminal-panes")
        .flex_1()
        .min_h_0()
        .flex()
        .font_family(Fonts::mono(cx))
        .text_size(theme::code(theme::TEXT_BASE))
        .line_height(theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE))
        .on_drag_move(cx.listener(Shell::drag_divider));
    if group.ids().len() > 1 {
        row = row.key_context("TerminalSplit");
    }
    for (n, (id, share)) in group.ids().iter().zip(group.shares()).enumerate() {
        let Some(tab) = list.tabs.iter().find(|t| t.id == *id) else {
            continue;
        };
        let id = *id;
        let pane = div()
            .id(ElementId::Name(format!("terminal-pane-{n}").into()))
            .size_full()
            .overflow_hidden()
            .py(size(theme::SPACE_14))
            .px(size(theme::SPACE_18))
            // The pane takes the focus itself.
            .capture_any_mouse_down(cx.listener(move |this, _, _, cx| {
                if this.terminals.active != Some(id) {
                    this.terminals.activate(id);
                    cx.notify();
                }
            }))
            .child(tab.pane.clone())
            .test_support();
        // The divider lies over the left edge of the terminal after it.
        row = row.child(
            div()
                .relative()
                .h_full()
                .min_w_0()
                .w(relative(*share))
                .child(pane)
                .when(n > 0, |this| this.child(divider(n - 1, id, cx))),
        );
    }
    row.into_any_element()
}

/// The line between two terminals: dragged, it moves; a double click makes
/// all of the group equally wide.
fn divider(n: usize, id: TerminalId, cx: &mut Context<Shell>) -> impl IntoElement {
    resize_handle::<DividerDrag, crate::panels::NoGhost>(
        format!("terminal-divider-{n}"),
        Axis::Horizontal,
    )
    .on_drag(DividerDrag(n), |_, _, _, cx| {
        cx.new(|_| crate::panels::NoGhost)
    })
    .on_double_click(cx.listener(move |this, _, _, cx| {
        this.terminals.groups.even(id);
        cx.notify();
    }))
}

/// What a new terminal runs: the user's setting is read here, per terminal,
/// so a change applies to the terminals opened after it and no other.
pub(crate) fn spawn_command(
    settings: &coris_settings::TerminalSettings,
    roots: &[PathBuf],
    active_file: Option<&Path>,
) -> SpawnCommand {
    let (program, args) = resolve_shell(
        settings.shell.as_deref(),
        &settings.args,
        &ShellProbe::system(),
    );
    SpawnCommand {
        program: Some(program.to_string_lossy().into_owned()),
        args,
        cwd: start_folder(roots, active_file),
        ..SpawnCommand::default()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::{Duration, Instant};

    use gpui_kit::{
        ClipboardItem, Entity, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext,
        WindowHandle, point,
    };

    use super::*;
    use crate::edit_commands::tests::{act, can, press, run};
    use crate::files::tests::{Opened, open_proj, right_click, write};
    use crate::git_panel::tests::{click, present, with};
    use crate::terminal_view::{Copy, Paste, program_factory};
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;

    pub(crate) fn start(cx: &mut TestAppContext) -> Opened {
        open_proj(cx, |proj| write(proj, "main.rs", "fn main() {}\n"))
    }

    pub(crate) fn use_program(
        cx: &mut TestAppContext,
        o: &Opened,
        program: &'static str,
        args: &'static [&'static str],
    ) {
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.terminals.factory = program_factory(program, args)
            })
        });
    }

    pub(crate) fn pane(cx: &mut TestAppContext, o: &Opened) -> Entity<TerminalPane> {
        cx.update(|cx| {
            o.shell
                .read(cx)
                .terminals
                .active_tab()
                .unwrap()
                .pane
                .clone()
        })
    }

    pub(crate) fn tab_count(cx: &mut TestAppContext, o: &Opened) -> usize {
        cx.update(|cx| o.shell.read(cx).terminals.tabs.len())
    }

    /// Polls (with the real threads running) until `cond` holds.
    pub(crate) fn wait_until(
        cx: &mut TestAppContext,
        what: &str,
        cond: impl Fn(&mut TestAppContext) -> bool,
    ) {
        assert!(poll(cx, cond), "timed out waiting for {what}");
    }

    /// Whether `cond` held in time. Only a failure waits this long: a busy
    /// CI machine needs seconds to start a shell and turn the test's clock.
    fn poll(cx: &mut TestAppContext, cond: impl Fn(&mut TestAppContext) -> bool) -> bool {
        let start = Instant::now();
        loop {
            cx.run_until_parked();
            if cond(cx) {
                return true;
            }
            if start.elapsed() >= Duration::from_secs(20) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
            // The pane waits a few milliseconds before it repaints.
            cx.executor().advance_clock(Duration::from_millis(10));
        }
    }

    pub(crate) fn screen_text(cx: &mut TestAppContext, pane: &Entity<TerminalPane>) -> String {
        cx.update(|cx| pane.read(cx).terminal.screen().text())
    }

    pub(crate) fn wait_text(cx: &mut TestAppContext, pane: &Entity<TerminalPane>, needle: &str) {
        let found = poll(cx, |cx| screen_text(cx, pane).contains(needle));
        assert!(
            found,
            "timed out waiting for {needle:?} in {:?}",
            screen_text(cx, pane)
        );
    }

    /// What the close mark does; the mark itself shows only on hover.
    pub(crate) fn close_chip(cx: &mut TestAppContext, o: &Opened, n: usize) {
        let id = cx.update(|cx| o.shell.read(cx).terminals.tabs[n].id);
        let shell = o.shell.clone();
        cx.update_window(o.window.into(), |_, window, cx| {
            shell.update(cx, |s, cx| s.request_close_terminal(id, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    }

    pub(crate) fn open_terminal(cx: &mut TestAppContext, window: WindowHandle<Root>) {
        click(cx, window, "center-tab-Terminal");
    }

    fn roots() -> Vec<PathBuf> {
        vec![
            PathBuf::from("/w/api"),
            PathBuf::from("/w/web"),
            PathBuf::from("/w/web/sub"),
        ]
    }

    #[test]
    fn the_configured_shell_and_args_are_used_for_the_next_terminal() {
        let mut settings = coris_settings::TerminalSettings::default();
        let first = spawn_command(&settings, &roots(), None);
        assert!(first.program.is_some());
        assert_eq!(first.args, vec!["-l".to_string()]);
        settings.shell = Some("/bin/sh".into());
        settings.args = vec!["-i".into()];
        let next = spawn_command(&settings, &roots(), None);
        assert_eq!(next.program.as_deref(), Some("/bin/sh"));
        assert_eq!(next.args, vec!["-i".to_string()]);
    }

    #[test]
    fn a_new_terminal_starts_in_the_folder_of_the_active_file() {
        let file = PathBuf::from("/w/web/src/a.rs");
        assert_eq!(start_folder(&roots(), Some(&file)), Some("/w/web".into()));
    }

    #[test]
    fn the_longest_matching_folder_wins() {
        let file = PathBuf::from("/w/web/sub/a.rs");
        assert_eq!(
            start_folder(&roots(), Some(&file)),
            Some("/w/web/sub".into())
        );
    }

    #[test]
    fn without_a_file_or_a_match_it_is_the_first_folder() {
        assert_eq!(start_folder(&roots(), None), Some("/w/api".into()));
        let outside = PathBuf::from("/tmp/x.rs");
        assert_eq!(
            start_folder(&roots(), Some(&outside)),
            Some("/w/api".into())
        );
        assert_eq!(start_folder(&[], None), None);
    }

    #[gpui_kit::test]
    fn selecting_the_tab_starts_one_terminal_and_nothing_starts_before(cx: &mut TestAppContext) {
        let o = start(cx);
        assert_eq!(tab_count(cx, &o), 0, "opening a folder starts no terminal");
        open_terminal(cx, o.window);
        assert_eq!(tab_count(cx, &o), 1);
        let p = pane(cx, &o);
        with(cx, o.window, |window, cx| {
            assert!(window.try_find("terminal-chip-0").is_some());
            assert!(window.try_find("terminal-grid").is_some());
            assert!(
                p.read(cx).focus.is_focused(window),
                "the new terminal has focus"
            );
        });
    }

    #[gpui_kit::test]
    fn a_new_terminal_starts_in_the_workspace_folder(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(cx, &o, "/bin/sh", &["-c", "pwd; exec cat"]);
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        let proj = o.proj();
        let name = proj.file_name().unwrap().to_string_lossy().into_owned();
        wait_text(cx, &p, &name);
    }

    #[gpui_kit::test]
    fn open_in_integrated_terminal_starts_in_the_explorer_folder(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| write(proj, "nested-dir/main.rs", ""));
        use_program(cx, &o, "/bin/sh", &["-c", "pwd; exec cat"]);
        crate::files::tests::right_click(cx, o.window, "files-row-proj-nested-dir");
        click(cx, o.window, "files-menu-terminal");
        assert_eq!(tab_count(cx, &o), 1);
        let p = pane(cx, &o);
        wait_text(cx, &p, "nested-dir");
    }

    #[gpui_kit::test]
    fn open_in_integrated_terminal_starts_in_the_workspace_folder(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| write(proj, "main.rs", ""));
        use_program(cx, &o, "/bin/sh", &["-c", "pwd; exec cat"]);
        crate::files::tests::right_click(cx, o.window, "files-root-proj");
        click(cx, o.window, "files-menu-terminal");
        assert_eq!(tab_count(cx, &o), 1);
        let p = pane(cx, &o);
        wait_text(cx, &p, "proj");
    }

    #[gpui_kit::test]
    fn typed_text_and_keys_reach_the_program(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        cx.simulate_keystrokes(o.window.into(), "a b");
        wait_text(cx, &p, "ab");
        cx.simulate_keystrokes(o.window.into(), "up");
        wait_text(cx, &p, "ab^[[A");
        // Ctrl C reaches the program as a key, not as a Coris shortcut.
        cx.simulate_keystrokes(o.window.into(), "ctrl-c");
        let p2 = p.clone();
        wait_until(cx, "cat to end", move |cx| {
            cx.update(|cx| p2.read(cx).terminal.exit().is_some())
        });
        assert!(cx.update(|cx| p.read(cx).exit_line()).is_some());
    }

    #[gpui_kit::test]
    fn the_scroll_keys_scroll_the_history(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(cx, &o, "/bin/sh", &["-c", "seq 1 200; exec cat"]);
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        wait_text(cx, &p, "200");
        let [page_up, _, top, bottom] = crate::terminal_view::SCROLL_KEYS;
        let scrolled =
            |cx: &mut TestAppContext| cx.update(|cx| p.read(cx).terminal.scrolled_back());
        cx.simulate_keystrokes(o.window.into(), page_up);
        assert!(scrolled(cx));
        cx.simulate_keystrokes(o.window.into(), bottom);
        assert!(!scrolled(cx));
        cx.simulate_keystrokes(o.window.into(), top);
        assert!(scrolled(cx));
    }

    /// `067`: Clear by its key and from the right-click menu.
    #[gpui_kit::test]
    fn the_key_and_the_menu_clear_the_terminal(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(
            cx,
            &o,
            "/bin/sh",
            &["-c", "seq 1 200; printf 'ask> '; exec cat"],
        );
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        wait_text(cx, &p, "ask>");
        cx.simulate_keystrokes(o.window.into(), crate::terminal_view::CLEAR_KEY);
        assert_eq!(screen_text(cx, &p).trim(), "ask>");

        right_click(cx, o.window, "terminal-grid");
        assert!(present(cx, o.window, "terminal-menu"));
        cx.simulate_keystrokes(o.window.into(), "escape");
        assert!(!present(cx, o.window, "terminal-menu"));

        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("one\ntwo\n".into())));
        right_click(cx, o.window, "terminal-grid");
        click(cx, o.window, "terminal-menu-paste");
        assert!(!present(cx, o.window, "terminal-menu"));
        wait_text(cx, &p, "two");
        right_click(cx, o.window, "terminal-grid");
        click(cx, o.window, "terminal-menu-clear");
        assert!(!screen_text(cx, &p).contains("one"));
    }

    /// A program that reads the mouse gets the right button itself.
    #[gpui_kit::test]
    fn a_program_with_the_mouse_keeps_the_right_click(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(
            cx,
            &o,
            "/bin/sh",
            &["-c", "printf '\\033[?1000h\\033[?1006h'; exec cat -v"],
        );
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        let p2 = p.clone();
        wait_until(cx, "mouse reporting", move |cx| {
            cx.update(|cx| p2.read(cx).terminal.modes().mouse != coris_terminal::MouseMode::Off)
        });
        right_click(cx, o.window, "terminal-grid");
        assert!(!present(cx, o.window, "terminal-menu"));
    }

    #[gpui_kit::test]
    fn a_full_screen_program_gets_the_scroll_keys(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(
            cx,
            &o,
            "/bin/sh",
            &["-c", "printf '\\033[?1049h'; exec cat"],
        );
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        let p2 = p.clone();
        wait_until(cx, "the alternate screen", move |cx| {
            cx.update(|cx| p2.read(cx).terminal.modes().alt_screen)
        });
        cx.simulate_keystrokes(o.window.into(), crate::terminal_view::SCROLL_KEYS[0]);
        wait_text(cx, &p, "^[[5");
    }

    #[gpui_kit::test]
    fn tab_reaches_the_program_and_keeps_focus(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        cx.simulate_keystrokes(o.window.into(), "a tab b shift-tab c");
        wait_text(cx, &p, "c");
        let text = screen_text(cx, &p);
        assert!(!text.contains("abc"), "tab reached the program: {text:?}");
        with(cx, o.window, |window, cx| {
            assert!(
                p.read(cx).focus.is_focused(window),
                "focus stays in the terminal"
            );
        });
    }

    #[gpui_kit::test]
    fn plus_adds_chips_and_a_chip_switches_terminals(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        click(cx, o.window, "terminal-new");
        click(cx, o.window, "terminal-new");
        assert_eq!(tab_count(cx, &o), 3);
        let ids: Vec<_> = cx.update(|cx| {
            o.shell
                .read(cx)
                .terminals
                .tabs
                .iter()
                .map(|t| t.id)
                .collect()
        });
        assert_eq!(
            cx.update(|cx| o.shell.read(cx).terminals.active),
            Some(ids[2])
        );
        click(cx, o.window, "terminal-chip-0");
        assert_eq!(
            cx.update(|cx| o.shell.read(cx).terminals.active),
            Some(ids[0])
        );
        // Output goes to the terminal it was typed in, and the others keep theirs.
        cx.simulate_keystrokes(o.window.into(), "x");
        let first = pane(cx, &o);
        wait_text(cx, &first, "x");
        click(cx, o.window, "terminal-chip-1");
        let second = pane(cx, &o);
        assert!(!screen_text(cx, &second).contains('x'));
        assert!(screen_text(cx, &first).contains('x'));
    }

    #[gpui_kit::test]
    fn terminals_keep_running_while_another_tab_is_shown(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        click(cx, o.window, "center-tab-Chat");
        assert!(!present(cx, o.window, "terminal-view"));
        p.update(cx, |p, _| p.terminal.text("later\r"));
        wait_text(cx, &p, "later");
        open_terminal(cx, o.window);
        assert_eq!(tab_count(cx, &o), 1, "returning starts no second terminal");
    }

    #[gpui_kit::test]
    fn closing_an_idle_terminal_asks_nothing_and_the_last_close_shows_the_empty_state(
        cx: &mut TestAppContext,
    ) {
        let o = start(cx);
        open_terminal(cx, o.window);
        click(cx, o.window, "terminal-new");
        close_chip(cx, &o, 1);
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(tab_count(cx, &o), 1);
        close_chip(cx, &o, 0);
        assert_eq!(tab_count(cx, &o), 0);
        assert!(present(cx, o.window, "terminal-empty"));

        // Selecting the tab again starts nothing; the button does.
        click(cx, o.window, "center-tab-Chat");
        open_terminal(cx, o.window);
        assert_eq!(tab_count(cx, &o), 0);
        click(cx, o.window, "terminal-empty-new");
        assert_eq!(tab_count(cx, &o), 1);
        assert!(!present(cx, o.window, "terminal-empty"));
    }

    /// A terminal with a program other than the shell running in it.
    fn start_busy(cx: &mut TestAppContext, o: &Opened) -> Entity<TerminalPane> {
        // An interactive sh has job control, so `sleep` becomes the foreground.
        use_program(cx, o, "/bin/sh", &["-i"]);
        open_terminal(cx, o.window);
        if present(cx, o.window, "terminal-empty") {
            click(cx, o.window, "terminal-empty-new");
        }
        let p = pane(cx, o);
        p.update(cx, |p, _| p.terminal.text("sleep 5\r"));
        let p2 = p.clone();
        wait_until(cx, "sleep in the foreground", move |cx| {
            cx.update(|cx| !p2.read(cx).terminal.foreground().is_shell)
        });
        p
    }

    #[gpui_kit::test]
    fn a_running_program_asks_before_its_terminal_closes(cx: &mut TestAppContext) {
        let o = start(cx);
        start_busy(cx, &o);
        close_chip(cx, &o, 0);
        assert!(present(cx, o.window, "dialog"));
        assert_eq!(tab_count(cx, &o), 1);
        click(cx, o.window, "dialog-cancel");
        assert_eq!(tab_count(cx, &o), 1);
        close_chip(cx, &o, 0);
        click(cx, o.window, "dialog-confirm");
        assert_eq!(tab_count(cx, &o), 0);
    }

    #[gpui_kit::test]
    fn the_chip_names_the_foreground_program(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(cx, &o, "/bin/sh", &["-i"]);
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        p.update(cx, |p, _| p.terminal.text("sleep 5\r"));
        let shell = o.shell.clone();
        wait_until(cx, "label", move |cx| {
            cx.update(|cx| shell.update(cx, |s, cx| s.refresh_terminal_labels(cx)));
            cx.update(|cx| shell.read(cx).terminals.tabs[0].label == "sleep")
        });
        assert!(cx.update(|cx| o.shell.read(cx).terminals.tabs[0].busy));
    }

    #[gpui_kit::test]
    fn the_chip_names_the_folder_and_its_tooltip_the_full_paths(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| write(proj, "nested-dir/main.rs", ""));
        use_program(
            cx,
            &o,
            "/bin/sh",
            &["-c", "read x; cd nested-dir; exec cat"],
        );
        open_terminal(cx, o.window);
        let tab = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let tab = o.shell.read(cx).terminals.active_tab().unwrap();
                (tab.folder_name().unwrap(), tab.paths(cx))
            })
        };
        assert!(present(cx, o.window, "terminal-chip-folder-0"));
        let (name, paths) = tab(cx);
        assert_eq!(name, "proj");
        assert_eq!(paths, format!("/bin/sh\n{}", o.proj().display()));
        // It follows the shell to another folder.
        cx.simulate_keystrokes(o.window.into(), "enter");
        wait_until(cx, "the new folder", |cx| tab(cx).0 == "nested-dir");
        assert!(tab(cx).1.ends_with("proj/nested-dir"));
    }

    #[gpui_kit::test]
    fn the_tabs_move_to_each_side_and_stay_there(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        click(cx, o.window, "terminal-new");
        let bounds = |cx: &mut TestAppContext, id: &'static str| {
            with(cx, o.window, |w, _| w.find(id).bounds())
        };
        let view = bounds(cx, "terminal-view");
        // The side they are on is not offered.
        right_click(cx, o.window, "terminal-chip-0");
        assert!(!present(cx, o.window, "terminal-tabs-top"));
        click(cx, o.window, "terminal-tabs-menu-backdrop");
        assert!(!present(cx, o.window, "terminal-tabs-menu"));

        for (item, location) in [
            ("terminal-tabs-left", TabsLocation::Left),
            ("terminal-tabs-right", TabsLocation::Right),
            ("terminal-tabs-bottom", TabsLocation::Bottom),
            ("terminal-tabs-top", TabsLocation::Top),
        ] {
            right_click(cx, o.window, "terminal-chip-0");
            click(cx, o.window, item);
            assert!(!present(cx, o.window, "terminal-tabs-menu"));
            let saved = cx.update(|cx| {
                let settings = &o.shell.read(cx).settings;
                settings.resolve(None).terminal.tabs_location
            });
            assert_eq!(saved, location);

            let (bar, panes) = (bounds(cx, "terminal-bar"), bounds(cx, "terminal-pane-0"));
            let (first, second) = (bounds(cx, "terminal-chip-0"), bounds(cx, "terminal-chip-1"));
            match location {
                TabsLocation::Left => assert_eq!(bar.right(), panes.left()),
                TabsLocation::Right => assert_eq!(panes.right(), bar.left()),
                TabsLocation::Top => assert_eq!(bar.bottom(), panes.top()),
                TabsLocation::Bottom => assert_eq!(panes.bottom(), bar.top()),
            }
            // The terminal takes all the bar leaves.
            if matches!(location, TabsLocation::Left | TabsLocation::Right) {
                assert_eq!(panes.size.height, view.size.height);
                assert_eq!(panes.size.width + bar.size.width, view.size.width);
                assert!(second.top() >= first.bottom());
            } else {
                assert_eq!(panes.size.width, view.size.width);
                assert_eq!(panes.size.height + bar.size.height, view.size.height);
                assert!(second.left() >= first.right());
            }
            click(cx, o.window, "terminal-chip-0");
            let active = cx.update(|cx| {
                let list = &o.shell.read(cx).terminals;
                list.active == Some(list.tabs[0].id)
            });
            assert!(active);
        }
    }

    #[gpui_kit::test]
    fn quitting_asks_once_while_a_program_runs(cx: &mut TestAppContext) {
        let o = start(cx);
        // Nothing running: the window may close.
        open_terminal(cx, o.window);
        let shell = o.shell.clone();
        let may_close = cx
            .update_window(o.window.into(), |_, window, cx| {
                shell.update(cx, |s, cx| s.close_requested(window, cx))
            })
            .unwrap();
        assert!(may_close);
        close_chip(cx, &o, 0);

        start_busy(cx, &o);
        let shell = o.shell.clone();
        let may_close = cx
            .update_window(o.window.into(), |_, window, cx| {
                shell.update(cx, |s, cx| s.close_requested(window, cx))
            })
            .unwrap();
        assert!(!may_close);
        assert!(present(cx, o.window, "dialog"));
        click(cx, o.window, "dialog-cancel");
        assert_eq!(tab_count(cx, &o), 1);
    }

    #[gpui_kit::test]
    fn a_shell_that_ends_cleanly_closes_and_a_failing_one_stays(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(cx, &o, "/bin/sh", &["-c", "exit 0"]);
        open_terminal(cx, o.window);
        let shell = o.shell.clone();
        wait_until(cx, "the terminal to close", move |cx| {
            cx.update(|cx| shell.read(cx).terminals.tabs.is_empty())
        });

        use_program(cx, &o, "/bin/sh", &["-c", "exit 3"]);
        click(cx, o.window, "terminal-empty-new");
        let p = pane(cx, &o);
        let p2 = p.clone();
        wait_until(cx, "the exit line", move |cx| {
            cx.update(|cx| p2.read(cx).exit_line().is_some())
        });
        assert_eq!(
            cx.update(|cx| p.read(cx).exit_line()).as_deref(),
            Some("Process exited with code 3")
        );
        assert_eq!(tab_count(cx, &o), 1, "the chip and the output stay");
        with(cx, o.window, |window, _| {
            assert!(window.try_find("terminal-exit").is_some());
        });
    }

    #[gpui_kit::test]
    fn a_program_that_cannot_start_adds_no_chip(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(cx, &o, "/nonexistent/coris-shell", &[]);
        open_terminal(cx, o.window);
        assert_eq!(tab_count(cx, &o), 0);
        assert!(present(cx, o.window, "terminal-empty"));
    }

    #[gpui_kit::test]
    fn the_grid_fills_the_body_and_follows_the_window(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(cx, &o, "/bin/sh", &["-c", "read x; stty size; exec cat"]);
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        with(cx, o.window, |_, _| {});
        let size = cx.update(|cx| p.read(cx).terminal.size());
        assert!(size.cols > 80 && size.rows > 24, "{size:?}");
        let grid = cx.update(|cx| p.read(cx).grid);
        assert!(
            f32::from(size.cols) * (f32::from(size.cell_width) - 1.) <= f32::from(grid.size.width)
        );
        // The program is told the size it has now.
        p.update(cx, |p, _| p.terminal.text("\r"));
        wait_text(cx, &p, &format!("{} {}", size.rows, size.cols));
    }

    #[gpui_kit::test]
    fn the_cells_follow_terminal_font_size(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(cx, &o, "/bin/sh", &["-c", "exec cat"]);
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        with(cx, o.window, |_, _| {});
        let before = cx.update(|cx| p.read(cx).terminal.size());
        assert_eq!(before.cell_height, theme::LINE_HEIGHT_CODE as u16);
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.settings
                    .write(coris_settings::Scope::User, "terminal.font_size", 26.into())
                    .unwrap();
                s.apply_settings_change(cx);
            })
        });
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        // Twice the size: twice the rows' height, so about half the rows
        // and columns, and the program is told.
        let after = cx.update(|cx| p.read(cx).terminal.size());
        assert_eq!(after.cell_height, 2 * before.cell_height);
        assert!(after.cell_width > before.cell_width, "{after:?}");
        assert!(after.rows < before.rows && after.cols < before.cols);
        // A terminal opened now starts at the size too.
        click(cx, o.window, "terminal-new");
        with(cx, o.window, |_, _| {});
        let second = pane(cx, &o);
        let size = cx.update(|cx| second.read(cx).terminal.size());
        assert_eq!(size.cell_height, after.cell_height);
    }

    #[gpui_kit::test]
    fn paste_is_bracketed_when_asked_and_copy_takes_the_selection(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(cx, &o, "/bin/sh", &["-c", "printf '\\033[?2004h'; cat -v"]);
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        let p2 = p.clone();
        wait_until(cx, "bracketed paste mode", move |cx| {
            cx.update(|cx| p2.read(cx).terminal.modes().bracketed_paste)
        });
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("one\ntwo".into())));
        cx.dispatch_action(o.window.into(), Paste);
        wait_text(cx, &p, "[200~one");

        // Select the first row and copy it.
        p.update(cx, |p, _| {
            p.terminal.select_start(
                coris_terminal::Point { row: 0, col: 0 },
                coris_terminal::SelectKind::Line,
            );
            p.terminal
                .select_update(coris_terminal::Point { row: 0, col: 0 });
        });
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(String::new())));
        cx.dispatch_action(o.window.into(), Copy);
        let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert!(copied.is_some_and(|t| t.contains("^[[200~one")));
    }

    #[cfg(target_os = "macos")]
    #[gpui_kit::test]
    fn ctrl_r_reaches_a_focused_terminal(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        let released = cx.update(|cx| {
            cx.key_bindings().borrow().bindings().any(|b| {
                b.action().name().contains("NoAction")
                    && b.keystrokes().first().is_some_and(|k| {
                        let k = k.inner();
                        k.key == "r" && k.modifiers.control && !k.modifiers.platform
                    })
            })
        });
        assert!(released, "ctrl-r is released to the program");
    }

    #[cfg(not(target_os = "macos"))]
    #[gpui_kit::test]
    fn no_ctrl_letter_binding_reaches_a_focused_terminal(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        let bindings = cx.update(|cx| {
            cx.key_bindings()
                .borrow()
                .bindings()
                .map(|b| (b.keystrokes().to_vec(), b.action().name()))
                .collect::<Vec<_>>()
        });
        assert!(!bindings.is_empty());
        for key in KEYS_FOR_PROGRAMS {
            assert!(
                bindings.iter().any(|(k, a)| a.contains("NoAction")
                    && k.first()
                        .is_some_and(|k| k.unparse(gpui_kit::OperatingSystem::Linux) == *key)),
                "{key} is released to the program"
            );
        }
    }

    /// `coris` works in a terminal and for an agent, with nothing installed
    /// (`058` US7.1); only an agent's is marked as one.
    #[gpui_kit::test]
    fn terminals_and_agents_know_their_window(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let kept = seen.clone();
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                let cat = program_factory("cat", &[]);
                s.terminals.factory = std::rc::Rc::new(move |command, size, palette, notify| {
                    kept.borrow_mut().push(command.env.clone());
                    cat(command, size, palette, notify)
                });
            })
        });
        with(cx, o.window, |window, cx| {
            o.shell.update(cx, |s, cx| s.new_terminal(window, cx))
        });
        let id = gpui_kit::AnyWindowHandle::from(o.window)
            .window_id()
            .as_u64();
        let window = format!("{}-{id}", std::process::id());
        let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
        let folder = exe.parent().unwrap();
        let env = &seen.borrow()[0];
        assert_eq!(env["CORIS_EXE"], exe.to_str().unwrap());
        assert_eq!(env["CORIS_WINDOW"], window);
        assert_eq!(env["CORIS_AGENT"], "");
        let in_front = |path: &std::ffi::OsStr| std::env::split_paths(path).any(|p| p == folder);
        // Not set when Coris's own has the folder already.
        assert!(in_front(
            env.get("PATH")
                .map(Into::into)
                .unwrap_or(std::env::var_os("PATH").unwrap())
                .as_os_str()
        ));

        let agents = cx.update(|cx| o.shell.read(cx).agents.read(cx).env().to_vec());
        let get = |key: &str| agents.iter().find(|(k, _)| k == key).unwrap().1.clone();
        assert_eq!(get("CORIS_EXE"), exe);
        assert_eq!(get("CORIS_WINDOW"), *window);
        assert_eq!(get("CORIS_AGENT"), "1");
        assert!(in_front(&get("PATH")));
    }

    /// The active group's terminals, left to right, as numbers of `tabs`.
    fn group(cx: &mut TestAppContext, o: &Opened) -> Vec<usize> {
        cx.update(|cx| {
            let list = &o.shell.read(cx).terminals;
            let group = list.groups.group_of(list.active.unwrap()).unwrap();
            let ids = group.ids().iter();
            ids.map(|id| list.index(*id).unwrap()).collect()
        })
    }

    fn active(cx: &mut TestAppContext, o: &Opened) -> usize {
        cx.update(|cx| {
            let list = &o.shell.read(cx).terminals;
            list.index(list.active.unwrap()).unwrap()
        })
    }

    fn nth(cx: &mut TestAppContext, o: &Opened, n: usize) -> Entity<TerminalPane> {
        cx.update(|cx| o.shell.read(cx).terminals.tabs[n].pane.clone())
    }

    fn focused(cx: &mut TestAppContext, o: &Opened, n: usize) -> bool {
        let p = nth(cx, o, n);
        act(cx, o, |_, window, cx| p.read(cx).focus.is_focused(window))
    }

    fn cols(cx: &mut TestAppContext, o: &Opened) -> Vec<u16> {
        cx.update(|cx| {
            let tabs = &o.shell.read(cx).terminals.tabs;
            tabs.iter()
                .map(|t| t.pane.read(cx).terminal.size().cols)
                .collect()
        })
    }

    fn mouse(cx: &TestAppContext, o: &Opened) -> VisualTestContext {
        VisualTestContext::from_window(o.window.into(), cx)
    }

    fn can_split(cx: &mut TestAppContext, o: &Opened) -> bool {
        can(cx, o, &SplitTerminal)
    }

    #[gpui_kit::test]
    fn a_split_starts_where_the_first_one_is_and_takes_half(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(proj, "main.rs", "");
            write(proj, "nested/a.txt", "");
        });
        // The second one starts in `nested`, where this `cd` fails.
        use_program(cx, &o, "/bin/sh", &["-c", "cd nested; pwd; exec cat"]);
        open_terminal(cx, o.window);
        let first = pane(cx, &o);
        wait_text(cx, &first, "nested");
        let before = cols(cx, &o)[0];
        press(cx, &o, SPLIT_KEY);
        assert_eq!(group(cx, &o), [0, 1]);
        assert!(focused(cx, &o, 1) && !focused(cx, &o, 0));
        let second = nth(cx, &o, 1);
        wait_text(cx, &second, "proj/nested");
        let halves = cols(cx, &o);
        assert_eq!(halves[0], halves[1]);
        assert!(halves[0] < before / 2 && halves[0] > before / 2 - 6);

        // A third one halves the one it was split from only.
        press(cx, &o, "ctrl-%");
        let three = cols(cx, &o);
        assert_eq!(three[0], halves[0]);
        assert_eq!(three[1], three[2]);
        // The menu item and the right-click menu do the same.
        if !can_split(cx, &o) {
            click(cx, o.window, "terminal-chip-0");
        }
        run(cx, &o, SplitTerminal);
        assert_eq!(tab_count(cx, &o), 4);
        assert!(!can_split(cx, &o), "four is the limit");
        let at = cx.update(|cx| first.read(cx).grid.origin + point(px(30.), px(200.)));
        mouse(cx, &o).simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        mouse(cx, &o).simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        wait_until(cx, "the menu", |cx| present(cx, o.window, "terminal-menu"));
        click(cx, o.window, "terminal-menu-split");
        assert_eq!(tab_count(cx, &o), 4, "dimmed");
    }

    #[gpui_kit::test]
    fn the_right_click_menu_splits(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        right_click(cx, o.window, "terminal-grid");
        click(cx, o.window, "terminal-menu-split");
        assert_eq!(group(cx, &o), [0, 1]);
    }

    #[gpui_kit::test]
    fn a_click_the_keys_and_a_chip_move_the_focus(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        // Alone, its program gets the key.
        assert!(!can(cx, &o, &FocusNextTerminal));
        press(cx, &o, "alt-left");
        let p = pane(cx, &o);
        wait_text(cx, &p, "^[[1;3D");
        press(cx, &o, SPLIT_KEY);
        press(cx, &o, FOCUS_KEYS[0]);
        assert!(focused(cx, &o, 0));
        press(cx, &o, FOCUS_KEYS[0]);
        assert!(focused(cx, &o, 1), "wraps");
        press(cx, &o, FOCUS_KEYS[1]);
        assert_eq!(active(cx, &o), 0);
        let at = {
            let right = nth(cx, &o, 1);
            cx.update(|cx| right.read(cx).grid.center())
        };
        mouse(cx, &o).simulate_click(at, Modifiers::default());
        assert_eq!(active(cx, &o), 1);
        assert!(focused(cx, &o, 1));

        // Another group: its chip hides the split, one of its chips shows it.
        click(cx, o.window, "terminal-new");
        assert_eq!(group(cx, &o), [2]);
        assert!(!present(cx, o.window, "terminal-pane-1"));
        click(cx, o.window, "terminal-chip-0");
        assert!(present(cx, o.window, "terminal-pane-1"));
        assert!(focused(cx, &o, 0));
    }

    /// `071` US1.2: the key shows the link in a terminal without the focus.
    #[gpui_kit::test]
    fn a_link_shows_in_the_terminal_without_the_focus(cx: &mut TestAppContext) {
        let o = start(cx);
        use_program(cx, &o, "/bin/sh", &["-c", "echo main.rs; exec cat"]);
        open_terminal(cx, o.window);
        press(cx, &o, SPLIT_KEY);
        let left = nth(cx, &o, 0);
        wait_text(cx, &left, "main.rs");
        let at = cx.update(|cx| {
            let p = left.read(cx);
            p.grid.origin + point(p.cell.width * 1.5, p.cell.height * 0.5)
        });
        mouse(cx, &o).simulate_mouse_move(at, None, Modifiers::default());
        let key = cx.update(|cx| Modifiers::secondary_key(cx));
        mouse(cx, &o).simulate_modifiers_change(key);
        assert!(!focused(cx, &o, 0));
        wait_until(cx, "the link", |cx| {
            present(cx, o.window, "terminal-link-0")
        });
    }

    #[gpui_kit::test]
    fn the_one_beside_a_closed_terminal_takes_its_room_and_the_focus(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        let whole = cols(cx, &o)[0];
        for closed in [0, 1] {
            press(cx, &o, SPLIT_KEY);
            click(cx, o.window, &format!("terminal-chip-{closed}"));
            close_chip(cx, &o, closed);
            act(cx, &o, |_, _, cx| cx.notify());
            assert_eq!(tab_count(cx, &o), 1);
            assert_eq!(cols(cx, &o), [whole]);
            assert!(focused(cx, &o, 0), "closed {closed}");
        }
        // The same when the shell ends by itself: here `cat`, at Ctrl D.
        press(cx, &o, SPLIT_KEY);
        press(cx, &o, "ctrl-d");
        wait_until(cx, "the shell to end", |cx| tab_count(cx, &o) == 1);
        act(cx, &o, |_, _, cx| cx.notify());
        assert!(focused(cx, &o, 0));
    }

    #[gpui_kit::test]
    fn the_divider_moves_and_every_program_learns_its_size(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        press(cx, &o, SPLIT_KEY);
        let even = cols(cx, &o);
        let (from, bounds) = with(cx, o.window, |w, _| {
            let right = w.find("terminal-pane-1").bounds();
            let left = w.find("terminal-pane-0").bounds();
            (point(right.left(), right.center().y), left.union(&right))
        });
        let drag = |cx: &mut TestAppContext, x: Pixels| {
            let mut m = mouse(cx, &o);
            m.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
            for x in [from.x + px(5.), x] {
                m.simulate_mouse_move(point(x, from.y), MouseButton::Left, Modifiers::default());
            }
            m.simulate_mouse_up(point(x, from.y), MouseButton::Left, Modifiers::default());
            act(cx, &o, |_, _, cx| cx.notify());
        };
        drag(cx, from.x + px(100.));
        let moved = cols(cx, &o);
        assert!(moved[0] > even[0] && moved[1] < even[1], "{moved:?}");
        // A double click makes them equally wide again.
        with(cx, o.window, |w, cx| {
            w.render_frame(cx);
            let at = w.find("terminal-pane-1").bounds();
            let at = point(at.left(), at.center().y);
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
        act(cx, &o, |_, _, cx| cx.notify());
        assert_eq!(cols(cx, &o), even);
        // Far past the edge: the least width stays.
        drag(cx, bounds.right() + px(50.));
        assert!((MIN_COLUMNS..MIN_COLUMNS + 2).contains(&cols(cx, &o)[1]));
    }

    #[gpui_kit::test]
    fn a_narrow_window_shrinks_both_and_forbids_a_split(cx: &mut TestAppContext) {
        let o = start(cx);
        open_terminal(cx, o.window);
        press(cx, &o, SPLIT_KEY);
        let wide = cols(cx, &o);
        let smaller = gpui_kit::size(px(700.), px(600.));
        cx.simulate_window_resize(o.window.into(), smaller);
        cx.run_until_parked();
        act(cx, &o, |_, _, cx| cx.notify());
        let narrow = cols(cx, &o);
        assert!(narrow[0] < wide[0] && narrow[1] < wide[1]);
        assert_eq!(tab_count(cx, &o), 2);
        assert!(!can_split(cx, &o));
    }

    /// US3.6, 3.7 and the saved layout (FR-010).
    #[gpui_kit::test]
    fn splitting_a_task_opens_a_plain_shell_and_saves_nothing(cx: &mut TestAppContext) {
        let o = start(cx);
        let proj = o.proj();
        act(cx, &o, |s, window, cx| {
            let task = TaskTerminal {
                command: "cat".into(),
                dir: proj.clone(),
                env: Vec::new(),
                tap: None,
                behind: false,
            };
            s.open_task_terminal(task, &proj, window, cx);
        });
        let layout = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let s = o.shell.read(cx);
                let key = s.workspace.key().unwrap();
                format!("{:?}", s.state.load_layout(&key))
            })
        };
        let before = layout(cx);
        let session = coris_agent::SessionId("s1".into());
        act(cx, &o, |s, _, _| {
            s.terminals.tabs[0].session = Some(session.clone());
        });
        let task = nth(cx, &o, 0);
        press(cx, &o, SPLIT_KEY);
        cx.update(|cx| {
            let tabs = &o.shell.read(cx).terminals.tabs;
            assert_eq!(tabs[1].opened_for.as_ref(), Some(&session));
            assert!(tabs[1].session.is_none() && !tabs[1].bound);
            assert!(task.read(cx).terminal.exit().is_none());
        });
        assert_eq!(layout(cx), before);
        // The session's terminal is found again with its group.
        click(cx, o.window, "terminal-new");
        act(cx, &o, |s, window, cx| {
            let id = s.terminals.latest_of(&session).unwrap();
            s.select_terminal(id, window, cx);
        });
        assert_eq!(group(cx, &o), [0, 1]);
        assert!(focused(cx, &o, 1));
        // In a session split the panes show one session each.
        act(cx, &o, |s, _, cx| {
            s.select_center(CenterTab::Chat, cx);
            s.split_right(cx);
        });
        assert!(cx.update(|cx| o.shell.read(cx).split.is_some()));
        assert!(!can_split(cx, &o));
    }

    #[gpui_kit::test]
    fn quitting_counts_each_terminal_of_a_split(cx: &mut TestAppContext) {
        let o = start(cx);
        start_busy(cx, &o);
        press(cx, &o, SPLIT_KEY);
        let second = pane(cx, &o);
        second.update(cx, |p, _| p.terminal.text("sleep 5\r"));
        let shell = o.shell.clone();
        wait_until(cx, "two programs", move |cx| {
            cx.update(|cx| shell.read(cx).busy_terminals(cx)) == 2
        });
    }
}
