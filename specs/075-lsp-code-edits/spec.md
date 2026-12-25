# Feature Specification: Quick fixes, rename and format from the language server

**Feature Branch**: `feat/075-lsp-code-edits` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Implemented, User Stories 1 to 5; walked by hand on macOS. A run on Linux is still to do (quickstart)

**Input**: User description: "Language server editing: code actions and quick fixes, rename symbol, format document and selection; also completion placeholders, automatic imports and signature help, which `019-lsp` left to a later spec"

**Design reference**: `shoaldev/shoal-design` @ `0084a46`

**Screens**: `screens/CodeEdits.dc.html` (every state of this feature), `screens/SettingsGeneral.dc.html` and `screens/SettingsGeneralWorkspace.dc.html` ("Format on save"), `screens/MenuBar.dc.html` (File › Save without Formatting; Edit › Format Document, Format Selection)

**Depends on**: `019-lsp` (servers per folder, trust, diagnostics, completion). Changing several files with one Undo follows the same rules as `072-replace-in-files`.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

`019-lsp` lets a developer read code with a language server. This feature lets the server change code, always because the user asked for that change.

| Left out | Where it goes |
|---|---|
| Creating, renaming or deleting files as part of a change | A later spec; such a change is refused whole (FR-006) |
| Formatters outside the language server | The project's own Prettier, Biome or oxfmt: `086`, which also runs instead of the server on save and Format Document. Others, such as `rustfmt` run directly: a later spec, as in `053` |
| Fixing or organizing imports on save | Not planned; formatting is the only thing done on save |
| Inlay hints, code lens, semantic colours | Later specs |
| Fixes suggested by an agent | Not a language server feature |

## Clarifications

### Session 2026-12-22

Choices made while writing this spec; each can still be changed before the plan.

- Q: Is code formatted on save? → A: Only if the user turns it on; it is off by default, so that opening and saving a file in someone else's style does not rewrite it.
- Q: Does a rename show a preview? → A: No. It is made at once, and a message says how many files changed, with Undo.
- Q: What if one file of a rename cannot be changed? → A: Nothing is changed. Half a rename leaves code that does not build. (Replace in Files goes on with the others, as each match stands alone.)
- Q: Are changed files saved? → A: As in `072`: files that are not open, or open without unsaved edits, are saved; files with unsaved edits are changed in their tab and left unsaved.
- Q: May a server change files on its own? → A: No. Only while an action the user picked is running.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Fix a problem where it is shown (Priority: P1)

An agent's code uses a type it did not import. The developer puts the cursor on the error and picks "Import `HashMap`".

**Why this priority**: Small errors in an agent's work are the most common thing to fix by hand, and the server already knows the fix.

**Independent Test**: In a Rust folder with servers on, use `HashMap` without importing it, press Ctrl . on the error, pick the import: the line is added and the error goes away.

**Acceptance Scenarios**:

1. **Given** servers on and the cursor on a line with a problem that has a fix, **When** the cursor rests there, **Then** a light bulb shows beside that line, covering neither code nor the arrow of a line that folds.
2. **Given** the cursor or a selection, **When** the user presses the light bulb or the Quick Fix key, **Then** a menu lists what the server offers there, in groups: quick fixes, with the preferred one first, then refactorings, then the rest.
3. **Given** the menu, **When** the user picks an entry with the arrow keys and Enter or a click, **Then** its change is made and the menu closes; Escape closes it without a change.
4. **Given** nothing on offer, **When** the user presses the key, **Then** a small note at the cursor says "No quick fixes here". On a line with a problem the menu opens instead, with the group AGENT of `078`, "Ask the agent to fix this", which is also the last group under a server's fixes.
5. **Given** an entry the server marks as not possible now, **When** the menu shows, **Then** the entry is disabled and gives the reason.
6. **Given** a problem's hover or its row in PROBLEMS, **When** it has a fix, **Then** "Quick Fix…" there opens the same menu at the problem.

---

### User Story 2 - Rename a symbol (Priority: P1)

The developer renames a function, and every use in the project follows.

