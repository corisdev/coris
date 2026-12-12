# Research: Terminal

Versions checked on crates.io on 2026-12-12: `alacritty_terminal` 0.26.0 (edition 2024, MSRV 1.85), `portable-pty` 0.9.0, `sysinfo` 0.31.4 (already in `Cargo.lock` through GPUI). The pinned toolchain is 1.100.1.

## R1: Who owns the pseudo-terminal

**Decision**: `portable-pty` 0.9 opens the PTY and spawns the child (`native_pty_system().openpty`, `slave.spawn_command`). `alacritty_terminal` is used only for emulation: `Term<L>` and the `vte::ansi::Processor` it re-exports. Its own `tty` module and `EventLoop` are not used.

**Rationale**: `docs/ARCHITECTURE.md` names both crates. `portable-pty` gives safe calls for what this feature needs and `alacritty_terminal::tty` does not expose safely: `MasterPty::process_group_leader()` (the foreground process group, for chips and the close question), `Child::try_wait`/`wait` with an `ExitStatus` that carries code or signal, `clone_killer`, and a blocking `Read` and `Write` split. It also supports Windows (ConPTY), so it does not make that platform harder (constitution, Quality Gates). `unsafe` stays forbidden: no `libc::tcgetpgrp` calls of ours.

**Alternatives**: `alacritty_terminal::tty` + `EventLoop` (Zed's path): fewer threads of ours, but the foreground group and child status would need `rustix`/`libc` calls on the raw fd, and its event loop owns the `Term` lock policy. A hand-written PTY with `rustix-openpty`: more code for no gain.

## R2: Threads and the flow of output

**Decision**: per terminal, three plain threads in `coris_terminal`:

1. **Reader**: blocking `read` of up to 64 KiB from the master; locks the `Term` (`parking_lot`-style fair mutex: `alacritty_terminal::sync::FairMutex`), feeds the bytes to the `Processor`, unlocks, then calls the `notify` callback once per read. On EOF it stops.
2. **Writer**: owns the master writer; receives byte buffers on a `std::sync::mpsc` channel and writes them. Keys, pastes and the emulator's replies (`Event::PtyWrite`, device status, colour requests) all go through it, so a program that does not read stdin never blocks the UI thread.
3. **Waiter**: `child.wait()`; stores the exit status and calls `notify`.

`notify` is a `Fn() + Send + Sync` given by the caller. `coris_ui` passes one that sends `()` on a `futures` unbounded channel; a task on the window's executor drains every pending message and then calls `cx.notify()` once, so a flood produces at most one repaint per frame (SC-004). The UI thread holds the `Term` lock only while it copies the visible screen (R4).

**Rationale**: matches the existing watcher pattern (`futures` channel into the window, `001`). Reader batches of 64 KiB keep lock hold short; the fair mutex keeps the UI from starving behind the reader during `yes`.

**Alternatives**: async I/O (`smol`/`polling`): no benefit for a handful of terminals and makes the core crate depend on an executor. Feeding bytes on the UI thread: floods would freeze the window.


**Observed (T029)**: `ctrl_c_stops_a_flood_of_output_quickly` in `crates/coris_terminal/tests/pty.rs` runs `yes` for 2 s; reading the screen stays under 200 ms and Ctrl C ends the program in under 200 ms. No cap on the reader's lock hold was needed.

## R3: Emulation settings

**Decision**: `Term::new(Config { scrolling_history: 10_000, ..Default::default() }, &size, listener)`. The listener (our `EventListener` impl, private) handles:

| Event | Handling |
|---|---|
| `Wakeup` | ignored (the reader already notifies) |
| `PtyWrite(s)` | sent to the writer |
| `ColorRequest(i, f)` | answered from the palette (R6) through the writer |
| `TextAreaSizeRequest(f)` | answered from the current size |
| `ClipboardStore(_, s)` | kept as a pending clipboard write; the UI writes it to the system clipboard (OSC 52 copy, used by some CLIs) |
| `ClipboardLoad` | refused: a program cannot read the clipboard (constitution III) |
| `Title`, `ResetTitle`, `Bell`, `MouseCursorDirty`, `CursorBlinkingChange` | ignored in this feature (spec edge cases) |
| `ChildExit`, `Exit` | ignored; the waiter thread is the source of truth |

**Rationale**: the spec makes the chip follow the foreground program, not the title; reading the clipboard from a program is a known exfiltration path.

## R4: Snapshot for drawing

**Decision**: `Terminal::screen(&self) -> Screen`, our own plain type: rows of cells for the visible area at the current scroll offset (char, zero-width marks, fg and bg as RGB, flags: bold, italic, underline, strikeout, inverse already applied, dim, wide, wide spacer), the cursor (position, shape, visible), the selection as cell ranges, the display offset and the modes the UI needs (`mouse_reporting`, `bracketed_paste`, `alt_screen`, `app_cursor`, `focus_reporting`). Colours are resolved in the core from a `Palette` passed in (R6), so the UI never sees `alacritty_terminal` types (constitution V, FR-014).

A 50 × 200 screen is 10,000 cells; copying it under the lock takes well under a millisecond.

**Alternatives**: exposing `RenderableContent` (leaks the library); caching per line with damage tracking (later, if profiling says so).

## R5: Drawing in GPUI

**Decision**: a custom `Element` in `coris_ui::terminal_view` that, in `prepaint`, measures the cell from the mono font (advance of "m" at 13 px; line height 21 from the design) and computes rows and columns from its bounds minus the design padding (14 / 18); it calls `Terminal::resize` when they change (FR-006). In `paint` it draws, per row: background quads for runs of equal bg; text by runs of equal style shaped with `window.text_system().shape_line`, each run painted at `x = column × cell width`. A run is broken at every non-ASCII cell, so wide characters, emoji and fallback-font glyphs are placed at their own cell and the grid never drifts (US1 scenario 7). Cursor: a block of one cell in `foreground-bright` with its glyph redrawn in `background` when focused; a one-pixel hollow box of one cell when not (spec Deviations). Combining marks (`Cell.zerowidth`) are appended to the base char before shaping, so they compose in the same cell. Selection: quads in the theme's selection colour under the text.

**Rationale**: this is the approach of Zed's terminal element, which GPUI was built for. A `div` per cell would be 10,000 elements per frame.

## R6: Colours

**Decision**: a `Palette { ansi: [Rgb; 16], foreground, background, cursor, selection }` in `coris_terminal`, filled by `coris_ui::theme` with the One Dark Pro terminal colours (from the upstream theme's `terminal.ansi*` keys, copied into `theme.rs` with a comment naming the source file and commit) and the theme's `background` and `foreground`. Indexed colours 16–255 are the standard xterm cube and grey ramp, computed. Bold does not brighten colours (modern default).

**Rationale**: the design has no terminal palette (spec Assumptions); `one_dark_pro.json` in `coris_ui` holds only syntax colours today.

## R7: Keyboard encoding

**Decision**: `coris_terminal::input::encode_key(Key, Mods, Modes) -> Option<Vec<u8>>` with our own `Key` enum (named keys plus `Char(char)`). It covers: printable text, Enter (`\r`), Backspace (`\x7f`), Tab and Shift Tab (`\x1b[Z`), Esc, arrows (CSI or SS3 in application cursor mode), Home/End, Insert/Delete, Page Up/Down, F1–F12, xterm modifier parameters (`\x1b[1;5A` for Ctrl Up), Ctrl + letter and the Ctrl symbols (`@[\]^_`), Alt as an ESC prefix on Linux and with Option only when the platform says so (macOS default: Option types characters, spec Assumptions). Shift Page Up/Down and Shift Home/End scroll the view and are not sent. `coris_ui` maps a GPUI `Keystroke` to `Key` + `Mods`; text that comes through the input handler (IME commits, dead keys) is sent as UTF-8 bytes. The kitty keyboard protocol is out of scope.

Shift Enter sends `\r`, as Terminal.app does; Coris does not invent a sequence for it. Claude Code's `/terminal-setup` and its `\` + Enter fallback cover multi-line input.

**Rationale**: pure function, fully unit-tested (SC-005); mirrors Zed's `mappings/keys.rs` table and xterm's documentation.

## R8: Mouse and scrolling

**Decision**: `encode_mouse(event, cell, Modes) -> Option<Vec<u8>>` in the core for SGR (1006) and the normal X10/1000/1002/1003 encodings. When the program asked for mouse events and Shift is not held, clicks, drags and wheel go to it; otherwise the UI selects (drag: simple, double click: word by the library's semantic search, triple click: line) and the wheel scrolls the scrollback (3 lines per notch, trackpad pixels accumulated to lines). On the alternate screen without mouse reporting, the wheel sends Up/Down arrows (alternate scroll mode), as xterm and Terminal.app do.

## R9: Copy and paste

**Decision**: copy is `Term::selection_to_string` (it joins wrapped lines and trims trailing blanks, US4 scenario 5). Paste: text is normalised (`\r\n` and `\n` become `\r`), wrapped in `\x1b[200~ … \x1b[201~` when bracketed paste is on, and escape bytes inside a bracketed paste are stripped so a paste cannot end the bracket early. Bindings in the `Terminal` key context: `cmd-c`/`cmd-v` on macOS, `ctrl-shift-c`/`ctrl-shift-v` on Linux. Cmd C with no selection does nothing.

## R10: Foreground program and the chip label

**Decision**: every second while a terminal is visible in the bar, and on demand before a close, `coris_terminal` reads `process_group_leader()` from the master and looks up that pid's name with `sysinfo` (`System::refresh_processes_specifics` for that pid only, name only). The chip shows that name; when the leader is the shell's own pid, the shell is "at its prompt" and closing does not ask (FR-009). If the lookup fails, the label stays the shell's name.

**Rationale**: `sysinfo` is already compiled into the app through GPUI (same version, `default-features = false, features = ["system"]`), safe and works on macOS and Linux. Reading `/proc` would only work on Linux; `libproc` only on macOS.

**Alternatives**: parsing the OSC title (programs set it inconsistently; the design shows program names); running `ps` (a child process per poll).

## R11: Shell resolution and environment

**Decision**: `[terminal] shell` and `args` (user layer only: `USER_ONLY` gains `"terminal"`). Default: the first candidate that exists and is executable, in this order: (1) `$SHELL`; (2) the account's login shell from the password database (`nix::unistd::User::from_uid(getuid()).shell`, a safe API; covers macOS Directory Services and Linux `/etc/passwd`, NSS included); (3) the first of `zsh`, `bash`, `fish` listed in `/etc/shells`, else found on `PATH` (plus `/opt/homebrew/bin` and `/usr/local/bin` on macOS, which a GUI app's `PATH` lacks); (4) `/bin/sh`. It is started as a login shell (`-l` for sh-compatible shells, fish and nu included; `argv[0]` stays the program path). Environment: Coris's own, plus `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=Coris`, `TERM_PROGRAM_VERSION=<crate version>`; `LANG` is set to `en_US.UTF-8` only when neither `LANG` nor `LC_ALL`/`LC_CTYPE` is set (macOS apps launched from Finder have none, and CLIs then print `?` for non-ASCII).

**Rationale**: the user asked (2026-12-12) that an installed zsh or similar is always used. `$SHELL` alone is not enough: an app started from the Dock, from a `.desktop` launcher or by a service manager can run without it, and a missing or stale `$SHELL` (a removed Homebrew fish) must not silently drop to `/bin/sh`. `nix` 0.28 is already compiled for `portable-pty`; adding its `user` feature brings the password lookup without `unsafe`. A configured bare name (`shell = "fish"`) is resolved on the same `PATH` list. Only absolute `PATH` entries are searched: `.`, empty and relative entries would resolve against Coris's working directory, which may be inside a repository (constitution III). The candidate check (`exists` and executable bit) and the order are a pure function over injected inputs, so tests do not depend on the machine.

**Alternatives**: `$SHELL` then `/bin/sh` (rejected: loses the user's shell when `$SHELL` is missing); running `dscl`/`getent` (a child process per terminal); asking the login shell for its environment (`$SHELL -l -c env`, as VS Code does for its own environment) is a different problem and not needed here, since the terminal itself runs the login shell.

## R12: Closing and quitting

**Decision**: closing a terminal drops it: the writer channel closes, the killer sends SIGHUP to the shell's pid only (`ChildKiller::kill` on Unix, checked in `portable-pty` 0.9 `src/lib.rs`), the kernel sends SIGHUP to the foreground process group when the controlling process exits and the master closes, and the threads end on EOF. Before closing, `Terminal::foreground().is_shell` (foreground leader = shell pid) decides whether the `013` dialog asks. `Shell::begin_quit` (from `018`) first asks the editors, then, if any terminal is busy, shows one "Quit Coris? 1 terminal has a running program." / "Quit Coris? N terminals have a running program." dialog; Quit closes the window and every terminal with it.

## R13: Key bindings that collide

**Decision**: the terminal view sets the key context `Terminal`. Bindings that Coris registers with `ctrl` on Linux (`ctrl-s`, `ctrl-w`, `ctrl-shift-f`, `ctrl-enter`) are bound to `NoAction` in the `Terminal` context, so the keystroke falls through to the view's `on_key_down` and reaches the program (FR-005). Cmd chords on macOS never go to the program, so they need no override. Rule for later features: any new `ctrl-*` binding in a context above `Terminal` is added to this `NoAction` list, and a window test checks that no `ctrl` + letter binding other than `ctrl-shift-c`/`ctrl-shift-v` matches in the `Terminal` context on Linux. New actions: `terminal::{NewTerminal, ShowTerminal, Copy, Paste, ScrollPageUp, ScrollPageDown}`; ``ctrl-` `` shows the Terminal tab and ``ctrl-shift-` `` opens a new terminal (spec Assumptions).

## R14: Testing without a window

**Decision**: `coris_terminal` integration tests spawn `/bin/sh -c '<script>'` in a PTY (macOS and Linux CI both have it) and wait on the notify callback with a timeout: echo of input, colour SGR to RGB, alternate screen enter and leave, resize reported by `stty size`, bracketed paste wrapping (`printf '\e[?2004h'`, then paste), exit code and signal, `busy()` while `sleep 5` runs. Pure functions (`encode_key`, `encode_mouse`, `paste_bytes`, palette indexing) get table tests. `coris_ui` gets `#[gpui_kit::test]` window tests with a fake terminal factory (a test `SpawnCommand` running `cat`) for: tab selection starts one terminal, "+" adds a chip, chip switch, close without asking, last close shows "No terminal". SC-001 (`claude`) is in the quickstart walk.
