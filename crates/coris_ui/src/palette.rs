//! The quick pick (`specs/008-command-palette`): one field to jump to a
//! session, file or symbol, run a command, or open a recent folder. It opens
//! under the title bar's command center in one of three modes: Files
//! (Ctrl P), Commands (`>`, Ctrl Shift P) and Recent (Ctrl R).
//!
//! Matching, ranking and the recent list live in `coris_workspace::palette`;
//! the file walk in `coris_project::files`. This module turns the shell's
//! sessions, files, symbols and commands into candidates, draws the overlay
//! and acts on the chosen item.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use coris_agent::SessionId;
use coris_agent::mcp::{AddKind, ServerEntry};
use coris_project::references::AskedKind;
use coris_workspace::WorkspaceKey;
use coris_workspace::nav::Place;
use coris_workspace::palette::{
    Candidate, Group, ItemKey, Mode, PALETTE_RECENT_LIMIT, Query, Ranked, Scope, binding_label,
    command_order, parse_line, rank, recent_order, score_text,
};
use futures::StreamExt as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, EventEmitter,
    FocusHandle, InteractiveElement as _, IntoElement, KeyBinding, KeyContext, KeyDownEvent,
    ParentElement as _, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, actions, div,
};

use crate::diff_view::DiffId;
use crate::git_panel::unique_names;
use crate::icons::{Codicon, codicon};
use crate::lsp::Show;
use crate::mcp_view::{Installed, McpPlace};
use crate::results_tab::ResultsTabId;
use crate::theme::{self, color, size};
use crate::theme_picker::CodeStyle;
use crate::widgets::{Fonts, key_caps};
use crate::{CenterTab, Shell, editing, searching, settings_view};

actions!(
    palette,
    [
        TogglePalette,
        OpenCommands,
        GoToFile,
        OpenRecent,
        GoToSymbolInEditor,
        GoBack,
        GoForward
    ]
);

/// ⌘P on macOS, Ctrl P elsewhere: Files mode.
pub const FILES_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-p"
} else {
    "ctrl-p"
};

/// ⌘⇧P on macOS, Ctrl Shift P elsewhere: Commands mode, as in VS Code.
pub const COMMANDS_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-shift-p"
} else {
    "ctrl-shift-p"
};

/// ⌃R on every platform (the design): Recent mode.
pub const RECENT_KEY: &str = "ctrl-r";

/// ⌘⇧O on macOS, Ctrl Shift O elsewhere: the symbols of the active editor.
pub const SYMBOL_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-shift-o"
} else {
    "ctrl-shift-o"
};

/// As in VS Code: ⌃- on macOS, Ctrl Alt - on Linux (research R18).
pub const BACK_KEY: &str = if cfg!(target_os = "macos") {
    "ctrl--"
} else {
    "ctrl-alt--"
};

/// As in VS Code: ⌃⇧- on macOS, Ctrl Shift - on Linux, where GPUI reports
/// that chord as `ctrl-_`.
pub const FORWARD_KEY: &str = if cfg!(target_os = "macos") {
    "ctrl-shift--"
} else {
    "ctrl-_"
};

/// With no key context, so the keys work from the editor and the composer.
/// A focused terminal keeps them on Linux (`terminals::KEYS_FOR_PROGRAMS`).
/// `TogglePalette` has no key: Ctrl K is free for chords (FR-010).
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(FILES_KEY, GoToFile, None),
        KeyBinding::new(COMMANDS_KEY, OpenCommands, None),
        KeyBinding::new(RECENT_KEY, OpenRecent, None),
        KeyBinding::new(SYMBOL_KEY, GoToSymbolInEditor, None),
        KeyBinding::new(BACK_KEY, GoBack, None),
        KeyBinding::new(FORWARD_KEY, GoForward, None),
    ]);
}

/// A command the palette can run (research R15). Every command is listed;
/// one that cannot run now says why when chosen (US5.2).
struct PaletteCommand {
    id: &'static str,
    /// The row reads "<category>: <name>".
    category: &'static str,
    name: &'static str,
    /// The action whose key binding the row shows, if it has one.
    action: Option<fn() -> Box<dyn Action>>,
    /// Why the command cannot run now, if it cannot.
    available: fn(&Shell, &App) -> Result<(), &'static str>,
    run: fn(&mut Shell, &mut Window, &mut Context<Shell>),
}

impl PaletteCommand {
    fn title(&self) -> String {
        format!("{}: {}", self.category, self.name)
    }
}

fn always(_: &Shell, _: &App) -> Result<(), &'static str> {
    Ok(())
}

fn in_terminal_split(shell: &Shell, _: &App) -> Result<(), &'static str> {
    match shell.terminals.neighbour(true) {
        Some(_) => Ok(()),
        None => Err("the terminal is not split"),
    }
}

fn file_in_front(shell: &Shell, _: &App) -> Result<(), &'static str> {
    shell.active_doc().map(|_| ()).ok_or("no file is in front")
}

fn text_in_front(shell: &Shell, cx: &App) -> Result<(), &'static str> {
    (shell.front(cx).text)
        .then_some(())
        .ok_or("no text is in front")
}

fn text_selected(shell: &Shell, cx: &App) -> Result<(), &'static str> {
    (shell.has_text_selection(cx))
        .then_some(())
        .ok_or("nothing is selected")
}

fn file_with_tests(shell: &Shell, _: &App) -> Result<(), &'static str> {
    (shell.file_has_tests())
        .then_some(())
        .ok_or("no file with tests is in front")
}

fn an_agent(shell: &Shell, cx: &App) -> Result<(), &'static str> {
    let agent = shell.agent_to_log_in(cx);
    agent.map(drop).ok_or("no agent is installed")
}

fn server_can(can: bool) -> Result<(), &'static str> {
    can.then_some(()).ok_or("no language server offers it here")
}

const COMMANDS: &[PaletteCommand] = &[
    PaletteCommand {
        id: "session.next_waiting",
        category: "Session",
        name: "Go to Next Waiting Session",
        action: Some(|| Box::new(crate::agent_sessions::NextWaitingSession)),
        available: |shell, cx| {
            if shell.agents.read(cx).waiting().is_empty() {
                Err("no session needs you")
            } else {
                Ok(())
            }
        },
        run: |shell, window, cx| shell.select_next_waiting(window, cx),
    },
    PaletteCommand {
        id: "session.choose_model",
        category: "Session",
        name: "Choose Model\u{2026}",
        action: None,
        available: |shell, cx| {
            shell
                .has_models(cx)
                .then_some(())
                .ok_or("no models to choose")
        },
        run: |shell, window, cx| shell.choose_model(window, cx),
    },
    PaletteCommand {
        id: "session.add_folder",
        category: "Session",
        name: "Add Folder to Session\u{2026}",
        action: None,
        available: |shell, cx| shell.can_open_folders(cx),
        run: |shell, window, cx| shell.open_folders(window, cx),
    },
    PaletteCommand {
        id: "agent.log_in",
        category: "Agent",
        name: "Log In to Agent\u{2026}",
        action: None,
        available: an_agent,
        run: |shell, window, cx| {
            if let Some(agent) = shell.agent_to_log_in(cx) {
                shell.log_in(&agent, window, cx);
            }
        },
    },
    PaletteCommand {
        id: "agent.log_out",
        category: "Agent",
        name: "Log Out of Agent\u{2026}",
        action: None,
        available: an_agent,
        run: |shell, window, cx| {
            if let Some(agent) = shell.agent_to_log_in(cx) {
                shell.confirm_log_out(&agent, window, cx);
            }
        },
    },
    PaletteCommand {
        id: "agent.folder_contents",
        category: "Agent",
        name: "Show What This Folder Brings\u{2026}",
        action: None,
        available: |shell, _| {
            let mut open = shell.workspace.projects.iter();
            (open.any(|p| p.available))
                .then_some(())
                .ok_or("no folder is open")
        },
        run: |shell, window, cx| shell.show_folder_contents(window, cx),
    },
    PaletteCommand {
        id: "session.show_context",
        category: "Session",
        name: "Show Context",
        action: None,
        available: |shell, cx| {
            if shell.agents.read(cx).selected_id().is_some() {
                Ok(())
            } else {
                Err("no session is open")
            }
        },
        run: |shell, _, cx| {
            if let Some(id) = shell.agents.read(cx).selected_id().cloned() {
                shell.agents.update(cx, |a, cx| a.open_context(&id, cx));
            }
        },
    },
    PaletteCommand {
        id: "search.undo_files_change",
        category: "Search",
        name: "Undo Last Change in Files",
        action: Some(|| Box::new(searching::UndoFilesChange)),
        available: |shell, _| shell.can_undo_files(),
        run: |shell, window, cx| shell.undo_files_change(window, cx),
    },
    PaletteCommand {
        id: "search.new_search_editor",
        category: "Search",
        name: "Open New Search Editor",
        action: Some(|| Box::new(searching::NewSearchEditor)),
        available: |_, _| Ok(()),
        run: |shell, window, cx| shell.new_search_editor(window, cx),
    },
    PaletteCommand {
        id: "search.open_results_in_editor",
        category: "Search",
        name: "Open Search Results in Editor",
        action: Some(|| Box::new(searching::OpenResultsInEditor)),
        available: |shell, cx| shell.can_send_results(cx),
        run: |shell, window, cx| shell.open_search_results(window, cx),
    },
    PaletteCommand {
        id: "search.send_results_to_agent",
        category: "Search",
        name: "Send Search Results to Agent",
        action: Some(|| Box::new(searching::SendResultsToAgent)),
        available: |shell, cx| shell.can_send_results(cx),
        run: |shell, window, cx| shell.send_search_results(window, cx),
    },
    PaletteCommand {
        id: "app.open_settings",
        category: "Preferences",
        name: "Open Settings",
        action: Some(|| Box::new(settings_view::OpenSettings)),
        available: always,
        run: |shell, _, cx| shell.open_settings(cx),
    },
    PaletteCommand {
        id: "app.color_theme",
        category: "Preferences",
        name: "Color Theme",
        action: Some(|| Box::new(crate::theme_picker::SelectTheme)),
        available: always,
        run: |shell, window, cx| shell.open_theme_picker(window, cx),
    },
    PaletteCommand {
        id: "app.toggle_vivid",
        category: "Preferences",
        name: "Toggle Vivid Code Colors",
        action: None,
        available: always,
        run: |shell, window, cx| shell.toggle_code_style(CodeStyle::Vivid, window, cx),
    },
    PaletteCommand {
        id: "app.toggle_bold",
        category: "Preferences",
        name: "Toggle Bold Functions in Code",
        action: None,
        available: always,
        run: |shell, window, cx| shell.toggle_code_style(CodeStyle::Bold, window, cx),
    },
    PaletteCommand {
        id: "app.toggle_italic",
        category: "Preferences",
        name: "Toggle Italic Comments in Code",
        action: None,
        available: always,
        run: |shell, window, cx| shell.toggle_code_style(CodeStyle::Italic, window, cx),
    },
    PaletteCommand {
        id: "file.open_recent",
        category: "File",
        name: "Open Recent",
        action: Some(|| Box::new(OpenRecent)),
        available: always,
        run: |shell, window, cx| shell.open_palette_recent(window, cx),
    },
    PaletteCommand {
        id: "markdown.toggle_preview",
        category: "Markdown",
        name: "Toggle Preview",
        action: Some(|| Box::new(crate::editing::ToggleMarkdownPreview)),
        available: |shell, cx| {
            let markdown = shell
                .active_doc()
                .and_then(|id| shell.editors.read(cx).doc(id))
                .is_some_and(|d| crate::editor::is_markdown(&d.path));
            if markdown {
                Ok(())
            } else {
                Err("the active tab is not a Markdown file")
            }
        },
        run: |shell, window, cx| shell.toggle_markdown_preview(window, cx),
    },
    PaletteCommand {
        id: "terminal.new_in_folder",
        category: "Terminal",
        name: "New Terminal in Folder",
        action: None,
        available: |shell, _| {
            if shell.workspace.projects.is_empty() {
                Err("no folder is open")
            } else {
                Ok(())
            }
        },
        run: |shell, window, cx| {
            shell.open_quick_pick(Mode::Commands, ">New Terminal in Folder: ", window, cx)
        },
    },
    PaletteCommand {
        id: "terminal.focus_previous",
        category: "Terminal",
        name: "Focus Previous Terminal",
        action: Some(|| Box::new(crate::terminals::FocusPreviousTerminal)),
        available: in_terminal_split,
        run: |shell, window, cx| shell.focus_neighbour(false, window, cx),
    },
    PaletteCommand {
        id: "terminal.focus_next",
        category: "Terminal",
        name: "Focus Next Terminal",
        action: Some(|| Box::new(crate::terminals::FocusNextTerminal)),
        available: in_terminal_split,
        run: |shell, window, cx| shell.focus_neighbour(true, window, cx),
    },
    PaletteCommand {
        id: "mcp.add_server",
        category: "MCP",
        name: "Add Server",
        action: None,
        available: always,
        run: |shell, window, cx| shell.open_add_mcp(window, cx),
    },
    PaletteCommand {
        id: "go.all_implementations",
        category: "Go",
        name: "Find All Implementations",
        action: Some(|| Box::new(crate::menus::FindAllImplementations)),
        available: file_in_front,
        run: |shell, window, cx| {
            shell.lsp_go_to(AskedKind::Implementations, Show::List, window, cx)
        },
    },
    PaletteCommand {
        id: "code.quick_fix",
        category: "Code",
        name: "Quick Fix",
        action: Some(|| Box::new(crate::code_actions::QuickFix)),
        available: |shell, cx| server_can(shell.can_fix(cx)),
        run: |shell, window, cx| shell.quick_fix(None, window, cx),
    },
    PaletteCommand {
        id: "code.refactor",
        category: "Code",
        name: "Refactor",
        action: Some(|| Box::new(crate::code_actions::Refactor)),
        available: |shell, cx| server_can(shell.offers_fixes(cx)),
        run: |shell, window, cx| {
            shell.quick_fix(Some(coris_lsp::actions::Group::Refactor), window, cx)
        },
    },
    PaletteCommand {
        id: "code.rename",
        category: "Code",
        name: "Rename Symbol",
        action: Some(|| Box::new(crate::rename_symbol::RenameSymbol)),
        available: |shell, cx| server_can(shell.can_rename(cx)),
        run: |shell, window, cx| shell.rename_symbol(window, cx),
    },
    PaletteCommand {
        id: "code.parameter_hints",
        category: "Code",
        name: "Parameter Hints",
        action: Some(|| Box::new(crate::parameter_hints::ParameterHints)),
        available: |shell, cx| server_can(shell.can_hint(cx)),
        run: |shell, window, cx| shell.parameter_hints(window, cx),
    },
    PaletteCommand {
        id: "tests.at_cursor",
        category: "Tests",
        name: "Run Test at Cursor",
        action: Some(|| Box::new(crate::testing::RunTestAtCursor)),
        available: file_with_tests,
        run: |shell, window, cx| shell.run_test_at_cursor(window, cx),
    },
    PaletteCommand {
        id: "tests.in_file",
        category: "Tests",
        name: "Run Tests in File",
        action: Some(|| Box::new(crate::testing::RunTestsInFile)),
        available: file_with_tests,
        run: |shell, window, cx| shell.run_tests_in_file(window, cx),
    },
    PaletteCommand {
        id: "tests.all",
        category: "Tests",
        name: "Run All Tests",
        action: Some(|| Box::new(crate::testing::RunAllTests)),
        available: |shell, _| match shell.tests.roots.is_empty() {
            true => Err("no folder is open"),
            false => Ok(()),
        },
        run: |shell, window, cx| shell.run_all_tests(window, cx),
    },
    PaletteCommand {
        id: "tests.failed",
        category: "Tests",
        name: "Run Failed Tests",
        action: Some(|| Box::new(crate::testing::RunFailedTests)),
        available: |shell, _| match shell.tests.results.any_failed() {
            true => Ok(()),
            false => Err("no test failed"),
        },
        run: |shell, window, cx| shell.run_failed_tests(window, cx),
    },
    PaletteCommand {
        id: "tests.last",
        category: "Tests",
        name: "Run Last Test Again",
        action: Some(|| Box::new(crate::testing::RunLastTests)),
        available: |shell, _| match shell.ran_tests() {
            true => Ok(()),
            false => Err("no test was run"),
        },
        run: |shell, window, cx| shell.run_last_tests(window, cx),
    },
    PaletteCommand {
        id: "tests.after_each_turn",
        category: "Tests",
        name: "Run Tests After Each Turn\u{2026}",
        action: Some(|| Box::new(crate::after_turn::RunTestsAfterEachTurn)),
        available: |shell, _| match shell.workspace.projects.is_empty() {
            true => Err("no folder is open"),
            false => Ok(()),
        },
        run: |shell, window, cx| shell.open_after_turn_commands(window, cx),
    },
    PaletteCommand {
        id: "chat.add_file",
        category: "Chat",
        name: "Add File to Chat",
        action: Some(|| Box::new(crate::edit_commands::AddFileToChat)),
        available: text_in_front,
        run: |shell, window, cx| shell.add_file_to_chat(window, cx),
    },
    PaletteCommand {
        id: "chat.add_selection",
        category: "Chat",
        name: "Add Selection to Chat",
        action: Some(|| Box::new(crate::edit_commands::AddSelectionToChat)),
        available: text_selected,
        run: |shell, window, cx| shell.add_selection_to_chat(" ", window, cx),
    },
    PaletteCommand {
        id: "chat.explain",
        category: "Chat",
        name: "Explain",
        action: Some(|| Box::new(crate::edit_commands::ExplainSelection)),
        available: text_selected,
        run: |shell, window, cx| {
            shell.add_selection_to_chat(crate::editor_menu::EXPLAIN, window, cx)
        },
    },
    PaletteCommand {
        id: INSTALL_COMMAND,
        category: "Shell Command",
        name: "Install 'coris' command in PATH",
        action: None,
        available: always,
        run: |_, window, cx| crate::command_link::install(window, cx),
    },
    PaletteCommand {
        id: UNINSTALL_COMMAND,
        category: "Shell Command",
        name: "Uninstall 'coris' command from PATH",
        action: None,
        available: always,
        run: |_, window, cx| crate::command_link::uninstall(window, cx),
    },
];

