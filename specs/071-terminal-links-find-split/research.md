# Research: Terminal links, find and split (071)

Each entry: the decision, why, and what else was weighed. "Measured" means a small program outside
the repository with the pinned versions, release build, on the development Mac.

## R0. What happens today

- `TerminalPane` (one per terminal) owns a `coris_terminal::Terminal` and draws a copy of the
  visible rows each frame. Mouse presses go to the program when it asked for them, else they select.
- `Shell.terminals` is a flat list with one active terminal; the bar draws one chip each.
- `Terminal::foreground` says `is_shell` when the *started* program leads the foreground group. An
  agent's CLI or a task started directly is therefore "the shell" too. That is right for "ask
  before closing", and wrong for typing a command (R12).
- `035` lists the six items with no handler, which disables them. "New Terminal in Folder" is a
  submenu with `Contents::Off`.
- Ctrl Shift F is released to the program in a focused terminal (`KEYS_FOR_PROGRAMS`).

## R1. The unit of text is the printed line

**Decision.** `coris_terminal::text` reads the grid as lines: rows joined while the last cell has
the emulator's wrap flag, spacers of wide characters skipped, combining marks kept, trailing blanks
dropped. A byte range of a line turns back into cells by walking the same rows, only for the ranges
that need it.

**Why.** Links (US1.9) and find (US2.7) both ask for text as it was printed. One reader serves
both, and copying needs no table of positions.

**Limit.** For the pointer and for drawing, a line is followed at most 1,000 rows past the view, so
output without a line break cannot slow a frame. A program that breaks lines itself, as some agents'
CLIs do, prints separate lines: they are joined only when the program marks them as one link (R2).

## R2. Recognising a link: candidates first, disk later

**Decision.** `Terminal::link_candidates(at)` returns what the text at one cell may name, best
first, without touching the disk:

1. a link the program marked (OSC 8): its target, over all neighbouring cells and rows that carry
   the same mark; nothing else is tried there (US1.8);
2. an `http://` or `https://` address;
3. a path with a position, in the forms of US1.3, then the path alone.

A candidate that does not cover the cell under the pointer is dropped: in `a.rs:42:let x`, `let` is
not a link. Quotes, unbalanced brackets and closing punctuation are cut from the ends; both the
uncut and the cut form are candidates, so `app/[id]/page.tsx` works.

**Why.** Text alone cannot tell a path from a word. Trying a few readings of one place against the
disk is exact, and FR-004 allows it because the user asked.

**Alternatives.** One regular expression over all output, as terminals often do: guesses, and looks
at the disk or lights up words while output arrives. The library's own pattern search: works on
cells and gives no groups for line and column.

**Rules worth stating.**

- A bare word (no `/`, no dot, no position) is a link when a *file* has that name (`Makefile`), not
  when a folder has it. Otherwise "test result: ok" is a link wherever there is a `test` folder,
  against SC-002. `src/` and `./src` are links.
- A path with a space is recognised in quotes or as a marked link only.
- `eslint` prints the file on one line and `42:5` on the next ones. The file's line is a link; the
  position rows name no file and are not one of the forms of US1.3, so they are not. Its `unix`
  format has full positions.

## R3. What may be opened

**Decision.** A target is `Web`, `File` or `Folder`, nothing else:

- a web address starts with `http://` or `https://`, has a host, is at most 2,000 characters long,
  and has no control character and none of the invisible characters that turn text around
  (U+200E–200F, U+202A–202E, U+2066–2069). A marked link that fails this is no link;
- a file must be a regular file (after symbolic links), so devices and pipes are refused; a folder
  must lie in a workspace folder;
- a marked `file://` address is decoded and looked up on this machine, whatever its host: `ls` and
  others put the local host name there. A `#L42` at its end is the line.

The file is checked again at the click; if it is gone, a toast names it.

**Why.** FR-002 and SC-006. The invisible characters could make the tooltip show another address
than the one that opens.

## R4. Looking up

**Decision.** `links::resolve(candidates, places)` runs on the background executor. `places` holds
the shell's folder now, the start folder, the workspace folders and the home folder. All readings
are tried as printed first, then again with a leading `a/` or `b/` dropped. A new pointer position
makes an older look-up void.

A found path is given in the form the workspace uses: the system reports a shell's folder with
symbolic links resolved (`/private/tmp/x` for `/tmp/x`), and the same file must not open in a second
tab.

**The shell's folder.** `sysinfo`, already used for the program's name, gives a process's folder on
both platforms with no `unsafe` of ours. Measured on macOS: the right folder after a `cd`, 0.1 ms.
On Linux it reads `/proc/<pid>/cwd` (read in its source, not run). The process is the shell, not the
program in front. A folder that no longer exists is skipped.

**Alternatives.** Shell integration (OSC 7): needs the user's shell set up; left out by `020`.

## R5. Showing and clicking

