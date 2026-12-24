---

description: "Task list for the Settings screen"
---

# Tasks: Settings screen

**Input**: Design documents from `specs/007-settings/`

**Prerequisites**: plan.md, spec.md (clarified 2026-12-13), research.md (R1–R7), data-model.md, contracts/settings-api.md, contracts/ui.md, quickstart.md

**Tests**: Requested (constitution II, SC-003). `coris_settings` and `coris_workspace` get unit tests; the Settings screen gets window tests in `crates/coris_ui/src/settings_view.rs`.

**Order**: User Story 4 (Part B, P2) comes before User Story 3 because the switch to JSON rewrites the settings fixtures every later test uses (the fake agent's entry included); User Story 1 (P1) does not depend on its behavior but follows T007, which edits the same `coris_ui` files.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1, US3, US4 from spec.md (US2 was removed by the clarification)

---

## Phase 1: Setup

- [X] T001 Add `jsonc-parser = { version = "0.34", features = ["cst", "serde"] }` to `[workspace.dependencies]` in `Cargo.toml` and to `crates/coris_settings/Cargo.toml` (research R1); `toml` and `toml_edit` are removed in T006 once unused.

---

## Phase 2: User Story 4 — Settings are stored as JSON (P2, Part B)

**Goal**: the three layers read and write JSON; user and folder files accept comments and trailing commas; writing one key keeps the rest of the file.

**Independent test**: `cargo test -p coris_settings -p coris_workspace`; write a value to the user layer and find it in `settings.json` with the file's comments kept.

- [X] T002 [US4] In `crates/coris_settings/src/layers.rs`, hold `Layer.table` as `Table = serde_json::Map<String, Value>` (data-model.md `Layer.table`); parse user and project files with `jsonc_parser::parse_to_serde_value` and fill `LayerError.line`/`column` from `line_display`/`column_display` (data-model.md `Layer.error`); a top level that is not an object is an error at 1:1; read the workspace file with `serde_json` as today (R3); `add_project` reads `.coris/settings.json`; port `merge`, `strip_user_only`, `check` and `resolve` (`serde_json::from_value`) to JSON; remove `json_to_table`/`table_to_json`; export `Table` from `lib.rs` (contracts/settings-api.md).
- [X] T003 [US4] In `crates/coris_settings/src/write.rs`, `write(scope, key, serde_json::Value)`: edit user and project files through `jsonc_parser::cst::CstRootNode` (R2: `object_value_or_set` per parent, `set_value` or `append` for the leaf, a non-object parent is an error, a file that does not parse is not written); keep `edit_json` for the workspace; on success record `SettingsStore.last_written` (data-model.md `SettingsStore.last_written`) and add `last_written()`; a read-only file returns `SettingsError::Io` and changes nothing.
- [X] T004 [US4] Rewrite the tests of `crates/coris_settings/src/layers.rs`, `write.rs` and `lib.rs` in JSON, and add: comments and trailing commas read; a syntax error names line and column and keeps the last values; writing one key keeps comments, key order and indentation; a non-object parent fails; a read-only file fails unchanged; `last_written` before and after a write; a leftover `settings.toml` is not read. Update the crate docs in `lib.rs` to `settings.json`.
- [X] T005 [US4] In `crates/coris_workspace`, make `Workspace.settings` a `serde_json::Map` (data-model.md `Workspace.settings`) in `src/lib.rs` and `src/file.rs` (no conversion), fix the doc in `src/paths.rs`, and port the `file.rs` test to a JSON `settings` object.
- [X] T006 [US4] Remove `toml` and `toml_edit` from `crates/coris_settings/Cargo.toml`, `crates/coris_workspace/Cargo.toml` and `[workspace.dependencies]` in `Cargo.toml`; `cargo tree -i toml` shows no direct use.
- [X] T007 [US4] In `crates/coris_ui`, open the user file as `settings.json` in `src/startup.rs` and `src/visual.rs`, pass `serde_json::Value` to `write` in `startup.rs` tests, and rewrite every TOML settings fixture as JSON: the `FAKE` agent entry in `src/agent_sessions.rs`, and the `.coris/settings.toml` fixtures in `src/workspace_actions.rs`, `src/editor.rs`, `src/files.rs`, `src/search.rs`; the settings-watch tests (US4/AC3) and the settings banner test (US4/AC4, `path:line:column` from the JSONC parser) run on `settings.json`; `cargo test -p coris_ui` passes.

**Checkpoint**: settings are JSON everywhere; behavior unchanged otherwise.

---

## Phase 3: User Story 1 — Open settings and find a section (P1, Part A)

**Goal**: Settings opens as a center tab from the gear and the key, with its navigation, placeholder pages and status bar.

**Independent test**: open Settings in a window test; the tab is active, the right sidebar hidden, the navigation 180 wide with five 30-high rows, a placeholder page reads "Not available yet".

- [X] T008 [P] [US1] Add `SETTINGS_NAV_WIDTH` (180), `SETTINGS_NAV_ROW_HEIGHT` (30), `SETTINGS_CONTENT_PADDING_Y` (20), `SETTINGS_CONTENT_PADDING_X` (28), `SETTINGS_SECTION_GAP` (22), `SETTINGS_HEADING_SIZE` (16), `AGENT_ROW_HEIGHT` (44), `AGENT_NAME_WIDTH` (100), `AGENT_CLI_WIDTH` (60) to `crates/coris_ui/src/theme.rs`, taking any other value from `../shoal-design/coris/screens/Settings.dc.html`.
- [X] T009 [US1] New module `crates/coris_ui/src/settings_view.rs`: `SettingsSection` (data-model.md `SettingsSection`), `actions!(settings, [OpenSettings])` bound in `init` to `cmd-,` on macOS and `ctrl-,` elsewhere with no context (R4); `Shell.settings_section`, `Shell::open_settings`, `Shell::select_settings_section` (contracts/ui.md); register the module and `init` in `src/lib.rs`, add `CenterTab::Settings`.
- [X] T010 [US1] Render the Settings body in `settings_view.rs`: navigation (`settings-nav`, rows `settings-nav-<section>`, current row `SELECTED` + `FOREGROUND_BRIGHT`, others `MUTED`, aria label with " (current)"), content (`settings-content`, padding 20 × 28), a placeholder page (`settings-placeholder`: heading + "Not available yet" in `MUTED`) for every section but Agents (R5).
- [X] T011 [US1] Wire it in: the center body and a closable `center-tab-Settings` tab in `crates/coris_ui/src/chat.rs`; the right sidebar hidden while `CenterTab::Settings` is active in `src/lib.rs`; the title bar gear becomes the `title-settings` button dispatching `OpenSettings` in `src/title_bar.rs`.
- [X] T012 [US1] Status bar in `crates/coris_ui/src/status_bar.rs`: while Settings is active, `status-settings` "Settings" on the left and `status-saved` "Saved to <file>" on the right from `SettingsStore::last_written()` with the home directory as `~`, nothing before a write (R7).
- [X] T013 [US1] Window tests in `settings_view.rs`: the gear and the key open Settings and hide the right sidebar; closing the tab brings the sidebar back; the navigation is 180 wide with 30-high rows and marks the current entry; General, Permissions, Appearance, Keymap show the placeholder; Agents returns; the status bar reads "Settings", and "Saved to …" after a `write`; opening Settings starts no process (SC-005).

**Checkpoint**: US1 independently testable.

---

## Phase 4: User Story 3 — See the configured agents (P2)

**Goal**: the Agents section lists the registry's agents with their commands and found state.

**Independent test**: with the fake agent in the user settings, its row reads Found; an agent whose command does not exist reads Not found.

- [X] T014 [US3] Agents section in `crates/coris_ui/src/settings_view.rs` (R6, data-model.md Agent row): `settings-agents` heading "Agents" and the description line; one `settings-agent-<id>` row per `AgentSessions` registry entry, 44 high: name (100), chat command ("—" when none) passed through `coris_agent::redact` with the agent's `env` values (FR-011, R6), in the code font cut with an ellipsis, with a tooltip and `aria_label` holding the full redacted command (`settings-agent-<id>-chat`), CLI command (60, "—" when none), state (`settings-agent-<id>-state`, "Found" `SUCCESS` / "Not found" `MUTED`), Edit button (`settings-agent-<id>-edit`); then `settings-add-agent` "+ Add agent". Edit and Add have no handler (FR-005). Expose the registry's entries from `crates/coris_ui/src/agent_sessions.rs` if needed (`pub(crate)` accessor).
- [X] T015 [US3] Window tests in `settings_view.rs`: the fake agent's row reads Found with its chat command; an agent with a missing command reads Not found; rows are 44 high; Edit and "+ Add agent" render and clicking them changes nothing; a long chat command keeps the row height and its `aria_label` holds the full text; a command with an `sk-…` argument shows `‹redacted›` (FR-011); changing the user `agents` updates the table (US4/AC5).

**Checkpoint**: all stories work.

---

## Phase 5: Polish

- [X] T016 [P] Update `docs/ARCHITECTURE.md`: dependency table (`jsonc-parser` replaces `toml`/`toml_edit`), Settings section (`settings.json` paths, JSONC, key-only writes), the `[lsp]` example in JSON.
- [X] T017 [P] Add a `settings` view to `crates/coris_ui/examples/shot.rs` (and its usage line) that opens Settings.
- [X] T018 Run the visual check against `Settings.dc.html` at 1440×900 (SC-002) and fill the spec's Deviations table in `specs/007-settings/spec.md`.
- [X] T019 Run the quality gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) (SC-001).

