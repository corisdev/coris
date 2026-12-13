# Feature Specification: Application menu bar

**Feature Branch**: `feat/035-menu-bar`

**Created**: 2026-12-13

**Status**: Draft

**Input**: The application menu bar of the design: nine menus, File, Edit, Selection, View, Go, Session, Git, Terminal, Help, with every item, separator, submenu and shortcut of the board. On Windows and Linux the menus sit in the title bar between the logo and the command center, Alt shows access keys, Alt plus a letter opens a menu, and below 1100 px of width they fold into one ☰ button; on macOS they go to the system menu bar after a "Coris" menu. Items that cannot act are disabled, never hidden; every item is also a palette command named "<Menu>: <Item>". Many items belong to features not built yet; this spec places them, disables them until their feature lands, and names the spec that owns each. The workspace items of the former title-bar workspace chip (`001-app-shell`) move to the File menu. Depends on `003-main-shell` (title bar), `008-command-palette` and `017-settings-keymap`.

**Design reference**: `corisdev/coris-design` @ `b0b3d17`

**Screens**: `screens/MenuBar.dc.html` (every menu open, the rules); the title bar of every screen that has one, e.g. `screens/Main.dc.html` (menu labels between the logo and the command center)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Relation to other specs

- `003-main-shell`: the title bar. This spec adds the menu labels after the logo; the command center (Back, Forward, the 420 px box) that replaces the workspace chip and the "Ctrl K" hint is `008-command-palette`'s update to the same design change.
- `001-app-shell`: the workspace chip menu (Open folder…, Open workspace file…, Add folder to workspace…, Remove folder, Save workspace as…) is gone from the design; its items are File › Open Folder…, Open Workspace from File…, Add Folder to Workspace…, Save Workspace As… and Close Folder. Removing a single folder of a multi-folder workspace stays in the Explorer's root-row menu (`001`).
- `008-command-palette`: every menu item is registered as a palette command; the pickers several items open (Go to File…, Open Recent, Go to Session…) are its quick pick modes.
- `017-settings-keymap`: the shortcuts shown in menus are read from the active keymap; rebinding a command changes its menu.
- Each item's action belongs to the spec in the table of FR-012; this spec only places it, enables it and routes it.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Menus in the title bar on Windows and Linux (Priority: P1)

A developer on Linux clicks File in the title bar and picks Open Folder…; with the keyboard, Alt F opens File and the arrows move through it.

**Why this priority**: The menu bar is how users of VS Code-like tools discover commands; on Linux it is the only menu Coris has.

**Independent Test**: On Linux, at 1440 px wide, the title bar reads logo, File … Help, then the command center; clicking Git opens its items; Alt shows the access keys; Alt F opens File; at 1000 px wide a ☰ replaces the labels and opens the same menus.

**Acceptance Scenarios**:

1. **Given** the main window on Windows or Linux, **When** it renders, **Then** the title bar shows, after the logo, the labels File, Edit, Selection, View, Go, Session, Git, Terminal, Help, then the command center.
2. **Given** a label, **When** clicked, **Then** its menu opens under it with the items, separators, submenus and shortcuts of `MenuBar.dc.html`; while one menu is open, pointing at another label opens that one instead.
3. **Given** Alt pressed and released, **When** the title bar has no open menu, **Then** each label underlines its access key and the first label is focused; Left / Right move between labels, Down or Enter opens one, Escape leaves.
4. **Given** Alt plus a menu's access key, **When** pressed outside a terminal, **Then** that menu opens with its first enabled item highlighted.
5. **Given** an open menu, **When** the user presses Up / Down, Right on a "›" item, Left in a submenu, Enter or Escape, **Then** the highlight moves, the submenu opens or closes, the item runs, or the menu closes; disabled items are skipped.
6. **Given** a window narrower than 1100 px, **When** it renders, **Then** the labels fold into one ☰ button whose menu lists the nine menus as submenus; widening the window brings the labels back.
7. **Given** a menu item, **When** chosen, **Then** the menu closes and the item's action runs as its palette command would.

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

- A terminal has focus: Alt and Alt plus a letter go to the terminal program (shells use Alt B, Alt F), as `020` FR-005 does for Ctrl letters; the menus stay reachable by mouse and the palette.
- A shortcut of a menu item that the focused view uses differently (Ctrl L in a terminal, ⌘Y in an editor with an agent hunk bar): the narrower context wins, as the keymap's When column says (`017`); the menu still shows the item's own binding.
- New Session (Ctrl N / ⌘N) and New Window (Ctrl Shift N) collide with Reject agent hunk (⌘N on macOS, Ctrl Shift N on Linux, `027` deviation table) [NEEDS CLARIFICATION: keep Reject on those keys only while the agent hunk bar is in the focused editor, or move Reject to another key? Proposed: move Reject to ⌘⌥N / Ctrl Alt N so New Session works everywhere].
- A modal dialog is open: menus do not open on Windows and Linux; on macOS their items are disabled.
- The command an item runs fails (Pull with no upstream): the failure is shown by the owning feature as it is from its own button.
- A user binding removed in the keymap: the item shows no shortcut and still runs from the menu.
- The window is resized across 1100 px while a menu is open: the menu closes.

## Requirements *(mandatory)*

### Functional Requirements

**Structure**

- **FR-001**: The menu bar MUST have File, Edit, Selection, View, Go, Session, Git, Terminal and Help, in that order, with the items, order, separators, check marks, "›" submenus and "…" labels of `MenuBar.dc.html` @ `b0b3d17`.
- **FR-002**: "…" MUST mean that a dialog or picker follows; "›" MUST open a submenu; a check mark MUST show a toggle that is on.
- **FR-003**: Shortcuts MUST be read from the active keymap (`017`), the board's shortcuts being the defaults on Windows and Linux; on macOS Ctrl reads ⌘ unless the keymap binds otherwise (Close Window ⇧⌘W, Redo ⇧⌘Z, Quit ⌘Q).
- **FR-004**: New Session MUST be in File and in Session and bound to Ctrl N (⌘N).

