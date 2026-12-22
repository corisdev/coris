//! Embedded terminal: a PTY plus terminal emulation.
//!
//! Used for ordinary shells and for running agent CLIs (`claude`, `codex`)
//! directly. Built on `portable-pty` (the PTY and the child) and
//! `alacritty_terminal` (emulation only); their types stay inside this crate.
//! See `specs/020-terminal`.

mod input;
mod process;
mod screen;
mod shell;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use alacritty_terminal::Term;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, TermMode};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

pub use input::{
    Key, Mods, MouseButton, MouseInput, MouseKind, encode_key, encode_mouse, paste_bytes,
};
pub use screen::{
    Cell, CellFlags, CursorShapeView, CursorView, Modes, MouseMode, Palette, Point, Rgb, Screen,
};
pub use shell::{ShellProbe, login_environment, login_path, resolve_shell, terminal_env};

use process::{Listener, Notify};

/// Lines of history kept per terminal.
pub const SCROLLBACK_LINES: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TerminalId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    pub rows: u16,
    pub cols: u16,
    /// Pixel size of one cell, for programs that ask.
    pub cell_width: u16,
    pub cell_height: u16,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self {
            rows: 24,
            cols: 80,
            cell_width: 8,
            cell_height: 16,
        }
    }
}

impl TerminalSize {
    fn clamped(self) -> Self {
        Self {
            rows: self.rows.max(1),
            cols: self.cols.max(1),
            ..self
        }
    }
}

/// What to run in a new terminal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpawnCommand {
    /// Program to run; `None` runs the user's shell as `resolve_shell` picks it.
    pub program: Option<String>,
    pub args: Vec<String>,
    /// `None` starts in the home directory.
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitState {
    Code(i32),
    Signal(String),
}

#[derive(Debug, thiserror::Error)]
pub enum TerminalError {
    #[error("failed to start `{program}`: {message}")]
    Spawn { program: String, message: String },
    #[error("terminal I/O: {0}")]
    Io(#[from] std::io::Error),
}

/// How a mouse selection grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectKind {
    Simple,
    Word,
    Line,
}

/// The program in the foreground of a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foreground {
    pub name: String,
    /// The shell itself, at its prompt.
    pub is_shell: bool,
}

struct GridSize {
    rows: usize,
    cols: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// One running or exited program in a PTY.
pub struct Terminal {
    id: TerminalId,
    term: Arc<FairMutex<Term<Listener>>>,
    writer: Sender<Vec<u8>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    shell_pid: u32,
    shell_name: String,
    exit: Arc<Mutex<Option<ExitState>>>,
    clipboard: Arc<Mutex<Option<String>>>,
    size: Arc<Mutex<TerminalSize>>,
    palette: Palette,
    /// The cell where the current selection started.
    anchor: Mutex<Point>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Terminal {
    /// Starts `cmd` in a new PTY. `notify` is called from background threads
    /// after new output and after the child exits; it must be cheap and must
    /// not block.
    pub fn spawn(
        cmd: SpawnCommand,
        size: TerminalSize,
        palette: Palette,
        notify: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Terminal, TerminalError> {
        let size = size.clamped();
        let (program, args) = match cmd.program {
            Some(program) => (PathBuf::from(program), cmd.args),
            None => resolve_shell(None, &[], &ShellProbe::system()),
        };
        let program_name = program.display().to_string();
        let fail = |message: String| TerminalError::Spawn {
            program: program_name.clone(),
            message,
        };

        let pair = open_pty(size).map_err(fail)?;
        let mut builder = CommandBuilder::new(&program);
        builder.args(&args);
        let cwd = cmd
            .cwd
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from));
        if let Some(cwd) = cwd {
            builder.cwd(cwd);
        }
        for (k, v) in terminal_env().into_iter().chain(cmd.env) {
            builder.env(k, v);
        }
        let child = pair
            .slave
            .spawn_command(builder)
            .map_err(|e| fail(format!("{e:#}")))?;
        // Only the child holds the slave now, so its exit ends our reads.
        drop(pair.slave);
        let shell_pid = child.process_id().unwrap_or(0);
        let killer = child.clone_killer();
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| fail(format!("{e:#}")))?;
        let sink = pair
            .master
            .take_writer()
            .map_err(|e| fail(format!("{e:#}")))?;

