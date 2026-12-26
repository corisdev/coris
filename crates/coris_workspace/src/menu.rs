//! The application menus (`specs/035-menu-bar`): nine menus in the order of
//! the design's `MenuBar.dc.html`, each item naming the GPUI action it runs
//! by string, as the keymap does, and the spec that owns its behaviour.
//!
//! The window side turns this table into the platform's menus and the
//! palette's commands; whether an item can act is decided there, by whether
//! its action has a handler (research R2).

/// One top-level menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Menu {
    pub name: &'static str,
    pub items: &'static [Item],
}

/// An entry of a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// Runs `action`, a GPUI action name such as `"editor::Save"`.
    Action {
        label: &'static str,
        action: &'static str,
        owner: &'static str,
    },
    /// An action drawn with a check mark while it is on.
    Toggle {
        label: &'static str,
        action: &'static str,
        owner: &'static str,
    },
    /// Opens a submenu ("›").
    Submenu {
        label: &'static str,
        contents: Contents,
        owner: &'static str,
    },
    Separator,
}

/// What a submenu holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contents {
    Fixed(&'static [Item]),
    /// Items that come from the app's state.
    Dynamic(Source),
    /// Sent disabled and empty until its owner fills it (research R6).
    Off,
}

/// Where a dynamic submenu takes its items from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Recent folders and workspaces, newest first.
    Recent,
    /// The workspace's folders, to start a session in.
    Folders,
    /// The same, to open a terminal in.
    TerminalFolders,
    /// The pages of Settings.
    SettingsPages,
}

/// Which layout of the menus a platform gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// The system menu bar, with a "Coris" menu first (FR-006).
    Macos,
    Other,
}

impl Item {
    /// The label, or `None` for a separator.
    pub fn label(&self) -> Option<&'static str> {
        match self {
            Self::Action { label, .. }
            | Self::Toggle { label, .. }
            | Self::Submenu { label, .. } => Some(label),
            Self::Separator => None,
        }
    }

    /// The action an action or toggle item runs.
    pub fn action(&self) -> Option<&'static str> {
        match self {
            Self::Action { action, .. } | Self::Toggle { action, .. } => Some(action),
            _ => None,
        }
    }

    /// The spec that owns the item's behaviour (FR-012).
    pub fn owner(&self) -> Option<&'static str> {
        match self {
            Self::Action { owner, .. }
            | Self::Toggle { owner, .. }
            | Self::Submenu { owner, .. } => Some(owner),
            Self::Separator => None,
        }
    }
}

const fn act(label: &'static str, action: &'static str, owner: &'static str) -> Item {
    Item::Action {
        label,
        action,
        owner,
    }
}

const fn tog(label: &'static str, action: &'static str, owner: &'static str) -> Item {
    Item::Toggle {
        label,
        action,
        owner,
    }
}

const fn sub(label: &'static str, contents: Contents, owner: &'static str) -> Item {
    Item::Submenu {
        label,
        contents,
        owner,
    }
}

const SEP: Item = Item::Separator;

const MENU_SPEC: &str = "035-menu-bar";
const SHELL: &str = "001-app-shell";
const WINDOWS: &str = "036-multi-window";
const EDITOR: &str = "018-editor";
/// The editor's commands (`068`); a window test goes through its items.
pub const EDITOR_COMMANDS: &str = "068-editor-commands";
const CODE_EDITS: &str = "075-lsp-code-edits";
const LSP: &str = "019-lsp";
const PEEK: &str = "078-peek-call-hierarchy";
const PALETTE: &str = "008-command-palette";
const SESSIONS: &str = "027-agent-sessions";
const CHAT: &str = "028-chat-details";
const SPLIT_WORK: &str = "090-split-work";
const GIT_PANEL: &str = "004-git-panel";
const GIT_OPS: &str = "023-graph-git-operations";
const STASHES: &str = "024-graph-stashes-tags";
const TERMINAL: &str = "020-terminal";
const TASKS: &str = "033-tasks";
const SPLIT: &str = "011-split-view";
const SETTINGS: &str = "007-settings";
/// The Terminal menu's commands (`071`); a window test goes through its items.
pub const TERMINAL_COMMANDS: &str = "071-terminal-links-find-split";
const NONE_YET: &str = "none yet";

