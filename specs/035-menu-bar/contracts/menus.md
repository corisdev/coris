# Contract: menus, items and actions

The table `coris_workspace::menu` holds (R1), in board order (`MenuBar.dc.html` @ `dae88b2`). `---` is a
separator. **Action** is the GPUI action the item runs: an existing one, or a new one declared in
`coris_ui::menus` under the `menu` namespace (R2). **Now** says whether this feature gives it a
handler: `yes` (enabled whenever its condition holds), or `—` (disabled until the owner of
`spec.md` FR-012 adds the handler; "yes (`068`)" where `068-editor-commands` did, "yes (`071`)" where `071-terminal-links-find-split` did, "yes (`075`)" where `075-lsp-code-edits` did). **When** is the condition under which the handler is registered.

Toggles are marked ✓ (checked state from `MenuState`, R6). Submenus are marked ›; "dyn" means its
items come from state, "fixed" lists them, "off" is sent disabled and empty (R6).

## File

| Item | Action | Now | When |
|---|---|---|---|
| New Session | `agent::NewSession` | yes | always |
| New File | `menu::NewFile` | yes (`068`) | a workspace folder is available |
| New Window | `menu::NewWindow` | — | |
| --- | | | |
| Open File… | `menu::OpenFile` | yes (`068`) | always |
| Open Folder… | `menu::OpenFolder` | yes | always |
| Open Workspace from File… | `menu::OpenWorkspace` | yes | always |
| Open Recent › (dyn: recent entries, newest first, at most 10, `---`, More…) | `menu::OpenRecentEntry { index }`; More… `palette::OpenRecent` | yes | always |
| --- | | | |
| Add Folder to Workspace… | `menu::AddFolder` | yes | a workspace is open |
| Save Workspace As… | `menu::SaveWorkspaceAs` | yes | a workspace is open |
| --- | | | |
| Save | `editor::Save` | yes | a file tab is active |
| Save As… | `menu::SaveAs` | yes (`068`) | a file tab with text is active |
| Save All | `menu::SaveAll` | yes (`068`) | any file is changed |
| Save without Formatting | `menu::SaveWithoutFormatting` | yes (`075`) | as Save |
| --- | | | |
| ✓ Auto Save | `menu::ToggleAutoSave` | yes (`068`) | always |
| Preferences › (fixed: one item per Settings page, in the Settings navigation order) | `menu::OpenSettingsPage { page }` | yes | always |
| --- | | | |
| Revert File | `menu::RevertFile` | yes (`068`) | the active file is changed, here or on disk |
| Close Editor | `editor::CloseTab` | yes | a file tab is active |
| Close Folder | `menu::CloseFolder` | — | |
| Close Window | `menu::CloseWindow` | yes | always |
| --- | | | |
| Exit | `menu::Quit` | yes | always |

## Edit

| Item | Action | Now | When |
|---|---|---|---|
| Undo | `input::Undo` (OsAction Undo) | yes | a text field has focus |
| Redo | `input::Redo` (OsAction Redo) | yes | a text field has focus |
| --- | | | |
| Cut | `input::Cut` (OsAction Cut) | yes | a text field has focus |
| Copy | `input::Copy` (OsAction Copy) | yes | a text field has focus |
| Paste | `input::Paste` (OsAction Paste) | yes | a text field has focus |
| --- | | | |
| Find | `input::Search` | yes | a file editor has focus, or a terminal or its find bar (`071`) |
| Replace | `menu::Replace` | — | |
| --- | | | |
| Find in Files | `search::FindInWorkspace` | yes | a workspace is open |
| Replace in Files | `menu::ReplaceInFiles` | yes (`072`) | a workspace is open |
| --- | | | |
| Toggle Line Comment | `menu::ToggleLineComment` | yes (`068`) | the active file can be edited and its language has comments |
| Toggle Block Comment | `menu::ToggleBlockComment` | yes (`068`) | the same, with block comments |
| --- | | | |
| Format Document | `menu::FormatDocument` | yes (`075`) | the active file can be edited and its server formats |
| Format Selection | `menu::FormatSelection` | yes (`075`) | the same, with a selection |

## Selection

| Item | Action | Now | When |
|---|---|---|---|
| Select All | `input::SelectAll` (OsAction SelectAll) | yes | a text field has focus |
| Expand Selection | `menu::ExpandSelection` | yes (`068`) | a file tab shows its text |
| Shrink Selection | `menu::ShrinkSelection` | yes (`068`) | a file tab shows its text |
| --- | | | |
| Copy Line Up | `menu::CopyLineUp` | yes (`068`) | the active file can be edited |
| Copy Line Down | `menu::CopyLineDown` | yes (`068`) | the active file can be edited |
| Move Line Up | `menu::MoveLineUp` | yes (`068`) | the active file can be edited |
| Move Line Down | `menu::MoveLineDown` | yes (`068`) | the active file can be edited |
| Duplicate Selection | `menu::DuplicateSelection` | yes (`068`) | the active file can be edited |
| --- | | | |
| Add Cursor Above | `menu::AddCursorAbove` | yes (`068`) | a file tab shows its text |
| Add Cursor Below | `menu::AddCursorBelow` | yes (`068`) | a file tab shows its text |
| Add Cursors to Line Ends | `menu::AddCursorsToLineEnds` | yes (`068`) | a file tab shows its text |
| Add Next Occurrence | `menu::AddNextOccurrence` | yes (`068`) | a file tab shows its text |
| Select All Occurrences | `menu::SelectAllOccurrences` | yes (`068`) | a file tab shows its text |
| --- | | | |
| ✓ Column Selection Mode | `menu::ToggleColumnSelection` | — | |

