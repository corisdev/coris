//! The application menus (`035-menu-bar`): the actions of the items that had
//! none, the menus handed to the platform from `coris_workspace::menu`, and
//! the handlers that make an item act.
//!
//! An item is enabled when its action has a handler on the focus path,
//! which is what macOS asks each time a menu opens (research R2): `Shell`
//! registers each handler below only while its item can act, and the items
//! of features not built have none.

use std::path::PathBuf;

use coris_project::references::AskedKind;
use coris_settings::Scope;
use coris_workspace::menu::{self, Contents, Item, Platform, Source};
use coris_workspace::{StateStore, WorkspaceKey};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Div, InteractiveElement as _, KeyBinding, MenuItem, OsAction, Stateful,
    SystemMenuType, Window, actions,
};

use crate::lsp::Show;
use crate::session_menu::{self, Item as SessionItem};
use crate::settings_view::SettingsSection;
use crate::windows::AppState;
use crate::{RightTab, Shell};

actions!(
    menu,
    [
        About,
        AddCursorAbove,
        AddCursorBelow,
        AddCursorsToLineEnds,
        AddFolder,
        AddNextOccurrence,
        AgentsAndUsage,
        CheckForUpdates,
        CheckInBrowser,
        SendToSession,
        SendResultsNow,
        StopAllParts,
        ArchiveParts,
        CheckoutTo,
        ClearConversation,
        ClearTerminal,
        CloseFolder,
        CloseWindow,
        Commit,
        CommitStaged,
        CompactConversation,
        CopyLineDown,
        CopyLineUp,
        CopyTranscript,
        CreatePullRequest,
        Documentation,
        DraftCommitMessage,
        DuplicateSelection,
        ExpandSelection,
        ExportMarkdown,
        Fetch,
        FindAllImplementations,
        FollowAgent,
        FormatDocument,
        FormatSelection,
        GitSettings,
        GoToBracket,
        GoToDefinition,
        GoToImplementations,
        GoToLine,
        GoToReferences,
        GoToSession,
        GoToSymbolInWorkspace,
        GoToTypeDefinition,
        InstallCommand,
        KeyboardShortcuts,
        KillTerminal,
        LastEditLocation,
        MoveLineDown,
        MoveLineUp,
        NewFile,
        NewWindow,
        NextChange,
        NextProblem,
        OpenFile,
        OpenFolder,
        OpenSideChat,
        OpenView,
        OpenWorkspace,
        PeekDefinition,
        PeekReferences,
        PreviousChange,
        PreviousProblem,
        Pull,
        PullRebase,
        Push,
        PushForce,
        Quit,
        ReleaseNotes,
        RenameSession,
        Replace,
        ReplaceInFiles,
        ReportIssue,
        RevertFile,
        ReviewChanges,
        RunActiveFile,
        RunLastTask,
        RunSelectedText,
        RunTask,
        SaveAll,
        SaveAs,
        SaveWithoutFormatting,
        SaveWorkspaceAs,
        SelectAllOccurrences,
        SessionHistory,
        ShowCallHierarchy,
        ShowExplorer,
        ShowProblems,
        ShowRunningTasks,
        ShowSearch,
        ShowSourceControl,
        ShowTasks,
        ShowTests,
        ShowTimeline,
        ShowUsage,
        ShrinkSelection,
        SplitDown,
        SplitLeft,
        SplitTerminal,
        StopTask,
        Sync,
        ToggleAutoSave,
        ToggleBlockComment,
        ToggleColumnSelection,
        ToggleDeveloperTools,
        ToggleFullScreen,
        ToggleLineComment,
        ToggleMinimap,
        ToggleRenderWhitespace,
        ToggleStatusBar,
        UninstallCommand,
        ViewLogs,
        Welcome,
    ]
);

/// File › Open Recent: the entry at `index` of the menu last sent.
#[derive(Clone, PartialEq, gpui_kit::Action)]
#[action(namespace = menu, no_json)]
pub struct OpenRecentEntry {
    pub index: usize,
}

/// Session › New Session in Folder: the workspace folder at `index`.
#[derive(Clone, PartialEq, gpui_kit::Action)]
#[action(namespace = menu, no_json)]
pub struct NewSessionInFolder {
    pub index: usize,
}

/// Terminal › New Terminal in Folder: the workspace folder at `index`.
#[derive(Clone, PartialEq, gpui_kit::Action)]
#[action(namespace = menu, no_json)]
pub struct NewTerminalInFolder {
    pub index: usize,
}

/// File › Preferences: the Settings page at `index` of
/// [`SettingsSection::ALL`].
#[derive(Clone, PartialEq, gpui_kit::Action)]
#[action(namespace = menu, no_json)]
pub struct OpenSettingsPage {
    pub index: usize,
}

/// ⇧⌘W / Ctrl Shift W, and ⌘Q / Ctrl Q (contracts/menus.md).
pub(crate) const CLOSE_WINDOW_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-shift-w"
} else {
    "ctrl-shift-w"
};
pub(crate) const QUIT_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-q"
} else {
    "ctrl-q"
};
/// File › New Window (`036`).
pub(crate) const NEW_WINDOW_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-shift-n"
} else {
    "ctrl-shift-n"
};
/// "Show hover" at the cursor (`019` US4.2): ⌘K ⌘I / Ctrl K Ctrl I.
pub(crate) const SHOW_HOVER_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-k cmd-i"
} else {
    "ctrl-k ctrl-i"
};
/// Go › Go to Symbol in Workspace… (`019` US10, research R10).
pub(crate) const WORKSPACE_SYMBOL_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-t"
} else {
    "ctrl-t"
};
/// Session › Open Side Chat (`029` R9).
pub(crate) const SIDE_CHAT_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-shift-;"
} else {
    "ctrl-shift-;"
};

/// Go to Implementations, as in VS Code.
const IMPLEMENTATIONS_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-f12"
} else {
    "ctrl-f12"
};

const DOCUMENTATION_URL: &str = "https://github.com/shoaldev/coris#readme";
const ISSUE_URL: &str = "https://github.com/shoaldev/coris/issues/new";
const RECENT_IN_MENU: usize = 10;

