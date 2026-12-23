# Implementation Plan: Editor commands of the menus

**Branch**: `feat/068-editor-commands` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/068-editor-commands/spec.md`

**Design reference**: `corisdev/coris-design` @ `02430e5`: `screens/MenuBar.dc.html`.

## Summary

The menu items, their labels and their actions exist (`035`); each lacks a handler. The rules that
turn a text and its selections into new ones go to a new core module, `coris_project::edit`
(R1, R4–R6). `Editors` applies a result as one replacement, which the editor component undoes in one
step, and puts the user's selections back itself, because the component restores only the replaced
span (R2, checked with a test). Changes since the last commit are read in the background with
`coris_git`, as blame is (R7). Go to Line is a `:` scope of the palette (R8). Save All, Save As…,
Revert File and Open File… extend `Editors` and `editing.rs` (R10–R12). Handlers are registered only
while an item can act, which enables it in the menu, the palette and for its key at once (R3).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new dependency. `gpui-kit` 0.13 (editor component, `SyntaxHighlighter`),
`coris_git` (`head_commit`, `file_at`, libgit2's diff).

**Storage**: user `settings.json`: `editor.auto_save` (exists) and `editor.render_whitespace` (new).
Nothing else is saved.

**Testing**: unit tests in `coris_project::edit`, `coris_git::diff`, `coris_workspace::palette` and
`coris_settings`; GPUI window tests in `coris_ui`, per [quickstart](./quickstart.md).

**Target Platform**: macOS and Linux; the keys differ by platform (spec, Shortcuts).

**Project Type**: desktop app.

**Performance Goals**: each command under 100 ms in a file of 10,000 lines (SC-003). Measured in a
debug build on a file of 10,001 lines (407 kB): replacing the whole text 12 ms, parsing it and
listing its strings and comments 57 ms, diffing it 6 ms.

**Constraints**: one command is one undo step that brings back text and selections (SC-005);
comparing with the last commit never runs on the UI thread (FR-007).

**Scale/Scope**: 26 menu items, files up to 5 MiB.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Comments, lines, occurrences, brackets and expanding in `coris_project::edit`; changed rows and the next one in `coris_git::diff`; reading "42:7" in `coris_workspace::palette`. `coris_ui` passes text and selections in and applies what comes back. |
| II. Core logic is tested | yes | Unit tests with each core function; window tests per story (FR-017). |
| III. Untrusted until the user says | yes | Open File… goes through `open_file`, which runs nothing and trusts no folder. The last commit is read with `git2`: no process, hook or filter. |
| IV. No credentials | yes | None involved. |
| V. Protocols behind our own types | yes | `git2` stays in `coris_git` (rows come out as `Range<usize>`). The syntax tree is read only in `coris_ui`, through the component; the core gets byte ranges. |
| VI. Simplicity | yes | No crate, trait or dependency. One core module, two UI modules. |

## Project Structure

### Documentation (this feature)

```text
specs/068-editor-commands/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md      # coris_project::edit, coris_git, coris_workspace, coris_settings
│   └── commands.md      # every item: action, when enabled, key, key context
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_project/src/edit.rs              # Sel, Edit, applying small edits as one (R1)
crates/coris_project/src/edit/comments.rs     # comment forms, line and block comments (R4)
crates/coris_project/src/edit/lines.rs        # move, copy, duplicate, line ends
crates/coris_project/src/edit/select.rs       # occurrences, brackets, expand (R5, R6)
crates/coris_project/src/doc.rs               # reading a text from bytes, shared with R7
crates/coris_git/src/diff.rs                  # changed_rows, next_change (R7)
crates/coris_workspace/src/palette.rs         # Scope::Line, parse_line (R8)
crates/coris_workspace/src/menu.rs            # owner of the built items
crates/coris_settings/src/lib.rs              # editor.render_whitespace
crates/coris_ui/src/editor/edits.rs           # apply an Edit, undo steps, expand and occurrence state (R2)
crates/coris_ui/src/editor.rs                 # jump, save_all, save_as, whitespace, user edits (R9–R12)
crates/coris_ui/src/edit_commands.rs          # Shell handlers, when each is registered, keys (R3)
crates/coris_ui/src/line_changes.rs           # rows changed since the last commit, per open file (R7)
crates/coris_ui/src/{editing,menus,palette,files,keymap_view,syntax,lib}.rs
docs/ARCHITECTURE.md                          # coris_project row, editor section
specs/{008-command-palette,018-editor,035-menu-bar}/   # items now built (FR-018)
```

**Structure Decision**: `coris_project` holds the text rules because it already owns the editor's
text (`doc`: reading, line endings, `language_for`). `editor/edits.rs` is a child of `editor`, so
`OpenDoc`'s fields stay private, as `agent_sessions/` does.

## Order of work

The stories ship in order. The first needs no text edits, the second brings `Edit` and the undo
steps, which the fourth and fifth reuse.

1. **Shared**: key context `FileEditor`, handler registration, `Editors::jump`.
2. **US1**: palette `:`, changes since the commit, last edit.
3. **US2**: `coris_project::edit`, undo steps, comments and lines.
4. **US3**: Save All, Save As…, Revert File, Auto Save, New File, Open File….
5. **US4**: cursors and occurrences.
6. **US5**: brackets, expand, whitespace.
7. **Close**: the test that goes through the list (SC-002), documents (FR-018), full gates.

## Risks

| Risk | Handling |
|---|---|
| The component changes what it selects after Undo; our steps would no longer match and only the replaced span would be selected | A window test per SC-005 case fails on such an update. The version is pinned. |
| A key of this spec reaches the find bar's field inside the editor | The bindings ask for the component's `mode == editor`; a window test types in the find bar. |
| Save As… leaves the language server hooks on the old path | Save As… clears them so `lsp_sync_docs` installs new ones; tested. |

## Complexity Tracking

None.
