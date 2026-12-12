# Data Model: Terminal

All types are in `coris_terminal` unless marked `coris_ui` or `coris_settings`. None is persisted (FR-016).

## TerminalSettings (`coris_settings`)

`Settings.terminal`, key `[terminal]`, user layer only (added to `USER_ONLY`).

| Field | Type | Default | Rule |
|---|---|---|---|
| `shell` | `Option<String>` | `None` | `None`: `$SHELL`, the account's shell, the first installed of zsh/bash/fish, then `/bin/sh` (R11). A bare name is looked up on `PATH`. |
| `args` | `Vec<String>` | `[]` | Used only when `shell` is set; with the default shell the args are `["-l"]`. |

A `[terminal]` table in a workspace or project layer is ignored (existing `USER_ONLY` behaviour, tested).

## SpawnCommand (exists, extended)

| Field | Type | Note |
|---|---|---|
| `program` | `Option<String>` | `None`: `spawn` uses `resolve_shell(None, &[], &ShellProbe::system())`. The UI normally passes the resolved program, so settings are read by the UI, not by `spawn`. |
| `args` | `Vec<String>` | |
| `cwd` | `Option<PathBuf>` | `None`: home directory. Chosen by the UI (FR-017). |
| `env` | `BTreeMap<String, String>` | Added on top of the inherited environment and the `TERM*` variables (FR-003). |

`fn resolve_shell(configured: Option<&str>, args: &[String], probe: &ShellProbe) -> (PathBuf, Vec<String>)` — pure over `ShellProbe { env_shell, account_shell, etc_shells, path_dirs, is_executable }`, tested with fakes; `ShellProbe::system()` fills it from the machine.

## TerminalSize (exists)

`rows`, `cols` (u16, both ≥ 1; smaller values are clamped). Pixel size is passed too (`cell_width`, `cell_height` as u16 px) for programs that ask (`TextAreaSizeRequest`, `TIOCGWINSZ` pixel fields).

## Terminal

One running or exited program in a PTY.

| Field (private) | Meaning |
|---|---|
| `id: TerminalId` | `u64`, unique per process run, from a process-wide `AtomicU64`. |
| `term: Arc<FairMutex<Term<Listener>>>` | Screen, scrollback (10,000 lines), modes. |
| `writer: mpsc::Sender<Vec<u8>>` | To the writer thread. |
| `master: Box<dyn MasterPty>` | For resize and `process_group_leader`. |
| `shell_pid: u32` | The spawned child's pid. |
| `killer: Box<dyn ChildKiller>` | Hang-up on drop. |
| `exit: Arc<Mutex<Option<ExitState>>>` | Set by the waiter thread. |
| `clipboard: Arc<Mutex<Option<String>>>` | Pending OSC 52 copy. |
| `palette: Palette` | For colour resolution and colour queries. |

**State**:

```text
Running ──(child exits)──► Exited(ExitState)
   │                           │
   └──────(drop / close)───────┴──► gone (threads end on EOF; SIGHUP sent if still running)
```

`ExitState = Code(i32) | Signal(String)`. The UI closes the terminal on `Code(0)` (FR-010) and otherwise shows "Process exited with code N" (or "… with signal NAME").

## Screen (snapshot for drawing)

| Field | Type |
|---|---|
| `rows` | `Vec<Vec<Cell>>`, exactly `size.rows` × `size.cols` |
| `cursor` | `Option<CursorView { row, col, shape: Block \| Underline \| Beam }>` (`None` when hidden or scrolled out) |
| `selection` | `Option<(Point, Point)>` in screen coordinates, inclusive, normalised |
| `display_offset` | `usize`, lines scrolled back |
| `modes` | `Modes { app_cursor, bracketed_paste, mouse: MouseMode, sgr_mouse, alt_screen, alternate_scroll, focus_reporting }` |

`Cell { ch: char, zerowidth: SmallString (combining marks), fg: Rgb, bg: Rgb, flags: CellFlags }` with `CellFlags` = bold, italic, underline (single/double/curly collapsed to one), strikeout, dim, wide, wide_spacer. Inverse and hidden are applied while copying (fg/bg swapped, ch replaced by space).

## Palette

`ansi: [Rgb; 16]`, `foreground`, `background`, `cursor`, `selection: Rgb` (+ alpha in the UI). `fn indexed(&self, i: u8) -> Rgb` covers 0–255 (16 from `ansi`, 216 cube, 24 greys).

## TerminalList (`coris_ui`)

Per window (inside `Shell`): `terminals: Vec<TerminalTab>`, `active: Option<TerminalId>`, `bar_scroll: ScrollHandle`.

`TerminalTab { terminal: Terminal, label: SharedString, busy: bool, focus: FocusHandle }` — `label` and `busy` refreshed by the one-second poll (R10).

Rules:

- Adding: appended, becomes active (US3-1).
- Closing the active: the previous chip becomes active, else the next; none left → "No terminal" body (US3-6).
- `Code(0)` exit → removed as a close without asking.
- Selecting the Terminal tab with an empty list starts one only while `started_once` is false (FR-002). Once a terminal has been started in this window, closing the last one leaves the list empty, and only "+" or "New terminal" starts another.