pub(crate) fn init(cx: &mut App) {
    init_window_menus(cx);
    crate::windows::init(cx);
    crate::peek::init(cx);
    let text = Some(crate::edit_commands::CONTEXT);
    let diff = Some(crate::review_diff::CONTEXT);
    cx.bind_keys([
        KeyBinding::new(CLOSE_WINDOW_KEY, CloseWindow, None),
        KeyBinding::new(NEW_WINDOW_KEY, NewWindow, None),
        KeyBinding::new(SIDE_CHAT_KEY, OpenSideChat, None),
        KeyBinding::new("f8", NextProblem, Some(crate::editing::CONTEXT)),
        KeyBinding::new("shift-f8", PreviousProblem, Some(crate::editing::CONTEXT)),
        KeyBinding::new("f12", GoToDefinition, Some(crate::editing::CONTEXT)),
        KeyBinding::new(
            IMPLEMENTATIONS_KEY,
            GoToImplementations,
            Some(crate::editing::CONTEXT),
        ),
        // Of two keys the menus show the last (`084` R7).
        KeyBinding::new(
            "shift-alt-f12",
            GoToReferences,
            Some(crate::editing::CONTEXT),
        ),
        KeyBinding::new("shift-f12", GoToReferences, Some(crate::editing::CONTEXT)),
        // Not in the whole window: they type a letter elsewhere (`078` R9).
        // The menus show the last.
        KeyBinding::new("alt-f12", PeekDefinition, Some(crate::peek::CONTEXT)),
        KeyBinding::new("alt-f12", PeekDefinition, diff),
        KeyBinding::new("alt-f12", PeekDefinition, text),
        KeyBinding::new("shift-alt-h", ShowCallHierarchy, diff),
        KeyBinding::new("shift-alt-h", ShowCallHierarchy, text),
        KeyBinding::new(WORKSPACE_SYMBOL_KEY, GoToSymbolInWorkspace, None),
        KeyBinding::new(
            "ctrl-space",
            gpui_kit::base::input::ShowCompletions,
            Some("Input"),
        ),
        KeyBinding::new(
            SHOW_HOVER_KEY,
            gpui_kit::base::input::ShowHover,
            Some("Input"),
        ),
        KeyBinding::new(QUIT_KEY, Quit, None),
    ]);
}

fn release_notes_url() -> String {
    format!(
        "https://github.com/shoaldev/coris/releases/tag/v{}",
        env!("CARGO_PKG_VERSION")
    )
}

pub(crate) fn platform() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::Macos
    } else {
        Platform::Other
    }
}

/// What the menus show that changes: compared before each `set_menus`
/// (research R6).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MenuState {
    /// The toggles that are on, by action name.
    pub checks: Vec<&'static str>,
    /// Recent folders and workspaces: label and path, newest first.
    pub recent: Vec<(String, PathBuf)>,
    /// The workspace folders' names.
    pub folders: Vec<String>,
    /// There is nothing to install for the `coris` command (`058`).
    pub command_installed: bool,
}

/// The GPUI menus of `platform`'s layout with `state` filled in.
pub(crate) fn build(platform: Platform, state: &MenuState, cx: &App) -> Vec<gpui_kit::Menu> {
    menu::for_platform(platform)
        .into_iter()
        .map(|(m, items)| {
            let mut items: Vec<MenuItem> = items
                .iter()
                .filter_map(|item| menu_item(item, state, cx))
                .collect();
            if m.name == menu::CORIS.name {
                // The system's Services submenu, before Quit.
                let at = items.len().saturating_sub(1);
                items.splice(
                    at..at,
                    [
                        MenuItem::os_submenu("Services", SystemMenuType::Services),
                        MenuItem::separator(),
                    ],
                );
            }
            gpui_kit::Menu::new(m.name).items(items)
        })
        .collect()
}

fn menu_item(item: &Item, state: &MenuState, cx: &App) -> Option<MenuItem> {
    match *item {
        Item::Separator => Some(MenuItem::separator()),
        Item::Action { label, action, .. } | Item::Toggle { label, action, .. } => {
            let built = cx.build_action(action, None).ok()?;
            let os_action = match action {
                "input::Undo" => Some(OsAction::Undo),
                "input::Redo" => Some(OsAction::Redo),
                "input::Cut" => Some(OsAction::Cut),
                "input::Copy" => Some(OsAction::Copy),
                "input::Paste" => Some(OsAction::Paste),
                "input::SelectAll" => Some(OsAction::SelectAll),
                _ => None,
            };
            Some(MenuItem::Action {
                name: label.into(),
                action: built,
                os_action,
                checked: state.checks.contains(&action),
                disabled: action == menu::INSTALL_COMMAND && state.command_installed,
            })
        }
        Item::Submenu {
            label, contents, ..
        } => {
            let sub = gpui_kit::Menu::new(label);
            Some(MenuItem::submenu(match contents {
                Contents::Fixed(items) => {
                    sub.items(items.iter().filter_map(|item| menu_item(item, state, cx)))
                }
                Contents::Dynamic(source) => sub.items(dynamic(source, state)),
                Contents::Off => sub.disabled(true),
            }))
        }
    }
}

fn dynamic(source: Source, state: &MenuState) -> Vec<MenuItem> {
    match source {
        Source::Recent => {
            let mut items: Vec<MenuItem> = state
                .recent
                .iter()
                .enumerate()
                .map(|(index, (label, _))| {
                    MenuItem::action(label.clone(), OpenRecentEntry { index })
                })
                .collect();
            if !items.is_empty() {
                items.push(MenuItem::separator());
            }
            items.push(MenuItem::action("More\u{2026}", crate::palette::OpenRecent));
            items
        }
        Source::Folders => state
            .folders
            .iter()
            .enumerate()
            .map(|(index, name)| MenuItem::action(name.clone(), NewSessionInFolder { index }))
            .collect(),
        Source::TerminalFolders => state
            .folders
            .iter()
            .enumerate()
            .map(|(index, name)| MenuItem::action(name.clone(), NewTerminalInFolder { index }))
            .collect(),
        Source::SettingsPages => SettingsSection::ALL
            .iter()
            .enumerate()
            .map(|(index, page)| MenuItem::action(page.label(), OpenSettingsPage { index }))
            .collect(),
    }
}

