# Implementation Plan: Settings screen

**Branch**: `feat/007-settings` | **Date**: 2026-12-13 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/007-settings/spec.md`, clarified on 2026-12-13.

**Design reference**: `corisdev/coris-design` @ `c6021cd`. Screen: `screens/Settings.dc.html`.

## Summary

Part A adds a Settings tab to the center column: a 180-wide navigation (General, Agents, Permissions, Appearance, Keymap), the Agents section with the table of the agent registry, placeholder pages for the four entries not built yet, and the status bar's "Settings" / "Saved to <file>". Part B moves the settings files from TOML to JSON with comments (JSONC), as Zed and VS Code store theirs. Both parts are built together on real data.

- **`coris_settings`**:
  - layers hold a JSON object (`serde_json::Map`) instead of a `toml::Table`;
  - the user and folder files become `settings.json`, parsed as JSONC (comments, trailing commas) with line and column on a syntax error;
  - `write` takes a `serde_json::Value` and edits only that key through a JSONC syntax tree, so comments, order and indentation stay (research R2);
  - `last_written()` returns the file of the last successful write, for the status bar;
  - `toml` and `toml_edit` leave the crate; `jsonc-parser` comes in (research R1).
- **`coris_workspace`**: `Workspace.settings` becomes a `serde_json::Map`; the `json_to_table` / `table_to_json` conversions go away; `toml` leaves the crate.
- **`coris_ui`**:
  - a new module `settings_view` holds the section enum, the Settings tab body (navigation, Agents section, placeholder pages), the `OpenSettings` action and its key;
  - `CenterTab::Settings`, opened from the title bar's gear button and ⌘ , / Ctrl , (research R4);
  - the right sidebar is hidden while Settings is active;
  - the status bar reads "Settings" and, once Coris has written a settings file this session, "Saved to <file>";
  - the user settings path becomes `settings.json`, and every test fixture that wrote TOML settings writes JSON.
- **`docs/ARCHITECTURE.md`**: Settings section and dependency table name JSON files and `jsonc-parser`; the TOML `[lsp]` example becomes JSON.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: new: `jsonc-parser` 0.34 with features `cst` and `serde` (research R1), pinned in `[workspace.dependencies]`, used by `coris_settings` only. Removed: `toml` and `toml_edit` (no other crate uses them after this change). `serde_json` (with `preserve_order`) and `gpui-kit` as before.

**Storage**: settings files: `~/.config/coris/settings.json`, `<folder>/.coris/settings.json`, and the `settings` key of the `.coris-workspace` file (already JSON). No state-database change.

**Testing**:
- `coris_settings` unit tests, rewritten for JSON: missing files give defaults; layer precedence; user-only keys; a wrongly typed value drops only its layer; reload; a syntax error keeps the last values and names line and column; comments and trailing commas read; writing one key keeps comments, order and indentation; a missing file and folder are created; a read-only file fails without change; `last_written`; a leftover `settings.toml` is not read.
- `coris_workspace`: the workspace file round trip with a `settings` object.
- `coris_ui` window tests: the gear button and the key open Settings and hide the right sidebar; the navigation marks the current entry; a placeholder page reads "Not available yet"; Agents comes back; the agents table lists the fake agent as Found and a missing one as Not found, with Edit and "+ Add agent"; a long chat command is cut and its tooltip holds it; the status bar reads "Settings" and "Saved to …" after a write; opening Settings starts no process.

**Target Platform**: macOS and Linux desktop.

**Project Type**: desktop application in a Cargo workspace. Touches `crates/coris_settings`, `crates/coris_workspace`, `crates/coris_ui`, `Cargo.toml`, `docs/ARCHITECTURE.md`.

**Performance Goals**: opening Settings reads no file and starts no process: the registry's found state is the one already computed by file checks (SC-005).

**Constraints**: navigation 180 wide, agent rows 44 high, within 1 px at 1440×900 (SC-002). Colors and sizes from `theme.rs` (FR-006). No credential shown or stored (FR-011).

**Scale/Scope**: one new UI module (~350 lines with tests); `coris_settings` rewritten in place (~1,100 lines, mostly tests); fixture updates in about ten UI test modules.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. Parsing, merging, writing and `last_written` live in `coris_settings`; the agents table reads `coris_agent::Registry`; `settings_view` only renders and forwards. |
| II. Core logic tested | Pass. `coris_settings` tests cover JSONC reading, key-only writes, errors with position, read-only files; window tests cover navigation, the table and the status bar. |
| III. Untrusted code | Pass. A folder's `.coris/settings.json` is only parsed; opening Settings runs nothing (found state comes from file checks). Trusted folders stay in SQLite. |
| IV. No credentials | Pass. The screen shows commands only; no field asks for or stores a key (FR-011). |
| V. Protocol types contained | Pass. `jsonc-parser` types stay inside `coris_settings`; its public API speaks `serde_json`. No ACP type reaches `settings_view` (it uses `AgentEntry`). |
| VI. Simplicity | Pass. One new dependency, used in the same change and pinned; two removed. No new crate or trait. |

Re-check after Phase 1: unchanged, all pass.

## Project Structure

### Documentation (this feature)

```text
specs/007-settings/
├── plan.md              # This file
├── research.md          # Decisions R1–R7
├── data-model.md        # Layer, SettingsStore, SettingsSection, agent row
├── quickstart.md        # How to check the feature by hand and by test
├── contracts/
│   ├── settings-api.md  # coris_settings public API after the switch
│   └── ui.md            # Element ids, actions, keys
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                            # + jsonc-parser; − toml, toml_edit
crates/
├── coris_settings/src/
│   ├── lib.rs                        # docs, Settings tests in JSON
│   ├── layers.rs                     # JSON layers, JSONC parse, positions, last_written
│   └── write.rs                      # write(scope, key, serde_json::Value) via the JSONC tree
├── coris_workspace/src/
│   ├── lib.rs                        # Workspace.settings: serde_json::Map
│   ├── file.rs                       # no table conversion
│   └── paths.rs                      # doc: settings.json
└── coris_ui/src/
    ├── settings_view.rs              # new: sections, Settings body, agents table, OpenSettings, tests
    ├── lib.rs                        # CenterTab::Settings, hide right sidebar, init
    ├── chat.rs                       # Settings tab in the tab bar and the center body
    ├── title_bar.rs                  # gear button dispatches OpenSettings
    ├── status_bar.rs                 # "Settings", "Saved to <file>"
    ├── theme.rs                      # SETTINGS_NAV_WIDTH, AGENT_ROW_HEIGHT, …
    ├── startup.rs, visual.rs         # settings.json path
    └── agent_sessions.rs, workspace_actions.rs, editor.rs, files.rs, search.rs
                                      # test fixtures in JSON
```

**Structure Decision**: one new module in `coris_ui`, following the per-area modules there (`history.rs`, `split.rs`); `coris_settings` keeps its three files.

## Complexity Tracking

No constitution violations.
