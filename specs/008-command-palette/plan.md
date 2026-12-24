# Implementation Plan: Command palette

**Branch**: `feat/008-command-palette` | **Date**: 2026-12-13 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/008-command-palette/spec.md`, clarified on 2026-12-13. Part C (User Stories 4 to 6, FR-010 to FR-015, design `de6c5d2` and `b0b3d17`) was planned on 2026-12-13 after the spec's design sync; see [Part C](#part-c-quick-pick-and-command-center).

**Design reference**: `shoaldev/shoal-design` @ `c6021cd`; `screens/CommandPalette.dc.html` is unchanged at `ec65498`.

## Summary

Ctrl K, or a click on the title bar's command field, opens a 640-wide palette over a dimmed window. Ctrl Shift P (⌘⇧P) opens it with `>` typed, as in VS Code. The palette searches sessions, files, symbols and commands as one list, grouped in that order. `>` keeps only commands and `@` only symbols. With an empty query it shows the items recently opened through it in this workspace. Up and Down move through all groups, Enter opens the item, and Escape or a click outside closes the palette and gives focus back.

Part A and Part B are built together (research R1): sessions, files, the editor and the target views already exist. Symbols come only from running language servers (Clarification Q2). `coris_lsp` has no client yet, so the SYMBOLS group is empty in the app until `019-lsp` and is tested with `sample.rs` data. FILES matches names and paths, not contents (Clarification Q3).

- **`coris_workspace`**: a new `palette` module holds query parsing, an in-house fuzzy scorer, ranking with a per-group cap, the empty-query recent order, and key-binding labels. `StateStore` gets a `palette_recent` table (schema 3).
- **`coris_project`**: a new `files` module lists a folder's files on worker threads, streaming batches, with the Search tab's ignore rules.
- **`coris_ui`**:
  - a new `palette` module holds the overlay, keys, focus save and restore, the command table, the item rows, and the `Shell` methods;
  - the title bar field opens the palette on click;
  - `theme.rs` gets the palette tokens and the backdrop;
  - on Linux, `ctrl-k` and `ctrl-shift-p` join the terminal's `KEYS_FOR_PROGRAMS`.
- **`docs/ARCHITECTURE.md`**: records the palette data flow and the new modules.

## Part C: quick pick and command center

Parts A and B are built. Part C turns the palette into the quick pick of design `de6c5d2` (research R12 to R20):

- **Command center.** It replaces the "Jump to…" field: Back, Forward and a 420 box with the workspace name. Ctrl K no longer opens anything.
- **Three modes.** Files (Ctrl P or a click on the box) shows mode rows, then recent sessions and files, in one list with no headings. Commands (`>` or Ctrl Shift P) shows "Category: Name" rows with key caps, recently used first. Recent (Ctrl R) lists recent folders and workspaces, with × to forget a row and Ctrl+Enter to open in a new window.
- **Prefixes.** `%` hands the text to the Search view, `#` lists sessions, `@` lists the active editor's symbols (from `019-lsp`; empty until then), and `?` lists the modes.
- **Back and Forward.** They walk a per-window history of places in a new core module `coris_workspace::nav`.
- **Commands.** Every command is listed. One that cannot run says why instead of running (US5.2).

**Open question taken as decided.** The spec's open clarification (where Back and Forward go) is planned with its recommended answer (R17). It should be confirmed, and the Clarifications line filled in, before `/speckit-tasks`.

**Spec corrections to make before tasks**, all from the design or from US5.2:

- **Edge case.** "A command that cannot run now … is not listed" contradicts US5.2. It should read "is listed and says why when chosen" (R15).
- **US4.1.** The box outline is `border-strong` and the name is in `foreground`, per the design's values (R19).
- **SC-002.** It still gives the 640 / 96 / 48 / 34 sizes; it should give the quick pick's 600 / 4 / 28 / 24.
- **Deviations to add.**
  - On macOS Back and Forward use ⌃- and ⌃⇧-, because ⌥← and ⌥→ move by word in text (R18). `017` FR-008a should say the same.
  - The Files placeholder drops ": to go to line" (R13).
  - The workspace chip stays until `035` lands (R12).