        let (tx, rx) = mpsc::channel();
        let exit = Arc::new(Mutex::new(None));
        let clipboard = Arc::new(Mutex::new(None));
        let shared_size = Arc::new(Mutex::new(size));
        let listener = Listener {
            writer: tx.clone(),
            palette: palette.clone(),
            size: shared_size.clone(),
            clipboard: clipboard.clone(),
        };
        let config = Config {
            scrolling_history: SCROLLBACK_LINES,
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(
            config,
            &GridSize {
                rows: usize::from(size.rows),
                cols: usize::from(size.cols),
            },
            listener,
        )));

        let notify: Notify = notify;
        let (reading, read) = mpsc::channel();
        {
            let term = term.clone();
            let notify = notify.clone();
            std::thread::spawn(move || process::reader(reader, term, notify, reading));
        }
        std::thread::spawn(move || process::writer(sink, rx));
        {
            let exit = exit.clone();
            std::thread::spawn(move || process::waiter(child, exit, notify, read));
        }

        Ok(Terminal {
            id: TerminalId(NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            term,
            writer: tx,
            master: Mutex::new(pair.master),
            killer: Mutex::new(killer),
            shell_pid,
            shell_name: program
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or(program_name),
            exit,
            clipboard,
            size: shared_size,
            palette,
            anchor: Mutex::new(Point::default()),
        })
    }

    pub fn id(&self) -> TerminalId {
        self.id
    }

    /// The pid of the program that was started.
    pub fn pid(&self) -> u32 {
        self.shell_pid
    }

    // Input

    /// Queues bytes for the program; never blocks.
    pub fn write(&self, bytes: &[u8]) {
        let _ = self.writer.send(bytes.to_vec());
    }

    /// A key press. Sends it and shows the bottom of the screen.
    pub fn key(&self, key: Key, mods: Mods) {
        let modes = self.modes();
        if let Some(bytes) = encode_key(key, mods, &modes, !cfg!(target_os = "macos")) {
            self.scroll_to_bottom();
            self.write(&bytes);
        }
    }

    /// Committed text (typing, input methods).
    pub fn text(&self, text: &str) {
        self.scroll_to_bottom();
        self.write(text.as_bytes());
    }

    pub fn paste(&self, text: &str) {
        let bracketed = self.modes().bracketed_paste;
        self.scroll_to_bottom();
        self.write(&paste_bytes(text, bracketed));
    }

    /// Sends a mouse event when the program asked for them; returns whether
    /// it did.
    pub fn mouse(&self, event: MouseInput) -> bool {
        match encode_mouse(&event, &self.modes()) {
            Some(bytes) => {
                self.write(&bytes);
                true
            }
            None => false,
        }
    }

    pub fn focus_changed(&self, focused: bool) {
        if self.modes().focus_reporting {
            self.write(if focused { b"\x1b[I" } else { b"\x1b[O" });
        }
    }

    // View

    /// Changes the grid and tells the program. Does nothing when unchanged.
    pub fn resize(&self, size: TerminalSize) {
        let size = size.clamped();
        {
            let mut current = lock(&self.size);
            if *current == size {
                return;
            }
            *current = size;
        }
        let _ = lock(&self.master).resize(pty_size(size));
        self.term.lock().resize(GridSize {
            rows: usize::from(size.rows),
            cols: usize::from(size.cols),
        });
    }

    pub fn size(&self) -> TerminalSize {
        *lock(&self.size)
    }