**Why this priority**: Search and replace cannot tell two things with the same name apart; the server can.

**Independent Test**: In a Rust folder, rename a function used in 4 files, one open with unsaved edits: all 4 use the new name, the folder still builds once that tab is saved, and Undo puts everything back.

**Acceptance Scenarios**:

1. **Given** the cursor on a symbol, **When** the user presses the Rename key or picks Rename Symbol from the editor's context menu or the palette, **Then** a field opens over the symbol with its name selected.
2. **Given** the field, **When** the user types a name and presses Enter, **Then** every use is changed and a message says "Renamed to `new_name`", with the number of places and files below it and Undo; Escape closes the field without a change.
3. **Given** a place that cannot be renamed, such as a keyword or a symbol of a library, **When** the user asks for a rename, **Then** no field opens and a note at the cursor says so.
4. **Given** a name the server refuses, **When** the user presses Enter, **Then** the field stays open with the server's reason.
5. **Given** the same name or an empty one, **When** the user presses Enter, **Then** the field closes and nothing changes.

---

### User Story 3 - Format code (Priority: P1)

The developer formats a file, a selection, or every file as it is saved.

**Why this priority**: The menu items are already there and disabled, and unformatted code fails many projects' checks.

**Independent Test**: Break the indentation of a Rust file, press the Format Document key: it reads as the project's formatter writes it, and one Undo takes it back.

**Acceptance Scenarios**:

1. **Given** a file whose server can format, **When** the user runs Format Document, **Then** the file is formatted in one undoable step, unsaved, with the cursor on the same code and the scroll kept.
2. **Given** a selection and a server that can format a part, **When** the user runs Format Selection, **Then** only that part is formatted.
3. **Given** no server for the file, or one that cannot format, **When** the menu opens, **Then** the item is disabled.
4. **Given** "Format on save" on in Settings, **When** the user saves with the Save key, the menu or Save All, **Then** each file is formatted and then written. Save As, and Save in the dialogs for closing and quitting, write without formatting.
5. **Given** "Format on save" on, **When** a file is saved by auto save, **Then** it is written without formatting, so that code does not move while the user types.
6. **Given** "Format on save" on, **When** the user picks File › Save without Formatting, **Then** the file is written as it is.
7. **Given** formatting on save fails or takes over 2 seconds, **When** the user saves, **Then** the file is written unformatted and a message says so.

---

### User Story 4 - Complete with imports and placeholders (Priority: P2)

The developer accepts a completion: its import is added, and Tab moves through its arguments.

**Why this priority**: Completion works today as plain text; this saves the steps after it.

**Independent Test**: Accept a completion for a function of another module: the import is added at the top, the first argument is selected, Tab goes to the next, and one Undo removes all of it.

**Acceptance Scenarios**:

1. **Given** a completion that needs an import, **When** it is accepted, **Then** the import is added in the same undoable step and the text at the cursor does not jump on screen.
2. **Given** a completion with placeholders, **When** it is accepted, **Then** the first is selected; Tab and Shift Tab move between them, and the same placeholder in several places is typed in all of them.
3. **Given** placeholders active, **When** the user presses Escape, passes the last one or moves the cursor out of them, **Then** Tab indents again.
4. **Given** the completion list open while placeholders are active, **When** the user presses Tab, **Then** the item is accepted; the placeholders stay active.

---

### User Story 5 - See a function's parameters while typing (Priority: P3)

While typing a call, the developer sees its parameters, with the current one marked.

**Why this priority**: Hover already gives the same facts, one step away.

**Independent Test**: Type `foo(` for a function with two parameters: a popover shows its signature with the first marked; after a comma the second is marked; after `)` it closes.

**Acceptance Scenarios**:

1. **Given** a server that gives signatures, **When** the user types one of its trigger characters or presses the Parameter Hints key inside a call, **Then** a popover above the line shows the signature, the current parameter marked, and its description.
2. **Given** several signatures, **When** the popover shows, **Then** it reads "1 of 3" and ↑ and ↓ change it, unless the completion list is open, which keeps those keys.
3. **Given** the popover, **When** the cursor leaves the call or the user presses Escape, **Then** it closes.