/// New Session is in File and in Session (FR-004).
const NEW_SESSION: Item = act("New Session", "agent::NewSession", SESSIONS);
const QUIT: &str = "menu::Quit";
const ABOUT: &str = "menu::About";
const CHECK_FOR_UPDATES: &str = "menu::CheckForUpdates";
/// Only in the macOS Coris menu (`058`); disabled while installed.
pub const INSTALL_COMMAND: &str = "menu::InstallCommand";

const FILE: Menu = Menu {
    name: "File",
    items: &[
        NEW_SESSION,
        act("New File", "menu::NewFile", EDITOR_COMMANDS),
        act("New Window", "menu::NewWindow", WINDOWS),
        SEP,
        act("Open File\u{2026}", "menu::OpenFile", EDITOR_COMMANDS),
        act("Open Folder\u{2026}", "menu::OpenFolder", SHELL),
        act(
            "Open Workspace from File\u{2026}",
            "menu::OpenWorkspace",
            SHELL,
        ),
        sub(
            "Open Recent",
            Contents::Dynamic(Source::Recent),
            "009-welcome",
        ),
        SEP,
        act("Add Folder to Workspace\u{2026}", "menu::AddFolder", SHELL),
        act("Save Workspace As\u{2026}", "menu::SaveWorkspaceAs", SHELL),
        SEP,
        act("Save", "editor::Save", EDITOR),
        act("Save As\u{2026}", "menu::SaveAs", EDITOR_COMMANDS),
        act("Save All", "menu::SaveAll", EDITOR_COMMANDS),
        act(
            "Save without Formatting",
            "menu::SaveWithoutFormatting",
            CODE_EDITS,
        ),
        SEP,
        tog("Auto Save", "menu::ToggleAutoSave", EDITOR_COMMANDS),
        sub(
            "Preferences",
            Contents::Dynamic(Source::SettingsPages),
            SETTINGS,
        ),
        SEP,
        act("Revert File", "menu::RevertFile", EDITOR_COMMANDS),
        act("Close Editor", "editor::CloseTab", EDITOR),
        act("Close Folder", "menu::CloseFolder", SHELL),
        act("Close Window", "menu::CloseWindow", MENU_SPEC),
        SEP,
        act("Exit", QUIT, MENU_SPEC),
    ],
};

const EDIT: Menu = Menu {
    name: "Edit",
    items: &[
        act("Undo", "input::Undo", EDITOR),
        act("Redo", "input::Redo", EDITOR),
        SEP,
        act("Cut", "input::Cut", EDITOR),
        act("Copy", "input::Copy", EDITOR),
        act("Paste", "input::Paste", EDITOR),
        SEP,
        act("Find", "input::Search", EDITOR),
        act("Replace", "menu::Replace", EDITOR),
        SEP,
        act("Find in Files", "search::FindInWorkspace", "010-search"),
        act(
            "Replace in Files",
            "menu::ReplaceInFiles",
            "072-replace-in-files",
        ),
        SEP,
        act(
            "Toggle Line Comment",
            "menu::ToggleLineComment",
            EDITOR_COMMANDS,
        ),
        act(
            "Toggle Block Comment",
            "menu::ToggleBlockComment",
            EDITOR_COMMANDS,
        ),
        SEP,
        act("Format Document", "menu::FormatDocument", CODE_EDITS),
        act("Format Selection", "menu::FormatSelection", CODE_EDITS),
    ],
};

const SELECTION: Menu = Menu {
    name: "Selection",
    items: &[
        act("Select All", "input::SelectAll", EDITOR),
        act("Expand Selection", "menu::ExpandSelection", EDITOR_COMMANDS),
        act("Shrink Selection", "menu::ShrinkSelection", EDITOR_COMMANDS),
        SEP,
        act("Copy Line Up", "menu::CopyLineUp", EDITOR_COMMANDS),
        act("Copy Line Down", "menu::CopyLineDown", EDITOR_COMMANDS),
        act("Move Line Up", "menu::MoveLineUp", EDITOR_COMMANDS),
        act("Move Line Down", "menu::MoveLineDown", EDITOR_COMMANDS),
        act(
            "Duplicate Selection",
            "menu::DuplicateSelection",
            EDITOR_COMMANDS,
        ),
        SEP,
        act("Add Cursor Above", "menu::AddCursorAbove", EDITOR_COMMANDS),
        act("Add Cursor Below", "menu::AddCursorBelow", EDITOR_COMMANDS),
        act(
            "Add Cursors to Line Ends",
            "menu::AddCursorsToLineEnds",
            EDITOR_COMMANDS,
        ),
        act(
            "Add Next Occurrence",
            "menu::AddNextOccurrence",
            EDITOR_COMMANDS,
        ),
        act(
            "Select All Occurrences",
            "menu::SelectAllOccurrences",
            EDITOR_COMMANDS,
        ),
        SEP,
        tog(
            "Column Selection Mode",
            "menu::ToggleColumnSelection",
            EDITOR,
        ),
    ],
};

