# Feature Specification: Application menu bar

**Feature Branch**: `feat/035-menu-bar`

**Created**: 2026-12-13

**Status**: Implemented (the items of features not built yet are placed and disabled; the macOS walk of the quickstart is still to do, T027)

**Input**: The application menu bar of the design: nine menus, File, Edit, Selection, View, Go, Session, Git, Terminal, Help, with every item, separator, submenu and shortcut of the board. From design `2a56330` the menus are the operating system's own and are never drawn in Coris's title bar: on macOS the system menu bar after a "Coris" menu; on Windows and Linux the native menu of the window, where the platform gives one. Items that cannot act are disabled, never hidden; every item is also a palette command named "<Menu>: <Item>". Many items belong to features not built yet; this spec places them, disables them until their feature lands, and names the spec that owns each. The workspace items of the former title-bar workspace chip (`001-app-shell`) move to the File menu. Depends on `003-main-shell` (title bar), `008-command-palette` and `017-settings-keymap`.

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` (synced 2026-12-14 from `b0b3d17`: `2a56330` moves the menus out of the title bar to the operating system's menu; the menu contents are unchanged)

**Screens**: `screens/MenuBar.dc.html` (every menu open, the macOS menu bar, the rules)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-14

- Q: New Session (Ctrl N / ⌘N) collides with Reject agent hunk (⌘N on macOS, Ctrl Shift N elsewhere). Which moves? → A: Reject moves to ⌘⌥N / Ctrl Alt N; New Session takes Ctrl N / ⌘N everywhere.
- Q: The board gives Stop Turn the key Esc. → A: No key: Esc never stops a turn (asked by the user on 2026-12-14, `027` T096); Stop Turn runs from the menu, the palette and the Stop button.
- Q: Windows and Linux have no window menu from GPUI. → A: No menu is drawn there (the design's "where the platform gives one"); every item stays a palette command (User Story 1).

## Relation to other specs

- `003-main-shell`: the title bar. This spec draws nothing in it (design `2a56330`); the command center (Back, Forward, the 420 px box) that replaces the workspace chip and the "Ctrl K" hint is `008-command-palette`'s update to the same design change.
- `001-app-shell`: the workspace chip menu (Open folder…, Open workspace file…, Add folder to workspace…, Remove folder, Save workspace as…) is gone from the design; its items are File › Open Folder…, Open Workspace from File…, Add Folder to Workspace…, Save Workspace As… and Close Folder. Removing a single folder of a multi-folder workspace stays in the Explorer's root-row menu (`001`).
- `008-command-palette`: every menu item is registered as a palette command; the pickers several items open (Go to File…, Open Recent, Go to Session…) are its quick pick modes.
- `017-settings-keymap`: the shortcuts shown in menus are read from the active keymap; rebinding a command changes its menu.
- Each item's action belongs to the spec in the table of FR-012; this spec only places it, enables it and routes it.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Menus on Windows and Linux (Priority: P2)

*Replaced by design `2a56330`. The menus were drawn in the title bar with Alt access keys and a ☰ fold below 1100 px; the design now gives Windows and Linux "the native menu of the window, where the platform gives one". GPUI keeps the menus it is given on Windows and Linux but draws none, so Coris draws no menu there.*

A developer on Linux has no menu bar; every item is reached through its palette command (User Story 4) or its shortcut.

**Why this priority**: The items stay reachable on every platform; no menu is drawn where the platform draws none.

**Independent Test**: On Linux, the title bar has no menu labels and no ☰; ">" in the palette lists "File: Open Folder", and running it opens the folder dialog as the menu item would on macOS.

**Acceptance Scenarios**:

1. **Given** the main window on Windows or Linux, **When** it renders, **Then** the title bar shows no menu labels, no ☰ and no access keys.
2. **Given** the menus, **When** Coris starts on any platform, **Then** it hands the same menu model to the platform (GPUI `set_menus`), so a platform that draws a window menu shows it without a change here.
3. **Given** any menu item, **When** the user runs its palette command or presses its shortcut, **Then** the item's action runs, as on macOS.

---

### User Story 2 - Menus in the macOS menu bar (Priority: P1)

On macOS the same menus are in the system menu bar, after a "Coris" menu, with ⌘ shortcuts.

**Why this priority**: A Mac app without its menu bar feels broken; Quit, Settings and About are expected there.

**Independent Test**: On macOS, the system menu bar reads Coris, File, Edit, Selection, View, Go, Session, Git, Terminal, Help; Coris › Settings… opens Settings; File › Save shows ⌘S; no menu labels are drawn in the window's title bar.

**Acceptance Scenarios**:

1. **Given** macOS, **When** Coris is active, **Then** the system menu bar shows "Coris" first with About Coris, Settings…, Check for Updates…, Quit Coris, then the nine menus; the title bar draws no menu labels.
2. **Given** a shortcut shown with Ctrl on the board, **When** shown on macOS, **Then** it reads with ⌘ (and Alt as ⌥, Shift as ⇧) as the keymap binds it on macOS.
3. **Given** macOS, **When** File and Help render, **Then** Exit, Preferences ›, Close Window's Alt F4, Check for Updates… and About Coris are not repeated there: Quit, Settings, Check for Updates and About are in the Coris menu and Close Window reads ⇧⌘W.
4. **Given** an item that is disabled or checked, **When** the system menu renders, **Then** it is shown disabled or with its check mark as on other platforms.

---

### User Story 3 - Items that cannot act are disabled (Priority: P1)

**Why this priority**: The rule that keeps the menus stable while features land one by one.

**Independent Test**: With no file open, Edit › Undo, Save and Go to Line… are disabled; with no repository, every Git item but Git Settings… is disabled; with no turn running, Session › Stop Turn is disabled; Session › Open Side Chat is disabled while `029` is not built; none of them disappear.

**Acceptance Scenarios**:

1. **Given** no editor tab active, **When** a menu opens, **Then** items that need an editor (Save, Revert File, Close Editor, the Edit and Selection items, Format, Go to Line…, Go to Symbol in Editor…, Word Wrap, …) are disabled.
2. **Given** no running turn in the selected session, **When** Session opens, **Then** Stop Turn is disabled; with no selected session, the session items other than New Session, New Session in Folder ›, Session History… and Agents and Usage… are disabled.
3. **Given** the active folder is not a Git repository, **When** Git opens, **Then** every item but Git Settings… is disabled.
4. **Given** an item whose owning feature is not built (FR-012), **When** a menu opens, **Then** it is disabled, and its palette command is listed disabled too; when the feature lands, it is enabled by that feature's change without changing the menu layout.
5. **Given** a disabled item, **When** pointed at, **Then** nothing runs on click, Enter or its shortcut.
6. **Given** a toggle (Auto Save, Word Wrap, Minimap, Render Whitespace, File Blame, Column Selection Mode), **When** it is on, **Then** a check mark shows before it.

---

### User Story 4 - Every item is a palette command (Priority: P2)

**Why this priority**: One name per action across menu and palette; it builds on the palette that exists.

**Independent Test**: Open the palette on ">" and type "git pull"; "Git: Pull" and "Git: Pull (Rebase)" are listed with their shortcuts; running "Git: Pull" does what Git › Pull does.

**Acceptance Scenarios**:

1. **Given** the palette in command mode, **When** it lists commands, **Then** each menu item appears as "<Menu>: <Item>" with the item's label without a trailing "…" ("Git: Pull (Rebase)", "File: Save Workspace As") and its shortcut.
2. **Given** a submenu with fixed items (Editor Layout ›, Stash ›, …), **When** listed, **Then** each item is a command "<Menu>: <Item>"; submenus whose items change (Open Recent, Switch Editor, New Session in Folder, New Terminal in Folder, Mode, Model, Agent) are not commands themselves; their parent opens the matching picker instead ("File: Open Recent" opens the Recent mode of `008`).
3. **Given** New Session, which is in File and in Session, **When** the palette lists it, **Then** it is one command, "Session: New Session" (Ctrl N), also found by "File: New Session".
4. **Given** a palette command that already exists for the same action, **When** this feature lands, **Then** it takes the menu's name, so there is one command per action.

### Edge Cases

- A shortcut of a menu item that the focused view uses differently (Ctrl L in a terminal, ⌘Y in an editor with an agent hunk bar): the narrower context wins, as the keymap's When column says (`017`); the menu still shows the item's own binding.
- New Session (Ctrl N / ⌘N) and New Window (Ctrl Shift N) collide with Reject agent hunk (⌘N on macOS, Ctrl Shift N on Linux, `027` deviation table): Reject moves to ⌘⌥N / Ctrl Alt N, so New Session works everywhere (Clarifications 2026-12-14); New Window is bound to Ctrl Shift N / ⇧⌘N by `036-multi-window`, which owns it; Close Window closes the focused window only.
- A modal dialog is open: on macOS the menu items are disabled.
- The command an item runs fails (Pull with no upstream): the failure is shown by the owning feature as it is from its own button.
- A user binding removed in the keymap: the item shows no shortcut and still runs from the menu.

## Requirements *(mandatory)*

### Functional Requirements

**Structure**

- **FR-001**: The menu bar MUST have File, Edit, Selection, View, Go, Session, Git, Terminal and Help, in that order, with the items, order, separators, check marks, "›" submenus and "…" labels of `MenuBar.dc.html` @ `b0b3d17`.
- **FR-002**: "…" MUST mean that a dialog or picker follows; "›" MUST open a submenu; a check mark MUST show a toggle that is on.
- **FR-003**: Shortcuts MUST be read from the active keymap (`017`), the board's shortcuts being the defaults on Windows and Linux; on macOS Ctrl reads ⌘ unless the keymap binds otherwise (Close Window ⇧⌘W, Redo ⇧⌘Z, Quit ⌘Q).
- **FR-004**: New Session MUST be in File and in Session and bound to Ctrl N (⌘N).

**Platforms**

- **FR-005**: The menus MUST NOT be drawn in Coris's title bar on any platform (design `2a56330`). On Windows and Linux Coris MUST hand the menu model to the platform as on macOS, and every item MUST stay reachable through its palette command and shortcut (User Story 1).
- **FR-006**: On macOS the menus MUST be the system menu bar's, after a "Coris" menu holding About Coris, Settings…, Check for Updates… and Quit Coris; the title bar MUST NOT draw them; items moved to the Coris menu MUST NOT be repeated in File or Help. (`058` adds "Install Command Line Tool…" after Check for Updates….)

**State**

- **FR-007**: Items that need an open editor, a selected session, a running turn or a repository MUST be disabled when there is none, never hidden; enabled state MUST be current each time a menu opens.
- **FR-008**: Items whose owning feature is not built MUST be disabled, menu and palette alike; enabling them belongs to the owning feature's change.
- **FR-009**: Disabled items MUST NOT act on click, Enter or shortcut.

**Commands**

- **FR-010**: Every menu item MUST run through one command, listed in the palette as "<Menu>: <Item>" (User Story 4); the menu and the palette MUST run the same action.
- **FR-011**: Opening a menu MUST NOT run anything from the folder (constitution III); items that run the folder's code (tasks, git writes) keep the trust checks of their owning spec.

**Owners**

- **FR-012**: Each item's action MUST be the one its owning spec defines:

| Menu | Items | Owner |
|---|---|---|
| File | New Session | `006-new-session`, `027-agent-sessions` |
| File | Save, Close Editor | `018-editor` |
| File | New File, Open File…, Save As…, Save All, Auto Save, Revert File | `068-editor-commands` |
| File | Save without Formatting | `018-editor`, `075-lsp-code-edits` (formatting) |
| File | New Window, Open Folder…, Open Workspace from File…, Add Folder to Workspace…, Save Workspace As…, Close Folder | `001-app-shell` |
| File | Open Recent › | `009-welcome`, `008-command-palette` (Recent mode) |
| File | Preferences › | `007-settings` (one item per Settings page) |
| File | Close Window, Exit | this spec, with `018` FR-009 and `020` FR-009 confirmations |
| Edit | Undo, Redo, Cut, Copy, Paste, Find, Replace | `018-editor` |
| Edit | Toggle Line Comment, Toggle Block Comment | `068-editor-commands` |
| Edit | Find in Files | `010-search` |
| Edit | Replace in Files | `072-replace-in-files` |
| Edit | Format Document, Format Selection | `075-lsp-code-edits` |
| Selection | Select All, Column Selection Mode | `018-editor` |
| Selection | every other item | `068-editor-commands` |
| View | Command Palette…, Open View… | `008-command-palette` |
| View | Appearance › | `003-main-shell`, `012-main-window-controls` (sidebars, full screen) |
| View | Editor Layout › | `011-split-view`, `018-editor` (tab groups) |
| View | Explorer, Search, Source Control, Git Graph | `001-app-shell`, `010-search`, `004-git-panel`, `005-git-graph` |
| View | Tasks | `033-tasks` |
| View | Tests | `077-test-explorer` |
| View | Timeline | `034-timeline` |
| View | Problems | `019-lsp`, `012-main-window-controls` |
| View | Terminal | `020-terminal` |
| View | Word Wrap, Minimap, File Blame | `018-editor` |
| View | Render Whitespace | `068-editor-commands` |
| Go | Back, Forward, Go to File…, Go to Session… | `008-command-palette` (command center) |
| Go | Go to Symbol in Workspace…, Go to Symbol in Editor…, Go to Definition, Peek Definition, Go to Type Definition, Go to Implementations, Find All References, Peek References, Show Call Hierarchy, Next Problem, Previous Problem | `019-lsp`, `008-command-palette`, `084-editor-context-menu`, `078-peek-call-hierarchy` |
| Go | Last Edit Location, Go to Line…, Go to Bracket, Next Change, Previous Change | `068-editor-commands` |
| Go | Switch Editor ›, Switch Group › | `018-editor`, `011-split-view` |
| Session | New Session in Folder ›, Session History…, Stop Turn, Review Changes, Mode ›, Model ›, Agent ›, Mark as Done, Show Usage, Agents and Usage… | `027-agent-sessions` |
| Session | Clear Conversation…, Compact Conversation, Rename…, Export as Markdown…, Copy Transcript | `028-chat-details` |
| Session | Open Side Chat | `029-side-chat` |
| Session | Follow the Agent | `030-agent-review` |
| Git | Commit…, Commit Staged, Pull, Pull (Rebase), Push, Push (Force)…, Fetch, Sync | `004-git-panel`, `023-graph-git-operations` |
| Git | Branch ›, Checkout to… | `021-source-control-review`, `023-graph-git-operations` |
| Git | Worktree › | `027-agent-sessions` |
| Git | Stash ›, Tags › | `024-graph-stashes-tags` |
| Git | Draft Commit Message, Create Pull Request… | `031-agent-drafts` |
| Git | Open Git Graph | `005-git-graph` |
| Git | Git Settings… | `026-settings-git` |
| Terminal | New Terminal | `020-terminal` |
| Terminal | Run Task…, Run Last Task, Show Running Tasks…, Stop Task… | `033-tasks` |
| Terminal | Split Terminal, New Terminal in Folder ›, Run Selected Text, Run Active File, Clear, Kill Terminal | `071-terminal-links-find-split` |
| Help | Welcome | `009-welcome` |
| Help | Show All Commands | `008-command-palette` |
| Help | Keyboard Shortcuts Reference | `017-settings-keymap` |
| Help | Check for Updates… | `014-settings-general` |
| Help | Documentation, Release Notes, Report Issue, About Coris | this spec |
| Help | View Logs, Toggle Developer Tools | no spec yet: disabled |

- **FR-013**: Documentation, Release Notes (of the running version) and Report Issue MUST open the project's public pages in the default browser and send nothing about the user or the workspace; About Coris MUST show a dialog (`013-dialogs`) with the name, version and licence.

**Boundaries**

- **FR-014**: The menu model (menus, items, owners, enabled and checked state from the app's state) MUST be testable without a window; the GPUI layer only draws it or hands it to the system menu bar. Native macOS menus are drawn by the platform; this spec states behaviour only.

### Key Entities

- **Menu**: name, items in order.
- **Menu item**: label, command, kind (action, toggle, submenu, separator), opens a dialog ("…"), required context (editor, session, running turn, repository), owning spec, enabled, checked.
- **Command**: palette name "<Menu>: <Item>", action, shortcut from the keymap.

## Out of scope

- A Run menu and debugging.
- Menu customisation by the user.
- Menus drawn by Coris itself on Windows and Linux (labels, ☰, Alt access keys); the design removed them in `2a56330`.
- The actions of items owned by other specs (FR-012).
- The command center itself (`008-command-palette`).

## Deviations from the design

| Area | Design | This spec | Why |
|---|---|---|---|
| "Coris" chips | Session and Git carry a "Coris" chip on the board | Not shown in the app | The chip marks menus new compared with VS Code; a note for the board's reader |
| Stop Turn | Esc | No shortcut | Asked by the user: a stray Esc lost work (`027` T096) |
| macOS shortcuts | "Ctrl reads ⌘" for every item | Close Window ⇧⌘W, Redo ⇧⌘Z, Quit ⌘Q in the Coris menu | Platform conventions; Alt F4 and Ctrl Y do not exist on macOS |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; a test checks every item of the board is present in order with its default shortcut and owner.
- **SC-002**: A menu opens within one frame of the click or key on the reference machine.
- **SC-003**: Every enabled item runs the same action from the menu, its shortcut and its palette command (tested per item through the command layer).
- **SC-004**: Tests of the menu model cover disabled items with no editor, no session and no repository; a window test checks the title bar draws no menu on any platform.
- **SC-005**: On macOS the system menu bar shows the Coris menu and the nine menus with ⌘ shortcuts, checked by walking through the app.

## Assumptions

- Open Recent lists the same recent folders and workspaces as Welcome (`009`) and the palette's Recent mode, newest first, with "More…" opening that mode.
- The contents of submenus not drawn on the board come from their owning spec (Appearance: sessions sidebar, right sidebar, status bar, full screen; Editor Layout: split right, left and down; Mode, Model and Agent: the selected session's choices as the composer offers them).
- GPUI draws native menus on macOS only; on Windows and Linux it keeps the menus (`get_menus`) without drawing them, so there Coris has no visible menu and relies on the palette (User Story 1).
- Sample names in the title bar of the board ("shop-platform (Workspace)") are illustrative.
