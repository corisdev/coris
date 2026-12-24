# Implementation Plan: Replace in Files

**Branch**: `feat/072-replace-in-files` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/072-replace-in-files/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `02430e5`: `screens/Search.dc.html`,
`screens/MenuBar.dc.html`.

## Summary

The text of a replacement is already built: `Matcher::replacement` came with the find bar (`010` US5)
and covers groups, escapes and Preserve Case. What is missing is replacing in files. A new module,
`coris_project::replace`, takes the listed lines of one file, checks that each still reads as it was
found, and changes only the bytes of the matches in the file as it is on disk, so mixed line endings
survive (R2). The search result gains what that check needs: a mark of the whole line and the real
number of matches on it (R1). Files open in a tab are replaced on the UI thread, one at a time, as one
undo step; all others in the background, with progress and Cancel (R4, R5). Undo keeps the pieces of
text that were replaced, not copies of the files (R6). The list of results, which the Search panel holds today, moves
to `coris_project::results` with selection, Dismiss and what a replacement does to the rows (R10). In
`coris_ui`, the panel draws that list, the Replace field, the preview and the buttons; a new
`replacing.rs` runs the replacement for the shell.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new dependency. `regex` and `ignore` in `coris_project`, `rusqlite` in
`coris_workspace` (local history), `gpui-kit` 0.13.

**Storage**: the user's files; local history through `LocalHistory` (`034`). The undo record is in
memory only. No schema or setting changes.

**Testing**: unit tests in `coris_project` (`search`, `results`, `replace`) and `coris_workspace`
(`local_history`, `menu`) with `tempfile`; GPUI window tests in `coris_ui`; per
[quickstart](./quickstart.md).

**Target Platform**: macOS and Linux; the keys differ by platform (spec, Shortcuts).

**Project Type**: desktop app.

**Performance Goals**: 10,000 matches in 1,000 files under 3 s (SC-004). Measured on the development
Mac with 1,000 files of 8 KB: 0.14 s without `sync_all`, 4.1 s with it on one thread, 3.2 s on eight
(R3).

**Constraints**: nothing over many files on the UI thread (FR-010); no file half written (FR-007);
`unsafe` forbidden; no contents in logs (FR-017).

**Scale/Scope**: at most 10,000 listed matches, files up to 5 MiB; five actions, four of them with keys.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | New text, line check, writing and undoing a file are in `coris_project::replace`; the preview in `coris_project::search`; the rows, their selection, Dismiss and their state after a replacement in `coris_project::results`. `coris_ui` draws, forwards and decides which file goes through a tab. |
| II. Core logic is tested | yes | Unit tests with each core function; window tests per story (FR-018). |
| III. Untrusted until the user says | yes | Replacing runs no program, hook or formatter and trusts nothing (FR-012). It writes only listed files, and refuses a path that now goes through a symbolic link (R3). |
| IV. No credentials | yes | None involved. Search, replacement and contents are never logged. |
| V. Protocols behind our own types | yes | `regex` types stay private to `coris_project::search`. |
| VI. Simplicity | yes | No crate, trait or dependency. Two core modules, one of them moved out of the panel, and one UI module. |

## Project Structure

### Documentation (this feature)

```text
specs/072-replace-in-files/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md      # coris_project, coris_workspace
│   └── commands.md      # actions, keys, buttons, dialog and message texts
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_project/src/search.rs            # LineMatch: mark, count, long; preview; byte order mark (R1, R7)
crates/coris_project/src/results.rs           # NEW: ResultList, moved out of the Search panel (R10)
crates/coris_project/src/replace.rs           # NEW: apply, replace_file, undo_file, moved (R2, R3, R6)
crates/coris_project/src/doc.rs               # write_text split, so raw text can be written (R3)
crates/coris_workspace/src/local_history.rs   # record_all: many saves, pruned once (R8)
crates/coris_workspace/src/menu.rs            # Replace in Files is owned by 072
crates/coris_ui/src/search.rs                 # draws ResultList; field, preview, buttons, progress
crates/coris_ui/src/replacing.rs              # NEW: Shell runs, reports and undoes a replacement (R4–R6)
crates/coris_ui/src/searching.rs              # Replace in Files, its seed shared with Find in Files; keys
crates/coris_ui/src/editor.rs                 # a replacement in a tab, saved or left unsaved (R4)
crates/coris_ui/src/find_bar.rs               # uses replace::moved
crates/coris_ui/src/{lib,menus,palette,keymap_view,terminals,timelining,visual}.rs
docs/ARCHITECTURE.md                          # coris_project row, the search
specs/{010-search,055-find-in-folder,035-menu-bar}/   # parts now built (FR-019)
```

**Structure Decision**: `replace` is a module of its own because it writes, while `search` promises to
write nothing (`010` FR-010). The undo record sits on the shell, not in the panel, since `075` puts its
own changes there (FR-013). The result rows leave the panel for `results`: selection of any row, Dismiss
and moving rows after a replacement are logic, which constitution I keeps out of views. The References
list (`coris_project::references::ReferenceList`) is built the same way.

## Order of work

1. **Shared core**: the new fields of a match, `results.rs` taken over by the panel, `replace.rs`, the split of `write_text`, `record_all`.
2. **US1**: the field and its preview, Replace in Files, the runner for tabs and for the rest, dialog,
   message, progress and Cancel.
3. **US2**: selection of any row, keyboard in the list, Replace and Dismiss on rows and their keys.
4. **US3**: the undo record, Undo in the message and the palette, saves in local history.
5. **US4**: Preserve Case, the preview of patterns, the test that preview and disk agree.
6. **Close**: documents (FR-019), timing, full gates, by-hand checks.

US1, US2 and US3 ship together (spec, Assumptions).

## Risks

| Risk | Handling |
|---|---|
| The user types in a tab, or the file watcher reloads it, between writing the file and changing the tab | For an open file, reading, checking, writing and changing the tab happen in one step on the UI thread (R4) |
| A file is opened, and edited, while the rest is replaced in the background | Opening it takes it off the queue and it goes through its tab (R5); a window test opens one part way |
| Moving the list out of the panel changes how Search behaves | The move is a task of its own, without new behaviour; the window tests of `010` and `055` pass unchanged |
| Preview and written text differ | Both come from the same function over the same line; a test compares them for every option (SC-005) |
| A power cut soon after a replacement loses files, since they are not synced one by one | Accepted for files without a tab (R3); files open in a tab are synced; each file is still replaced by rename, so a crash or closing Coris leaves it whole |
| A replacement with a line break moves the lines below it, so rows left in the list no longer match | The result of a file says how many lines each row added, and the panel moves the rows left (R5) |
| ⇧ ⌘ 1 and Ctrl Shift 1 arrive as `!` | Both forms are bound, as `071` R10 did; pressed by hand on both platforms |
| An undo record grows with the size of the workspace | It holds only the replaced pieces and a mark per file (R6) |

## Complexity Tracking

None.