/// The menus last handed to the platform, whichever window sent them.
#[derive(Default)]
pub(crate) struct MenusSent(Option<MenuState>);

impl MenusSent {
    /// The Open Recent entries last sent: label and path.
    pub fn recent(&self) -> &[(String, PathBuf)] {
        self.0.as_ref().map_or(&[], |s| s.recent.as_slice())
    }
}

impl gpui_kit::Global for MenusSent {}

/// The recent folders and workspaces of the Open Recent submenu, other than
/// the one open (`open`).
fn recent_entries(state: &StateStore, open: Option<&WorkspaceKey>) -> Vec<(String, PathBuf)> {
    state
        .recent(RECENT_IN_MENU + 1)
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| Some(&entry.key) != open)
        .take(RECENT_IN_MENU)
        .map(|entry| {
            let label = if entry.is_workspace_file() {
                format!("{} (Workspace)", entry.name)
            } else {
                entry.name.clone()
            };
            (label, entry.path)
        })
        .collect()
}

/// Sends `state` to the platform unless it is what was sent last.
fn send_menus(state: MenuState, cx: &mut App) {
    if cx
        .try_global::<MenusSent>()
        .is_some_and(|sent| sent.0.as_ref() == Some(&state))
    {
        return;
    }
    cx.set_menus(build(platform(), &state, cx));
    cx.set_global(MenusSent(Some(state)));
}

/// With no window left the menus show nothing of any workspace; the recent
/// list stays, for Open Recent (`036` FR-012).
pub(crate) fn init_window_menus(cx: &mut App) {
    cx.on_window_closed(|cx, _| {
        if !cx.windows().is_empty() {
            return;
        }
        let Some(app) = cx.try_global::<AppState>() else {
            return;
        };
        let state = MenuState {
            recent: recent_entries(&app.state, None),
            command_installed: crate::command_link::is_installed(cx),
            ..Default::default()
        };
        send_menus(state, cx);
    })
    .detach();
}

impl Shell {
    /// What the menus show now.
    pub(crate) fn menu_state(&self, cx: &App) -> MenuState {
        let mut checks = Vec::new();
        let editor = self.editor_settings();
        if editor.word_wrap {
            checks.push("editor::ToggleWordWrap");
        }
        if editor.render_whitespace {
            checks.push("menu::ToggleRenderWhitespace");
        }
        if editor.auto_save != coris_settings::AutoSave::Off {
            checks.push("menu::ToggleAutoSave");
        }
        if self.blame.gutter {
            checks.push("editor::ToggleFileBlame");
        }
        if !self.sessions_hidden {
            checks.push("shell::ToggleSessionsSidebar");
        }
        let right_shown = self
            .split
            .as_ref()
            .map_or(!self.right_hidden, |s| s.sidebar);
        if right_shown {
            checks.push("shell::ToggleRightSidebar");
        }
        if self
            .agents
            .read(cx)
            .selected()
            .is_some_and(|s| s.info.follow)
        {
            checks.push("menu::FollowAgent");
        }
        MenuState {
            checks,
            recent: recent_entries(&self.state, self.workspace.key().as_ref()),
            folders: self
                .workspace
                .projects
                .iter()
                .map(|p| p.name.clone())
                .collect(),
            command_installed: crate::command_link::is_installed(cx),
        }
    }

    /// Hands the menus to the platform when what they show has changed. Only
    /// the active window does: the menus are the focused window's (`036`
    /// FR-010).
    pub(crate) fn sync_menus(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !window.is_window_active() {
            return;
        }
        let state = self.menu_state(cx);
        send_menus(state, cx);
    }