### Edge Cases

- **The text changed while the server worked**: the answer is dropped and a message says "The file changed; try again". Nothing is changed from an old answer.
- **A file changed on disk by an agent between the answer and the change**: for a change over several files, nothing is changed and the message names the file.
- **A change to a file outside the workspace folders**, or a symbolic link leading out of them, or under `.git`: refused whole, with the file named.
- **Read-only, missing, not UTF-8 or over 5 MiB files in a change**: the same.
- **Writing fails half way** (a full disk): the files already written are put back; if one cannot be, the message names it.
- **An agent is working in the folder**: the change is the user's edit, not the agent's, in the review and on the agent's lines (`012`, `030`).
- **Two servers for one file**: their quick fixes are listed together; rename and format use the first that can do them, in the order of Settings › Language servers.
- **Server starting, stopped or crashed**: the commands are disabled, and a request under way ends with a message.
- **A problem in a file that is not open**: a server need not answer for such a file, so its row in PROBLEMS shows "Quick Fix…" without asking first; pressing it opens the file at the problem and then asks.
- **A server that cannot check a place before a rename**: the field opens on any word, and the server's refusal shows in it after Enter.
- **Saving waits for the formatter** and the user starts something else, presses Cancel, or closes the tab or window: the save is never lost. Cancel and closing write the file as it is, at once.
- **Two servers, one of them slow**: the Quick Fix menu waits at most half a second after the first answer that has an entry, then shows what it has and names the server that is missing.
- **A file open read only** (`019` FR-014): no light bulb, and the commands are disabled.
- **A choice that runs a command in the server**: it is run only after the user picks it; the change it sends back is made under the same rules.
- **A choice that needs something only another editor has**: a message says it is not supported.

## Requirements *(mandatory)*

### Functional Requirements

**Changes from a server**

- **FR-001**: A server's change MUST be made only for an action the user started (a menu entry, rename, format, an accepted completion, or a save with "Format on save" on), and only while that action runs; any other request to change files MUST be refused.
- **FR-002**: An answer MUST be dropped when the text it was made for has changed.
- **FR-003**: A change over several files MUST be made in all of them or in none. Every file MUST be checked before the first is written.
- **FR-004**: Files MUST be changed and saved as in `072` (its FR-007 and FR-008): written atomically with their format kept, unsaved tabs left unsaved. A quick fix or format that changes only the file it was asked in MUST leave that file unsaved.
- **FR-005**: A change over several files MUST be undone as a whole from its message or the palette, by the rules of `072` (its FR-013 and FR-014); in each open tab it MUST be one undo step. The palette command is "Undo Last Change in Files".
- **FR-006**: A change MUST be refused whole if it touches a file outside the workspace folders or under `.git`, or creates, renames or deletes a file. Coris MUST tell servers that it does not support those.
- **FR-007**: None of these actions MUST start a server, trust a folder, or run anything but the server already running (constitution III).

**The actions**

- **FR-008**: The light bulb, the Quick Fix menu and "Quick Fix…" in the hover and in PROBLEMS MUST work as in User Story 1. The request for the light bulb MUST wait until the cursor has rested for 300 ms and MUST NOT delay typing.
- **FR-009**: Rename Symbol MUST work as in User Story 2.
- **FR-010**: Format Document and Format Selection MUST use the indentation the editor uses for that file, and MUST be enabled only when the server can do them. The editor MUST take that indentation (tabs, or 2, 4 or 8 spaces) from the file's own text, for the Tab key too; a file that shows none gets 2 spaces.
- **FR-011**: "Format on save" MUST be a setting in Settings › General, off by default, that a project's settings may also set.
- **FR-012**: Save without Formatting MUST always save, and be enabled when Save is.
- **FR-013**: Completion MUST add an item's extra edits and support placeholders as in User Story 4; this replaces "insert as plain text" in `019` FR-025. If the server does not give the extra edits within 300 ms of accepting, or they overlap the inserted text, the item MUST be inserted without them and a message MUST say so.
- **FR-014**: Parameter hints MUST work as in User Story 5.
- **FR-015**: A request that takes over one second MUST show that it is running in the status bar, with Cancel; after 10 seconds it MUST end with a message (`019` FR-016).
- **FR-016**: The menu, the rename field, the notes and the popover MUST work by keyboard alone and give names to screen readers.

