# Tasks: Terminal links, find and split (071)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R0–R13),
[data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md),
[contracts/commands.md](./contracts/commands.md), [quickstart.md](./quickstart.md)

**Tests**: required by FR-014, FR-016 and the constitution. A core task includes its unit tests.
Each story ends with its window tests, which also cover the enabled state of the story's items.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and
nothing unfinished needed.

## Phase 1: Setup

- [x] T001 Work on branch `feat/071-terminal-links-find-split` (CONTRIBUTING.md) and check that `cargo test -p coris_terminal -p coris_workspace -p coris_ui` passes before any change in `crates/`
- [x] T002 [P] Write the seven points at the end of `research.md` into `specs/071-terminal-links-find-split/spec.md`: US1.5, US1.9, US3.1, US4.7, the Assumption about the library's search, SC-002 and FR-013

## Phase 2: Foundational (blocks US1 and US2; T004 also blocks US3)

- [x] T003 Create `crates/coris_terminal/src/text.rs` (R1): printed lines of the grid with wrapped rows joined, a byte range back to cells as `data-model.md` `Span.row` and `Span.cols`, the line at a cell, the lines in view, and the limit of 1,000 rows past the view. Unit tests: a line over three rows, wide characters and their spacers, combining marks, trailing blanks, a scrolled view, the full-screen program's screen, a line longer than the limit
- [x] T004 [P] In `crates/coris_ui/src/terminal_view.rs`, put the grid with its `Terminal` key context, mouse and key handlers inside an outer element that can hold something beside it (R8), and make `TerminalPane` an `EventEmitter` of `data-model.md` `PaneEvent`; `open_terminal_tab` in `crates/coris_ui/src/terminals.rs` subscribes. The tests of both files pass unchanged

**Checkpoint**: nothing changes for the user; all tests pass.

## Phase 3: User Story 1 — Open what the output names (P1) 🎯 MVP

**Goal**: files, folders and addresses in the output open with ⌘-click or Ctrl-click.

**Independent test**: `echo src/orders.rs:42:5`, hold ⌘ or Ctrl over it, click: the file opens at line
42, column 5.

- [x] T005 [US1] `regex.workspace` in `crates/coris_terminal/Cargo.toml`, and `crates/coris_terminal/src/links.rs` with recognition (R2, the table of `contracts/core-api.md`): `Terminal::link_candidates`, `data-model.md` `Candidate.spans`, `Candidate.text`, `Candidate.names` and `Named`, and the checks of addresses (R3). Unit tests: every row of the table, the pointer on each side of a link's ends, a wrapped link, marked links over several rows, `ftp:`, `javascript:` and `vscode:` targets, control and turning characters, an address over 2,000 characters
- [x] T006 [US1] `resolve`, `folder_of`, `LinkTarget::label` and `LinkTarget::still_there` in `crates/coris_terminal/src/links.rs` (R3, R4), with `data-model.md` `Places.now`, `Places.start`, `Places.folders`, `Places.home`, `Link.candidate`, `Link.target` and `LinkTarget`. Unit tests in a temporary folder: order of places, `a/` and `b/` dropped only in a second round, `~/`, `..`, a bare word for a file and for a folder, a folder outside the workspace, a device, a named pipe, a symbolic link to the workspace, a `file://` target with another host, `%20` and `#L42`; `folder_of` after a `cd` in `crates/coris_terminal/tests/pty.rs`
- [x] T007 [P] [US1] SC-002: output of cargo, rustc, tsc, eslint, pytest, go, gcc, `grep -n` and `git diff` in `crates/coris_terminal/tests/links/`, each with its expected links, and `crates/coris_terminal/tests/links.rs`, which prints it into a terminal, creates the files it names and checks every cell. Record it from the real programs; for one that cannot be run here (tsc and pytest are not installed on the development Mac) say in the file where the sample comes from
- [x] T008 [P] [US1] Hover in `crates/coris_ui/src/terminal_view.rs` (R5): `data-model.md` `TerminalPane.link` and its states, candidates on a pointer move with the key held, the look-up on the background executor with older ones void, the text compared again each frame, a new one for changed text only after 100 ms without change, underline, hand and tooltip; the key change heard at the root in `crates/coris_ui/src/lib.rs` and passed to the pane under the pointer
- [x] T009 [US1] Press and release on an underlined link in `crates/coris_ui/src/terminal_view.rs`, before the program and the selection (FR-005), emitting `PaneEvent::Open`; create `crates/coris_ui/src/terminal_commands.rs` with `Shell::open_link`: `still_there` or a toast that names the file, `open_file_at` then `jump_to`, the Explorer shown with `reveal`, `open_url`
- [x] T010 [US1] Open Link, Copy Link and a line at the top of the right-click menu in `crates/coris_ui/src/terminal_view.rs`; the menu opens with the answer of the look-up or after 100 ms without it (R5)
- [x] T011 [US1] Window tests in `crates/coris_ui/src/terminal_commands.rs` for US1.1, 1.2, 1.6–1.8 and 1.10: a plain click, the key pressed without moving the pointer also in a terminal without focus, a program that reads the mouse receiving no byte for the link and every byte elsewhere, no selection made, the text changing under the pointer, a file deleted before the click, a line past the end, a file outside the workspace, a binary, a file over 5 MiB, an image opening as an image, no look-up without the key nor while output runs past a still pointer (FR-004, by counting look-ups), a marked link with a refused target, scrolled back

