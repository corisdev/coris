# Feature Specification: Command palette

**Feature Branch**: `feat/008-command-palette`

**Created**: 2026-12-11

**Status**: Implemented (symbols wait for `019-lsp`; FR-012, menu items as commands, built by `035-menu-bar`)

**Input**: One field to jump to a session, file or symbol, or run a command. Depends on `003-main-shell`.

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

**Screens**: `screens/CommandPalette.dc.html`; `screens/SettingsKeymap.dc.html` (bindings); from `de6c5d2` also `screens/Main.dc.html` (the command center in the title bar); `screens/MenuBar.dc.html` (rules: every menu item is a command)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface**: User Stories 1 and 2. The palette opens and closes, filters sessions, files, symbols and commands, and is driven by keyboard. Sessions, files and the target views already exist, so there is no sample-data stage (plan research R1); only symbols come from `crates/coris_ui/src/sample.rs`, in tests, until `019-lsp`.
- **Part B, real data**: User Story 3. Sessions come from `coris_agent` (M6 in `docs/ARCHITECTURE.md`), files from `coris_project` (M1), symbols from `coris_lsp` (M2), commands and their key bindings from the keymap (M7, the milestone that names the command palette).

## Clarifications

### Session 2026-12-13

- Q: What does an empty query show? → A: Recently opened items: those chosen through the palette, per workspace, newest first, under their usual group headings; items that no longer exist or cannot run now are left out. With no recent items, the list is empty.
- Q: Where do symbols come from? → A: Only from folders whose language servers are on; no index of our own. With no server running, the SYMBOLS group is empty.
- Q: Are content matches part of FILES? → A: No. FILES matches file names and paths only; searching contents belongs to the Search tab (`010-search`).
- Q: Can Ctrl/Cmd Shift P open the palette, as in VS Code? → A: Yes, alongside Ctrl K: Ctrl K opens it with an empty query, Ctrl Shift P (⌘⇧P on macOS) opens it with `>` already typed, so only commands show.

### Session 2026-12-13 (design `de6c5d2`: command center and quick pick)

- Q: What replaces the palette of User Story 1? → A: A quick pick after VS Code, opened from the command center in the title bar, with three modes: Files (Ctrl P), Commands (`>` or Ctrl Shift P) and Recent (Ctrl R). User Stories 4 to 6 replace User Story 1, scenarios 1, 2 and 7, User Story 2, scenarios 2 and 3, and FR-001.
- Q: Does Ctrl K still open the palette? → A: No. Ctrl K is left free as the first step of chords (Ctrl K Ctrl W, Ctrl K U); `017-settings-keymap` drops it from the defaults.
- Q: Which prefixes exist now? → A: `>` commands, `%` search for text (hands the query to `010-search`), `#` go to session, `@` go to symbol in the active editor, `?` lists the modes. The old `@` for symbols of the whole workspace becomes "Go to Symbol in Workspace…" (Ctrl T) of the Go menu, still served by `019-lsp`.
- Q: Where do Go Back and Go Forward take the user? → A: Through a per-window history of places, where a place is an editor tab with its caret line or a session's Chat tab. A jump of more than 10 lines in one file counts as a new place, as in VS Code. Only the app's own jumps are recorded (opening or switching to a file, a search match, a symbol, a session); a click or key inside a file is not.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Jump anywhere from one field (Priority: P1)

A developer presses Ctrl K, types a few letters, and goes to the matching session, file or symbol.

**Why this priority**: The palette is the fastest way around a workspace with several folders and sessions.

**Independent Test**: In a workspace with a folder and a session, press Ctrl K, type a query, move with the arrows, press Enter; the chosen item opens and the palette closes.

**Acceptance Scenarios**:

1. **Given** the main window, **When** the user presses Ctrl K or clicks the command field in the title bar, **Then** the palette opens: 640 wide, 96 from the top of the window, centered, on a dimmed backdrop, with a `panel` background, a `border-strong` outline and a radius of 10.
2. **Given** the palette, **When** it renders, **Then** a 48-high input at 15 in `foreground-bright` has focus, with an "Esc" chip on the right.
3. **Given** a query, **When** results render, **Then** they are grouped under the headings SESSIONS, FILES, SYMBOLS and COMMANDS, in that order, each heading upper case at 11, weight 600, `muted`; empty groups are not shown.
4. **Given** a result row, **When** it renders, **Then** it is 34 high and shows a 64-wide kind column in `muted` at 11 (the folder for sessions and files, `fn` or `struct` and so on for symbols, the area for commands), the name in `foreground-bright`, and a detail on the right in the code font in `muted` (agent and state, path, file and line, or key binding).
5. **Given** results, **When** the user presses Up or Down, **Then** the highlight, shown with the `selected` background, moves through all groups as one list; Enter opens the highlighted item.
6. **Given** the palette, **When** the user presses Escape or clicks the backdrop, **Then** it closes and focus returns where it was.
7. **Given** the footer, **When** it renders, **Then** it reads "↑↓ move", "Enter open", "> commands only", "@ symbols only" in `muted` at 12, above a `border` divider.
8. **Given** the palette opens with an empty query, **When** it renders, **Then** it shows the items recently opened through it in this workspace, newest first within each group; with none, the list is empty.

---

### User Story 2 - Narrow to commands or symbols (Priority: P2)

The developer types `>` to see only commands, or `@` to see only symbols.

**Why this priority**: Saves typing for frequent users; the plain query still finds everything.

**Independent Test**: Type `>set` and `@ref` (symbols from the sample data); only one group remains each time. Press Ctrl Shift P; the input reads `>` and only COMMANDS show.

**Acceptance Scenarios**:

1. **Given** a query starting with `>`, **When** results render, **Then** only COMMANDS are shown, matched against the rest of the query.
2. **Given** the main window, **When** the user presses Ctrl Shift P, **Then** the palette opens with `>` in the input and the cursor after it, showing all commands.
3. **Given** a query starting with `@`, **When** results render, **Then** only SYMBOLS are shown.
4. **Given** a command row, **When** the user chooses it, **Then** the command runs; commands with a key binding show it as the detail (for example "Ctrl ,", "Ctrl Shift F").

---

### User Story 3 - Results come from the workspace (Priority: P2)

Part B. Sessions, files, symbols and commands are those of the open workspace, ranked by how well they match.

**Why this priority**: The M7 deliverable.

**Independent Test**: In a real workspace, type part of a file name from the second folder; it appears with its folder and opens in the editor at Enter.

**Acceptance Scenarios**:

1. **Given** a query, **When** results render, **Then** names matching the query in order (not necessarily contiguous) are shown, best matches first within each group.
2. **Given** a file result, **When** chosen, **Then** the file opens in the editor (M2); a symbol result opens its file at its line.
3. **Given** a session result, **When** chosen, **Then** that session is selected and shown in the center.
4. **Given** symbol search, **When** results render, **Then** symbols come only from folders whose language servers are on; with none on, the SYMBOLS group is not shown.
5. **Given** a file whose name does not match but whose contents do, **When** results render, **Then** it is not listed: FILES matches names and paths only, and content search stays in the Search tab (`010-search`).
6. **Given** a large workspace, **When** the user types, **Then** results update without blocking typing.

### User Story 4 - The command center opens a quick pick (Priority: P1)

*Design `de6c5d2`. Not built yet.*

The centre of the title bar is a box with the workspace name; clicking it or pressing Ctrl P opens a quick pick that lists the modes, then recent sessions and files, and filters as the user types.

**Why this priority**: It replaces the entry point of User Story 1; without it the new title bar has no palette.

**Independent Test**: Click the command center: the quick pick opens over it with the mode rows and recent items; type "ord"; the mode rows go away and `orders.rs` is first; Enter opens it.

**Acceptance Scenarios**:

1. **Given** the title bar, **When** it renders, **Then** the command center is Go Back and Go Forward (26 × 26, Ctrl Alt - and Ctrl Shift - on Linux, ⌃- and ⌃⇧- on macOS; Forward dimmed when there is nothing ahead) and a 420 × 26 box, radius 6, `sunken` with a `border-strong` outline, a search icon and the name of the open folder or workspace centred ("shop-platform (Workspace)"), in `foreground` at 12.
2. **Given** a click on the box or Ctrl P, **When** the quick pick opens, **Then** it is 600 wide, anchored at the top over the command center, with no dimmed backdrop; the input has focus.
3. **Given** an empty input in Files mode, **When** it renders, **Then** it lists the mode rows (Go to File · Ctrl P, Show and Run Commands `>` · Ctrl Shift P, Search for Text `%`, Go to Session `#`, Go to Symbol in Editor `@` · Ctrl Shift O, Go to Line `:` · Ctrl G (`068`), Open Recent · Ctrl R, More `?`), each 24 high at 13 with key chips on the right, then the recently opened sessions and files, the first marked "recently opened"; a session row reads "session · <folder> · <agent>", a file row "<folder> · <path>".
4. **Given** typed text, **When** it does not start with a prefix, **Then** the mode rows are hidden and sessions and files are filtered by name; "No matching results" when none match.
5. **Given** a mode row, **When** the user picks it, **Then** the input takes its prefix and the list switches to that mode.
6. **Given** the footer, **When** it renders, **Then** it reads "Ctrl P files", "Ctrl Shift P commands", "Ctrl R recent folders and workspaces" and "Esc".
7. **Given** Go Back or Go Forward (button or its key), **When** pressed, **Then** the window returns to the previous or next place in its history (Clarifications).

---

### User Story 5 - Commands mode (Priority: P1)

*Design `de6c5d2` and `b0b3d17`. Not built yet.*

**Why this priority**: Commands are how every menu item and many features without a button are reached.

**Independent Test**: Press Ctrl Shift P; the input holds `>`; the first row is marked "recently used"; type "pull"; "Git: Pull (Rebase)" appears and runs on Enter.

**Acceptance Scenarios**:

1. **Given** `>` as the first character or Ctrl Shift P, **When** the list renders, **Then** it shows "Category: Name" rows ("Git: Pull (Rebase)", "Session: Clear Conversation"), key binding chips on the right, the most recently used command first and marked "recently used".
2. **Given** the menu bar of `035-menu-bar`, **When** commands are listed, **Then** every menu item is also a command named "<Menu>: <Item>"; a command whose menu item is disabled is not run and says why.
3. **Given** Backspace on the `>` of an otherwise empty input, **When** pressed, **Then** the quick pick returns to Files mode.

---

### User Story 6 - Recent folders and workspaces (Priority: P2)

*Design `de6c5d2`. Not built yet.*

**Why this priority**: Replaces the Open Recent list of the removed workspace chip.

**Independent Test**: Press Ctrl R; the folders and workspaces opened before are listed with their paths; point at one and press ×; it leaves the list; Ctrl+Enter on another opens it in a new window.

**Acceptance Scenarios**:

1. **Given** Ctrl R (⌃R on macOS), **When** the quick pick opens, **Then** it lists the recently opened folders and workspaces, newest first, each with its path; workspaces read "<name> (Workspace)" with their own icon; the first row is marked "folders & workspaces".
2. **Given** the pointed row, **When** it renders, **Then** it shows × which removes it from the list without touching the disk.
3. **Given** a row, **When** the user presses Enter, **Then** it opens in this window (asking about unsaved files as closing would); Ctrl+Enter opens it in a new window.

---

### Edge Cases

- No results: the palette shows a single line saying nothing matches.
- More results than fit: the list scrolls and the highlighted row stays in view.
- The same file name in two folders: both rows appear, told apart by the folder column.
- A command that cannot run now (for example Split Right while already split): it is listed; choosing it shows why and runs nothing (User Story 5, scenario 2).

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface**