**Design of the change**

- **FR-017**: Checking and making changes, reading placeholders, and choosing the server MUST live in core crates and be tested without a window; protocol types MUST NOT leave `coris_lsp` (constitution I, II, V).
- **FR-018**: File contents and server messages MUST NOT be sent off the machine (`019` FR-019).
- **FR-019**: Window tests MUST cover the light bulb and menu, rename over open, unsaved and closed files with Undo, format, format on save, placeholders with Tab and Escape, and parameter hints, against a test server.
- **FR-020**: The same change MUST update `019`, `035` and `docs/ARCHITECTURE.md`.

### Shortcuts

| Command | Linux | macOS |
|---|---|---|
| Quick Fix | Ctrl . | ⌘ . |
| Rename Symbol | F2 | F2 |
| Format Document | Alt Shift F | ⌥ ⇧ F |
| Format Selection | none | none |
| Parameter Hints | Ctrl Shift Space | ⇧ ⌘ Space |

They act when a file editor has the focus, and are listed in Settings › Keymap (`017`).

### Key Entities

- **Offered action**: title, group, whether it is preferred, the problem it fixes, and why it is disabled if it is.
- **Change**: for each file, the version of the text it was made for and its edits; accepted or refused as a whole.
- **Placeholder**: a place in inserted text, its order and default text, linked with others of the same number.
- **Signature**: its text, its parameters and which is current.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| "Quick Fix…" on a PROBLEMS row | On `CodeEdits.dc.html`, not in `Main.dc.html` | On the row under the mouse or selected, when the problem has a fix or its file is not open | `Main` shows the panel at rest |
| Message after Undo | "Undone in 3 files", "models.rs changed since and was left as it is" | The texts of `072`: "Put back 3 files", "Left as they are, changed since: models.rs" | One Undo command serves both features and speaks one way |
| Signature in the parameter popover | Syntax colours | One colour, the current parameter bright and underlined | The server's text is a label, not code in the file's language |
| Description in the parameter popover | The parameter's | The function's when the parameter has none | rust-analyzer describes only the function |
| Completion rows | Nothing on the right of a plain item | Its type, when the server gives one | `019` User Story 8 shows it |
| Text in the hover, the completion list, the parameter popover and the notes | 12 to 13 px | As large as the code (`editor.font_size`), the boxes in proportion | Asked by the user, as in VS Code: it was too small to read |
| Light bulb | In the space after the line number | In the indentation of the line, else of the line above or below; after the number only without room there | Asked by the user, as in VS Code: the arrow of a line that folds is in that space |
| Line below the rename field | Plain text over the code | On the background of a popover | The code under it made it hard to read |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: In a test Rust folder, renaming each of a fixed set of functions, types and methods leaves a folder that builds, and Undo gives back the same bytes.
- **SC-003**: In tests where one file of a change is outside the workspace, changed since, read-only or fails to write, no file differs afterwards.
- **SC-004**: A server that asks to change files without a user action changes nothing, in 100% of test runs.
- **SC-005**: The Quick Fix menu shows within 100 ms of the server's answer (with several servers, of the last answer or the end of the half second), and while a server hangs, no key typed takes the interface more than 16 ms with the light bulb on.
- **SC-006**: Format Document gives the same text as the project's own formatter for a fixed set of Rust files.
- **SC-007**: A developer fixes a missing import in three key presses from the error: Quick Fix, choose, Enter.

## Assumptions

- What is offered depends on the server; Coris adds no fixes of its own.
- Renaming a Rust module usually renames its file, so it is refused until file changes are supported.
- The editor component inserts completions as plain text only, so Coris draws its own list (plan research R13).
- `072` is built; its record, message and command for Undo are used here.
- User Stories 1, 2 and 3 ship together; 4 and 5 could follow separately; all five are built.