**Checkpoint**: US1 works alone and can ship.

## Phase 4: User Story 2 — Find in the output (P1)

**Goal**: a find bar over one terminal's whole text.

**Independent test**: `seq 1 5000`, the Find key, 1234: "1 of 1"; Escape returns to the prompt.

- [x] T012 [US2] Create `crates/coris_terminal/src/find.rs` (R6, R7): `Finder` with `count` and `step`, `data-model.md` `Found.total` and `Found.current`, `Step`; `Terminal::screen_with` takes the matcher and fills `data-model.md` `Screen.matches` in `crates/coris_terminal/src/screen.rs`. Unit tests: wrapping both ways, a match over two rows, no match, the user's own selection as the start, `from` when the selection is gone, over 10,000 matches, the full-screen program's screen, after a clear, after a change of width
- [x] T013 [US2] `Terminal::hold_view` in `crates/coris_terminal/src/lib.rs`, kept by the reader in `crates/coris_terminal/src/process.rs` (R7). Unit tests with an empty, a partly full and a full history: the match, its number and the first row stay; typing goes to the bottom; off, the view follows
- [x] T014 [US2] Create `crates/coris_ui/src/terminal_find.rs`: the bar of `contracts/commands.md` in the key context `TerminalFind` (R8), with `data-model.md` `FindBar.query`, `FindBar.matcher`, `FindBar.found`, `FindBar.counting` and `FindBar.stale`, the counter texts, the first query from the selection with `coris_project::search::seed`, counts on the background executor at least 100 ms apart, tooltips and labels
- [x] T015 [US2] `data-model.md` `TerminalPane.find` in `crates/coris_ui/src/terminal_view.rs`: the bar at the top right, match highlights under the text with `MATCH_HIGHLIGHT`, output asking for a new count, `hold_view` while there is a current match, closing with the selection kept and the focus back
- [x] T016 [US2] The action `terminal::Find` (R8) and `input::Search`, both handled by the grid and the bar; `cmd-f` or `ctrl-shift-f` for `terminal::Find` in `TerminalFind > Input`, then in `Terminal`, bound after `searching::init` from `crates/coris_ui/src/lib.rs`; `ctrl-shift-f` out of `KEYS_FOR_PROGRAMS` in `crates/coris_ui/src/terminals.rs`; the Keymap entry of `terminal::Find` in `crates/coris_ui/src/keymap_view.rs`, with `BASE_CONFLICTS` unchanged (FR-008, FR-012)
- [x] T017 [US2] Window tests in `crates/coris_ui/src/terminal_find.rs` for US2.1–2.8: options and an invalid pattern, output while the bar is open, Clear with the bar open, the Find key in the bar not opening Search, typing, paste, copy, Tab and Enter in the bar sending nothing to the program, Escape, two terminals with a bar each, Edit › Find in an editor as before, also after `terminal::Find` was rebound, a program that has ended

**Checkpoint**: US1 and US2 work.

## Phase 5: User Story 3 — Two terminals side by side (P2)

**Goal**: up to four terminals in one group.

**Independent test**: Ctrl Shift 5 opens a second shell on the right in the same folder; close one, and
the other takes the whole width.

