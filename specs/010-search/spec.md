# Feature Specification: Search in the workspace

**Feature Branch**: `feat/010-search`

**Created**: 2026-12-11

**Status**: Implemented

**Input**: The Search tab of the right sidebar: search the workspace's files, results grouped by folder and file, matches highlighted in the editor. Rewritten on 2026-12-12 for milestone M2 (part 2 of 3, after `018-editor`): the first draft split the work into a sample-data Part A and a real-data Part B; the editor and the file tree now exist, so the tab is built on real data directly and there is no sample stage.

**Design reference**: `corisdev/coris-design` @ `fc62caf`

**Screens**: `screens/Main.dc.html` (Search view of the right sidebar), `screens/Search.dc.html`; `screens/SettingsGeneral.dc.html` ("Hide ignored files"); `screens/SettingsKeymap.dc.html` ("Find in workspace")

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

- `coris_project`: searching the files of one folder for a query (match case, whole word, regular expression), skipping ignored and binary files, streaming results and stopping when asked.
- `coris_ui`: the Search tab (field, options, folder scope, summary, result tree), opening a match in the editor of `018-editor` with every match of the file highlighted, moving between matches, and the cursor position in the status bar.

Not part of this feature:

| Left out | Where it goes |
|---|---|
| "Send results to agent" | `coris_agent`, M6; the button is not drawn until then |
| Replace, history | Not planned |
| Include and exclude patterns | `055-find-in-folder` |
| File names | `008-command-palette` |
| Find inside a merge editor's panes | The component's own find bar |

## Clarifications

### Session 2026-12-12

- Q: How does the user move between matches in the editor? → A: F4 goes to the next match and Shift F4 to the previous one, across the files of the result list (the convention of common editors); clicking a result also moves there. "Match K of N" counts within the open file.
- Q: Which session receives "Send results to agent"? → A: Deferred to M6 with the button itself; nothing is sent in this feature.
- Q: When does the search run? → A: As the user types, 200 ms after the last key; Enter runs it at once.
- Q: How many matches are listed? → A: At most 10,000; the summary then reads "10,000+ results in M files" and the search stops.
- Q: Files over 5 MiB? → A: Skipped like binary files, the limit the editor uses (`018-editor`).

### Session 2026-12-23

- Q: Does each result opened add a tab? → A: No, as in VS Code: a result (also of Find All References, `019`) opens in the editor group's preview tab, with an italic title, which the next result replaces. A double click on the tab or on the result makes it a normal one. Files opened in other ways still add a normal tab (`018`).

### Session 2026-12-21

