# Implementation Plan: Update the built-in agents' adapters without a new Coris

**Branch**: `feat/061-adapter-updates` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/061-adapter-updates/spec.md`

**Design reference**: `../shoal-design` at `f57d32b`: `Settings.dc.html`, Settings › Agents
(the agents table). The version line, Update, Check now and Use pinned version are not drawn
(spec Deviations).

## Summary

Coris reads the `latest` dist-tag of each built-in adapter from the npm registry with `curl`.
When the tag is newer than the managed install, or than the pin `npx` runs, Coris offers it in Settings › Agents and the
Agent picker. It installs only after the user confirms. Each version goes into its own folder
under `<data>/agents/<id>/<version>/` and is switched in by a rename, so an install never touches
the adapter a running session uses. The pin in code stays the minimum. "Use pinned version"
records the newer version as declined in the state database. The logic (versions, folders,
offer, cleanup, version on `PATH`) lives in `coris_agent::adapters`. The state row lives in
`coris_workspace::state`. `coris_ui` owns one app-wide model that schedules checks behind the
`045` switch, runs installs and feeds the views.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new workspace dependency. `coris_agent` adds `semver`, which is
already pinned in `[workspace.dependencies]` for `045` (R2). The `curl` CLI (as in `045`) and the
user's `npm` (as in `027`) are already in use.

**Storage**: the state database gets schema version 10 with one table, `adapter_state` (R4).
Adapter folders live in `<data>/agents/<id>/<version>/` (R3, contract).

**Testing**: `cargo test`. Core: unit tests in `coris_agent::adapters` with temporary folders,
fake `package.json` files and executables, and the registry reply as a string. The install runs
through the existing `installer` closure, so no test runs `npm` or uses the network. State: a
round trip, and the migration from schema 9. UI: GPUI window tests for the Agents rows (each
source, offer, installing, failed), the confirm dialog, the picker's "Update available", the
"Use pinned version" path and the gate.

**Target Platform**: macOS and Linux. Paths through `std::path`; Windows bin names through the
existing `candidates`.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: a check is one request of about 50 bytes per built-in, off the main thread.
Choosing the managed command reads a few `package.json` files, as today's file checks do.

**Constraints**: no install without confirmation (FR-003). No process is stopped (FR-007). No
folder a running adapter was started from is deleted (R3). No credentials, no shell, `unsafe` forbidden.

**Scale/Scope**: two built-ins, at most one check per day each, one install at a time per agent.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Versions, folders, offer, cleanup and the `PATH` version are in `coris_agent`. The state row is in `coris_workspace`. `coris_ui` schedules work and renders. |
| II. Core logic is tested | yes | Each FR has a test (see Testing). Window tests cover the interactive rows and the dialog. |
| III. Untrusted until the user says | yes | The check only reads a public JSON document. npm code is fetched only after the confirm dialog, and runs only when the user starts a session, as with today's Install. A version on `PATH` is read from `package.json`, never by running the adapter (R5). |
| IV. No credentials | yes | The request is anonymous. `npm` uses the user's own configuration, as today. |
| V. Protocols behind our own types | yes | No ACP type is involved. The registry JSON is parsed inside `coris_agent::adapters`, and only `semver::Version` and our own types are exposed. |
| VI. Simplicity | yes | No new crate and no new workspace dependency. One new module, one table and one UI model (a second app-wide model is needed because `UpdateModel`'s states do not fit, R6). The folder-per-version layout is the smallest design that keeps a running adapter safe (R3). |

No violation, so there is no Complexity Tracking table. `027` FR-002 and `045` FR-002 are changed
on purpose and recorded in the spec's Deviations.

Post-design re-check: unchanged. The design adds no dependency, crate or trait beyond the list
above.

## Project Structure

### Documentation (this feature)

```text
specs/061-adapter-updates/
├── plan.md
├── research.md              # decisions R1–R9
├── data-model.md            # InstalledAdapter, AdapterState, AdapterSource, offer, cleanup
├── quickstart.md            # automated checks and the manual walk-through
├── contracts/
│   └── adapter-folder.md    # folder layout, registry request, install command
└── tasks.md                 # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_agent/
├── Cargo.toml                       # + semver
├── src/lib.rs                       # `pub mod adapters`; pins unchanged (they become the minimum)
├── src/adapters.rs                  # new: installed versions, active(), offer(), parse dist-tags,
│                                    #      version on PATH, staging/rename, retire, AdapterState
└── src/registry.rs                  # managed() uses adapters::active(); CommandLookup takes the
                                     # declined versions; install_command moves to adapters