    /// The handlers of the menu items this module owns, each only while its
    /// item can act (contracts/menus.md, "When").
    pub(crate) fn menu_handlers(&self, el: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let has_workspace = !self.workspace.projects.is_empty();
        let has_tasks = self
            .tasks
            .folders
            .iter()
            .any(|f| f.sources.iter().any(|s| !s.tasks.is_empty()));
        let has_last_task =
            self.tasks.runs.last().is_some_and(|key| {
                coris_project::tasks::find_task(&self.tasks.folders, key).is_some()
            });
        let has_running_task = self.tasks.runs.running().next().is_some();
        let has_problem = self.active_doc().is_some_and(|id| {
            self.editors
                .read(cx)
                .doc(id)
                .is_some_and(|d| !self.lsp.read(cx).registry.diagnostics(&d.path).is_empty())
        });
        let agents = self.agents.read(cx);
        let selected = agents.selected();
        let turn = selected.is_some_and(|s| s.info.state.is_live_turn());
        let can_mark_done = selected.is_some_and(|s| !s.info.done);
        // Session › Review Changes: once the session changed a file (`030`).
        let can_review = selected.is_some_and(|s| !s.review.turns().is_empty());
        let can_check = self.checkable(cx).is_some();
        let selected_chat = selected.is_some();
        let parts = selected.map_or(Vec::new(), |s| {
            session_menu::parts_items(agents, &s.info.id)
        });
        let side_chat = agents
            .selected_id()
            .is_some_and(|id| agents.offers_side_chat(id));
        let el = self.edit_handlers(el, cx);
        let in_diff = matches!(self.center, crate::CenterTab::Diff(_));
        let el = self.test_handlers(el, cx);
        self.terminal_handlers(el, cx)
            .on_action(
                cx.listener(|this, _: &OpenFolder, window, cx| this.open_folder_dialog(window, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenWorkspace, window, cx| {
                this.open_workspace_dialog(window, cx)
            }))
            .on_action(cx.listener(|this, entry: &OpenRecentEntry, window, cx| {
                let path = cx
                    .try_global::<MenusSent>()
                    .and_then(|sent| sent.0.as_ref())
                    .and_then(|s| s.recent.get(entry.index))
                    .map(|(_, path)| path.clone());
                if let Some(path) = path {
                    this.open_recent(path, false, window, cx);
                }
            }))
            .on_action(cx.listener(|this, page: &OpenSettingsPage, window, cx| {
                if let Some(section) = SettingsSection::ALL.get(page.index) {
                    this.open_settings(cx);
                    this.select_settings_section(*section, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                this.close_window(window, cx);
            }))
            .on_action(cx.listener(|this, _: &GitSettings, window, cx| {
                this.open_settings(cx);
                this.select_settings_section(SettingsSection::Git, window, cx);
            }))
            .on_action(cx.listener(|this, _: &KeyboardShortcuts, window, cx| {
                this.open_settings(cx);
                this.select_settings_section(SettingsSection::Keymap, window, cx);
            }))
            .on_action(cx.listener(|this, _: &AgentsAndUsage, window, cx| {
                this.open_settings(cx);
                this.select_settings_section(SettingsSection::Agents, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CheckForUpdates, window, cx| {
                let settings = this.settings.resolve_at(Scope::User).updates;
                crate::update_model::check_from_menu(&settings, window, cx);
            }))
            .on_action(cx.listener(|_, _: &InstallCommand, window, cx| {
                crate::command_link::install(window, cx)
            }))
            .on_action(cx.listener(|_, _: &UninstallCommand, window, cx| {
                crate::command_link::uninstall(window, cx)
            }))
            .on_action(cx.listener(|_, _: &Documentation, _, cx| cx.open_url(DOCUMENTATION_URL)))
            .on_action(cx.listener(|_, _: &ReleaseNotes, _, cx| cx.open_url(&release_notes_url())))
            .on_action(cx.listener(|_, _: &ReportIssue, _, cx| cx.open_url(ISSUE_URL)))
            .on_action(cx.listener(|_, _: &About, window, cx| crate::dialog::about(window, cx)))
            // Each task item only while it has something to act on (`033` US5).
            .when(has_tasks, |el| {
                el.on_action(cx.listener(|this, _: &RunTask, window, cx| {
                    this.open_quick_pick(
                        coris_workspace::palette::Mode::Commands,
                        ">Run Task: ",
                        window,
                        cx,
                    )
                }))
            })
            .when(has_last_task, |el| {
                el.on_action(
                    cx.listener(|this, _: &RunLastTask, window, cx| this.run_last_task(window, cx)),
                )
            })
            .when(has_problem, |el| {
                el.on_action(cx.listener(|this, _: &NextProblem, window, cx| {
                    this.go_to_problem(true, window, cx)
                }))
                .on_action(cx.listener(
                    |this, _: &PreviousProblem, window, cx| this.go_to_problem(false, window, cx),
                ))
            })
            .when(self.active_doc().is_some(), |el| {
                el.on_action(cx.listener(|this, _: &GoToDefinition, window, cx| {
                    this.lsp_go_to(AskedKind::Definitions, Show::Go, window, cx)
                }))
                .on_action(cx.listener(|this, _: &GoToTypeDefinition, window, cx| {
                    this.lsp_go_to(AskedKind::TypeDefinitions, Show::Go, window, cx)
                }))
                .on_action(cx.listener(|this, _: &GoToImplementations, window, cx| {
                    this.lsp_go_to(AskedKind::Implementations, Show::Go, window, cx)
                }))
                .on_action(cx.listener(|this, _: &GoToReferences, window, cx| {
                    this.lsp_go_to(AskedKind::References, Show::List, window, cx)
                }))
                .on_action(cx.listener(
                    |this, _: &FindAllImplementations, window, cx| {
                        this.lsp_go_to(AskedKind::Implementations, Show::List, window, cx)
                    },
                ))
            })
            // In every diff, as they say there why they do not act (`078`).
            .when(self.active_doc().is_some() || in_diff, |el| {
                el.on_action(cx.listener(|this, _: &PeekDefinition, window, cx| {
                    this.peek(AskedKind::Definitions, window, cx)
                }))
                .on_action(cx.listener(|this, _: &PeekReferences, window, cx| {
                    this.peek(AskedKind::References, window, cx)
                }))
                .on_action(cx.listener(
                    |this, _: &ShowCallHierarchy, window, cx| match this.center {
                        crate::CenterTab::Diff(id) => {
                            this.ask_in_diff(id, AskedKind::Callers, window, cx)
                        }
                        _ => this.lsp_go_to(AskedKind::Callers, Show::List, window, cx),
                    },
                ))
            })
            .when(has_workspace, |el| {
                el.on_action(cx.listener(|this, _: &ShowProblems, _, cx| {
                    this.show_problems(cx);
                }))
                .on_action(cx.listener(
                    |this, _: &GoToSymbolInWorkspace, window, cx| {
                        this.open_palette_workspace_symbols(window, cx)
                    },
                ))
            })
            .when(has_running_task, |el| {
                el.on_action(cx.listener(|this, _: &ShowRunningTasks, window, cx| {
                    this.open_quick_pick(
                        coris_workspace::palette::Mode::Commands,
                        ">Show Running Task: ",
                        window,
                        cx,
                    )
                }))
                .on_action(cx.listener(|this, _: &StopTask, window, cx| {
                    this.open_quick_pick(
                        coris_workspace::palette::Mode::Commands,
                        ">Stop Task: ",
                        window,
                        cx,
                    )
                }))
            })
            .when(has_workspace, |el| {
                el.on_action(cx.listener(|this, _: &AddFolder, window, cx| {
                    this.pick_folder_to_add(window, cx)
                }))
                .on_action(cx.listener(|this, _: &SaveWorkspaceAs, window, cx| {
                    this.save_as_dialog(window, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &ShowExplorer, _, cx| {
                        this.show_right(RightTab::Files, cx)
                    }),
                )
                .on_action(
                    cx.listener(|this, _: &ShowSearch, _, cx| {
                        this.show_right(RightTab::Search, cx)
                    }),
                )
                .on_action(cx.listener(|this, _: &ShowSourceControl, _, cx| {
                    this.show_right(RightTab::Changes, cx)
                }))
                // Always on: when nothing can be drafted a toast says why (`031`
                // Deviations).
                .on_action(cx.listener(|this, _: &CreatePullRequest, window, cx| {
                    match this.git.read(cx).pull_request_head() {
                        Ok((root, head)) => this.open_pull_request(root, head, None, window, cx),
                        Err(reason) => {
                            crate::toast::show(crate::toast::Toast::note(reason), window, cx)
                        }
                    }
                }))
                .on_action(cx.listener(|this, _: &DraftCommitMessage, window, cx| {
                    this.show_right(RightTab::Changes, cx);
                    let git = this.git.clone();
                    if let Err(reason) = git.update(cx, |g, cx| g.draft_from_menu(window, cx)) {
                        crate::toast::show(crate::toast::Toast::note(reason), window, cx);
                    }
                }))
                .on_action(
                    cx.listener(|this, _: &ShowTasks, _, cx| this.show_right(RightTab::Tasks, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &ShowTests, _, cx| this.show_right(RightTab::Tests, cx)),
                )
                .on_action(cx.listener(|this, _: &ShowTimeline, _, cx| {
                    this.show_right(RightTab::Timeline, cx)
                }))
                .on_action(
                    cx.listener(|this, folder: &NewSessionInFolder, window, cx| {
                        let root = this
                            .workspace
                            .projects
                            .get(folder.index)
                            .map(|p| p.root.clone());
                        if let Some(root) = root {
                            this.open_draft(Some(root), window, cx);
                        }
                    }),
                )
                .on_action(cx.listener(
                    |this, _: &SessionHistory, window, cx| this.toggle_history(window, cx),
                ))
            })
            .on_action(cx.listener(|this, _: &GoToSession, window, cx| {
                this.open_quick_pick(coris_workspace::palette::Mode::Files, "#", window, cx)
            }))
            .when(turn, |el| {
                el.on_action(
                    cx.listener(|this, _: &crate::agent_sessions::StopTurn, _, cx| {
                        let agents = this.agents.read(cx);
                        if let Some(id) = agents.selected_id() {
                            agents.cancel(id);
                        }
                    }),
                )
            })
            .when(selected_chat, |el| {
                el.on_action(cx.listener(|this, _: &FollowAgent, _, cx| {
                    if let Some(id) = this.agents.read(cx).selected_id().cloned() {
                        this.toggle_follow(&id, cx);
                    }
                }))
            })
            .when(can_review, |el| {
                el.on_action(cx.listener(|this, _: &ReviewChanges, window, cx| {
                    if let Some(id) = this.agents.read(cx).selected_id().cloned() {
                        this.open_review(&id, window, cx);
                    }
                }))
            })
            .when(selected_chat, |el| {
                el.on_action(cx.listener(|this, _: &SendToSession, window, cx| {
                    if let Some(id) = this.agents.read(cx).selected_id().cloned() {
                        this.send_last_answer(&id, window, cx);
                    }
                }))
            })
            .when(parts.contains(&SessionItem::SendResults), |el| {
                el.on_action(cx.listener(|this, _: &SendResultsNow, window, cx| {
                    this.run_parts_item(SessionItem::SendResults, window, cx)
                }))
            })
            .when(parts.contains(&SessionItem::StopParts), |el| {
                el.on_action(cx.listener(|this, _: &StopAllParts, window, cx| {
                    this.run_parts_item(SessionItem::StopParts, window, cx)
                }))
            })
            .when(parts.contains(&SessionItem::ArchiveParts), |el| {
                el.on_action(cx.listener(|this, _: &ArchiveParts, window, cx| {
                    this.run_parts_item(SessionItem::ArchiveParts, window, cx)
                }))
            })
            .when(can_check, |el| {
                el.on_action(cx.listener(|this, _: &CheckInBrowser, window, cx| {
                    this.check_command(window, cx)
                }))
            })
            .when(side_chat, |el| {
                el.on_action(cx.listener(|this, _: &OpenSideChat, window, cx| {
                    if let Some(id) = this.agents.read(cx).selected_id().cloned() {
                        this.open_side_chat(&id, None, window, cx);
                    }
                }))
            })
            .when(can_mark_done, |el| {
                el.on_action(cx.listener(
                    |this, _: &crate::agent_sessions::MarkSessionDone, window, cx| {
                        if let Some(id) = this.agents.read(cx).selected_id().cloned() {
                            this.mark_session_done(&id, window, cx);
                        }
                    },
                ))
            })
    }

    fn run_parts_item(&mut self, item: SessionItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.agents.read(cx).selected_id().cloned() {
            self.run_session_item(&id, item, window, cx);
        }
    }

    /// A right sidebar view, showing the sidebar if it was hidden.
    pub(crate) fn show_right(&mut self, tab: RightTab, cx: &mut Context<Self>) {
        let shown = self
            .split
            .as_ref()
            .map_or(!self.right_hidden, |s| s.sidebar);
        if !shown {
            self.toggle_right_sidebar(cx);
        }
        self.select_right(tab, cx);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::CenterTab;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, present, with};
    use coris_workspace::menu::MENUS;
    use gpui_kit::{Action, Focusable as _, OwnedMenu, OwnedMenuItem, TestAppContext};

    fn names(menus: &[OwnedMenu]) -> Vec<String> {
        menus.iter().map(|m| m.name.to_string()).collect()
    }

    fn find<'a>(menu: &'a OwnedMenu, label: &str) -> &'a OwnedMenuItem {
        menu.items
            .iter()
            .find(|item| match item {
                OwnedMenuItem::Action { name, .. } => name == label,
                OwnedMenuItem::Submenu(sub) => sub.name.as_ref() == label,
                _ => false,
            })
            .unwrap_or_else(|| panic!("{label} in {}", menu.name))
    }

    fn checked(menus: &[OwnedMenu], menu: &str, label: &str) -> bool {
        let menu = menus.iter().find(|m| m.name.as_ref() == menu).unwrap();
        matches!(
            find(menu, label),
            OwnedMenuItem::Action { checked: true, .. }
        )
    }

    pub(crate) fn available(cx: &mut TestAppContext, o: &Opened, action: &dyn Action) -> bool {
        let action = action.boxed_clone();
        with(cx, o.window, move |w, cx| {
            w.is_action_available(&*action, cx)
        })
    }

    pub(crate) fn dispatch(cx: &mut TestAppContext, o: &Opened, action: impl Action) {
        with(cx, o.window, move |w, cx| {
            w.dispatch_action(action.boxed_clone(), cx)
        });
        cx.run_until_parked();
    }

    fn open_file(cx: &mut TestAppContext, o: &Opened, name: &str) {
        let (shell, path) = (o.shell.clone(), o.proj().join(name));
        with(cx, o.window, move |window, cx| {
            shell.update(cx, |shell, cx| shell.open_file(path, window, cx))
        });
        cx.run_until_parked();
    }

    fn project(proj: &std::path::Path) {
        write(proj, "a.rs", "fn main() {}\n");
    }

    fn sent(cx: &mut TestAppContext) -> MenuState {
        cx.update(|cx| cx.global::<MenusSent>().0.clone().expect("menus were sent"))
    }

    fn activate(cx: &mut TestAppContext, o: &Opened) {
        with(cx, o.window, |w, _| w.activate_window());
        cx.run_until_parked();
    }

    /// The menus are the active window's, and an action acts on that window
    /// only (`036` FR-010, T021).
    #[gpui_kit::test]
    fn the_menus_follow_the_active_window(cx: &mut TestAppContext) {
        let o1 = open_proj(cx, project);
        let o2 = crate::agent_sessions::window_tests::open_second_with(
            cx,
            &o1,
            coris_agent::testing::Script::new(),
        );
        const SIDEBAR: &str = "shell::ToggleSessionsSidebar";
        activate(cx, &o2);
        dispatch(cx, &o2, crate::ToggleSessionsSidebar);
        assert!(!sent(cx).checks.contains(&SIDEBAR));

        activate(cx, &o1);
        assert!(sent(cx).checks.contains(&SIDEBAR));
        assert!(cx.update(|cx| !o1.shell.read(cx).sessions_hidden));
        assert!(cx.update(|cx| o2.shell.read(cx).sessions_hidden));

        activate(cx, &o2);
        assert!(!sent(cx).checks.contains(&SIDEBAR));
    }

    /// Typing in one window draws that window and no other (`036` SC-006).
    #[gpui_kit::test]
    fn typing_in_one_window_renders_no_other(cx: &mut TestAppContext) {
        let first = open_proj(cx, project);
        let mut all = vec![first];
        for _ in 0..3 {
            let next = crate::agent_sessions::window_tests::open_second_with(
                cx,
                &all[0],
                coris_agent::testing::Script::new(),
            );
            all.push(next);
        }
        open_file(cx, &all[0], "a.rs");
        cx.run_until_parked();
        let renders = |cx: &mut TestAppContext| -> Vec<usize> {
            cx.update(|cx| all.iter().map(|o| o.shell.read(cx).renders.get()).collect())
        };
        let before = renders(cx);
        let crate::CenterTab::File(id) = cx.update(|cx| all[0].shell.read(cx).center) else {
            panic!("a file is shown");
        };
        let doc = cx.update(|cx| {
            all[0]
                .shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone()
        });
        for _ in 0..5 {
            gpui_kit::AppContext::update_window(cx, all[0].window.into(), |_, window, cx| {
                doc.update(cx, |d, cx| d.insert("x", window, cx))
            })
            .unwrap();
            cx.run_until_parked();
        }
        let after = renders(cx);
        assert!(after[0] > before[0], "the typed-in window draws");
        assert_eq!(&after[1..], &before[1..], "no other window draws");
    }

    /// Every action name of the table builds (T006).
    #[gpui_kit::test]
    fn every_action_of_the_menus_exists(cx: &mut TestAppContext) {
        crate::tests::setup(cx);
        cx.update(|cx| {
            for (_, items) in menu::for_platform(Platform::Macos)
                .into_iter()
                .chain(menu::for_platform(Platform::Other))
            {
                for item in items {
                    let mut all = vec![item];
                    if let Item::Submenu {
                        contents: Contents::Fixed(sub),
                        ..
                    } = item
                    {
                        all.extend_from_slice(sub);
                    }
                    for item in all {
                        if let Some(action) = item.action() {
                            assert!(cx.build_action(action, None).is_ok(), "{action}");
                        }
                    }
                }
            }
        });
    }

    /// The platform gets the menus of its layout; checks follow the state
    /// (T012, T023).
    #[gpui_kit::test]
    fn the_platform_gets_the_menus_and_toggles_show_their_state(cx: &mut TestAppContext) {
        let o = open_proj(cx, project);
        // Only the active window sends its menus (`036` FR-010).
        with(cx, o.window, |w, _| w.activate_window());
        cx.run_until_parked();
        let menus = cx.update(|cx| cx.get_menus()).expect("menus were set");
        let mut expected: Vec<String> = MENUS.iter().map(|m| m.name.to_owned()).collect();
        if platform() == Platform::Macos {
            expected.insert(0, "Coris".into());
        }
        assert_eq!(names(&menus), expected);
        let before = checked(&menus, "View", "Word Wrap");
        open_file(cx, &o, "a.rs");
        dispatch(cx, &o, crate::editing::ToggleWordWrap);
        let menus = cx.update(|cx| cx.get_menus()).unwrap();
        assert_ne!(checked(&menus, "View", "Word Wrap"), before);
        assert!(
            checked(&menus, "View", "Appearance") || {
                let view = menus.iter().find(|m| m.name.as_ref() == "View").unwrap();
                let OwnedMenuItem::Submenu(appearance) = find(view, "Appearance") else {
                    panic!("a submenu")
                };
                matches!(
                    find(appearance, "Sessions Sidebar"),
                    OwnedMenuItem::Action { checked: true, .. }
                )
            }
        );
        // Each platform's layout: the Coris menu with Services on macOS,
        // Exit and About where they were elsewhere.
        cx.update(|cx| {
            let state = MenuState {
                folders: vec!["proj".into()],
                ..Default::default()
            };
            let mac: Vec<OwnedMenu> = build(Platform::Macos, &state, cx)
                .into_iter()
                .map(gpui_kit::Menu::owned)
                .collect();
            assert_eq!(mac[0].name.as_ref(), "Coris");
            assert!(
                mac[0]
                    .items
                    .iter()
                    .any(|i| matches!(i, OwnedMenuItem::SystemMenu(_)))
            );
            let other: Vec<OwnedMenu> = build(Platform::Other, &state, cx)
                .into_iter()
                .map(gpui_kit::Menu::owned)
                .collect();
            assert_eq!(other.len(), 9);
            find(&other[0], "Exit");
            find(&other[8], "About Coris");
            let OwnedMenuItem::Submenu(folders) = find(&other[5], "New Session in Folder") else {
                panic!("a submenu")
            };
            assert!(
                matches!(&folders.items[..], [OwnedMenuItem::Action { name, .. }] if name == "proj")
            );
        });
        // The title bar draws the menus only where the platform shows none
        // (`043`).
        assert_eq!(
            present(cx, o.window, "menu-bar"),
            crate::menu_bar::in_window()
        );
    }

    /// Linux and Windows: the title bar's menu bar opens the platform's
    /// menus, runs an item and opens a submenu; Esc closes it (`043`).
    #[gpui_kit::test]
    fn the_menu_bar_opens_the_menus_and_runs_their_items(cx: &mut TestAppContext) {
        let o = open_proj(cx, project);
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.in_window_menus = true;
                cx.notify()
            })
        });
        for name in [
            "File",
            "Edit",
            "Selection",
            "View",
            "Go",
            "Session",
            "Git",
            "Terminal",
            "Help",
        ] {
            assert!(present(cx, o.window, &format!("menu-bar-{name}")), "{name}");
        }
        let index_of = |cx: &mut TestAppContext, menu: usize, label: &str| {
            cx.update(|cx| {
                let state = o.shell.read(cx).menu_state(cx);
                build(Platform::Other, &state, cx)[menu]
                    .items
                    .iter()
                    .position(|i| match i {
                        MenuItem::Action { name, .. } => name == label,
                        MenuItem::Submenu(m) => m.name == label,
                        _ => false,
                    })
                    .unwrap()
            })
        };

        // View › Search shows the Search tab and closes the menu.
        click(cx, o.window, "menu-bar-View");
        assert!(present(cx, o.window, "menu-bar-list"));
        let search = index_of(cx, 3, "Search");
        click(cx, o.window, &format!("menu-3-{search}"));
        assert!(!present(cx, o.window, "menu-bar-list"));
        assert!(cx.update(|cx| o.shell.read(cx).right == RightTab::Search));

        // View › Appearance › Right Sidebar hides it.
        click(cx, o.window, "menu-bar-View");
        let appearance = index_of(cx, 3, "Appearance");
        click(cx, o.window, &format!("menu-3-{appearance}"));
        assert!(present(cx, o.window, "menu-bar-sublist"));
        click(cx, o.window, "menu-sub-1");
        assert!(cx.update(|cx| o.shell.read(cx).right_hidden));

        // Esc closes an open menu; a click on its name too.
        click(cx, o.window, "menu-bar-File");
        assert!(present(cx, o.window, "menu-bar-list"));
        with(cx, o.window, |w, cx| {
            gpui_kit::test::TestWindowExt::press(w, "escape", cx)
        });
        cx.run_until_parked();
        assert!(!present(cx, o.window, "menu-bar-list"));
        click(cx, o.window, "menu-bar-File");
        click(cx, o.window, "menu-bar-File");
        assert!(!present(cx, o.window, "menu-bar-list"));
    }

    /// Items act only while they can; the others never (T018).
    /// ⌘W pressed again and again closes one tab after another (`037`).
    #[gpui_kit::test]
    fn close_tab_again_and_again_closes_every_tab(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            for name in ["a.rs", "b.rs", "c.rs"] {
                write(proj, name, "fn main() {}\n");
            }
        });
        for name in ["a.rs", "b.rs", "c.rs"] {
            open_file(cx, &o, name);
        }
        let open = |cx: &mut TestAppContext| {
            cx.update(|cx| o.shell.read(cx).editors.read(cx).docs().len())
        };
        assert_eq!(open(cx), 3);
        for left in [2, 1, 0] {
            cx.simulate_keystrokes(o.window.into(), crate::editing::CLOSE_KEY);
            assert_eq!(open(cx), left);
        }
        assert_eq!(
            cx.update(|cx| o.shell.read(cx).center),
            crate::CenterTab::Chat
        );
    }

