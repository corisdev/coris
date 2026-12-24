# Implementation Plan: Terminal

**Branch**: `feat/020-terminal` | **Date**: 2026-12-12 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/020-terminal/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `fc62caf` (`screens/Main.dc.html`, center column, Terminal tab). Current with the design repository's `origin/main`.

## Summary

Milestone M3. The Terminal tab's sample lines become running terminals. Everything that is not drawing lives in `coris_terminal` and is tested without a window:

- `coris_terminal`: `Terminal` spawns a program in a PTY (`portable-pty`), feeds its output to an emulator (`alacritty_terminal`'s `Term`) on a reader thread, writes input through a writer thread, and reports the exit from a waiter thread. It hands the UI a plain `Screen` snapshot with colours already resolved from a `Palette`, plus the pure encoders for keys, mouse and paste. It also reports the foreground program (`sysinfo`) for chip labels and the close question.
- `coris_settings`: `[terminal] shell` and `args`, user layer only.
- `coris_ui`: a `terminal_view` element that measures cells, resizes the PTY and paints backgrounds, text runs, selection and cursor; a `terminals` module with the terminal list, the bar of chips, "+", "No terminal", the close and quit questions, key bindings and the IME input handler. The sample terminal in `chat.rs` and `sample::TERMINAL_*` are removed.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: New in `[workspace.dependencies]`, used only by `coris_terminal`: `portable-pty = "0.9"`, `alacritty_terminal = { version = "0.26", default-features = false }`, `sysinfo = { version = "0.31", default-features = false, features = ["system"] }` (already in `Cargo.lock` through GPUI), `nix = { version = "0.28", default-features = false, features = ["user"] }` (the version `portable-pty` already pulls in; for the account's login shell, R11). `coris_ui` gains a dependency on `coris_terminal` (allowed by the crate graph in `docs/ARCHITECTURE.md`).

**Storage**: None. Terminals are not persisted (FR-016).

**Testing**: `coris_terminal` integration tests that spawn `/bin/sh` in a PTY with a notify-based wait and timeout; table tests for `encode_key`, `encode_mouse`, `paste_bytes`, `Palette::indexed`, `resolve_shell`; `coris_settings` user-only test for `[terminal]`; `#[gpui_kit::test]` window tests with a `cat` terminal factory; manual walk in quickstart.md (SC-001 runs `claude`).

**Target Platform**: macOS and Linux desktop

**Project Type**: Desktop application, Cargo workspace; touches `crates/coris_terminal`, `crates/coris_settings`, `crates/coris_ui`, the root `Cargo.toml` and `docs/ARCHITECTURE.md`.

**Performance Goals**: prompt in < 500 ms (SC-002); echo in the next frame (SC-003); window responsive within 200 ms under a 100 MB flood (SC-004): reader batches of 64 KiB under a fair lock, one repaint per frame (R2).

**Constraints**: No GPUI and no library types in `coris_terminal`'s API; `unsafe` forbidden; no process started without a user action; input and output never logged.

**Scale/Scope**: A handful of terminals per window, 10,000 lines of scrollback each, grids up to about 60 × 250.

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass: PTY, emulation, encoders and process lookup are in `coris_terminal`; `coris_ui` draws a `Screen` and forwards input. |
| II. Core logic tested | Pass: every public function of contracts/core-api.md has a test task; PTY behaviour is tested with `/bin/sh`. |
| III. Untrusted repositories | Pass: no terminal starts on open (FR-012); the shell comes from the user layer only (FR-011, `USER_ONLY`); programs cannot read the clipboard (R3). Starting the user's shell in a folder after a click is the user's action, as in any terminal. |
| IV. No credentials | Pass: Coris stores nothing; agent CLIs keep their own logins; no logging of terminal I/O (FR-013). |
| V. Library types behind ours | Pass: `Screen`, `Cell`, `Rgb`, `Key`, `Mods`, `MouseInput`, `ExitState` are ours; `Term`, `vte`, `MasterPty` and `sysinfo` stay private. |
| VI. Simplicity | Pass with one removal: the speculative `Pty` trait (one implementation) goes. Four dependencies, each used in this change; `sysinfo` and `nix` cost no new build since GPUI and `portable-pty` already compile them. |

Re-checked after design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/020-terminal/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   └── core-api.md
└── tasks.md             # /speckit-tasks
```

### Source Code

```text
crates/coris_terminal/Cargo.toml          # portable-pty, alacritty_terminal, sysinfo, thiserror
crates/coris_terminal/src/lib.rs          # Terminal, SpawnCommand, TerminalSize, ExitState, errors, resolve_shell, terminal_env
crates/coris_terminal/src/screen.rs       # Screen, Cell, CellFlags, CursorView, Modes, Palette, Rgb, snapshot from Term
crates/coris_terminal/src/input.rs        # Key, Mods, encode_key, MouseInput, encode_mouse, paste_bytes
crates/coris_terminal/src/process.rs      # reader, writer, waiter threads; Listener; foreground lookup
crates/coris_terminal/tests/pty.rs        # /bin/sh integration tests
crates/coris_settings/src/lib.rs          # TerminalSettings, Settings.terminal, USER_ONLY += "terminal"
crates/coris_ui/Cargo.toml                # coris_terminal
crates/coris_ui/src/terminal_view.rs      # the grid Element: measure, resize, paint, mouse, IME input handler
crates/coris_ui/src/terminals.rs          # TerminalList on Shell, bar and chips, "+", empty state, close/quit questions, actions, key bindings
crates/coris_ui/src/theme.rs              # One Dark Pro terminal palette
crates/coris_ui/src/chat.rs               # CenterTab::Terminal renders terminals; sample terminal removed
crates/coris_ui/src/sample.rs             # TERMINAL_TABS, TERMINAL_LINES removed
crates/coris_ui/src/editing.rs            # begin_quit asks about busy terminals after the editors
crates/coris_ui/src/dialog.rs             # close_terminal(), quit_with_terminals() in the 013 style
crates/coris_ui/src/lib.rs                # Shell fields, init of bindings, folder for a new terminal (FR-017)
Cargo.toml                                # workspace dependencies
docs/ARCHITECTURE.md                      # dependency table: terminal crates in use, sysinfo; M3 progress
```

**Structure Decision**: no new crate. `coris_terminal` already exists for this purpose; the UI is split into a drawing element and a list/bar module, like `editor.rs`/`editing.rs` in `018`.

## Phases

1. **Core**: dependencies, `resolve_shell`, `terminal_env`, `Palette`, encoders (pure, table tests first), then `Terminal` with threads and `Screen`, then `/bin/sh` integration tests (R14).
2. **Settings**: `[terminal]`, user-only test.
3. **UI, MVP (US1 + US2)**: one terminal in the Terminal tab: element, resize, keys, IME, colours, cursor, bracketed paste; done when `claude` runs (SC-001).
4. **UI, several terminals (US3)**: chips, "+", switching, close mark, close question, empty state, flood check.
5. **UI, scrollback and clipboard (US4)**, **exit handling (US5)**, **shell setting (US6)**, quit question.
6. **Polish**: remove the sample, ARCHITECTURE update, spec Status and Deviations, quickstart walk.

## Complexity Tracking

No violations.
