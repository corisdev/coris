# Contract: core API

Names and behaviour are the contract. No GPUI, `alacritty_terminal`, `vte` or `portable-pty` type appears in a public signature (constitution I, V). The existing `Pty` trait in `coris_terminal` is removed: it has one implementation and no second use (constitution VI).

## `coris_terminal`

```rust
pub const SCROLLBACK_LINES: usize = 10_000;

pub struct TerminalId(pub u64);
pub struct TerminalSize { pub rows: u16, pub cols: u16, pub cell_width: u16, pub cell_height: u16 }
pub struct SpawnCommand { pub program: Option<String>, pub args: Vec<String>, pub cwd: Option<PathBuf>, pub env: BTreeMap<String, String> }
pub enum ExitState { Code(i32), Signal(String) }
pub struct Rgb { pub r: u8, pub g: u8, pub b: u8 }
pub struct Palette { pub ansi: [Rgb; 16], pub foreground: Rgb, pub background: Rgb, pub cursor: Rgb, pub selection: Rgb }

/// The configured program and args (a bare name looked up on PATH), else the first executable of:
/// $SHELL, the account's login shell, zsh/bash/fish from /etc/shells or PATH, /bin/sh; as a login shell.
pub fn resolve_shell(configured: Option<&str>, args: &[String], probe: &ShellProbe) -> (PathBuf, Vec<String>);
pub struct ShellProbe { pub env_shell: Option<PathBuf>, pub account_shell: Option<PathBuf>, pub etc_shells: Vec<PathBuf>,
                        pub path_dirs: Vec<PathBuf>, pub is_executable: Box<dyn Fn(&Path) -> bool> }
impl ShellProbe { pub fn system() -> Self; }

impl Terminal {
    /// Spawns in a new PTY. `notify` is called from background threads after new
    /// output and after the child exits; it must be cheap and must not block.
    pub fn spawn(cmd: SpawnCommand, size: TerminalSize, palette: Palette,
                 notify: Arc<dyn Fn() + Send + Sync>) -> Result<Terminal, TerminalError>;
    pub fn id(&self) -> TerminalId;

    // Input
    pub fn write(&self, bytes: &[u8]);                 // queued to the writer thread; never blocks
    pub fn key(&self, key: Key, mods: Mods);           // encode_key with current modes, then write; scrolls to bottom
    pub fn text(&self, text: &str);                    // committed text (typing, IME); scrolls to bottom
    pub fn paste(&self, text: &str);                   // paste_bytes with current modes
    pub fn mouse(&self, event: MouseInput) -> bool;    // true when sent to the program (mouse reporting on)
    pub fn focus_changed(&self, focused: bool);        // CSI I / CSI O when focus reporting is on

    // View
    pub fn resize(&self, size: TerminalSize);          // PTY and grid; no-op when unchanged
    pub fn scroll(&self, lines: i32);                  // + up into history, - down; clamped
    pub fn scroll_to_bottom(&self);
    pub fn screen(&self) -> Screen;                    // snapshot (data-model.md)

    // Selection
    pub fn select_start(&self, at: Point, kind: SelectKind); // Simple | Word | Line
    pub fn select_update(&self, at: Point);
    pub fn clear_selection(&self);
    pub fn selected_text(&self) -> Option<String>;     // wrapped lines joined, trailing blanks trimmed

    // Process
    pub fn exit(&self) -> Option<ExitState>;
    pub fn foreground(&self) -> Foreground;            // { name: String, is_shell: bool }; name falls back to the shell's
    pub fn take_clipboard(&self) -> Option<String>;    // pending OSC 52 copy
}
impl Drop for Terminal { /* hang-up to the child, close the writer; threads end on EOF */ }

// Pure helpers, public for tests and for the UI
pub fn encode_key(key: Key, mods: Mods, modes: &Modes, option_as_meta: bool) -> Option<Vec<u8>>;
pub fn encode_mouse(event: &MouseInput, modes: &Modes) -> Option<Vec<u8>>;
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8>;
pub fn terminal_env() -> BTreeMap<String, String>;    // TERM, COLORTERM, TERM_PROGRAM(_VERSION), LANG fallback

pub enum Key { Char(char), Enter, Backspace, Tab, Escape, Up, Down, Left, Right, Home, End,
               PageUp, PageDown, Insert, Delete, F(u8) }
pub struct Mods { pub shift: bool, pub ctrl: bool, pub alt: bool }
pub struct MouseInput { pub kind: MouseKind, pub button: MouseButton, pub at: Point, pub mods: Mods }
pub struct Point { pub row: i32, pub col: u16 }        // screen row; negative = scrollback above the screen

#[derive(thiserror::Error)]
pub enum TerminalError { Spawn { program: String, message: String }, Io(std::io::Error) }
```

Rules:

- `spawn` with `cmd.program` `None` runs `resolve_shell(None, &[], &ShellProbe::system())`; the UI normally passes the program it resolved from the user settings.
- `spawn` sets `cwd` (home when `None`), merges `terminal_env()` and `cmd.env` over the inherited environment, and returns `Spawn` with the program name and the OS reason when the program cannot start (US5 scenario 3).
- Nothing in the crate logs input or output (FR-013); errors carry the program name and the OS message only.
- `screen()` holds the lock only to copy; it allocates the rows once per call.
- `ClipboardLoad` requests from the program are answered with nothing (R3).

## `coris_settings`

```rust
pub struct TerminalSettings { pub shell: Option<String>, pub args: Vec<String> }
// Settings.terminal; "terminal" added to USER_ONLY
```

## UI contract (`coris_ui`, internal)

| Element id | What |
|---|---|
| `terminal-view` | The Terminal tab body (kept from `003`, existing tests). |
| `terminal-bar` | The 30 high bar. |
| `terminal-chip-<n>` | Chip of the n-th terminal (0-based); `terminal-chip-close-<n>` its close mark. |
| `terminal-new` | The "+" in the bar. |
| `terminal-empty` / `terminal-empty-new` | "No terminal" body and its button. |
| `terminal-grid` | The drawn terminal element (key context `Terminal`). |

Actions (`terminal::`): `ShowTerminal` (``ctrl-` ``), `NewTerminal` (``ctrl-shift-` ``), `Copy`, `Paste`, `ScrollPageUp`, `ScrollPageDown`, `ScrollToTop`, `ScrollToBottom`; `NoAction` for `ctrl-s`, `ctrl-w`, `ctrl-shift-f`, `ctrl-enter` in the `Terminal` context on Linux (R13).

`Shell` gains a terminal factory field (`Rc<dyn Fn(SpawnCommand, TerminalSize, Palette, notify) -> Result<Terminal, TerminalError>>`) so window tests can run `cat` instead of the user's shell.