- [x] T018 [US3] Create `crates/coris_terminal/src/groups.rs` (R9, `contracts/core-api.md`) with `data-model.md` `TerminalGroups.groups`, `Group.ids` and `Group.shares`. Unit tests: halves of the source's share, order, the limit of four, too few columns, focus after closing the first, a middle and the last one, the freed share, dragging against the least width, evening out, neighbours that wrap
- [x] T019 [US3] `data-model.md` `TerminalList.groups` in `crates/coris_ui/src/terminals.rs`: kept in step by opening, `remove_terminal` and the place that replaces a tab in `crates/coris_ui/src/agent_sessions.rs`; `tabs` in the order of the groups; the focus after a close from `TerminalGroups::close`, else the previous chip as today
- [x] T020 [US3] `Shell::split_terminal` in `crates/coris_ui/src/terminals.rs`: a plain shell in `folder_of` the active one, else its start folder, `opened_for` the session of its source, moved next to it, the Terminal tab shown and the new one focused; `can_split_terminal` with the 20 columns counted with the padding, and off while the session split is in front
- [x] T021 [US3] In `terminals::render` of `crates/coris_ui/src/terminals.rs`, the panes of the active group side by side with dividers that drag and even out on a double click, `TerminalSplit` as key context with two or more, a click in a pane making it the active one, and joined chips
- [x] T022 [US3] Split Terminal in the menu, its keys `ctrl-%` then `ctrl-shift-5` (R10), Focus Previous and Next Terminal, with their two commands in `COMMANDS` of `crates/coris_ui/src/palette.rs`, and the right-click item (`PaneEvent::Split`), in `crates/coris_ui/src/terminal_commands.rs` with `terminal_handlers` called from `menu_handlers` in `crates/coris_ui/src/menus.rs`; the Keymap entries and the When phrase of `TerminalSplit` in `crates/coris_ui/src/keymap_view.rs`; its owner in `crates/coris_workspace/src/menu.rs`
- [x] T023 [US3] Window tests in `crates/coris_ui/src/terminals.rs` for US3.1–3.8: a close and an exit from either side, each program told its size after a drag and after the window narrows, one solid cursor, Alt ← reaching a program alone in its group, splitting a task's terminal and an agent's CLI, a session's group shown again, disabled at four, when too narrow and in a session split, quitting counting each terminal, the saved layout the same with and without a split (FR-010)

**Checkpoint**: US1 to US3 work.

## Phase 6: User Story 4 — The Terminal menu (P2)

**Goal**: no item of the Terminal menu is disabled for want of a feature.

**Independent test**: select `echo hi` in a file, Run Selected Text: the terminal prints "hi".

- [x] T024 [P] [US4] `Source::TerminalFolders` (`data-model.md`, "Changes to existing types") and the owner of the other five items in `crates/coris_workspace/src/menu.rs`, with its tests
- [x] T025 [P] [US4] `command_bytes` and `quote_path` in `crates/coris_terminal/src/input.rs`, and `is_executable` public in `crates/coris_terminal/src/shell.rs` (R12). Unit tests: several lines, line breaks at the end, control characters with and without bracketed paste, a paste marker inside the text, blank text, a quote and a line break in a path
- [x] T026 [US4] `data-model.md` `SpawnCommand.shell`, `Terminal::at_prompt` and `Terminal::run` in `crates/coris_terminal/src/lib.rs` (R12), the flag set where `crates/coris_ui/src/terminals.rs` opens a plain shell and for `CliLaunch::Shell` in `crates/coris_ui/src/agent_sessions.rs`, whose other `SpawnCommand`s leave it off. Tests in `crates/coris_terminal/tests/pty.rs`: a shell at its prompt, one that runs `sleep`, one after `exec cat`, a task's `-c`, a program started directly, a full-screen program, an ended shell
- [x] T027 [US4] New Terminal in Folder ›: `NewTerminalInFolder { index }` and its submenu in `crates/coris_ui/src/menus.rs`, calling `new_terminal_in`; the command per folder and "Terminal: New Terminal in Folder" in `crates/coris_ui/src/palette.rs` (R11)
- [x] T028 [US4] Clear and Kill Terminal in `crates/coris_ui/src/terminal_commands.rs`, on the same code as the Clear key and the close mark
- [x] T029 [US4] Run Selected Text in `crates/coris_ui/src/terminal_commands.rs`: the active selection or the cursor's line, the active terminal if `at_prompt`, else a new one that gets the text when its shell asks for bracketed paste or after one second, only if `at_prompt` holds right then, and after five seconds not at all, with a toast (R12)
- [x] T030 [US4] Move the trust question of `run_task` in `crates/coris_ui/src/tasking.rs` into one function used by both; add the dialog "Trust <folder> and run <file>?" and the one that asks about a file outside the workspace and saves nothing to `crates/coris_ui/src/dialog.rs`; Run Active File in `crates/coris_ui/src/terminal_commands.rs`: trust, save, then the quoted path (R13)
- [x] T031 [US4] The handlers of the five items in `crates/coris_ui/src/terminal_commands.rs`, each only while its item can act (`contracts/commands.md`), and their Keymap entries in `crates/coris_ui/src/keymap_view.rs`
- [x] T032 [US4] Window tests in `crates/coris_ui/src/terminal_commands.rs` for US4.1–4.7: a terminal with a program or a CLI receiving nothing and a new one opened, a new shell whose start-up runs `exec cat` receiving nothing and the toast shown, several lines, a blank line, a rendered Markdown file; trust refused, given, inherited from a parent, a worktree of a session, a file outside the workspace asked about twice; a file changed on disk or not writable stopping the run; a file without the execute bit; Clear disabled in a full-screen program; every item in each situation of the contract

