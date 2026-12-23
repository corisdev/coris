# Feature Specification: Terminal links, find and split

**Feature Branch**: `feat/071-terminal-links-find-split` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: "Open file paths (src/a.rs:42:5) and URLs from the terminal, find in the terminal, split a terminal side by side, and make the Terminal menu items that are still disabled work"

**Design reference**: `corisdev/coris-design` @ `02430e5`. The menu and its labels are already built by `035-menu-bar`. The design draws no terminal links, find bar or split; the Deviations section says what they follow instead.

**Screens**: `screens/MenuBar.dc.html` (Terminal), `screens/Main.dc.html` (Terminal tab)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-22

Choices made while writing this spec; each can still be changed before the plan.

- Q: Does a plain click open a link? → A: No, ⌘-click on macOS and Ctrl-click on Linux, as in VS Code. A plain click keeps selecting text.
- Q: And in a program that reads the mouse, such as an agent's CLI? → A: The same click on a link opens it and is not sent to the program. Every other click still goes to the program (`020` US4.3).
- Q: Which key finds in the terminal on Linux? → A: Ctrl Shift F. Ctrl F belongs to the shell and to programs such as vim, and `020` FR-005 leaves Ctrl letters to them. macOS uses ⌘ F.
- Q: How does a split show in the bar? → A: The terminals of a split are chips joined into one group. A group is shown as a whole.
- Q: Where does Run Selected Text go when an agent's CLI or a server runs in the terminal? → A: To a new terminal. It is only typed into a terminal whose shell is at its prompt, so it never becomes a message to an agent.

## Scope

| Built here | Left out |
|---|---|
| Links to files, folders and web addresses | Links to symbols, issue numbers or commits |
| Find in one terminal's text | Find across terminals |
| Split side by side | Split top and bottom; moving a terminal into an editor group (`011`) |
| Split Terminal, New Terminal in Folder ›, Run Selected Text, Run Active File, Clear, Kill Terminal of the Terminal menu | The task items (`033`, built) |
| | Marks on commands, a terminal settings page, terminals kept after a restart (`020`) |

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open what the output names (Priority: P1)

A build, a test or an agent's CLI prints `src/orders.rs:42:5`. The developer opens that place in the editor with one click instead of finding the file by hand.

**Why this priority**: Output names files all the time, and going from an error to its line is the most frequent step between the terminal and the editor.

**Independent Test**: In a folder with `src/orders.rs`, run `echo src/orders.rs:42:5`. Hold ⌘ or Ctrl over it: it is underlined. Click: the file opens with the cursor on line 42, column 5.

**Acceptance Scenarios**:

1. **Given** output that names an existing file, **When** the user holds ⌘ (macOS) or Ctrl (Linux) with the pointer on it, **Then** the name and its position are underlined, the pointer is a hand, and a tooltip shows what will open. Without the key nothing changes.
2. **Given** that link, **When** the user clicks with the key held, **Then** the file opens in a tab with the cursor at the line and column, in the middle of the view, and the editor has the focus.
3. **Given** the forms `path`, `path:42`, `path:42:5`, `path(42,5)`, `path#L42` and `"path", line 42`, **When** one is printed, **Then** it is one link to that place. Quotes, brackets and a full stop or comma around it are not part of it.
4. **Given** a relative path, **When** it is looked up, **Then** Coris tries the folder the shell is in now, when the system tells it, then the folder the terminal started in, then each workspace folder. The first that has the file wins. A leading `a/` or `b/`, as git prints in a diff, is dropped when nothing has that name. `~/` is the home folder.
5. **Given** a name for which no file exists, **When** the key is held over it, **Then** it is not a link. Nor is a single word that only names a folder: "test" in "test result: ok" is not one, `test/` is.
6. **Given** a folder inside the workspace, **When** its link is clicked, **Then** the Explorer shows it selected. A folder outside the workspace is not a link.
7. **Given** an `http://` or `https://` address, **When** it is clicked with the key held, **Then** it opens in the system's browser.
8. **Given** a program that marks text as a link itself, **When** the key is held over it, **Then** the tooltip shows the real target, not the text. A web address or an existing file opens as above; any other target is not a link.
9. **Given** a link broken over two or more rows because the terminal is narrow, **When** the key is held over any part, **Then** all of it is underlined and opens as one. Rows that the program itself ended are joined only when it marks them as one link.
10. **Given** a right-click on a link, **When** the menu of `067` opens, **Then** it starts with Open Link and Copy Link. Copy Link copies the address, or the full path with its position.

