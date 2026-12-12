# Feature Specification: Command palette

**Feature Branch**: `feat/008-command-palette`

**Created**: 2026-12-11

**Status**: Draft

**Input**: One field to jump to a session, file or symbol, or run a command. Depends on `003-main-shell`.

**Design reference**: `corisdev/coris-design` @ `c6021cd`

**Screens**: `screens/CommandPalette.dc.html`; `screens/SettingsKeymap.dc.html` (bindings)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 and 2. The palette opens and closes, filters a placeholder list of sessions, files, symbols and commands from `crates/coris_ui/src/sample.rs`, and is driven by keyboard. Choosing a session or a command that opens one of the existing views (Settings, Git Graph, New session) works; other targets do nothing.
- **Part B, real data**: User Story 3. Sessions come from `coris_agent` (M6 in `docs/ARCHITECTURE.md`), files from `coris_project` (M1), symbols from `coris_lsp` (M2), commands and their key bindings from the keymap (M7, the milestone that names the command palette).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Jump anywhere from one field (Priority: P1)

A developer presses Ctrl K, types a few letters, and goes to the matching session, file or symbol.

**Why this priority**: The palette is the fastest way around a workspace with several folders and sessions.

**Independent Test**: With the sample data, press Ctrl K, type a query, move with the arrows, press Enter; the chosen item opens and the palette closes.

**Acceptance Scenarios**:

1. **Given** the main window, **When** the user presses Ctrl K or clicks the command field in the title bar, **Then** the palette opens: 640 wide, 96 from the top of the window, centered, on a dimmed backdrop, with a `panel` background, a `border-strong` outline and a radius of 10.
2. **Given** the palette, **When** it renders, **Then** a 48-high input at 15 in `foreground-bright` has focus, with an "Esc" chip on the right.
3. **Given** a query, **When** results render, **Then** they are grouped under the headings SESSIONS, FILES, SYMBOLS and COMMANDS, in that order, each heading upper case at 11, weight 600, `muted`; empty groups are not shown.
4. **Given** a result row, **When** it renders, **Then** it is 34 high and shows a 64-wide kind column in `muted` at 11 (the folder for sessions and files, `fn` or `struct` and so on for symbols, the area for commands), the name in `foreground-bright`, and a detail on the right in the code font in `muted` (agent and state, path, file and line, or key binding).
5. **Given** results, **When** the user presses Up or Down, **Then** the highlight, shown with the `selected` background, moves through all groups as one list; Enter opens the highlighted item.
6. **Given** the palette, **When** the user presses Escape or clicks the backdrop, **Then** it closes and focus returns where it was.
7. **Given** the footer, **When** it renders, **Then** it reads "↑↓ move", "Enter open", "> commands only", "@ symbols only" in `muted` at 12, above a `border` divider.
8. **Given** the palette opens with an empty query, **When** it renders, **Then** [NEEDS CLARIFICATION: what does an empty query show: nothing, recent items, or all sessions and commands?]

---

### User Story 2 - Narrow to commands or symbols (Priority: P2)

The developer types `>` to see only commands, or `@` to see only symbols.

**Why this priority**: Saves typing for frequent users; the plain query still finds everything.

**Independent Test**: With the sample data, type `>ref` and `@ref`; only one group remains each time.

**Acceptance Scenarios**:

1. **Given** a query starting with `>`, **When** results render, **Then** only COMMANDS are shown, matched against the rest of the query.
2. **Given** a query starting with `@`, **When** results render, **Then** only SYMBOLS are shown.
3. **Given** a command row, **When** the user chooses it, **Then** the command runs; commands with a key binding show it as the detail (for example "Ctrl N", "Ctrl ,").

---

### User Story 3 - Results come from the workspace (Priority: P2)

Part B. Sessions, files, symbols and commands are those of the open workspace, ranked by how well they match.

**Why this priority**: The M7 deliverable.

**Independent Test**: In a real workspace, type part of a file name from the second folder; it appears with its folder and opens in the editor at Enter.

**Acceptance Scenarios**:

1. **Given** a query, **When** results render, **Then** names matching the query in order (not necessarily contiguous) are shown, best matches first within each group.
2. **Given** a file result, **When** chosen, **Then** the file opens in the editor (M2); a symbol result opens its file at its line.
3. **Given** a session result, **When** chosen, **Then** that session is selected and shown in the center.
4. **Given** symbol search, **When** results render, **Then** [NEEDS CLARIFICATION: do symbols come only from folders whose language servers are on, or also from an index that runs no repository code? With servers off by default (constitution III), the first answer leaves the group empty for most folders.]
5. **Given** a file whose name does not match but whose contents do, **When** results render, **Then** [NEEDS CLARIFICATION: are content matches part of FILES, as the design's "payments.rs · contains refund" suggests, or does content search belong to the Search tab (`010-search`) only?]
6. **Given** a large workspace, **When** the user types, **Then** results update without blocking typing.

### Edge Cases

- No results: the palette shows a single line saying nothing matches.
- More results than fit: the list scrolls and the highlighted row stays in view.
- The same file name in two folders: both rows appear, told apart by the folder column.
- A command that cannot run now (for example language servers for a folder that has none): it is not listed.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: The palette MUST open with Ctrl K and from the title bar's command field, and close with Escape and a click outside.
- **FR-002**: Results MUST be grouped and ordered as in User Story 1, scenario 3, and filtered by the query.
- **FR-003**: The keyboard MUST move the highlight across groups and open the highlighted item with Enter; the pointer MUST open an item with a click.
- **FR-004**: `>` and `@` prefixes MUST restrict results as in User Story 2.
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`, including a token for the backdrop's dimming; sample content from `crates/coris_ui/src/sample.rs`.

**Part B, real data** (depends on `coris_agent`, M6; `coris_project`, M1; `coris_lsp`, M2; keymap, M7)

- **FR-006**: Each source MUST be searched without blocking the interface; results arriving late MUST NOT move the highlight away from the item the user is on.
- **FR-007**: File search MUST skip ignored files, as the explorer does.
- **FR-008**: Commands MUST be the same commands the keymap binds, with their current binding shown.
- **FR-009**: Opening the palette MUST NOT start any language server.

### Key Entities

- **Palette item**: kind (session, file, symbol, command), kind label, name, detail, action.
- **Query**: text with an optional prefix (`>` or `@`).

## Out of scope

Editing key bindings, recently used ordering beyond what the clarification decides, a commands-only palette separate from this one, search and replace in file contents (`010-search`).

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the palette is 640 wide, 96 from the top, with a 48-high input and 34-high rows, matching `CommandPalette.dc.html` within 1 px.
- **SC-003**: Window tests show opening, filtering, prefixes, keyboard movement, Enter and Escape with the sample data.
- **SC-004** (Part B): In a workspace of 100,000 files, the first results appear within 200 ms of a keystroke.

## Assumptions

- Key bindings are written as the design writes them (Ctrl K, Ctrl N, Ctrl ,); on macOS Ctrl is ⌘ and Alt is ⌥, as Settings › Keymap states (`017-settings-keymap`). Commands show the binding currently set in the keymap, not a fixed one.
- Matching ignores case.
- Sample session names, file names and symbols in the design are illustrative.
