# Implementation Plan: Quick fixes, rename and format from the language server

**Branch**: `feat/075-lsp-code-edits` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/075-lsp-code-edits/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `0084a46`: `screens/CodeEdits.dc.html`,
`screens/SettingsGeneral.dc.html`, `screens/SettingsGeneralWorkspace.dc.html`, `screens/MenuBar.dc.html`.

## Summary

Coris can ask a language server but refuses every change from it. This feature adds the requests to
`coris_lsp`, which turns each answer into a `Change` of our own: edits in bytes per file, with the version of
the text they were made for (R1). `coris_project::change` checks a change over several files and makes it in
all of them or in none, on the pieces and the Undo of `072` (R2, R3). A server's own request to change files
gets through only while a command the user picked is running (R4). In `coris_ui` come the light bulb and
menu, the rename field, formatting with "Format on save", and later a completion list of our own, since the
component's cannot add imports or placeholders (R13), and parameter hints.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new dependency. `lsp-types` 0.97 in `coris_lsp`; `gpui-kit` 0.13.

**Storage**: the user's files; local history (`034`). One new setting, `editor.format_on_save`. The undo record
is in memory only.

**Testing**: unit tests in `coris_lsp` against its scripted server, in `coris_project` with `tempfile`; GPUI
window tests in `coris_ui`; ignored tests with a real rust-analyzer; per [quickstart](./quickstart.md).

**Target Platform**: macOS and Linux; the keys differ by platform (spec, Shortcuts).

**Project Type**: desktop app.

**Performance Goals**: menu within 100 ms of the answer (SC-005); the light bulb asks after 300 ms of rest;
format on save waits 2 s at most, any request 10 s.

**Constraints**: no server wait on the UI thread; no file half written, no change half made (FR-003); no
contents or server messages in logs; `unsafe` forbidden.

**Scale/Scope**: a rename over hundreds of files of up to 5 MiB; seven commands, one setting.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Conversion, order of actions, choice of server, snippets and placeholders are in `coris_lsp`; checking, writing and putting back, and indentation, in `coris_project`. `coris_ui` maps, draws and forwards. |
| II. Core logic is tested | yes | Unit tests with each core function; window tests per story (FR-019). |
| III. Untrusted until the user says | yes | Nothing starts a server or trusts a folder (FR-007). `applyEdit` is refused unless the user's command runs (R4). A change cannot leave the workspace, enter `.git` or follow a link (R2). A project may turn on Format on save, which only uses a server the user allowed. |
| IV. No credentials | yes | None involved. |
| V. Protocols behind our own types | yes | New types of our own; what the server wants back is the opaque `Raw` (R6). `tests/boundary.rs` covers the new modules. |
| VI. Simplicity | yes | No crate, trait or dependency. The completion list replaces the component's because that one is closed to us (R13), not beside it. |

## Project Structure

### Documentation (this feature)

```text
specs/075-lsp-code-edits/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md      # coris_lsp, coris_project
│   └── commands.md      # actions, keys, texts, setting, screen readers
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_lsp/src/change.rs            # NEW: WorkspaceEdit to Change, Snapshot (R1)
crates/coris_lsp/src/actions.rs           # NEW: Action, groups and order (R7)
crates/coris_lsp/src/snippet.rs           # NEW, US4: parser and placeholders (R14)
crates/coris_lsp/src/signature.rs         # NEW, US5 (R15)
crates/coris_lsp/src/{registry,server}.rs # requests, Offers, capabilities, applyEdit (R4, R5, R17)
crates/coris_lsp/src/{diagnostics,completion,convert,testing}.rs
crates/coris_lsp/tests/boundary.rs        # the new public modules
crates/coris_project/src/change.rs        # NEW: prepare, write_all, put_back (R2)
crates/coris_project/src/indent.rs        # NEW: detect (R12)
crates/coris_project/src/replace.rs       # shares reading, writing and its reasons
crates/coris_settings/src/lib.rs          # format_on_save
crates/coris_workspace/src/{menu,editor_menu}.rs   # owners, Change group
crates/coris_ui/src/changing.rs           # NEW: runs a Change over tabs and files; Waiting (R2, R16)
crates/coris_ui/src/code_actions.rs       # NEW: bulb, menu, hover at a problem (R7–R9)
crates/coris_ui/src/rename_symbol.rs      # NEW: the field (R10)
crates/coris_ui/src/formatting.rs         # NEW: format, format on save (R11)
crates/coris_ui/src/completion_menu.rs    # NEW, US4 (R13)
crates/coris_ui/src/parameter_hints.rs    # NEW, US5 (R15)
crates/coris_ui/src/{lsp,editor,editing,replacing,problems,general_view,status_bar}.rs
crates/coris_ui/src/{lib,menus,editor_menu,palette,keymap_view,visual}.rs
docs/ARCHITECTURE.md                      # LSP, project and editor parts
specs/{019-lsp,035-menu-bar}/             # parts now built (FR-020)
```

