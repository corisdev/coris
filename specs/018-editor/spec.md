# Feature Specification: Editor

**Feature Branch**: `feat/018-editor`

**Created**: 2026-12-12

**Status**: Implemented; `EditorDetails.dc.html` cards 1 and 4 (design `e26a2e6`) specified; User Story 7 built for file tabs (FR-018, FR-019, and the split items through `011` User Story 4); User Story 8 built (FR-020 to FR-022)

**Input**: Milestone M2 of `docs/ARCHITECTURE.md`, part 1 of 3: the File tab of the center column becomes a real editor. Search (`010-search`, Part B) and language servers (a later spec) are the other two parts of M2.

**Design reference**: `corisdev/coris-design` @ `caee77e`

**Screens**: `screens/Main.dc.html` (center column, File tab and path bar), `screens/Dialogs.dc.html` (Save changes), `screens/SettingsGeneral.dc.html` (Auto save, "Confirm before closing unsaved tabs"); from `e26a2e6` also `screens/EditorDetails.dc.html` (card 1, tab context menu; card 4, Git blame). Cards 2 and 3 belong to `011-split-view` and `003-main-shell`

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

`003-main-shell` drew the File tab with a sample file. `001-app-shell` made the Files tab list real files, but a click on a file only selects it. This feature connects the two and makes the center column an editor.

- `coris_project`: reading a file for editing (size and binary checks, encoding, line endings), writing it back safely, and noticing that a file changed on disk.
- `coris_workspace`: which files are open per workspace, restored with the layout.
- `coris_ui`: file tabs, the path bar, the text view, the Save changes dialog and the auto save behaviour.

Not part of this feature:

| Left out | Where it goes |
|---|---|
| Search in files, find in a file | `010-search`, Part B |
| Completion, diagnostics, the Problems panel, the "Green bar" legend | A later LSP spec (M2 part 3) and `012-main-window-controls` Part B |
| Splitting the center column | `011-split-view` |
| Save As…, Save All, Revert File, comments, line and cursor commands, Go to Line… and changes, Render Whitespace | `068-editor-commands` |
| Creating, renaming, deleting files | Not planned for M2 |

## Clarifications

### Session 2026-12-12

- Q: Single or double click opens a file? → A: A single click selects, a double click opens it in a tab (the Files tab already selects on click). Enter on the selected row also opens it. **Changed 2026-12-12 by the user:** a single click on a file row selects it and opens it; Enter on the selected row still opens it.
- Q: What does "very large" mean? → A: Files over 5 MiB are refused. The limit is a constant, not a setting.
- Q: Which encodings? → A: UTF-8 only (with or without BOM). Anything else is treated like a binary file and refused, so nothing is silently corrupted on save.
- Q: Is a tab a preview that the next open replaces? → A: No. Every open adds a tab; opening a file that is already open selects its tab. (Since 2026-12-23 search results open in a preview tab, `010` US2.)

### Session 2026-12-13 (design `e26a2e6`: `EditorDetails.dc.html`)

- Q: Who owns the tab context menu? → A: This spec (User Story 7); its split items act through `011-split-view` User Story 4.
- Q: Where does blame come from? → A: From the repository through `coris_git` reads (`git2`), never by running `git blame`; every commit shows its author; Coris does not recognise agent commits (user, 2026-12-13: no trailer or branch heuristics, here or elsewhere).
- Q: Does "Pin" make a preview tab permanent? → A: No preview tabs exist here (Clarifications above); Pin keeps a tab leftmost, shrunk to its icon, and not closed by Close Others, Close to the Right or Close All.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open, edit and save a file (Priority: P1)

The developer clicks a file in the Files tab. It opens in a tab to the right of Chat and Terminal, with line numbers, a path bar and syntax colours. They type, undo, and press Cmd/Ctrl S to write it to disk.

**Why this priority**: Without this there is no editor. Every other story builds on it.

**Independent Test**: Open a folder with a `.rs` file, click it, type a character, check the dot on the tab, press Cmd/Ctrl S, and read the file from disk.

**Acceptance Scenarios**:

1. **Given** the Files tab, **When** the user clicks a file row or presses Enter on it, **Then** a tab labelled with the file name opens after the existing center tabs and becomes the active tab.
2. **Given** a file that is already open, **When** the user opens it again, **Then** its existing tab is selected and no second tab is added.
3. **Given** an open file, **When** it renders, **Then** it shows line numbers, a 28 high path bar with the folder names in `muted` and the file name in `foreground-bright`, separated by "›", and colours for the language chosen from the file extension.
4. **Given** an open file, **When** the user types, deletes, pastes, undoes or redoes, **Then** the text changes accordingly and undo steps back through the edits in order.
5. **Given** a changed buffer, **When** it renders, **Then** the tab shows a dot after the name until the buffer is saved.
6. **Given** a changed buffer, **When** the user presses Cmd/Ctrl S, **Then** the file on disk holds exactly the buffer text, the dot disappears, and the line endings and the BOM the file had when it was opened are kept.
7. **Given** a file whose extension has no language, **When** it opens, **Then** it shows as plain text.
8. **Given** a save that fails (read-only file, disk full, file removed with its folder), **When** the user saves, **Then** the buffer stays changed and a message names the file and the reason.

---

### User Story 2 - Several tabs and closing (Priority: P1)

The developer keeps several files open, switches between them, and closes them.

**Why this priority**: Real work spans files; closing unsaved work safely is part of trusting the editor.

**Independent Test**: Open three files, switch among them, change one, close it and answer the dialog.

**Acceptance Scenarios**:

1. **Given** several open files, **When** the user clicks a tab, **Then** that file is shown with its cursor, selection, scroll position and undo history as they were left.
2. **Given** a tab, **When** the user clicks its close mark or presses Cmd/Ctrl W on it, **Then** the tab closes and the previous active tab is selected.
3. **Given** a changed buffer and "Confirm before closing unsaved tabs" on, **When** the user closes its tab, **Then** the Save changes dialog of `Dialogs.dc.html` appears: a warning icon, the file name in the title "Save changes to <file>?", "Don't save" alone on the left, Cancel and Save on the right with Save as the default.
4. **Given** that dialog, **When** the user picks Save, **Then** the file is written and the tab closes; with Don't save the tab closes and the edits are dropped; with Cancel or Esc nothing changes.
5. **Given** a changed buffer and "Confirm before closing unsaved tabs" off, **When** the user closes its tab, **Then** the tab closes and the edits are dropped without asking.
6. **Given** changed buffers and the user quits the window, closes the workspace, or opens another folder or workspace that replaces it in this window, **When** "Confirm before closing unsaved tabs" is on, **Then** the dialog is shown once per changed file before anything closes, and Cancel on any of them stops the quit.
7. **Given** many tabs, **When** they do not fit the center tab bar, **Then** the file tabs scroll horizontally and the active tab is kept in view.

---

### User Story 3 - Auto save (Priority: P2)

The developer picks "Auto save" in Settings > General and stops thinking about Cmd/Ctrl S.

**Why this priority**: A setting the design already shows; without it the dropdown is dead.

**Independent Test**: Set Auto save to "After delay", type, wait, and read the file.

**Acceptance Scenarios**:

1. **Given** Auto save "Off", **When** the user types, **Then** the file is written only on an explicit save.
2. **Given** Auto save "After delay", **When** the user stops typing for 1 second, **Then** the file is written and the dot disappears; typing again restarts the wait.
3. **Given** Auto save "On focus change", **When** the buffer loses focus (the user clicks elsewhere in the window, such as the Files tab, switches to another file tab or center tab, or another window), **Then** that buffer is written if it is changed; when the window loses focus every changed buffer is written.
4. **Given** an auto save that fails, **When** it happens, **Then** the same message as in User Story 1 appears once, and the buffer stays changed without retrying until the next edit.

---

### User Story 4 - Files that change on disk (Priority: P2)

An agent or another tool edits a file that is open in Coris.

**Why this priority**: Agents write files all the time; the editor must never hide that or lose the developer's own edits.

**Independent Test**: Open a file, change it from a shell, and see the buffer follow (clean) or ask (changed).

**Acceptance Scenarios**:

