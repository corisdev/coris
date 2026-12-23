# Feature Specification: Editor commands of the menus

**Feature Branch**: `feat/068-editor-commands` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Implemented; the walk by hand of the quickstart is still to do (T039)

**Input**: User description: "Make the editor menu items that are still disabled work (Go to Line, Next/Previous Change, Last Edit Location, Save All, Save As, Revert File, Toggle Comment, Move/Copy Line, ...)"

**Design reference**: `corisdev/coris-design` @ `02430e5`. The menus and their labels are already built by `035-menu-bar`; the Deviations section lists what differs.

**Screens**: `screens/MenuBar.dc.html` (File, Edit, Selection, View, Go)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-22

Choices made while writing this spec; each can still be changed before the plan.

- Q: What are the "changes" of Next Change and Previous Change in a file tab? → A: The differences between the text in the tab, saved or not, and the last commit, staged or not. VS Code compares with the staged version; here the question is what an agent changed since the commit, and staging a part must not hide it.
- Q: Does File › New File open an unnamed buffer, as in VS Code? → A: No. It starts the Explorer's New File row, so every tab keeps a path. Unnamed buffers are out of scope.
- Q: Does Revert File ask first? → A: No, as in VS Code. Undo brings the edits back, as after Reload (`018` US4).
- Q: Does Save All overwrite a file that also changed on disk? → A: No. It skips the file and names it: an agent may have written it, and saving many files at once must not hide that. Saving that one file still overwrites it (`018` US4.3).
- Q: Does Last Edit Location count edits by agents? → A: No, only the user's own.

## Scope

| Menu | Built here | Left out, and where it belongs |
|---|---|---|
| File | New File, Open File…, Save As…, Save All, Auto Save, Revert File | Save without Formatting: with formatting, a later language server spec. Close Folder: `001` |
| Edit | Toggle Line Comment, Toggle Block Comment | Replace in Files: `010`. Format Document, Format Selection: a later language server spec |
| Selection | every item but Column Selection Mode | Column Selection Mode: later; dragging with Alt Shift already selects a column |
| View | Render Whitespace | Minimap: later. Appearance, Editor Layout and Open View…: their own specs (`035` FR-012) |
| Go | Last Edit Location, Go to Line…, Go to Bracket, Next Change, Previous Change | Switch Editor, Switch Group: `011`, `018` |

Items left out stay in the menus, disabled, as now (`035` US3).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Move through code under review (Priority: P1)

A developer reads what an agent changed. They jump from change to change in the file, go to a line named in a message or a log, and return to where they were typing.

**Why this priority**: Reviewing is what the editor is for in Coris, and today moving inside a file means scrolling.

**Independent Test**: In a committed file, change lines 10 and 200. Next Change goes to each in turn. Go to Line… with "120" puts the cursor on line 120. Last Edit Location returns to the last line typed on.

**Acceptance Scenarios**:

1. **Given** a file tab, **When** the user runs Go to Line…, **Then** the palette opens with ":" typed and says which line the cursor is on and how many lines there are.
2. **Given** that input, **When** the user types "42" or "42:7" and presses Enter, **Then** the cursor is on line 42 (column 7), the line is in the middle of the view, and the editor has the focus. A line or column past the end goes to the last one.
3. **Given** that input, **When** the text is empty, zero or not a number, **Then** Enter does nothing; Escape closes the palette with the cursor where it was.
4. **Given** a file with changes since the last commit, **When** the user runs Next Change, **Then** the cursor goes to the first line of the next change below it, in the middle of the view; after the last change it goes to the first. Previous Change does the same upwards.
5. **Given** a change that only removes lines, **When** it is reached, **Then** the cursor is on the line after the removed ones, or on the last line of the file.
6. **Given** a diff tab in front, **When** the user runs Next Change or Previous Change, **Then** it does what the diff toolbar's button does (`041`).
7. **Given** the user typed in a file and then went elsewhere, in the same file or another, **When** they run Last Edit Location, **Then** the file is shown with the cursor where the last edit ended; a closed file opens again.
8. **Given** any jump of this story of more than 10 lines or to another file, **When** the user runs Go › Back, **Then** the cursor returns to where it was (`008`).
9. **Given** a file with changes since the last commit, **When** it is shown, **Then** a hatched bar right of the line numbers marks each added line (`success`) and modified line (`warning`), and a small `danger` triangle marks where lines were removed. The marks move with the lines typed above them and are compared again after a pause in typing. A file that is not in the last commit has none.

---

### User Story 2 - Edit whole lines (Priority: P1)

A developer makes a small correction by hand: comments a line out, moves it, copies it.

**Why this priority**: These are the keys people press without thinking; when they do nothing, a small fix goes to another editor.

**Independent Test**: In a Rust file, select three lines and press Ctrl /: each gets "// ". Press it again and the text is as before. Alt ↓ moves the three lines down by one.

