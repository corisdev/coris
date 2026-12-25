# Tasks: The coris command

**Input**: `specs/058-coris-command/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/{cli,channel,command-link,ui}.md`, `quickstart.md`)

**Tests**: required (constitution II, FR-014). Core tables and the channel are tested in `coris_workspace`; steps, focus, `--wait` and the General row with GPUI window tests in `coris_ui`. Tests are written first and must fail before the code they cover.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Easy to miss

Found by reading the code at `409f65b` after the first plan; now in `research.md`
(G1: R2, R5; G2: R5; G3, G4: R11; G5: R2, R10) and `data-model.md`.

| # | What the first plan missed | Tasks |
|---|---|---|
| G1 | It always started the app with `--app-for-command`, which opens no window until a request, and `route` answered "nothing" with a welcome window. A bare `coris`, which is also what the Linux launcher runs, would no longer reopen the last windows (US1.7, `Boot::open_all`). | T011, T013 |
| G2 | It cleared "a quit is being asked" on Cancel. The quit flow also stops without a Cancel: a window already has a dialog, "Don't ask again" could not be saved, the update helper did not start. A held command would then hang. | T014 |
| G3 | It took `Editors::close` and `close_all` as the only ends of a tab. Closing a window removes it without calling either, so `--wait` would not return (US6.3). | T036, T038 |
| G4 | It mapped a connection to `DocId`s; the tab of `-d` is a `DiffId`, closed by `DiffView`. `coris -d -w a b` would not return. | T036, T038 |
| G5 | An app started from an agent's shell inherits `CORIS_AGENT` and would pass it on to the user's own terminals, whose tabs would then open without focus. | T010, T044 |

## Phase 1: Setup

- [X] T001 Create the module `command` with empty `args`, `route`, `channel` and `link` submodules in `crates/coris_workspace/src/command.rs` and `crates/coris_workspace/src/command/`, exported from `crates/coris_workspace/src/lib.rs`; no new dependency (plan.md, Technical Context)

## Phase 2: Foundational (blocks every user story)

- [X] T002 Define `Invocation`, `OpenRequest`, `Target` and `Origin` with `serde` in `crates/coris_workspace/src/command.rs`, following data-model.md `OpenRequest.targets`, `OpenRequest.window`, `OpenRequest.diff`, `OpenRequest.wait`, `OpenRequest.origin`, data-model.md `Target.File.line`, `Target.File.column`, and data-model.md `Origin.process`, `Origin.window`, `Origin.agent`; paths are `OsString` on the wire so that non-UTF-8 names survive (research R4), with a round-trip test
- [X] T003 [P] Tests first in `crates/coris_workspace/src/command/args.rs`: a table of every option, long and short, `--`, `-nw` refused, excluding pairs, `--wait` without a file, `-d` without exactly two files, `-a` without exactly one folder, two workspace files, a missing path, `file:42`, `file:42:7`, an existing file really named `x:42`, a relative path, spaces, non-UTF-8, `CORIS_WINDOW` well-formed and malformed; expected texts and exit codes from contracts/cli.md
- [X] T004 Implement the parser and the help text of contracts/cli.md in `crates/coris_workspace/src/command/args.rs`, with the folder, the environment and "what is at this path" as parameters; it enforces data-model.md `OpenRequest.targets`, `OpenRequest.window`, `OpenRequest.diff` and `OpenRequest.wait` (research R13; depends on T002, T003)
- [X] T005 [P] Tests first in `crates/coris_workspace/src/command/route.rs`: one case per row of the `route` table in data-model.md, plus a folder reached through a link, a folder inside an open workspace (its own window, spec Deviations), a file held by two windows (last active wins), and an origin of another process (ignored)
- [X] T006 Implement `WindowInfo`, `Step` and `route` in `crates/coris_workspace/src/command/route.rs`, using data-model.md `WindowInfo.workspace`, `WindowInfo.roots`, `WindowInfo.welcome` and `OpenRequest.origin` (research R6; depends on T002, T005)
- [X] T007 [P] Give builds with `debug_assertions` the data folder `coris-dev` / `Coris Dev` in `crates/coris_workspace/src/paths.rs`, passed in as a parameter as `macos` is; settings stay shared; tests for both kinds on both systems (research R3)

