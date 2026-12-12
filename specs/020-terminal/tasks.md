---

description: "Task list for the terminal (M3)"
---

# Tasks: Terminal

**Input**: Design documents from `specs/020-terminal/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R14), data-model.md, contracts/core-api.md, quickstart.md

**Tests**: Requested. Constitution II requires a test for every core behavior. Pure functions in `coris_terminal` get table tests next to the code; PTY behaviour is tested in `crates/coris_terminal/tests/pty.rs` with `/bin/sh` (R14); window tests sit in `crates/coris_ui/src/terminals.rs` and use a `cat` terminal factory instead of the user's shell.

**Organization**: One phase per user story, in the spec's order. Signatures are in [contracts/core-api.md](./contracts/core-api.md), types in [data-model.md](./data-model.md), decisions in [research.md](./research.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US6 from spec.md

## Starting state

Branch `feat/020-terminal` from `feat/010-search`. `crates/coris_terminal/src/lib.rs` holds only `TerminalSize`, `SpawnCommand`, `TerminalError` and an unused `Pty` trait. The Terminal tab draws `sample::TERMINAL_TABS` and `sample::TERMINAL_LINES` in `crates/coris_ui/src/chat.rs` (`fn terminal`). Window tests in `crates/coris_ui/src/lib.rs` and `editor.rs` click `center-tab-Terminal` and look for `terminal-view`.

---

## Phase 1: Setup

- [X] T001 Add `portable-pty = "0.9"`, `alacritty_terminal = { version = "0.26", default-features = false }`, `sysinfo = { version = "0.31", default-features = false, features = ["system"] }` and `nix = { version = "0.28", default-features = false, features = ["user"] }` to `[workspace.dependencies]` in `Cargo.toml`, and use them in `crates/coris_terminal/Cargo.toml`; add `coris_terminal = { path = "crates/coris_terminal" }` to the workspace and to `crates/coris_ui/Cargo.toml`; run `cargo tree -d -p coris_terminal` and confirm `sysinfo` and `nix` are not duplicated (plan.md, research R1, R10, R11)
- [X] T002 Remove the `Pty` trait and its test from `crates/coris_terminal/src/lib.rs`; create the empty modules `screen.rs`, `input.rs`, `process.rs` and declare them (plan.md Source Code)

---

## Phase 2: Foundational (blocks every story)

- [X] T003 [P] Implement `Rgb`, `Palette` and `Palette::indexed` (16 from `ansi`, 6×6×6 cube, 24 greys) in `crates/coris_terminal/src/screen.rs` per data-model.md `Palette.ansi`, `Palette.foreground`, `Palette.background`, `Palette.cursor`, `Palette.selection`; tests: indices 0, 15, 16, 196, 231, 232, 255
- [X] T004 [P] Implement `Key`, `Mods`, `Modes` and `encode_key` in `crates/coris_terminal/src/input.rs` per research R7 and contracts/core-api.md; table tests: printable and UTF-8 text, Enter `\r`, Backspace `\x7f`, Tab, Shift Tab `\x1b[Z`, Esc, arrows in normal and application cursor mode, Home/End, Insert/Delete, Page Up/Down, F1–F12, Ctrl Up `\x1b[1;5A`, Ctrl + letters and `@[\]^_`, Alt prefix with `option_as_meta` true and no prefix when false, Shift Page Up/Down return `None`
- [X] T005 Implement `paste_bytes` in `crates/coris_terminal/src/input.rs` per research R9 (`\r\n` and `\n` to `\r`, bracket when asked, ESC stripped inside a bracketed paste); tests: plain, multi-line, bracketed, a payload containing `\x1b[201~`
- [X] T006 [P] Implement `ShellProbe`, `ShellProbe::system()` and `resolve_shell` in `crates/coris_terminal/src/lib.rs` per research R11 and data-model.md `TerminalSettings.shell`, `TerminalSettings.args`, `SpawnCommand.program`: configured program (bare name looked up on `path_dirs`) with its args, else the first executable of `env_shell`, `account_shell` (`nix::unistd::User::from_uid`), the first of zsh, bash, fish from `etc_shells` then `path_dirs` (with `/opt/homebrew/bin` and `/usr/local/bin` added on macOS), then `/bin/sh`; default shells get `["-l"]`; table tests with fake probes: `$SHELL` set, `$SHELL` unset with account zsh, `$SHELL` pointing to a missing file, account shell missing but bash in `/etc/shells`, only fish on `PATH`, nothing found → `/bin/sh`, configured `fish` found on `PATH`, configured args kept; only absolute entries of `PATH` are searched (`.`, empty and relative entries are skipped, so a folder cannot plant a `zsh`): `PATH=".:/usr/bin"` with an executable `./zsh` resolves to `/usr/bin/zsh` or the next candidate (FR-018, constitution III)
- [X] T007 Implement `terminal_env` in `crates/coris_terminal/src/lib.rs` per research R11 and data-model.md `SpawnCommand.env` (`TERM`, `COLORTERM`, `TERM_PROGRAM`, `TERM_PROGRAM_VERSION`, `LANG` only when `LANG`, `LC_ALL` and `LC_CTYPE` are all unset); tests with an injected environment map (FR-003)
- [X] T008 Implement `Terminal::spawn` and the three threads in `crates/coris_terminal/src/process.rs` and `lib.rs` per research R2 and R3: `portable-pty` open and spawn with data-model.md `SpawnCommand.cwd` (home when `None`) and the merged environment, `Term` with `SCROLLBACK_LINES` behind `FairMutex`, reader (64 KiB, feed `Processor`, call `notify`), writer (`mpsc`), waiter (store data-model.md `Terminal.exit`, call `notify`); data-model.md `Terminal.id` from a process-wide `AtomicU64`; data-model.md `Terminal.term` with `SCROLLBACK_LINES`; data-model.md `Terminal.clipboard` set by `ClipboardStore`, the private `Listener` handling the R3 table (`PtyWrite`, `ColorRequest` from the palette, `TextAreaSizeRequest`, `ClipboardStore` kept, `ClipboardLoad` refused); `TerminalError::Spawn` carries program and OS message; `Drop` hangs up the child and closes the writer; no logging of I/O (FR-013, FR-014)
- [X] T009 Implement `Terminal::write`, `text`, `key`, `paste`, `resize` (clamp data-model.md `TerminalSize.rows`, `TerminalSize.cols` to ≥ 1, no-op when unchanged, resize PTY and `Term`; data-model.md `TerminalSize.cell_width`, `TerminalSize.cell_height` passed as the PTY's pixel size), `exit` and `screen` in `crates/coris_terminal/src/lib.rs` and `screen.rs`: `Screen`, `Cell`, `CellFlags`, `CursorView`, `Modes` per data-model.md `Screen.rows`, `Screen.cursor`, `Screen.selection`, `Screen.display_offset`, `Screen.modes`, `Cell.fg`, `Cell.bg`, `Cell.flags`, `Cell.zerowidth` (combining marks copied from the grid cell); inverse and hidden applied while copying; colours resolved through `Palette`
- [X] T010 Write `crates/coris_terminal/tests/pty.rs` per research R14 with a helper that waits on `notify` with a 5 s timeout: input echo through `cat`; `printf '\e[31mx'` gives the palette red; `printf '\e[38;2;1;2;3mx'` gives `Rgb(1,2,3)`; `\e[?1049h` / `\e[?1049l` switch `modes.alt_screen` and restore the screen; `stty size` after `resize` prints the new size; `printf '\e[?2004h'` turns on `modes.bracketed_paste` and a paste arrives bracketed; `exit 3` gives `Code(3)`; `kill -TERM $$` gives `Signal`; a missing program gives `TerminalError::Spawn`; `cwd` is honoured (`pwd`); `TERM` is `xterm-256color`; cursor position: `printf '\e[5;10H'` puts `Screen.cursor` at row 4, col 9; wide: `printf '日'` gives a `wide` cell then a `wide_spacer`; combining: `printf 'e\xcc\x81'` gives one cell with `zerowidth` U+0301; rewrap: a 120-character line at 80 columns takes two rows and one row after a resize to 160; replies: `printf '\e[6n'` makes the program read a cursor position report, `printf '\e]10;?\a'` gets the palette foreground; clipboard: `printf '\e]52;c;aGk=\a'` makes `take_clipboard()` return `"hi"`, and `printf '\e]52;c;?\a'` writes nothing back to the program; focus: after `printf '\e[?1004h'`, `focus_changed(true)` sends `\e[I` and `focus_changed(false)` sends `\e[O`; drop: dropping a terminal running `sleep 30` leaves no `sleep` process within 1 s (SC-005, constitution II)
- [X] T011 [P] Add `TerminalSettings` and `Settings.terminal`, and add `"terminal"` to `USER_ONLY` in `crates/coris_settings/src/lib.rs` per data-model.md `TerminalSettings.shell`, `TerminalSettings.args`; tests: defaults, user layer read, `[terminal]` in a workspace or project layer ignored (FR-011)
- [X] T012 [P] Add the One Dark Pro terminal palette (`terminal.ansi*` from the upstream One Dark Pro theme, source file and commit named in a comment) and a `fn terminal_palette() -> coris_terminal::Palette` built from it and the theme's `background`, `foreground`, `foreground-bright` (cursor) and selection colour in `crates/coris_ui/src/theme.rs` (research R6)

**Checkpoint**: `cargo test -p coris_terminal -p coris_settings` green; nothing in the UI changed yet.

---

## Phase 3: User Story 1 - A shell in the Terminal tab (P1) 🎯 MVP

**Goal**: Selecting Terminal starts the user's shell in the right folder; it renders, takes keys and IME text, and resizes.

**Independent Test**: spec US1.

- [x] T013 [US1] Create `crates/coris_ui/src/terminals.rs` with `TerminalList` and `TerminalTab` on `Shell` per data-model.md `TerminalList.terminals`, `TerminalList.active`, `TerminalList.started_once` and the factory field of contracts/core-api.md (UI contract); the `notify` closure sends on a `futures` unbounded channel and a window task drains it and calls `cx.notify()` once per batch (research R2); wire it into `Shell` in `crates/coris_ui/src/lib.rs`
- [x] T014 [US1] Implement the start folder in `crates/coris_ui/src/terminals.rs`: the workspace folder that holds the active file tab's path (longest matching root), else the first folder, else `None` (home) (FR-017); build the `SpawnCommand` with `resolve_shell(settings.terminal…, ShellProbe::system())`; selecting `CenterTab::Terminal` with data-model.md `TerminalList.started_once` false starts one terminal (FR-002, FR-012); spawn errors show as a toast naming the program and reason and add no chip (US5-3); window tests with the `cat` factory: first selection starts one, the cwd follows the active file's folder, app start and folder open start nothing
- [x] T015 [US1] Create `crates/coris_ui/src/terminal_view.rs`: the grid `Element` that measures the cell from the mono font at `TEXT_BASE` (13) with `LINE_HEIGHT_CODE` (21), subtracts the design padding (14 top/bottom, 18 left/right), calls `Terminal::resize` with rows, cols and cell pixels when they change (FR-006), and paints per row the background runs, the text runs (broken at every non-ASCII cell, each run at `column × cell width`; a cell's data-model.md `Cell.zerowidth` marks are appended to its char so the shaper composes them in the same cell), underline/strikeout, and the cursor (a block of one cell when focused, a hollow box when not; research R5); the measured cell fills data-model.md `TerminalSize.cell_width`, `TerminalSize.cell_height`; id `terminal-grid`, key context `Terminal`
- [x] T016 [US1] Replace `fn terminal` in `crates/coris_ui/src/chat.rs` with the bar (`terminal-bar`, 30 high, chips from `TerminalList`, `terminal-new` "+") and the active terminal's `terminal_view`, keeping the outer id `terminal-view`; the bar's right-hand caption is not drawn (spec Deviations)
- [x] T017 [US1] Keyboard in `crates/coris_ui/src/terminal_view.rs`: focus on click and when the Terminal tab is selected; `on_key_down` maps GPUI `Keystroke` to `Key` + `Mods` and calls `Terminal::key`; Option is not Meta on macOS (`option_as_meta` false), Alt is Meta on Linux; `focus_changed` on focus in and out (FR-005); register `NoAction` for `ctrl-s`, `ctrl-w`, `ctrl-shift-f`, `ctrl-enter` in the `Terminal` context on Linux and the `ShowTerminal` (``ctrl-` ``) and `NewTerminal` (``ctrl-shift-` ``) actions in `crates/coris_ui/src/terminals.rs` (research R13); any later `ctrl-*` binding in a context above `Terminal` MUST be added to this `NoAction` list; window tests: no binding with `ctrl` and a letter, other than `ctrl-shift-c` and `ctrl-shift-v`, matches in the `Terminal` context on Linux; typed keys reach `cat` and come back on screen, Ctrl C sends `\x03`, `ctrl-w` in a focused terminal does not close the file tab
- [x] T018 [US1] IME in `crates/coris_ui/src/terminal_view.rs`: implement `EntityInputHandler` (marked text drawn at the cursor, `replace_text_in_range` sends committed text through `Terminal::text`, `bounds_for_range` returns the cursor cell so the candidate window sits there) (US1-8)
- [x] T019 [US1] Window test in `crates/coris_ui/src/terminals.rs`: resizing the window changes the grid and `stty size` in a `/bin/sh` terminal reports the new size (US1-6)

**Checkpoint**: a real shell runs in the Terminal tab; `vim` and `htop` work (quickstart steps 2–4).

---

## Phase 4: User Story 2 - `claude` runs inside the app (P1)

**Goal**: Agent CLIs work as in a standalone terminal.

**Independent Test**: spec US2; quickstart step 5.

- [x] T020 [US2] Paste in `crates/coris_ui/src/terminals.rs`: `Paste` action (`cmd-v` macOS, `ctrl-shift-v` Linux, `Terminal` context) reads the clipboard and calls `Terminal::paste` (bracketed when the program asked) (US2-3); window test: a two-line paste into a terminal with bracketed paste on arrives wrapped
- [X] T021 [US2] Foreground label in `crates/coris_terminal/src/process.rs` and `lib.rs`: `Terminal::foreground()` from `process_group_leader()` and a `sysinfo` lookup of that pid's name only, `is_shell` when the leader is the shell pid, fallback to the shell's file name (research R10); test in `crates/coris_terminal/tests/pty.rs`: `sleep 5` in the foreground gives `name = "sleep"`, `is_shell = false`, and after it ends `is_shell = true`
- [x] T022 [US2] Poll `foreground()` once a second for terminals in the bar and update data-model.md `TerminalTab.label` and `TerminalTab.busy` in `crates/coris_ui/src/terminals.rs`; the chip shows the label (US2-4)
- [x] T023 [US2] OSC 52: after each drain, `take_clipboard()` and write it to the system clipboard in `crates/coris_ui/src/terminals.rs` (research R3)
- [x] T024 [US2] Run `claude` in a Coris terminal per quickstart step 5 and record the result (and any rendering gap with Terminal.app) in the spec's Deviations or a fix task (SC-001)

**Checkpoint**: M3's done condition holds.

---

## Phase 5: User Story 3 - Several terminals (P1)

**Goal**: Chips, "+", switching, closing with the question, empty state.

**Independent Test**: spec US3; quickstart step 6.

- [x] T025 [US3] "+" and `NewTerminal` add a terminal at the end and make it active; clicking a chip shows its terminal; the active chip has the `PRIMARY` border and `FOREGROUND_BRIGHT` text, the others the plain chip; chips scroll horizontally and keep the active one in view (ids `terminal-chip-<n>`) in `crates/coris_ui/src/terminals.rs` (US3-1, 2, 3, 7, FR-008); window tests: "+" twice gives three chips, switching keeps each terminal's output
- [x] T026 [US3] Close mark on hover (`terminal-chip-close-<n>`) and close: busy terminals ask through `dialog::close_terminal` ("Close terminal? <program> is still running.", Cancel / Close, `013` style) added to `crates/coris_ui/src/dialog.rs`; idle ones close at once; the previous chip becomes active, else the next (data-model.md `TerminalList`) (US3-4, 5, FR-009); window tests: idle close asks nothing; a busy flag set by the test asks
- [x] T027 [US3] Empty state in `crates/coris_ui/src/terminals.rs` and `chat.rs`: after the last close, `terminal-empty` shows "No terminal" in `MUTED` with a `terminal-empty-new` "New terminal" button; selecting the tab again starts nothing (US3-6, FR-002); window test
- [x] T028 [US3] Background running: terminals keep reading while another center tab is shown; window test switches to Chat while `cat` receives input and back (US3-8)
- [x] T029 [US3] Flood check: run `yes` in a real terminal for 10 s, switch center tabs and press Ctrl C; note the observed delays in research R2 (SC-004); if over 200 ms, cap the reader's lock hold and add the change to this task

---

## Phase 6: User Story 4 - Scrollback, selection, copy and paste (P2)

**Goal**: Scroll back 10,000 lines, select, copy.

**Independent Test**: spec US4; quickstart step 7.

- [X] T030 [P] [US4] Implement `scroll`, `scroll_to_bottom`, `select_start` (Simple, Word, Line), `select_update`, `clear_selection`, `selected_text` in `crates/coris_terminal/src/lib.rs` on `Term`'s grid and `Selection`; `key` and `text` scroll to the bottom (US4-2); tests in `crates/coris_terminal/tests/pty.rs`: `seq 1 20000` keeps 10,000 lines of history, a selection across a wrapped line copies it as one line without trailing blanks
- [X] T031 [P] [US4] Implement `MouseInput`, `encode_mouse` (SGR 1006 and normal encodings, buttons, wheel, motion with 1002/1003) in `crates/coris_terminal/src/input.rs` and `Terminal::mouse` per research R8; table tests
- [x] T032 [US4] Mouse in `crates/coris_ui/src/terminal_view.rs`: when `modes.mouse` is on and Shift is not held, send clicks, drags and wheel to the program; otherwise drag selects, double click selects a word, triple click a line, and the wheel scrolls 3 lines per notch with trackpad pixels accumulated; on the alternate screen without mouse reporting the wheel sends Up/Down (alternate scroll); selection quads painted under the text (US4-1, 3, 4, research R8)
- [x] T033 [US4] `Copy` action (`cmd-c` macOS, `ctrl-shift-c` Linux; nothing when no selection), `ScrollPageUp`/`ScrollPageDown` (Shift Page Up/Down), `ScrollToTop`/`ScrollToBottom` (Shift Home/End) in `crates/coris_ui/src/terminals.rs` (US4-5, 7); window test: select by drag, copy, clipboard holds the text; Cmd C without selection sends nothing

---

## Phase 7: User Story 5 - A program that ends (P2)

**Goal**: Exits are shown and handled.

**Independent Test**: spec US5; quickstart step 9.

- [x] T034 [US5] On drain, check `Terminal::exit()` in `crates/coris_ui/src/terminals.rs`: `Code(0)` removes the terminal like an idle close; another code or a signal keeps it and draws a last `MUTED` line "Process exited with code N" (or "… with signal NAME") under the grid in `crates/coris_ui/src/terminal_view.rs`; Enter on an exited terminal closes it (data-model.md `Terminal` state, FR-010); window tests with `/bin/sh -c 'exit 0'` and `exit 3`

---

## Phase 8: User Story 6 - Choosing the shell (P3)

**Goal**: The user's own shell, or the configured one.

**Independent Test**: spec US6; quickstart step 10.

- [x] T035 [US6] Read `Settings.terminal` from the user layer when building each `SpawnCommand` in `crates/coris_ui/src/terminals.rs` so a settings change applies to new terminals only (US6-2, 4); window test: change the user setting, the running terminal is untouched, "+" uses the new program
- [x] T036 [US6] Manual check per quickstart step 10 with `env -u SHELL`: the login shell (zsh on a default macOS) runs, not `/bin/sh` (FR-018)

---

## Phase 9: Polish & cross-cutting

- [x] T037 Quit: extend `begin_quit` in `crates/coris_ui/src/editing.rs` so that after the editors it counts busy terminals and, if any, shows `dialog::quit_with_terminals` ("Quit Coris? 1 terminal has a running program." or "Quit Coris? N terminals have a running program.", Cancel / Quit) from `crates/coris_ui/src/dialog.rs`; Quit removes the window and drops every terminal (research R12); window tests: with a busy flag the dialog shows and Cancel keeps the window; with a real `/bin/sh -c 'sleep 30'` terminal, the `sleep` process is gone within 1 s after Quit
- [x] T038 Remove `TERMINAL_TABS` and `TERMINAL_LINES` from `crates/coris_ui/src/sample.rs` and `terminal_line` from `crates/coris_ui/src/chat.rs`; update the `003` and `018` window tests that click `center-tab-Terminal` to use the `cat` factory
- [x] T039 [P] Update `docs/ARCHITECTURE.md`: the Terminal row (`portable-pty` 0.9, `alacritty_terminal` 0.26 for emulation only, `sysinfo` 0.31 and `nix` 0.28 with their reasons) to "in use", the M3 row's progress
- [x] T040 [P] Update `specs/020-terminal/spec.md`: Status Implemented, Deviations found during T024 and T029
- [x] T041 Run the gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) and fix what fails
- [x] T042 Walk quickstart.md at 1440×900 including `pgrep -P` (SC-006) and the comparison with `Main.dc.html` @ `fc62caf` (SC-007); SC-003 by hand: on a 60 Hz display, held-down key repeat in `cat` shows no visible lag next to Terminal.app; waits on the user's visual check

---

## Dependencies & Execution Order

- **Setup (T001–T002)** → **Foundational (T003–T012)** → user stories.
- Within Foundational: T003, T004, T006, T011, T012 are independent; T005 after T004 and T007 after T006 (same files); T008 needs T003; T009 needs T008; T010 needs T009 and T004, T005.
- **US1 (T013–T019)** needs Foundational. T015 needs T013; T016 needs T015; T017, T018 need T015; T019 needs T016.
- **US2 (T020–T024)** needs US1. T022 needs T021. T024 is last.
- **US3 (T025–T029)** needs US1 (T026 uses T022's `busy`).
- **US4 (T030–T033)**: T030, T031 need only T009 and can run during US1–US3; T032, T033 need T015.
- **US5 (T034)** needs US3's close path (T026).
- **US6 (T035–T036)** needs T014 and T011.
- **Polish**: T037 needs T022; T038 after every story; T039, T040 any time after T024; T041, T042 last.

## Parallel examples

- Foundational: T003, T004, T006, T011, T012 together (different files); T005 follows T004 in `input.rs`, T007 follows T006 in `lib.rs`.
- During US1: T030 and T031 (core, `lib.rs` selection and `input.rs` mouse) alongside the UI work.
- Polish: T039 and T040.

## Implementation Strategy

1. **MVP = Phases 1–4** (T001–T024): one real terminal in the Terminal tab and `claude` running in it. This is M3's done condition; stop and check with the user here.
2. Add US3 (several terminals), then US4 and US5, then US6.
3. Polish, gates, and the quickstart walk with the user.
