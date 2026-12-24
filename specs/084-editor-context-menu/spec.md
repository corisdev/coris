# Feature Specification: The editor's context menu, with VS Code's names

**Feature Branch**: `feat/084-editor-context-menu` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-23

**Status**: Implemented; the walk by hand in the packaged app and a run on Linux are still to do (quickstart)

**Input**: User description: "A spec for the editor's right-click menu; change the corresponding texts to match VS Code, so they are the same everywhere. Source Definition, Format With… and Dictation are left out."

**Design reference**: `shoaldev/shoal-design` @ `f1d61ac`

**Screens**: none draws this menu. `screens/MenuBar.dc.html` (Go menu) and `screens/SettingsKeymap.dc.html` show some of the names; see Deviations.

**Depends on**: `019-lsp` (definitions, references, the References tab, a mention of lines in the message box), `018-code-editor` (File Blame), `035-menu-bar`, `017-settings-keymap`, `068-editor-commands`. `075-lsp-code-edits` and `077-test-explorer` have added their items; `078-peek-call-hierarchy` adds its own when it is built; this feature does not wait for them.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

Today the menu has Go to Definition, Show Code Actions, Cut, Copy, Paste, Select All and Copy Remote URL + Line. Commands Coris already has, such as finding references, are missing from it, and some commands have other names than in VS Code or are written differently from one place to the next.

This feature gives the menu VS Code's groups and order, adds going to type definitions and implementations, adds three ways to put code in the message box, and gives each command one name.

