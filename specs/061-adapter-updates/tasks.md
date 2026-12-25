# Tasks: Update the built-in agents' adapters without a new Coris

**Input**: `specs/061-adapter-updates/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/adapter-folder.md`, `quickstart.md`)

**Tests**: required by the constitution (II): each task that adds core behavior ships its tests in the same change; interactive UI gets GPUI window tests. The registry reply and `npm` are injected closures, folders are temporary; no test uses the network or runs `npm`.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [X] T001 Add `semver.workspace = true` to `crates/coris_agent/Cargo.toml` and an empty `pub mod adapters;` in `crates/coris_agent/src/lib.rs` with `crates/coris_agent/src/adapters.rs` (research R2). Same change as T002, which first uses it

## Phase 2: Foundational (blocks every user story)

- [X] T002 `InstalledAdapter` and `installed(agents_dir, id, recipe)` in `crates/coris_agent/src/adapters.rs`: read `<id>/<version>/` folders and the layout before 061 (contracts/adapter-folder.md "Folder"; data-model.md `InstalledAdapter.version`, `InstalledAdapter.dir`, `InstalledAdapter.program`), by file checks only. Tests: a versioned folder, the old layout, `.part` ignored, wrong package name, folder name differing from `package.json`, bin missing or not executable
- [X] T003 `AdapterState` (serde) and the pure `active(installed, pin, declined)` and `offer(pin, active, state)` in `crates/coris_agent/src/adapters.rs` (FR-002, FR-008; data-model.md `AdapterState.checked_at`, `AdapterState.latest`, `AdapterState.declined`, "Active managed version", "Offer"). Tests: `0.9` against `0.10`, below the pin, declined skipped, a declined version equal to the pin is still used, offer newer / equal / older / declined / newer than declined / never checked
- [X] T004 `CommandLookup` takes the declined version per agent id and `managed()` returns `active(...)`'s program, order unchanged (FR-006) (`crates/coris_agent/src/registry.rs`). Tests: two versions pick the highest, declined falls to the pin, everything below the pin falls to `PATH` then `npx`, the old layout is still found; existing registry tests keep passing
- [X] T005 [P] State schema 10: table `adapter_state (agent_id, json)` with `adapter_state(id)` / `save_adapter_state(id, json)` taking JSON text, since `coris_workspace` does not know the type (`crates/coris_workspace/src/state.rs`; research R4). Tests: round trip, a version 9 database gains the table, a read-only database reads and refuses writes
- [X] T006 Staged install in `crates/coris_agent/src/adapters.rs` and `crates/coris_agent/src/registry.rs` (FR-004; contracts/adapter-folder.md "Install command"): `install_command` takes the version and the `.part` folder, `install` checks the result and renames it, a failure removes only its own `.part`. Tests with a fake `npm` closure: success, npm fails, wrong version produced, an existing version is a no-op, a cut-off `.part` is never active
- [X] T007 `retire(id, declined, in_use)` and `leftovers(id)` in `crates/coris_agent/src/adapters.rs` (FR-013; data-model.md "Cleanup"). Tests: unused versions and the pin deleted, a folder in use kept then deleted once free, the old layout deleted only when a versioned folder is active, no active version deletes nothing, leftover `.part` deleted at start, a failed delete is ignored
- [X] T008 `AgentSessions` wiring (`crates/coris_ui/src/agent_sessions.rs`): pass the declined versions to both `CommandLookup::new` uses (`rebuild_registry`, `command_lookup`), record on each entry of `processes` the managed folder it started from, expose `managed_in_use(agent_id)`, and make `install_job(id, version)` use T006. Today's Install button (`crates/coris_ui/src/new_session.rs`) installs the pin through it. Window tests: Install creates `<id>/<pin>/`, a running process reports its folder and a stopped one does not

**Checkpoint**: today's Install works on the new layout, existing installs are still found, and nothing else changed for the user.

## Phase 3: User Story 1 — See that a newer adapter exists and install it (P1) 🎯 MVP

**Goal**: "Check now" finds a newer release; Update, after a confirmation, installs it; the old version is deleted.