---

## Dependencies & Execution Order

- T001 → T002 → T003 → T004; T005 after T002; T006 after T003–T005; T007 after T006.
- US1 (T009–T013) after T007: T007 and T011 touch the same `coris_ui` files and T013 runs in the same test suite; T012's "Saved to" needs T003. T008 can start at once.
- US3 (T014–T015) needs T009–T011 (the Settings body) and T007 (JSON fixtures).
- Polish after all stories; T016 and T017 in parallel.

## Parallel Examples

- While Phase 2 runs: T008 (theme constants).
- Phase 5: T016 (docs) with T017 (shot example).

## Implementation Strategy

1. MVP: Phase 1 + Phase 3 (US1) gives an openable Settings screen.
2. Phase 2 (US4) settles the format before any page writes settings.
3. Phase 4 (US3) fills the Agents section.
4. Polish, visual check, gates; report before committing.

## Phase 6: Convergence

- [X] T020 Rewrite the doc comments that still name settings in TOML syntax (`[agents]`, `[agents.<id>]`) as JSON keys (`agents`, `agents.<id>`) in `crates/coris_settings/src/lib.rs`, `crates/coris_settings/src/layers.rs` and `crates/coris_ui/src/agent_sessions.rs` per FR-008 (partial)
- [X] T021 Record in `specs/007-settings/data-model.md` (Layer validation) that a `null` value means "not set" and is dropped at every depth, as `coris_settings` does and `docs/ARCHITECTURE.md` states, per plan: JSON layers (unrequested)