const VIEW: Menu = Menu {
    name: "View",
    items: &[
        act("Command Palette\u{2026}", "palette::OpenCommands", PALETTE),
        act("Open View\u{2026}", "menu::OpenView", PALETTE),
        SEP,
        sub(
            "Appearance",
            Contents::Fixed(&[
                tog(
                    "Sessions Sidebar",
                    "shell::ToggleSessionsSidebar",
                    "003-main-shell",
                ),
                tog(
                    "Right Sidebar",
                    "shell::ToggleRightSidebar",
                    "003-main-shell",
                ),
                tog(
                    "Status Bar",
                    "menu::ToggleStatusBar",
                    "012-main-window-controls",
                ),
                act(
                    "Full Screen",
                    "menu::ToggleFullScreen",
                    "012-main-window-controls",
                ),
            ]),
            "003-main-shell",
        ),
        sub(
            "Editor Layout",
            Contents::Fixed(&[
                act("Split Right", "split::SplitRight", SPLIT),
                act("Split Left", "menu::SplitLeft", SPLIT),
                act("Split Down", "menu::SplitDown", SPLIT),
            ]),
            SPLIT,
        ),
        SEP,
        act("Explorer", "menu::ShowExplorer", SHELL),
        act("Search", "menu::ShowSearch", "010-search"),
        act("Source Control", "menu::ShowSourceControl", GIT_PANEL),
        act("Tasks", "menu::ShowTasks", TASKS),
        act("Tests", "menu::ShowTests", "077-test-explorer"),
        act("Timeline", "menu::ShowTimeline", "034-timeline"),
        SEP,
        act("Git Graph", "graph::ShowGraph", "005-git-graph"),
        act("Problems", "menu::ShowProblems", LSP),
        act("Terminal", "terminals::ShowTerminal", TERMINAL),
        SEP,
        tog("Word Wrap", "editor::ToggleWordWrap", EDITOR),
        tog("Minimap", "menu::ToggleMinimap", EDITOR),
        tog(
            "Render Whitespace",
            "menu::ToggleRenderWhitespace",
            EDITOR_COMMANDS,
        ),
        tog("File Blame", "editor::ToggleFileBlame", EDITOR),
    ],
};

const GO: Menu = Menu {
    name: "Go",
    items: &[
        act("Back", "palette::GoBack", PALETTE),
        act("Forward", "palette::GoForward", PALETTE),
        act(
            "Last Edit Location",
            "menu::LastEditLocation",
            EDITOR_COMMANDS,
        ),
        SEP,
        act("Go to File\u{2026}", "palette::GoToFile", PALETTE),
        act("Go to Session\u{2026}", "menu::GoToSession", PALETTE),
        act(
            "Go to Symbol in Workspace\u{2026}",
            "menu::GoToSymbolInWorkspace",
            LSP,
        ),
        act(
            "Go to Symbol in Editor\u{2026}",
            "palette::GoToSymbolInEditor",
            PALETTE,
        ),
        SEP,
        act("Go to Definition", "menu::GoToDefinition", LSP),
        act("Peek Definition", "menu::PeekDefinition", PEEK),
        act("Go to Type Definition", "menu::GoToTypeDefinition", LSP),
        act("Go to Implementations", "menu::GoToImplementations", LSP),
        act("Find All References", "menu::GoToReferences", LSP),
        act("Peek References", "menu::PeekReferences", PEEK),
        act("Show Call Hierarchy", "menu::ShowCallHierarchy", PEEK),
        act("Go to Line\u{2026}", "menu::GoToLine", EDITOR_COMMANDS),
        act("Go to Bracket", "menu::GoToBracket", EDITOR_COMMANDS),
        SEP,
        act("Next Problem", "menu::NextProblem", LSP),
        act("Previous Problem", "menu::PreviousProblem", LSP),
        act("Next Change", "menu::NextChange", EDITOR_COMMANDS),
        act("Previous Change", "menu::PreviousChange", EDITOR_COMMANDS),
        SEP,
        sub("Switch Editor", Contents::Off, EDITOR),
        sub("Switch Group", Contents::Off, SPLIT),
    ],
};