**Platforms**

- **FR-005**: On Windows and Linux the menus MUST be drawn in the title bar between the logo and the command center, with access keys shown on Alt, opened by Alt plus the key, navigable by keyboard as User Story 1, and folded into one ☰ button below 1100 px of window width.
- **FR-006**: On macOS the menus MUST be the system menu bar's, after a "Coris" menu holding About Coris, Settings…, Check for Updates… and Quit Coris; the title bar MUST NOT draw them; items moved to the Coris menu MUST NOT be repeated in File or Help.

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
| File | New File, Open File…, Save, Save As…, Save All, Auto Save, Revert File, Close Editor | `018-editor` |
| File | Save without Formatting | `018-editor`, `019-lsp` (formatting) |
| File | New Window, Open Folder…, Open Workspace from File…, Add Folder to Workspace…, Save Workspace As…, Close Folder | `001-app-shell` |
| File | Open Recent › | `009-welcome`, `008-command-palette` (Recent mode) |
| File | Preferences › | `007-settings` (one item per Settings page) |
| File | Close Window, Exit | this spec, with `018` FR-009 and `020` FR-009 confirmations |
| Edit | Undo, Redo, Cut, Copy, Paste, Find, Replace, Toggle Line Comment, Toggle Block Comment | `018-editor` |
| Edit | Find in Files, Replace in Files | `010-search` |
| Edit | Format Document, Format Selection | `019-lsp` |
| Selection | every item | `018-editor` |
| View | Command Palette…, Open View… | `008-command-palette` |
| View | Appearance › | `003-main-shell`, `012-main-window-controls` (sidebars, full screen) |
| View | Editor Layout › | `011-split-view`, `018-editor` (tab groups) |
| View | Explorer, Search, Source Control, Git Graph | `001-app-shell`, `010-search`, `004-git-panel`, `005-git-graph` |
| View | Tasks | `033-tasks` |
| View | Timeline | `034-timeline` |
| View | Problems | `019-lsp`, `012-main-window-controls` |
| View | Terminal | `020-terminal` |
| View | Word Wrap, Minimap, Render Whitespace, File Blame | `018-editor` |
| Go | Back, Forward, Go to File…, Go to Session… | `008-command-palette` (command center) |
| Go | Go to Symbol in Workspace…, Go to Symbol in Editor…, Go to Definition, Go to References, Next Problem, Previous Problem | `019-lsp`, `008-command-palette` |
| Go | Last Edit Location, Go to Line…, Go to Bracket, Next Change, Previous Change, Switch Editor ›, Switch Group › | `018-editor`, `011-split-view` |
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
| Terminal | New Terminal, Split Terminal, New Terminal in Folder ›, Clear, Kill Terminal | `020-terminal`, `011-split-view` (split) |
| Terminal | Run Task…, Run Last Task, Show Running Tasks…, Stop Task… | `033-tasks` |
| Terminal | Run Selected Text, Run Active File | no spec yet: disabled |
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

- **Menu**: name, access key, items in order.
- **Menu item**: label, command, kind (action, toggle, submenu, separator), opens a dialog ("…"), required context (editor, session, running turn, repository), owning spec, enabled, checked.
- **Command**: palette name "<Menu>: <Item>", action, shortcut from the keymap.

## Out of scope

- A Run menu and debugging.
- Menu customisation by the user.
- Access keys inside menus (only the nine menus have them); items are reached by arrows.
- The actions of items owned by other specs (FR-012).
- The command center itself (`008-command-palette`).

## Deviations from the design

| Area | Design | This spec | Why |
|---|---|---|---|
| Access keys | Not marked on the board | F File, E Edit, S Selection, V View, G Go, N Session, I Git, T Terminal, H Help | Session and Git would clash with Selection and Go on their first letters |
| "Coris" chips | Session and Git carry a "Coris" chip on the board | Not shown in the app | The chip marks menus new compared with VS Code; a note for the board's reader |
| macOS shortcuts | "Ctrl reads ⌘" for every item | Close Window ⇧⌘W, Redo ⇧⌘Z, Quit ⌘Q in the Coris menu | Platform conventions; Alt F4 and Ctrl Y do not exist on macOS |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; a test checks every item of the board is present in order with its default shortcut and owner.
- **SC-002**: A menu opens within one frame of the click or key on the reference machine.
- **SC-003**: Every enabled item runs the same action from the menu, its shortcut and its palette command (tested per item through the command layer).
- **SC-004**: Window tests cover opening, pointing across labels, keyboard navigation, Alt access keys, the ☰ fold below 1100 px, and disabled items with no editor, no session and no repository.
- **SC-005**: On macOS the system menu bar shows the Coris menu and the nine menus with ⌘ shortcuts, checked by walking through the app.

## Assumptions

- Open Recent lists the same recent folders and workspaces as Welcome (`009`) and the palette's Recent mode, newest first, with "More…" opening that mode.
- The contents of submenus not drawn on the board come from their owning spec (Appearance: sessions sidebar, right sidebar, status bar, full screen; Editor Layout: split right, left and down; Mode, Model and Agent: the selected session's choices as the composer offers them).
- GPUI provides native menus on macOS and none on Linux, so Linux and Windows use the menus drawn in the title bar.
- Sample names in the title bar of the board ("shop-platform (Workspace)", "2 agents running") are illustrative.