## View

| Item | Action | Now | When |
|---|---|---|---|
| Command Palette… | `palette::OpenCommands` | yes | always |
| Open View… | `menu::OpenView` | — | |
| --- | | | |
| Appearance › (fixed: ✓ Sessions Sidebar, ✓ Right Sidebar, ✓ Status Bar, Full Screen) | `shell::ToggleSessionsSidebar`, `shell::ToggleRightSidebar`, `menu::ToggleStatusBar`, `menu::ToggleFullScreen` | first two yes, last two — | a workspace is open |
| Editor Layout › (fixed: Split Right, Split Left, Split Down) | `split::SplitRight`, `menu::SplitLeft`, `menu::SplitDown` | Split Right yes | a file, diff or graph tab is active, or the chat is not split yet |
| --- | | | |
| Explorer | `menu::ShowExplorer` | yes | a workspace is open |
| Search | `menu::ShowSearch` | yes | a workspace is open |
| Source Control | `menu::ShowSourceControl` | yes | a workspace is open |
| Tasks | `menu::ShowTasks` | — | |
| Timeline | `menu::ShowTimeline` | — | |
| --- | | | |
| Git Graph | `graph::ShowGraph` | yes | a repository is open |
| Problems | `menu::ShowProblems` | — | |
| Terminal | `terminals::ShowTerminal` | yes | a workspace is open |
| --- | | | |
| ✓ Word Wrap | `editor::ToggleWordWrap` | yes | a file tab is active |
| ✓ Minimap | `menu::ToggleMinimap` | — | |
| ✓ Render Whitespace | `menu::ToggleRenderWhitespace` | yes (`068`) | always |
| ✓ File Blame | `editor::ToggleFileBlame` | yes | a file tab of a repository is active |

## Go

| Item | Action | Now | When |
|---|---|---|---|
| Back | `palette::GoBack` | yes | there is a place back |
| Forward | `palette::GoForward` | yes | there is a place ahead |
| Last Edit Location | `menu::LastEditLocation` | yes (`068`) | there is one and its file exists |
| --- | | | |
| Go to File… | `palette::GoToFile` | yes | a workspace is open |
| Go to Session… | `menu::GoToSession` | yes | always (the picker says when there is none) |
| Go to Symbol in Workspace… | `menu::GoToSymbolInWorkspace` | — | |
| Go to Symbol in Editor… | `palette::GoToSymbolInEditor` | yes | a file tab is active |
| --- | | | |
| Go to Definition | `menu::GoToDefinition` | — | |
| Peek Definition | `menu::PeekDefinition` | yes (`078`) | a file tab or any diff is active |
| Go to Type Definition | `menu::GoToTypeDefinition` | yes (`084`) | a file tab is active |
| Go to Implementations | `menu::GoToImplementations` | yes (`084`) | a file tab is active |
| Find All References | `menu::GoToReferences` | yes (`019`; named by `084`) | a file tab is active |
| Peek References | `menu::PeekReferences` | yes (`078`) | a file tab or any diff is active |
| Show Call Hierarchy | `menu::ShowCallHierarchy` | yes (`078`) | a file tab or any diff is active |
| Go to Line… | `menu::GoToLine` | yes (`068`) | a file tab with text is active |
| Go to Bracket | `menu::GoToBracket` | yes (`068`) | a file tab shows its text |
| --- | | | |
| Next Problem | `menu::NextProblem` | — | |
| Previous Problem | `menu::PreviousProblem` | — | |
| Next Change | `menu::NextChange` | yes (`068`) | the active file or diff has changes |
| Previous Change | `menu::PreviousChange` | yes (`068`) | the active file or diff has changes |
| --- | | | |
| Switch Editor › (off) | | — | |
| Switch Group › (off) | | — | |

## Session

| Item | Action | Now | When |
|---|---|---|---|
| New Session | `agent::NewSession` | yes | always |
| New Session in Folder › (dyn: one item per workspace folder) | `menu::NewSessionInFolder { index }` | yes | a workspace is open |
| Session History… | `menu::SessionHistory` | yes | a workspace is open |
| --- | | | |
| Stop Turn | `agent::StopTurn` | yes | the selected session's turn runs |
| Clear Conversation… | `menu::ClearConversation` | — | |
| Compact Conversation | `menu::CompactConversation` | — | |
| --- | | | |
| Open Side Chat | `menu::OpenSideChat` | — | |
| Follow the Agent | `menu::FollowAgent` | — | |
| Review Changes | `menu::ReviewChanges` | — | |
| --- | | | |
| Mode › (off) | | — | |
| Model › (off) | | — | |
| Agent › (off) | | — | |
| --- | | | |
| Rename… | `menu::RenameSession` | — | |
| Mark as Done | `agent::MarkSessionDone` | yes | a session not in Done is selected |
| Export as Markdown… | `menu::ExportMarkdown` | — | |
| Copy Transcript | `menu::CopyTranscript` | — | |
| --- | | | |
| Show Usage | `menu::ShowUsage` | — | |
| Agents and Usage… | `menu::AgentsAndUsage` | yes | always |