const SESSION: Menu = Menu {
    name: "Session",
    items: &[
        NEW_SESSION,
        sub(
            "New Session in Folder",
            Contents::Dynamic(Source::Folders),
            SESSIONS,
        ),
        act("Session History\u{2026}", "menu::SessionHistory", SESSIONS),
        SEP,
        act("Stop Turn", "agent::StopTurn", SESSIONS),
        act(
            "Clear Conversation\u{2026}",
            "menu::ClearConversation",
            CHAT,
        ),
        act("Compact Conversation", "menu::CompactConversation", CHAT),
        SEP,
        act("Open Side Chat", "menu::OpenSideChat", "029-side-chat"),
        tog("Follow the Agent", "menu::FollowAgent", "030-agent-review"),
        act("Review Changes", "menu::ReviewChanges", SESSIONS),
        act(
            "Check in Browser",
            "menu::CheckInBrowser",
            "088-browser-check",
        ),
        act(
            "Send to Session\u{2026}",
            "menu::SendToSession",
            "089-session-messages",
        ),
        act("Send Results Now", "menu::SendResultsNow", SPLIT_WORK),
        act("Stop All Parts", "menu::StopAllParts", SPLIT_WORK),
        act("Archive Parts\u{2026}", "menu::ArchiveParts", SPLIT_WORK),
        SEP,
        sub("Mode", Contents::Off, SESSIONS),
        sub("Model", Contents::Off, SESSIONS),
        sub("Agent", Contents::Off, SESSIONS),
        SEP,
        act("Rename\u{2026}", "menu::RenameSession", CHAT),
        act("Mark as Done", "agent::MarkSessionDone", SESSIONS),
        act("Export as Markdown\u{2026}", "menu::ExportMarkdown", CHAT),
        act("Copy Transcript", "menu::CopyTranscript", CHAT),
        SEP,
        act("Show Usage", "menu::ShowUsage", SESSIONS),
        act("Agents and Usage\u{2026}", "menu::AgentsAndUsage", SESSIONS),
    ],
};

const GIT: Menu = Menu {
    name: "Git",
    items: &[
        act("Commit\u{2026}", "menu::Commit", GIT_PANEL),
        act("Commit Staged", "menu::CommitStaged", GIT_PANEL),
        act(
            "Draft Commit Message",
            "menu::DraftCommitMessage",
            "031-agent-drafts",
        ),
        SEP,
        act("Pull", "menu::Pull", GIT_OPS),
        act("Pull (Rebase)", "menu::PullRebase", GIT_OPS),
        act("Push", "menu::Push", GIT_OPS),
        act("Push (Force)\u{2026}", "menu::PushForce", GIT_OPS),
        act("Fetch", "menu::Fetch", GIT_OPS),
        act("Sync", "menu::Sync", GIT_OPS),
        SEP,
        sub("Branch", Contents::Off, GIT_OPS),
        act("Checkout to\u{2026}", "menu::CheckoutTo", GIT_OPS),
        sub("Worktree", Contents::Off, SESSIONS),
        sub("Stash", Contents::Off, STASHES),
        sub("Tags", Contents::Off, STASHES),
        SEP,
        act(
            "Create Pull Request\u{2026}",
            "menu::CreatePullRequest",
            "031-agent-drafts",
        ),
        act("Open Git Graph", "graph::ShowGraph", "005-git-graph"),
        act(
            "Git Settings\u{2026}",
            "menu::GitSettings",
            "026-settings-git",
        ),
    ],
};