**Acceptance Scenarios**:

1. **Given** a cursor or a selection, **When** the user runs Toggle Line Comment, **Then** every line it touches gets the language's line comment and a space, all at the column of the least indented line. If every line that is not blank is already commented, the comments are removed instead. Blank lines are left alone.
2. **Given** a language with only block comments (HTML, CSS), **When** Toggle Line Comment runs, **Then** each line is wrapped in a block comment, or unwrapped.
3. **Given** a selection, **When** the user runs Toggle Block Comment, **Then** it is wrapped in the language's block comment, or unwrapped when it already is; with no selection, an empty comment is inserted with the cursor inside.
4. **Given** a cursor or a selection, **When** the user runs Move Line Up or Move Line Down, **Then** the lines it touches change places with the line above or below and stay selected; at the first or last line nothing happens.
5. **Given** a cursor or a selection, **When** the user runs Copy Line Up or Copy Line Down, **Then** the lines it touches are copied beside themselves, and the cursor is on the upper or the lower copy.
6. **Given** a selection, **When** the user runs Duplicate Selection, **Then** a copy is inserted after it and is selected; with no selection the line is copied down.
7. **Given** any command of this story, **When** the user runs Undo once, **Then** the text and the selection are as before the command.
8. **Given** several cursors, **When** a command of this story runs, **Then** it applies to each; lines that two cursors touch are handled once.

---

### User Story 3 - Save and open files from the menu (Priority: P1)

A developer with several changed files saves them all, saves one under another name, or drops their edits.

**Why this priority**: Agents, builds and git read the disk, so unsaved tabs give wrong results; today each must be saved on its own.

**Independent Test**: Change three files and run Save All: no tab shows a dot and the disk has the three texts. Run Save As… on one: the tab carries the new name and the old file is unchanged.

**Acceptance Scenarios**:

1. **Given** changed files in any tab group, **When** the user runs Save All, **Then** each is written as Save would write it and its dot goes away. With no changed file the item is disabled.
2. **Given** Save All and a file with the notice "Changed on disk" or "Deleted on disk", **When** it runs, **Then** that file is not written, the others are, and one message names the files skipped.
3. **Given** Save All and a file that cannot be written, **When** it runs, **Then** the others are still written, and the file keeps its dot and is named with the reason.
4. **Given** a file tab, **When** the user runs Save As…, **Then** the system's save dialog opens in the file's folder with its name filled in. Once a place is chosen, the text is written there, the tab becomes that file (name, path bar, language), and the old file keeps what it had on disk.
5. **Given** Save As… onto a file open in another tab, **When** that tab has unsaved edits, **Then** nothing is written and a message says why; without unsaved edits, that tab is closed and this one takes its place.
6. **Given** a Save As… that is cancelled or fails, **When** it ends, **Then** the tab, its path and its edits are as before; a failure shows a message with the file and the reason.
7. **Given** a changed file, **When** the user runs Revert File, **Then** the tab shows what is on disk, with no dot and no notice, and Undo brings the edits back. With nothing to revert, or the file gone from disk, the item is disabled.
8. **Given** Auto Save off, **When** the user picks File › Auto Save, **Then** it is "After delay" in the user's settings and the item is checked; picked while it is on, in either mode, it turns off.
9. **Given** a workspace, **When** the user runs New File, **Then** the Explorer shows its New File row in the active file's folder, or in the first folder when no file is active (`001`).
10. **Given** any window, **When** the user runs Open File…, **Then** the system's dialog opens and each file picked opens in a tab; a file outside the workspace folders opens as `coris <file>` opens it, and folders do not change.

---

### User Story 4 - Edit in several places at once (Priority: P2)

A developer renames a local variable or edits a column of similar lines without a language server.

**Why this priority**: Very useful, but the first three stories stand without it. The editor already takes several cursors with the mouse; the commands are missing.

**Independent Test**: With the cursor in a word that appears four times, press Ctrl D four times and type: all four change. One Undo restores them.

**Acceptance Scenarios**:

1. **Given** a cursor, **When** the user runs Add Cursor Above or Add Cursor Below, **Then** a cursor is added on the line above or below at the same column, or at the line's end when it is shorter.
2. **Given** a selection of several lines, **When** the user runs Add Cursors to Line Ends, **Then** each of its lines has a cursor at its end and nothing is selected.
3. **Given** a cursor in a word, **When** the user runs Add Next Occurrence, **Then** the word is selected; run again, the next occurrence is selected too, from the top after the end of the file, until all are.
4. **Given** a word or a selection, **When** the user runs Select All Occurrences, **Then** every occurrence is selected.
5. **Given** an occurrence search that began from a cursor, **When** it looks for more, **Then** it matches whole words with the same case; begun from a selection, it matches the same text anywhere, with the same case.
6. **Given** several cursors, **When** the user presses Escape, **Then** one is left; when they type, one Undo takes the typing back everywhere.