crates/coris_workspace/src/state.rs  # schema 10: adapter_state, get/put by agent id
crates/coris_ui/src/
├── adapter_updates.rs               # new: app-wide model (schedule, check, install, states)
├── agent_sessions.rs                # install_job(version) stages then renames; registry rebuild
├── settings_view.rs                 # Agents rows: source/version line, offer, Update, Use pinned version, Check now
├── new_session.rs                   # Agent picker: "Update available"
├── chat.rs                          # failed start: "Use pinned version" beside Retry when above the pin
└── lib.rs / windows.rs              # install the global; cleanup at start and when an adapter exits
docs/ARCHITECTURE.md                 # Registry paragraph: versioned folders, the check, the pin as minimum
```

**Structure Decision**: no new crate. `coris_agent::adapters` is one file next to `registry.rs`,
which keeps the lookup order and only asks `adapters` which managed folder is active. The curl
call for the registry is a dozen lines in `adapters.rs`. It is not shared with
`coris_workspace::updates::github_json`, which sends a GitHub-specific header and would make
`coris_agent` depend on `coris_workspace`.

## Design notes

**Check.** `AdapterUpdates` starts with the first window. After 10 s, then on each 6-hour tick,
it checks each built-in that is managed or run through `npx` and whose state's `checked_at` is older than
24 h, but only when the `045` switch is On and the build is not from source. "Check now" checks
every built-in. A check runs `adapters::fetch_latest(pkg)` (curl) on the background executor,
then `adapters::parse_latest` and saves `AdapterState`. The views read `offer(...)` from the
model.

**Install.** Update opens the confirm dialog. Install calls `AgentSessions::install_job(id,
version)`. That job runs `npm install --prefix <id>/.<v>.part`, verifies the result, renames it
to `<id>/<v>`; the model then clears `declined` unless `v` is older than it. The model keeps one job per agent for the
whole app, and on success every window rebuilds its registry. A failure keeps the last six output
lines, as today.

**Way back.** "Use pinned version" first installs the pin, with the same dialog, unless
`<id>/<pin>/` is still there. It then sets `declined` to the version it leaves and rebuilds the
registries.

**Cleanup.** After either of these succeeds, the model collects the adapter folders that running
processes of all windows use and calls `adapters::retire`, which takes every other version but
the active one out of use; the model deletes them in the background (R3). When an adapter process exits, the cleanup runs again for that agent, so a
folder held by a running session goes as soon as it is free. It also runs once at app start, except in a build
from source, which may share the data folder with an installed Coris at work.

**Lookup.** `CommandLookup::managed` becomes `adapters::active(installed(<id>), pin, declined)`.
The order stays managed, then `PATH`, then pinned `npx` (FR-006).

## Spec adjustments found while planning

Applied to `spec.md` in this change: FR-008 now says that the *declined* version and the check
times are kept in the state database, and that the active version is read from the installed
folders (R4), instead of storing "the version the user chose". The behavior is the same.

## Adjustments found while building

- A built-in run through `npx` is offered updates too (FR-005). With the managed-only rule, a user
  who never pressed Install, the usual case when `npx` is present, would never see one.
- "Use pinned version" is a button on the row, not a row menu: the row has no menu today, and one
  for a single item would hide the way back.
- A version taken out of use is renamed to `.<version>.old` before it is deleted (R3).
- The switch of `045` is called "Check for updates automatically" since `047`.
- The confirmation is the existing `dialog::confirm` unchanged, so `dialog.rs` is not touched.