const TERMINAL_MENU: Menu = Menu {
    name: "Terminal",
    items: &[
        act("New Terminal", "terminals::NewTerminal", TERMINAL),
        act("Split Terminal", "menu::SplitTerminal", TERMINAL_COMMANDS),
        sub(
            "New Terminal in Folder",
            Contents::Dynamic(Source::TerminalFolders),
            TERMINAL_COMMANDS,
        ),
        SEP,
        act("Run Task\u{2026}", "menu::RunTask", TASKS),
        act("Run Last Task", "menu::RunLastTask", TASKS),
        act(
            "Show Running Tasks\u{2026}",
            "menu::ShowRunningTasks",
            TASKS,
        ),
        act("Stop Task\u{2026}", "menu::StopTask", TASKS),
        SEP,
        act(
            "Run Selected Text",
            "menu::RunSelectedText",
            TERMINAL_COMMANDS,
        ),
        act("Run Active File", "menu::RunActiveFile", TERMINAL_COMMANDS),
        SEP,
        act("Clear", "menu::ClearTerminal", TERMINAL_COMMANDS),
        act("Kill Terminal", "menu::KillTerminal", TERMINAL_COMMANDS),
    ],
};

const HELP: Menu = Menu {
    name: "Help",
    items: &[
        act("Welcome", "menu::Welcome", "009-welcome"),
        act("Show All Commands", "palette::OpenCommands", PALETTE),
        act("Documentation", "menu::Documentation", MENU_SPEC),
        act(
            "Keyboard Shortcuts Reference",
            "menu::KeyboardShortcuts",
            "017-settings-keymap",
        ),
        SEP,
        act("Release Notes", "menu::ReleaseNotes", MENU_SPEC),
        act("Report Issue", "menu::ReportIssue", MENU_SPEC),
        SEP,
        act("View Logs", "menu::ViewLogs", NONE_YET),
        act(
            "Toggle Developer Tools",
            "menu::ToggleDeveloperTools",
            NONE_YET,
        ),
        SEP,
        act(
            "Check for Updates\u{2026}",
            CHECK_FOR_UPDATES,
            "014-settings-general",
        ),
        act("About Coris", ABOUT, MENU_SPEC),
    ],
};

/// The nine menus of the design, in order (FR-001).
pub const MENUS: &[Menu] = &[
    FILE,
    EDIT,
    SELECTION,
    VIEW,
    GO,
    SESSION,
    GIT,
    TERMINAL_MENU,
    HELP,
];

/// The macOS application menu (FR-006, research R8). Services is the
/// system's own submenu and is added by the window side.
pub const CORIS: Menu = Menu {
    name: "Coris",
    items: &[
        act("About Coris", ABOUT, MENU_SPEC),
        SEP,
        act("Settings\u{2026}", "settings::OpenSettings", SETTINGS),
        act(
            "Check for Updates\u{2026}",
            CHECK_FOR_UPDATES,
            "014-settings-general",
        ),
        act(
            "Install Command Line Tool\u{2026}",
            INSTALL_COMMAND,
            "058-coris-command",
        ),
        SEP,
        act("Quit Coris", QUIT, MENU_SPEC),
    ],
};

/// The menus as `platform` shows them. On macOS the Coris menu comes first
/// and takes Quit, Settings, Check for Updates and About from File and
/// Help, with the separators that led to them.
pub fn for_platform(platform: Platform) -> Vec<(Menu, Vec<Item>)> {
    let mut menus: Vec<(Menu, Vec<Item>)> = MENUS.iter().map(|m| (*m, m.items.to_vec())).collect();
    if platform == Platform::Macos {
        for (_, items) in &mut menus {
            items.retain(|item| {
                !matches!(item.action(), Some(QUIT | ABOUT | CHECK_FOR_UPDATES))
                    && !matches!(
                        item,
                        Item::Submenu {
                            contents: Contents::Dynamic(Source::SettingsPages),
                            ..
                        }
                    )
            });
            tidy_separators(items);
        }
        menus.insert(0, (CORIS, CORIS.items.to_vec()));
    }
    menus
}

/// Drops separators at either end and doubled ones.
fn tidy_separators(items: &mut Vec<Item>) {
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        if item == SEP && out.last().is_none_or(|last| *last == SEP) {
            continue;
        }
        out.push(item);
    }
    while out.last() == Some(&SEP) {
        out.pop();
    }
    *items = out;
}

