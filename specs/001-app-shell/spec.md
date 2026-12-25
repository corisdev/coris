# Feature Specification: Workspace, Files tab and layered settings

**Feature Branch**: `feat/001-app-shell`

**Created**: 2026-12-11

**Status**: Implemented; the workspace chip is gone (design `b0b3d17`, Clarifications, Session 2026-12-13): its items are in the File menu and the palette (`035-menu-bar`), Remove folder in the Explorer's More Actions menu

**Input**: Milestone M1 of `docs/ARCHITECTURE.md`: multi-folder workspace, file tree, layered settings and the saved window layout, fed into the Files tab of the right sidebar that `003-main-shell` drew with sample data. Rewritten on 2026-12-12 against the design: the first draft (written before the design) asked for a generic left/bottom/right dock with the explorer on the left and for settings edited only as files; the design instead fixes the columns of `003-main-shell`, puts Files in the right sidebar, opens workspaces from Welcome (`009-welcome`) and edits settings in Settings (`007-settings`, `014-settings-general`).

**Design reference**: `shoaldev/shoal-design` @ `fc62caf`

**Screens**: `screens/Main.dc.html` (Files tab, workspace chip in the title bar), `screens/SettingsGeneral.dc.html` ("Hide ignored files")

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

The interface of the Files tab already exists with sample data (`003-main-shell`). This feature replaces that sample data with real data and builds the core the other specs wait on:

- `coris_project`: the file tree of one folder, ignore rules and the file watcher.
- `coris_workspace`: the workspace (open, add and remove folders, save to and open from `.coris-workspace`), the recent workspaces list and the per-workspace layout, both in SQLite in the user data directory.
- `coris_settings`: loading, merging and watching the user, workspace and project layers, and writing one value to one layer.

What other specs build on top of it, and so is not part of this feature:

| Built here | Used by |
|---|---|
| Open folder, open workspace file, recent list | Welcome buttons and RECENT list (`009-welcome`, Part B) |
| Resolve and write settings per layer | Settings pages and scope chips (`007-settings`, `014`–`017`, Part B) |
| Layout store per workspace | Split view restore (`011-split-view`, FR-010) |
| File watcher | Git panel refresh on file changes (`004-git-panel`, Part B) |
| Trusted folders saved in user data | First git write in an untrusted folder (`004-git-panel`, FR-019; `015-settings-permissions`) |

Until `009-welcome` Part B lands, a workspace is opened from the command line (`coris <folder or .coris-workspace file>`) or from File › Open Folder… and Open Workspace from File… (`035-menu-bar`), which are palette commands too.

## Clarifications

### Session 2026-12-12

- Q: Where is the explorer? → A: In the Files tab of the right sidebar (320 wide), as the design draws it; there is no separate left explorer panel and no generic dock.
- Q: Are ignored entries dimmed or hidden? → A: Settings › General "Hide ignored files" decides (`014-settings-general`), off by default since 2026-12-24, as in VS Code: when off, ignored entries are shown in `muted`, as the design draws `target`; when on, they are left out of Files.
- Q: Can the sidebars be resized? → A: No. The design gives fixed widths (264 and 320); resizing is not designed. "Layout" in this feature means what the design does let the user change: the active right tab, which Files folders and directories are expanded, the selected entry, and (once `011-split-view` lands) the split and whether the right sidebar is shown.
- Q: Where are Remove folder and Save workspace as… offered? The design draws the title bar chip with ▾ but no menu. → A: The chip opens a menu (styled as the dropdowns of `Menus.dc.html`): "Open folder…", "Open workspace file…", "Add folder to workspace…", "Remove folder" with one item per folder, "Save workspace as…". This extends the design and is listed under Deviations until the design draws it.

### Session 2026-12-13 (design `de6c5d2`, `b0b3d17`: command center and menu bar)

- Q: The title bar no longer has the workspace chip. Where do its items go? → A: The workspace name moves into the command center (`008-command-palette`, FR-015). "Open Folder…", "Open Workspace from File…", "Open Recent ›", "Add Folder to Workspace…", "Save Workspace As…" and "Close Folder" are File menu items (`035-menu-bar`), each also a palette command; removing one folder stays in the Explorer's More Actions menu (2026-12-14: no palette command, as `035-menu-bar` puts it). Open Recent is also the quick pick's Recent mode (Ctrl R, `008-command-palette` User Story 6). The behavior of User Story 2 and FR-002 is unchanged; only the place of the controls moves, so User Story 2, scenarios 2, 3 and 5, read "the File menu or the palette" in place of "the workspace chip menu" once `035-menu-bar` lands, and the chip is removed then.
- Q: Can the sidebars be resized now? → A: Yes, from design `e26a2e6` (`EditorDetails.dc.html` card 3); widths are saved per workspace with the layout built here. The rule is `003-main-shell` User Story 6; this answers the 2026-12-12 question above anew.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open a folder and browse it in Files (Priority: P1)