**Decision.** With ⌘ or Ctrl held, a pointer move or a change of the key asks for candidates under
the pointer, then a look-up. The result is kept with the text it was found in. Each frame reads that
text again; if it differs, the underline goes. A new look-up starts only when the pointer moves, or
once the text under it has stayed the same for 100 ms, so output that runs past a still pointer never
reaches the disk (FR-004). A press on an underlined
link is kept from the program and the selection, and the release on the same link opens it. A press
where nothing is underlined acts as before.

The key change is heard at the root of `Shell`, which passes it to the pane under the pointer: GPUI
sends it only along the focused element, and a split has a terminal without focus.

The pane does not open anything. It emits `PaneEvent`, and `Shell` opens a file as the `coris`
command does (`open_file_at`, then `jump_to`, which puts the line in the middle), a folder with the
Explorer's `reveal`, an address with `open_url`.

**Right-click.** The menu needs the look-up to know its first rows. It opens when the look-up ends,
or after 100 ms without the link rows, so rows never move under the pointer.

## R6. Finding

**Decision.** `Terminal::finder()` gives a handle that may be used from the background. It copies
the text under the lock, releases it, and counts. The matcher comes in as a function from a line to
byte ranges; `coris_ui` passes `coris_project::search::Matcher::ranges`.

Highlights are not taken from that count. `Terminal::screen` gets the same function and finds the
matches of the visible lines in the copy it draws, so a highlight can never be one frame behind the
text.

**Why.** Copying all 10,050 lines of 200 columns took 1.8 ms and matching 0.4–1.6 ms, so there is
nothing to index or to update piecemeal. Search's matcher has the options, the whole-word rule for
all alphabets and the error texts of FR-006.

**Alternatives.** The library's search, which the spec's Assumptions name: it ignores case unless
the pattern has a capital, and its engine does not build Unicode word boundaries, which Match Whole
Word needs. A dependency on `coris_project`: a whole crate for one function.

**When.** At once when the query changes; with output, at most one count at a time and at least
100 ms apart. An older result is dropped. The bar shows the exact number up to 10,000 and "10,000+"
above.

## R7. The current match is the terminal's selection

**Decision.** Choosing a match selects it and scrolls it into view. K is the number of matches up to
the selected one, counted in the same copy. Next and previous start from the selection, and read
line by line from there under the lock until they find one: at most one pass, about 4 ms when
nothing else matches.

**Why.** Rows move as output arrives, and once the history is full nothing says by how much. The
emulator moves its selection itself. Measured: with a full history a selected word was still
selected after 500 more lines, and gone once it left the history. It also gives US2.6 for free.

**Losing it.** A change of width, a clear or the user's own selection takes it away. K then stays,
held within N; nothing is selected or scrolled by itself; the next step starts from the user's
selection, else from the K-th match.

**The view does not move (US2.5).** The emulator holds the view only while it is scrolled back; at
the bottom it follows the output. While the bar has a current match, the reader thread compares the
selection's row before and after each chunk and scrolls back by the difference, under the lock it
already holds. Measured with an empty, a partly filled and a full history: 120 new lines, same first
row. The view follows again after typing or scrolling to the bottom, as today.

## R8. The find bar

**Decision.** Its own small view, `terminal_find.rs`: the component's `Input`, the three toggles as
Search draws them, the counter, and buttons as in the Git Graph's find bar. It lies over the top
right of the pane, outside the `Terminal` key context, and takes the mouse there.

**Why not the editor's bar.** It is private to the component, tied to its text, and has no whole
word or regular expression (`search.rs` of `gpui-component` 0.13). The look is copied instead.

`input::Search`, the action of Edit › Find, gets a handler on the grid, so the menu, the palette and
the key all reach the focused terminal (FR-008). Its key there is `cmd-f` or `ctrl-shift-f`, which
leaves `KEYS_FOR_PROGRAMS`.

**The key has an action of its own**, `terminal::Find`, which does the same. Settings › Keymap works
by action: rebinding one drops all its default keys, so sharing `input::Search` would take ⌘ F away
from the editor when the terminal's key is changed. `terminal::Find` is the row in Keymap. On Linux
it shares Ctrl Shift F with Find in Files. Keymap marks no conflict: it compares the last binding of
each, whose contexts (`Terminal` and `Input`) do not overlap.

In the bar's own field, Find in Files is bound in `Input` and would win over a binding in
`TerminalFind`. So the bar's key is bound in `TerminalFind > Input`, after `searching::init`.

## R9. Groups

**Decision.** `coris_terminal::TerminalGroups`: groups of one to four ids, each with a share of the
width. It decides where a new one goes, whether a split is allowed, who gets the focus after a close
and the neighbour for the focus keys, which wrap. The active terminal decides which group shows.
`TerminalList.tabs` stays the one list, kept in the order of the groups.

- A split halves the width of the terminal that is split; the others keep theirs.
- After a close the others grow in proportion. The one to the left gets the focus, else the one to
  the right; when the group is gone, the previous chip's, as today.
- Split Terminal needs 20 columns on each side after the split, counted with the padding.

**Drawing.** Panes side by side with the component's `resize_handle`, as the merge editor does. Each
pane already tells its program the new size when it is drawn.

