# Contract: core API

Names and behavior are the contract. No GPUI or `alacritty_terminal` type appears (constitution I,
V). Rows and columns are those of `coris_terminal::Point`: row 0 is the top of the view.

## `coris_terminal`: links

```rust
impl Terminal {
    /// What the text at `at` may name, best first. Reads the screen, never the disk.
    pub fn link_candidates(&self, at: Point) -> Vec<Candidate>;
    pub fn shell_pid(&self) -> u32;                 // for folder_of
    pub fn start_folder(&self) -> Option<&Path>;    // Places.start
}
/// The folder process `pid` is in now, when the system tells it and it still exists.
pub fn folder_of(pid: u32) -> Option<PathBuf>;

pub struct Places { pub now: Option<PathBuf>, pub start: Option<PathBuf>, pub folders: Vec<PathBuf>, pub home: Option<PathBuf> }
/// The first candidate that is a web address or exists. Reads the disk: call it off the UI thread.
pub fn resolve(candidates: &[Candidate], places: &Places) -> Option<Link>;
impl LinkTarget { pub fn label(&self) -> String; pub fn still_there(&self) -> bool; }
```

| Printed | Path | Line, column |
|---|---|---|
| `src/a.rs`, `./a.rs`, `/x/a.rs`, `~/a.rs`, `src/` | as printed | none |
| `src/a.rs:42`, `src/a.rs:42:5`, `src/a.rs:42:text`, `src/a.rs:42:5: error` | `src/a.rs` | 42, 5 if a number |
| `src/a.ts(42,5): error`, `src/a.ts(42)` | `src/a.ts` | 42, 5 |
| `src/a.rs#L42`, `src/a.rs#L42-L50` | `src/a.rs` | 42 |
| `File "src/a.py", line 42, in f` | `src/a.py` | 42; the span runs from the path to `42` |
| `tests/a.py::test_x` | `tests/a.py` | none |
| `(see src/a.rs:42).`, `[src/a.rs:42]`, `` `src/a.rs` `` | `src/a.rs` | without what surrounds it |
| `--- a/src/a.rs`, `+++ b/src/a.rs` | `a/src/a.rs`, then `src/a.rs` | none |
| `(https://x.dev/a_(b)).` | web: `https://x.dev/a_(b)` | |

- A candidate covers the cell `at`. A cell of a marked link gives that link only, or nothing when its
  target is not `http`, `https` or `file`.
- `resolve` tries all candidates in each place, in the order `now`, `start`, `folders`; then again
  without a leading `a/` or `b/`. An absolute or `~/` path ignores the places.
- A word with no `/`, no `.` and no position is found only as a file.
- A path inside a workspace folder is returned under that folder's own path, also when it was found
  through a symbolic link to it.
- A number too large for `u32` counts as the largest.

## `coris_terminal`: find

```rust
/// Byte ranges of the matches in one printed line, in order, none empty.
pub type Matches<'a> = &'a dyn Fn(&str) -> Vec<Range<usize>>;

pub struct Found { pub total: usize, pub current: Option<usize> }
pub enum Step { Bottom, Above, Below }

impl Terminal {
    pub fn finder(&self) -> Finder;                              // Clone + Send
    pub fn screen(&self) -> Screen;                              // as before: no matches
    pub fn screen_with(&self, find: Option<Matches<'_>>) -> Screen; // fills Screen.matches
    /// While on, output does not move the view off the selected match.
    pub fn hold_view(&self, on: bool);
}
impl Finder {
    pub fn count(&self, find: Matches<'_>) -> Found;
    /// Selects a match and brings it into view. `Bottom`: the lowest. `Above` and `Below`: from
    /// the selection, else from match `from` (from 1), wrapping. False when there is none.
    pub fn step(&self, find: Matches<'_>, step: Step, from: Option<usize>) -> bool;
}
```

- `count` calls `find` with the lock released. `current` is the match that is exactly the selection.
- In a full-screen program both see its screen only.
- With `hold_view` on and a selection, the first row in view stays the same while output arrives,
  until that row leaves the history. Typing and scrolling move the view as before.

## `coris_terminal`: groups

```rust
pub const MAX_IN_GROUP: usize = 4;
pub const MIN_COLUMNS: u16 = 20;

impl TerminalGroups {
    pub fn open(&mut self, id: TerminalId);
    /// Puts the group of `id` first, as a session's shell goes first in the bar.
    pub fn move_first(&mut self, id: TerminalId);
    /// False, and nothing changes, when `can_split` is false.
    pub fn split(&mut self, source: TerminalId, new: TerminalId, columns_each: u16) -> bool;
    /// `columns_each`: what each half would have.
    pub fn can_split(&self, source: TerminalId, columns_each: u16) -> bool;
    /// Removes `id`; the terminal that gets the focus if `id` had it.
    pub fn close(&mut self, id: TerminalId) -> Option<TerminalId>;
    pub fn group_of(&self, id: TerminalId) -> Option<&Group>;
    pub fn groups(&self) -> &[Group];
    /// The next or previous terminal of the group, wrapping; `None` when it is alone.
    pub fn neighbour(&self, id: TerminalId, forward: bool) -> Option<TerminalId>;
    /// Moves the divider after `ids[divider]` to `at` (0–1 of the group); `min` is the least share.
    pub fn drag(&mut self, id: TerminalId, divider: usize, at: f32, min: f32);
    pub fn even(&mut self, id: TerminalId);
}
```

## `coris_terminal`: typing a command

```rust
impl Terminal {
    /// Started as a shell, and that shell waits at its prompt (research R12).
    pub fn at_prompt(&self) -> bool;
    /// Types `text` and Enter. The caller checks `at_prompt` right before, also after waiting.
    pub fn run(&self, text: &str);
}
pub fn command_bytes(text: &str, bracketed: bool) -> Vec<u8>;
/// `path` as one word for a shell; `None` with a control character or not UTF-8.
pub fn quote_path(path: &Path) -> Option<String>;
pub fn is_executable(path: &Path) -> bool;      // was private
```

- `command_bytes`: line breaks become one `\r`, those at the end are dropped, other control
  characters but Tab are removed, the bracketed markers go around the text, one `\r` follows. Text
  with nothing visible gives no bytes.

## `coris_workspace::menu`

`Source::TerminalFolders`: "New Terminal in Folder" is `Contents::Dynamic(Source::TerminalFolders)`.
The six items name `071-terminal-links-find-split` as their owner.