A developer starts Coris on a project folder and sees its files in the Files tab. They expand and collapse directories, and ignored files stay out of the way.

**Why this priority**: Every later feature (editing, git, agents) acts on an open project. It is the milestone's "done when": a folder opens and its tree can be browsed.

**Independent Test**: Run `coris <folder>` on a folder with nested directories and a `.gitignore`; the Files tab matches the folder on disk.

**Acceptance Scenarios**:

1. **Given** Coris is started with a folder path, **When** the window shows, **Then** the Explorer view of the right sidebar has a 35-high title row (the workspace or folder name, then New File, New Folder, Refresh Explorer, Collapse Folders in Explorer and More Actions) and lists that folder as one root row (chevron, root folder icon, name in `foreground-bright` weight 600) with its children below it, directories before files, each group sorted by name, case-insensitively. Rows are 22 high, each level indented 8 more with a 1 px indent guide, and carry a file or folder icon of the Material Icon Theme chosen by file name, extension or folder name (open and closed folders differ).
2. **Given** an open folder, **When** the user clicks a collapsed directory, **Then** its chevron turns down and its children appear one level deeper; clicking it again collapses it. A root row collapses and expands its folder the same way.
3. **Given** a folder whose `.gitignore` excludes `target/`, **When** "Hide ignored files" is off (the default), **Then** `target` is listed in `muted`; **When** it is on for this folder, **Then** `target` is not listed.
4. **Given** an open folder, **When** a file or directory is created, renamed or deleted outside Coris inside an expanded directory, **Then** Files reflects it within 1 second without user action; expansion and selection of unaffected entries are kept.
5. **Given** a file row, **When** the user clicks it, **Then** the row is selected (`selected` background); opening the file in the center is M2.
6. **Given** a folder that is a git repository, **When** Files lists a changed file, **Then** the row shows its status letter and color as in `003-main-shell`, from `coris_git` (`004-git-panel`); a folder that is not a repository shows no letters.
7. **Given** each root row, **When** it renders, **Then** its LSP chip shows "LSP on" or "LSP off" from the folder's resolved `lsp.enabled` setting; switching it stays out of scope (M2).
8. **Given** a selected entry, **When** the user presses New File or New Folder, **Then** a name field opens in the tree in the selected folder (or the folder of the selected file, or the first folder); Enter creates the file or folder (a name with `/` creates the folders on the way), selects it and opens a new file in the editor; Escape or leaving the field creates nothing. A name that is empty, leaves the folder, or is already taken keeps the field open with the reason under it in `danger`; nothing is ever overwritten.
9. **Given** an expanded tree, **When** the user presses Collapse Folders in Explorer, **Then** every folder and root collapses; Refresh Explorer reads every expanded directory again.
10. **Given** a directory holding changed files, **When** it renders, **Then** its name takes the color of its most important change (conflicted, then modified, then deleted, then added) and it shows a dot after the name.
11. **Given** a directory whose only child is one directory, **When** it is listed, **Then** both share one row (`a/b/c`), as VS Code's compact folders: a click opens the last one and shows its files, the context menu acts on the last one, and a second child splits the row. Symlinks do not share a row.

---

### User Story 2 - Work with several folders in one workspace (Priority: P2)

A developer whose work spans several repositories adds them all to one workspace, saves it, and reopens it later with the same folders.

**Why this priority**: Multi-root workspaces are a stated product requirement and shape how projects are identified everywhere else (sessions, git, settings scopes).

**Independent Test**: Add two folders, save the workspace to a file, quit, run `coris <file>`; both folders are back in the same order.

**Acceptance Scenarios**:

1. **Given** a workspace with one folder, **When** the user picks "Add folder to workspace…" in the More Actions (…) menu of the Explorer title row and picks a second folder in the system folder picker, **Then** Files shows both as separate root rows, in the order added
2. **Given** a workspace with two folders, **When** the user picks it under "Remove folder" in the Explorer's More Actions menu, **Then** its root row disappears and nothing on disk is deleted.
3. **Given** a workspace with folders, **When** the user picks "Save workspace as…" in the Explorer's More Actions menu, File › Save Workspace As… or the palette, and chooses a file, **Then** a `.coris-workspace` file is written with the folders in order, paths relative to the file where the folder lies under the file's directory and absolute otherwise; opening that file later restores the same folders in the same order.
4. **Given** a workspace file that lists a folder which no longer exists, **When** it is opened, **Then** the other folders load and the missing one shows as a root row in `muted` with "Folder not found" and no children.
5. **Given** File › Open Folder… or Open Workspace from File…, or the same palette command, **When** the user picks a folder or file, **Then** it replaces the current workspace after saving its layout.
6. **Given** the user picks a folder that is already in the workspace, **When** they confirm, **Then** no duplicate is added and a toast says "<folder> is already in this workspace" (`013-dialogs`).
7. **Given** any workspace was opened, **When** it is opened, **Then** it moves to the top of the recent workspaces list (name, path, number of folders, time opened), which `009-welcome` shows.

---

### User Story 3 - The window comes back as it was left (Priority: P3)

A developer quits with some directories expanded and the Changes tab active, and finds the window the same way when they reopen the workspace.

**Why this priority**: Saves a few clicks per start; the window is usable without it.

**Independent Test**: Expand two directories, select a file, switch to Changes, quit, reopen the workspace; the same state shows.

**Acceptance Scenarios**:

1. **Given** a changed layout, **When** the user reopens the same workspace, **Then** the active right tab, the expanded folders and directories, and the selected entry are restored.
2. **Given** a restored layout naming a directory that no longer exists, **When** the workspace opens, **Then** that entry is dropped silently and the rest is restored.
3. **Given** a folder opened without a workspace file, **When** it is reopened from the recent list or the command line, **Then** its layout is restored too (keyed by the folder path).

---

### User Story 4 - Settings apply in layers (Priority: P3)

A developer sets a preference for themselves, and a folder overrides it for that folder only.

**Why this priority**: The Settings pages (`007`, `014`–`017`) and the per-folder language server switch (M2) cannot save anything without it.

**Independent Test**: Set `lsp.enabled = false` in the user file and `true` in one folder's `.coris/settings.toml`; that folder's chip reads "LSP on", every other folder's "LSP off".

**Acceptance Scenarios**:

1. **Given** a value in user settings only, **When** a folder's settings are resolved, **Then** the user value applies.
2. **Given** the same key in user, workspace and folder settings, **When** resolved for that folder, **Then** the folder value wins; for another folder of the workspace, the workspace value wins.
3. **Given** a settings file is edited outside Coris while it runs, **When** it is saved, **Then** the new values apply within 1 second without restarting.
4. **Given** a settings file with a syntax error, **When** it is loaded, **Then** the last valid values of that layer stay in effect and a banner names the file, line and column (`013-dialogs`, window banner).
5. **Given** a setting marked "user only" (`014-settings-general`), **When** a workspace or folder layer sets it, **Then** it is ignored and the user value applies.
6. **Given** a request to write one value to one layer, **When** it is written, **Then** only that key of that file changes; comments and other keys of a TOML file are kept.

### Edge Cases