---

### User Story 2 - Find in the output (Priority: P1)

A developer looks for "error" in thousands of lines of log.

**Why this priority**: Logs are long, and today the only way is to scroll through them.

**Independent Test**: Run `seq 1 5000`, press ⌘ F or Ctrl Shift F, type 1234: the match is shown and the counter reads "1 of 1". Escape returns to the prompt.

**Acceptance Scenarios**:

1. **Given** a terminal with the focus, **When** the user presses the Find key or picks Edit › Find, **Then** a find bar opens at the top right of that terminal with its field focused, filled with the selected text if it is on one line.
2. **Given** text in the field, **When** it changes, **Then** every match in the screen and the scrollback is highlighted, the one nearest the bottom is current and in view, and the counter reads "K of N", or "No results".
3. **Given** matches, **When** the user presses Enter or the up arrow button, **Then** the match above becomes current; Shift Enter or the down arrow button goes to the one below. Both wrap.
4. **Given** the bar, **When** the user turns on Match Case, Match Whole Word or Use Regular Expression, **Then** the matches follow. A pattern that is not valid shows its error in the bar and no matches.
5. **Given** new output while the bar is open, **When** it arrives, **Then** the counter follows, the current match stays the current one, and the view does not move.
6. **Given** the bar, **When** the user presses Escape or its close button, **Then** it closes, the highlights go, the last match stays selected, and the terminal has the focus.
7. **Given** text wrapped over two rows, **When** it is searched, **Then** it matches as the one line it was printed as.
8. **Given** the bar is open, **When** the user types in it, **Then** nothing is sent to the program.

---

### User Story 3 - Two terminals side by side (Priority: P2)

A developer watches a server in one half and runs commands in the other.

**Why this priority**: Chips already let several terminals run; seeing two at once is the next need, and the first two stories stand without it.

**Independent Test**: Press Ctrl Shift 5: a second shell opens on the right in the same folder. Type in each; close one, and the other takes the whole width.

**Acceptance Scenarios**:

1. **Given** a terminal, **When** the user runs Split Terminal from its key, the menu, the palette or the right-click menu, **Then** a new shell opens to its right, in the folder the first is in now when the system tells it, else where it started. The two share the first one's width equally, other terminals of the split keep theirs, and the new one has the focus.
2. **Given** a split, **When** it shows, **Then** a line divides the terminals, and only the one with the focus has a solid cursor. Clicking a terminal, or the Focus Previous and Next Terminal keys, moves the focus.
3. **Given** the dividing line, **When** the user drags it, **Then** the widths follow and each program is told its new size (`020` FR-006). A double click makes them equal.
4. **Given** the bar, **When** a split exists, **Then** its chips are joined in one group in their order from left to right. Clicking a chip shows the group and focuses that terminal; its close mark closes only that one.
5. **Given** a split, **When** one of its terminals closes or its shell exits, **Then** the others take its room and the one beside it has the focus.
6. **Given** a terminal that runs an agent's CLI, a task or a Run command, **When** it is split, **Then** the new one is a plain shell and the first is not disturbed.
7. **Given** a session selected whose terminal is in a split, **When** the Terminal tab opens (`012` US1), **Then** the whole group shows with that terminal focused. A shell opened by a split belongs to the same session as the terminal it was split from.
8. **Given** a split of four terminals, or a terminal too narrow to give each half 20 columns, **When** the menu opens, **Then** Split Terminal is disabled.

---

### User Story 4 - The Terminal menu (Priority: P2)

A developer uses the menu or the palette for what a terminal can do.

**Why this priority**: Most of these actions exist behind a button; the menu shows them disabled, which reads as broken.

**Independent Test**: With a terminal open, no item of the Terminal menu is disabled for want of a feature. Run Selected Text with `echo hi` selected in a file prints "hi" in the terminal.