/// Listed one at a time, or neither, by the state of the link (`058`).
const INSTALL_COMMAND: &str = "app.install_command";
const UNINSTALL_COMMAND: &str = "app.uninstall_command";

fn is_link_command(key: &ItemKey) -> bool {
    matches!(key, ItemKey::Command(id) if id == INSTALL_COMMAND || id == UNINSTALL_COMMAND)
}

/// Add server's step 1 (`051` US3.2): the type, its description and icon.
const ADD_KINDS: &[(AddKind, &str, &str, Codicon)] = &[
    (
        AddKind::Browser,
        "Browser",
        "A window the agent opens and controls",
        Codicon::Globe,
    ),
    (
        AddKind::Command,
        "Command (stdio)",
        "Run a local command that speaks MCP",
        Codicon::Terminal,
    ),
    (
        AddKind::Http,
        "HTTP",
        "Connect to a remote server (HTTP or SSE)",
        Codicon::Globe,
    ),
    (
        AddKind::Npm,
        "npm package",
        "Run a package with npx",
        Codicon::Package,
    ),
    (
        AddKind::Pip,
        "pip package",
        "Run a package with uvx",
        Codicon::Package,
    ),
    (
        AddKind::Docker,
        "Docker image",
        "Run a server in a container",
        Codicon::Vm,
    ),
];

/// The Add server prompt (`051` US3): four steps in the quick pick, as the
/// clone prompt is one.
struct AddMcp {
    /// 1 to 4.
    step: u8,
    kind: AddKind,
    input: String,
    name: String,
    places: Vec<McpPlace>,
    /// The browser there is already.
    browser: Option<Installed>,
    error: Option<String>,
}

impl AddMcp {
    fn title(&self) -> String {
        match (self.step, self.kind) {
            (1, _) => "Choose the type of MCP server to add".into(),
            (2, AddKind::Command | AddKind::Browser) => {
                "Enter the command to run, with its arguments".into()
            }
            (2, AddKind::Http) => "Enter the server URL".into(),
            (2, AddKind::Npm) => "Enter the npm package".into(),
            (2, AddKind::Pip) => "Enter the pip package".into(),
            (2, AddKind::Docker) => "Enter the Docker image".into(),
            (3, _) => "Enter a name for the server".into(),
            _ => format!("Where should Coris save \u{201c}{}\u{201d}?", self.name),
        }
    }

    fn hint(&self) -> Option<String> {
        match (self.step, self.kind) {
            (2, AddKind::Http) => {
                Some("Servers that need sign-in ask in a session when it starts.".into())
            }
            (2, AddKind::Browser) => {
                Some("Opens its own window, not signed in anywhere. Keep it that way.".into())
            }
            (2, _) => Some("Runs on your computer. You trust it before its first start.".into()),
            (3, _) => Some("Agents see its tools as mcp__<name>__<tool>.".into()),
            _ => None,
        }
    }
}

/// How many recent folders and workspaces Recent mode lists.
const RECENT_WORKSPACES: usize = 20;

/// What picking a mode row does (US4.5).
#[derive(Clone, Copy)]
enum ModeTarget {
    /// Already there.
    Stay,
    /// Types this prefix.
    Prefix(&'static str),
    Recent,
}

/// A row of the mode list that opens the Files quick pick.
struct ModeRow {
    name: &'static str,
    /// The prefix written after the name, if any.
    hint: &'static str,
    /// The action whose key binding the row shows, if it has one.
    action: Option<fn() -> Box<dyn Action>>,
    target: ModeTarget,
}

const MODE_ROWS: &[ModeRow] = &[
    ModeRow {
        name: "Go to File",
        hint: "",
        action: Some(|| Box::new(GoToFile)),
        target: ModeTarget::Stay,
    },
    ModeRow {
        name: "Show and Run Commands",
        hint: ">",
        action: Some(|| Box::new(OpenCommands)),
        target: ModeTarget::Prefix(">"),
    },
    ModeRow {
        name: "Search for Text",
        hint: "%",
        action: None,
        target: ModeTarget::Prefix("%"),
    },
    ModeRow {
        name: "Go to Session",
        hint: "#",
        action: None,
        target: ModeTarget::Prefix("#"),
    },
    ModeRow {
        name: "Go to Symbol in Editor",
        hint: "@",
        action: Some(|| Box::new(GoToSymbolInEditor)),
        target: ModeTarget::Prefix("@"),
    },
    ModeRow {
        name: "Go to Line",
        hint: ":",
        action: Some(|| Box::new(crate::menus::GoToLine)),
        target: ModeTarget::Prefix(":"),
    },
    ModeRow {
        name: "Open Recent",
        hint: "",
        action: Some(|| Box::new(OpenRecent)),
        target: ModeTarget::Recent,
    },
    ModeRow {
        name: "More",
        hint: "?",
        action: None,
        target: ModeTarget::Prefix("?"),
    },
];

/// A symbol's candidate and row: its name, then kind, file and line.
fn symbol_item(s: &PaletteSymbol) -> (Candidate, Row) {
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
            icon: RowIcon::None,
            name: s.name.clone().into(),
            detail: format!("{} \u{b7} {file}:{}", s.kind, s.line).into(),
            keys: "".into(),
        },
    )
}

/// A symbol for the SYMBOLS group, from the language servers (`019`).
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowIcon {
    None,
    Session,
    File,
}

/// What a result row shows.
#[derive(Debug, Clone)]
struct Row {
    icon: RowIcon,
    name: SharedString,
    detail: SharedString,
    /// A key binding as `binding_label` writes it, drawn as key caps.
    keys: SharedString,
}

/// One line of the list, and what the highlight is on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Highlight {
    /// A mode row, by its index in `MODE_ROWS`.
    Mode(usize),
    Item(ItemKey),
    /// A recent folder or workspace, in Recent mode.
    Recent(WorkspaceKey),
    /// The `%` row: search the text in files.
    Text,
    /// The `:` row: go to this line and column, from 1.
    Line(u32, u32),
    /// The clone prompt's row: clone the URL typed (`009` R6).
    Clone,
    /// Add server: a type in step 1, a place in step 4.
    AddChoice(usize),
}

/// A recently opened folder or workspace, as Recent mode lists it (US6).
#[derive(Debug, Clone)]
struct RecentRow {
    key: WorkspaceKey,
    /// The workspace file, or the folder.
    path: PathBuf,
    /// The name, with " (Workspace)" after a workspace's.
    name: SharedString,
    /// The directory it lies in, with the home directory written `~`.
    parent: SharedString,
    workspace: bool,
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
    /// `%` and Enter: search this text in the files.
    SearchText(String),
    /// `:42:7` and Enter: go to this line and column of the active file.
    GoToLine(u32, u32),
    /// Clone repository: the URL typed in the clone prompt (`009` R6).
    Clone(String),
    /// A recent folder or workspace was chosen.
    OpenRecent {
        path: PathBuf,
        new_window: bool,
    },
    /// × on a recent row: forget it.
    Remove(WorkspaceKey),
    /// Add server's last step: the entry and where to save it (`051`).
    /// The entry, where it goes, and whether it is a browser (`088`).
    AddMcp(Box<(ServerEntry, McpPlace, bool)>),
    /// The installed server with this key, in Settings.
    ShowMcp(String),
    /// Workspace symbols mode: ask the language servers for this query
    /// (`019` US10 s2); the answer comes back through
    /// [`Palette::set_workspace_symbols`].
    WorkspaceSymbols(String),
}

pub struct Palette {
    pub(crate) query: Entity<InputState>,
    seen: Option<String>,
    /// The text changed since the shown results: the next results put the
    /// highlight on their first line, where only late results keep it
    /// (FR-006).
    typed: bool,
    /// Recent mode: the input filters recent folders and workspaces and has
    /// no prefixes. Otherwise the input's first character picks the scope.
    recent_mode: bool,
    /// The clone prompt (`009` R6): the input is a repository URL; there is
    /// no list to search.
    clone_mode: bool,
    /// "Go to Symbol in Workspace…": the input is asked of the language
    /// servers (`019` US10 s2).
    workspace_symbols: bool,
    /// "No language servers are running" in that mode (US10 s4).
    workspace_off: Option<String>,
    /// The Add server prompt (`051` US3).
    add_mcp: Option<AddMcp>,
    /// The mode the placeholder was last written for.
    placeholder_for: Option<Mode>,
    sessions: Arc<Vec<Candidate>>,
    commands: Arc<Vec<Candidate>>,
    /// Those of the `coris` command, each listed when it applies (`058`).
    link_commands: Vec<Candidate>,
    symbols: Arc<Vec<Candidate>>,
    symbols_off: Option<String>,
    /// The line of the cursor and the number of lines of the active file,
    /// for `:`.
    line: Option<(u32, u32)>,
    /// Rows of sessions, commands and symbols; file rows are made from
    /// their key.
    rows: HashMap<ItemKey, Row>,
    /// The key binding of each of `MODE_ROWS`, as `binding_label` writes it.
    mode_keys: Vec<SharedString>,
    files: Vec<FolderFiles>,
    recents: Vec<ItemKey>,
    recent_workspaces: Vec<RecentRow>,
    results: Vec<Ranked>,
    highlighted: Option<Highlight>,
    /// Results of an older ranking than this are dropped (FR-006).
    generation: u64,
    ranking: bool,
    /// The query or the files changed while a ranking ran.
    dirty: bool,
    scroll: ScrollHandle,
    /// Where focus goes back on close.
    pub(crate) restore: Option<FocusHandle>,
    cancel: Arc<AtomicBool>,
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
    /// "Language servers are off for <folder>" when the active file has no
    /// server for `@` (`019` US10 s4).
    symbols_off: Option<String>,
    line: Option<(u32, u32)>,
    mode_keys: Vec<SharedString>,
    files: Vec<FolderFiles>,
    recents: Vec<ItemKey>,
    recent_workspaces: Vec<RecentRow>,
}

/// The placeholder of the input in `mode` (design `de6c5d2`).
fn placeholder(mode: Mode) -> &'static str {
    match mode {
        Mode::Files => "Search files and sessions by name",
        Mode::Commands => "Type the name of a command",
        Mode::Recent if cfg!(target_os = "macos") => {
            "Select to open (hold \u{2318} to open in a new window)"
        }
        Mode::Recent => "Select to open (hold Ctrl to open in a new window)",
        Mode::WorkspaceSymbols => "Type the name of a symbol",
    }
}