**Structure Decision**: `coris_lsp` and `coris_project` stay unaware of each other, so a `Change` is mapped in
`coris_ui`; the mapping has no decisions in it. `change` is separate from `replace` because its rule is the
opposite one: `replace` goes on past a file that fails, `change` puts everything back.

## Order of work

1. **Try the risky parts of the component first**: keeping its diagnostic popover away (R9), and the two-line
   menu row (R8). Each has a fallback, which changes the tasks after it.
2. **Shared core**: `Raw`, `Snapshot`, `change` in both crates, `applyEdit`, capabilities, `Offers`, the test
   server; then `changing.rs` and `Waiting`.
3. **US1**: actions, menu, light bulb, hover, PROBLEMS.
4. **US2**: rename and its field, over tabs and files, with Undo.
5. **US3**: indentation, format, format on save, menu items and the setting.
6. **Close the first part**: documents (FR-020), the ignored tests, full gates, checks by hand. US1–US3 ship here.
7. **US4**: the completion list with the behaviour of `019` and its tests, then imports, then placeholders.
8. **US5**: parameter hints; documents and gates again.

## Risks

| Risk | Handling |
|---|---|
| The server's view of a closed file is older than the disk, and the file's time is older than the request | Before a rename, Coris looks for files changed on disk and reports them (`changed_since`, R1); a file changed at or after the request refuses the change (R1). A server that has not taken the report in yet can still answer from old text: Undo covers it |
| File systems with coarse or skewed times | Size is compared as well; when in doubt the change is refused, not made |
| The user types while a rename is being written | All tabs are checked again and changed in one turn; if one differs, the written files are put back (R2) |
| Crash or power cut half way through writing many files | Not covered: each file is whole, but some may be new and some old. Local history has the written ones, and git the rest |
| Our completion list loses something `019` had | Its tests move first and pass before anything is added; the step is a task of its own |
| Detected indentation changes what Tab does in files today | Only for files that show another style; without a sign it stays 2 spaces (R12) |
| Servers read positions after a byte order mark differently | Only the first line can be off. rust-analyzer counts the mark (T036), so an edit on that line of a closed file is refused (R1) |
| Placeholders fight other keys (Tab, Escape) | One fixed order, in one place, with a window test per pair (R14) |

## Changes made to the spec

Agreed on 2026-12-23, while planning:

1. **FR-010**: the editor's indentation is read from the file (R12). Before, it was 2 spaces everywhere.
2. **Deviations**: Undo keeps the texts of `072` (R3).
3. **User Story 3.4**: Save As, and Save in the dialogs for closing and quitting, do not format (R11).
4. **Assumptions**: `072` is built, so the shared part is not built here.

After `/speckit-analyze`, the same day:

5. **FR-013**: an item goes in without its extra edits when they are late or overlap, and says so.
6. **Edge Cases**: problems in files that are not open, a rename without a check first, a save that waits, a
   slow second server. **SC-005** and the PROBLEMS deviation follow.
7. **User Story 2.2**: the message as in the design, in two lines.

## Complexity Tracking

None.