**Checkpoint**: all four stories work.

## Phase 7: Polish

- [x] T033 Window test in `crates/coris_ui/src/menus.rs` that goes through the items owned by `071-terminal-links-find-split`: each is available in some state, is in the palette and in the Keymap catalogue (FR-011, FR-012)
- [x] T034 [P] FR-017: `docs/ARCHITECTURE.md` (the `coris_terminal` row, `regex`, the Terminal section), `specs/020-terminal/spec.md` (Scope, FR-005), `specs/011-split-view/spec.md`, and `specs/035-menu-bar/spec.md` with its `contracts/menus.md`
- [x] T035 Walk through "By hand" in `specs/071-terminal-links-find-split/quickstart.md` on macOS and on Linux, with the Ctrl Shift 5 key of R10, and time SC-003 and SC-004 with `--release`; write the results into `specs/071-terminal-links-find-split/research.md`
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [x] T036 Quality gates of `CLAUDE.md` over the whole workspace (`Cargo.toml`): fmt, clippy, tests (SC-001); and read the change once for FR-015: no link, search or typed text in a log, a message sent out or the state database

## Dependencies

```text
T001 ─┬→ T003 + T004 ─┬→ US1 ──┐
      │               └→ US2 ──┤
      ├→ T004 ──────────→ US3 ─┼→ Phase 7
      └─────────────────→ US4 ─┘
```

- US1 and US2 need T003 and T004. US3 needs T004 only, plus `folder_of` (T006): built before US1, it
  adds that function itself. US4 needs neither, but shares files with the others.
- `terminal_commands.rs` is created in T009 and its `terminal_handlers` in T022; a story built earlier
  creates them.
- `SpawnCommand.shell` (T026) must also be set for the shell opened by T020.
- US1: T005, T006, then T007 and T008; T009 and T010 need T008; T011 last.
- US2: T012, T013, T014, T015, T016, T017 in order.
- US3: T018 to T023 in order.
- US4: T027 needs T024; T029 needs T025 and T026; T030 needs T029; T031 needs T027 to T030.

## Parallel opportunities

- Setup: T002 beside T001. Phase 2: T003 and T004 (two crates).
- US1: T007 beside T008.
- US4: T024 and T025 (two crates).
- Polish: T034 beside T033.
- US2 and US3 have none inside. Two stories at once meet in `terminal_view.rs`, `terminals.rs` and
  `keymap_view.rs`: use separate worktrees or go in order.

## Implementation strategy

1. **MVP**: Phases 1 to 3. Links alone take a developer from an error to its line in one click.
2. Then US2, US3 and US4 in order, stopping at each checkpoint to run the story's independent test.
   Each can be a commit or pull request of its own; T034 then updates the documents for what has
   shipped.
3. Scope tests to the crate while working; run the full gates at the end of each story.
