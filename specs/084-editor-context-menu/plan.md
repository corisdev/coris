# Implementation Plan: The editor's context menu, with VS Code's names

**Branch**: `feat/084-editor-context-menu` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/084-editor-context-menu/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `f1d61ac`. The menu itself is not drawn (spec, Deviations).

## Summary

What the menu holds is a pure function of a few facts about the file and place clicked, in a new
module `coris_workspace::editor_menu`, beside the menu bar's table (R2). The editor's right-click
keeps moving the cursor as it does; its menu hook now returns an empty system menu and opens the
component's `PopupMenu`, which shows keys and takes the arrow keys (R1). Going to types and
implementations are two more requests through the code that asks for definitions, and two more
kinds of the References list (R4, R5). The chat items reuse the path of "Send to agent" (R6).
Names change where each surface keeps them, and a test compares the surfaces (R3).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new dependency. `gpui-kit` 0.13 (`PopupMenu`, the editor's
`context_menu` hook), `lsp-types` 0.97 inside `coris_lsp` only.

**Storage**: none. Action names in `keymap.json` do not change (FR-013).

**Testing**: unit tests in `coris_workspace`, `coris_project::references` and `coris_lsp` (with its
fake server); GPUI window tests in `coris_ui`, per [quickstart](./quickstart.md).

**Target Platform**: macOS and Linux.

**Project Type**: desktop app.

**Performance Goals**: the menu shows within 100 ms (SC-002). It reads only state in memory: the
capabilities the server announced, the list of repositories, the selection.

**Constraints**: opening the menu asks no server, git or disk anything (FR-008).

**Scale/Scope**: at most 15 items at once now, 9 places kept for `075`, `077` and `078`; 6 new commands.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Items, order, names and what is enabled in `coris_workspace::editor_menu`; list kinds and their words in `coris_project::references`. `coris_ui` gathers the facts and draws. |
| II. Core logic is tested | yes | Unit tests with each core function; window tests per story (FR-022); a test for the names (FR-021). |
| III. Untrusted until the user says | yes | The new requests go only to a server that already runs. The chat items fill a box and send nothing. |
| IV. No credentials | yes | None involved. |
| V. Protocols behind our own types | yes | `coris_lsp` answers with its own `Offers` and `Location`; no `lsp_types` in its public API. |
| VI. Simplicity | yes | No crate, trait or dependency. One core module and one UI module. |

## Project Structure

### Documentation (this feature)

```text
specs/084-editor-context-menu/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── commands.md      # every command: action, names, keys, when it shows and is enabled
│   └── core-api.md      # coris_workspace, coris_lsp, coris_project
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_workspace/src/editor_menu.rs     # NEW: facts in, groups of items out (R2)
crates/coris_workspace/src/menu.rs            # Go menu, names, other names for the palette (R3)
crates/coris_lsp/src/registry.rs              # type_definition, implementation, offers (R4)
crates/coris_lsp/src/server.rs                # the two client capabilities
crates/coris_lsp/src/testing.rs               # the fake server announces both
crates/coris_project/src/references.rs        # two more AskedKind, and their words (R5)
crates/coris_ui/src/editor_menu.rs            # NEW: gathers the facts, opens and draws the menu (R1)
crates/coris_ui/src/editor.rs                 # the editor's hook opens it
crates/coris_ui/src/lsp.rs                    # lsp_go_to by kind; go, list or ask again (R5)
crates/coris_ui/src/references.rs             # words from the core
crates/coris_ui/src/problems.rs               # "Send to agent" through the shared function (R6)
crates/coris_ui/src/mention_menu.rs           # a mention of lines or of a whole file (R6)
crates/coris_ui/src/{menus,edit_commands,keymap_view,palette,lib}.rs   # actions, keys, names
docs/ARCHITECTURE.md                          # coris_workspace row, the editor section
specs/{017,019,035,057,068}-*/                # where they name these commands or the menu (FR-023)
```

**Structure Decision**: the rules go to `coris_workspace` because it already owns the menu bar's
table and the palette's entries, which the names must agree with. The UI module is separate from
`tab_menu.rs`, which draws its own list.

## Order of work

1. **US1**: `editor_menu` in the core, the popup, the existing commands in it.
2. **US2**: names in the Go menu, palette and Keymap; other names; the second keys; the test that
   compares them.
3. **US3**: the two requests, the list kinds, the three commands.
4. **US4**: the shared "mention in the chat", the three commands.
5. **Close**: documents (FR-023), full gates, a look at the real window.

US1 and US2 can ship without the rest: an item whose command does not exist yet is not in the table.

## Risks

| Risk | Handling |
|---|---|
| `PopupMenu` looks different from the app's own menus (row height, colors) | It did: black, with 23 px rows. The rows are drawn with `PopupMenuItem::element`, and `apply_theme` gives the component's popups the theme's colors, which the completion list and hover popups then use too. Plan: compare a screenshot with the tab menu; set width and sizes through what the component offers. If it cannot come close, draw the rows as `tab_menu.rs` does, and add arrow keys. |
| A command acts before the focus is back in the text, so Cut or Change All Occurrences does nothing | The menu's action context is the editor's focus handle; window tests pick Cut and Change All Occurrences with the mouse and with Enter. |
| With two keys for a command, the menus show the new one | The new keys are bound before those of today, since the last one wins; a test reads the key shown. |
| A server announces a feature as `false` | `offers` reads the value, not only that it is there; tested with the fake server. |
| `PopupMenu` may not support submenus while it scrolls, which `078` needs for Peek › | `078` checks it. This feature has no submenu. |

## Complexity Tracking

None.
