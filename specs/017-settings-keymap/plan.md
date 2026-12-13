# Implementation Plan: Settings, Keymap page

**Branch**: `feat/017-settings-keymap` | **Date**: 2026-12-13 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/017-settings-keymap/spec.md`, clarified on 2026-12-13.

**Design reference**: `corisdev/coris-design` @ `c6021cd`. At `ec65498`, `screens/SettingsKeymap.dc.html` changes only the shared chrome (the sessions header, the agents footer and the Git entry in the navigation); the Keymap content is the same.

## Summary

The Keymap page lists every command a user can run, in six groups (Clarification Q5). Each row shows its keys as caps, a When phrase and a Source. Search matches names, or keys when a combination is pressed, and All / Changed / Conflicts filter the rows.

Pressing a binding records one combination or a two-step chord. A conflict is marked on both rows, and Reset returns to the default. Changes go to `~/.config/coris/keymap.json` (Clarification Q1), which holds only the user's differences, and they apply at once. "VS Code" is the only base keymap (Q2). When two bindings are equally specific, User wins over Default and a later entry wins over an earlier one (Q3).

Part A and Part B are built together on the real keymap (research R1). Three small actions from the design are added (Q4): Toggle sessions sidebar, Toggle right sidebar and Go to file. New session becomes an action with no keys.

- **`coris_settings`**: a new `keymap` module holds the file format, resolving rows, conflicts, filters and search, the entries to write after a change, and key caps (R2, R3, R5, R7, R8).
- **`coris_workspace`**: `palette::Scope` gains `Files` for Go to file (R9).
- **`coris_ui`**:
  - a new `keymap_view` module holds the catalogue, the base snapshot and applying it to GPUI (R4), recording (R6), the page, the When labels, and the `Shell` methods;
  - `settings_view` routes Keymap to the page;
  - `lib.rs` adds the sidebar toggles, the keymap state, the status line and the watcher hook;
  - `palette.rs` adds Go to file;
  - `agent_sessions.rs` or `new_session.rs` adds the New session action;
  - `terminals.rs` adds the Linux keys;
  - `theme.rs` adds the tokens;
  - `visual.rs` and `examples/shot.rs` add a `keymap` mode.
- **`docs/ARCHITECTURE.md`**: records the keymap data flow and marks the keymap part of M7 done.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: none new. `coris_settings` already has `jsonc-parser` and `serde_json`. GPUI's `KeyBinding::load`, `App::build_action`, `App::clear_key_bindings` and `App::intercept_keystrokes` are used only in `coris_ui`.

**Storage**: `~/.config/coris/keymap.json`, user only (FR-010), written atomically. No change to the state database or the settings layers.

**Testing**:
- `coris_settings::keymap` unit tests (R12).
- `coris_ui` window tests for the page, search, filters, recording (combination, chord with the clock advanced, Escape), conflict, Reset, "+ Add", a binding working at once, a hand edit applied, a skipped entry, the new actions, and the Linux terminal keys.

**Target Platform**: macOS and Linux desktop. Keys are shown with ⌘ ⌥ on macOS and Ctrl Alt on Linux (FR-005).

**Project Type**: desktop application in a Cargo workspace.

**Performance Goals**: a recorded binding works within one second (SC-004). In practice applying is synchronous, a few hundred bindings.

**Constraints**:
- Nothing from a repository can change bindings (FR-010).
- No new dependency.
- Sizes within 1 px of the design (SC-002).
- `std::path` only.

**Scale/Scope**: about 300 lines of core code plus tests in `coris_settings`, and one UI module of about 800 lines with tests. Small edits in `lib.rs`, `settings_view.rs`, `palette.rs`, `terminals.rs`, `theme.rs`, the visual tooling and `coris_workspace::palette`.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. The file format, resolving, conflicts, filters, search, the entries to write and key caps are in `coris_settings`, as plain strings. `coris_ui` only snapshots and applies GPUI bindings, records keys, and draws the rows. |
| II. Core logic tested | Pass. Unit tests cover every core function. Window tests cover focus, recording, search input and the bindings taking effect (R12). |
| III. Untrusted code | Pass. The keymap is user only. No workspace or folder file is read for bindings (FR-010). An entry names an action Coris already has; it cannot run a command line. |
| IV. No credentials | Pass. The file holds keys, action names and contexts only. |
| V. Protocol types contained | Pass. No ACP, LSP or `git2` types are involved. GPUI types stay in `coris_ui`. |
| VI. Simplicity | Pass. No new crate, trait or dependency. Defaults are read from the bindings modules already make, not copied into a table (R4). One base keymap only (Q2). |

Re-check after Phase 1: unchanged, all pass.

## Project Structure

### Documentation (this feature)

```text
specs/017-settings-keymap/
├── plan.md              # This file
├── research.md          # Decisions R1–R12
├── data-model.md        # KeymapEntry, Skipped, DefaultBinding, Row, Filter, Query, catalogue, page state
├── quickstart.md        # Checks by test, by shot and by hand
├── contracts/
│   └── ui.md            # Actions, When labels, element ids, Shell methods, visual contract
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/
├── coris_settings/src/
│   ├── keymap.rs                     # new: read/write, resolve, conflicts, filter, search, set/reset, key_caps, tests
│   ├── write.rs                      # write_atomic shared with keymap (pub(crate))
│   └── lib.rs                        # pub mod keymap
├── coris_workspace/src/
│   └── palette.rs                    # Scope::Files
└── coris_ui/src/
    ├── keymap_view.rs                # new: catalogue, KeymapBase, apply, recording, page, Shell methods, window tests
    ├── settings_view.rs              # Keymap section → keymap_page
    ├── palette.rs                    # GoToFile action and binding
    ├── new_session.rs                # NewSession action (no keys)
    ├── lib.rs                        # Shell.keymap, sidebar flags and toggles, status line, watcher reload, init order
    ├── sessions.rs / right_sidebar   # hidden when toggled off
    ├── terminals.rs                  # ctrl-b, ctrl-alt-b, ctrl-p in KEYS_FOR_PROGRAMS (Linux)
    ├── theme.rs                      # KEYMAP_* tokens
    ├── visual.rs, examples/shot.rs   # keymap mode
docs/ARCHITECTURE.md                  # keymap data flow, M7 note
```

**Structure Decision**: one new module in `coris_settings` and one in `coris_ui`, following `008`'s split of core logic and view. No new crate.

## Complexity Tracking

No constitution violations.