**Acceptance Scenarios**:

1. **Given** a workspace, **When** the user opens New Terminal in Folder ›, **Then** it lists the workspace's folders, and picking one opens a terminal that starts there. The palette's command opens a picker with the same list.
2. **Given** a terminal, **When** the user runs Clear, **Then** the active one is cleared as its own key does (`067`).
3. **Given** a terminal, **When** the user runs Kill Terminal, **Then** the active one closes as its close mark does, asking first when a program runs (`020` FR-009).
4. **Given** a file with a selection, **When** the user runs Run Selected Text, **Then** the Terminal tab shows, the text is typed into the active terminal and run, and the terminal has the focus. With no selection the line of the cursor is run.
5. **Given** that the active terminal is not at its shell's prompt, or there is none, **When** Run Selected Text or Run Active File runs, **Then** a new terminal is opened for it.
6. **Given** a file that the system may execute, such as a script, **When** the user runs Run Active File, **Then** it is saved if it has changes and run by its full path in the terminal. For any other file the item is disabled.
7. **Given** a file in a folder that is not trusted, **When** the user runs Run Active File, **Then** Coris asks for trust as a task does (`033` FR-007), and nothing runs if the user refuses. A file in no workspace folder is asked about each time and no trust is saved, unless a folder above it is trusted.

### Edge Cases

- **Full-screen program**: links work on what the screen shows. Find looks at that screen only, since such a program keeps no scrollback.
- **The output changes under the pointer**: the underline goes when the text does; a click opens only what is underlined then.
- **A file deleted between the underline and the click**: a message names it; nothing else happens.
- **A line past the end of the file**: the cursor goes to the last line.
- **A file the editor refuses** (binary, over 5 MiB): the usual message shows (`018` FR-013). An image opens as an image (`050`).
- **A file outside the workspace**: it opens as `coris <file>` opens it (`058`); the workspace's folders do not change.
- **An address with user name and password**: it opens in the browser as printed; it is not logged or stored.
- **An address in brackets or at the end of a sentence**: a closing bracket belongs to it only when the opening one does too.
- **Clear while the find bar is open**: the counter reads "No results" and the bar stays.
- **More than 10,000 matches**: the counter reads "10,000+", as in Search (`010`).
- **A terminal whose program has ended** (`020` US5.2): links and find still work; Run Selected Text uses a new terminal.
- **A session's terminal in a session split** (`011` US1): links and find work there; Split Terminal is disabled, since that pane shows one session.
- **Several lines selected for Run Selected Text**: they are sent as one paste, then Enter, so the shell shows them together when it supports that.
- **Window made narrower with a split open**: the terminals shrink together; none closes.
- **Quitting with a split**: the question of `020` counts each terminal by itself.

## Requirements *(mandatory)*

### Functional Requirements

**Links**

- **FR-001**: Coris MUST recognise the links of User Story 1 in the screen and the scrollback, including text a program marks as a link and links that wrap.
- **FR-002**: Terminal output is untrusted: Coris MUST open a link only on the user's click or menu choice, MUST open only `http` and `https` addresses and existing files and folders, and MUST show the real target before the click (constitution III).
- **FR-003**: A file link MUST open the file in the editor. It MUST NOT run the file, open it in another program or trust its folder.
- **FR-004**: Coris MUST look at the disk for a link only when the user points at it with the key held or right-clicks it, never while output arrives, and the look-up MUST NOT block the window.
- **FR-005**: A click that opens a link MUST NOT reach the program or change the selection; any other click MUST act as before.

**Find**

- **FR-006**: The find bar MUST offer the text, Match Case, Match Whole Word, Use Regular Expression, the counter, previous, next and close, each with a tooltip and a name for screen readers. Each terminal has its own bar.
- **FR-007**: Find MUST cover the whole scrollback and MUST NOT block typing or output, also while a program floods it.
- **FR-008**: Edit › Find MUST act on the terminal when it has the focus, and on the editor as before otherwise.

**Split**

- **FR-009**: A group MUST hold one to four terminals side by side. Every terminal keeps its own program, scrollback, selection, find bar and session.
- **FR-010**: Groups MUST NOT be saved: terminals are not restored (`020` FR-016).