    /// Positive scrolls up into history, negative down.
    pub fn scroll(&self, lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(lines));
    }

    pub fn scroll_to_top(&self) {
        self.term.lock().scroll_display(Scroll::Top);
    }

    /// Whether the view is scrolled up into the history.
    pub fn scrolled_back(&self) -> bool {
        self.term.lock().grid().display_offset() > 0
    }

    pub fn scroll_to_bottom(&self) {
        self.term.lock().scroll_display(Scroll::Bottom);
    }

    /// Forgets the history and the screen but the line the cursor is on,
    /// which moves to the top, as VS Code's Clear. A full-screen program's
    /// screen is its own: nothing changes.
    pub fn clear(&self) {
        let mut term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        term.selection = None;
        let grid = term.grid_mut();
        // The first row of the cursor's line, when it wraps.
        let mut top = grid.cursor.point.line;
        let last = grid.last_column();
        while top > Line(0) && grid[top - 1i32][last].flags.contains(Flags::WRAPLINE) {
            top -= 1;
        }
        let rows = Line(grid.screen_lines() as i32);
        grid.scroll_up(&(Line(0)..rows), top.0 as usize);
        grid.cursor.point.line -= top;
        let below = grid.cursor.point.line + 1;
        if below < rows {
            grid.reset_region(below..);
        }
        grid.clear_history();
    }

    pub fn modes(&self) -> Modes {
        Modes::from_term(*self.term.lock().mode())
    }

    /// A copy of what is on screen now.
    pub fn screen(&self) -> Screen {
        let term = self.term.lock();
        let content = term.renderable_content();
        let rows = usize::from(lock(&self.size).rows);
        let cols = usize::from(lock(&self.size).cols);
        let offset = content.display_offset;
        let blank = screen::view_cell(&Default::default(), &self.palette);
        let mut grid = vec![vec![blank; cols]; rows];
        for indexed in content.display_iter {
            let row = indexed.point.line.0 + offset as i32;
            let col = indexed.point.column.0;
            if (0..rows as i32).contains(&row) && col < cols {
                grid[row as usize][col] = screen::view_cell(indexed.cell, &self.palette);
            }
        }
        let cursor = screen::cursor_shape(content.cursor.shape).and_then(|shape| {
            let row = content.cursor.point.line.0 + offset as i32;
            let col = content.cursor.point.column.0;
            ((0..rows as i32).contains(&row) && col < cols).then_some(CursorView {
                row: row as u16,
                col: col as u16,
                shape,
            })
        });
        let selection = content.selection.map(|s| {
            (
                Point {
                    row: s.start.line.0 + offset as i32,
                    col: s.start.column.0 as u16,
                },
                Point {
                    row: s.end.line.0 + offset as i32,
                    col: s.end.column.0 as u16,
                },
            )
        });
        Screen {
            rows: grid,
            cursor,
            selection,
            display_offset: offset,
            modes: Modes::from_term(content.mode),
        }
    }

    /// The last `n` non-trailing-blank lines, history and screen together,
    /// whatever the view is scrolled to. Trailing blanks on each line and
    /// blank lines at the end are dropped.
    pub fn last_lines(&self, n: usize) -> Vec<String> {
        let term = self.term.lock();
        let grid = term.grid();
        let mut lines: Vec<String> = Vec::new();
        let mut line = grid.bottommost_line();
        while lines.len() < n + 64 && line >= grid.topmost_line() {
            let mut text = String::new();
            for col in 0..grid.columns() {
                let cell = &grid[line][Column(col)];
                if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    text.push(cell.c);
                }
            }
            lines.push(text.trim_end().to_string());
            line -= 1;
        }
        while lines.first().is_some_and(String::is_empty) {
            lines.remove(0);
        }
        lines.truncate(n);
        lines.reverse();
        lines
    }

    // Selection

    pub fn select_start(&self, at: Point, kind: SelectKind) {
        *lock(&self.anchor) = at;
        let mut term = self.term.lock();
        let ty = match kind {
            SelectKind::Simple => SelectionType::Simple,
            SelectKind::Word => SelectionType::Semantic,
            SelectKind::Line => SelectionType::Lines,
        };
        let point = to_grid(&term, at);
        term.selection = Some(Selection::new(ty, point, Side::Left));
    }

    pub fn select_update(&self, at: Point) {
        let forward = at >= *lock(&self.anchor);
        let mut term = self.term.lock();
        let point = to_grid(&term, at);
        if let Some(selection) = term.selection.as_mut() {
            selection.update(point, if forward { Side::Right } else { Side::Left });
        }
    }

    pub fn clear_selection(&self) {
        self.term.lock().selection = None;
    }

    /// The selected text, wrapped lines joined and trailing blanks removed.
    pub fn selected_text(&self) -> Option<String> {
        self.term.lock().selection_to_string()
    }

    // Process

    pub fn exit(&self) -> Option<ExitState> {
        lock(&self.exit).clone()
    }

    /// The program in the foreground of this terminal.
    pub fn foreground(&self) -> Foreground {
        let leader = lock(&self.master)
            .process_group_leader()
            .and_then(|p| u32::try_from(p).ok())
            .filter(|&p| p != 0);
        let is_shell = leader.is_none_or(|p| p == self.shell_pid);
        let name = leader
            .filter(|_| !is_shell)
            .and_then(process_name)
            .unwrap_or_else(|| self.shell_name.clone());
        Foreground { name, is_shell }
    }

    /// Interrupts what runs in the terminal: SIGINT to the foreground
    /// process group, as Ctrl C at the keyboard does.
    pub fn interrupt(&self) {
        #[cfg(unix)]
        self.signal(nix::sys::signal::Signal::SIGINT);
        #[cfg(not(unix))]
        self.kill();
    }

    /// Ends what runs in the terminal: SIGKILL to the foreground process
    /// group and to the program that was started.
    pub fn kill(&self) {
        #[cfg(unix)]
        self.signal(nix::sys::signal::Signal::SIGKILL);
        let _ = lock(&self.killer).kill();
    }

    /// Signals the foreground process group, and the started program's group
    /// when that is another one.
    #[cfg(unix)]
    fn signal(&self, signal: nix::sys::signal::Signal) {
        use nix::sys::signal::killpg;
        use nix::unistd::Pid;
        if lock(&self.exit).is_some() {
            return;
        }
        let started = i32::try_from(self.shell_pid).ok().filter(|&p| p > 0);
        let foreground = lock(&self.master).process_group_leader().filter(|&p| p > 0);
        for group in [foreground, started.filter(|p| Some(*p) != foreground)]
            .into_iter()
            .flatten()
        {
            let _ = killpg(Pid::from_raw(group), signal);
        }
    }

    /// Text a program asked to put on the clipboard (OSC 52).
    pub fn take_clipboard(&self) -> Option<String> {
        lock(&self.clipboard).take()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if lock(&self.exit).is_none() {
            // Hang up the shell; the system hangs up its foreground programs.
            let _ = lock(&self.killer).kill();
        }
    }
}