| Left out | Where it goes |
|---|---|
| Go to Source Definition, Format Document With…, Dictation | Not planned (user's decision; Dictation also `048`) |
| Inline Chat | A spec of its own |
| Quick Fix…, Rename Symbol, Format Document, Format Selection, Refactor… | Built by `075`; their places are fixed here |
| Run Test at Cursor, Run Tests in File | Built by `077`; their places are fixed here |
| Peek ›, Show Call Hierarchy | Built by `078`; their places are fixed here |
| Peek at type definitions and implementations | A later spec, after `078` |
| Source Action… | Not planned, as fixing and organizing imports in `075` |
| Review in the chat group | Not planned; the user adds the code to the chat and asks. `030` reviews the agent's changes |
| Open Changes ›, File History › | A later spec; Source Control and the Timeline tab show both today |
| Open on Remote (Web), Copy As › | Not planned; Copy Remote URL + Line stays |
| Opening the menu with the keyboard | Not now; the editor offers no key for it today |
| Context menus of the Markdown preview, the message box and the terminal | Unchanged; diffs got theirs with `078` |

## Clarifications

### Session 2026-12-23

- Q: Which VS Code items are not wanted? → A: Go to Source Definition, Format Document With… and Dictation. Inline Chat is large and gets its own spec. (User)
- Q: Which texts change? → A: Those of the commands in this menu, to VS Code's names, in every place that shows them. (User) Names in Settings › Keymap are also written in title case, as VS Code writes them and as the menu bar and palette already do; otherwise that page would mix two styles.
- Q: Is it "Go to References" or "Find All References"? → A: "Find All References". In VS Code that name opens the list in the side bar, which is what Coris does; "Go to References" there opens a peek. Shift F12 keeps working, and VS Code's Shift Alt F12 is added.
- Q: `078` planned Shift Alt F12 for Peek References. → A: Find All References takes it, as in VS Code, where Peek References has no default key. `078` is edited with this spec.
- Q: "Select All Occurrences" or "Change All Occurrences"? → A: Both, as VS Code has them: the context menu says "Change All Occurrences", every other place "Select All Occurrences". They are one command. This is the only command with two names.
- Q: Are items that cannot work hidden or disabled? → A: As in VS Code: an item the file's language server cannot answer is hidden; an item that only lacks a selection or a writable file is disabled.
- Q: Does the menu stay the system's own? → A: No. The system menu the editor uses cannot show keys. The menu is drawn by the app, as those of the tabs and the Explorer are. (Found while planning)
- Q: Do names in Settings › Keymap copy the menu bar's words? → A: Only for the commands of this menu. "Go Back" there and "Back" in the Go menu stay, as in VS Code: a menu gives a context the page lacks. (Found while planning)
- Q: Do the chat items send? → A: No. They fill the message box, as "Send to agent" of `019` FR-029, and the user sends.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The commands Coris has, in the menu (Priority: P1)

The developer right-clicks a function name and picks Find All References, without having to know its key.

**Why this priority**: It makes existing features findable, and needs no new ones.

**Independent Test**: With a language server on, right-click a symbol; the menu shows the groups of FR-002 that are built, and each item does what its key or menu-bar entry does.

**Acceptance Scenarios**:

1. **Given** a file with a language server that answers, **When** the user right-clicks a symbol, **Then** the menu shows the items of FR-002 in that order, with a line between groups and each command's current key.
2. **Given** a right-click outside the selection, **When** the menu opens, **Then** the cursor has moved to the place clicked, and the commands act there.
3. **Given** a right-click inside the selection, **When** the menu opens, **Then** the selection is kept.
4. **Given** a symbol, **When** the user picks Find All References, **Then** the References tab lists its uses, as Shift F12 does.
5. **Given** a symbol, **When** the user picks Change All Occurrences, **Then** every occurrence in the file is selected, and typing changes them all.
6. **Given** any file, **When** the user picks Command Palette…, **Then** the palette opens with the commands.
7. **Given** a file with no language server, or one that is off, **When** the menu opens, **Then** the items that need it are absent, and there is no empty group or doubled line.
8. **Given** a read-only file, **When** the menu opens, **Then** Cut and Paste are disabled, and Change All Occurrences too.
9. **Given** the user changed a key in Settings › Keymap, **When** the menu opens, **Then** it shows the new key.

---

### User Story 2 - One name for each command (Priority: P1)

A developer used to VS Code types "find all references" in the palette and finds the command; the same name is in the Go menu, the context menu and Settings › Keymap.

**Why this priority**: It was asked for, and the new menu would otherwise add one more set of names.

**Independent Test**: Compare the names of FR-010 in the four places; they are equal, except where the table says otherwise.

**Acceptance Scenarios**:

1. **Given** the palette, **When** the user types "find all references", **Then** the command is found; typing "go to references" finds it too.
2. **Given** the palette, **When** the user types "change all occurrences", **Then** Select All Occurrences is found.
3. **Given** Settings › Keymap, **When** it shows, **Then** every command name is in title case, and the search finds names in any case.
4. **Given** a `keymap.json` written before this change, **When** Coris starts, **Then** each binding in it still works.

---

### User Story 3 - Type definitions and implementations (Priority: P2)

The developer right-clicks a variable and goes to the type it has, or right-clicks a trait's method and lists the types that implement it.

**Why this priority**: The two most useful questions a language server answers that Coris cannot ask yet.

**Independent Test**: In a test Rust folder, go from a variable to its struct, and list the implementations of a trait with two of them.

**Acceptance Scenarios**:

1. **Given** a variable, **When** the user picks Go to Type Definition, **Then** the file of its type opens at the type, and Go Back returns.
2. **Given** a trait or interface method with one implementation, **When** the user picks Go to Implementations, **Then** it opens at that place.
3. **Given** one with several, **When** the user picks Go to Implementations, **Then** the References tab lists them, as it does for several definitions.
4. **Given** any number of implementations, **When** the user picks Find All Implementations, **Then** the References tab lists them, even when there is one.
5. **Given** a list of implementations, **When** the user refreshes it, or presses F4, **Then** it asks for implementations again, or steps through them, as for references.
6. **Given** a server that does not offer one of these, **When** the menu opens, **Then** that item is absent; from the menu bar or the palette, a notice says the server does not offer it.
7. **Given** no result, **When** the command ends, **Then** the user sees the same kind of notice as for a definition that is not found.

---

### User Story 4 - Put code in the chat (Priority: P2)

The developer selects a function, picks Add Selection to Chat, types a question and sends it.

**Why this priority**: Coris is for working with agents; today the way from code to message is copy and paste, or typing "@".

**Independent Test**: With a session open, add a selection, then a file, then Explain; the message box holds the mentions and the text, and nothing was sent.

**Acceptance Scenarios**:

1. **Given** a selection, **When** the user picks Add Selection to Chat, **Then** the Chat tab shows, its message box ends with a mention of the file and the selected lines, and has the focus.
2. **Given** no selection, **When** the menu opens, **Then** the item is Add File to Chat, and it adds a mention of the whole file.
3. **Given** a selection, **When** the user picks Explain, **Then** the message box gets the mention followed by "Explain this code.".
4. **Given** no selection, **When** the menu opens, **Then** Explain is disabled.
5. **Given** text already in the message box, **When** one of these is picked, **Then** the text stays, and the new part goes at its end.
6. **Given** no session in the Chat tab, **When** one of these is picked, **Then** the New session message box is filled.
7. **Given** any of these, **When** it is picked, **Then** no message is sent and no agent starts because of it.

### Edge Cases

- A file deleted on disk while its tab is open: the mention is added, and sending says the file is no longer there, as for any mention.
- With no session, the New session box has no mentions, only text: the file's path from its folder and the lines are written as "@src/orders.rs:40–43", so the agent can find the file.
- A file with unsaved changes: the mention is made as "@" makes it today. This feature does not save the file.
- A selection that ends at the start of a line does not count that line.
- Several selections: the chat items use the main one.
- The menu is taller than the window: it scrolls.
- The menu is open: arrow keys move in it, Enter picks, Escape closes it and gives the focus back to the text.
- The language server stops while the menu is open: the item picked shows the notice its key would show.
- The file is shown in two groups: the commands act in the one clicked.
- A file outside the workspace folders, opened by going to a definition: it is read-only, and the menu follows scenario 8 of User Story 1.
- The user moves to another tab before implementations arrive: the rules of `019` for a late answer apply.

## Requirements *(mandatory)*

### Functional Requirements

**The menu**

- **FR-001**: A right-click in the editor of a file tab MUST open the menu of FR-002, after moving the cursor to the place clicked unless that is inside the selection.
- **FR-002**: The items MUST be in this order, with a line between groups. An item marked with a spec MUST NOT show until that spec is built, not even disabled.

| Group | Items |
|---|---|
| Go to | Go to Definition, Go to Type Definition, Go to Implementations, Peek › (`078`) |
| Find | Find All References, Find All Implementations, Show Call Hierarchy (`078`) |
| Chat | Add File to Chat or Add Selection to Chat, Explain |
| Change | Quick Fix… (`075`), Rename Symbol (`075`), Change All Occurrences, Format Document (`075`), Format Selection (`075`), Refactor… (`075`) |
| Git | Toggle File Blame, Copy Remote URL + Line |
| Clipboard | Cut, Copy, Paste, Select All |
| Tests | Run Test at Cursor (`077`), Run Tests in File (`077`) |
| Palette | Command Palette… |

- **FR-003**: "Show Code Actions" MUST leave the menu; `075` brings Quick Fix… in its place.
- **FR-004**: Items in Go to and Find MUST be hidden when the file has no running language server or its server does not offer them. A group with no items MUST NOT leave a line behind.
- **FR-005**: Cut and Copy without a selection, Paste with nothing to paste, and items that change a read-only file MUST be disabled, or keep what they do today where the editor already gives them a meaning.
- **FR-006**: The Git group MUST be hidden for a file outside a git repository. Toggle File Blame acts for the workspace, as today.
- **FR-007**: Each item MUST run the same command as its key, its menu-bar entry and its palette entry, and MUST show the key the command has now.
- **FR-008**: The menu MUST be drawn in the style of the app's other menus, work with the arrow keys, Enter and Escape, and stay inside the window. Opening it MUST NOT wait for the language server, git or the disk.

**Names**

- **FR-009**: A command of this menu MUST have one name in the context menu, the menu bar, the palette and Settings › Keymap. Allowed differences: "…" at the end, the palette's group before the name, a menu-bar toggle (and the palette entry made from it) without "Toggle", "Show All Commands" for Command Palette… as in VS Code, and FR-010's second name for Select All Occurrences.
- **FR-010**: These names MUST be used:

| Today | New | Where |
|---|---|---|
| Go to References; Go to references | Find All References | Go menu, palette, Keymap, context menu |
| Select All Occurrences; Select all occurrences | Change All Occurrences | Context menu |
| | Select All Occurrences | Selection menu, palette, Keymap |
| Go to definition | Go to Definition | Keymap |
| (new) | Go to Type Definition, Go to Implementations | Go menu, palette, Keymap, context menu |
| (new) | Find All Implementations, Add File to Chat, Add Selection to Chat, Explain | Palette, Keymap, context menu |
| Toggle File Blame | Unchanged, and added to Keymap | Context menu, Keymap |
| File Blame | Unchanged | View menu, palette |

- **FR-011**: All other names in Settings › Keymap MUST be written in title case, with their words unchanged. Group headings and other text of the page do not change.
- **FR-012**: The palette MUST also find Find All References by "Go to References", Select All Occurrences by "Change All Occurrences", and File Blame by "Toggle File Blame".
- **FR-013**: The names stored in `keymap.json` for existing commands MUST NOT change.
- **FR-014**: `075`, `077` and `078` MUST use the names and places of FR-002 when they are built.

**Going to types and implementations**

- **FR-015**: Go to Type Definition and Go to Implementations MUST follow the rules of Go to Definition in `019`: one place opens, several are listed in the References tab, and the jump is recorded for Go Back.
- **FR-016**: Find All Implementations MUST always list in the References tab. The tab MUST say that it lists implementations, and otherwise work as for references: grouping by file, refresh, F4, late answers.
- **FR-017**: These commands MUST NOT start a server, turn one on or trust a folder (constitution III).

**Chat**

- **FR-018**: Add File to Chat, Add Selection to Chat and Explain MUST only fill the message box chosen by the rule of `019` FR-029, at the end of what it holds, and MUST NOT send or start an agent.
- **FR-019**: They MUST add a mention, not a copy of the code, so the message stays small.

**Design of the change**

- **FR-020**: Which items show, their order and whether they are enabled MUST be decided in a core crate and tested without a window; protocol types MUST NOT leave `coris_lsp` (constitution I, II, V).
- **FR-021**: A test MUST fail when a command's name differs between the four places beyond what FR-009 allows.
- **FR-022**: Window tests MUST cover the right-click inside and outside a selection, a file without a server, a read-only file, one and several implementations, and the three chat items with text already in the box and with no session.
- **FR-023**: The same change MUST update `019`, `035`, `017`, `057`, `068` and `docs/ARCHITECTURE.md` where they name these commands or this menu.

### Shortcuts

| Command | Linux | macOS | Menu bar |
|---|---|---|---|
| Go to Type Definition | none | none | Go, after Go to Definition |
| Go to Implementations | Ctrl F12 | ⌘ F12 | Go, after Go to Type Definition |
| Find All References | Shift F12 (as today), Shift Alt F12 | ⇧ F12 (as today), ⇧ ⌥ F12 | Go, in the place of Go to References |
| Find All Implementations | none | none | none |
| Select All Occurrences | Ctrl Shift L (as today), Ctrl F2 | ⇧ ⌘ L (as today), ⌘ F2 | Selection, as today |
| Add File to Chat, Add Selection to Chat, Explain | none | none | none |

Where a command has two keys, menus show the one it has today. The new keys act when a file has the focus.

### Key Entities

- **Menu item**: a command, its name in this menu, its group, and whether it shows and is enabled for the file and place clicked.
- **Command name**: the one name of a command, and the other words the palette finds it by.
- **List in the References tab**: as in `019`, with a third kind beside references and definitions: implementations.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| The editor's context menu | Not drawn | FR-002, drawn by the app like its other menus | Asked for by the user, after VS Code |
| Go menu in `MenuBar.dc.html` | "Go to References" | "Find All References" | VS Code's name for what it does |
| Go menu in `MenuBar.dc.html` | Peek References on Shift Alt F12 | No key | VS Code gives that key to Find All References |
| Go menu in `MenuBar.dc.html` | No type definition or implementations | Two more items after Go to Definition | User Story 3 |
| Names in `SettingsKeymap.dc.html` | Sentence case | Title case | One name everywhere |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: The menu shows within 100 ms of the right-click, also while a language server is busy.
- **SC-003**: Every command of FR-010 has the same name in all the places listed for it, checked by a test.
- **SC-004**: In a test Rust folder, the type definition and the implementations found for a fixed set of symbols are all correct.
- **SC-005**: From a selection to a message ready for a question takes two clicks, and no message is sent in any test of User Story 4.
- **SC-006**: Every key binding that worked before the change works after it.

## Assumptions

- Cut, Copy, Paste and Select All keep the behavior they have in the editor today.
- VS Code's names are those of its English version; Coris has no other language.
- "Toggle File Blame" and "Copy Remote URL + Line" have no counterpart in VS Code itself, so they keep their names.
- User Stories 1 and 2 can ship together first; 3 and 4 depend only on the menu.
