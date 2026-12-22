//! The terminals of a window (`specs/020-terminal`): the list on `Shell`, the
//! bar of chips, starting and closing, and the keys that belong to Coris
//! rather than to the program.

use std::path::{Path, PathBuf};
use std::time::Duration;

use coris_terminal::{ExitState, ShellProbe, SpawnCommand, TerminalId, resolve_shell};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, InteractiveElement as _, IntoElement,
    KeyBinding, NoAction, ParentElement as _, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, Window, actions, div,
};

use crate::terminal_view::{self, Factory, TerminalPane};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};
use crate::{CenterTab, Shell, dialog, editing};

actions!(terminals, [ShowTerminal, NewTerminal]);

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
    "ctrl-shift-f",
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
];

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(SHOW_KEY, ShowTerminal, Some(editing::CONTEXT)),
        KeyBinding::new(NEW_KEY, NewTerminal, Some(editing::CONTEXT)),
        // Tab completes in the shell; it does not move focus out (`037`).
        KeyBinding::new("tab", NoAction, Some(terminal_view::CONTEXT)),
        KeyBinding::new("shift-tab", NoAction, Some(terminal_view::CONTEXT)),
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

pub struct TerminalList {
    pub tabs: Vec<TerminalTab>,
    pub active: Option<TerminalId>,
    /// The terminals in the order they were last shown, the latest at the end.
    recent: Vec<TerminalId>,
    /// A terminal was started in this window; after the last one closes, only
    /// the user starts the next.
    pub started_once: bool,
    pub bar_scroll: ScrollHandle,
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
            active: None,
            recent: Vec::new(),
            started_once: false,
            bar_scroll: ScrollHandle::new(),
            poll: None,
            factory,
            notice: None,
        }
    }

    pub fn active_tab(&self) -> Option<&TerminalTab> {
        self.tabs.iter().find(|t| Some(t.id) == self.active)
    }

    fn activate(&mut self, id: TerminalId) {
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
        self.select_center(CenterTab::Terminal, cx);
        if !self.open_session_cli(window, cx) {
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
        self.open_terminal_tab(command, false, window, cx)
    }

    /// A terminal for a task (`033` FR-008): `command` run by the shell the
    /// folder's settings name, in `dir`. Its tab stays open when it ends.
    pub(crate) fn open_task_terminal(
        &mut self,
        command: &str,
        folder: &Path,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalPane>> {
        let settings = self.settings.resolve(Some(folder)).terminal;
        let mut spawn = spawn_command(&settings, &[], None);
        spawn.args.extend(["-c".to_string(), command.to_string()]);
        spawn.cwd = Some(dir);
        self.open_terminal_tab(spawn, true, window, cx)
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
        let pane = self.open_terminal_tab(spawn, true, window, cx)?;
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
        task: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalPane>> {
        self.select_center(CenterTab::Terminal, cx);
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
        let (id, label) = {
            let p = pane.read(cx);
            (p.terminal.id(), p.terminal.foreground().name)
        };
        if !task {
            cx.observe(&pane, move |this, pane, cx| {
                // A shell that ended cleanly closes its terminal.
                if pane.read(cx).terminal.exit() == Some(ExitState::Code(0)) {
                    this.remove_terminal(id, cx);
                }
            })
            .detach();
        }
        TerminalPane::focus_pane(&pane, window, cx);
        self.terminals.tabs.push(TerminalTab {
            pane: pane.clone(),
            id,
            label: label.into(),
            busy: false,
            session: None,
            bound: false,
            opened_for: None,
            note: None,
            fixed_label: false,
        });
        self.terminals.notice = None;
        self.terminals.activate(id);
        self.terminals
            .bar_scroll
            .scroll_to_item(self.terminals.tabs.len() - 1);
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
            self.terminals.bar_scroll.scroll_to_item(index);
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
        self.tasks.runs.terminal_closed(id.0);
        if self.terminals.active == Some(id) {
            let next = index
                .saturating_sub(1)
                .min(self.terminals.tabs.len().saturating_sub(1));
            self.terminals.active = self.terminals.tabs.get(next).map(|t| t.id);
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
                if this
                    .update(cx, |this, cx| this.refresh_terminal_labels(cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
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
/// `reopen` labels the button that opens the selected session's CLI.
pub fn render(
    list: &TerminalList,
    reopen: Option<SharedString>,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let mono = Fonts::mono(cx);

    let mut chips = div()
        .id("terminal-chips")
        .min_w_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .overflow_x_scroll()
        .track_scroll(&list.bar_scroll);
    for (n, tab) in list.tabs.iter().enumerate() {
        let id = tab.id;
        let active = Some(id) == list.active;
        let group: SharedString = format!("terminal-chip-group-{n}").into();
        chips = chips.child(
            chip()
                .id(ElementId::Name(format!("terminal-chip-{n}").into()))
                .group(group.clone())
                .cursor_pointer()
                .when(active, |c| {
                    c.border_color(color(theme::PRIMARY))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select_terminal(id, window, cx)
                }))
                .child(tab.label.clone())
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
                .test_support(),
        );
    }

    let bar = div()
        .id("terminal-bar")
        .h(size(theme::TERMINAL_TAB_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_16))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .text_size(size(theme::TEXT_SM))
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

    let body: AnyElement =
        match list.active_tab() {
            Some(tab) => div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .py(size(theme::SPACE_14))
                .px(size(theme::SPACE_18))
                .font_family(mono)
                .text_size(size(theme::TEXT_BASE))
                .line_height(size(theme::LINE_HEIGHT_CODE))
                .child(tab.pane.clone())
                .into_any_element(),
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
        .flex_col()
        .child(bar)
        .child(body)
        .test_support()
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
mod tests {
    use gpui_kit::AppContext as _;
    use std::time::{Duration, Instant};

    use gpui_kit::{ClipboardItem, Entity, TestAppContext, WindowHandle};

    use super::*;
    use crate::files::tests::{Opened, open_proj, right_click, write};
    use crate::git_panel::tests::{click, present, with};
    use crate::terminal_view::{Copy, Paste, program_factory};
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;

    fn start(cx: &mut TestAppContext) -> Opened {
        open_proj(cx, |proj| write(proj, "main.rs", "fn main() {}\n"))
    }

    fn use_program(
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

    fn pane(cx: &mut TestAppContext, o: &Opened) -> Entity<TerminalPane> {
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

    fn tab_count(cx: &mut TestAppContext, o: &Opened) -> usize {
        cx.update(|cx| o.shell.read(cx).terminals.tabs.len())
    }

    /// Polls (with the real threads running) until `cond` holds.
    fn wait_until(cx: &mut TestAppContext, what: &str, cond: impl Fn(&mut TestAppContext) -> bool) {
        let start = Instant::now();
        loop {
            cx.run_until_parked();
            if cond(cx) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "timed out waiting for {what}"
            );
            std::thread::sleep(Duration::from_millis(10));
            // The pane waits a few milliseconds before it repaints.
            cx.executor().advance_clock(Duration::from_millis(10));
        }
    }

    fn screen_text(cx: &mut TestAppContext, pane: &Entity<TerminalPane>) -> String {
        cx.update(|cx| pane.read(cx).terminal.screen().text())
    }

    fn wait_text(cx: &mut TestAppContext, pane: &Entity<TerminalPane>, needle: &str) {
        let pane = pane.clone();
        wait_until(cx, needle, move |cx| {
            screen_text(cx, &pane).contains(needle)
        });
    }

    /// What the close mark does; the mark itself shows only on hover.
    fn close_chip(cx: &mut TestAppContext, o: &Opened, n: usize) {
        let id = cx.update(|cx| o.shell.read(cx).terminals.tabs[n].id);
        let shell = o.shell.clone();
        cx.update_window(o.window.into(), |_, window, cx| {
            shell.update(cx, |s, cx| s.request_close_terminal(id, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn open_terminal(cx: &mut TestAppContext, window: WindowHandle<Root>) {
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
}