- Q: What do View as Tree and View as List show? → A: As in VS Code. List (the default, VS Code's `search.defaultViewMode`) is the view built so far: folder rows, file rows with their directory in `muted`, match lines. Tree replaces the directory text with directory rows, and a chain of directories that hold only one directory each is one row (`crates/coris_ui/src`), as VS Code's compressed folders. The title button shows the other view: "View as Tree" (`list-tree`) in List, "View as List" (`list-flat`) in Tree. The choice is kept for the session.
- Q: What do Collapse All and Expand All fold? → A: As VS Code's `collapseDeepestExpandedLevel` (`searchActionsTopBar.ts`), one level per click. In Tree, or with more than one folder: if a match line shows, fold every file; else, in Tree, if a row below the top level shows, fold every top-level row and all under it; else fold everything. In List with one folder there is only the last step. The workspace folder row stays open when the workspace has one folder (VS Code draws no such row then). So Tree takes three clicks with several folders and two with one; List takes two and one. When nothing is left open the button becomes Expand All (`expand-all`), which opens every row.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Find text across folders (Priority: P1)

A developer types a word in the Search tab and sees every match in the workspace, grouped by folder and then by file.

**Why this priority**: Finding where something is used is a daily need when reviewing an agent's work.

**Independent Test**: Open a folder with a few source files and an ignored `target/`, search for a word that occurs in both; only the source matches are listed and the summary says ignored files were skipped.

**Acceptance Scenarios**:

1. **Given** the right sidebar, **When** the user selects Search in the icon bar, **Then** the button is marked active and the view shows a 35-high title row "Search" (Refresh, Clear Search Results, Open New Search Editor, View as Tree or View as List, Collapse All or Expand All) and a search field 26 high on `sunken` with a `border-strong` outline (`primary` while focused) and a radius of 3, with focus in it.
2. **Given** the field, **When** it renders, **Then** it holds the toggles Match Case, Match Whole Word and Use Regular Expression (20×20) on its right; a toggle that is on has the `#2d3b4d` fill and a `primary` outline. A Toggle Replace chevron (16 wide) sits left of the field and opens a Replace field (Preserve Case) with Replace All; a "…" button (Toggle Search Details) shows "files to include" (with Search only in Open Editors) and "files to exclude" (with Use Exclude Settings and Ignore Files) fields, 24 high, under 11 px labels.
3. **Given** a query with results, **When** they render, **Then** a summary line in `muted` at 12 (inset 20) reads "N results in M files", followed by "· ignored files skipped" while "Hide ignored files" is on, then "- Open in editor - Send to agent" ("Send to agent" in `agent`).
4. **Given** results, **When** they render, **Then** they form a tree of 22-high rows with indent guides: each folder a row with a chevron, its folder icon, its name in `foreground-bright` and a count badge; each file a row one level in with a chevron, its file icon, its name in `foreground-bright`, its directory in `muted` at 12 and a count badge; each match a line at 13 in the interface font, starting at 48, without its indent, the matched text on the match highlight in `foreground-bright`.
5. **Given** a folder or file row, **When** the user clicks it, **Then** what is under it collapses or expands (Collapse All and Expand All: User Story 4), and Clear Search Results empties the field and the results.
6. **Given** a workspace with more than one folder, **When** the details are shown, **Then** the "files to include" line ends with the scope ("All folders ▾"); when the user picks one folder from its menu, only that folder is searched and the scope names it; "All folders" searches every folder of the workspace.
7. **Given** a query, **When** the user toggles an option or changes the scope, **Then** the search runs again.
8. **Given** no matches, **When** the search ends, **Then** the summary reads "No results" and the list is empty; an empty field shows neither.
9. **Given** "Regex" and a pattern that is not valid, **When** the user types it, **Then** the summary line shows the error in `danger` and no search runs.

---

### User Story 2 - Go to a match in the editor (Priority: P1)

The developer clicks a match and the file opens at that line, with every match in the file highlighted and the current one marked.

**Why this priority**: A result list is only useful if it leads to the code.

**Independent Test**: Search, click the second match of the first file; the center shows that file, "Match 2 of N" and the line marked; F4 moves to the next match.

**Acceptance Scenarios**:

1. **Given** a match line, **When** the user clicks it, **Then** the line gets the `selected` background, and the center column opens the file in a tab (or selects its tab) with the cursor at the match.
2. **Given** the open file, **When** it renders, **Then** the path bar of `018-editor` shows "Match K of N" for that file on its right.
3. **Given** the editor, **When** it renders, **Then** every match in the file has the match highlight, and the current match's line has the `elevated` background.
4. **Given** an open file with matches, **When** the user presses F4 or Shift F4, **Then** the next or previous result of the list is opened (wrapping at the ends) and selected in the list.
5. **Given** an open file, **When** it is the active tab, **Then** the status bar shows the cursor's line and column ("Ln L, Col C", both from 1).
6. **Given** a file changed after the search, **When** the user opens a match, **Then** the file opens as it is now and the line is clamped to its end; this is not an error.
7. **Given** an edit in a highlighted file, **When** text moves, **Then** the highlights move with it; a new search replaces them.
8. **Given** a file with no tab, **When** a result opens it, **Then** its tab is a preview with an italic title, in the place of the focused group's previous preview tab, which closes; a file that has a tab is shown there.
9. **Given** a preview tab, **When** the user goes to another tab and back, or restarts, **Then** it is still a preview.
10. **Given** a preview tab, **When** the user double-clicks it or its result, edits or pins it, or opens the file from the Explorer, **Then** it becomes a normal tab and the next result opens a new preview.

---

### User Story 3 - Search quickly and safely (Priority: P2)

The search reads real folders of any size without freezing the window and without running anything.

**Why this priority**: Workspaces with build output and dependencies are large; agents also write files while a search runs.

**Independent Test**: In a folder of 100,000 files, type a query; results appear within a second and typing stays smooth; a second query replaces the first.

**Acceptance Scenarios**:

1. **Given** a query, **When** the search runs, **Then** it reads the files of the chosen folders off the interface thread, skipping files excluded by ignore rules (while "Hide ignored files" is on), binary files and files over 5 MiB, and never the `.git` directory.
2. **Given** a long search, **When** results arrive, **Then** they appear as they are found, sorted by path within each folder, and the user can keep typing; a new query cancels the old one.
3. **Given** more than 10,000 matches, **When** the limit is reached, **Then** the search stops and the summary says "10,000+".
4. **Given** "Find in workspace" (Cmd Shift F on macOS, Ctrl Shift F elsewhere), **When** the user presses it, **Then** the Search tab opens with focus in the field and its text selected.

### User Story 4 - View as Tree or List, collapse and expand everything (Priority: P3)

The developer switches the results between a flat list of files and a tree of directories, and folds or unfolds all of them at once, as in VS Code.

**Why this priority**: Large result sets are easier to scan by directory, but the list already works.

**Independent Test**: Search a word found in `src/ui/a.rs`, `src/ui/b.rs` and `docs/c.md`; click View as Tree: a `src/ui` row holds the two files and a `docs` row the third; click Collapse All: only `docs` and `src/ui` remain; the button now reads Expand All and opens everything again.

**Acceptance Scenarios**:

1. **Given** results in List, **When** the title row renders, **Then** it holds "View as Tree" (`list-tree`); in Tree it holds "View as List" (`list-flat`); both work and are not faded.
2. **Given** results, **When** the user picks View as Tree, **Then** under each folder row come directory rows (folder icon, name in `foreground-bright`, count badge, indent guides), directories before files and each sorted by name; file rows show no directory text; a directory whose only child is one directory shares its row with it (`a/b`); match lines are indented one level under their file.
3. **Given** Tree, **When** the user clicks a directory row, **Then** what is under it collapses or expands.
4. **Given** every row open in Tree with two folders, **When** the user clicks Collapse All, **Then** the files fold (directories stay open); **When** they click again, **Then** the top-level rows of each folder fold with all under them; **When** they click a third time, **Then** the folder rows fold and the button becomes Expand All. With one folder the second click already folds everything; in List the step that folds directories is skipped, and with one folder List folds everything at once. **When** the user clicks Expand All, **Then** every row opens and the button becomes Collapse All.
5. **Given** a folded row, **When** F4 or Shift F4 lands on a match under it, **Then** the rows above that match open; in Tree, F4 follows the order of the rows on screen.
6. **Given** new results stream in or a new search starts, **When** they render, **Then** they use the chosen view; a new search opens every row.

### User Story 5 - Find and replace inside one file (Priority: P2, added 2026-12-23)

The developer presses Cmd/Ctrl F in a file and finds, steps through and replaces text in a bar laid out as VS Code's.

**Why this priority**: It is the search used most; the component's own bar had no whole word or regular expression and left the match at the edge of the view.

**Independent Test**: Open a long file, press Cmd/Ctrl F and type a word: the first match is selected in the middle of the view and the bar reads "1 of N"; Enter goes to the next; Escape closes the bar.

**Acceptance Scenarios**:

1. **Given** a file, **When** the user presses Cmd/Ctrl F, **Then** a bar opens over the top right of the text: a Toggle Replace chevron as high as the bar, a find field with Match Case, Match Whole Word and Use Regular Expression in it, the counter, Previous Match, Next Match, Find in Selection and Close. Cmd Alt F (Ctrl H on Linux) opens it with the Replace row: a field with Preserve Case in it, Replace and Replace All.
2. **Given** the focus in the text, **When** the bar opens, **Then** the field takes the selection, or the word at the cursor, all of it selected; otherwise it keeps the last text. The highlights of a match opened from the Search tab go away.
3. **Given** a query, **When** it or an option changes, **Then** every match is highlighted, the first one from the selection on (around the end) is selected and its line is put in the middle of the view as a match opened from the Search tab, and the focus stays in the field. Enter and Shift Enter, or the arrows, do the same for the next and previous match.
4. **Given** matches, **When** the counter renders, **Then** it reads "K of N" while a match is the selection, "? of N" otherwise and "No results", in `danger` once something is typed, when there are none; an invalid expression shows its error under the field.
5. **Given** the bar, **When** the user presses Escape in it or in the text, or clicks Close, **Then** it closes, its highlights go away and the text has the focus with the match still selected.
6. **Given** a selection, **When** the user turns on Find in Selection, **Then** only matches inside it count, are stepped through and are replaced, until it is turned off or the bar closes.
7. **Given** the Replace row, **When** the user presses Enter in its field or clicks Replace, **Then** the current match is replaced and the next one selected; Replace All (Cmd/Ctrl Enter) replaces every match as one step of Undo and the view stays. The replacement follows `072` US4: groups with a regular expression, and Preserve Case.
8. **Given** a read-only file, **When** the bar opens, **Then** it finds but shows neither the chevron nor the Replace row.
9. **Given** an expression without `\n`, `\r` or `\W`, **When** it runs, **Then** it matches line by line, `^` and `$` being the ends of each line, as in VS Code.

### Edge Cases

- A file read again from the disk, or edited, while its find bar is open is searched again; the view stays.
- A very long matching line is cut so the first match on it is visible, with "…" marking the cut.
- A file that cannot be read during the search is skipped silently.
- A folder that is unavailable (`001`) is not searched.
- Symlinks are not followed, as in the Files tab.
- A query of only spaces is a query; an empty field clears the results.
- Lines are numbered from the file's real line breaks; CRLF files show no `\r`.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The Search view MUST show the title row, the fields, toggles, scope, summary and the result tree of User Story 1, with sizes and colors from `theme.rs`.
- **FR-002**: The option toggles MUST toggle and re-run the search; Refresh MUST run it again; the scope MUST offer "All folders" and each available folder.
- **FR-003**: Folder and file rows MUST collapse and expand what is under them.
- **FR-014**: View as Tree and View as List MUST switch the result rows as in US4; List is the default and the choice is kept for the session.
- **FR-015**: Collapse All MUST fold one level per click as in US4-4 and turn into Expand All once nothing foldable is open; Expand All opens every row; the button MUST show Expand All exactly when no foldable row is open.
- **FR-016**: Building the directory rows of Tree (order and compressed chains) MUST live in `coris_project` and be tested without a window (constitution I and II).
- **FR-013**: The Replace field, Preserve Case, Replace All, Open New Search Editor, "Open in editor", "Send to agent", and the Replace and Dismiss buttons of the selected match are drawn but have no effect yet: they are faded and say "not available yet" in their tooltips. Replacing is later work; the include and exclude fields with their toggles work since `055-find-in-folder`.
- **FR-004**: The search MUST honor match case, whole word and regular expression; an invalid expression MUST show its error and run nothing.
- **FR-005**: The search MUST skip binary files, files over 5 MiB, the `.git` directory and, while "Hide ignored files" is on, files matched by ignore rules; the summary says "ignored files skipped" only then.
- **FR-006**: The search MUST run off the interface thread, stream results, stop at 10,000 matches and be cancelled by a new query or by closing the workspace.
- **FR-007**: Choosing a match MUST open the file in the editor at that line and column in a preview tab (US2-8 to US2-10), with every match of the file highlighted and "Match K of N" in the path bar; F4 and Shift F4 MUST move through the results.
- **FR-008**: The status bar MUST show the cursor's line and column while a file tab is active.
- **FR-009**: "Find in workspace" MUST open the Search tab with focus in the field.
- **FR-010**: Searching MUST NOT run any program from the workspace and MUST NOT write anything (constitution III).
- **FR-011**: The core search MUST live in `coris_project` and be tested without a window (constitution I and II).
- **FR-012**: The design's match highlight (`#5c4a2a`) MUST become a token in `theme.rs`, not a color written in a view.

### Key Entities

- **Query**: text, match case, whole word, regex, scope (all folders or one).
- **File result**: folder, path relative to it, and its matches.
- **Match**: line number, the line's text (cut when long) and the matched ranges in it.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the title row (35), the search field (26), the result rows (22), the path bar (28) and the sidebar (320) match `Main.dc.html` within 1 px.
- **SC-003**: Window tests show typing a query, each option, the scope, collapsing, opening a match with its highlights and counter, F4, and an invalid regex; and (US4) both views, a compressed directory row, folding a directory, Collapse All and Expand All with the button's label, and F4 opening a folded row in Tree.
- **SC-004**: In a folder of 100,000 small files the first results arrive within 1 second (release build), and a core test shows a search can be cancelled.
- **SC-005**: Core tests show each option, ignore handling, binary and size skips, the 10,000 cap and long-line cutting.

## Assumptions

- Options and scope are kept for the session, not saved.
- The match highlight token is the design's `#5c4a2a` with `foreground-bright` text.
- Unavailable folders are left out of the scope menu.

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Summary line | "Open in editor", "Send to agent" | Drawn faded, no effect | A search editor and `coris_agent` (M6) do not exist yet. |
| Replace | Working field | Drawn faded, takes no text (FR-013) | The user chose to change the layout only; replacing is later work. Include and exclude work since `055`. |
| Use Exclude Settings and Ignore Files | On | Works since `055` | Off searches ignored files too. |
| Folder scope | Not drawn | Removed by `055` | `./<FolderName>` in "files to include" takes its place, as in VS Code. |
| Match lines | Leading spaces kept | Leading spaces trimmed, hits moved to match | Same as VS Code; the text starts at the inset. |
| Folder row icon | Circle | The root folder icon of the Material Icon Theme | The same icons as the Explorer roots. |
| Open file tab | Status letter ("M") after the name | Shown | Resolved by `012-main-window-controls` (US3): the letter of the file's git status. |
| Status bar | Branch and language server state | Sample values kept; only "Ln L, Col C" is real | Those parts belong to `004` and the LSP spec; the branch and its commits are real since `067`. |
| Icons | Lucide-style SVG paths | VS Code's codicons and Material Icon Theme file and folder icons (`assets/icons/README.md`) | The user asked for VS Code and Material icons. |
| Find bar of a file (US5) | Not drawn | VS Code's find widget | The user asked for it. |
