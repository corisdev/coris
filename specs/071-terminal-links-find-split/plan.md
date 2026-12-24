# Implementation Plan: Terminal links, find and split

**Branch**: `feat/071-terminal-links-find-split` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/071-terminal-links-find-split/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `02430e5`: `screens/MenuBar.dc.html` (Terminal),
`screens/Main.dc.html` (Terminal tab).

## Summary

`coris_terminal` learns to read its grid as the lines a program printed, wrapped rows joined (R1).
Links and find both stand on that. A link is recognised in the text under the pointer without
touching the disk, then looked up in the background (R2–R4). Find runs the matcher of Search over a
copy of the text, which takes about 2 ms for a full scrollback. The current match is the terminal's
selection, which the emulator already moves with the output (R6, R7). Groups are a small list of
terminal ids with widths, in the same crate (R9). `coris_ui` draws the underline, the find bar and
the panes, and registers a handler for each menu item only while it can act, as `035` and `068` do
(R11). Text is typed only into a terminal that was started as a shell and whose shell is in the
foreground (R12).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: nothing new in the lock file. `coris_terminal` starts using `regex`,
already pinned in `[workspace.dependencies]`, for the forms of a link. `alacritty_terminal` 0.26
(grid, marked links, selection), `sysinfo` 0.31 (a shell's folder), `gpui-kit` 0.13.

**Storage**: none. Groups, searches and links are never saved (FR-010, FR-015). A folder the user
trusts goes to the existing `trusted_folder` table.

**Testing**: unit tests in `coris_terminal` (`text`, `links`, `find`, `groups`, `input`) and
`coris_workspace::menu`; real programs in `crates/coris_terminal/tests/pty.rs`; a set of recorded
tool output in `crates/coris_terminal/tests/links/`; GPUI window tests in `coris_ui`, per
[quickstart](./quickstart.md).

**Target Platform**: macOS and Linux; the keys differ by platform (spec, Shortcuts).

**Project Type**: desktop app.

**Performance Goals**: underline within 100 ms (SC-003); matches within 200 ms of the last key over
10,000 full lines (SC-004); `020` SC-004 with the bar open. Measured in a release build on the
development Mac, 10,050 lines of 200 columns: copying the text 1.8 ms, finding a word 0.4 ms, a
regular expression 1.6 ms, a shell's folder 0.1 ms.

**Constraints**: no disk access while output arrives (FR-004); nothing on the UI thread but reading
the line under the pointer and the rows in view; `unsafe` forbidden.

**Scale/Scope**: up to four terminals in a group, 10,000 lines each; six menu items; five keys.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Lines, links, look-up, find, groups and the bytes of a typed command are in `coris_terminal`. `coris_ui` draws and forwards. |
| II. Core logic is tested | yes | Unit tests with each core module, the recorded output for SC-002, window tests per story (FR-016). |
| III. Untrusted until the user says | yes | Output opens nothing by itself. Only `http(s)` addresses and existing files and folders are links, and the tooltip shows the target (R3, R5). Run Active File asks for trust (R13). |
| IV. No credentials | yes | Addresses, searches and typed text are neither logged nor saved. |
| V. Protocols behind our own types | yes | `alacritty_terminal` types stay private; the API has `Point`, `Span` and `LinkTarget`. |
| VI. Simplicity | yes | No crate, trait or dependency new to the lock file. The matcher of `coris_project::search` is passed in as a function instead of being written twice (R6). |

## Project Structure

### Documentation (this feature)

```text
specs/071-terminal-links-find-split/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md      # coris_terminal, coris_workspace::menu
│   └── commands.md      # items, keys, key contexts, mouse, right-click menu
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_terminal/Cargo.toml              # regex
crates/coris_terminal/src/text.rs             # printed lines of the grid, byte to cell (R1)
crates/coris_terminal/src/links.rs            # candidates, look-up (R2–R4)
crates/coris_terminal/src/find.rs             # Finder: count, step (R6, R7)
crates/coris_terminal/src/groups.rs           # TerminalGroups (R9)
crates/coris_terminal/src/input.rs            # command_bytes (R12)
crates/coris_terminal/src/process.rs          # holds the view while finding (R7)
crates/coris_terminal/src/screen.rs           # Screen.matches
crates/coris_terminal/src/lib.rs              # link_candidates, finder, at_prompt, folder_of, run
crates/coris_terminal/tests/{pty.rs,links.rs,links/}  # real programs; recorded output (SC-002)
crates/coris_workspace/src/menu.rs            # Source::TerminalFolders, owners of the items
crates/coris_ui/src/terminal_view.rs          # hover, click, tooltip, highlights, menu, events
crates/coris_ui/src/terminal_find.rs          # the find bar (R8)
crates/coris_ui/src/terminals.rs              # groups on Shell, joined chips, split, keys
crates/coris_ui/src/terminal_commands.rs      # handlers, opening a link, Run Selected Text, Run Active File
crates/coris_ui/src/{menus,palette,tasking,dialog,keymap_view,agent_sessions,lib}.rs
docs/ARCHITECTURE.md                          # coris_terminal row, the Terminal section
specs/{011-split-view,020-terminal,035-menu-bar}/   # parts now built (FR-017)
```

**Structure Decision**: everything about a terminal's text and arrangement goes to `coris_terminal`.
`coris_workspace::groups` is not reused: its groups hold tabs, are at most a few editor columns and
are saved, while a terminal group is an ordered set shown at once and never saved.

## Order of work

The stories ship in order.

1. **Shared**: `text.rs`; `PaneEvent` from a pane to `Shell`.
2. **US1**: candidates, look-up, recorded output; hover, click, tooltip; right-click items.
3. **US2**: `Finder`, holding the view, highlights, the bar, Edit › Find and its key.
4. **US3**: `TerminalGroups`, panes and dividers, joined chips, split and focus keys.
5. **US4**: New Terminal in Folder ›, Clear, Kill Terminal, `at_prompt`, Run Selected Text, Run
   Active File with trust.
6. **Close**: Keymap entries, documents (FR-017), full gates, by-hand checks on both platforms.

## Risks

| Risk | Handling |
|---|---|
| Text is typed into an agent's CLI | `at_prompt` is false unless the terminal was started as a shell, its shell leads the foreground group and still has the shell's name, and it is asked again right before typing into a new terminal; tests with `exec`, a task, a CLI and a start-up file that starts a program (R12) |
| ⌃ ⇧ 5 arrives from the system as `ctrl-%` | Both forms are bound; pressed by hand on both platforms (R10) |
| An update of `alacritty_terminal` stops moving the selection with the output | Unit tests on a full and a not yet full history fail; the version is pinned |
| The find bar's field gets the terminal's keys | The bar is drawn beside the grid, outside the `Terminal` key context; a window test types, pastes and presses Tab in it |
| A slow or dead network disk holds up a look-up | It runs in the background, and a newer pointer position makes it void; the window never waits |

## Complexity Tracking

None.