/// Opens a PTY pair. On macOS, opening `/dev/ptmx` from several threads (or
/// processes) at once sometimes fails with the bogus errno -6, so calls in
/// this process are serialised and a failure is retried a few times in case
/// another process raced us.
fn open_pty(size: TerminalSize) -> Result<portable_pty::PtyPair, String> {
    static OPEN: Mutex<()> = Mutex::new(());
    let _guard = lock(&OPEN);
    let mut attempt = 0;
    loop {
        match native_pty_system().openpty(pty_size(size)) {
            Ok(pair) => return Ok(pair),
            Err(_) if attempt < 4 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(5 * attempt));
            }
            Err(e) => return Err(format!("{e:#}")),
        }
    }
}

fn pty_size(size: TerminalSize) -> PtySize {
    PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: size.cols.saturating_mul(size.cell_width),
        pixel_height: size.rows.saturating_mul(size.cell_height),
    }
}

fn to_grid(term: &Term<Listener>, at: Point) -> GridPoint {
    let line = at.row - term.grid().display_offset() as i32;
    let last = term.columns().saturating_sub(1);
    GridPoint::new(Line(line), Column(usize::from(at.col).min(last)))
}

fn process_name(pid: u32) -> Option<String> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), ProcessRefreshKind::new());
    let name = system.process(pid)?.name().to_string_lossy().into_owned();
    (!name.is_empty()).then_some(name)
}