**Sessions.** The new shell's `opened_for` is the session of the terminal it was split from, so the
Terminal tab finds the group again (US3.7) and no code of `012` changes.

## R10. Keys

- Focus keys are bound in `TerminalSplit > Terminal`; the group sets `TerminalSplit` only with two
  or more, so a single terminal's program still gets Alt ← and Alt →.
- GPUI drops Shift from a digit's chord on both platforms and reports the shifted character, by its
  source: Ctrl Shift 5 arrives as `ctrl-%`. `ctrl-%` and `ctrl-shift-5` are both bound, the second
  last, so it is the one shown. `palette::FORWARD_KEY` meets the same rule on Linux.
- By the same source, today's New Terminal key (Ctrl Shift and the backquote) would arrive as `ctrl-~`. Not
  tried on a keyboard; to be checked with this key, and fixed in its own change if it fails.

## R11. When an item is enabled

**Decision.** Handlers are registered on `Shell` only while an item can act (`035` R2, `068` R3).
The whole tree is drawn each frame, so a state that changes in a pane is seen. The conditions are in
[contracts/commands.md](./contracts/commands.md). None asks the system for a process: Run Selected
Text is enabled by the editor alone, because it can always open a new terminal.

New Terminal in Folder › gets `Source::TerminalFolders`. The palette gets one command per folder,
"New Terminal in Folder: api", and "Terminal: New Terminal in Folder", which opens the palette on
those, as Run Task… does.

## R12. Typing a command

**Decision.** `Terminal::at_prompt()` is true only when all hold: the terminal was started as a
shell (`SpawnCommand.shell`, false unless set, and set only where Coris opens a plain shell); the
program has not ended; the foreground group is known and is the shell's; the process still has the
shell's name; the screen is not a full-screen program's. `/bin/sh` may also be named bash, dash or
zsh: on macOS it starts one of them.

**Why the name.** `exec claude` keeps the shell's process id. The other checks would pass.

`command_bytes(text, bracketed)` drops every control character but Tab and line breaks, wraps the
rest as a paste if the shell asked for that, and adds Enter. Today's `paste_bytes` removes only
Escape, and only in a bracketed paste, so it is not enough for FR-013; it stays as it is.

**A new terminal** gets the text once its shell asks for bracketed paste, which a shell does when it
is ready to read a line, or after one second for a shell that never does. Then several lines arrive
as one paste. `at_prompt` is asked again right before typing: a start-up file may have started `tmux`
or an agent's CLI, which also asks for bracketed paste. While it is false the text waits, up to five
seconds after the terminal opened; then it is dropped and a toast says that nothing was run.

**Known limits.** Text the user has already typed at the prompt stays in front of ours, as in VS
Code. A shell running a built-in that reads input looks like a prompt.

**Run Active File** types the full path in single quotes, with `'\''` for a quote. A path with a
control character disables the item.

## R13. Trust for Run Active File

**Decision.** The trust question of `run_task` moves into one function that takes the folder, the
dialog and what to do next. The folder is the workspace folder that holds the file, or the one its
worktree belongs to. The dialog reads "Trust <folder> and run <file>?". Order: trust, save, run; a
save that fails or a file changed on disk stops it with the usual message.

A file in no workspace folder has no folder to trust. Unless it lies in a trusted one, Coris asks
about the file each time and saves nothing, so a script in `/tmp` does not make `/tmp` trusted.

"May be executed" is `coris_terminal`'s existing `is_executable`: a regular file with an execute
bit.

## Points where the spec needs a word

These follow the spec's intent but add to its text. They go into `spec.md` with the first task,
unless the user decides otherwise:

1. US1.5: a bare word that names a folder is not a link (R2).
2. US1.9: only rows the terminal wrapped, or one marked link, are joined (R1).
3. US3.1: "share the width equally" means the terminal that was split and the new one (R9).
4. US4.7: a file outside every workspace folder is asked about each time (R13).
5. Assumptions: the library's search is not used (R6).
6. SC-002: a position counts when it is printed with its file, so the `42:5` rows of eslint's default
   format do not (R2).
7. FR-013: "as in a paste" becomes the rule itself: every control character but Tab and line breaks
   is removed (R12).

## Results (T035, 2026-12-23)

Measured on macOS with `cargo test --release -p coris_terminal --test pty links_and_find -- --ignored
--nocapture`: 12,000 lines of 79 characters, 10,000 of them kept.

| Check | Result |
|---|---|
| SC-003: candidates and look-up of one link | 1.1 ms |
| SC-004: the match selected and drawn after a key | 2 ms |
| SC-004: 80,168 matches counted | 5 ms in all |
| 100 MB arriving, searched without a pause: longest copy of the screen; Ctrl C | 0.07 ms; 1.4 ms |

These are the times of the core, without the window's own frame. The window was looked at with
`shot … terminal-find=order`: the joined chips, the divider, the bar, the highlights and the hollow
cursors.

**Not done**: the steps of "By hand" that need a person at a keyboard on macOS (Ctrl Shift 5 of R10,
`claude` and `htop` in a split, the system menu bar), and all of them on Linux.