---

### User Story 5 - Brackets and whitespace (Priority: P3)

A developer checks where a block ends, selects it step by step, and sees tabs and trailing spaces.

**Why this priority**: Helpful in long files, but none of it blocks a review.

**Independent Test**: With the cursor on the "{" of a function, Go to Bracket goes to its "}". Expand Selection grows from the word to the whole block. Render Whitespace shows a dot for each space.

**Acceptance Scenarios**:

1. **Given** the cursor next to (), [] or {}, **When** the user runs Go to Bracket, **Then** it goes to the matching one; inside a pair, to the closing one; with no pair, it stays. Brackets in strings and comments are not matched with brackets in code.
2. **Given** a cursor, **When** the user runs Expand Selection repeatedly, **Then** the selection grows to the word, the text inside the nearest brackets, the same with its brackets, each pair around it, and the whole file. Shrink Selection goes back the same steps until the text or the cursor changes otherwise.
3. **Given** any file, **When** the user turns on Render Whitespace, **Then** spaces and tabs are drawn as faint marks in every open file, the item is checked, and it is still on after a restart. The text, copying and searching do not change.

### Edge Cases

- **No text to act on**: with a diff, chat, terminal or picture in front, or no tab at all, the items of Stories 2, 4 and 5 are disabled, but for Render Whitespace.
- **Rendered Markdown or SVG**: Go to Line…, Next Change and Last Edit Location switch the tab to its text, as a search match does (`018` FR-024). Editing items are disabled until the text is shown.
- **Read-only file** (a definition outside every folder): moving and selecting work; items that change or save the text are disabled, except Save As…, which leaves the tab editable at its new path.
- **No repository, a new file or a file git ignores**: a file that is not in the last commit has no changes to visit, and Next Change and Previous Change are disabled. So are they in a file with no differences.
- **Language with no known comment form** (plain text, JSON): the comment items are disabled. `.jsonc` files take the comments of JavaScript.
- **Last line without a newline**: moving or copying it adds the line break between the lines, not at the end of the file. Files with CRLF keep it (`018` FR-005).
- **File in two tab groups**: an edit shows in both; the cursor moves only in the group that has the focus.
- **Last Edit Location on a file that is gone, or before any edit**: the item is disabled. A line past the end goes to the last one.
- **An agent writes the file between two steps**: the next command works on the text as it is then.
- **Focus in another text field** (composer, search): the keys of this spec do nothing there, and that field's own keys still work.

## Requirements *(mandatory)*

### Functional Requirements

**All commands**

- **FR-001**: Every item in the "Built here" column of Scope MUST run the same action from the menu, its palette command ("Go: Go to Line") and its shortcut, and MUST be listed in Settings › Keymap (`017`), where its key can be changed.
- **FR-002**: Each item MUST be enabled exactly when it can act, by the rules above, and disabled, never hidden, otherwise (`035` FR-007).
- **FR-003**: The default keys MUST be those of the Shortcuts table. They act in the file editor only, but for Save As… and Open File…, which act anywhere in the window except a focused terminal.
- **FR-004**: The rules that turn a text and its selections into a new text and new selections (comments, lines, occurrences, brackets, expanding) and the rule that finds the next change MUST live in a core crate without GPUI, with unit tests (constitution I, II).
- **FR-005**: Each command that changes text MUST be one undo step, MUST mark the tab as changed, and MUST count as the user's edit for auto save, the timeline and the marks on agent lines (`012`, `034`).

**Moving**

- **FR-006**: The palette MUST have a ":" mode for the active file, taking "line" or "line:column", counted from 1 as the status bar counts them.
- **FR-007**: Next Change and Previous Change MUST compare the tab's text with the file at the last commit, wrap at both ends, and handle lines that touch as one change. The comparison MUST NOT block typing.
- **FR-008**: The place of the last edit MUST be kept per window, follow the user's edits only, and MUST NOT be saved between runs.
- **FR-009**: Jumps MUST be recorded for Back and Forward by the rules of `008`.

**Files**

- **FR-010**: Save All and Save As… MUST write as `018` FR-005 and FR-006 require: atomically, keeping the byte order mark, line endings and final newline, with a message when it fails.
- **FR-011**: Save All MUST NOT write a file whose notice "Changed on disk" or "Deleted on disk" is still open.
- **FR-012**: Save As… MUST NOT change or delete the original file, and MUST NOT write over a file that has unsaved edits in another tab.
- **FR-013**: Open File… MUST refuse the files `018` FR-013 refuses, and opening a file MUST NOT run anything or trust its folder (constitution III).
- **FR-014**: Auto Save and Render Whitespace MUST be written to the user's settings, as Word Wrap is (`018` FR-023). Render Whitespace is the new setting `editor.render_whitespace` (bool, default false, layered like `editor.word_wrap`).