- **FR-001**: The palette MUST open with Ctrl K and from the title bar's command field, open with `>` already typed with Ctrl Shift P, and close with Escape, a click outside, or Ctrl K again.
- **FR-002**: Results MUST be grouped and ordered as in User Story 1, scenario 3, and filtered by the query.
- **FR-003**: The keyboard MUST move the highlight across groups and open the highlighted item with Enter; the pointer MUST open an item with a click.
- **FR-004**: `>` and `@` prefixes MUST restrict results as in User Story 2.
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`, including a token for the backdrop's dimming; sample symbols for tests from `crates/coris_ui/src/sample.rs`.

**Part B, real data** (depends on `coris_agent`, M6; `coris_project`, M1; `coris_lsp`, M2; keymap, M7)

- **FR-006**: Each source MUST be searched without blocking the interface; results arriving late MUST NOT move the highlight away from the item the user is on.
- **FR-007**: File search MUST skip ignored files when that folder's "Use ignore files in search" is on, as Search does, and MUST never enter `.git`.
- **FR-008**: Commands MUST be the same commands the keymap binds, with their current binding shown.
- **FR-009**: Opening the palette MUST NOT start any language server.

**Design `de6c5d2` and `b0b3d17`** (not built yet)

- **FR-010**: The quick pick MUST open with Ctrl P and a click on the command center (Files), Ctrl Shift P (Commands) and Ctrl R (Recent), and close with Escape or a click outside; Ctrl K MUST NOT open it.
- **FR-011**: The prefixes `>`, `%`, `#`, `@` and `?` MUST switch mode as User Story 4 describes, and `:` as `068-editor-commands` does; `%` MUST hand the query to the Search view of `010-search`.
- **FR-012**: Every item of the menu bar MUST be a command under "<Menu>: <Item>" with the same enabled state.
- **FR-013**: The recent list MUST be kept per user, outside any settings layer, and removing an entry MUST NOT touch the disk.
- **FR-014**: Opening a recent folder MUST execute nothing in it (constitution III).
- **FR-015**: The command center MUST show the name of the open folder or workspace; with none open it reads "No workspace open" (`009-welcome`).

### Key Entities

- **Palette item**: kind (session, file, symbol, command), kind label, name, detail, action.
- **Query**: text with an optional prefix (`>` or `@`; from `de6c5d2` also `%`, `#`, `?`).
- **Recent entry**: path, kind (folder or workspace file), last opened.
- **Place**: tab and caret line, in the window's back / forward history.

## Out of scope

Editing key bindings, recently used ordering beyond the empty-query list (Clarifications), a commands-only palette separate from this one, search and replace in file contents (`010-search`).

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| FILES | "payments.rs · contains refund", a content match | Names and paths only | Clarification Q3: content search stays in the Search tab. |
| SYMBOLS | `fn refund_order`, `struct RefundRequest` | Empty in the app; filled by tests | Clarification Q2: symbols come from running language servers, which arrive with `019-lsp`. |
| COMMANDS | "Refresh graph" | "Show Git Graph" | The Git Graph has no refresh action; showing it is the command that exists. |
| COMMANDS | "Language servers: turn off for api" | Not listed | Language servers come with `019-lsp`. |
| COMMANDS | "New session · Ctrl N" | "New session" with no key | `cmd-n` is "Reject hunk" in the shell (`027`); settling the key belongs to `017-settings-keymap`. |
| Group headings | Letter spacing 0.06em | No letter spacing | GPUI has no letter-spacing style. |
| Go Back / Go Forward keys (macOS) | Alt ← / Alt → | ⌃- / ⌃⇧- on macOS, Ctrl Alt - / Ctrl Shift - on Linux | VS Code's keys; ⌥← and ⌥→ move by word in every text field on macOS (changed for Linux by the user, 2026-12-21). |
| Files placeholder | "Search files by name (append : to go to line or @ to go to symbol)" | "Search files and sessions by name" | Going to a line came with `068-editor-commands`, for the file in front only (`:42`); a file name followed by a line or a symbol is not built. |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the quick pick is 600 wide, 4 from the top, with a 28-high input and 24-high rows (Part A: 640 wide, 96 from the top, 48-high input, 34-high rows), matching `CommandPalette.dc.html` within 1 px.
- **SC-003**: Window tests show opening, filtering, prefixes, keyboard movement, Enter and Escape, with a temporary folder, the fake agent and sample symbols.
- **SC-004** (Part B): In a workspace of 100,000 files whose file list is already known (from an earlier open, or once the walk has finished), the results for a keystroke appear within 200 ms. While the first walk is running, typing never waits and files appear as they are found.

## Assumptions

- Key bindings are written as the design writes them (Ctrl K, Ctrl ,); on macOS Ctrl is ⌘ and Alt is ⌥, as Settings › Keymap states (`017-settings-keymap`). Commands show the binding currently set in the keymap, not a fixed one.
- Matching ignores case.
- Sample session names, file names and symbols in the design are illustrative.