**Independent test**: with a fake registry reply above the pin, press Check now, Update, Install: the next process starts from the new folder, a running session keeps working, the old folder goes when it is free, and nothing was installed before the confirmation.

- [X] T009 [US1] `fetch_latest(package)` (curl) and `parse_latest(json)` in `crates/coris_agent/src/adapters.rs` (FR-001, FR-011; contracts/adapter-folder.md "Registry request"). Tests: newer, a pre-release `latest`, missing tag, malformed JSON, the URL of a scoped package, no credential header in the arguments, curl failure gives a reason (a `file://` URL that does not exist)
- [X] T010 [US1] App-wide model `AdapterUpdates` in `crates/coris_ui/src/adapter_updates.rs`, installed beside `UpdateModel` in `crates/coris_ui/src/lib.rs` (also in the test boot, with no timer and fake closures): loads and saves `AdapterState` (T003, T005), `check_now`, one install per agent for the whole app, the states of data-model.md "Install job states", a registry rebuild in every window on success; user agents that replace a built-in are skipped (depends on T008, T009). Tests: Check now saves the result, offline shows the reason and keeps the last result, a second install of the same agent is refused while one runs, two windows see the same state, a replaced built-in is not checked
- [X] T011 [US1] Cleanup calls in `crates/coris_ui/src/adapter_updates.rs` (FR-007, FR-013): after a successful install, when a process is removed from `processes` for any reason (stop, crash, idle, window closed), and once at start before any adapter runs, with `in_use` collected from all windows (depends on T010). Window tests: no session running deletes the old folder at once, a session in another window keeps it until that process ends, the running process is not stopped
- [X] T012 [US1] Settings › Agents in `crates/coris_ui/src/settings_view.rs`: a second line on built-in rows with "<source> · <version> · <newer> available", Update, progress, the failure reason with npm's last lines, "Used from the next session", and "Check now" in the section; Update disabled with "npm not found" without `npm` (FR-010) (depends on T010). Window tests: each state, both buttons by mouse, as the other chips of Settings (the dialog takes Enter and Escape)
- [X] T013 [US1] The confirmation through the existing `dialog::confirm` (`crates/coris_ui/src/dialog.rs`), opened from T012 in `crates/coris_ui/src/settings_view.rs`: package, new version, replaced version, Install and Cancel (FR-003) (depends on T012). Window tests: Cancel installs nothing, Install starts exactly one job with the version shown even if a check changed `latest` meanwhile
- [X] T014 [P] [US1] "Update available" on the agent's row of the Agent picker (`crates/coris_ui/src/new_session.rs`, FR-010) (depends on T010). Window test: shown with an offer, absent without one

**Checkpoint**: the user can move to a newer adapter by hand. Ship only together with Phase 4, the way back.

## Phase 4: User Story 2 — Go back to the version Coris pins (P1)

**Goal**: one choice returns to the pin, from Settings or from a failed start.

**Independent test**: from a newer version, choose "Use pinned version" and confirm: the next process uses the pin, the declined release is not offered again, a later one is.

- [X] T015 [US2] The way back through `install(id, pin, leaving)` in `crates/coris_ui/src/adapter_updates.rs` (research R4; data-model.md `AdapterState.declined`): install the pin when its folder is gone, only then save `declined`, rebuild the registries, clean up; a successful install of a newer version clears `declined`. Tests: success, a failed install declines nothing and keeps the version in use, a folder still present needs no `npm`, the declined version is not offered and a later one is, a restart keeps the choice
- [X] T016 [US2] Button "Use pinned version (<pin>)" with the confirmation of T013, only when the active version is above the pin (`crates/coris_ui/src/settings_view.rs`) (depends on T015). Window tests: shown and hidden, confirm runs T015, Cancel does nothing
- [X] T017 [P] [US2] "Use pinned version" beside Retry in `Notice::Failed` when the agent's managed version is above the pin (`crates/coris_ui/src/chat.rs`), same confirmation (depends on T015). Window tests: shown above the pin, absent at the pin and for agents on `PATH`