**Checkpoint**: `cargo test -p coris_workspace command::` passes for arguments and routing.

## Phase 3: User Story 1 - Open a folder from a terminal (Priority: P1) 🎯 MVP

**Goal**: `coris .` opens the folder in the one running Coris, starting it when needed, and gives the terminal back.

**Independent Test**: with the command on `PATH`, `coris .` in A with Coris closed, again in A, then in B: one window, the same window in front, a second window; one Coris process.

- [X] T008 [US1] Tests first in `crates/coris_workspace/src/command/channel.rs`, over real sockets and files in temporary folders with limits shortened: the lock with two owners and after its owner ends; the folder's mode 0700; a leftover socket replaced; accepted, failed, `held` then accepted; end before `accepted` retried once; no answer in time; wrong `protocol`; an unreadable line and one over 1 MiB; no line in time; a socket path that is too long (contracts/channel.md)
- [X] T009 [US1] Implement the lock, the listener (accept thread, one reader thread per connection, a callback per message) and the command's end in `crates/coris_workspace/src/command/channel.rs` under `cfg(unix)`; JSON types stay private (research R3 to R5, contracts/channel.md; depends on T008)
- [X] T010 [US1] Implement starting the app in `crates/coris_workspace/src/command/channel.rs`: Linux spawns the running program with `process_group(0)`, null input and output and without `CORIS_WINDOW`, `CORIS_AGENT` and `CORIS_EXE` (G5); macOS runs `/usr/bin/open -n -a <bundle> --args …`; no desktop session gives the text of contracts/cli.md; the socket gets 30 s to appear (research R2, R5)
- [X] T011 [US1] Implement `command::run` in `crates/coris_workspace/src/command.rs`: parse, print help or version without looking for a Coris, connect or start the app, print and return the exit code of contracts/cli.md. When no Coris runs, a request without targets starts it with `--app`, an ordinary start, and one with targets with `--app-for-command` (G1; depends on T004, T009, T010)
- [X] T012 [US1] Choose the role in `crates/coris/src/main.rs` by the table of research R1, as a pure function of the arguments, the program's path and the system, with a table test; the app role calls `wait_for_swap`, then takes the lock (up to 5 s, else asks the owner to come forward and exits 0); a source build becomes the app itself; `--update-helper`, `--after-update` and `--version` behave as today; other systems start the app as today
- [X] T013 [US1] Extend `run` in `crates/coris_ui/src/lib.rs` to take the listener and the kind of start: `--app` and `--after-update` open windows through `Boot::open_all(None, …)`; `--app-for-command` opens none until its first request, and after 10 s without one goes on as `--app`. Test that a bare start reopens the last windows as Settings say (G1; research R5)
- [X] T014 [US1] Remember the activation order (from `observe_window_activation` in `crates/coris_ui/src/lib.rs`) and "a quit is being asked" in `crates/coris_ui/src/windows.rs`; clear the latter on every way out of `quit_flow`, `quit_step`, `quit_after_files` and `finish_quit` that does not quit (G2), handling the held requests then. Window tests: Cancel, a dialog already open, a failed save of "Don't ask again", a helper that does not start (research R5, R6)
- [X] T015 [US1] Tests first in `crates/coris_ui/src/commanding.rs`: `Front`, `OpenIn`, `OpenNew` for folders and workspace files; no window at all (macOS); requests in order; a folder opened this way is not trusted and starts nothing (FR-007); a request while the quit questions are up
- [X] T016 [US1] Implement `crates/coris_ui/src/commanding.rs`: the foreground task over a `futures` channel, `WindowInfo` from `Windows` in activation order, the steps `Front`, `OpenIn` and `OpenNew` through the existing open actions, and the answers; steps of later stories answer `failed` until they are built (research R4, R6; depends on T006, T009, T013, T014, T015)
- [X] T017 [US1] Bring the window forward in `crates/coris_ui/src/commanding.rs` with `activate_window()` and, on macOS, `cx.activate(true)` (research R7)
- [X] T018 [US1] On a Mac, run checks 1 to 3 of research R14 before Phase 4 and record the results in `specs/058-coris-command/research.md`; if macOS refuses the activation, use the `open -a` fallback named there
  *Accepted as done by the user on 2026-12-25, without a recorded check*