    /// ⌘⇧F from an open file shows the Search tab, even with the sidebar
    /// hidden, and puts the caret in its field (`037`).
    #[gpui_kit::test]
    fn find_in_workspace_from_a_file_shows_the_search(cx: &mut TestAppContext) {
        let o = open_proj(cx, project);
        open_file(cx, &o, "a.rs");
        cx.update(|cx| o.shell.update(cx, |s, cx| s.toggle_right_sidebar(cx)));
        cx.simulate_keystrokes(o.window.into(), crate::searching::FIND_KEY);
        assert!(cx.update(|cx| o.shell.read(cx).right == crate::RightTab::Search));
        assert!(present(cx, o.window, "right-sidebar"));
        let input = cx.update(|cx| o.shell.read(cx).search.read(cx).input.clone());
        let focused = with(cx, o.window, move |w, cx| {
            input.read(cx).focus_handle(cx).is_focused(w)
        });
        assert!(focused, "the search field has the caret");
    }

    /// A middle click on a file tab closes it (`037`).
    #[gpui_kit::test]
    fn a_middle_click_closes_a_file_tab(cx: &mut TestAppContext) {
        use gpui_kit::test::{ClickOptions, TestWindowExt as _};
        let o = open_proj(cx, project);
        open_file(cx, &o, "a.rs");
        let CenterTab::File(id) = cx.update(|cx| o.shell.read(cx).center) else {
            panic!("a.rs is in front")
        };
        let tab = crate::editor::center_tab_id(CenterTab::File(id));
        let options = ClickOptions::new().with_button(gpui_kit::MouseButton::Middle);
        with(cx, o.window, move |w, cx| {
            w.click_with_options(tab, options, cx)
        });
        cx.run_until_parked();
        assert!(cx.update(|cx| o.shell.read(cx).editors.read(cx).docs().is_empty()));
    }

