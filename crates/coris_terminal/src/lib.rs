//! Embedded terminal: a PTY plus terminal emulation.
//!
//! Used for ordinary shells and for running agent CLIs (`claude`, `codex`)
//! directly. Built on `portable-pty` (the PTY and the child) and
//! `alacritty_terminal` (emulation only); their types stay inside this crate.
//! See `specs/020-terminal`.

mod find;
mod groups;
mod input;
mod links;
mod process;
mod screen;
mod shell;
mod tap;
mod text;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use alacritty_terminal::Term;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Osc52, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

pub use find::{Finder, Found, Matches, Step};
pub use groups::{Group, MAX_IN_GROUP, MIN_COLUMNS, TerminalGroups};
pub use input::{
    Key, Mods, MouseButton, MouseInput, MouseKind, command_bytes, encode_key, encode_mouse,
    paste_bytes, quote_path,
};
pub use links::{Candidate, Link, LinkTarget, Named, Places, resolve};
pub use screen::{
    Cell, CellFlags, CursorShapeView, CursorView, Modes, MouseMode, Palette, Point, Rgb, Screen,
};
pub use shell::{
    ShellProbe, is_executable, login_environment, login_path, resolve_shell, terminal_env,
};
pub use tap::{Output, OutputReader, OutputTap, output_tap};
pub use text::{Span, plain_tail};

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
    /// A shell the user types in, not a program or a task: commands may be
    /// typed at its prompt ([`Terminal::at_prompt`]).
    pub shell: bool,
    /// Gets a copy of all the program prints ([`output_tap`], `076`).
    pub tap: Option<OutputTap>,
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

/// A screen and the program that writes to it: running or exited in a PTY,
/// or none, when the text comes from elsewhere ([`Terminal::output`]).
pub struct Terminal {
    id: TerminalId,
    term: Arc<FairMutex<Term<Listener>>>,
    source: Source,
    clipboard: Arc<Mutex<Option<String>>>,
    size: Arc<Mutex<TerminalSize>>,
    palette: Arc<Mutex<Palette>>,
    /// The cell where the current selection started.
    anchor: Mutex<Point>,
    start_folder: Option<PathBuf>,
    /// The view stands still while output arrives ([`Self::hold_view`]).
    held: Arc<AtomicBool>,
}

/// What writes to the screen.
enum Source {
    Program(Program),
    /// Text that is fed, with what is left of an unfinished sequence.
    Fed(Box<Mutex<Processor>>),
}