impl Palette {
    fn new(
        initial: &str,
        sources: Sources,
        restore: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx));
        let subscription =
            cx.subscribe_in(&query, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.sync_placeholder(window, cx);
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
        let (link_commands, commands): (Vec<_>, Vec<_>) = sources
            .commands
            .into_iter()
            .partition(|(c, _)| is_link_command(&c.key));
        let link_commands = split(link_commands).to_vec();
        let commands = split(commands);
        cx.observe_global::<crate::command_link::CommandLink>(|this, cx| {
            if this.sync_link_commands(cx) {
                this.refresh(cx);
            }
        })
        .detach();
        let symbols = split(sources.symbols);
        let mut palette = Self {
            query,
            seen: None,
            typed: false,
            recent_mode: false,
            clone_mode: false,
            workspace_symbols: false,
            workspace_off: None,
            add_mcp: None,
            placeholder_for: None,
            sessions,
            commands,
            link_commands,
            symbols,
            symbols_off: sources.symbols_off,
            line: sources.line,
            rows,
            mode_keys: sources.mode_keys,
            files: sources.files,
            recents: sources.recents,
            recent_workspaces: sources.recent_workspaces,
            results: Vec::new(),
            highlighted: None,
            generation: 0,
            ranking: false,
            dirty: false,
            scroll: ScrollHandle::new(),
            restore,
            cancel: Arc::new(AtomicBool::new(false)),
            _subscription: subscription,
        };
        palette.sync_link_commands(cx);
        palette.sync_placeholder(window, cx);
        palette.refresh(cx);
        palette
    }

    /// Lists Install or Uninstall by the state of the link; whether the list
    /// changed.
    fn sync_link_commands(&mut self, cx: &App) -> bool {
        let applies = |c: &&Candidate| {
            if c.key == ItemKey::Command(INSTALL_COMMAND.into()) {
                !crate::command_link::is_installed(cx)
            } else {
                crate::command_link::can_uninstall(cx)
            }
        };
        let wanted: Vec<_> = self.link_commands.iter().filter(applies).cloned().collect();
        let listed = self.commands.iter().filter(|c| is_link_command(&c.key));
        if listed.map(|c| &c.key).eq(wanted.iter().map(|c| &c.key)) {
            return false;
        }
        let commands = Arc::make_mut(&mut self.commands);
        commands.retain(|c| !is_link_command(&c.key));
        commands.extend(wanted);
        true
    }

    fn text(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    fn query_of(&self, cx: &App) -> Query {
        let mode = if self.recent_mode {
            Mode::Recent
        } else if self.workspace_symbols {
            Mode::WorkspaceSymbols
        } else {
            Mode::Files
        };
        Query::parse(mode, &self.text(cx))
    }

    /// The mode the input is in now: `>` is Commands mode.
    pub(crate) fn mode(&self, cx: &App) -> Mode {
        match self.query_of(cx).scope {
            Scope::Recent => Mode::Recent,
            Scope::Commands => Mode::Commands,
            Scope::WorkspaceSymbols => Mode::WorkspaceSymbols,
            _ => Mode::Files,
        }
    }

    fn sync_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(add) = &self.add_mcp {
            self.placeholder_for = None;
            let text = match (add.step, add.kind) {
                (1, _) => "Type to filter",
                (2, AddKind::Command | AddKind::Browser) => {
                    "npx -y @modelcontextprotocol/server-filesystem ."
                }
                (2, AddKind::Http) => "https://",
                (2, AddKind::Docker) => "image",
                (2, _) => "package",
                (3, _) => "name",
                _ => "",
            };
            self.query
                .update(cx, |query, cx| query.set_placeholder(text, window, cx));
            return;
        }
        if self.clone_mode {
            self.placeholder_for = None;
            self.query.update(cx, |query, cx| {
                query.set_placeholder("Repository URL", window, cx)
            });
            return;
        }
        let mode = self.mode(cx);
        if self.placeholder_for == Some(mode) {
            return;
        }
        self.placeholder_for = Some(mode);
        self.query.update(cx, |query, cx| {
            query.set_placeholder(placeholder(mode), window, cx)
        });
    }

    /// Replaces the input's text, in Files mode (or Commands, with `>`).
    pub(crate) fn set_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.recent_mode = false;
        self.clone_mode = false;
        self.workspace_symbols = false;
        self.add_mcp = None;
        self.write_input(text, window, cx);
    }

    /// Switches to Recent mode with an empty input.
    pub(crate) fn show_recent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recent_mode = true;
        self.clone_mode = false;
        self.workspace_symbols = false;
        self.add_mcp = None;
        self.write_input("", window, cx);
    }

    /// Switches to workspace symbols mode with an empty input; `off` is
    /// shown when no language server runs (`019` US10 s2, s4).
    pub(crate) fn show_workspace_symbols(
        &mut self,
        off: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.recent_mode = false;
        self.clone_mode = false;
        self.workspace_symbols = true;
        self.workspace_off = off;
        self.add_mcp = None;
        self.write_input("", window, cx);
    }

    /// The language servers' answer for `query`; dropped when the input has
    /// moved on since it was asked (US10 s2).
    pub(crate) fn set_workspace_symbols(
        &mut self,
        query: &str,
        found: Vec<PaletteSymbol>,
        cx: &mut Context<Self>,
    ) {
        let now = self.query_of(cx);
        if now.scope != Scope::WorkspaceSymbols || now.text != query {
            return;
        }
        let results = found
            .into_iter()
            .take(coris_workspace::palette::GROUP_LIMIT)
            .map(|s| {
                let (candidate, row) = symbol_item(&s);
                self.rows.insert(candidate.key.clone(), row);
                Ranked {
                    group: Group::Symbols,
                    key: candidate.key,
                    score: 0,
                }
            })
            .collect();
        self.set_results(results, cx);
    }

    /// Switches to the clone prompt with an empty input (`009` R6).
    pub(crate) fn show_clone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recent_mode = false;
        self.clone_mode = true;
        self.workspace_symbols = false;
        self.add_mcp = None;
        self.write_input("", window, cx);
    }

    /// Switches to Add server's step 1, offering `places` in step 4
    /// (`051` US3).
    pub(crate) fn show_add_mcp(
        &mut self,
        places: Vec<McpPlace>,
        browser: Option<Installed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.recent_mode = false;
        self.clone_mode = false;
        self.workspace_symbols = false;
        self.add_mcp = Some(AddMcp {
            step: 1,
            kind: AddKind::Command,
            input: String::new(),
            name: String::new(),
            places,
            browser,
            error: None,
        });
        self.write_input("", window, cx);
    }

    /// Enter in steps 2 and 3, and Continue: checks the input and moves on.
    fn add_mcp_continue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx).trim().to_owned();
        let Some(add) = self.add_mcp.as_mut() else {
            return;
        };
        let next = match add.step {
            2 => coris_agent::mcp::entry_from(add.kind, &text, "").map(|_| {
                add.input = text.clone();
                coris_agent::mcp::default_name(add.kind, &text)
            }),
            3 => coris_agent::mcp::check_name(&text, &[]).map(|_| {
                add.name = text.clone();
                String::new()
            }),
            _ => return,
        };
        match next {
            Ok(input) => {
                add.step += 1;
                add.error = None;
                self.highlighted = None;
                self.write_input(&input, window, cx);
            }
            Err(error) => {
                add.error = Some(error);
                cx.notify();
            }
        }
    }

    /// A type in step 1, a place in step 4.
    fn add_mcp_choose(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(add) = self.add_mcp.as_mut() else {
            return;
        };
        match add.step {
            1 => {
                let kind = ADD_KINDS[i].0;
                if kind == AddKind::Browser
                    && let Some(browser) = &add.browser
                {
                    cx.emit(PaletteEvent::ShowMcp(browser.key.clone()));
                    return;
                }
                add.kind = kind;
                add.step = 2;
                self.highlighted = None;
                let input = match kind {
                    AddKind::Browser => coris_agent::mcp::browser::COMMAND,
                    _ => "",
                };
                self.write_input(input, window, cx);
            }
            4 => {
                let Some(place) = add.places.get(i).cloned() else {
                    return;
                };
                let entry = coris_agent::mcp::check_name(&add.name, &place.taken)
                    .and_then(|_| coris_agent::mcp::entry_from(add.kind, &add.input, &add.name));
                match entry {
                    Ok(entry) => {
                        let browser = add.kind == AddKind::Browser;
                        cx.emit(PaletteEvent::AddMcp(Box::new((entry, place, browser))))
                    }
                    Err(error) => {
                        add.error = Some(error);
                        cx.notify();
                    }
                }
            }
            _ => {}
        }
    }

    fn write_input(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.query.update(cx, |query, cx| {
            query.set_value(text, window, cx);
            query.focus(window, cx);
        });
        self.sync_placeholder(window, cx);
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

    /// The mode rows shown now: all of them on an empty Files input, those
    /// matching the text after `?`.
    fn visible_modes(&self, query: &Query) -> Vec<usize> {
        match query.scope {
            Scope::Files if query.text.is_empty() => (0..MODE_ROWS.len()).collect(),
            Scope::Help => (0..MODE_ROWS.len())
                .filter(|&i| score_text(&query.text, MODE_ROWS[i].name).is_some())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The lines of the list, in order: mode rows, then items, or the `%`
    /// row.
    fn entries(&self, cx: &App) -> Vec<Highlight> {
        if let Some(add) = &self.add_mcp {
            let text = self.text(cx);
            return match add.step {
                1 => (0..ADD_KINDS.len())
                    .filter(|&i| text.is_empty() || score_text(&text, ADD_KINDS[i].1).is_some())
                    .map(Highlight::AddChoice)
                    .collect(),
                4 => (0..add.places.len()).map(Highlight::AddChoice).collect(),
                _ => Vec::new(),
            };
        }
        if self.clone_mode {
            return coris_git::repo_name_from_url(&self.text(cx))
                .map(|_| Highlight::Clone)
                .into_iter()
                .collect();
        }
        let query = self.query_of(cx);
        let mut out: Vec<Highlight> = self
            .visible_modes(&query)
            .into_iter()
            .map(Highlight::Mode)
            .collect();
        if query.scope == Scope::Text {
            if !query.text.is_empty() {
                out.push(Highlight::Text);
            }
        } else if query.scope == Scope::Line {
            if let (Some(_), Some((line, column))) = (self.line, parse_line(&query.text)) {
                out.push(Highlight::Line(line, column));
            }
        } else if query.scope == Scope::Recent {
            out.extend(
                self.recent_rows(&query)
                    .into_iter()
                    .map(|r| Highlight::Recent(r.key.clone())),
            );
        } else {
            out.extend(self.results.iter().map(|r| Highlight::Item(r.key.clone())));
        }
        out
    }

    /// The recent folders and workspaces matching the text of `query`,
    /// best first; all of them, newest first, for an empty text.
    fn recent_rows(&self, query: &Query) -> Vec<&RecentRow> {
        let mut scored: Vec<(i32, &RecentRow)> = self
            .recent_workspaces
            .iter()
            .filter_map(|row| {
                score_text(&query.text, &format!("{} {}", row.name, row.parent))
                    .map(|score| (score, row))
            })
            .collect();
        if !query.text.is_empty() {
            scored.sort_by(|(a, _), (b, _)| b.cmp(a));
        }
        scored.into_iter().map(|(_, row)| row).collect()
    }

    /// `key` was forgotten: its row goes, and the highlight takes the next
    /// row's place (FR-013).
    pub(crate) fn remove_recent(&mut self, key: &WorkspaceKey, cx: &mut Context<Self>) {
        let before = self.entries(cx);
        let was = Highlight::Recent(key.clone());
        let at = before.iter().position(|e| e == &was);
        self.recent_workspaces.retain(|row| &row.key != key);
        let after = self.entries(cx);
        if self.highlighted.as_ref() == Some(&was) {
            self.highlighted = at
                .and_then(|at| after.get(at.min(after.len().saturating_sub(1))))
                .cloned();
        }
        self.scroll_to_highlight(&after);
        cx.notify();
    }

    /// Recomputes the results for the current query: the recents at once,
    /// a ranking on a worker thread otherwise.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if self.seen.as_ref() != Some(&text) {
            self.typed = true;
        }
        if self.seen.as_ref() != Some(&text)
            && let Some(add) = self.add_mcp.as_mut()
        {
            add.error = None;
        }
        self.seen = Some(text);
        if self.clone_mode || self.add_mcp.is_some() {
            self.generation += 1;
            self.set_results(Vec::new(), cx);
            return;
        }
        let query = self.query_of(cx);
        match query.scope {
            Scope::Line | Scope::Text | Scope::Help | Scope::Recent => {
                self.generation += 1;
                self.set_results(Vec::new(), cx);
                return;
            }
            // The servers rank their own answers; the last one stays shown
            // until the next arrives.
            Scope::WorkspaceSymbols => {
                self.generation += 1;
                if query.text.is_empty() || self.workspace_off.is_some() {
                    self.set_results(Vec::new(), cx);
                } else {
                    cx.emit(PaletteEvent::WorkspaceSymbols(query.text));
                }
                return;
            }
            Scope::Files if query.text.is_empty() => {
                self.generation += 1;
                let results = recent_order(query.scope, &self.recents, |k| self.available(k));
                self.set_results(results, cx);
                return;
            }
            Scope::Commands if query.text.is_empty() => {
                self.generation += 1;
                let all: Vec<ItemKey> = self.commands.iter().map(|c| c.key.clone()).collect();
                let results = command_order(&self.recents, &all)
                    .into_iter()
                    .map(|key| Ranked {
                        group: Group::Commands,
                        key,
                        score: 0,
                    })
                    .collect();
                self.set_results(results, cx);
                return;
            }
            _ => {}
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

    /// Shows `results`, keeping the highlight on its line when it is still
    /// listed and the text is unchanged, else on the first line (FR-006).
    fn set_results(&mut self, results: Vec<Ranked>, cx: &mut Context<Self>) {
        self.results = results;
        let entries = self.entries(cx);
        let kept = !std::mem::take(&mut self.typed)
            && self
                .highlighted
                .as_ref()
                .is_some_and(|line| entries.contains(line));
        if !kept {
            self.highlighted = entries.first().cloned();
        }
        self.scroll_to_highlight(&entries);
        cx.notify();
    }

    /// The highlighted line's index among the list's children, which
    /// include a separator after the mode rows when items follow them.
    fn scroll_to_highlight(&self, entries: &[Highlight]) {
        let Some(at) = self
            .highlighted
            .as_ref()
            .and_then(|h| entries.iter().position(|e| e == h))
        else {
            return;
        };
        let modes = entries
            .iter()
            .take_while(|e| matches!(e, Highlight::Mode(_)))
            .count();
        let separator = usize::from(modes > 0 && modes < entries.len() && at >= modes);
        self.scroll.scroll_to_item(at + separator);
    }

    fn move_highlight(&mut self, down: bool, cx: &mut Context<Self>) {
        let entries = self.entries(cx);
        if entries.is_empty() {
            return;
        }
        let at = self
            .highlighted
            .as_ref()
            .and_then(|h| entries.iter().position(|e| e == h));
        let next = match (at, down) {
            (None, _) => 0,
            (Some(at), true) => (at + 1).min(entries.len() - 1),
            (Some(at), false) => at.saturating_sub(1),
        };
        self.highlighted = Some(entries[next].clone());
        self.scroll_to_highlight(&entries);
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => self.move_highlight(false, cx),
            "down" => self.move_highlight(true, cx),
            "enter"
                if self
                    .add_mcp
                    .as_ref()
                    .is_some_and(|a| matches!(a.step, 2 | 3)) =>
            {
                self.add_mcp_continue(window, cx)
            }
            "enter" => {
                if let Some(line) = self.highlighted.clone() {
                    // Ctrl+Enter (⌘↩) opens a recent folder in a new window.
                    let new_window = event.keystroke.modifiers.secondary(cx);
                    self.choose(line, new_window, window, cx);
                }
            }
            "escape" => cx.emit(PaletteEvent::Close),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn choose(
        &mut self,
        line: Highlight,
        new_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match line {
            Highlight::Mode(i) => self.choose_mode(i, window, cx),
            Highlight::Item(key) => cx.emit(PaletteEvent::Choose(key)),
            Highlight::Recent(key) => {
                if let Some(row) = self.recent_workspaces.iter().find(|r| r.key == key) {
                    cx.emit(PaletteEvent::OpenRecent {
                        path: row.path.clone(),
                        new_window,
                    });
                }
            }
            Highlight::Text => {
                let text = self.query_of(cx).text;
                cx.emit(PaletteEvent::SearchText(text));
            }
            Highlight::Line(line, column) => cx.emit(PaletteEvent::GoToLine(line, column)),
            Highlight::Clone => cx.emit(PaletteEvent::Clone(self.text(cx).trim().to_owned())),
            Highlight::AddChoice(i) => self.add_mcp_choose(i, window, cx),
        }
    }

    /// Picking a mode row: the input takes its prefix (US4.5).
    fn choose_mode(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.highlighted = None;
        match MODE_ROWS[i].target {
            ModeTarget::Stay => self.set_query("", window, cx),
            ModeTarget::Prefix(prefix) => self.set_query(prefix, window, cx),
            ModeTarget::Recent => self.show_recent(window, cx),
        }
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

    fn row(&self, key: &ItemKey) -> Row {
        match key {
            ItemKey::File { folder, path } => {
                let folder_name = self
                    .files
                    .iter()
                    .find(|f| &f.root == folder)
                    .map(|f| f.name.to_string())
                    .unwrap_or_default();
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let detail = match path.parent() {
                    Some(parent) if !parent.as_os_str().is_empty() => {
                        format!("{folder_name} \u{b7} {}", parent.display())
                    }
                    _ => folder_name,
                };
                Row {
                    icon: RowIcon::File,
                    name: name.into(),
                    detail: detail.into(),
                    keys: "".into(),
                }
            }
            _ => self.rows.get(key).cloned().unwrap_or(Row {
                icon: RowIcon::None,
                name: "".into(),
                detail: "".into(),
                keys: "".into(),
            }),
        }
    }

    /// The tag of the first item row (design: "recently opened").
    fn tag(&self, item: usize, query: &Query) -> &'static str {
        match (item, query.scope) {
            (0, Scope::Files) if query.text.is_empty() => "recently opened",
            (0, Scope::Commands)
                if query.text.is_empty()
                    && self
                        .results
                        .first()
                        .is_some_and(|r| self.recents.contains(&r.key)) =>
            {
                "recently used"
            }
            _ => "",
        }
    }

    /// The common frame of a line: 24 high, 6 in from the panel's edge.
    fn line(id: ElementId, highlighted: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
        div()
            .id(id)
            .h(theme::room(theme::QUICK_PICK_ROW_HEIGHT, theme::TEXT_BASE))
            .mx(size(theme::SPACE_6))
            .px(size(theme::SPACE_10))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .rounded(size(theme::RADIUS_CHIP))
            .cursor_pointer()
            .whitespace_nowrap()
            .text_size(theme::text(theme::TEXT_BASE))
            .text_color(color(theme::FOREGROUND))
            .when(highlighted, |this| this.bg(color(theme::SELECTED)))
            .when(!highlighted, |this| {
                this.hover(|style| style.bg(color(theme::ELEVATED)))
            })
    }

    fn mode_element(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let row = &MODE_ROWS[i];
        let highlighted = self.highlighted == Some(Highlight::Mode(i));
        let keys = self.mode_keys.get(i).cloned().unwrap_or_default();
        Self::line(
            ElementId::Name(format!("quick-pick-mode-{i}").into()),
            highlighted,
        )
        .aria_label(row.name)
        .child(
            div()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(row.name),
        )
        .child(
            div()
                .font_family(Fonts::mono(cx))
                .text_size(theme::code(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(row.hint),
        )
        .child(div().flex_1())
        .child(key_caps(&keys, cx))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.choose(Highlight::Mode(i), false, window, cx)
        }))
        .test_support()
        .into_any_element()
    }

    fn item_element(
        &self,
        at: usize,
        key: &ItemKey,
        tag: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = self.row(key);
        let highlighted = self.highlighted == Some(Highlight::Item(key.clone()));
        let chosen = key.clone();
        Self::line(
            ElementId::Name(format!("quick-pick-row-{at}").into()),
            highlighted,
        )
        .aria_label(row.name.clone())
        .child(
            div()
                .w(size(theme::QUICK_PICK_ICON_SLOT))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .child(match row.icon {
                    RowIcon::None => div().into_any_element(),
                    RowIcon::Session => {
                        crate::widgets::dot(theme::AGENT, theme::DOT_SIZE).into_any_element()
                    }
                    RowIcon::File => codicon(Codicon::File, theme::SEARCH_ICON_SIZE, theme::MUTED)
                        .into_any_element(),
                }),
        )
        .child(
            div()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(row.name),
        )
        .child(
            div()
                .id(ElementId::Name(format!("quick-pick-detail-{at}").into()))
                .min_w_0()
                .truncate()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .aria_label(row.detail.clone())
                .child(row.detail)
                .test_support(),
        )
        .child(div().flex_1())
        .child(
            div()
                .id(ElementId::Name(format!("quick-pick-tag-{at}").into()))
                .flex_shrink_0()
                .text_size(theme::text(theme::TEXT_BRANCH))
                .text_color(color(theme::MUTED))
                .aria_label(tag)
                .child(tag)
                .test_support(),
        )
        .child(key_caps(&row.keys, cx))
        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.emit(PaletteEvent::Choose(chosen.clone()))
        }))
        .test_support()
        .into_any_element()
    }

    fn recent_element(
        &self,
        at: usize,
        row: &RecentRow,
        tag: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let highlighted = self.highlighted == Some(Highlight::Recent(row.key.clone()));
        let group = format!("quick-pick-recent-{at}");
        let (open, forget) = (row.key.clone(), row.key.clone());
        Self::line(
            ElementId::Name(format!("quick-pick-row-{at}").into()),
            highlighted,
        )
        .group(group.clone())
        .aria_label(row.name.clone())
        .child(
            div()
                .w(size(theme::QUICK_PICK_ICON_SLOT))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .child(codicon(
                    if row.workspace {
                        Codicon::RootFolder
                    } else {
                        Codicon::Folder
                    },
                    theme::SEARCH_ICON_SIZE,
                    theme::MUTED,
                )),
        )
        .child(
            div()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(row.name.clone()),
        )
        .child(
            div()
                .id(ElementId::Name(format!("quick-pick-detail-{at}").into()))
                .min_w_0()
                .truncate()
                .font_family(Fonts::mono(cx))
                .text_size(theme::code(theme::TEXT_BRANCH))
                .text_color(color(theme::MUTED))
                .aria_label(row.parent.clone())
                .child(row.parent.clone())
                .test_support(),
        )
        .child(div().flex_1())
        .child(
            div()
                .id(ElementId::Name(format!("quick-pick-tag-{at}").into()))
                .flex_shrink_0()
                .text_size(theme::text(theme::TEXT_BRANCH))
                .text_color(color(theme::MUTED))
                .aria_label(tag)
                .child(tag)
                .test_support(),
        )
        .child(
            div()
                .id(ElementId::Name(format!("quick-pick-remove-{at}").into()))
                .size(size(theme::QUICK_PICK_ICON_SLOT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_CHIP))
                .cursor_pointer()
                .opacity(if highlighted { 1. } else { 0. })
                .group_hover(group, |style| style.opacity(1.))
                .hover(|style| style.bg(color(theme::SELECTED)))
                .aria_label("Remove from Recently Opened")
                .tooltip(|window, cx| Tooltip::new("Remove from Recently Opened").build(window, cx))
                .child(codicon(
                    Codicon::Close,
                    theme::SEARCH_ICON_SIZE,
                    theme::FOREGROUND_BRIGHT,
                ))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PaletteEvent::Remove(forget.clone()));
                }))
                .test_support(),
        )
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            let new_window = event.modifiers().secondary(cx);
            this.choose(Highlight::Recent(open.clone()), new_window, window, cx)
        }))
        .test_support()
        .into_any_element()
    }

    fn text_element(&self, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let highlighted = self.highlighted == Some(Highlight::Text);
        let label = format!("Search for \u{2018}{text}\u{2019} in files");
        Self::line("quick-pick-text".into(), highlighted)
            .aria_label(label.clone())
            .child(
                div()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(label),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.choose(Highlight::Text, false, window, cx)
            }))
            .test_support()
            .into_any_element()
    }

    fn line_element(&self, line: u32, column: u32, cx: &mut Context<Self>) -> AnyElement {
        let row = Highlight::Line(line, column);
        let label = match column {
            1 => format!("Go to line {line}."),
            _ => format!("Go to line {line}, column {column}."),
        };
        Self::line(
            "quick-pick-line".into(),
            self.highlighted.as_ref() == Some(&row),
        )
        .aria_label(label.clone())
        .child(
            div()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(label),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.choose(row.clone(), false, window, cx)
        }))
        .test_support()
        .into_any_element()
    }

    /// The clone prompt's one row: "Clone from URL <text>".
    /// A choice of Add server: 34 high, icon, label and description.
    fn add_choice_element(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let highlighted = self.highlighted == Some(Highlight::AddChoice(i));
        let Some(add) = &self.add_mcp else {
            return div().into_any_element();
        };
        let mut name = None;
        let (glyph, label, detail) = match add.step {
            1 => {
                let (kind, label, detail, glyph) = ADD_KINDS[i];
                let installed = (add.browser.as_ref()).filter(|_| kind == AddKind::Browser);
                name = installed.map(|b| format!("{label}, {}", b.line));
                let detail = installed.map_or(detail.to_owned(), |b| b.line.clone());
                (glyph, label.to_owned(), detail)
            }
            _ => match add.places.get(i) {
                Some(place) => (Codicon::Folder, place.label.clone(), place.detail.clone()),
                None => return div().into_any_element(),
            },
        };
        Self::line(
            ElementId::Name(format!("mcp-add-choice-{i}").into()),
            highlighted,
        )
        .h(size(theme::MCP_ADD_CHOICE_HEIGHT))
        .aria_label(name.unwrap_or_else(|| label.clone()))
        .child(codicon(glyph, theme::ICON_SIZE_SMALL, theme::MUTED))
        .child(
            div()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(label),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(detail),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.choose(Highlight::AddChoice(i), false, window, cx)
        }))
        .test_support()
        .into_any_element()
    }

    /// Add server's title, "Step N of 4", and below the input its error.
    fn add_title(&self) -> Option<AnyElement> {
        let add = self.add_mcp.as_ref()?;
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .px(size(theme::SPACE_14))
                .pt(size(theme::SPACE_8))
                .child(
                    div()
                        .id("mcp-add-title")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(add.title())
                        .aria_label(add.title())
                        .test_support(),
                )
                .child(
                    div()
                        .id("mcp-add-step")
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(format!("Step {} of 4", add.step))
                        .aria_label(format!("Step {} of 4", add.step))
                        .test_support(),
                )
                .into_any_element(),
        )
    }

    /// Add server's footer: the hint, Cancel and Continue in steps 2 and 3.
    fn add_footer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let add = self.add_mcp.as_ref()?;
        let typing = matches!(add.step, 2 | 3);
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .h(theme::room(
                    theme::QUICK_PICK_FOOTER_BUTTON_HEIGHT,
                    theme::TEXT_BASE,
                ))
                .px(size(theme::SPACE_8))
                .flex()
                .items_center()
                .rounded(size(theme::RADIUS_CHIP))
                .cursor_pointer()
                .text_color(color(if primary {
                    theme::ON_FILL
                } else {
                    theme::FOREGROUND
                }))
                .when(primary, |b| b.bg(color(theme::PRIMARY)))
                .when(!primary, |b| b.bg(color(theme::ELEVATED)))
                .child(label)
        };
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .px(size(theme::SPACE_8))
                .py(size(theme::SPACE_5))
                .border_t_1()
                .border_color(color(theme::BORDER))
                .text_size(theme::text(theme::TEXT_BRANCH))
                .text_color(color(theme::MUTED))
                .children(add.hint().map(|hint| {
                    div()
                        .id("mcp-add-hint")
                        .min_w_0()
                        .truncate()
                        .child(hint.clone())
                        .aria_label(hint)
                        .test_support()
                }))
                .child(div().flex_1())
                .when(typing, |f| {
                    f.child(
                        button("mcp-add-cancel", "Cancel", false)
                            .on_click(
                                cx.listener(|_, _: &ClickEvent, _, cx| {
                                    cx.emit(PaletteEvent::Close)
                                }),
                            )
                            .test_support(),
                    )
                    .child(
                        button("mcp-add-continue", "Continue", true)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.add_mcp_continue(window, cx)
                            }))
                            .test_support(),
                    )
                })
                .when(!typing, |f| {
                    f.child(
                        div()
                            .id("quick-pick-esc")
                            .child(crate::widgets::key_cap("Esc", cx))
                            .test_support(),
                    )
                })
                .into_any_element(),
        )
    }

    fn clone_element(&self, cx: &mut Context<Self>) -> AnyElement {
        let highlighted = self.highlighted == Some(Highlight::Clone);
        let label = format!("Clone from URL {}", self.text(cx).trim());
        Self::line("palette-clone-url".into(), highlighted)
            .aria_label(label.clone())
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(label),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.choose(Highlight::Clone, false, window, cx)
            }))
            .test_support()
            .into_any_element()
    }

    /// One of the footer's buttons: its key, and what it opens.
    fn footer_button(
        &self,
        id: &'static str,
        binding: &str,
        label: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        open: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        div()
            .id(id)
            .h(theme::room(
                theme::QUICK_PICK_FOOTER_BUTTON_HEIGHT,
                theme::TEXT_BASE,
            ))
            .px(size(theme::SPACE_6))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_4))
            .rounded(size(theme::RADIUS_CHIP))
            .cursor_pointer()
            .whitespace_nowrap()
            .text_color(color(if active {
                theme::FOREGROUND_BRIGHT
            } else {
                theme::MUTED
            }))
            .hover(|style| style.bg(color(theme::ELEVATED)))
            .child(key_caps(&binding_label(binding), cx))
            .child(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| open(this, window, cx)))
            .test_support()
            .into_any_element()
    }
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A value set before the subscription saw it (`set_value` in tests).
        if self.seen.as_deref() != Some(self.text(cx).as_str()) {
            self.refresh(cx);
        }
        let query = self.query_of(cx);
        let entries = self.entries(cx);
        let mode = self.mode(cx);
        let modes = entries
            .iter()
            .take_while(|e| matches!(e, Highlight::Mode(_)))
            .count();
        let mut list = div()
            .id("quick-pick-list")
            .flex()
            .flex_col()
            .pb(size(theme::SPACE_4))
            .max_h(size(theme::QUICK_PICK_LIST_MAX_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        for (at, entry) in entries.iter().enumerate() {
            if at == modes && modes > 0 {
                list = list.child(
                    div()
                        .my(size(theme::QUICK_PICK_SEPARATOR_MARGIN))
                        .flex_shrink_0()
                        .border_t_1()
                        .border_color(color(theme::BORDER_STRONG)),
                );
            }
            list = list.child(match entry {
                Highlight::Mode(i) => self.mode_element(*i, cx),
                Highlight::Item(key) => {
                    let item = at - modes;
                    self.item_element(item, key, self.tag(item, &query), cx)
                }
                Highlight::Recent(key) => {
                    let item = at - modes;
                    let tag = if item == 0 && query.text.is_empty() {
                        "folders & workspaces"
                    } else {
                        ""
                    };
                    match self.recent_workspaces.iter().find(|r| &r.key == key) {
                        Some(row) => self.recent_element(item, &row.clone(), tag, cx),
                        None => div().into_any_element(),
                    }
                }
                Highlight::Text => self.text_element(&query.text, cx),
                Highlight::Line(line, column) => self.line_element(*line, *column, cx),
                Highlight::Clone => self.clone_element(cx),
                Highlight::AddChoice(i) => self.add_choice_element(*i, cx),
            });
        }
        let searching = !query.text.is_empty()
            || matches!(
                query.scope,
                Scope::Commands | Scope::Sessions | Scope::Symbols
            )
            || (query.scope == Scope::WorkspaceSymbols && self.workspace_off.is_some());
        let empty = entries.is_empty()
            && searching
            && !matches!(query.scope, Scope::Text | Scope::Line)
            && !self.clone_mode
            && self.add_mcp.is_none();
        let prompt = !self.clone_mode && self.add_mcp.is_none();
        let line_hint =
            (entries.is_empty() && prompt && query.scope == Scope::Line).then(|| match self.line {
                Some((line, lines)) => {
                    format!("Current line: {line} of {lines}. Type a line number to go to.")
                }
                None => "Open a file to go to a line.".to_owned(),
            });
        let clone_hint = entries.is_empty() && self.clone_mode;
        let empty_text = match (&self.symbols_off, &self.workspace_off, query.scope) {
            (Some(off), _, Scope::Symbols) | (_, Some(off), Scope::WorkspaceSymbols) => off.clone(),
            _ => "No matching results".to_owned(),
        };
        let add_error = self.add_mcp.as_ref().and_then(|a| a.error.clone());
        let add_title = self.add_title();
        let add_footer = self.add_footer(cx);
        let mono = self
            .add_mcp
            .as_ref()
            .is_some_and(|a| a.step == 2)
            .then(|| Fonts::mono(cx));
        div()
            .id("quick-pick")
            // Clicks in the panel must not reach the layer under it.
            .occlude()
            .w(size(theme::QUICK_PICK_WIDTH))
            .flex()
            .flex_col()
            .bg(color(theme::PANEL))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .rounded(size(theme::RADIUS_CARD))
            .shadow_lg()
            .overflow_hidden()
            .text_size(theme::text(theme::TEXT_BASE))
            .capture_key_down(
                cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.on_key(event, window, cx)
                }),
            )
            .children(add_title)
            .child(
                div()
                    .flex_shrink_0()
                    .pt(size(theme::SPACE_6))
                    .px(size(theme::SPACE_6))
                    .pb(size(theme::SPACE_5))
                    .child(
                        div()
                            .id("quick-pick-input")
                            .h(size(theme::QUICK_PICK_INPUT_HEIGHT))
                            .px(size(theme::SPACE_8))
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_4))
                            .rounded(size(theme::RADIUS_ICON_BUTTON))
                            .bg(color(theme::SUNKEN))
                            .border_1()
                            .border_color(color(theme::PRIMARY))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .when_some(mono, |d, mono| d.font_family(mono))
                                    .child(
                                        Input::new(&self.query)
                                            .appearance(false)
                                            .px_0()
                                            .text_size(theme::text(theme::TEXT_BASE)),
                                    ),
                            )
                            .test_support(),
                    ),
            )
            .children(add_error.map(|error| {
                div()
                    .id("mcp-add-error")
                    .px(size(theme::SPACE_14))
                    .pb(size(theme::SPACE_6))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::DANGER))
                    .child(error.clone())
                    .aria_label(error)
                    .test_support()
            }))
            .when(!entries.is_empty(), |this| {
                this.child(
                    div()
                        .relative()
                        .child(list.test_support())
                        .child(crate::scrollbars::top_dropdown(&self.scroll, cx)),
                )
            })
            .children(line_hint.map(|text| {
                div()
                    .id("quick-pick-line-hint")
                    .px(size(theme::SPACE_14))
                    .py(size(theme::SPACE_6))
                    .pb(size(theme::SPACE_8))
                    .text_color(color(theme::MUTED))
                    .aria_label(text.clone())
                    .child(text)
                    .test_support()
            }))
            .when(clone_hint, |this| {
                this.child(
                    div()
                        .id("palette-clone-hint")
                        .px(size(theme::SPACE_14))
                        .py(size(theme::SPACE_6))
                        .pb(size(theme::SPACE_8))
                        .text_color(color(theme::MUTED))
                        .child("Type a repository URL")
                        .test_support(),
                )
            })
            .when(empty, |this| {
                this.child(
                    div()
                        .id("quick-pick-empty")
                        .px(size(theme::SPACE_14))
                        .py(size(theme::SPACE_6))
                        .pb(size(theme::SPACE_8))
                        .text_color(color(theme::MUTED))
                        .aria_label(empty_text.clone())
                        .child(empty_text.clone())
                        .test_support(),
                )
            })
            .children(add_footer)
            .when(self.add_mcp.is_none(), |this| {
                this.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_4))
                        .px(size(theme::SPACE_8))
                        .py(size(theme::SPACE_5))
                        .border_t_1()
                        .border_color(color(theme::BORDER))
                        .text_size(theme::text(theme::TEXT_BRANCH))
                        .text_color(color(theme::MUTED))
                        .child(self.footer_button(
                            "quick-pick-footer-files",
                            FILES_KEY,
                            "files",
                            mode == Mode::Files,
                            cx,
                            |this, window, cx| this.set_query("", window, cx),
                        ))
                        .child(self.footer_button(
                            "quick-pick-footer-commands",
                            COMMANDS_KEY,
                            "commands",
                            mode == Mode::Commands,
                            cx,
                            |this, window, cx| this.set_query(">", window, cx),
                        ))
                        .child(self.footer_button(
                            "quick-pick-footer-recent",
                            RECENT_KEY,
                            "recent folders and workspaces",
                            mode == Mode::Recent,
                            cx,
                            |this, window, cx| this.show_recent(window, cx),
                        ))
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("quick-pick-esc")
                                .child(crate::widgets::key_cap("Esc", cx))
                                .test_support(),
                        ),
                )
            })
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