    #[gpui_kit::test]
    fn items_are_available_only_while_they_can_act(cx: &mut TestAppContext) {
        let o = open_proj(cx, project);
        assert!(!available(cx, &o, &crate::editing::Save));
        assert!(!available(cx, &o, &crate::editing::CloseTab));
        assert!(!available(cx, &o, &crate::editing::ToggleWordWrap));
        assert!(
            !available(cx, &o, &crate::graph_view::ShowGraph),
            "no repository"
        );
        assert!(!available(cx, &o, &crate::palette::GoBack));
        assert!(!available(cx, &o, &crate::agent_sessions::StopTurn));
        assert!(available(cx, &o, &OpenFolder));
        assert!(available(cx, &o, &ShowSearch));
        open_file(cx, &o, "a.rs");
        assert!(available(cx, &o, &crate::editing::Save));
        assert!(available(cx, &o, &crate::editing::CloseTab));
        assert!(available(cx, &o, &crate::editing::ToggleWordWrap));
        for never in [
            Box::new(Pull) as Box<dyn Action>,
            Box::new(RenameSession),
            Box::new(RunActiveFile),
        ] {
            assert!(!available(cx, &o, &*never), "{}", never.name());
        }
        // A disabled item does nothing when dispatched (US3.5).
        let center = cx.update(|cx| o.shell.read(cx).center);
        dispatch(cx, &o, Pull);
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), center);
    }

    /// Every item of the editor commands can act in some state, is a palette
    /// command and is on the Keymap page (`068` SC-002).
    #[gpui_kit::test]
    fn every_editor_command_can_act(cx: &mut TestAppContext) {
        use crate::agent_sessions::window_tests::wait_until;
        use crate::edit_commands::tests as edits;
        use coris_workspace::menu::{Contents, EDITOR_COMMANDS, Item, palette_entries};

        cx.executor().allow_parking();
        let o = open_proj(cx, |p| {
            project(p);
            edits::commit(p);
        });
        open_file(cx, &o, "a.rs");
        // An edit: something to save, to revert, to visit and to go back to.
        edits::type_in(cx, &o, "x");
        cx.executor()
            .advance_clock(2 * crate::blame_view::EDIT_DELAY);
        wait_until(cx, "the changes", |cx| available(cx, &o, &NextChange));
        let items: Vec<&Item> = MENUS
            .iter()
            .flat_map(|menu| menu.items)
            .flat_map(|item| match item {
                Item::Submenu {
                    contents: Contents::Fixed(items),
                    ..
                } => *items,
                _ => std::slice::from_ref(item),
            })
            .filter(|item| item.owner() == Some(EDITOR_COMMANDS))
            .collect();
        assert_eq!(items.len(), 26);
        let palette = palette_entries();
        for item in items {
            let name = item.action().unwrap();
            let action = cx.update(|cx| cx.build_action(name, None).unwrap());
            assert!(available(cx, &o, &*action), "{name} is disabled");
            assert!(palette.iter().any(|e| e.action == name), "{name}");
            let catalogue = crate::keymap_view::CATALOGUE;
            assert!(catalogue.iter().any(|a| a.action == name), "{name}");
        }
    }

    /// The same for the items of the Terminal menu (`071` FR-011, FR-012),
    /// with a file that may be executed in front and a terminal open.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn every_terminal_command_can_act(cx: &mut TestAppContext) {
        use crate::terminals::tests as terminals;
        use coris_workspace::menu::{TERMINAL_COMMANDS, palette_entries};
        use std::os::unix::fs::PermissionsExt as _;

        let o = open_proj(cx, |p| {
            write(p, "go.sh", "#!/bin/sh\n");
            let run = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(p.join("go.sh"), run).unwrap();
        });
        terminals::use_program(cx, &o, "cat", &[]);
        terminals::open_terminal(cx, o.window);
        open_file(cx, &o, "go.sh");
        let items: Vec<_> = MENUS
            .iter()
            .flat_map(|menu| menu.items)
            .filter(|item| item.owner() == Some(TERMINAL_COMMANDS))
            .collect();
        assert_eq!(items.len(), 6);
        let palette = palette_entries();
        for item in items {
            // New Terminal in Folder has one item for each folder.
            let Some(name) = item.action() else {
                let menus = cx.update(|cx| {
                    let state = o.shell.read(cx).menu_state(cx);
                    build(Platform::Other, &state, cx)
                });
                let menus: Vec<OwnedMenu> = menus.into_iter().map(gpui_kit::Menu::owned).collect();
                let terminal = menus.iter().find(|m| m.name.as_ref() == "Terminal");
                let OwnedMenuItem::Submenu(folders) =
                    find(terminal.unwrap(), item.label().unwrap())
                else {
                    panic!("a submenu")
                };
                let [OwnedMenuItem::Action { name, action, .. }] = &folders.items[..] else {
                    panic!("one folder")
                };
                assert_eq!(name, "proj");
                assert!(available(cx, &o, &**action), "{name} is disabled");
                let listed = cx.update(|cx| o.shell.read(cx).terminal_folder_commands());
                assert_eq!(listed.len(), 1);
                continue;
            };
            let action = cx.update(|cx| cx.build_action(name, None).unwrap());
            assert!(available(cx, &o, &*action), "{name} is disabled");
            assert!(palette.iter().any(|e| e.action == name), "{name}");
            let catalogue = crate::keymap_view::CATALOGUE;
            assert!(catalogue.iter().any(|a| a.action == name), "{name}");
        }
    }

    /// Each handler this feature adds does what its item says (T019).
    #[gpui_kit::test]
    fn the_new_items_do_what_they_say(cx: &mut TestAppContext) {
        let o = open_proj(cx, project);
        dispatch(cx, &o, ShowSearch);
        assert_eq!(cx.update(|cx| o.shell.read(cx).right), RightTab::Search);
        dispatch(cx, &o, ShowExplorer);
        assert_eq!(cx.update(|cx| o.shell.read(cx).right), RightTab::Files);
        let git = SettingsSection::ALL
            .iter()
            .position(|s| *s == SettingsSection::Git)
            .unwrap();
        dispatch(cx, &o, OpenSettingsPage { index: git });
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            assert_eq!(shell.center, CenterTab::Settings);
            assert_eq!(shell.settings_section, SettingsSection::Git);
        });
        dispatch(cx, &o, KeyboardShortcuts);
        assert_eq!(
            cx.update(|cx| o.shell.read(cx).settings_section),
            SettingsSection::Keymap
        );
        dispatch(cx, &o, ReportIssue);
        assert_eq!(cx.opened_url().as_deref(), Some(ISSUE_URL));
        dispatch(cx, &o, ReleaseNotes);
        assert_eq!(cx.opened_url(), Some(release_notes_url()));
        dispatch(cx, &o, NewSessionInFolder { index: 0 });
        assert!(present(cx, o.window, "new-session-draft"));
        dispatch(cx, &o, About);
        assert!(present(cx, o.window, "dialog"));
    }
}