/// The program in the PTY.
struct Program {
    writer: Sender<Vec<u8>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    shell_pid: u32,
    path: PathBuf,
    shell_name: String,
    exit: Arc<Mutex<Option<ExitState>>>,
    started_as_shell: bool,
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
        if let Some(cwd) = &cwd {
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
        let palette = Arc::new(Mutex::new(palette));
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
        let held = Arc::new(AtomicBool::new(false));
        {
            let term = term.clone();
            let notify = notify.clone();
            let held = held.clone();
            let tap = cmd.tap;
            std::thread::spawn(move || process::reader(reader, term, held, tap, notify, reading));
        }
        std::thread::spawn(move || process::writer(sink, rx));
        {
            let exit = exit.clone();
            std::thread::spawn(move || process::waiter(child, exit, notify, read));
        }

        Ok(Terminal {
            id: TerminalId(NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            term,
            source: Source::Program(Program {
                writer: tx,
                master: Mutex::new(pair.master),
                killer: Mutex::new(killer),
                shell_pid,
                shell_name: program
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(program_name),
                path: program,
                exit,
                started_as_shell: cmd.shell,
            }),
            clipboard,
            size: shared_size,
            palette,
            anchor: Mutex::new(Point::default()),
            start_folder: cwd,
            held,
        })
    }

    /// A screen without a program, for the output of one that runs elsewhere
    /// (`073` R9): it shows what it is [fed](Self::feed). Input goes nowhere,
    /// and nothing in the text is answered or put on the clipboard. Links
    /// start at `folder`.
    pub fn output(folder: Option<PathBuf>, size: TerminalSize, palette: Palette) -> Terminal {
        let size = size.clamped();
        let clipboard = Arc::new(Mutex::new(None));
        let shared_size = Arc::new(Mutex::new(size));
        let palette = Arc::new(Mutex::new(palette));
        let listener = Listener {
            // Nobody reads the replies.
            writer: mpsc::channel().0,
            palette: palette.clone(),
            size: shared_size.clone(),
            clipboard: clipboard.clone(),
        };
        let config = Config {
            scrolling_history: SCROLLBACK_LINES,
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        let grid = GridSize {
            rows: usize::from(size.rows),
            cols: usize::from(size.cols),
        };
        Terminal {
            id: TerminalId(NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            term: Arc::new(FairMutex::new(Term::new(config, &grid, listener))),
            source: Source::Fed(Box::new(Mutex::new(Processor::new()))),
            clipboard,
            size: shared_size,
            palette,
            anchor: Mutex::new(Point::default()),
            start_folder: folder,
            held: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Shows more text; a view that is scrolled back stays where it is. Does
    /// nothing in a terminal with a program.
    pub fn feed(&self, bytes: &[u8]) {
        let Source::Fed(parser) = &self.source else {
            return;
        };
        let mut term = self.term.lock();
        let held = self.held.load(Ordering::Relaxed);
        let before = held.then(|| find::anchor(&term)).flatten();
        text::print(&mut lock(parser), &mut *term, bytes);
        find::hold(&mut term, before);
    }

    /// Forgets everything fed, for output that starts anew.
    pub fn reset(&self) {
        let Source::Fed(parser) = &self.source else {
            return;
        };
        let mut parser = lock(parser);
        *parser = Processor::new();
        parser.advance(&mut *self.term.lock(), b"\x1bc");
    }

    /// Only shows text: there is no program ([`Self::output`]).
    pub fn is_output(&self) -> bool {
        self.program().is_none()
    }

    fn program(&self) -> Option<&Program> {
        match &self.source {
            Source::Program(program) => Some(program),
            Source::Fed(_) => None,
        }
    }

    pub fn id(&self) -> TerminalId {
        self.id
    }

    /// Draws with `palette` from now on, what is on the screen too, and
    /// answers a program that asks for a colour from it.
    pub fn set_palette(&self, palette: Palette) {
        *lock(&self.palette) = palette;
    }

    /// The pid of the program that was started; 0 without one.
    pub fn pid(&self) -> u32 {
        self.shell_pid()
    }

    /// The process started in the terminal, for [`folder_of`]; 0 without one.
    pub fn shell_pid(&self) -> u32 {
        self.program().map_or(0, |p| p.shell_pid)
    }

    /// The program that was started, as it was named; none without one.
    pub fn program_path(&self) -> Option<&Path> {
        self.program().map(|p| p.path.as_path())
    }

    /// The folder the program was started in.
    pub fn start_folder(&self) -> Option<&Path> {
        self.start_folder.as_deref()
    }

    // Input

    /// Queues bytes for the program; never blocks.
    pub fn write(&self, bytes: &[u8]) {
        if let Some(program) = self.program() {
            let _ = program.writer.send(bytes.to_vec());
        }
    }

    /// Shows the bottom of the screen and queues bytes for the program.
    fn type_in(&self, bytes: &[u8]) {
        if !self.is_output() {
            self.scroll_to_bottom();
            self.write(bytes);
        }
    }

    /// A key press. Sends it and shows the bottom of the screen.
    pub fn key(&self, key: Key, mods: Mods) {
        let modes = self.modes();
        if let Some(bytes) = encode_key(key, mods, &modes, !cfg!(target_os = "macos")) {
            self.type_in(&bytes);
        }
    }

    /// Committed text (typing, input methods).
    pub fn text(&self, text: &str) {
        self.type_in(text.as_bytes());
    }

    pub fn paste(&self, text: &str) {
        let bracketed = self.modes().bracketed_paste;
        self.type_in(&paste_bytes(text, bracketed));
    }

    /// Types `text` and Enter. Only for a shell at its prompt: the caller
    /// checks [`Self::at_prompt`] right before.
    pub fn run(&self, text: &str) {
        let bytes = command_bytes(text, self.modes().bracketed_paste);
        self.type_in(&bytes);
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
        if let Some(program) = self.program() {
            let _ = lock(&program.master).resize(pty_size(size));
        }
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
        self.modes_of(*self.term.lock().mode())
    }

    /// Without a program there is no one to ask for input.
    fn modes_of(&self, mode: TermMode) -> Modes {
        let modes = Modes::from_term(mode);
        if self.is_output() {
            return Modes {
                alt_screen: modes.alt_screen,
                ..Modes::default()
            };
        }
        modes
    }

    /// The history holds no more: the first lines may be gone.
    pub fn history_is_full(&self) -> bool {
        self.term.lock().history_size() >= SCROLLBACK_LINES
    }

    /// All the text, history and screen, as plain text; wrapped lines are
    /// one.
    pub fn all_text(&self) -> String {
        let lines = text::all_lines(self.term.lock().grid());
        let lines: Vec<String> = lines.into_iter().map(|l| l.text).collect();
        lines.join("\n").trim_end().to_owned()
    }

    /// A copy of what is on screen now.
    pub fn screen(&self) -> Screen {
        self.screen_with(None)
    }

    /// The same, with what `find` matches in it.
    pub fn screen_with(&self, find: Option<Matches<'_>>) -> Screen {
        let term = self.term.lock();
        let matches = find.map_or_else(Vec::new, |find| find::in_view(&term, find));
        let content = term.renderable_content();
        let rows = usize::from(lock(&self.size).rows);
        let cols = usize::from(lock(&self.size).cols);
        let offset = content.display_offset;
        let palette = lock(&self.palette);
        let blank = screen::view_cell(&Default::default(), &palette);
        let mut grid = vec![vec![blank; cols]; rows];
        for indexed in content.display_iter {
            let row = indexed.point.line.0 + offset as i32;
            let col = indexed.point.column.0;
            if (0..rows as i32).contains(&row) && col < cols {
                grid[row as usize][col] = screen::view_cell(indexed.cell, &palette);
            }
        }
        let shape = screen::cursor_shape(content.cursor.shape).filter(|_| !self.is_output());
        let cursor = shape.and_then(|shape| {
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
            matches,
            display_offset: offset,
            modes: self.modes_of(content.mode),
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

    // Links and find

    /// What the text at `at` may name, best first. Reads the screen, never
    /// the disk: [`resolve`] does.
    pub fn link_candidates(&self, at: Point) -> Vec<Candidate> {
        links::candidates(&self.term.lock(), at)
    }

    /// Searches this terminal from any thread.
    pub fn finder(&self) -> Finder {
        Finder {
            term: self.term.clone(),
        }
    }

    /// While on, output does not move the view off the selected match.
    pub fn hold_view(&self, on: bool) {
        self.held.store(on, Ordering::Relaxed);
    }

    // Process

    pub fn exit(&self) -> Option<ExitState> {
        lock(&self.program()?.exit).clone()
    }

    /// The program in the foreground of this terminal.
    pub fn foreground(&self) -> Foreground {
        let Some(program) = self.program() else {
            return Foreground {
                name: String::new(),
                is_shell: false,
            };
        };
        let leader = lock(&program.master)
            .process_group_leader()
            .and_then(|p| u32::try_from(p).ok())
            .filter(|&p| p != 0);
        let is_shell = leader.is_none_or(|p| p == program.shell_pid);
        let name = leader
            .filter(|_| !is_shell)
            .and_then(process_name)
            .unwrap_or_else(|| program.shell_name.clone());
        Foreground { name, is_shell }
    }

    /// Whether this was started as a shell and that shell has the terminal:
    /// what is typed now reaches it and no other program (`071` R12).
    pub fn at_prompt(&self) -> bool {
        let Some(program) = self.program() else {
            return false;
        };
        let leader = lock(&program.master)
            .process_group_leader()
            .and_then(|p| u32::try_from(p).ok());
        program.started_as_shell
            && self.exit().is_none()
            && leader == Some(program.shell_pid)
            && !self.modes().alt_screen
            // `exec claude` keeps the shell's process. Linux cuts names, and
            // on macOS `/bin/sh` is one of three shells.
            && process_name(program.shell_pid).is_some_and(|name| {
                name == program.shell_name
                    || (name.len() == 15 && program.shell_name.starts_with(&name))
                    || (program.shell_name == "sh"
                        && matches!(name.as_str(), "bash" | "dash" | "zsh"))
            })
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
        if let Some(program) = self.program() {
            let _ = lock(&program.killer).kill();
        }
    }

    /// Signals the foreground process group, and the started program's group
    /// when that is another one.
    #[cfg(unix)]
    fn signal(&self, signal: nix::sys::signal::Signal) {
        use nix::sys::signal::killpg;
        use nix::unistd::Pid;
        let Some(program) = self.program().filter(|p| lock(&p.exit).is_none()) else {
            return;
        };
        let started = i32::try_from(program.shell_pid).ok().filter(|&p| p > 0);
        let foreground = lock(&program.master)
            .process_group_leader()
            .filter(|&p| p > 0);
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
        if let Some(program) = self.program().filter(|p| lock(&p.exit).is_none()) {
            // Hang up the shell; the system hangs up its foreground programs.
            let _ = lock(&program.killer).kill();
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

/// The folder process `pid` is in now, when the system tells it.
pub fn folder_of(pid: u32) -> Option<PathBuf> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    // A terminal without a program.
    if pid == 0 {
        return None;
    }
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        ProcessRefreshKind::new().with_cwd(UpdateKind::Always),
    );
    let folder = system.process(pid)?.cwd()?.to_path_buf();
    folder.is_dir().then_some(folder)
}