**Checkpoint**: quickstart.md steps 5 and 6 pass; `scripts/check-install.sh` still passes with `056`'s link. Can be released: files and options answer with a clear failure.

## Phase 4: User Story 2 - Install the command from Coris (Priority: P1)

**Goal**: install and uninstall from the palette and the macOS menu.

**Independent Test**: on a Mac with no `coris`, Install, password, new terminal, `coris .`; Uninstall, and a new terminal does not find it.

- [X] T019 [P] [US2] Tests first in `crates/coris_workspace/src/command/link.rs`: a table of link targets and their `LinkState` for macOS and Linux with every row of data-model.md, relative links, links in links, both macOS links with either folder first on `PATH`, and each `Refusal`; install and uninstall in a temporary home change only the link in every state (SC-005), including a state that changed after the dialog
- [X] T020 [US2] Implement `LinkState`, `Refusal`, install and uninstall without a password in `crates/coris_workspace/src/command/link.rs`, over an injected view of the files, reusing `PACKAGE_MARKER` and `is_source_build` of `updates::install` (research R8, contracts/command-link.md; depends on T019)
- [X] T021 [US2] Add the `osascript` form for macOS in `crates/coris_workspace/src/command/link.rs`, only when the folder is not writable; the path is an argument, `-128` is "cancelled", any other failure carries the system's text; test the arguments built for a path with `'` and spaces (contracts/command-link.md)
- [X] T022 [P] [US2] Add "Install Command Line Tool…" after "Check for Updates…" to the macOS Coris menu in `crates/coris_workspace/src/menu.rs`, with its test
- [X] T023 [P] [US2] Add the "Install the 'coris' command?" dialog of card 2 to `crates/coris_ui/src/dialog.rs`; Escape is Cancel (contracts/ui.md)
- [X] T024 [US2] Implement the global actions `InstallCommand` and `UninstallCommand` in `crates/coris_ui/src/command_link.rs`, off the main thread, with the state computed again after the dialog; show the notifications of card 3, and on Linux the warning with "Copy line" when `login_environment` lacks the folder; a cancelled password shows nothing. Window tests for each result (FR-010, FR-013; depends on T020, T021, T023)
- [X] T025 [US2] Offer the commands in `crates/coris_ui/src/palette.rs` and enable the menu item in `crates/coris_ui/src/menus.rs` by `LinkState` (contracts/ui.md); test that "shell" lists the one that applies, and that a first start offers nothing (US2.8; depends on T022, T024)

**Checkpoint**: quickstart.md step 7 passes except its second-copy cases.

## Phase 5: User Story 3 - See and change the state in Settings (Priority: P2)

**Goal**: the General page shows the state and its one action.

**Independent Test**: the row, hint and button match before and after an install.

- [X] T026 [US3] Tests first in `crates/coris_ui/src/general_view.rs`: the section follows UPDATES AND PRIVACY, is locked at the Workspace and folder scopes, and shows the hint and button of each `LinkState` in data-model.md
- [X] T027 [US3] Add "COMMAND LINE · USER ONLY" (id `command-line`) to `crates/coris_ui/src/general_view.rs`, its state read off the main thread when the page is shown and when its window is activated; no "Details" link (contracts/ui.md; depends on T024, T026)

**Checkpoint**: quickstart.md step 8 passes.

## Phase 6: User Story 4 - Another copy, or a broken link (Priority: P2)

**Goal**: Coris names the copy `coris` starts and can point it here.

**Independent Test**: with two copies, Install shows both places; with the first deleted, the second offers Reinstall once.

- [X] T028 [P] [US4] Add table `command_link_notice` with schema 8 → 9 to `crates/coris_workspace/src/state.rs`, following data-model.md `command_link_notice.id` and `command_link_notice.target`; tests for the migration from 8 and for reading and writing it
- [X] T029 [P] [US4] Add the "'coris' already points to another copy" dialog of card 5 to `crates/coris_ui/src/dialog.rs`, with both places, Cancel and Replace
- [X] T030 [US4] Use it for `OtherCopy` in `crates/coris_ui/src/command_link.rs`, going straight to the password on macOS, and show the error naming the path for `SomethingElse`; window tests for Cancel and Replace (contracts/command-link.md; depends on T024, T029)
- [X] T031 [US4] Check the link after start, off the main thread, in `crates/coris_ui/src/command_link.rs`, and show the "copy that is gone" notification with Not now and Reinstall once per target; tests: shown once, shown again for another target, nothing for a link that works (FR-015; depends on T028, T030)

**Checkpoint**: quickstart.md step 7 passes in full.

## Phase 7: User Story 5 - Files, several folders and options (Priority: P2)

**Goal**: every line of `coris --help` works.

**Independent Test**: run each line of `coris --help` against a running Coris and compare with FR-006.

- [X] T032 [US5] Open a file with the cursor at a line and column, the last line when beyond the end, and report a refused file to the caller, in `crates/coris_ui/src/editor.rs` and `crates/coris_ui/src/editing.rs`; window tests
- [X] T033 [US5] Open several folders as one workspace, in order, in `crates/coris_ui/src/startup.rs`; test
- [X] T034 [US5] Implement the steps `File`, `Add` (answering "Added <folder> to <workspace>.") and `Replace` in `crates/coris_ui/src/commanding.rs`; `Replace` asks the window's usual questions and answers `accepted` when they are shown. Window tests for US5.1 to US5.7 (depends on T032, T033)
- [X] T035 [US5] Implement the step `Diff` in `crates/coris_ui/src/commanding.rs` with `DiffKey::Texts`, reading both files with the editor's limits, an unreadable one being `failed`; window test for US5.8 (research R12)

**Checkpoint**: quickstart.md step 9 passes.

## Phase 8: User Story 6 - Coris as git's editor (Priority: P2)

**Goal**: `git commit` waits for the tab and goes on when it is closed.

**Independent Test**: with `core.editor "coris --wait"`, write a message, save, close the tab; the commit has that message.

- [X] T036 [US6] Tests first in `crates/coris_ui/src/commanding.rs`: the answer comes on closing the tab, on the last of several, on "Close and continue", on closing the window (G3), on opening another workspace in it, on closing a `-d` tab (G4) and on a normal quit; not when a tab only moves; the bar goes when the command does, and stays while a second command waits; a failed save keeps the tab and the command; a refused file is `failed`
- [X] T037 [US6] Keep the connection open after `accepted`, and answer `done`, or exit 1 when Coris ends first, in `crates/coris_workspace/src/command/channel.rs`; tests for both ends going away (contracts/channel.md)
- [X] T038 [US6] Emit an event for each closed tab from `crates/coris_ui/src/editor.rs` and `crates/coris_ui/src/diff_view.rs`, and treat the end of a window as the end of its tabs; implement the global `Waiting` over both kinds of tab in `crates/coris_ui/src/commanding.rs` (research R11, G3, G4; depends on T036, T037)
- [X] T039 [US6] Answer every waiting command in `finish_quit` in `crates/coris_ui/src/windows.rs`, before `cx.quit()` (US6.5)
- [X] T040 [US6] Draw the bar `waiting-bar` of card 8 under the tab bar for waited tabs in `crates/coris_ui/src/editing.rs`, with git's names by file (research R11) and "Close and continue", which closes only after a save that worked (contracts/ui.md; depends on T038)

**Checkpoint**: quickstart.md step 10 passes.

## Phase 9: User Story 7 - Inside Coris's own terminals (Priority: P3)

**Goal**: `coris` works in Coris's terminals and for agents with nothing installed, and acts on its own window.

**Independent Test**: with two windows and nothing installed, `coris README.md` in the window behind opens the file there.

- [X] T041 [US7] Build `PATH`, `CORIS_EXE`, `CORIS_WINDOW` and `CORIS_AGENT` in a function of `crates/coris_workspace/src/command.rs`; tests: the program's folder in front once only, and data-model.md `Origin.process`, `Origin.window` and `Origin.agent` read back from the result (research R10)
- [X] T042 [US7] Hand over with `exec` to `CORIS_EXE` in `crates/coris_workspace/src/command.rs` when it is another program that exists, before anything is printed and never twice; test the decision as a table (US7.1)
- [X] T043 [US7] Tests first in `crates/coris_ui/src/commanding.rs`: a file, `-a` and `-r` act on the origin's window; a folder follows User Story 1; an agent's file opens without moving the focus or the window (US7.2 to US7.4)
- [X] T044 [US7] Set the variables for terminals in `crates/coris_ui/src/terminals.rs`, with `CORIS_AGENT` removed (G5), and for agents in `crates/coris_ui/src/agent_sessions.rs`; honour data-model.md `Origin.agent` in `crates/coris_ui/src/commanding.rs` (depends on T041, T043)

**Checkpoint**: quickstart.md step 11 passes.

## Phase 10: Polish

- [X] T045 [P] Describe the command, its channel, the lock and the debug data folder in `docs/ARCHITECTURE.md` (FR-018)
- [X] T046 [P] Show `coris .`, installing it on macOS, `core.editor "coris --wait"` and removing the install script's link in `README.md` (FR-018, research R8)
- [X] T047 [P] Note this spec in FR-006 of `specs/035-menu-bar/spec.md`, and that `036` FR-008 is for a Coris that is starting in `specs/036-multi-window/spec.md`
- [X] T048 Compare the General page, both dialogs, the notifications and the bar with `screens/CommandLine.dc.html` @ `6b4f3c2` (CLAUDE.md, visual work), and fix differences in `crates/coris_ui/src/`
- [X] T049 Run the three quality gates and all of `specs/058-coris-command/quickstart.md`, with SC-002 and SC-003 measured over 100 runs; record what could not be run

## Dependencies & Execution Order

```text
Setup → Foundational → US1 ─┬→ US2 ─┬→ US3
                            │       └→ US4
                            └→ US5 ─┬→ US6
                                    └→ US7
all stories → Polish
```

- US3 and US4 use the install flow of US2; US6 and US7 open files, from US5.
- US2 to US4 and US5 to US7 are two independent lines, but both edit `commanding.rs`: one at a time in that file.
- Within a story: tests, core crate, UI.

## Parallel Example

```text
Foundational, after T002:  T003 args tests   | T005 route tests | T007 debug data folder
US2:                       T019 link tests   | T022 menu        | T023 dialog
US4:                       T028 schema 9     | T029 dialog
Polish:                    T045 architecture | T046 README      | T047 older specs
```

US3, US5, US6 and US7 work mostly in one or two files and run in order.

## Implementation Strategy

1. **MVP**: Setup, Foundational, US1. Every user of the install script gains it.
2. US2, so that users of the downloaded app have the command; then US5.
3. US3, US4, US6, US7 in any order the dependencies allow.
4. Stop at each checkpoint and run the quickstart steps it names. T018 needs a Mac and comes before US2.