1. **Given** an open file with no unsaved edits, **When** its content changes on disk, **Then** the buffer shows the new text with the cursor kept on the same line number (clamped to the new last line), and no dot appears.
2. **Given** an open file with unsaved edits, **When** its content changes on disk, **Then** the buffer is kept, a notice over the path bar says "Changed on disk" with "Reload" and "Keep mine", and nothing is overwritten until the user picks one or saves. Reload replaces the buffer with the disk text (undo can bring the edits back); Keep mine closes the notice, keeps the buffer changed and remembers this disk version, so only a later change raises the notice again and the next save overwrites the disk.
3. **Given** that notice, **When** the user saves anyway, **Then** the disk content is overwritten with the buffer and the notice goes away.
4. **Given** an open file that is deleted on disk, **When** it happens, **Then** the tab stays with the buffer, a notice says "Deleted on disk", and a save recreates the file.
5. **Given** the app's own save, **When** the watcher reports the write, **Then** no "Changed on disk" notice appears.

---

### User Story 5 - Files that are refused (Priority: P2)

The developer clicks an image, a build artifact or a huge log.

**Why this priority**: Opening these as text would freeze the window or corrupt the file.

**Independent Test**: Click a PNG, a file over 5 MiB and a file with invalid UTF-8; each shows a message and none opens a tab.

**Acceptance Scenarios**:

1. **Given** a file with a NUL byte in its first 8 KiB, **When** it is opened, **Then** no tab is added and a message says it is a binary file.
2. **Given** a file over 5 MiB, **When** it is opened, **Then** no tab is added and a message gives its size and the limit.
3. **Given** a file that is not valid UTF-8, **When** it is opened, **Then** no tab is added and a message says its encoding is not supported.
4. **Given** a file that cannot be read (no permission, removed since the tree was listed), **When** it is opened, **Then** no tab is added and a message gives the reason.

---

### User Story 6 - Open files come back (Priority: P3)

The developer closes Coris and reopens the same workspace.

**Why this priority**: The layout already restores the Files tab (`001`, FR-016); open files are the next natural piece.

**Independent Test**: Open two files, quit, reopen the workspace, and see both tabs and the active one.

**Acceptance Scenarios**:

1. **Given** a workspace with open files, **When** it is reopened, **Then** the same file tabs open in the same order, the same tab is active, and each file has its saved cursor line.
2. **Given** a restored file that no longer exists or is now refused, **When** the workspace opens, **Then** its tab is skipped without a message per file, and the rest still open.
3. **Given** unsaved edits at quit, **When** the user picked Don't save or the setting was off, **Then** they are not restored; the file reopens from disk.

### User Story 7 - Tab context menu (Priority: P2)

*`EditorDetails.dc.html` card 1. Built for file tabs: the close items, the path items, Reveal in Explorer, Pin and Unpin (scenarios 3 to 5) and Split Right (Ctrl \), Split Left, Split Down and Move to Other Group (`011` User Story 4); the close items act on the tabs of the menu's group. A pinned tab shows the file's icon without a close mark; Close (Ctrl W) still closes it, Close Saved does not spare it (FR-019 names only the other three). Diff tabs have the menu too, without Pin, and without the path items when they show a group of changes (`057` FR-003). The menu on Chat, Terminal and Git Graph tabs (scenario 2) and the Ctrl K U / Ctrl K W / Ctrl K Shift Enter bindings are not built; only Close and Split Right show their shortcut.*

**Why this priority**: Closing many tabs one by one is slow; the menu is where users look for it.

**Independent Test**: Open four files, right-click the second: Close Others leaves only it; reopen, Pin the first: it shrinks to its icon and stays leftmost; Close All leaves only the pinned tab.

**Acceptance Scenarios**:

1. **Given** a right-click on any tab, **When** the menu opens, **Then** it lists Close (Ctrl W), Close Others, Close to the Right, Close Saved (Ctrl K U), Close All (Ctrl K W), a separator, Copy Path, Copy Relative Path, Copy Remote URL + Line (file tabs, `057` FR-007), Reveal in Explorer, a separator, Pin (Ctrl K Shift Enter), a separator, Split Right (Ctrl \), Split Left, Split Down, Move to Other Group.
2. **Given** a Chat, Terminal or Git Graph tab, **When** the menu opens, **Then** it is the same without the three path items.
3. **Given** a close item that reaches tabs with unsaved changes, **When** chosen, **Then** the Save changes dialog of User Story 2 asks for each, as closing them one by one would.
4. **Given** Pin, **When** chosen, **Then** the tab shrinks to its icon and moves to the left end; Unpin reverses it.
5. **Given** Copy Path or Copy Relative Path, **When** chosen, **Then** the absolute path or the path relative to its workspace folder is copied, with the platform's separators; Reveal in Explorer selects the file in the Explorer view.

---

### User Story 8 - Git blame in the editor (Priority: P3)

*`EditorDetails.dc.html` card 4. Built, except the View › File Blame menu item, which waits for `035-menu-bar`. The editor has no gutter hook, so the gutter and the inline text are painted by Coris at the rows the editor lays out. The toolbar button is a "Blame" chip on the path bar. Lines changed on disk since HEAD, not only unsaved ones, read "Not committed yet": the text shown is what is blamed. The inline text is drawn in the code's font and size, and after a problem's message when the line has one (`075-lsp-code-edits`). The card does not name a session, since Coris does not tell agent commits apart.*

**Why this priority**: Tells human lines from agent lines at a glance; useful, not essential.

**Independent Test**: In a repository file, run "Toggle File Blame": a gutter shows author, age and short hash on the first line of each run of lines from one commit, with an age bar; hover opens the commit card; "Open in Git Graph" selects the commit.

**Acceptance Scenarios**:

1. **Given** "Toggle File Blame" (editor toolbar, palette "File: Toggle File Blame", View › File Blame), **When** on, **Then** a gutter left of the line numbers shows author, relative age and short hash on the first line of each run from one commit, and a 3 px bar whose strength is the age (newest strongest). Agent commits are not told apart (the design's `agent` color is not used).
2. **Given** the caret on a line, **When** blame is known, **Then** the line shows "<author>, <age> ago · <summary>" after the code in subtle text, whether or not the gutter is on.
3. **Given** hover on a gutter entry, or on the inline text itself (not the rest of its line or the space past it) after the pointer was off that text since the last click and since the caret came to the line, **When** it rests, **Then** a commit card shows author, hash, summary, age, and Open in Git Graph, Show changes, Copy hash.
4. **Given** lines not committed yet, **When** blamed, **Then** they read "Not committed yet".
5. **Given** a file outside any repository, an untracked file or a file over the editor's size limit, **When** the command runs, **Then** it is disabled with the reason.

### Edge Cases

- A file opened through two workspace folders that overlap resolves to one path and one tab.
- A symlink to a file opens the target's content under the link's name; saving writes through the link.
- A file with mixed line endings is saved with its dominant ending on every line (a tie counts as LF); this is the one case where untouched lines change on save.
- A file without a final newline is saved without one.
- An empty file opens as an empty buffer.
- Very long lines (over 10,000 characters) stay editable and do not freeze scrolling.
- Closing the folder that holds an open file (`001` remove folder) closes its tabs with the same dialog as User Story 2.
- The same file open and changed in two Coris windows is out of scope; the second save wins and the first window sees "Changed on disk".
- A save is atomic: the file is never left half written (written to a temp file in the same directory, then renamed; permissions kept).

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: A click on a file row, or Enter on the selected row, MUST open the file in a center tab; opening an already open file MUST select its tab.
- **FR-002**: Each open file MUST show line numbers, the path bar of the design, and syntax colours for the language of its extension, plain text when there is none.
- **FR-003**: The buffer MUST support typing, deleting, selecting, copy, cut, paste, undo and redo.
- **FR-004**: A buffer that differs from the last saved or loaded text MUST show a dot on its tab; returning to the saved text by undo MUST clear it.
- **FR-005**: Cmd/Ctrl S MUST write the buffer to disk atomically and keep the BOM, the line ending style and the final-newline state the file had.
- **FR-006**: Failures to read or write MUST leave the buffer and tabs as they were and MUST show a message naming the file and the reason.
- **FR-007**: Tabs MUST be closable by the close mark and by Cmd/Ctrl W; each tab keeps its cursor, selection, scroll and undo history while it is open.
- **FR-008**: Closing a changed buffer MUST show the Save changes dialog when "Confirm before closing unsaved tabs" is on, and MUST drop the edits silently when it is off.
- **FR-009**: Quitting, closing the workspace, or replacing it with another folder or workspace in the same window with changed buffers MUST go through the same dialog per file, and Cancel MUST stop it.
- **FR-010**: Auto save MUST follow the setting: off, after 1 second without typing, or when the buffer loses focus (all changed buffers when the window loses focus).
- **FR-011**: A file that changes on disk MUST reload into a clean buffer and MUST raise the "Changed on disk" notice over a changed buffer; the app's own writes MUST NOT raise it.
- **FR-012**: A file deleted on disk MUST keep its tab and raise "Deleted on disk"; saving MUST recreate the file.
- **FR-013**: Binary files, files over 5 MiB, and files that are not valid UTF-8 MUST be refused with a message and MUST NOT add a tab.
- **FR-014**: The open file tabs, their order, the active tab and each cursor line MUST be saved with the workspace layout and restored on open; missing or refused files MUST be skipped.
- **FR-015**: Reading, writing and change detection MUST live in core crates with no GPUI dependency, and MUST NOT run any program; opening reads only the opened file, or its target when it is a symlink (constitution I, III).
- **FR-016**: File content MUST NOT be logged or sent anywhere; only the path and the size may appear in messages (constitution IV).
- **FR-017**: Sizes, colours, spacing and labels MUST come from `corisdev/coris-design` @ `caee77e`; where the design has no value for something this feature needs (the "Changed on disk" notice, refusal messages), the existing banner and message styles of `001` MUST be reused.
- **FR-018**: (card 1) Close items on tabs with unsaved changes MUST go through the Save changes dialog of User Story 2.
- **FR-019**: (card 1) Pinned tabs MUST be kept by Close Others, Close to the Right and Close All, and MUST be saved with the open files.
- **FR-020**: (card 4) Blame MUST be read through `coris_git` with `git2`, off the UI thread, and recomputed after a save or a change of HEAD; `git2` types MUST NOT leave `coris_git`.
- **FR-021**: (card 4) Blame of unsaved buffer lines MUST read "Not committed yet" and MUST NOT shift the blame of other lines.
- **FR-022**: (card 4) Blame MUST be off by default and remembered per workspace.
- **FR-023**: Long lines MUST wrap at the editor's edge when the setting `editor.word_wrap` (bool, default false, layered like `editor.auto_save`) is on. View › Word Wrap (`035-menu-bar`), Alt Z and the palette's "View: Toggle Word Wrap" MUST flip it in the user's settings and rewrap every open buffer (decided by the user, 2026-12-13).
- **FR-024**: While the setting `editor.markdown_preview` (bool, default true, layered like `editor.word_wrap`) is on, a Markdown file (`.md`, `.markdown`) opened from the Explorer, by Open file in Changes, by a link in a preview, or restored with the workspace MUST show rendered (Markdown Preview); opened any other way (search, Go to file, restore) it shows as text, and a search match always shows the text. Cmd Shift V on macOS, Ctrl Shift V elsewhere (as in VS Code, decided by the user 2026-12-21); a focused terminal keeps Ctrl Shift V for Paste (the Keymap page lists the two as a conflict on Linux), the path bar's "Show Source" / "Open Preview" and the palette's "Markdown: Toggle Preview" MUST switch the active Markdown file between the two. The preview renders the buffer, so unsaved edits show. Images MUST load only from local files, relative to the file; remote images (`https://`, `data:` …) MUST NOT be fetched, since the repository is untrusted. A relative link (`docs/ARCHITECTURE.md`, `../a.md#part`) MUST open that file in Coris, a missing one saying so; `http`, `https` and `mailto` links open in the system; anchors and other schemes do nothing. The shortcut changes the active tab only, not the setting. Not in the design (decided by the user, 2026-12-13).
- **FR-025**: Cut with nothing selected MUST cut the whole line of each cursor, line break included, and leave the clipboard alone when there is no text; pasting that line with nothing selected MUST put it above the cursor's line. Each is one undo step (as in VS Code, asked for by the user 2026-12-23).
- **FR-026**: A quote (`"`, `'`, `` ` ``) or an opening bracket (`(`, `[`, `{`) typed over a selection MUST go around it, with its closing one, and keep the same text selected, in every language and with several selections. It replaces the selection when only blanks, or a single quote character, are selected (as in VS Code, asked for by the user 2026-12-23).
- **FR-027**: By default, code MUST be coloured as VS Code does with One Dark Pro Mix, its `vivid` and `bold` settings on (decided by the user, 2026-12-23; other themes and the switches are `016`): its palette, function names bold, parameters italic, brackets in three colours by depth, and in JavaScript and TypeScript every use of a parameter or a constant as its declaration. This needs no language server; what only a server knows (that an imported name is an enum) follows the name's form. A file over 1 MiB has no bracket or usage colours.

### Key Entities

- **Open document**: the path, the loaded text, a mark of the saved text (length and hash), the encoding facts (BOM, line ending, final newline), the disk version it was last in step with, and whether it is changed.
- **Disk version**: modified time and size of the file when last read or written, used to tell a foreign change from the app's own write.
- **Open tab record**: path, order and cursor line, saved in the workspace layout.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A file of 1 MiB opens and shows its first screen in under 300 ms on the reference machine.
- **SC-002**: Typing in a 1 MiB file adds no perceptible lag: the work Coris does per edit (the modified check) takes under 5 ms on a 1 MiB buffer, and by hand the next frame after a key press shows the character.
- **SC-003**: After a save, reading the file gives exactly the buffer text for 100% of a test set that covers LF, CRLF, BOM, no final newline, and a symlink.
- **SC-004**: No test that edits, saves, reloads or closes can lose unsaved text without the user having picked Don't save or turned the confirmation off.
- **SC-005**: Opening a file runs no child process and touches no file other than the opened one and its directory.
- **SC-006**: Compared with `Main.dc.html` @ `caee77e` at 1440×900, the tab strip, path bar and code area match in position, size and colour.

## Assumptions

- `gpui-component`'s code editor (rope buffer, tree-sitter highlighting, line numbers, undo) provides the text view; if a needed behaviour is missing there, the plan records the gap and the smallest wrapper, not a second editor.
- Language support starts with the grammars the `gpui-kit` `tree-sitter` feature already ships (Rust, TOML, JSON, Markdown and the like); languages without a grammar show as plain text.
- The 5 MiB and 8 KiB limits and the 1 second auto save delay are constants.
- Tab labels that collide (two `mod.rs`) get the parent folder added, as the Files tab already does (`unique_names`).
- The settings keys for Auto save and "Confirm before closing unsaved tabs" are defined by `014-settings-general`; until that page is built, this feature reads them from the layered settings with the defaults Auto save off and Confirm on.

## Deviations

| Design | This spec | Why |
|---|---|---|
| Sample tab shows a status letter (M) | Shown | Resolved by `012-main-window-controls` (US3): the letter comes from git status for the open file. |
| Green bar, error lines and inline diagnostics | Green bar and its path bar legend drawn by `012-main-window-controls` (US2); diagnostics by `019-lsp` | Resolved. |
| PROBLEMS panel under the code | Not shown | Needs diagnostics. |
| The "Open" link on the last tool call of the chat | Drawn, does nothing | The sample path is not a real file; it opens files when sessions are real (M3). |
| Path bar ends with the symbol at the cursor ("› refund_order") | Path bar ends with the file name | The symbol comes from the language server; it arrives with the LSP spec. |
| Sample tab "orders.rs" always present | File tabs exist only for open files | The sample file view of `003-main-shell` is removed; with no file open the strip shows Chat and Terminal. |
| One Dark Pro syntax colours | One Dark Pro Mix, vivid and bold (FR-027) | The user asked for the colours of their VS Code. |
| Editor settings per folder | The settings of the workspace's first folder drive Auto save and the confirmation | One buffer set serves all folders; per-folder behaviour would need a mode per document. |
| Cmd/Ctrl Q | Closing the window asks; the app-level quit shortcut is not hooked | The window close hook is where GPUI offers the veto; a quit action arrives with the menu bar. |
