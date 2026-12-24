# Feature Specification: Settings screen

**Feature Branch**: `feat/007-settings`

**Created**: 2026-12-11

**Status**: Implemented

**Input**: The Settings tab: section navigation and the agents table, with settings files stored as JSON. Depends on `003-main-shell`; builds on the settings layers of `001-app-shell`. The language servers section and the scope chips were moved out on 2026-12-13 (see Clarifications).

**Design reference**: `shoaldev/shoal-design` @ `c6021cd`

**Screens**: `screens/Settings.dc.html`

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

Both parts are built together on real data: the settings layers (`coris_settings`) and the agent registry (`coris_agent`) exist, so there is no sample-data stage.

- **Part A, interface**: User Stories 1 and 3. The Settings tab, its navigation, the status bar, and the agents table.
- **Part B, settings as JSON**: User Story 4. The three settings layers are read from and written to JSON files, as Zed and VS Code store theirs.

## Clarifications

### Session 2026-12-13

- Q: How far should the Language servers section go while `coris_lsp` starts no server? → A: Leave it out of this feature; it moves to `019-lsp`, with the scope chips it carries in the design, which move to the first Settings page that writes settings (`014`, `016` or `017`).
- Q: In which format are settings files stored? → A: JSON, as Zed and VS Code do (user and folder `settings.json`; the workspace file's `settings` key is already JSON).
- Q: Do settings files allow comments and trailing commas, and does writing a key keep the user's comments? → A: Yes: JSON with comments (`//`, `/* */`) and trailing commas, as Zed and VS Code read it; writing changes only that key and keeps comments, order and indentation.
- Q: What happens to an existing `settings.toml`? → A: Nothing: Coris has no users yet, so there is no migration and no notice; `settings.toml` files are no longer read.
- Q: Until the General, Permissions, Appearance and Keymap pages are built, what do their navigation entries show? → A: The entry still opens its page, which shows only its heading and "Not available yet" in `muted`.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open settings and find a section (Priority: P1)

A developer opens Settings from the title bar and moves between sections.

**Why this priority**: Every other story happens inside this screen.

**Independent Test**: Open Settings; the tab, navigation and layout match `Settings.dc.html`.

**Acceptance Scenarios**:

1. **Given** the main window, **When** the user presses the settings button in the title bar or runs "Open settings" (Ctrl ,) from the command palette, **Then** a Settings tab opens and is active in the center column, and the right sidebar is hidden.
2. **Given** the Settings tab, **When** it renders, **Then** a navigation column 180 wide on `panel`, with a `border` divider, lists General, Agents, Permissions, Appearance and Keymap as rows 30 high; the current section has the `selected` background and `foreground-bright` text, the others `muted`.
3. **Given** the content area, **When** it renders, **Then** it has a padding of 20 by 28 and sections 22 apart, each with a heading at 16, weight 600, `foreground-bright`, and a description line in `muted`.
4. **Given** the status bar, **When** Settings is active, **Then** it reads "Settings" on the left and, on the right, where the last change was saved ("Saved to <file>").
5. **Given** the navigation, **When** the user selects General, Permissions, Appearance or Keymap, **Then** that page replaces the content area (`014-settings-general`, `015-settings-permissions`, `016-settings-appearance`, `017-settings-keymap`); until a page is built, it shows only its heading and "Not available yet" in `muted`; Agents is the section of this page and selecting it brings it into view.

---

### User Story 3 - See the configured agents (Priority: P2)

The developer checks which agents Coris knows, how each is started, and whether each was found on the computer.

**Why this priority**: Needed to diagnose why an agent does not start, but sessions work without visiting it.

**Independent Test**: With the fake agent in the user settings, the table matches the design and shows it as Found.

**Acceptance Scenarios**:

1. **Given** the Agents section, **When** it renders, **Then** it explains "The chat command starts the agent's ACP adapter. The CLI command runs it in a terminal." and shows one 44-high row per agent: name (100 wide), chat command in the code font cut with an ellipsis, CLI command (60 wide), state ("Found" in `success`, "Not found" in `muted`) and an Edit button.
2. **Given** the table, **When** it renders, **Then** a "+ Add agent" button follows it.

---

### User Story 4 - Settings are stored as JSON (Priority: P2)

Part B. Coris reads and writes its settings files as JSON, like Zed and VS Code, so a developer edits them with the same habits and tools.

**Why this priority**: Every Settings page after this one writes settings; the format must be settled first.

**Independent Test**: Write a value to the user layer; `~/.config/coris/settings.json` holds it as JSON and the window applies it; edit the file by hand and the window follows.

**Acceptance Scenarios**:

1. **Given** the three layers, **When** Coris reads them, **Then** it reads the user `settings.json`, the workspace file's `settings` key and each folder's `.coris/settings.json`, and resolves them as before (a folder overrides the workspace, which overrides the user).
2. **Given** a setting changed by Coris in a file with comments and trailing commas, **When** it is saved, **Then** only that key changes in the file, comments, key order and indentation stay, and the status bar names the file written.
3. **Given** a settings file changed outside Coris, **When** it is saved, **Then** the window shows the new values (as `001-app-shell` requires).
4. **Given** a settings file with a syntax error, **When** it is read, **Then** the error is shown with its line and column and the file is not overwritten.
5. **Given** the agents table, **When** it renders, **Then** it lists the registry's agents and their found state, checked without running them.

### Edge Cases

- A leftover `settings.toml` (user or folder): ignored, with no notice; Coris has no users to migrate yet.
- A read-only settings file: the change is not made and the user is told why.
- An agent whose chat command is too long for its cell: cut with an ellipsis, the full command in a tooltip.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface**

- **FR-001**: Settings MUST open as a center tab from the title bar and from the command palette, and hide the right sidebar while active.
- **FR-002**: The navigation MUST mark the current entry; Agents MUST bring its section into view, the other entries MUST open their own page, which reads "Not available yet" until its spec builds it.
- **FR-005**: Edit and + Add agent render; they have no effect in this feature.
- **FR-006**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`.

**Part B, settings as JSON**

- **FR-008**: Settings MUST be read from and written to JSON: the user `settings.json`, the workspace file's `settings` key, and each folder's `.coris/settings.json`, as `docs/ARCHITECTURE.md` describes once updated.
- **FR-012**: Settings files MUST accept comments (`//` and `/* */`) and trailing commas. Writing a setting MUST change only that key and keep the rest of the file as it was: comments, key order and indentation.
- **FR-011**: No credential MUST be shown, asked for or stored on this screen (constitution IV); agent commands are shown redacted.

### Key Entities

- **Settings layer**: user, workspace, or one folder; each is one JSON object in one file.
- **Agent entry**: name, chat command, CLI command, found state.

## Out of scope

The General, Permissions, Appearance and Keymap pages (specs 014 to 017); the scope chips (with the first of those pages); the Language servers section, its switches, server card, preview and warning dialog (`019-lsp`); the agent edit and add forms (not designed); editing settings files as text from this screen; themes and key bindings (M7).

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Navigation | General, Agents, Language servers, Permissions, Git, Appearance, Keymap | General, Agents, Permissions, Appearance, Keymap | Language servers moved to `019-lsp` (Clarifications); Git is not in this spec's list and has no spec of its own yet. |
| Content | Scope chips and the Language servers section above Agents | Agents only | Both moved out (Clarifications). |
| Chat command | The configured command (`npx -y …`) | The resolved adapter, home as `~`, with anything that looks like a token redacted | Shows what will actually run (R6); FR-011. |
| Status bar | "Saved to shop-platform.boron-workspace" | Empty until a settings file is written in the session | No control on this page writes yet (Assumptions, R7). |
| Tab bar | No controls on the right | No "Split right" while Settings is active | As designed; noted because the other tabs keep it. |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the navigation is 180 wide and agent rows 44, matching `Settings.dc.html` within 1 px.
- **SC-003**: Window tests show opening Settings, moving between entries, the agents table and the status bar.
- **SC-005**: Opening Settings starts no process.

## Assumptions

- Agents is a section of the Settings page, as its navigation entry links to `Settings.dc.html`; the other entries are separate pages.
- Changes save immediately; there is no Save button, as the status bar's "Saved to …" suggests.
- "Ctrl ," is ⌘ , on macOS and Ctrl , on Linux, as `008-command-palette` and `017-settings-keymap` write bindings. The command palette does not exist yet: this feature binds the key and the title bar button; `008` adds "Open settings" to the palette.
- Sample agents in the design are illustrative.
- Commands in the agents table are shown with anything that looks like a token, and the agent's `env` values, replaced by `‹redacted›` (FR-011).
- No control on this page writes settings, so "Saved to <file>" stays empty until a change is written in the session, and a read-only file is reported by the first page that writes (`014`–`017`); this feature makes the write fail without change and tests it in `coris_settings`.
