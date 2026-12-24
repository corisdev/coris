# Feature Specification: Main window shell from the design

**Feature Branch**: `003-main-shell`

**Created**: 2026-12-11

**Status**: Implemented (the visual check against the design and the quickstart walk are still to do, T028 and T029); design `b0b3d17` specified; User Stories 5 and 6 built (FR-009, FR-010, FR-011); Tasks and Timeline are dimmed until `033-tasks` and `034-timeline`

**Input**: Build the main window to the layout of the design's `Main` screen, with placeholder data. Depends on `002-rebrand-coris`.

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` (moved from `0a29a70` on 2026-12-14 once User Story 5 was built: the title bar after `de6c5d2`, `b0b3d17`, `2a56330`, `10401d7` and `dae88b2`, no logo, menu labels, counters or workspace chip; Tasks and Timeline icons `51bedab`; panel resizing `EditorDetails.dc.html` card 3 from `e26a2e6`)

**Screens**: `screens/Main.dc.html`, `screens/Tokens.dc.html`; from `b0b3d17` also `screens/EditorDetails.dc.html` (card 3, resizing the panels)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The window has the designed frame (Priority: P1)

A developer starts Coris and sees the three-column workspace: sessions on the left, the agent in the center, review tools on the right, framed by a title bar and a status bar.

**Why this priority**: Every later feature renders inside one of these regions.

**Independent Test**: Run the application at 1440×900 and compare region sizes and colors with `Main.dc.html`.

**Acceptance Scenarios**:

1. **Given** the application starts, **When** the window appears, **Then** it shows a title bar 40 high, a left sidebar 264 wide, a center column, a right sidebar 320 wide and a status bar 26 high.
2. **Given** the window, **When** its colors are compared with the token table, **Then** the center uses `background`, the sidebars, title bar and status bar use `panel`, and dividers use `border`.
3. ~~**Given** the title bar, **When** the user looks at its left edge, **Then** it shows the Coris mark at 22 px followed by the workspace name.~~ Replaced by design `10401d7`: the title bar starts with empty space (room for the window controls on macOS); the mark stays on Welcome and the Brand boards, and the workspace name is in the command center (User Story 5).
4. **Given** the window is resized wider or narrower, **When** the width changes, **Then** the sidebars keep their widths and the center column takes the difference.

---

### User Story 2 - Sessions are listed by folder (Priority: P1)

The left sidebar lists agent sessions grouped under the workspace folder they run in, with the agent and state of each.

**Why this priority**: Sessions are the primary navigation of the product.

**Independent Test**: With the placeholder data, the groups, order and labels match the design.

**Acceptance Scenarios**:

1. **Given** placeholder sessions in three folders, **When** the sidebar renders, **Then** each folder is a group header with its sessions beneath it.
2. **Given** a session row, **When** it renders, **Then** it shows the session title, its agent, and a state indicator; the selected session uses the `selected` background.
3. **Given** the sidebar header, **When** it renders, **Then** it shows a "New session" control. Activating it does nothing in this feature.

---

### User Story 3 - The center shows the conversation and a composer (Priority: P1)

The center column shows the selected session as a chat: the user's prompt, the agent's reply, its tool calls and a pending permission request, above a composer.

**Why this priority**: This is the region the product is built around.

**Independent Test**: With the placeholder data, the message column and composer match the design at 1440×900.

**Acceptance Scenarios**:

1. **Given** the Chat tab, **When** it renders, **Then** messages are in a column at most 760 wide, centered in the center column.
2. **Given** the composer, **When** it renders, **Then** it has an input with the placeholder "Ask <agent name>" and, beneath it, controls in this order: attach, commands, agent selector, model selector on the left; microphone, permission mode, send on the right.
3. **Given** the center tab bar, **When** the user selects Chat, Terminal or the file tab, **Then** the center column shows that tab's content and the tab is marked active.
4. **Given** the agent selector, **When** it renders, **Then** it shows the current agent's name. Opening it is out of scope.

---

### User Story 4 - The right sidebar switches between Files, Changes and Search (Priority: P2)

The right sidebar has three tabs. Files shows a tree, Changes shows the git panel, Search shows a placeholder. Since design `fc62caf` the tabs are an icon bar (36 high) at the bottom of the sidebar, Explorer, Search and Source Control, with the count of changed files on Source Control and a 2 px `primary` line on the active one; each view draws its own title row (`001-app-shell`, `010-search`, `004-git-panel`).

**Why this priority**: Review tools matter, but the window is usable for a demonstration without them.

**Independent Test**: Select each tab; the content changes and the active tab is marked.

**Acceptance Scenarios**:

1. **Given** the right sidebar, **When** the user selects a tab, **Then** its content replaces the previous tab's and the tab is marked active.
2. **Given** the Files tab, **When** it renders, **Then** it shows the placeholder tree with folders before files.
3. **Given** the Changes tab, **When** it renders, **Then** it shows the placeholder change list. The per-repository blocks and the Branches / Remotes / Stashes / Tags panel are a later feature.

### User Story 5 - The title bar and the right icon bar of design `dae88b2` (Priority: P2)

*Not built yet. This story places the regions; what they do belongs to the specs named in each scenario.*

The title bar drops the workspace chip, the "Jump to…" field, the mark (`10401d7`), the menu labels (`2a56330`, the menus are the operating system's, `035-menu-bar`) and the counters (`dae88b2`, now in the Sessions header, `012-main-window-controls`): it holds only the command center in the middle and the Settings button on the right, after the two sidebar buttons of User Story 6. The right sidebar's icon bar gains Tasks and Timeline.

**Why this priority**: Every screen of the design now has this frame; the specs that fill it need their slots.

**Independent Test**: At 1440×900 on Linux and macOS, the title bar shows empty space on the left, the command center centred in the window, the two sidebar buttons and Settings on the right, and nothing else; the right icon bar has five icons in the design's order.

**Acceptance Scenarios**:

1. **Given** the title bar on any platform, **When** it renders, **Then** it shows no mark, no menu labels and no counters: empty space on the left, the command center centred in the window, then the sidebar buttons (User Story 6) and the Settings button on the right.
2. ~~**Given** a window narrower than 1100 px on Windows or Linux, **When** the title bar renders, **Then** the labels fold into one ☰ button (`035-menu-bar`).~~ Removed by design `2a56330`: no menus are drawn in the title bar.
3. **Given** macOS, **When** the title bar renders, **Then** it keeps the system window buttons in the empty space on the left (the menus are in the system menu bar, `035-menu-bar`).
4. **Given** the command center, **When** it renders, **Then** it is Go Back and Go Forward (26 × 26 icon buttons) and a 420-wide, 26-high box with a search icon and the name of the open folder or workspace ("<name> (Workspace)"), centred; its behavior is `008-command-palette`'s. The workspace chip and the "Ctrl K" hint are gone.
5. **Given** the right sidebar's icon bar, **When** it renders, **Then** it holds Explorer, Search, Source Control, Tasks (play in a square) and Timeline (clock with an arrow), in that order; Tasks opens `033-tasks` and Timeline `034-timeline`.

---

### User Story 6 - Resize the three panels (Priority: P2)

*`EditorDetails.dc.html` card 3. Built for the two sidebars (scenarios 1–4). The handle is the design system's (`gpui-component` `resize_handle`): a 5 px band hugging the border, whose 3 px indicator shows on hover without the 150 ms delay. Scenario 5 waits for the terminal split and `032-merge-editor`.*

The developer drags the border between the sessions sidebar and the center, or between the center and the right sidebar, to make room.

**Why this priority**: A fixed 264 / 320 split does not fit every screen or task.

**Independent Test**: Drag the right border to 400; reopen the workspace; the right sidebar is 400 wide. Drag it below 240; it closes. Double-click the border; it is 320 again.

**Acceptance Scenarios**:

1. **Given** either border, **When** the pointer rests on it for 150 ms, **Then** the 1 px line becomes a 3 px `primary` line and the cursor `col-resize`; the handle is 6 px wide around the line.
2. **Given** a drag, **When** the border moves, **Then** a small label shows the width; the sessions sidebar stays within 200 – 420 (default 264), the right sidebar within 240 – 560 (default 320), and the center keeps at least 480.
3. **Given** a drag below a sidebar's minimum, **When** the pointer is released, **Then** that sidebar snaps closed; a double-click on a border resets its sidebar to the default width.
4. **Given** new widths, **When** the workspace is opened again, **Then** they are as the user left them (saved per workspace).
5. **Given** the split between terminal and chat, and between merge panes (`032-merge-editor`), **When** they are resized, **Then** they use the same handle.
6. **Given** the title bar, **When** it renders, **Then** two buttons before the Settings gear hide and show the sessions sidebar and the right sidebar, as ⌘B / Ctrl B and ⌘⌥B / Ctrl Alt B do (`017`), drawn as VS Code's layout controls: the Codicon `layout-sidebar-left` / `-right` while the sidebar shows, its `-off` form while hidden, with the action and its key as tooltip. A sidebar dragged closed comes back from them. Between the two, a button of the same kind opens and closes the PROBLEMS panel (`019` US3.7). (Added at the user's request, 2026-12-13; not in the design.)

### Edge Cases

- Below the design's minimum width (1180), the window MAY clip; no responsive layout is required.
- Long session titles and file names are truncated with an ellipsis and never wrap.
- Fonts: if Inter or JetBrains Mono is not installed, the system UI and monospace fonts are used.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Colors, sizes and font names MUST come from `crates/coris_ui/src/theme.rs`. No color literal appears outside that file.
- **FR-002**: `theme.rs` MUST match the token table in the design repository's README at the recorded commit. Where they differ, the design wins and `theme.rs` is corrected.
- **FR-003**: Placeholder content MUST come from `crates/coris_ui/src/sample.rs` and nowhere else.
- **FR-004**: Each region MUST be its own module: `title_bar`, `sessions`, `chat`, `composer`, `right_sidebar`, `status_bar`.
- **FR-005**: Only `coris_ui` and `coris` MAY depend on GPUI, through `gpui-kit`.
- **FR-006**: Tab selection in the center column and in the right sidebar MUST work. Every other control renders but has no effect.
- **FR-007**: No agent, git, language server, terminal or file-system work is started by this feature.
- **FR-008**: No new dependency is added. A design detail that the current component library cannot express is built as the nearest equivalent and recorded under "Deviations from the design".
- **FR-009**: (design `b0b3d17`, `2a56330`, `10401d7`, `dae88b2`) The title bar MUST NOT show the workspace chip, the mark, menu labels or the running and needs-you counters; the workspace name lives in the command center and the counters in the Sessions header (`012-main-window-controls`).
- **FR-010**: (design `b0b3d17`) Panel widths MUST be saved per workspace with the workspace's state, not in a settings layer.
- **FR-011**: (design `b0b3d17`) A sidebar closed by dragging MUST reopen at its last width from its toggle or its view's command.

### Out of scope

Git panel details, Git Graph, Settings, New session dialog, Command palette, Welcome, Search results, Split view. (Resizable panels and their saved widths were out of scope at `0a29a70`; design `b0b3d17` brings them in as User Story 6.)

### Deviations from the design

Checked on macOS by running the application at 1440×900 and at 1200×800, against `Main.dc.html`
at `0a29a70`. Measured from screenshots: title bar 40, left sidebar 264, right sidebar 320,
status bar 26; at 1200 wide the sidebars keep their widths and the center column shrinks.

| Where | Design | Built | Why |
|---|---|---|---|
| Title bar, macOS | Mark 12 px from the left edge, no window buttons | The system's window buttons on the left, the mark after them | The title bar is the window's own; macOS keeps its traffic lights, and the component library's `TitleBar` reserves 80 px for them. |
| Interface font | Inter | The system UI font when Inter is not installed (as on the test machine) | Edge case of this spec; the choice is made once at start. JetBrains Mono is used when installed. |
| Panel headings (SESSIONS, AGENTS, PROBLEMS) | Letter spacing 0.06 em | No extra letter spacing | GPUI has no letter-spacing style. |
| Hover colors (links, buttons, icon buttons) | Lighter on hover | No hover change | Controls other than tabs have no effect in this feature (FR-006); hover comes with their behavior. |
| Selected session | 2 px agent-colored inset shadow on the left | A 2 px bar placed over the left edge | GPUI has no inset shadow; it looks the same. |
| Session detail line | One line, cut with an ellipsis | One line, clipped without an ellipsis | The line mixes fonts and colors in separate elements; an ellipsis needs a single text run. Titles do get an ellipsis. |
| Composer agent selector | Opens a menu of agents | Shows the current agent only | Out of scope (User Story 3, scenario 4). |
| Composer input | Text field | A working text field; sending does nothing | Only tab selection has an effect (FR-006). |
| Open file, line 17 | Red underline under `refunded` | Red line background and the message, no underline | GPUI's text styles have no partial wavy underline without an editor; the editor arrives in M2. |
| Open file, syntax colors | Keywords, types, function names, comments | The same colors from a small highlighter for the sample file | No syntax highlighter is wired yet; tree-sitter highlighting comes with the editor in M2. |
| LSP chip, status-bar language server switch, "Turn on for api" | Toggle language servers | Show the state only | FR-006, FR-007. |
| Permission card | Allow and Deny change the conversation | Buttons render without effect | FR-006. |
| Changes tab | Per-repository blocks with commit box, tree view, Branches / Remotes / Stashes / Tags panel | One flat list of staged and unstaged changes with their folder | Later feature (User Story 4, scenario 3). |
| Search tab | Link to the Search screen | A search field look-alike and a note | Search results are out of scope. |
| Git Graph, Split right, `+`, Settings, command field | Links to other screens | Render without effect | Other screens are out of scope. |

Window tests in `crates/coris_ui/src/lib.rs` check the same in a headless window: the five region
sizes at 1440×900 (SC-002) and at 1200×800 (User Story 1, scenario 4), and that clicking each tab of
the center column and the right sidebar replaces the content (User Story 3, scenario 3; User Story 4,
scenario 1). They run with `cargo test --workspace` and move neither the pointer nor the keyboard.

Interactions that do work beyond the tabs themselves, because they are tab selections in the design:
"Open" on the last tool call opens the file tab, "Show changes" opens the Changes tab, and
"Send to agent" in the problems list returns to Chat.

## Success Criteria *(mandatory)*

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the five regions have the sizes of User Story 1, scenario 1, within 1 px.
- **SC-003**: Every difference from `Main.dc.html` visible at 1440×900 is listed under "Deviations from the design".