**Owned elsewhere**: the menus, and FR-012's one command per menu item (`035-menu-bar`, which adds entries to this table); Ctrl T (`019-lsp`); Ctrl N (`030`); removing the chip (`001` via `035`).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: none new. `coris_project` already uses `ignore`, `coris_workspace` already uses `rusqlite`, and `gpui-kit` stays limited to `coris_ui`.

**Storage**: a new table `palette_recent` in the state database (`state.sqlite3`), with `SCHEMA_VERSION` going from 2 to 3. `CREATE TABLE IF NOT EXISTS` upgrades older files. Settings layers are not touched. Part C adds no storage: Recent mode reads and forgets rows of the existing `recent` table (FR-013), and the back/forward history lives in memory per window.

**Testing**:
- `coris_workspace` unit tests: query prefixes, matching and ranking, group cap and order, binding labels, recent touch, ordering, limit and per-workspace separation, and a schema 2 file upgrading.
- `coris_project` test: `list_files` with a temporary folder (nesting, `.git`, ignore on and off, cancel).
- `coris_ui` window tests (R10): open, close, focus restore, filtering, prefixes, keyboard and pointer choosing, recents, nothing matches, highlight kept across a late batch, Ctrl Shift P opening on `>`, and the Linux terminal check for both keys.
- Part C (R20):
  - `coris_workspace` unit tests for the new prefixes, the merged and empty-input orders, `nav::History` and `is_workspace_file`;
  - `coris_ui` window tests for the command center, the three modes, mode rows, `#`, `@`, `%`, unavailable commands, Recent's × and Enter, Back and Forward, Ctrl K doing nothing, and the terminal keys on both platforms.

**Target Platform**: macOS and Linux desktop.

**Project Type**: desktop application in a Cargo workspace. Touches `crates/coris_workspace`, `crates/coris_project`, `crates/coris_ui` and `docs/ARCHITECTURE.md`.

**Performance Goals**: first results within 200 ms of a keystroke in a 100,000-file workspace (SC-004). Typing never waits on the walk or the scorer (US3.6), and late results do not move the highlight (FR-006).

**Constraints**:
- Opening the palette executes nothing from the repository and starts no language server (FR-009, constitution III).
- No new dependency.
- Sizes are within 1 px of the design (SC-002).
- Paths use `std::path` only.

**Scale/Scope**: about 250 lines of core code plus tests in `coris_workspace`, about 60 in `coris_project`, and one UI module of about 600 lines with tests. There are small edits in `title_bar.rs`, `theme.rs`, `terminals.rs`, `lib.rs` and `state.rs`.

Part C adds:
- about 120 core lines plus tests (`palette` changes and `nav`);
- a rewrite of the overlay's render and keys in `coris_ui::palette`, with roughly the same size;
- a new command center in `title_bar.rs`;
- `nav` recording in `editing.rs`, `searching.rs` and `agent_sessions.rs`;
- key changes in `terminals.rs` and `keymap_view.rs`;
- new tokens and the removal of the old ones in `theme.rs`;
- `widgets::key_cap`.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. Matching, ranking, recents and binding labels live in `coris_workspace`, and the file walk lives in `coris_project`, both without GPUI. The UI module only turns state into rows and actions into calls. The command table stays in `coris_ui` because its entries are GPUI actions (R2). |
| II. Core logic tested | Pass. Every core function has unit tests; the overlay's focus, input and selection have window tests (R10). |
| III. Untrusted code | Pass. The walk only reads directory entries. No language server starts (FR-009). Recents live in the state database, not in the repository or a settings layer. Choosing a command runs an existing action, which keeps its own trust checks. |
| IV. No credentials | Pass. Recents store session ids, paths and command ids only. |
| V. Protocol types contained | Pass. `ItemKey` and `Candidate` are plain types. Future LSP symbols reach the palette as these types, not as `lsp_types`. Sessions are passed by id and title, not as ACP types. |
| VI. Simplicity | Pass. No new crate, trait or dependency. One module per layer. The scorer is in-house (about 80 lines) instead of a new dependency (R3). The file index is a walk on open, not a watched index (R4). |