**Checkpoint**: MVP complete (US1 and US2).

## Phase 5: User Story 3 — Coris checks without being asked (P2)

**Goal**: a background check within the user's update choice.

**Independent test**: with the switch Off no request is made; with it On one per managed or `npx` built-in after 10 s and none again within 24 hours.

- [X] T018 [P] [US3] `check_due(state, now)` in `crates/coris_agent/src/adapters.rs`: 24 hours since data-model.md `AdapterState.checked_at` (FR-009). Tests: never checked, just under and over 24 h, a clock set back
- [X] T019 [US3] Schedule in `crates/coris_ui/src/adapter_updates.rs`: 10 s after start, then every 6 h, reading `auto_check` through `user_update_settings` at each tick, built-ins that are managed or run through `npx`, off for a source build, silent on failure (research R6) (depends on T018). Tests with the test clock: Off makes no request, On makes one per such built-in, not twice in 24 h, turning it Off stops it, agents on `PATH` are not checked, offline shows nothing

## Phase 6: User Story 4 — Know what is actually running (P3)

**Goal**: each row names the adapter's source and version.

**Independent test**: one agent managed, one on `PATH`, one through `npx`: three different lines, and nothing was run to find out.

- [X] T020 [P] [US4] `path_version(program, package)` in `crates/coris_agent/src/adapters.rs`: follow symlinks and read the owning `package.json` (research R5; data-model.md `AdapterSource.Path`). Tests: an `npm -g` symlink, a plain script with no package, another package's file, the program is never run
- [X] T021 [US4] `AdapterSource` lines in `crates/coris_ui/src/settings_view.rs` (FR-005, FR-010; data-model.md `AdapterSource.Managed`, `AdapterSource.Path`, `AdapterSource.Npx`, `AdapterSource.Missing`), with "Older than the version Coris pins (<pin>)" and no Update for an adapter on `PATH`; read the versions when the registry is rebuilt, not on each frame (depends on T020). Window tests: every variant

## Phase 7: Polish

- [X] T022 [P] `docs/ARCHITECTURE.md`: the Registry paragraph and the `coris_agent` row (versioned folders, one version kept, the registry check, the pin as minimum, `adapter_state`), and `semver` now also used by `coris_agent`; fix the comments on `CLAUDE_AGENT_ACP_VERSION` in `crates/coris_agent/src/lib.rs` and on `semver` in `Cargo.toml`
- [X] T023 [P] Note in `specs/027-agent-sessions/spec.md` FR-002 and `specs/045-auto-update/spec.md` FR-002 that 061 changes them (spec Deviations)
- [X] T024 Run the quality gates of `CLAUDE.md`: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [X] T025 Walk through `specs/061-adapter-updates/quickstart.md` with the real registry and record the result there, including whether the new adapter offers Opus 5.6
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

```text
Setup (T001) → Foundational (T002 → T003 → T004; T002 → T006, T007; T005; all → T008)
  → US1 (T009 → T010 → T011, T012 → T013; T014)
      → US2 (T015 → T016, T017)
      → US3 (T018 → T019)
      → US4 (T020 → T021)
  → Polish (T022, T023 → T024 → T025)
```

US2, US3 and US4 each need US1's model and rows (T010, T012) but not one another.

## Parallel examples

- Foundational: T005 (`coris_workspace`) beside T002–T004 (`coris_agent`).
- US1: T014 (`new_session.rs`) beside T012 (`settings_view.rs`), once T010 is done.
- US2: T017 (`chat.rs`) beside T016 (`settings_view.rs`), once T015 is done.
- US3 and US4: T018 or T020 (`coris_agent`) beside T015 (`coris_ui`). T018 and T020 share a file, so not with each other.

## Implementation strategy

1. **Foundational** alone is a safe step: same behavior, new folder layout.
2. **MVP = US1 + US2**, both P1: an update must not ship without its way back.
3. US3, then US4, each on its own.
4. Before each commit run the touched crates' tests and clippy; the full gates run at T024.