**Menu and keys**

- **FR-011**: The items of Scope MUST run the same action from the menu, the palette and the key, be enabled exactly when they can act, and be disabled, never hidden, otherwise (`035` FR-007).
- **FR-012**: The commands with a key MUST be listed in Settings › Keymap (`017`). Outside the keys of the Shortcuts table, every key a program gets today MUST still reach it (`020` FR-005).
- **FR-013**: Run Selected Text and Run Active File MUST NOT send anything to a program other than the shell at its prompt. Every control character in the text but Tab and line breaks MUST be removed.

**All**

- **FR-014**: Recognising links, searching the text and the rules of groups (order, focus after a close, the limit) MUST live in core crates without GPUI, with unit tests; the terminal library's types MUST NOT appear in their public API (constitution I, II, V).
- **FR-015**: Links, searches and text sent to a terminal MUST NOT be logged or sent anywhere (constitution IV).
- **FR-016**: Window tests MUST cover each story: a link opened at its line with and without a program that reads the mouse, a target that is refused, find with new output, a split that is closed from either side, and each menu item's enabled state.
- **FR-017**: The same change MUST update `020`, `011` and `035`, which name these parts as left out, and `docs/ARCHITECTURE.md` where it describes the terminal.

### Shortcuts

| Command | Linux | macOS |
|---|---|---|
| Open a link | Ctrl-click | ⌘-click |
| Find | Ctrl Shift F | ⌘ F |
| Previous match, next match (in the bar) | Enter, Shift Enter | Enter, Shift Enter |
| Split Terminal | Ctrl Shift 5 | ⌃ ⇧ 5 |
| Focus Previous, Next Terminal (only in a split) | Alt ←, Alt → | ⌥ ⌘ ←, ⌥ ⌘ → |

These act only while a terminal has the focus. The other commands have no default key.

### Key Entities

- **Link**: a stretch of terminal text, which may span rows, and its target: a web address, or a file or folder with an optional line and column.
- **Search**: a terminal's search text and options, its matches and the current one.
- **Terminal group**: one to four terminals shown together, their order, their widths and which one has the focus.

## Deviations from the design

| Area | Design | This spec | Why |
|---|---|---|---|
| Links | Not drawn | Underline and tooltip on ⌘ or Ctrl hover | VS Code's behaviour |
| Find bar | Not drawn | The editor's find bar, at the top right of the terminal | One look for find |
| Split | Not drawn | A `border` line between terminals; joined chips | The parts the bar already has |
| Right-click menu | Not drawn | Open Link, Copy Link and Split Terminal join the menu of `067` | One place for what the pointer is on |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: In a test set of real output from cargo, rustc, tsc, eslint, pytest, go, gcc, grep -n and git diff, every position printed with a file that exists on disk opens at the right line, and nothing but names of existing files and web addresses is a link. (The `42:5` rows under a file's name in eslint's default format name no file.)
- **SC-003**: A link is underlined within 100 ms of pointing at it with the key held.
- **SC-004**: With 10,000 full lines, matches show within 200 ms of the last key typed; while a program writes 100 MB, `020` SC-004 still holds with the find bar open.
- **SC-005**: From a failing test's output to its line in the editor takes one click.
- **SC-006**: No test target other than an `http` or `https` address or an existing file or folder is ever opened.

## Assumptions

- The terminal library keeps the links programs mark (checked in the source of `alacritty_terminal` 0.26.0, the version pinned). Its own search is not used: it has no whole words beyond ASCII and its own rule for case (plan, R6). Recognising paths and plain addresses is new work.
- Whether the system can tell the folder a shell is in differs between Linux and macOS, and `unsafe` code is forbidden. If the plan finds no safe way on one of them, the start folder is used there, as scenario 1.4 allows.
- Ctrl Shift F in a focused terminal goes to the program today, so taking it for Find removes no Coris shortcut.
- Alt ← and Alt → are taken from the program only while a split shows, as VS Code does.
- This spec does not depend on `068`; opening a file at a line exists already.
- The stories can ship one at a time, in order.
