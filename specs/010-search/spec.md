# Feature Specification: Search in the workspace

**Feature Branch**: `feat/010-search`

**Created**: 2026-12-11

**Status**: Draft

**Input**: The Search tab of the right sidebar: search the workspace's files, results grouped by folder and file, matches highlighted in the editor. Depends on `003-main-shell`.

**Design reference**: `corisdev/coris-design` @ `c6021cd`

**Screens**: `screens/Search.dc.html`; `screens/SettingsGeneral.dc.html` ("Hide ignored files"); `screens/SettingsKeymap.dc.html` ("Find in workspace")

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 and 2 with a placeholder query, results and file text from `crates/coris_ui/src/sample.rs`. Typing filters nothing real; choosing a result opens the sample file at that line with its matches highlighted.
- **Part B, real data**: User Story 3. Searching file contents with ignore rules needs `coris_project` (M1 for the tree and ignore rules; search is listed under M2 in `docs/ARCHITECTURE.md`); the editor tab, line and column come with the editor (M2); "Send results to agent" needs `coris_agent` (M6).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Find text across folders (Priority: P1)

A developer types a word in the Search tab and sees every match in the workspace, grouped by folder and then by file.

**Why this priority**: Finding where something is used is a daily need when reviewing an agent's work.

**Independent Test**: With the sample data, open the Search tab; the field, options, summary and result tree match `Search.dc.html`.

**Acceptance Scenarios**:

1. **Given** the right sidebar, **When** the user selects the Search tab, **Then** it is marked active and shows a search field on `sunken` with a `border-strong` outline and a radius of 6, with focus in it.
2. **Given** the field, **When** it renders, **Then** below it are the option chips "Aa" (match case), "Whole word", "Regex" and a folder scope chip ("All folders ▾"); an active option has a `primary` outline and `foreground-bright` text.
3. **Given** a query with results, **When** they render, **Then** a summary line in `muted` at 12 reads "N results in M files", followed by "· ignored files skipped" when ignored files were skipped.
4. **Given** results, **When** they render, **Then** each folder is a heading row (26 high, weight 600, `foreground-bright`), each file a row with a collapse arrow, its name in `foreground-bright`, its directory in `muted` at 12 and a count chip, and each match a line in the code font at 12, indented 30, with the matched text highlighted.
5. **Given** a file row, **When** the user clicks its arrow, **Then** its match lines collapse or expand.
6. **Given** the scope chip, **When** the user picks one folder, **Then** only that folder is searched; "All folders" searches every folder of the workspace.

---

### User Story 2 - Go to a match in the editor (Priority: P1)

The developer clicks a match and the file opens at that line, with every match in the file highlighted and the current one marked.

**Why this priority**: A result list is only useful if it leads to the code.

**Independent Test**: With the sample data, click the second match of the first file; the center shows that file with the breadcrumb, "Match 2 of 6" and the line marked.

**Acceptance Scenarios**:

1. **Given** a match line, **When** the user clicks it, **Then** the line gets the `selected` background, and the center column opens the file in a tab (name and status letter) and scrolls to that line.
2. **Given** the open file, **When** it renders, **Then** a 28-high bar under the tab bar shows the path as a breadcrumb ("folder › dir › dir › file", the file in `foreground-bright`) and, on the right, "Match K of N" for that file.
3. **Given** the editor, **When** it renders, **Then** every match in the file has the match highlight, and the current match's line has the `elevated` background.
4. **Given** the status bar, **When** the file is open, **Then** it shows the line and column of the cursor ("Ln L, Col C").
5. **Given** an open file with matches, **When** the user wants the next or previous match, **Then** [NEEDS CLARIFICATION: how does the user move between matches in the editor: keys (which), buttons in the breadcrumb bar, or only by clicking results?]

---

### User Story 3 - Search the real files and hand results to an agent (Priority: P2)

Part B. The search reads the workspace's files, skips ignored ones, and its results can be sent to an agent as context.

**Why this priority**: Turns the tab into the M2 search; sending to an agent comes with M6.

**Independent Test**: In a real workspace with a `target/` directory ignored, search for a word that occurs in source and in `target/`; only the source matches are listed, and the summary says ignored files were skipped.

**Acceptance Scenarios**:

1. **Given** a query, **When** the search runs, **Then** it reads the files of the chosen folders, skipping files excluded by ignore rules and binary files.
2. **Given** a long search, **When** results arrive, **Then** they appear as they are found and the user can keep typing; a new query cancels the old one.
3. **Given** "Regex" and a pattern that is not valid, **When** the user types it, **Then** the field shows the error and no search runs.
4. **Given** results, **When** the user presses "Send results to agent" (`approval-border`, `agent` text, below the results), **Then** [NEEDS CLARIFICATION: which session receives the results: the selected session, a session the user picks, or a new one?]

### Edge Cases

- No matches: the summary reads "No results" and the list is empty.
- Very many matches (tens of thousands): the list stays responsive; how many are listed is capped and the summary says so.
- Very long match lines: the line is cut so the first match on it is visible.
- A file changed after the search: choosing a match opens the file as it is now; stale positions are not an error.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: The Search tab MUST show the field, option chips, scope chip, summary and the result tree of User Story 1.
- **FR-002**: Option chips MUST toggle; the scope chip MUST offer "All folders" and each folder.
- **FR-003**: File rows MUST collapse and expand their matches.
- **FR-004**: Choosing a match MUST open the file in the center at that line with the breadcrumb, match counter and highlights of User Story 2.
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`. The design's match highlight has no token yet; the plan adds one rather than writing the color in a view. Sample content MUST come from `crates/coris_ui/src/sample.rs`.

**Part B, real data** (depends on `coris_project`, M1 and M2; the editor, M2; `coris_agent`, M6)

- **FR-006**: The search MUST honor match case, whole word and regular expression, and MUST skip binary files and, while Settings › General "Hide ignored files" is on (the default), files matched by ignore rules (`014-settings-general`); the summary says "ignored files skipped" only then.
- **FR-007**: "Find in workspace" (Ctrl Shift F in the default keymap) MUST open the Search tab with focus in the field.
- **FR-008**: The search MUST run off the interface thread, stream results, and be cancelled by a new query.
- **FR-009**: Searching MUST NOT run any program from the workspace (constitution III).
- **FR-010**: The core search logic MUST live in a core crate and be tested without a window (constitution I and II).

### Key Entities

- **Query**: text, match case, whole word, regex, scope (all folders or one).
- **Result**: folder, file path, match count, and for each match its line number, line text and matched ranges.

## Out of scope

Replace, include and exclude patterns, search history, searching file names (the command palette, `008-command-palette`), search inside the terminal or chat.

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 with the sample data, the result rows (26), the breadcrumb bar (28) and the sidebar (320) match `Search.dc.html` within 1 px.
- **SC-003**: Window tests show option toggles, collapsing and opening a match with the sample data.
- **SC-004** (Part B): In a workspace of 100,000 files, the first results appear within 1 second and typing never stalls.

## Assumptions

- The search runs as the user types, after a short pause; there is no Search button in the design.
- Options and scope are kept for the session.
- Sample query, file names and code in the design are illustrative.
