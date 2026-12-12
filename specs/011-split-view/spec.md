# Feature Specification: Split view

**Feature Branch**: `feat/011-split-view`

**Created**: 2026-12-11

**Status**: Draft

**Input**: Split the center column in two so one session's chat sits beside another session's terminal. Depends on `003-main-shell`.

**Design reference**: `corisdev/coris-design` @ `c6021cd`

**Screens**: `screens/Split.dc.html`; `screens/SettingsKeymap.dc.html` ("Split right")

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 and 2. Splitting, closing the split, the pane headers, hiding and showing the right sidebar, and dragging a tab to an edge, all with the placeholder chat and terminal content from `crates/coris_ui/src/sample.rs`.
- **Part B, real data**: User Story 3. A live terminal in a pane needs `coris_terminal` (M3 in `docs/ARCHITECTURE.md`); a live chat needs `coris_agent` (ACP sessions, M6); several sessions side by side is part of M6 ("parallel sessions"). Remembering the split per workspace needs the layout store of `coris_workspace` (M1).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Watch two sessions side by side (Priority: P1)

A developer splits the center column and follows one agent's chat while another agent works in a terminal.

**Why this priority**: Supervising parallel agents is the product's purpose; switching tabs back and forth hides one of them.

**Independent Test**: With the sample data, press "Split right" in the center tab bar; two panes show, each with its header, and the right sidebar is hidden. Press "Close split"; the main layout returns.

**Acceptance Scenarios**:

1. **Given** the main window with one center pane, **When** the user presses "Split right" in the center tab bar or its key binding (Ctrl \ in the default keymap, `017-settings-keymap`), **Then** the center column shows two panes of equal width divided by a `border` line, and the right sidebar is hidden.
2. **Given** a pane, **When** it renders, **Then** it has a 30-high header on `panel` with a session state dot, the session title in `foreground-bright`, "<agent> · <folder>" in `muted` (with "· terminal" for a terminal session), and the branch as a chip in the code font on the right.
3. **Given** a chat pane, **When** it renders, **Then** it shows the conversation and its own composer, as in the Chat tab of `003-main-shell`.
4. **Given** a terminal pane, **When** it renders, **Then** it shows the terminal in the code font at 13 with a line height of 21 on `background`.
5. **Given** the split, **When** the tab bar renders, **Then** it shows "Close split" and "Show sidebar" at its right end.
6. **Given** the split, **When** the user presses "Close split", **Then** the center returns to one pane and the right sidebar returns as it was before.
7. **Given** the split, **When** the status bar renders, **Then** it shows "2 panes", the branch of each pane, and on the right "Drag a tab to an edge to split".
8. **Given** the user presses "Split right", **When** the second pane opens, **Then** [NEEDS CLARIFICATION: what does the new right pane show: the same session, the next running session, or an empty pane that asks which session to show?]

---

### User Story 2 - Arrange panes by hand (Priority: P2)

The developer drags a tab to an edge of the center to split with it, shows the right sidebar again when needed, and chooses which session each pane shows.

**Why this priority**: Makes the split flexible; the button alone covers the main case.

**Independent Test**: With the sample data, drag the Terminal tab to the right edge; it becomes the right pane. Press "Show sidebar"; the sidebar returns while both panes stay.

**Acceptance Scenarios**:

1. **Given** one center pane, **When** the user drags a tab to the left or right edge of the center column, **Then** the column splits and the dragged tab's content fills the pane on that side.
2. **Given** the split with the right sidebar hidden, **When** the user presses "Show sidebar", **Then** the right sidebar shows at its usual width and both panes narrow equally.
3. **Given** the split, **When** the user selects a session in the sessions sidebar, **Then** [NEEDS CLARIFICATION: which pane shows the chosen session: the pane that last had focus, always the left one, or the one the user drops it on?]
4. **Given** the divider between panes, **When** the user drags it, **Then** [NEEDS CLARIFICATION: can the panes be resized by dragging the divider, or do they stay equal? The design shows equal panes and no handle.]

---

### User Story 3 - Both panes are live (Priority: P2)

Part B. Each pane runs its own session: the chat streams and asks for approvals, the terminal runs the agent's CLI, and both keep running when the split closes.

**Why this priority**: Turns the layout into the M6 "side by side" deliverable.

**Independent Test**: Start a Claude Code chat session and a Codex terminal session; split; both update at the same time; close the split; both are still running.

**Acceptance Scenarios**:

1. **Given** two panes with running sessions, **When** both produce output, **Then** both panes update without one waiting for the other.
2. **Given** a permission request in a chat pane, **When** it arrives, **Then** it shows in that pane with Allow once, Always allow and Deny, and the decision goes to that session only.
3. **Given** a terminal pane, **When** it has focus, **Then** keyboard input goes to its terminal; clicking the other pane moves focus there.
4. **Given** the split is closed, **When** the panes disappear, **Then** no session stops; each stays reachable from the sessions sidebar.
5. **Given** a workspace closed while split, **When** it is opened again, **Then** the split and the session in each pane are restored.

### Edge Cases

- A window too narrow for two panes plus the left sidebar: below the minimum width of `003-main-shell` the window may clip, as there.
- The session shown in a pane ends or is removed: the pane shows that the session has ended; the split stays.
- Both panes on the same session: allowed; both show the same state.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: "Split right" MUST split the center into two equal panes and hide the right sidebar; "Close split" MUST undo both.
- **FR-002**: Each pane MUST have the header of User Story 1, scenario 2, and show a chat or a terminal.
- **FR-003**: Dragging a tab to the left or right edge of the center column MUST split it with that tab's content.
- **FR-004**: "Show sidebar" MUST show the right sidebar without closing the split.
- **FR-005**: At most two panes, side by side, are supported.
- **FR-006**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content from `crates/coris_ui/src/sample.rs`.

**Part B, real data** (depends on `coris_terminal`, M3; `coris_agent`, M6; `coris_workspace`, M1)

- **FR-007**: Each pane MUST be bound to one session and render that session's live state.
- **FR-008**: Permission decisions in a pane MUST go to that pane's session only, and Coris MUST NOT approve on the user's behalf (constitution III).
- **FR-009**: Closing the split MUST NOT stop any session.
- **FR-010**: The split and its pane assignment MUST be saved with the workspace's layout, not in the workspace file (`docs/ARCHITECTURE.md`, Workspace).

### Key Entities

- **Pane**: a region of the center column bound to one session and one view (chat or terminal).
- **Split layout**: one or two panes, their order, and whether the right sidebar is shown.

## Out of scope

More than two panes, splitting top and bottom, splitting the editor or Git Graph into panes (the design shows chat and terminal only), dragging tabs between windows.

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 in split mode, the two panes have equal widths within 1 px, their headers are 30 high, and the right sidebar takes no width, matching `Split.dc.html`.
- **SC-003**: Window tests show Split right, Close split and Show sidebar with the sample data.
- **SC-004** (Part B): With two sessions streaming at once, neither pane falls behind the other by more than a second.

## Assumptions

- "Split right" is the button in the center tab bar of `Main.dc.html`; it renders without effect in `003-main-shell` and works here.
- In split mode the tab bar stays one bar for the whole center column, as in the design.
- Sample session titles, agents, branches and terminal output in the design are illustrative.