- A directory with tens of thousands of entries: Files stays responsive, rows are drawn only while visible, and collapsed subdirectories are not read.
- A directory the user cannot read: its row shows "Cannot read" in `muted` when expanded; the rest of the tree works.
- Symlinks, including cycles: listed as symlinks with the kind of their target; a symlinked directory expands, but a cycle back to an ancestor is never followed.
- A workspace folder nested inside another workspace folder: both are allowed and shown as separate roots; the watcher reports a change once per root that contains it.
- The workspace file is moved together with its folders: relative paths still resolve.
- The user settings file does not exist: defaults apply; it is created on the first write.
- A large burst of changes (a `cargo build`, a branch switch): Files refreshes at most once per 100 ms per directory and stays responsive.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Users MUST be able to open a folder as a new workspace (from the command line in this feature; from Welcome in `009-welcome`).
- **FR-002**: Users MUST be able to add folders to and remove folders from the open workspace, from the Explorer's More Actions menu, and add them from File › Add Folder to Workspace… and the palette; adding a folder already in it MUST be refused with a message.
- **FR-003**: The system MUST save a workspace to a `.coris-workspace` file and reopen it from that file, keeping folder order and display names.
- **FR-004**: The system MUST keep a list of recently opened workspaces and single folders, newest first, in SQLite in the user data directory, and offer it to `009-welcome`.
- **FR-005**: Files MUST show each workspace folder as a root row with its tree below, reading a directory's children only when it is expanded, except to look for directories that hold only one directory (scenario 11).
- **FR-006**: Files MUST apply git ignore rules (`.gitignore`, `.git/info/exclude`, the user's global excludes file) per "Hide ignored files": leave ignored entries out when on, show them in `muted` when off. In a repository they apply as in git: the rules above the opened folder count, and a tracked file, or a folder holding one, is never ignored. An edited `.gitignore` applies at once to the open folders below it.
- **FR-007**: Files MUST update when files change on disk, within 1 second.
- **FR-008**: Opening a folder or a workspace file MUST NOT run any program or script from it (constitution III); reading `.coris/settings.toml` MUST NOT start a language server or anything else on its own.
- **FR-009**: The system MUST save each workspace's layout (active right tab, expanded entries, selection) in SQLite, not in the workspace file, and restore it when the workspace is reopened.
- **FR-010**: The system MUST resolve settings from user (`~/.config/coris/settings.toml`), workspace (the `settings` key of the workspace file) and folder (`<folder>/.coris/settings.toml`) layers, the most specific layer winning per key, and "user only" settings MUST come from the user layer alone.
- **FR-011**: The system MUST reload settings when their files change, and keep the last valid values of a layer when its file is invalid, telling the user where the error is.
- **FR-012**: The system MUST write a single value to a single layer without rewriting other keys or comments.
- **FR-013**: The system MUST store the trusted folders list of `015-settings-permissions` in the user data directory, so `004-git-panel` can ask before the first write in an untrusted folder.

Out of scope for this feature: opening or editing file contents (M2); creating, renaming or deleting files from Files (M2); the LSP switch (M2); the "agent" chip on file rows (M6); the Welcome screen and the Settings pages themselves (their own specs); resizable or collapsible sidebars (not in the design).

### Key Entities

- **Workspace**: an ordered set of folders shown in one window, with its own settings layer; either saved in a `.coris-workspace` file or a single folder opened alone.
- **Folder (project)**: one root of a workspace; the unit that settings, language servers, git repositories and agent sessions attach to.
- **Entry**: a file, directory or symlink inside a folder, with its ignored state.
- **Recent workspace**: path of the workspace file or folder, name, number of folders, time last opened.
- **Layout**: per workspace, the active right tab, expanded entries and selection; later the split.
- **Settings layer**: the values from one source (user, workspace or folder), with the file it was read from and its last parse error.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From a cold start, `coris <folder>` shows the folder's top-level entries in under 2 seconds for a project of 100,000 files.
- **SC-002**: Expanding a directory of 10,000 entries shows them in under 500 ms, and scrolling Files stays smooth.
- **SC-003**: A change made on disk appears in Files within 1 second.
- **SC-004**: A saved workspace reopens with 100% of its folders, order and layout intact.
- **SC-005**: Opening any folder or workspace file starts zero child processes.
- **SC-006**: `coris_project`, `coris_workspace` and `coris_settings` have unit tests for listing, ignore rules, watcher events, the workspace file round trip, the recent list, layer merging and single-value writes, none of which need GPUI (constitution I and II).

## Assumptions

- macOS and Linux only for this feature.
- One workspace per window; several windows can be open at once (`036-multi-window`).
- The user data directory is `~/.local/share/coris` on Linux and `~/Library/Application Support/Coris` on macOS; the user settings file stays at `~/.config/coris/settings.toml` on both, as `docs/ARCHITECTURE.md` says.
- The workspace name is the workspace file's name without extension, or the folder name for a single folder.
- Ignore state is derived from ignore files alone; no git repository access is needed for it.

## Deviations from the design

Filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|
| Explorer, More Actions (…) | No menu drawn | A menu with "Add folder to workspace…", "Save workspace as…" and "Remove folder" with one row per folder (dimmed while there is one), 240 wide, `elevated`, `border-strong`, radius 8 as `Menus.dc.html`, rows 28 high | The design moves Add folder to this button (`fc62caf`) without drawing the menu. |
| Explorer, New File and New Folder field | Not drawn | A 20-high field in the tree with a `primary` outline (`danger` with an error), the reason on the row below | VS Code's inline field; the design has the buttons only. |
| Icons | Lucide-style SVG paths | VS Code's codicons for actions and twisties, the Material Icon Theme for files and folders (`assets/icons/README.md`) | The user asked for these icon sets. |
| Files, agent chip on file rows, LSP chip action | "agent" chip on agent-created files; chip toggles the server | Not drawn; chip shows the state only | Agents are M6, the switch is M2 (spec Scope). |
| Files, selected row | Row of the file open in the editor | Row last clicked | No editor before M2. |
| Window banner | `Notifications.dc.html` window banner, informational and warning variants | Warning variant only (`3b372d`, 34 high) | Only warnings exist so far. The info variant, with an action and a ×, exists since `045-auto-update`. |
