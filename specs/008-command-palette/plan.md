# Implementation Plan: Command palette

**Branch**: `feat/008-command-palette` | **Date**: 2026-12-13 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/008-command-palette/spec.md`, clarified on 2026-12-13.

**Design reference**: `corisdev/coris-design` @ `c6021cd`; `screens/CommandPalette.dc.html` is unchanged at `ec65498`.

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

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: none new. `coris_project` already uses `ignore`, `coris_workspace` already uses `rusqlite`, and `gpui-kit` stays limited to `coris_ui`.

**Storage**: a new table `palette_recent` in the state database (`state.sqlite3`), with `SCHEMA_VERSION` going from 2 to 3. `CREATE TABLE IF NOT EXISTS` upgrades older files. Settings layers are not touched.

**Testing**:
- `coris_workspace` unit tests: query prefixes, matching and ranking, group cap and order, binding labels, recent touch, ordering, limit and per-workspace separation, and a schema 2 file upgrading.
- `coris_project` test: `list_files` with a temporary folder (nesting, `.git`, ignore on and off, cancel).
- `coris_ui` window tests (R10): open, close, focus restore, filtering, prefixes, keyboard and pointer choosing, recents, nothing matches, highlight kept across a late batch, Ctrl Shift P opening on `>`, and the Linux terminal check for both keys.

**Target Platform**: macOS and Linux desktop.

**Project Type**: desktop application in a Cargo workspace. Touches `crates/coris_workspace`, `crates/coris_project`, `crates/coris_ui` and `docs/ARCHITECTURE.md`.

**Performance Goals**: first results within 200 ms of a keystroke in a 100,000-file workspace (SC-004). Typing never waits on the walk or the scorer (US3.6), and late results do not move the highlight (FR-006).

**Constraints**:
- Opening the palette executes nothing from the repository and starts no language server (FR-009, constitution III).
- No new dependency.
- Sizes are within 1 px of the design (SC-002).
- Paths use `std::path` only.

**Scale/Scope**: about 250 lines of core code plus tests in `coris_workspace`, about 60 in `coris_project`, and one UI module of about 600 lines with tests. There are small edits in `title_bar.rs`, `theme.rs`, `terminals.rs`, `lib.rs` and `state.rs`.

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

## Project Structure

### Documentation (this feature)

```text
specs/008-command-palette/
├── plan.md              # This file
├── research.md          # Decisions R1–R11
├── data-model.md        # Query, ItemKey, Candidate, Ranked, palette_recent, Palette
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

**Structure Decision**: one new module in each of the three crates involved. The UI module follows `branch_picker.rs`, the existing overlay with a filter field. No new crate.

## Complexity Tracking

No constitution violations.