Re-check after Phase 1: unchanged, all pass.

**Part C** (checked before research and again after design):

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. Prefix parsing, merged ordering and the back/forward history (`coris_workspace::nav`) are plain logic in the core. The UI records places and draws rows. |
| II. Core logic tested | Pass. `nav` and the new `palette` rules have unit tests; modes, keys, focus and the command center have window tests (R20). |
| III. Untrusted code | Pass. Opening a recent folder goes through the same `open_workspace` path as today, which executes nothing (FR-014). Recents and trust stay in SQLite. `@` starts no language server (FR-009). |
| IV. No credentials | Pass. Only paths, session ids and command ids are stored. |
| V. Protocol types contained | Pass. `nav::Place` holds a session id string, not an ACP type; symbols stay `PaletteSymbol`. |
| VI. Simplicity | Pass. One new core module (`nav`), justified by real logic with tests, and no new crate, trait or dependency. The `recent` table is reused. The commands-from-menus registry is not built ahead of `035`. `TogglePalette` is kept unbound only so user keymaps that name it still load. |

## Project Structure

### Documentation (this feature)

```text
specs/008-command-palette/
├── plan.md              # This file
├── research.md          # Decisions R1–R11; Part C R12–R20
├── data-model.md        # Query, ItemKey, Candidate, Ranked, palette_recent, Palette; Part C Mode, nav::History
├── quickstart.md        # How to check the feature by hand and by test
├── contracts/
│   └── ui.md            # Actions, keys, element ids, Shell methods, visual contract
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/
├── coris_workspace/src/
│   ├── palette.rs                    # new: Query, ItemKey, score, rank, recent_order, binding_label, tests
│   ├── state.rs                      # palette_recent table, schema 3, touch/list, tests
│   └── lib.rs                        # pub mod palette
├── coris_project/src/
│   ├── files.rs                      # new: list_files, tests
│   └── lib.rs                        # pub mod files
└── coris_ui/src/
    ├── palette.rs                    # new: Palette entity, overlay, keys, command table, Shell methods, window tests
    ├── sample.rs                     # sample symbols for tests
    ├── title_bar.rs                  # command field: id, click opens the palette
    ├── terminals.rs                  # ctrl-k, ctrl-shift-p in KEYS_FOR_PROGRAMS (Linux)
    ├── theme.rs                      # PALETTE_* tokens, BACKDROP, BACKDROP_ALPHA
    └── lib.rs                        # Shell.palette, file_index, palette_recent; init; overlay in render
docs/ARCHITECTURE.md                  # palette data flow
```

Part C touches:

```text
crates/
├── coris_workspace/src/
│   ├── palette.rs        # Mode, new Scope variants and prefixes, merged rank, recent and command orders
│   ├── nav.rs            # new: Place, History, NAV_LIMIT, NAV_JUMP_LINES, tests
│   ├── state.rs          # RecentWorkspace::is_workspace_file
│   └── lib.rs            # pub mod nav
└── coris_ui/src/
    ├── palette.rs        # quick pick: modes, mode rows, Recent rows, footer, new actions, go_back/forward
    ├── title_bar.rs      # command center (Back, Forward, the box); "Jump to…" field removed
    ├── widgets.rs        # key_cap
    ├── theme.rs          # QUICK_PICK_* tokens; the old PALETTE_* and BACKDROP tokens removed
    ├── terminals.rs      # Linux list changes; macOS ctrl-r NoAction
    ├── keymap_view.rs    # new entries; Open command palette unbound
    ├── search.rs         # set_query no longer behind visual-test
    ├── editing.rs, searching.rs, agent_sessions.rs  # record_place calls
    └── examples/shot.rs  # quick-pick=<mode>
docs/ARCHITECTURE.md      # quick pick modes and the nav history
```

**Structure Decision**: one new module in each of the three crates involved. The UI module follows `branch_picker.rs`, the existing overlay with a filter field. No new crate.

## Complexity Tracking

No constitution violations.