## Git

| Item | Action | Now | When |
|---|---|---|---|
| Commit… | `menu::Commit` | — | |
| Commit Staged | `menu::CommitStaged` | — | |
| Draft Commit Message | `menu::DraftCommitMessage` | — | |
| --- | | | |
| Pull | `menu::Pull` | — | |
| Pull (Rebase) | `menu::PullRebase` | — | |
| Push | `menu::Push` | — | |
| Push (Force)… | `menu::PushForce` | — | |
| Fetch | `menu::Fetch` | — | |
| Sync | `menu::Sync` | — | |
| --- | | | |
| Branch › (off) | | — | |
| Checkout to… | `menu::CheckoutTo` | — | |
| Worktree › (off) | | — | |
| Stash › (off) | | — | |
| Tags › (off) | | — | |
| --- | | | |
| Create Pull Request… | `menu::CreatePullRequest` | — | |
| Open Git Graph | `graph::ShowGraph` | yes | a repository is open |
| Git Settings… | `menu::GitSettings` | yes | always |

Git writes (Commit, Pull, Push, Fetch, Sync) already run from the Source Control view and the graph
(`004`, `023`); this feature leaves them disabled in the menu and lets those features route their
existing operations to the action, because each needs a target repository that the menu does not
pick (open question for `004`/`023`: the active folder's repository, or ask).

## Terminal

| Item | Action | Now | When |
|---|---|---|---|
| New Terminal | `terminals::NewTerminal` | yes | a workspace is open |
| Split Terminal | `menu::SplitTerminal` | yes (`071`) | a terminal is active, with room for another beside it |
| New Terminal in Folder › (dyn) | `menu::NewTerminalInFolder` | yes (`071`) | a workspace is open |
| --- | | | |
| Run Task… | `menu::RunTask` | — | |
| Run Last Task | `menu::RunLastTask` | — | |
| Show Running Tasks… | `menu::ShowRunningTasks` | — | |
| Stop Task… | `menu::StopTask` | — | |
| --- | | | |
| Run Selected Text | `menu::RunSelectedText` | yes (`071`) | a file tab that shows its text is in front |
| Run Active File | `menu::RunActiveFile` | yes (`071`) | a file that the system may execute is in front |
| --- | | | |
| Clear | `menu::ClearTerminal` | yes (`071`) | a terminal is active and in no full-screen program |
| Kill Terminal | `menu::KillTerminal` | yes (`071`) | a terminal is active |

## Help

| Item | Action | Now | When |
|---|---|---|---|
| Welcome | `menu::Welcome` | — | |
| Show All Commands | `palette::OpenCommands` | yes | always |
| Documentation | `menu::Documentation` | yes | always |
| Keyboard Shortcuts Reference | `menu::KeyboardShortcuts` | yes | always |
| --- | | | |
| Release Notes | `menu::ReleaseNotes` | yes | always |
| Report Issue | `menu::ReportIssue` | yes | always |
| --- | | | |
| View Logs | `menu::ViewLogs` | — | |
| Toggle Developer Tools | `menu::ToggleDeveloperTools` | — | |
| --- | | | |
| Check for Updates… | `menu::CheckForUpdates` | yes | always |
| About Coris | `menu::About` | yes | always |

## Coris (macOS only, R8)

| Item | Action |
|---|---|
| About Coris | `menu::About` |
| --- | |
| Settings… | `settings::OpenSettings` |
| Check for Updates… | `menu::CheckForUpdates` |
| --- | |
| Services › | `os_submenu(Services)` |
| --- | |
| Quit Coris | `menu::Quit` |

On macOS, File drops its last separator and Exit, and Preferences ›; Help drops its last group
(Check for Updates…, About Coris) and the separator before it.

## Palette names (R10)

`palette_title(menu, item)` = `"<Menu>: <label>"` with a trailing "…" removed. Show All Commands and
Command Palette… run the same action and keep one command, "View: Command Palette". New Session is
"Session: New Session" with the alias "File: New Session". Items with an argument (Open Recent
entries, Preferences pages, New Session in Folder) are not palette commands; Preferences pages are
reached through "Preferences: Open Settings" as today.

## Default bindings this feature adds or moves (R3, R4)

| Action | macOS | Linux, Windows |
|---|---|---|
| `agent::NewSession` | ⌘N | Ctrl N |
| `agent::RejectAgentHunk` (moved) | ⌘⌥N | Ctrl Alt N |
| `menu::CloseWindow` | ⇧⌘W | Ctrl Shift W |
| `menu::Quit` | ⌘Q | Ctrl Q (as in VS Code, decided by the user 2026-12-21); a focused terminal keeps it on Linux |