/// "<Menu>: <label>" with a trailing "…" removed (User Story 4).
pub fn palette_title(menu: &str, label: &str) -> String {
    format!("{menu}: {}", label.trim_end_matches('\u{2026}'))
}

/// A palette command made from a menu item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteEntry {
    pub title: String,
    /// Other names that find it ("File: New Session").
    pub aliases: Vec<String>,
    pub action: &'static str,
}

/// One palette command per action of the menus, including the items of
/// fixed submenus, named after the first menu that holds it, except New
/// Session, which is "Session: New Session" (User Story 4, scenario 3);
/// every other place that holds the same action becomes an alias.
pub fn palette_entries() -> Vec<PaletteEntry> {
    let mut entries: Vec<PaletteEntry> = Vec::new();
    for menu in MENUS {
        for item in menu.items {
            let fixed: &[Item] = match item {
                Item::Submenu {
                    contents: Contents::Fixed(items),
                    ..
                } => items,
                _ => std::slice::from_ref(item),
            };
            for item in fixed {
                let (Some(label), Some(action)) = (item.label(), item.action()) else {
                    continue;
                };
                let title = palette_title(menu.name, label);
                match entries.iter_mut().find(|e| e.action == action) {
                    Some(entry) => entry.aliases.push(title),
                    None => entries.push(PaletteEntry {
                        title,
                        aliases: Vec::new(),
                        action,
                    }),
                }
            }
        }
    }
    if let Some(entry) = entries.iter_mut().find(|e| e.action == "agent::NewSession") {
        let session = palette_title("Session", "New Session");
        let file = std::mem::replace(&mut entry.title, session.clone());
        entry.aliases.retain(|a| *a != session);
        entry.aliases.push(file);
    }
    for (action, name) in OTHER_NAMES {
        if let Some(entry) = entries.iter_mut().find(|e| e.action == *action) {
            entry.aliases.push((*name).to_owned());
        }
    }
    entries
}