**Editing**

- **FR-015**: The comment forms MUST cover every language Coris highlights that has comments: `//` and `/* */` for Rust, JavaScript, TypeScript, TSX, Go, C and C++; `#` for TOML, YAML, shell and Python; `/* */` for CSS; `<!-- -->` for HTML and Markdown. A language with only one form uses it for Toggle Line Comment; Toggle Block Comment is disabled where there is no block form.
- **FR-016**: The commands of Stories 2 and 4 MUST work with several cursors, and cursors or selections that meet MUST become one.

**Tests and documents**

- **FR-017**: Window tests MUST cover, for each story, the key, the change in the editor and the enabled state, including a read-only file and a tab with no text.
- **FR-018**: The same change MUST update the specs that name these items as not built (`008` on going to a line, `018`, `035`) and `docs/ARCHITECTURE.md` where it describes the editor.

### Shortcuts

| Command | Linux | macOS |
|---|---|---|
| Open File… | Ctrl O | ⌘ O |
| Save As… | Ctrl Shift S | ⇧ ⌘ S |
| Toggle Line Comment | Ctrl / | ⌘ / |
| Move Line Up, Down | Alt ↑, Alt ↓ | ⌥ ↑, ⌥ ↓ |
| Copy Line Up, Down | Ctrl Shift Alt ↑, ↓ | ⇧ ⌥ ↑, ↓ |
| Add Cursor Above, Below | Shift Alt ↑, ↓ (as today) | ⌥ ⌘ ↑, ↓ (as today) |
| Add Next Occurrence | Ctrl D | ⌘ D |
| Select All Occurrences ("Change All Occurrences" in the editor's context menu, `084`) | Ctrl Shift L, Ctrl F2 (`084`) | ⇧ ⌘ L, ⌘ F2 (`084`) |
| Expand, Shrink Selection | Alt Shift →, ← | ⌃ ⇧ ⌘ →, ← |
| Go to Line… | Ctrl G | ⌃ G |
| Next Change, Previous Change | Alt F3, Shift Alt F3 | ⌥ F3, ⇧ ⌥ F3 |

The other commands have no default key. In a Review tab Alt ↑ and Alt ↓ keep moving between the agent's changes (`030`).

## Deviations from the design

| Area | Design | This spec | Why |
|---|---|---|---|
| Add Cursor Above, Below on Linux | Ctrl Alt ↑, ↓ | Shift Alt ↑, ↓ | Linux desktops often keep Ctrl Alt with the arrows for workspaces; the editor already uses these keys |
| Copy Line Up, Down | No key | VS Code's keys for each platform | Used often, and the keys are free |
| Previous Change | No key | Shift Alt F3 | VS Code's key; Next Change has one |
| Go to Line… on macOS | Ctrl reads ⌘, so ⌘ G | ⌃ G | VS Code's key; ⌘ G means Find Next on macOS |
| Expand, Shrink Selection on macOS | ⌥ ⇧ →, ← | ⌃ ⇧ ⌘ →, ← | macOS selects by word with ⌥ ⇧ and the arrows |
| Marks on changed lines | Not drawn | A hatched bar right of the line numbers, in the colours of the file's Git status | Asked for on 2026-12-23, as in VS Code. Hatched, as the solid green bar means lines the agent added (`012`) |
| New File | As VS Code: an unnamed file | The Explorer's New File row | Clarifications |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: Every item in the "Built here" column can be run from the menu or palette in a state where it applies, and none of them is disabled for want of a feature; a test goes through the list.
- **SC-003**: In a file of 10,000 lines, each command shows its result within 100 ms, and typing is not slowed while changes are compared.
- **SC-004**: A developer visits all changes in a file of 1,000 lines with 5 changes using only Next Change: 5 presses, no scrolling.
- **SC-005**: For every command that changes text, running it and then Undo once gives back the same bytes and the same selection, in tests over LF, CRLF, no final newline and text beyond ASCII.
- **SC-006**: With one file changed on disk and three others changed in their tabs, Save All writes the three and leaves the one untouched, in every test run.

## Assumptions

- The editor component already offers several cursors, setting selections and drawing whitespace (checked in the source of version 0.13.0, the one pinned). Comments, line moves, occurrences and brackets are not in it, so Coris adds them. The component offers no public way to group several edits into one undo step, so the plan must show how FR-005 and SC-005 are met (for example, one replacement that spans all the changed text) and that Undo restores the selection.
- Matching brackets outside strings and comments relies on what the editor knows of the syntax. For a file with no grammar every bracket counts.
- Expand Selection works by brackets, not by the language server; a later spec can refine it.
- Files are at most 5 MiB (`018` FR-013), so no command needs a limit of its own.
- The stories can ship one at a time, in order.