/// The key binding of `action` in the shell's context, as `binding_label`
/// writes it; empty when it has none.
fn binding_of(
    window: &Window,
    action: Option<fn() -> Box<dyn Action>>,
    context: &Option<KeyContext>,
    cx: &App,
) -> String {
    action
        .map(|action| binding_of_action(window, &*action(), context, cx))
        .unwrap_or_default()
}

/// The key binding of a built action, as [`binding_of`] reads it. One that
/// acts in the file editor only is shown wherever the focus is (`068`).
pub(crate) fn binding_of_action(
    window: &Window,
    action: &dyn Action,
    context: &Option<KeyContext>,
    cx: &App,
) -> String {
    let in_editor = |binding: &&KeyBinding| {
        binding
            .predicate()
            .is_some_and(|p| p.to_string() == crate::edit_commands::CONTEXT)
    };
    context
        .clone()
        .and_then(|context| {
            window.highest_precedence_binding_for_action_in_context(action, context)
        })
        .or_else(|| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let mut bindings = keymap.bindings_for_action(action).rev();
            bindings.find(in_editor).cloned()
        })
        .map(|binding| binding_label(&keystrokes_text(&binding)))
        .unwrap_or_default()
}

/// `binding`'s keys as `cmd-shift-p`, the form `binding_label` reads.
pub(crate) fn keystrokes_text(binding: &KeyBinding) -> String {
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
    /// The command center's box: opens Files mode, or closes the quick pick.
    pub(crate) fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
        } else {
            self.open_quick_pick(Mode::Files, "", window, cx);
        }
    }

    /// Ctrl Shift P: Commands mode, on `>`, open or not.
    pub(crate) fn open_palette_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_quick_pick(Mode::Commands, ">", window, cx);
    }

    /// Ctrl P: Files mode.
    pub(crate) fn open_palette_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_quick_pick(Mode::Files, "", window, cx);
    }

    /// Ctrl R: Recent mode.
    pub(crate) fn open_palette_recent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_quick_pick(Mode::Recent, "", window, cx);
    }

    /// Clone repository: the quick pick as a prompt for the URL (`009` R6).
    pub(crate) fn open_palette_clone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_none() {
            self.open_palette("", window, cx);
        }
        if let Some(palette) = self.palette.clone() {
            palette.update(cx, |p, cx| p.show_clone(window, cx));
        }
    }

    /// Add server (`051` US3): the quick pick as its four steps.
    pub(crate) fn open_add_mcp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_none() {
            self.open_palette("", window, cx);
        }
        let (places, browser) = (self.mcp_places(), self.browser_anywhere());
        if let Some(palette) = self.palette.clone() {
            palette.update(cx, |p, cx| p.show_add_mcp(places, browser, window, cx));
        }
    }

    /// Ctrl T: the symbols of every running language server (`019` US10 s2).
    pub(crate) fn open_palette_workspace_symbols(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_quick_pick(Mode::WorkspaceSymbols, "", window, cx);
    }

    /// Asks every running server for `query` and hands the answer to the
    /// palette, which drops it if the input moved on (US10 s2).
    fn ask_workspace_symbols(&mut self, query: String, cx: &mut Context<Self>) {
        let request = self.lsp.read(cx).registry.workspace_symbols(&query);
        let Some(palette) = self.palette.as_ref().map(|p| p.downgrade()) else {
            return;
        };
        cx.spawn(async move |_, cx| {
            let found: Vec<PaletteSymbol> = request
                .await
                .into_iter()
                .map(|s| PaletteSymbol {
                    kind: s.kind,
                    name: s.name,
                    path: s.location.path,
                    line: s.location.line,
                })
                .collect();
            palette
                .update(cx, |p, cx| p.set_workspace_symbols(&query, found, cx))
                .ok();
        })
        .detach();
    }

    /// Ctrl Shift O: Files mode on `@`, the symbols of the active editor.
    pub(crate) fn open_palette_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_quick_pick(Mode::Files, "@", window, cx);
    }

    /// Opens the quick pick in `mode` with `input` typed, or switches the
    /// open one to it.
    pub(crate) fn open_quick_pick(
        &mut self,
        mode: Mode,
        input: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette.is_none() {
            self.open_palette(input, window, cx);
        }
        if let Some(palette) = self.palette.clone() {
            let off = (mode == Mode::WorkspaceSymbols && self.lsp.read(cx).registry.running() == 0)
                .then(|| "No language servers are running".to_owned());
            palette.update(cx, |p, cx| match mode {
                Mode::Recent => p.show_recent(window, cx),
                Mode::WorkspaceSymbols => p.show_workspace_symbols(off, window, cx),
                _ => p.set_query(input, window, cx),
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

    /// One list at a time at the top of the window (`083` US1.11). Call it
    /// before one opens and reads the focus to give back, which must not be
    /// the field of the one that closes.
    pub(crate) fn close_top_dropdowns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        if self.picker.is_some() {
            self.close_picker(cx);
            // It does not know what had the focus.
            self.focus.focus(window, cx);
        }
        self.send_picker = None;
        self.close_theme_picker(window, cx);
        self.close_select(window, cx);
        self.close_task_prompt(window, cx);
        self.close_lsp_panel(window, cx);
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
                        icon: RowIcon::Session,
                        name: info.title.clone().into(),
                        detail: format!(
                            "session \u{b7} {} \u{b7} {}",
                            folder_name(&info.folder),
                            info.agent_name
                        )
                        .into(),
                        keys: "".into(),
                    },
                )
            })
            .collect();
        let shell_context = KeyContext::parse(editing::CONTEXT).ok();
        let mode_keys = MODE_ROWS
            .iter()
            .map(|row| binding_of(window, row.action, &shell_context, cx).into())
            .collect();
        let mut commands: Vec<(Candidate, Row)> = COMMANDS
            .iter()
            .map(|c| {
                (
                    Candidate {
                        key: ItemKey::Command(c.id.into()),
                        text: c.title(),
                        name_start: 0,
                    },
                    Row {
                        icon: RowIcon::None,
                        name: c.title().into(),
                        detail: "".into(),
                        keys: binding_of(window, c.action, &shell_context, cx).into(),
                    },
                )
            })
            .collect();
        // Every menu item, under its menu's name (`035` User Story 4); the
        // key is the action's name, which runs it.
        for entry in coris_workspace::menu::palette_entries() {
            let Ok(action) = cx.build_action(entry.action, None) else {
                continue;
            };
            let text = std::iter::once(entry.title.as_str())
                .chain(entry.aliases.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" \u{b7} ");
            commands.push((
                Candidate {
                    key: ItemKey::Command(entry.action.into()),
                    text,
                    name_start: 0,
                },
                Row {
                    icon: RowIcon::None,
                    name: entry.title.into(),
                    detail: "".into(),
                    keys: binding_of_action(window, &*action, &shell_context, cx).into(),
                },
            ));
        }
        // The tasks of the folders and the running ones (`033` User Story 5),
        // each folder's language server commands (`019`), and a new terminal in
        // each folder (`071`).
        let of_folders = self.task_commands().into_iter().chain(self.lsp_commands());
        let of_folders = of_folders.chain(self.terminal_folder_commands());
        let of_folders = of_folders.chain(self.contents_commands());
        for (id, title) in of_folders.chain(self.after_turn_commands()) {
            commands.push((
                Candidate {
                    key: ItemKey::Command(id),
                    text: title.clone(),
                    name_start: 0,
                },
                Row {
                    icon: RowIcon::None,
                    name: title.into(),
                    detail: "".into(),
                    keys: "".into(),
                },
            ));
        }
        // `@` lists the symbols of the file in the active editor tab.
        let active_file = self
            .active_doc()
            .and_then(|id| self.editors.read(cx).doc(id).map(|doc| doc.path.clone()));
        let (lsp_symbols, symbols_off) = self.lsp_palette_symbols(cx);
        let symbols = self
            .palette_symbols
            .iter()
            .chain(&lsp_symbols)
            .filter(|s| active_file.as_ref() == Some(&s.path))
            .map(symbol_item)
            .collect();
        let editors = self.editors.read(cx);
        let line = self
            .active_doc()
            .and_then(|id| editors.doc(id))
            .filter(|doc| doc.picture.as_ref().is_none_or(|p| !p.kind.is_raster()))
            .map(|doc| {
                let state = doc.state.read(cx);
                let lines = state.value().matches('\n').count() as u32 + 1;
                (state.cursor_position().line + 1, lines)
            });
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
        let open = self.workspace.key();
        let recent_workspaces = self
            .state
            .recent(RECENT_WORKSPACES)
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| Some(&entry.key) != open.as_ref())
            .map(|entry| {
                let parent = entry.path.parent().map(settings_view::short_path);
                RecentRow {
                    workspace: entry.is_workspace_file(),
                    name: if entry.is_workspace_file() {
                        format!("{} (Workspace)", entry.name)
                    } else {
                        entry.name.clone()
                    }
                    .into(),
                    parent: parent.unwrap_or_default().into(),
                    key: entry.key,
                    path: entry.path,
                }
            })
            .collect();
        Sources {
            sessions,
            commands,
            symbols,
            symbols_off,
            line,
            mode_keys,
            files,
            recents,
            recent_workspaces,
        }
    }

    fn open_palette(&mut self, initial: &str, window: &mut Window, cx: &mut Context<Self>) {
        crate::command_link::refresh(cx);
        self.close_top_dropdowns(window, cx);
        let restore = window.focused(cx).or_else(|| Some(self.focus.clone()));
        let sources = self.palette_sources(window, cx);
        let palette = cx.new(|cx| Palette::new(initial, sources, restore, window, cx));
        cx.subscribe_in(
            &palette,
            window,
            |this, _, event: &PaletteEvent, window, cx| match event {
                PaletteEvent::Close => this.close_palette(window, cx),
                PaletteEvent::Choose(key) => this.choose_palette_item(key.clone(), window, cx),
                PaletteEvent::SearchText(text) => this.search_text(text, window, cx),
                PaletteEvent::GoToLine(line, column) => {
                    this.close_palette(window, cx);
                    if let Some(id) = this.active_doc() {
                        this.jump_to(id, line - 1, column - 1, window, cx);
                    }
                }
                PaletteEvent::Clone(url) => {
                    this.close_palette(window, cx);
                    this.clone_dialog(url.clone(), window, cx);
                }
                PaletteEvent::OpenRecent { path, new_window } => {
                    this.open_recent(path.clone(), *new_window, window, cx)
                }
                PaletteEvent::Remove(key) => this.forget_recent_workspace(key, cx),
                PaletteEvent::AddMcp(add) => {
                    let (entry, place, browser) = (**add).clone();
                    this.close_palette(window, cx);
                    this.add_mcp(entry, place, browser, window, cx);
                }
                PaletteEvent::ShowMcp(key) => {
                    this.close_palette(window, cx);
                    this.show_mcp_server(key.clone(), cx);
                }
                PaletteEvent::WorkspaceSymbols(query) => {
                    this.ask_workspace_symbols(query.clone(), cx)
                }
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
                let hide = self.settings.resolve(Some(&p.root)).search.use_ignore_files;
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
        // A command that cannot run says why and leaves the quick pick open
        // (US5.2).
        if let ItemKey::Command(id) = &key
            && let Some(command) = COMMANDS.iter().find(|c| c.id == *id)
            && let Err(reason) = (command.available)(self, cx)
        {
            let message = format!("{} is not available: {reason}", command.title());
            crate::toast::show(crate::toast::Toast::note(message), window, cx);
            return;
        }
        // A menu item's command runs its action, when the menu would.
        let menu_action = match &key {
            ItemKey::Command(id) => coris_workspace::menu::palette_entries()
                .into_iter()
                .find(|e| e.action == id.as_str())
                .and_then(|e| Some((e.title, cx.build_action(e.action, None).ok()?))),
            _ => None,
        };
        if let Some((title, action)) = &menu_action
            && !window.is_action_available(&**action, cx)
        {
            let message = format!("{title} is not available now");
            crate::toast::show(crate::toast::Toast::note(message), window, cx);
            return;
        }
        // The item takes the focus it needs; the shell holds it meanwhile,
        // as the place focus was may not be shown any more (Settings).
        self.palette = None;
        self.focus.focus(window, cx);
        cx.notify();
        // A task command is of the moment: it is not kept as a recent item.
        if let ItemKey::Command(id) = &key
            && (self.run_task_command(id, window, cx)
                || self.run_lsp_command(id, window, cx)
                || self.run_terminal_folder_command(id, window, cx)
                || self.run_contents_command(id, cx)
                || self.run_after_turn_command(id, window, cx))
        {
            return;
        }
        match self.workspace.key() {
            Some(workspace) => {
                if let Err(e) = self.state.touch_palette_recent(&workspace, &key) {
                    let text = format!("Could not save the recent item: {e}");
                    crate::toast::show(crate::toast::Toast::error(text), window, cx);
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
                self.nav_sync(cx);
                let opened = self
                    .editors
                    .update(cx, |editors, cx| editors.open(&path, window, cx));
                match opened {
                    Ok(id) => {
                        self.editors.update(cx, |editors, _| {
                            editors.set_pending_line(id, line.saturating_sub(1))
                        });
                        self.select_doc(id, window, cx);
                        self.record_place(cx);
                    }
                    Err(e) => {
                        crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx)
                    }
                }
            }
            ItemKey::Command(id) => {
                if let Some(command) = COMMANDS.iter().find(|c| c.id == id) {
                    (command.run)(self, window, cx);
                } else if let Some((_, action)) = menu_action {
                    window.dispatch_action(action, cx);
                }
            }
        }
    }

    /// The quick pick over the window: a transparent layer that closes it
    /// on a click outside, and the panel under the title bar's box.
    pub(crate) fn palette_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let palette = self.palette.clone()?;
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("quick-pick-dismiss")
                        .absolute()
                        .inset_0()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.close_palette(window, cx)
                        }))
                        .test_support(),
                )
                .child(
                    div()
                        .absolute()
                        .top(size(theme::QUICK_PICK_TOP))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(palette),
                )
                .into_any_element(),
        )
    }

    /// The caret line of the file being shown goes to its place, so Back
    /// returns to where the caret was (research R17). Call it before a jump
    /// inside the file moves the caret.
    pub(crate) fn nav_sync(&mut self, cx: &App) {
        if let CenterTab::File(id) = self.center {
            let editors = self.editors.read(cx);
            let (Some(doc), Some(Place::File { path, .. })) = (editors.doc(id), self.nav.current())
            else {
                return;
            };
            if &doc.path == path {
                let line = editors.cursor_line(id, cx);
                self.nav.set_line(line);
            }
        }
    }

    /// The window now shows the active editor tab, or the selected session's
    /// chat: that is a place. Showing a place again is not (R17).
    pub(crate) fn record_place(&mut self, cx: &App) {
        if self.nav_replaying {
            return;
        }
        let place = match self.center {
            CenterTab::File(id) => {
                let editors = self.editors.read(cx);
                editors.doc(id).map(|doc| Place::File {
                    path: doc.path.clone(),
                    line: editors.cursor_line(id, cx),
                })
            }
            CenterTab::Chat => self
                .agents
                .read(cx)
                .selected_id()
                .map(|id| Place::Session(id.0.clone())),
            // Go Back returns to it from a file opened there (`080`).
            CenterTab::Results(id) => Some(Place::Results(id.0)),
            _ => None,
        };
        if let Some(place) = place {
            self.nav.visit(place);
        }
    }

    /// Whether a place can be shown now: its file exists, its session is
    /// open.
    fn place_is_live(&self, place: &Place, cx: &App) -> bool {
        match place {
            Place::File { path, .. } => path.is_file(),
            Place::Session(id) => self
                .agents
                .read(cx)
                .session(&SessionId(id.clone()))
                .is_some_and(|s| !s.info.closed),
            Place::Diff(id) => self.diffs.read(cx).tab(DiffId(*id)).is_some(),
            Place::Results(id) => self.results_tab(ResultsTabId(*id)).is_some(),
        }
    }

    /// [`BACK_KEY`] and the Back button.
    pub(crate) fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.nav_sync(cx);
        let mut history = std::mem::take(&mut self.nav);
        let place = history.back(|p| self.place_is_live(p, cx));
        self.nav = history;
        self.show_place(place, window, cx);
    }

    /// [`FORWARD_KEY`] and the Forward button.
    pub(crate) fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.nav_sync(cx);
        let mut history = std::mem::take(&mut self.nav);
        let place = history.forward(|p| self.place_is_live(p, cx));
        self.nav = history;
        self.show_place(place, window, cx);
    }

    fn show_place(&mut self, place: Option<Place>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = place else { return };
        self.nav_replaying = true;
        match place {
            Place::File { path, line } => {
                match self
                    .editors
                    .update(cx, |editors, cx| editors.open(&path, window, cx))
                {
                    Ok(id) => {
                        self.editors
                            .update(cx, |editors, _| editors.set_pending_line(id, line));
                        self.select_doc(id, window, cx);
                    }
                    Err(e) => {
                        crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx)
                    }
                }
            }
            Place::Session(id) => self.select_session(&SessionId(id), window, cx),
            Place::Results(id) => {
                let id = ResultsTabId(id);
                self.select_center(CenterTab::Results(id), cx);
                if let Some(tab) = self.results_tab(id) {
                    window.focus(&tab.read(cx).focus.clone(), cx);
                }
            }
            Place::Diff(id) => {
                let id = DiffId(id);
                self.select_center(CenterTab::Diff(id), cx);
                if let Some(tab) = self.diffs.read(cx).tab(id) {
                    window.focus(&tab.focus.clone(), cx);
                }
            }
        }
        self.nav_replaying = false;
        cx.notify();
    }

    /// A recent folder or workspace was chosen: it replaces this window's
    /// workspace after the unsaved tabs are settled, or opens in a window of
    /// its own (US6.3). Nothing in it is run (FR-014).
    pub(crate) fn open_recent(
        &mut self,
        path: PathBuf,
        new_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette = None;
        self.focus.focus(window, cx);
        cx.notify();
        if new_window {
            // Already shown by a window (this one included): that one comes
            // forward (`036` FR-004).
            crate::windows::open_in_new_window(path, cx);
        } else {
            self.open_path_or_notify(&path, window, cx);
        }
    }

    /// × on a recent row: it leaves the list; nothing on disk is touched
    /// (FR-013).
    fn forget_recent_workspace(&mut self, key: &WorkspaceKey, cx: &mut Context<Self>) {
        if let Err(e) = self.state.forget_recent(key) {
            self.error_toast(format!("Could not forget the recent entry: {e}"), cx);
        }
        if let Some(palette) = self.palette.clone() {
            palette.update(cx, |p, cx| p.remove_recent(key, cx));
        }
    }

    /// `%` and Enter: shows the Search view with the text searched.
    fn search_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self.focus.focus(window, cx);
        self.find_in_workspace(&searching::FindInWorkspace, window, cx);
        let text = text.to_owned();
        self.search
            .update(cx, |search, cx| search.set_query(&text, window, cx));
        cx.notify();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use coris_agent::testing::Script;
    use coris_workspace::{RecentWorkspace, Workspace, WorkspaceKey};
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use super::*;
    use crate::agent_sessions::window_tests::{open_with, repo, selected, start, wait_until};
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::startup::Boot;
    use crate::tests::open_boot;
    use crate::{CenterTab, RightTab};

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
                .expect("the quick pick is open")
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

    /// The item rows' names, top to bottom.
    fn rows(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        let mut names = Vec::new();
        while present(cx, o.window, &format!("quick-pick-row-{}", names.len())) {
            let id = format!("quick-pick-row-{}", names.len());
            names.push(label(cx, o.window, &id));
        }
        names
    }

    /// The mode rows' names, top to bottom.
    fn modes(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        let mut names = Vec::new();
        for i in 0..MODE_ROWS.len() {
            let id = format!("quick-pick-mode-{i}");
            if present(cx, o.window, &id) {
                names.push(label(cx, o.window, &id));
            }
        }
        names
    }

    fn highlighted(cx: &mut TestAppContext, o: &Opened) -> Option<Highlight> {
        palette(cx, o).read_with(cx, |p, _| p.highlighted.clone())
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

    fn nav(cx: &mut TestAppContext, o: &Opened) -> (bool, bool) {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            (shell.nav.can_back(), shell.nav.can_forward())
        })
    }

    /// The caret of the file shown, as the status bar reads it.
    fn caret(cx: &mut TestAppContext, o: &Opened) -> Option<(u32, u32)> {
        cx.update(|cx| o.shell.read(cx).cursor_position(cx))
    }

    fn project(proj: &Path) {
        write(proj, "src/refund.rs", "fn refund() {}\n");
        write(proj, "src/other.rs", "");
        let body: String = (1..=20).map(|i| format!("// line {i}\n")).collect();
        write(proj, "orders.rs", &body);
        write(proj, "models.rs", &body);
        let long: String = (1..=80).map(|i| format!("// line {i}\n")).collect();
        write(proj, "long.rs", &long);
        write(proj, ".gitignore", "target/\n");
        write(proj, "target/refund_build.rs", "");
    }

    /// Gives the shell the design's sample symbols, in `proj`, and one far
    /// down `long.rs`.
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
                    .chain([PaletteSymbol {
                        kind: "fn".into(),
                        name: "far_away".into(),
                        path: proj.join("long.rs"),
                        line: 50,
                    }])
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
    fn ctrl_p_opens_the_quick_pick_and_escape_gives_focus_back(cx: &mut TestAppContext) {
        let o = open(cx);
        open_file(cx, &o, o.proj().join("orders.rs"));
        assert!(editor_focused(cx, &o));
        press(cx, &o, FILES_KEY);
        assert!(present(cx, o.window, "quick-pick"));
        assert!(input_focused(cx, &o));
        let (panel, input) = with(cx, o.window, |w, _| {
            (
                w.find("quick-pick").bounds(),
                w.find("quick-pick-input").bounds(),
            )
        });
        assert_eq!(panel.size.width, gpui_kit::px(theme::QUICK_PICK_WIDTH));
        assert_eq!(panel.origin.y, gpui_kit::px(theme::QUICK_PICK_TOP));
        let centre = (gpui_kit::px(theme::WINDOW_WIDTH) - panel.size.width) / 2.;
        assert!((panel.origin.x - centre).abs() <= gpui_kit::px(1.));
        assert_eq!(
            input.size.height,
            gpui_kit::px(theme::QUICK_PICK_INPUT_HEIGHT)
        );
        assert!(present(cx, o.window, "quick-pick-esc"));
        assert!(present(cx, o.window, "quick-pick-footer-files"));

        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "quick-pick"));
        assert!(editor_focused(cx, &o), "focus is back in the editor");
    }

    #[gpui_kit::test]
    fn ctrl_k_opens_nothing(cx: &mut TestAppContext) {
        let o = open(cx);
        let key = if cfg!(target_os = "macos") {
            "cmd-k"
        } else {
            "ctrl-k"
        };
        press(cx, &o, key);
        assert!(!present(cx, o.window, "quick-pick"));
    }

    #[gpui_kit::test]
    fn the_command_center_names_the_workspace_and_opens_the_quick_pick(cx: &mut TestAppContext) {
        let o = open(cx);
        assert_eq!(label(cx, o.window, "command-center-box"), "proj");
        assert!(present(cx, o.window, "nav-back"));
        assert!(present(cx, o.window, "nav-forward"));
        assert_eq!(nav(cx, &o), (false, false));
        let (back, forward, command_box) = with(cx, o.window, |w, _| {
            (
                w.find("nav-back").bounds(),
                w.find("nav-forward").bounds(),
                w.find("command-center-box").bounds(),
            )
        });
        for button in [back, forward] {
            assert_eq!(button.size.width, gpui_kit::px(theme::NAV_BUTTON_SIZE));
            assert_eq!(button.size.height, gpui_kit::px(theme::NAV_BUTTON_SIZE));
        }
        assert_eq!(
            command_box.size.width,
            gpui_kit::px(theme::COMMAND_FIELD_WIDTH)
        );
        assert_eq!(command_box.size.height, gpui_kit::px(theme::FIELD_HEIGHT));

        click(cx, o.window, "command-center-box");
        assert!(present(cx, o.window, "quick-pick"));
        click(cx, o.window, "quick-pick-dismiss");
        assert!(!present(cx, o.window, "quick-pick"));
    }

    #[gpui_kit::test]
    fn a_saved_workspace_reads_with_its_kind_and_no_folder_says_so(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let boot = Boot::for_test(Workspace::default(), &dir.path().join("user"));
        let (window, shell) = open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        let o = Opened { window, shell, dir };
        assert_eq!(label(cx, o.window, "command-center"), "No workspace open");

        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("shop");
        write(&folder, "a.rs", "");
        let mut workspace = Workspace::single(folder);
        let file = dir.path().join("platform.coris-workspace");
        workspace.save_as(&file).unwrap();
        let boot = Boot::for_test(
            Workspace::open_file(&file).unwrap(),
            &dir.path().join("user"),
        );
        let (window, shell) = open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        let o = Opened { window, shell, dir };
        assert_eq!(
            label(cx, o.window, "command-center-box"),
            "platform (Workspace)"
        );
    }

    #[gpui_kit::test]
    fn an_empty_input_lists_the_modes_then_the_recent_items(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
        assert_eq!(
            modes(cx, &o),
            [
                "Go to File",
                "Show and Run Commands",
                "Search for Text",
                "Go to Session",
                "Go to Symbol in Editor",
                "Go to Line",
                "Open Recent",
                "More",
            ]
        );
        assert_eq!(rows(cx, &o), Vec::<String>::new());
        assert_eq!(highlighted(cx, &o), Some(Highlight::Mode(0)));
        let mode = with(cx, o.window, |w, _| w.find("quick-pick-mode-0").bounds());
        assert_eq!(mode.size.height, gpui_kit::px(theme::QUICK_PICK_ROW_HEIGHT));

        for name in ["other", "refund.rs"] {
            type_query(cx, &o, name);
            press(cx, &o, "enter");
            press(cx, &o, FILES_KEY);
        }
        assert_eq!(rows(cx, &o), ["refund.rs", "other.rs"], "newest first");
        assert_eq!(label(cx, o.window, "quick-pick-tag-0"), "recently opened");
        assert_eq!(label(cx, o.window, "quick-pick-tag-1"), "");
        assert_eq!(
            label(cx, o.window, "quick-pick-detail-0"),
            "proj \u{b7} src"
        );
    }

    #[gpui_kit::test]
    fn typing_hides_the_modes_ranks_and_enter_opens_the_file(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "refund");
        assert_eq!(modes(cx, &o), Vec::<String>::new());
        assert_eq!(
            rows(cx, &o),
            ["refund.rs"],
            "symbols and commands are not in Files"
        );
        assert_eq!(
            label(cx, o.window, "quick-pick-detail-0"),
            "proj \u{b7} src"
        );
        assert_eq!(label(cx, o.window, "quick-pick-tag-0"), "");
        let row = with(cx, o.window, |w, _| w.find("quick-pick-row-0").bounds());
        assert_eq!(row.size.height, gpui_kit::px(theme::QUICK_PICK_ROW_HEIGHT));

        press(cx, &o, "enter");
        assert!(!present(cx, o.window, "quick-pick"));
        assert_eq!(shown_file(cx, &o), o.proj().join("src/refund.rs"));
    }

    #[gpui_kit::test]
    fn down_crosses_from_the_mode_rows_to_the_items(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "other");
        press(cx, &o, "enter");
        press(cx, &o, FILES_KEY);
        for _ in 0..MODE_ROWS.len() {
            press(cx, &o, "down");
        }
        let proj = o.proj();
        let item = ItemKey::File {
            folder: proj.clone(),
            path: "src/other.rs".into(),
        };
        assert_eq!(highlighted(cx, &o), Some(Highlight::Item(item)));
        press(cx, &o, "up");
        assert_eq!(
            highlighted(cx, &o),
            Some(Highlight::Mode(MODE_ROWS.len() - 1))
        );
        press(cx, &o, "down");
        press(cx, &o, "enter");
        assert_eq!(shown_file(cx, &o), proj.join("src/other.rs"));
    }

    #[gpui_kit::test]
    fn a_click_on_a_row_opens_it(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "other");
        click(cx, o.window, "quick-pick-row-0");
        assert!(!present(cx, o.window, "quick-pick"));
        assert_eq!(shown_file(cx, &o), o.proj().join("src/other.rs"));
    }

    #[gpui_kit::test]
    fn nothing_matches_shows_one_line(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "zzzqqq");
        assert!(present(cx, o.window, "quick-pick-empty"));
        assert_eq!(rows(cx, &o), Vec::<String>::new());
    }

    #[gpui_kit::test]
    fn the_highlighted_row_stays_in_view(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            for i in 0..40 {
                write(proj, &format!("many/item{i:02}.rs"), "");
            }
        });
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "item");
        assert_eq!(rows(cx, &o).len(), 40);
        for _ in 0..30 {
            press(cx, &o, "down");
        }
        let (list, row) = with(cx, o.window, |w, _| {
            (
                w.find("quick-pick-list").bounds(),
                w.find("quick-pick-row-30").bounds(),
            )
        });
        assert!(row.origin.y >= list.origin.y, "{row:?} in {list:?}");
        assert!(
            row.bottom() <= list.bottom() + gpui_kit::px(1.),
            "{row:?} in {list:?}"
        );
    }

    /// `083` US2.1, 2.4–2.6.
    #[gpui_kit::test]
    fn a_long_list_has_a_scrollbar_that_only_scrolls(cx: &mut TestAppContext) {
        use crate::scrollbars::tests::{bounds, drag_scrolls};
        let o = open_proj(cx, |proj| {
            for i in 0..40 {
                write(proj, &format!("many/item{i:02}.rs"), "");
            }
        });
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "item");
        let input = bounds(cx, o.window, "quick-pick-input");
        let footer = bounds(cx, o.window, "quick-pick-esc");
        drag_scrolls(cx, o.window, "quick-pick-list", "quick-pick-row-0");
        assert_eq!(rows(cx, &o).len(), 40, "still open, nothing chosen");
        assert!(input_focused(cx, &o));
        assert_eq!(bounds(cx, o.window, "quick-pick-input"), input);
        assert_eq!(bounds(cx, o.window, "quick-pick-esc"), footer);

        // One row: no scrollbar takes the press at its right edge.
        type_query(cx, &o, "item07");
        assert_eq!(rows(cx, &o).len(), 1);
        let row = bounds(cx, o.window, "quick-pick-row-0");
        let edge = gpui_kit::point(row.size.width - gpui_kit::px(3.), row.size.height / 2.);
        with(cx, o.window, |w, cx| {
            w.click_at("quick-pick-row-0", edge, cx)
        });
        cx.run_until_parked();
        assert!(shown_file(cx, &o).ends_with("many/item07.rs"));
    }

    #[gpui_kit::test]
    fn sessions_and_files_share_one_list_and_enter_selects_a_session(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", project);
        let id = start(cx, &o, "Add refund endpoint");
        let other = start(cx, &o, "Fix flaky cart test");
        assert_eq!(selected(cx, &o), other);
        open_file(cx, &o, o.proj().join("orders.rs"));
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "refund");
        let names = rows(cx, &o);
        assert!(
            names.contains(&"Add refund endpoint".to_owned()),
            "{names:?}"
        );
        assert!(names.contains(&"refund.rs".to_owned()), "{names:?}");
        type_query(cx, &o, "add ref");
        assert_eq!(rows(cx, &o)[0], "Add refund endpoint");
        let detail = label(cx, o.window, "quick-pick-detail-0");
        assert!(
            detail.starts_with("session \u{b7} proj \u{b7} Fake"),
            "{detail}"
        );
        press(cx, &o, "enter");
        assert_eq!(selected(cx, &o), id);
        assert_eq!(center(cx, &o), CenterTab::Chat);
    }

    #[gpui_kit::test]
    fn picking_a_mode_row_types_its_prefix(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", project);
        start(cx, &o, "Add refund endpoint");
        start(cx, &o, "Fix flaky cart test");
        press(cx, &o, FILES_KEY);
        click(cx, o.window, "quick-pick-mode-3");
        assert_eq!(query_text(cx, &o), "#");
        assert_eq!(rows(cx, &o), ["Add refund endpoint", "Fix flaky cart test"]);
        assert_eq!(modes(cx, &o), Vec::<String>::new());
        assert!(input_focused(cx, &o));

        type_query(cx, &o, "");
        click(cx, o.window, "quick-pick-mode-1");
        assert_eq!(query_text(cx, &o), ">");
        type_query(cx, &o, "");
        click(cx, o.window, "quick-pick-mode-0");
        assert_eq!(query_text(cx, &o), "");
        assert_eq!(modes(cx, &o).len(), MODE_ROWS.len());
    }

    #[gpui_kit::test]
    fn the_symbol_prefix_lists_the_active_editors_symbols_only(cx: &mut TestAppContext) {
        let o = open(cx);
        open_file(cx, &o, o.proj().join("orders.rs"));
        press(cx, &o, SYMBOL_KEY);
        assert_eq!(query_text(cx, &o), "@");
        assert_eq!(rows(cx, &o), ["refund_order"]);
        assert_eq!(
            label(cx, o.window, "quick-pick-detail-0"),
            "fn \u{b7} orders.rs:11"
        );
        press(cx, &o, "enter");
        assert_eq!(shown_file(cx, &o), o.proj().join("orders.rs"));
        assert_eq!(caret(cx, &o), Some((11, 1)));

        // With no editor tab the command is disabled (`035` FR-007).
        let o = open(cx);
        press(cx, &o, SYMBOL_KEY);
        assert!(!present(cx, o.window, "quick-pick"));
    }

    #[gpui_kit::test]
    fn the_text_prefix_hands_the_query_to_the_search_view(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "%");
        assert!(!present(cx, o.window, "quick-pick-text"), "needs a text");
        type_query(cx, &o, "%refund");
        assert!(present(cx, o.window, "quick-pick-text"));
        assert_eq!(
            label(cx, o.window, "quick-pick-text"),
            "Search for \u{2018}refund\u{2019} in files"
        );
        press(cx, &o, "enter");
        assert!(!present(cx, o.window, "quick-pick"));
        let (right, query) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            (
                shell.right,
                shell.search.read(cx).input.read(cx).value().to_string(),
            )
        });
        assert_eq!(right, RightTab::Search);
        assert_eq!(query, "refund");
    }

    #[gpui_kit::test]
    fn the_help_prefix_lists_the_modes_again(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "other");
        assert_eq!(modes(cx, &o), Vec::<String>::new());
        type_query(cx, &o, "?");
        assert_eq!(modes(cx, &o).len(), MODE_ROWS.len());
        type_query(cx, &o, "?sess");
        assert_eq!(modes(cx, &o), ["Go to Session"]);
    }

    #[gpui_kit::test]
    fn go_back_and_forward_walk_the_places_across_files(cx: &mut TestAppContext) {
        let o = open(cx);
        open_file(cx, &o, o.proj().join("orders.rs"));
        open_file(cx, &o, o.proj().join("models.rs"));
        assert_eq!(nav(cx, &o), (true, false));

        press(cx, &o, BACK_KEY);
        assert_eq!(shown_file(cx, &o), o.proj().join("orders.rs"));
        assert_eq!(
            nav(cx, &o),
            (false, true),
            "showing a place records nothing"
        );
        press(cx, &o, FORWARD_KEY);
        assert_eq!(shown_file(cx, &o), o.proj().join("models.rs"));
        click(cx, o.window, "nav-back");
        assert_eq!(shown_file(cx, &o), o.proj().join("orders.rs"));
        click(cx, o.window, "nav-forward");
        assert_eq!(shown_file(cx, &o), o.proj().join("models.rs"));
        click(cx, o.window, "nav-forward");
        assert_eq!(
            shown_file(cx, &o),
            o.proj().join("models.rs"),
            "nowhere ahead"
        );
    }

    #[gpui_kit::test]
    fn at_lists_the_language_servers_symbols_of_the_active_file(cx: &mut TestAppContext) {
        use coris_lsp::testing::Script;
        use serde_json::json;

        use crate::lsp::tests::{act, fake_only, open_lsp, wait};
        let range = |l0: u32, c0: u32, l1: u32, c1: u32| {
            json!({ "start": { "line": l0, "character": c0 },
                    "end": { "line": l1, "character": c1 } })
        };
        let script = Script::default().reply(
            "textDocument/documentSymbol",
            json!([{ "name": "Order", "kind": 23, "range": range(0, 0, 3, 1),
                     "selectionRange": range(0, 7, 0, 12),
                     "children": [{ "name": "total", "kind": 6, "range": range(2, 2, 2, 14),
                                    "selectionRange": range(2, 5, 2, 10) }] }]),
        );
        let o = open_lsp(cx, fake_only(), true, &script);
        write(&o.proj(), "c.txt", "struct Order {\n\n  fn total() {}\n}\n");
        open_file(cx, &o, o.proj().join("c.txt"));
        let shell = o.shell.clone();
        let path = o.proj().join("c.txt");
        wait(cx, "symbols", move |cx| {
            cx.update(|cx| shell.read(cx).lsp.read(cx).symbols.contains_key(&path))
        });
        act(cx, &o, |s, w, cx| s.open_palette_symbols(w, cx));
        type_query(cx, &o, "@to");
        assert_eq!(rows(cx, &o), ["total"]);
        press(cx, &o, "enter");
        assert_eq!(caret(cx, &o).map(|(line, _)| line), Some(3));
    }

    /// `019` US10 s2: Ctrl T asks every running server; the newest query
    /// wins and Enter jumps to the symbol.
    #[gpui_kit::test]
    fn ctrl_t_lists_the_workspace_symbols_of_running_servers(cx: &mut TestAppContext) {
        use coris_lsp::testing::Script;
        use serde_json::json;

        use crate::lsp::tests::{act, fake_only, open_lsp, received, wait};
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        let target = o.proj().join("c.txt");
        let at = |line: u32| {
            json!({ "start": { "line": line, "character": 7 },
                    "end": { "line": line, "character": 20 } })
        };
        let uri = format!("file://{}", target.display());
        let script = Script::default().reply(
            "workspace/symbol",
            json!([{ "name": "RefundRequest", "kind": 23,
                     "location": { "uri": uri, "range": at(2) } }]),
        );
        let given = script.clone();
        act(cx, &o, move |s, _, cx| {
            s.set_lsp_launcher(
                coris_lsp::Launcher::Fake(std::sync::Arc::new(move |_| given.clone())),
                cx,
            )
        });
        write(&o.proj(), "c.txt", "one\ntwo\nstruct RefundRequest;\n");
        open_file(cx, &o, o.proj().join("a.txt"));
        received(cx, &script, "initialized", 1);

        press(cx, &o, crate::menus::WORKSPACE_SYMBOL_KEY);
        assert_eq!(
            palette(cx, &o).read_with(cx, |p, cx| p.mode(cx)),
            Mode::WorkspaceSymbols
        );
        cx.simulate_input(o.window.into(), "Refund");
        let recorder = script.recorder.clone();
        wait(cx, "asked for Refund", move |_| {
            recorder
                .with("workspace/symbol")
                .iter()
                .any(|m| m["params"]["query"] == "Refund")
        });
        let window = o.window;
        wait(cx, "the answer", move |cx| {
            present(cx, window, "quick-pick-row-0")
        });
        assert_eq!(rows(cx, &o), ["RefundRequest"]);

        // An answer for an older query is dropped.
        let palette = palette(cx, &o);
        let stale = PaletteSymbol {
            kind: "struct".into(),
            name: "Old".into(),
            path: target.clone(),
            line: 1,
        };
        palette.update(cx, |p, cx| p.set_workspace_symbols("Ref", vec![stale], cx));
        cx.run_until_parked();
        assert_eq!(rows(cx, &o), ["RefundRequest"]);

        press(cx, &o, "enter");
        assert_eq!(shown_file(cx, &o), target);
        assert_eq!(caret(cx, &o).map(|(line, _)| line), Some(3));
        assert_eq!(nav(cx, &o), (true, false), "the jump is a place");
    }

    /// US10 s4: with no server running, Ctrl T says so and starts nothing.
    #[gpui_kit::test]
    fn ctrl_t_says_when_no_language_server_runs(cx: &mut TestAppContext) {
        let script = coris_lsp::testing::Script::default();
        let o = crate::lsp::tests::open_lsp(cx, serde_json::json!({}), true, &script);
        press(cx, &o, crate::menus::WORKSPACE_SYMBOL_KEY);
        assert_eq!(
            label(cx, o.window, "quick-pick-empty"),
            "No language servers are running"
        );
        cx.simulate_input(o.window.into(), "Refund");
        assert_eq!(
            label(cx, o.window, "quick-pick-empty"),
            "No language servers are running"
        );
        assert!(script.recorder.messages().is_empty(), "nothing starts");
    }

    #[gpui_kit::test]
    fn at_says_when_the_folder_has_no_language_server(cx: &mut TestAppContext) {
        use crate::lsp::tests::{act, open_lsp};
        let o = open_lsp(
            cx,
            serde_json::json!({}),
            true,
            &coris_lsp::testing::Script::default(),
        );
        open_file(cx, &o, o.proj().join("a.txt"));
        act(cx, &o, |s, w, cx| s.open_palette_symbols(w, cx));
        type_query(cx, &o, "@x");
        assert_eq!(
            label(cx, o.window, "quick-pick-empty"),
            "Language servers are off for proj"
        );
    }

    #[gpui_kit::test]
    fn a_far_jump_in_one_file_is_a_place_and_back_returns_to_the_caret(cx: &mut TestAppContext) {
        let o = open(cx);
        open_file(cx, &o, o.proj().join("long.rs"));
        assert_eq!(nav(cx, &o), (false, false));
        press(cx, &o, SYMBOL_KEY);
        type_query(cx, &o, "@");
        // `far_away` is on line 50 of 80; the caret was on line 1.
        assert_eq!(rows(cx, &o), ["far_away"]);
        press(cx, &o, "enter");
        assert_eq!(caret(cx, &o), Some((50, 1)));
        assert_eq!(nav(cx, &o), (true, false));

        press(cx, &o, BACK_KEY);
        assert_eq!(caret(cx, &o), Some((1, 1)));
        press(cx, &o, FORWARD_KEY);
        assert_eq!(caret(cx, &o), Some((50, 1)));
    }

    #[gpui_kit::test]
    fn caret_moves_by_click_or_key_are_places_across_files(cx: &mut TestAppContext) {
        let o = open(cx);
        open_file(cx, &o, o.proj().join("long.rs"));
        // The caret goes to line 40 (index 39), as a click would put it.
        let state = cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            let CenterTab::File(id) = o.shell.read(cx).center else {
                panic!("no file is shown");
            };
            editors.doc(id).unwrap().state.clone()
        });
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| {
                s.set_cursor_position(gpui_kit::component::input::Position::new(39, 0), window, cx)
            })
        })
        .unwrap();
        press(cx, &o, "right");
        open_file(cx, &o, o.proj().join("orders.rs"));

        press(cx, &o, BACK_KEY);
        assert_eq!(shown_file(cx, &o), o.proj().join("long.rs"));
        assert_eq!(caret(cx, &o).map(|c| c.0), Some(40));
        press(cx, &o, BACK_KEY);
        assert_eq!(shown_file(cx, &o), o.proj().join("long.rs"));
        assert_eq!(caret(cx, &o).map(|c| c.0), Some(1));
    }

    #[gpui_kit::test]
    fn a_session_is_a_place_and_a_deleted_file_is_skipped(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", project);
        let id = start(cx, &o, "Add refund endpoint");
        open_file(cx, &o, o.proj().join("orders.rs"));
        open_file(cx, &o, o.proj().join("models.rs"));
        let shell = o.shell.clone();
        let session = id.clone();
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |shell, cx| shell.select_session(&session, w, cx))
        });
        cx.run_until_parked();
        assert_eq!(center(cx, &o), CenterTab::Chat);

        // Showing the chat left no focused element; keys need one.
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            let handle = shell.read(cx).focus.clone();
            handle.focus(w, cx)
        });
        press(cx, &o, BACK_KEY);
        assert_eq!(shown_file(cx, &o), o.proj().join("models.rs"));
        std::fs::remove_file(o.proj().join("models.rs")).unwrap();
        press(cx, &o, BACK_KEY);
        assert_eq!(
            shown_file(cx, &o),
            o.proj().join("orders.rs"),
            "models.rs is gone"
        );
    }

    #[gpui_kit::test]
    fn a_new_workspace_forgets_the_places(cx: &mut TestAppContext) {
        let o = open(cx);
        open_file(cx, &o, o.proj().join("orders.rs"));
        open_file(cx, &o, o.proj().join("models.rs"));
        assert_eq!(nav(cx, &o), (true, false));
        let other = tempfile::tempdir().unwrap();
        let shell = o.shell.clone();
        let workspace = Workspace::single(other.path().to_path_buf());
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |shell, cx| shell.open_workspace(workspace, w, cx))
        });
        cx.run_until_parked();
        assert_eq!(nav(cx, &o), (false, false));
    }

    /// Every command's row, in table order: "Category: Name", then the
    /// language server commands of the folder (`019`).
    pub(crate) fn command_rows() -> Vec<String> {
        COMMANDS
            .iter()
            .filter(|c| c.id != INSTALL_COMMAND && c.id != UNINSTALL_COMMAND)
            .map(PaletteCommand::title)
            .chain(
                coris_workspace::menu::palette_entries()
                    .into_iter()
                    .map(|e| e.title),
            )
            .chain(
                ["turn on", "turn off", "restart"]
                    .map(|verb| format!("Language servers: {verb} for proj")),
            )
            .chain(["New Terminal in Folder: proj".to_owned()])
            .chain(["Show What This Folder Brings: proj".to_owned()])
            .chain(
                ["Off \u{b7} in use", "Changed Packages", "All Tests"]
                    .map(|c| format!("Run Tests After Each Turn: proj \u{203a} {c}")),
            )
            // The one that applies comes last (`058`).
            .chain(["Shell Command: Install 'coris' command in PATH".to_owned()])
            .collect()
    }

    /// The commands `query` lists in the palette.
    pub(crate) fn command_rows_for(
        cx: &mut TestAppContext,
        o: &Opened,
        query: &str,
    ) -> Vec<String> {
        press(cx, o, FILES_KEY);
        type_query(cx, o, &format!(">{query}"));
        let found = rows(cx, o);
        press(cx, o, "escape");
        found
    }

    /// `084` US2.1, US2.2.
    #[gpui_kit::test]
    fn renamed_commands_are_found_by_both_names(cx: &mut TestAppContext) {
        let o = open(cx);
        for (query, title) in [
            ("find all references", "Go: Find All References"),
            ("go to references", "Go: Find All References"),
            (
                "change all occurrences",
                "Selection: Select All Occurrences",
            ),
            ("toggle file blame", "View: File Blame"),
        ] {
            let found = command_rows_for(cx, &o, query);
            assert_eq!(found.first().map(String::as_str), Some(title), "{query}");
        }
    }

    #[gpui_kit::test]
    fn the_prefix_greater_than_lists_commands_and_runs_one(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, ">open settings");
        assert_eq!(modes(cx, &o), Vec::<String>::new());
        assert_eq!(rows(cx, &o), ["Preferences: Open Settings"]);
        press(cx, &o, "enter");
        assert_eq!(center(cx, &o), CenterTab::Settings);
    }

    #[gpui_kit::test]
    fn ctrl_shift_p_opens_on_every_command_as_category_and_name(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, COMMANDS_KEY);
        assert!(present(cx, o.window, "quick-pick"));
        assert_eq!(query_text(cx, &o), ">");
        assert_eq!(rows(cx, &o), command_rows());
        assert_eq!(rows(cx, &o)[0], "Session: Go to Next Waiting Session");
        assert_eq!(label(cx, o.window, "quick-pick-tag-0"), "", "none used yet");
        assert!(input_focused(cx, &o));
        // The footer's Commands button is the active one.
        assert_eq!(
            palette(cx, &o).read_with(cx, |p, cx| p.mode(cx)),
            Mode::Commands
        );

        type_query(cx, &o, "abc");
        press(cx, &o, COMMANDS_KEY);
        assert!(present(cx, o.window, "quick-pick"));
        assert_eq!(query_text(cx, &o), ">");
    }

    #[gpui_kit::test]
    fn a_command_shows_its_binding_and_the_last_used_comes_first(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, COMMANDS_KEY);
        let keys = palette(cx, &o).read_with(cx, |p, _| {
            p.rows[&ItemKey::Command("app.open_settings".into())]
                .keys
                .clone()
        });
        assert_eq!(keys.as_ref(), binding_label(settings_view::SETTINGS_KEY));

        type_query(cx, &o, ">split right");
        press(cx, &o, "enter");
        assert!(cx.update(|cx| o.shell.read(cx).split.is_some()));
        press(cx, &o, COMMANDS_KEY);
        assert_eq!(rows(cx, &o)[0], "View: Split Right", "used last, so first");
        assert_eq!(label(cx, o.window, "quick-pick-tag-0"), "recently used");
        assert_eq!(label(cx, o.window, "quick-pick-tag-1"), "");
        assert_eq!(
            rows(cx, &o)[1],
            "Session: Go to Next Waiting Session",
            "then the table"
        );
    }

    #[gpui_kit::test]
    fn a_command_that_cannot_run_says_so_and_leaves_the_quick_pick_open(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, COMMANDS_KEY);
        type_query(cx, &o, ">split right");
        press(cx, &o, "enter");
        assert!(cx.update(|cx| o.shell.read(cx).split.is_some()));
        press(cx, &o, COMMANDS_KEY);
        type_query(cx, &o, ">split right");
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "quick-pick"), "still open");
        assert!(cx.update(|cx| o.shell.read(cx).split.is_some()));
        // Nothing was recorded for it: Back has no place either.
        type_query(cx, &o, ">go: back");
        assert_eq!(rows(cx, &o)[0], "Go: Back");
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "quick-pick"));
        assert_eq!(nav(cx, &o), (false, false));
    }

    #[gpui_kit::test]
    fn backspace_on_the_prefix_returns_to_files_mode(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, COMMANDS_KEY);
        assert_eq!(modes(cx, &o), Vec::<String>::new());
        press(cx, &o, "backspace");
        assert_eq!(query_text(cx, &o), "");
        assert_eq!(modes(cx, &o).len(), MODE_ROWS.len());
        assert_eq!(
            palette(cx, &o).read_with(cx, |p, cx| p.mode(cx)),
            Mode::Files
        );
        // Typing the prefix goes to Commands mode again.
        type_query(cx, &o, ">");
        assert_eq!(
            palette(cx, &o).read_with(cx, |p, cx| p.mode(cx)),
            Mode::Commands
        );
    }

    #[gpui_kit::test]
    fn show_graph_is_listed_in_a_repository_and_unavailable_without_one(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, COMMANDS_KEY);
        type_query(cx, &o, ">graph");
        assert_eq!(rows(cx, &o), ["View: Git Graph"]);
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "quick-pick"), "no repository here");
        assert_ne!(center(cx, &o), CenterTab::Graph);

        let o = open_proj(cx, repo);
        wait_until(cx, "the git panel to find the repository", |cx| {
            cx.update(|cx| !o.shell.read(cx).git.read(cx).repos.is_empty())
        });
        press(cx, &o, COMMANDS_KEY);
        type_query(cx, &o, ">graph");
        assert_eq!(rows(cx, &o), ["View: Git Graph"]);
        press(cx, &o, "enter");
        assert_eq!(center(cx, &o), CenterTab::Graph);
    }

    /// Every menu item is a command; one that is not built yet says so,
    /// a second name finds the item, and the others run (035 US2).
    #[gpui_kit::test]
    fn the_menu_items_are_commands(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, COMMANDS_KEY);
        type_query(cx, &o, ">git: pull");
        assert_eq!(rows(cx, &o)[0], "Git: Pull");
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "quick-pick"), "not built yet");

        type_query(cx, &o, ">file: new session");
        assert_eq!(rows(cx, &o)[0], "Session: New Session");

        type_query(cx, &o, ">view: search");
        assert_eq!(rows(cx, &o)[0], "View: Search");
        press(cx, &o, "enter");
        assert!(!present(cx, o.window, "quick-pick"));
        assert_eq!(cx.update(|cx| o.shell.read(cx).right), RightTab::Search);
    }

    #[gpui_kit::test]
    fn go_commands_open_the_other_modes_and_walk_the_history(cx: &mut TestAppContext) {
        let o = open(cx);
        open_file(cx, &o, o.proj().join("orders.rs"));
        open_file(cx, &o, o.proj().join("models.rs"));
        press(cx, &o, COMMANDS_KEY);
        type_query(cx, &o, ">go: back");
        press(cx, &o, "enter");
        assert!(!present(cx, o.window, "quick-pick"));
        assert_eq!(shown_file(cx, &o), o.proj().join("orders.rs"));

        press(cx, &o, COMMANDS_KEY);
        type_query(cx, &o, ">go to session");
        press(cx, &o, "enter");
        assert_eq!(query_text(cx, &o), "#");
    }

    /// Puts folders and a workspace file in the recent list, `alpha` oldest.
    /// Returns their paths in that order.
    fn seed_recent(cx: &mut TestAppContext, o: &Opened) -> [PathBuf; 3] {
        let code = o.dir.path().join("code");
        let alpha = code.join("alpha");
        let beta = code.join("beta");
        let shop = code.join("shop.coris-workspace");
        write(&alpha, "a.rs", "");
        write(&beta, "b.rs", "");
        std::fs::write(&shop, r#"{ "folders": [ { "path": "alpha" } ] }"#).unwrap();
        let entry = |name: &str, path: &PathBuf, key: WorkspaceKey, at: i64| RecentWorkspace {
            key,
            path: path.clone(),
            name: name.into(),
            folder_count: 1,
            opened_at: at,
        };
        let entries = [
            entry("alpha", &alpha, WorkspaceKey::folder(&alpha), 1),
            entry("shop", &shop, WorkspaceKey::file(&shop), 2),
            entry("beta", &beta, WorkspaceKey::folder(&beta), 3),
        ];
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            for e in &entries {
                shell.state.touch_recent(e).unwrap();
            }
        });
        [alpha, shop, beta]
    }

    fn recent_names(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        cx.update(|cx| {
            o.shell
                .read(cx)
                .state
                .recent(20)
                .unwrap()
                .into_iter()
                .map(|e| e.name)
                .collect()
        })
    }

    /// Types into the input without leaving the mode.
    fn type_in_mode(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let palette = palette(cx, o);
        let text = text.to_owned();
        with(cx, o.window, move |w, cx| {
            palette.update(cx, |p, cx| p.write_input(&text, w, cx))
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn ctrl_r_lists_recent_folders_and_workspaces_without_the_open_one(cx: &mut TestAppContext) {
        let o = open(cx);
        seed_recent(cx, &o);
        // The open workspace is in the list too, and is left out.
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            crate::startup::touch_recent(&shell.state, &shell.workspace).unwrap();
        });
        press(cx, &o, RECENT_KEY);
        assert!(present(cx, o.window, "quick-pick"));
        assert_eq!(modes(cx, &o), Vec::<String>::new());
        assert_eq!(
            rows(cx, &o),
            ["proj", "beta", "shop (Workspace)", "alpha"][1..]
        );
        assert_eq!(
            label(cx, o.window, "quick-pick-tag-0"),
            "folders & workspaces"
        );
        assert_eq!(label(cx, o.window, "quick-pick-tag-1"), "");
        assert_eq!(
            label(cx, o.window, "quick-pick-detail-0"),
            o.dir.path().join("code").display().to_string()
        );
        assert_eq!(
            palette(cx, &o).read_with(cx, |p, cx| p.mode(cx)),
            Mode::Recent
        );
        assert!(input_focused(cx, &o));
    }

    #[gpui_kit::test]
    fn recent_mode_opens_from_the_mode_row_the_footer_and_the_command(cx: &mut TestAppContext) {
        let o = open(cx);
        seed_recent(cx, &o);
        press(cx, &o, FILES_KEY);
        click(cx, o.window, "quick-pick-mode-6");
        assert_eq!(rows(cx, &o).len(), 3);
        click(cx, o.window, "quick-pick-footer-files");
        assert_eq!(modes(cx, &o).len(), MODE_ROWS.len());
        click(cx, o.window, "quick-pick-footer-recent");
        assert_eq!(rows(cx, &o).len(), 3);
        press(cx, &o, "escape");

        press(cx, &o, COMMANDS_KEY);
        type_query(cx, &o, ">open recent");
        press(cx, &o, "enter");
        assert_eq!(rows(cx, &o).len(), 3);
    }

    #[gpui_kit::test]
    fn typing_filters_recent_entries_by_name_and_path(cx: &mut TestAppContext) {
        let o = open(cx);
        seed_recent(cx, &o);
        press(cx, &o, RECENT_KEY);
        // The newest row, beta, is highlighted; typing moves the highlight to
        // the best match even though beta still matches.
        assert_eq!(rows(cx, &o)[0], "beta");
        type_in_mode(cx, &o, "a");
        assert_eq!(rows(cx, &o)[0], "alpha");
        assert_eq!(
            highlighted(cx, &o),
            palette(cx, &o).read_with(cx, |p, cx| p.entries(cx).first().cloned())
        );
        // The best match comes first; the temporary folder's random name may
        // let the others match through their path.
        type_in_mode(cx, &o, "sho");
        assert_eq!(rows(cx, &o)[0], "shop (Workspace)");
        assert_eq!(
            label(cx, o.window, "quick-pick-tag-0"),
            "",
            "only when unfiltered"
        );
        // The path counts: all three live under `code`.
        type_in_mode(cx, &o, "code");
        assert_eq!(rows(cx, &o).len(), 3);
        type_in_mode(cx, &o, "zzzqqq");
        assert!(present(cx, o.window, "quick-pick-empty"));
        // A prefix is plain text here.
        type_in_mode(cx, &o, ">beta");
        assert_eq!(rows(cx, &o), Vec::<String>::new());
    }

    #[gpui_kit::test]
    fn the_cross_forgets_an_entry_and_touches_nothing_on_disk(cx: &mut TestAppContext) {
        let o = open(cx);
        let [alpha, _, beta] = seed_recent(cx, &o);
        press(cx, &o, RECENT_KEY);
        assert_eq!(rows(cx, &o)[0], "beta");
        click(cx, o.window, "quick-pick-remove-0");
        assert!(present(cx, o.window, "quick-pick"), "stays open");
        assert_eq!(rows(cx, &o), ["shop (Workspace)", "alpha"]);
        assert!(!recent_names(cx, &o).contains(&"beta".to_owned()));
        assert!(beta.join("b.rs").is_file(), "nothing on disk was touched");
        assert!(alpha.is_dir());
        assert_eq!(
            highlighted(cx, &o),
            palette(cx, &o).read_with(cx, |p, cx| p.entries(cx).first().cloned()),
            "the highlight is on a row that is left"
        );
    }

    #[gpui_kit::test]
    fn enter_on_a_recent_folder_replaces_the_workspace(cx: &mut TestAppContext) {
        let o = open(cx);
        let [alpha, ..] = seed_recent(cx, &o);
        open_file(cx, &o, o.proj().join("orders.rs"));
        press(cx, &o, RECENT_KEY);
        type_in_mode(cx, &o, "alpha");
        press(cx, &o, "enter");
        assert!(!present(cx, o.window, "quick-pick"));
        let root = cx.update(|cx| o.shell.read(cx).workspace.projects[0].root.clone());
        assert_eq!(
            std::fs::canonicalize(root).unwrap(),
            std::fs::canonicalize(alpha).unwrap()
        );
        assert_eq!(nav(cx, &o), (false, false), "the places are forgotten");
        assert_eq!(recent_names(cx, &o)[0], "alpha", "and it is the newest now");
    }

    #[gpui_kit::test]
    fn opening_a_recent_folder_asks_about_unsaved_tabs_first(cx: &mut TestAppContext) {
        let o = open(cx);
        let [alpha, ..] = seed_recent(cx, &o);
        open_file(cx, &o, o.proj().join("orders.rs"));
        let CenterTab::File(id) = center(cx, &o) else {
            panic!("no file is shown");
        };
        let state = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone()
        });
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| s.insert("// unsaved\n", window, cx))
        })
        .unwrap();
        cx.run_until_parked();

        press(cx, &o, RECENT_KEY);
        type_in_mode(cx, &o, "alpha");
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "dialog-discard"), "asks first");
        assert_eq!(cx.update(|cx| o.shell.read(cx).workspace.name()), "proj");
        click(cx, o.window, "dialog-discard");
        let root = cx.update(|cx| o.shell.read(cx).workspace.projects[0].root.clone());
        assert_eq!(
            std::fs::canonicalize(root).unwrap(),
            std::fs::canonicalize(alpha).unwrap()
        );
    }

    #[gpui_kit::test]
    fn ctrl_enter_on_a_recent_folder_opens_it_in_a_new_window(cx: &mut TestAppContext) {
        use crate::windows::Windows;
        let o = open(cx);
        let [alpha, ..] = seed_recent(cx, &o);
        open_file(cx, &o, o.proj().join("orders.rs"));
        let CenterTab::File(id) = center(cx, &o) else {
            panic!("no file is shown");
        };
        let state = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone()
        });
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| s.insert("// unsaved\n", window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| Windows::count(cx)), 1);

        press(cx, &o, RECENT_KEY);
        type_in_mode(cx, &o, "alpha");
        press(cx, &o, "secondary-enter");
        // A second window shows it; this one is as it was, with no question
        // about its unsaved file.
        assert_eq!(cx.update(|cx| Windows::count(cx)), 2);
        let key = WorkspaceKey::folder(&alpha);
        assert!(cx.update(|cx| Windows::showing(&key, None, cx).is_some()));
        assert!(!present(cx, o.window, "dialog-discard"));
        assert_eq!(cx.update(|cx| o.shell.read(cx).workspace.name()), "proj");
        assert_eq!(center(cx, &o), CenterTab::File(id));
    }

    #[gpui_kit::test]
    fn a_click_on_a_recent_row_opens_it(cx: &mut TestAppContext) {
        let o = open(cx);
        let [alpha, ..] = seed_recent(cx, &o);
        press(cx, &o, RECENT_KEY);
        type_in_mode(cx, &o, "alpha");
        click(cx, o.window, "quick-pick-row-0");
        let root = cx.update(|cx| o.shell.read(cx).workspace.projects[0].root.clone());
        assert_eq!(
            std::fs::canonicalize(root).unwrap(),
            std::fs::canonicalize(alpha).unwrap()
        );
    }

    #[gpui_kit::test]
    fn a_recent_path_that_is_gone_warns_and_stays_listed(cx: &mut TestAppContext) {
        let o = open(cx);
        let [alpha, ..] = seed_recent(cx, &o);
        std::fs::remove_dir_all(&alpha).unwrap();
        press(cx, &o, RECENT_KEY);
        type_in_mode(cx, &o, "alpha");
        press(cx, &o, "enter");
        let name = cx.update(|cx| o.shell.read(cx).workspace.name());
        assert_eq!(name, "proj", "the workspace did not change");
        assert!(recent_names(cx, &o).contains(&"alpha".to_owned()));
        press(cx, &o, RECENT_KEY);
        assert!(rows(cx, &o).contains(&"alpha".to_owned()));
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
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "checkout");
        assert_eq!(rows(cx, &o), ["checkout.rs"]);
        assert_eq!(label(cx, o.window, "quick-pick-detail-0"), "web \u{b7} src");
        press(cx, &o, "enter");
        let web = std::fs::canonicalize(o.dir.path().join("web")).unwrap();
        assert_eq!(shown_file(cx, &o), web.join("src/checkout.rs"));

        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "lib.rs");
        assert_eq!(rows(cx, &o), ["lib.rs", "lib.rs"]);
        let mut details = vec![
            label(cx, o.window, "quick-pick-detail-0"),
            label(cx, o.window, "quick-pick-detail-1"),
        ];
        details.sort();
        assert_eq!(details, ["api \u{b7} src", "web \u{b7} src"]);
    }

    #[gpui_kit::test]
    fn a_file_at_the_folders_root_shows_only_the_folder(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "orders");
        assert_eq!(rows(cx, &o), ["orders.rs"]);
        assert_eq!(label(cx, o.window, "quick-pick-detail-0"), "proj");
    }

    #[gpui_kit::test]
    fn ignored_files_are_not_listed(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "refund_build");
        assert_eq!(rows(cx, &o), Vec::<String>::new());
        assert!(present(cx, o.window, "quick-pick-empty"));
    }

    #[gpui_kit::test]
    fn a_late_batch_keeps_the_highlight_on_its_item(cx: &mut TestAppContext) {
        let o = open(cx);
        press(cx, &o, FILES_KEY);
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
        press(cx, &o, FILES_KEY);
        press(cx, &o, "escape");
        let cached = cx.update(|cx| o.shell.read(cx).file_index.len());
        assert_eq!(cached, 1);
        write(&o.proj(), "src/added.rs", "");
        press(cx, &o, FILES_KEY);
        type_query(cx, &o, "added");
        assert_eq!(rows(cx, &o), ["added.rs"], "the new walk replaced the list");
    }
}