/// Names of a command that no menu of the bar shows but the palette finds
/// it by (`084` FR-012): the context menu's, or one it had before.
const OTHER_NAMES: &[(&str, &str)] = &[
    ("menu::GoToReferences", "Go to References"),
    ("menu::SelectAllOccurrences", "Change All Occurrences"),
    ("editor::ToggleFileBlame", "Toggle File Blame"),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A menu as labels, "---" for a separator and "›" after a submenu.
    fn labels(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                Item::Separator => "---".to_owned(),
                Item::Submenu { label, .. } => format!("{label} \u{203a}"),
                other => other.label().unwrap_or_default().to_owned(),
            })
            .collect()
    }

    fn menu(name: &str) -> &'static Menu {
        MENUS.iter().find(|m| m.name == name).expect("a menu")
    }

    #[test]
    fn nine_menus_in_the_designs_order() {
        let names: Vec<&str> = MENUS.iter().map(|m| m.name).collect();
        assert_eq!(
            names,
            [
                "File",
                "Edit",
                "Selection",
                "View",
                "Go",
                "Session",
                "Git",
                "Terminal",
                "Help"
            ]
        );
    }

    #[test]
    fn every_item_of_the_board_in_order() {
        let board: &[(&str, &str)] = &[
            (
                "File",
                "New Session|New File|New Window|---|Open File…|Open Folder…|Open Workspace from File…|Open Recent ›|---|Add Folder to Workspace…|Save Workspace As…|---|Save|Save As…|Save All|Save without Formatting|---|Auto Save|Preferences ›|---|Revert File|Close Editor|Close Folder|Close Window|---|Exit",
            ),
            (
                "Edit",
                "Undo|Redo|---|Cut|Copy|Paste|---|Find|Replace|---|Find in Files|Replace in Files|---|Toggle Line Comment|Toggle Block Comment|---|Format Document|Format Selection",
            ),
            (
                "Selection",
                "Select All|Expand Selection|Shrink Selection|---|Copy Line Up|Copy Line Down|Move Line Up|Move Line Down|Duplicate Selection|---|Add Cursor Above|Add Cursor Below|Add Cursors to Line Ends|Add Next Occurrence|Select All Occurrences|---|Column Selection Mode",
            ),
            (
                "View",
                "Command Palette…|Open View…|---|Appearance ›|Editor Layout ›|---|Explorer|Search|Source Control|Tasks|Tests|Timeline|---|Git Graph|Problems|Terminal|---|Word Wrap|Minimap|Render Whitespace|File Blame",
            ),
            (
                "Go",
                "Back|Forward|Last Edit Location|---|Go to File…|Go to Session…|Go to Symbol in Workspace…|Go to Symbol in Editor…|---|Go to Definition|Peek Definition|Go to Type Definition|Go to Implementations|Find All References|Peek References|Show Call Hierarchy|Go to Line…|Go to Bracket|---|Next Problem|Previous Problem|Next Change|Previous Change|---|Switch Editor ›|Switch Group ›",
            ),
            (
                "Session",
                "New Session|New Session in Folder ›|Session History…|---|Stop Turn|Clear Conversation…|Compact Conversation|---|Open Side Chat|Follow the Agent|Review Changes|Check in Browser|Send to Session…|Send Results Now|Stop All Parts|Archive Parts…|---|Mode ›|Model ›|Agent ›|---|Rename…|Mark as Done|Export as Markdown…|Copy Transcript|---|Show Usage|Agents and Usage…",
            ),
            (
                "Git",
                "Commit…|Commit Staged|Draft Commit Message|---|Pull|Pull (Rebase)|Push|Push (Force)…|Fetch|Sync|---|Branch ›|Checkout to…|Worktree ›|Stash ›|Tags ›|---|Create Pull Request…|Open Git Graph|Git Settings…",
            ),
            (
                "Terminal",
                "New Terminal|Split Terminal|New Terminal in Folder ›|---|Run Task…|Run Last Task|Show Running Tasks…|Stop Task…|---|Run Selected Text|Run Active File|---|Clear|Kill Terminal",
            ),
            (
                "Help",
                "Welcome|Show All Commands|Documentation|Keyboard Shortcuts Reference|---|Release Notes|Report Issue|---|View Logs|Toggle Developer Tools|---|Check for Updates…|About Coris",
            ),
        ];
        for (name, expected) in board {
            let expected: Vec<&str> = expected.split('|').collect();
            assert_eq!(labels(menu(name).items), expected, "{name}");
        }
    }

    /// Every action, toggle and submenu of `menus`, with its submenus' items.
    fn all_items(menus: &[Menu]) -> Vec<Item> {
        let mut out = Vec::new();
        for m in menus {
            for item in m.items {
                out.push(*item);
                if let Item::Submenu {
                    contents: Contents::Fixed(items),
                    ..
                } = item
                {
                    out.extend_from_slice(items);
                }
            }
        }
        out
    }

    #[test]
    fn action_names_owners_labels_and_separators_are_well_formed() {
        for item in all_items(MENUS).iter().chain(CORIS.items) {
            if let Some(action) = item.action() {
                let (namespace, name) = action.split_once("::").expect(action);
                assert!(!namespace.is_empty() && name.starts_with(char::is_uppercase));
            }
            if let Some(owner) = item.owner() {
                assert!(
                    owner == NONE_YET || owner.as_bytes()[..3].iter().all(u8::is_ascii_digit),
                    "{owner}"
                );
            }
        }
        for m in MENUS.iter().chain([&CORIS]) {
            let mut seen = std::collections::HashSet::new();
            for label in m.items.iter().filter_map(Item::label) {
                assert!(seen.insert(label), "{} twice in {}", label, m.name);
            }
            let mut items = m.items.to_vec();
            tidy_separators(&mut items);
            assert_eq!(items, m.items, "{}", m.name);
        }
    }

    #[test]
    fn owners_follow_the_specs_table() {
        let owner = |menu_name: &str, label: &str| {
            menu(menu_name)
                .items
                .iter()
                .find(|i| i.label() == Some(label))
                .and_then(Item::owner)
                .unwrap()
        };
        assert_eq!(owner("File", "Save"), EDITOR);
        assert_eq!(owner("File", "Save All"), EDITOR_COMMANDS);
        assert_eq!(owner("Go", "Go to Line\u{2026}"), EDITOR_COMMANDS);
        assert_eq!(owner("File", "Open Folder\u{2026}"), SHELL);
        assert_eq!(owner("Edit", "Format Document"), CODE_EDITS);
        assert_eq!(owner("File", "Save without Formatting"), CODE_EDITS);
        assert_eq!(owner("Go", "Go to Definition"), LSP);
        assert_eq!(owner("Session", "Open Side Chat"), "029-side-chat");
        assert_eq!(owner("Git", "Pull"), GIT_OPS);
        assert_eq!(owner("Git", "Stash"), STASHES);
        assert_eq!(owner("Terminal", "Run Task\u{2026}"), TASKS);
        assert_eq!(owner("Terminal", "Run Active File"), TERMINAL_COMMANDS);
        assert_eq!(owner("Help", "About Coris"), MENU_SPEC);
    }

    #[test]
    fn macos_moves_quit_settings_updates_and_about_to_the_coris_menu() {
        let menus = for_platform(Platform::Macos);
        let names: Vec<&str> = menus.iter().map(|(m, _)| m.name).collect();
        assert_eq!(names[0], "Coris");
        assert_eq!(
            &names[1..],
            MENUS.iter().map(|m| m.name).collect::<Vec<_>>()
        );
        assert_eq!(
            labels(&menus[0].1),
            [
                "About Coris",
                "---",
                "Settings\u{2026}",
                "Check for Updates\u{2026}",
                "Install Command Line Tool\u{2026}",
                "---",
                "Quit Coris"
            ]
        );
        let file = labels(&menus[1].1);
        assert_eq!(
            &file[file.len() - 5..],
            [
                "---",
                "Revert File",
                "Close Editor",
                "Close Folder",
                "Close Window"
            ]
        );
        assert!(!file.iter().any(|l| l.starts_with("Preferences")));
        let help = labels(&menus[9].1);
        assert_eq!(
            help,
            [
                "Welcome",
                "Show All Commands",
                "Documentation",
                "Keyboard Shortcuts Reference",
                "---",
                "Release Notes",
                "Report Issue",
                "---",
                "View Logs",
                "Toggle Developer Tools"
            ]
        );
    }

    #[test]
    fn other_platforms_keep_the_menus_as_they_are() {
        let menus = for_platform(Platform::Other);
        assert_eq!(menus.len(), 9);
        for ((m, items), original) in menus.iter().zip(MENUS) {
            assert_eq!(m.name, original.name);
            assert_eq!(items.as_slice(), original.items);
        }
    }

    #[test]
    fn palette_titles_drop_the_ellipsis() {
        assert_eq!(palette_title("Git", "Pull (Rebase)"), "Git: Pull (Rebase)");
        assert_eq!(
            palette_title("File", "Save Workspace As\u{2026}"),
            "File: Save Workspace As"
        );
    }

    #[test]
    fn the_palette_finds_a_command_by_its_other_names() {
        let entries = palette_entries();
        for (action, name) in OTHER_NAMES {
            let entry = entries.iter().find(|e| e.action == *action).unwrap();
            assert!(entry.aliases.iter().any(|a| a == name), "{name}");
            assert!(!entry.title.ends_with(&format!(": {name}")), "{name}");
        }
        let find = entries.iter().find(|e| e.action == "menu::GoToReferences");
        assert_eq!(find.unwrap().title, "Go: Find All References");
    }

    #[test]
    fn one_palette_entry_per_action_with_new_session_under_session() {
        let entries = palette_entries();
        let mut actions = std::collections::HashSet::new();
        for e in &entries {
            assert!(actions.insert(e.action), "{} twice", e.action);
        }
        let find = |action: &str| entries.iter().find(|e| e.action == action).unwrap();
        let new = find("agent::NewSession");
        assert_eq!(new.title, "Session: New Session");
        assert_eq!(new.aliases, ["File: New Session"]);
        let palette = find("palette::OpenCommands");
        assert_eq!(palette.title, "View: Command Palette");
        assert_eq!(palette.aliases, ["Help: Show All Commands"]);
        assert_eq!(find("graph::ShowGraph").title, "View: Git Graph");
        assert_eq!(find("split::SplitRight").title, "View: Split Right");
        assert_eq!(find("menu::PullRebase").title, "Git: Pull (Rebase)");
        // Submenus are not commands themselves.
        assert!(!entries.iter().any(|e| e.title == "File: Open Recent"));
    }
}
