# Implementation Plan: Multiple windows

**Branch**: `feat/036-multi-window` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/036-multi-window/spec.md`; its one open question was
settled on 2026-12-14 (macOS keeps running with no window).

**Design reference**: `shoaldev/shoal-design` @ `a4072bc` (`MenuBar.dc.html` New Window,
`CommandPalette.dc.html` Recent's Ctrl hint; no new screen).

## Summary

Coris can already open a second window by accident (Ctrl+Enter in Recent builds a full `Shell`
with its own state connection, settings and agents, research R1); what is missing is the rules
around it. This feature keeps one `Shell` (and one `AgentSessions`) per window (R3) and adds:
File › New Window; a `Windows` registry so every route that opens a workspace brings forward the
window already showing it (R5); one shared `StateStore` (R4); an `open_window` table and
`reopen_windows` so "Reopen last workspace" brings back every window (R6); an app-wide agent quota
(R7); app-level handlers for the actions that must work with no window, the Dock reopen, and a menu
bar that follows the focused window (R8); and Close Window and Quit split so closing asks about
one window and quitting asks about all, once (R9). GPUI's default quit mode already gives the
clarified macOS behavior (R2).

## Technical Context

**Language/Version**: Rust, edition 2024, the toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency. `gpui-kit` 0.13 (`gpui-pre` 0.3.16): `on_reopen`,
`on_window_closed`, `windows`/`window_stack`, `activate_window`, `observe_window_activation`,
global `on_action`, `QuitMode::Default` (R2). `rusqlite` through `coris_workspace` (existing).

**Storage**: `state.sqlite3` gains the `open_window` table (schema version 4, data-model.md);
nothing in settings layers or workspace files.

**Testing**: `coris_workspace` unit tests (table round trip, migration); `startup` unit tests
(`reopen_windows`); `coris_ui` window tests with two windows over one in-memory `StateStore`
(R12); manual quickstart for the Dock, the system menu bar and Linux's last-window quit.

**Target Platform**: macOS and Linux; no platform code (GPUI's `QuitMode::Default` differs per
platform on its own); nothing that makes Windows harder.

**Project Type**: desktop application in a Cargo workspace; touches `coris_workspace` (state),
`coris_ui` (startup, shell, menus, dialogs, agent usage, palette, workspace actions, new
`windows.rs`), `coris` (none: `run` stays the entry), `docs/ARCHITECTURE.md`.

**Performance Goals**: SC-001 (a second window with a workspace in under 5 s); SC-006 (more
windows add no delay to the first: each window renders only itself; the menu bar is only rebuilt
by the active window).

**Constraints**: FR-004 (one window per workspace, every route); FR-005 (no cross-window saving);
constitution III (opening runs nothing, no agent starts on its own: a reopened window restores
sessions as Done, as `027`); IV (the new table holds keys and paths only).

**Scale/Scope**: one new module (`windows.rs`, ~250 lines with tests), ~80 lines in
`coris_workspace::state` with tests, edits to `lib.rs`, `startup.rs`, `menus.rs`, `editing.rs`,
`agent_sessions.rs`, `agent_usage.rs`, `dialog.rs`, `palette.rs`, `workspace_actions.rs`,
`welcome.rs` (agents-running chip, FR-013).

## Constitution Check

| Principle | Check |
|---|---|
| I. Core crates do not depend on GPUI | Pass: what is saved and read back (`OpenWindow`, `save_open_windows`, `open_windows`) is in `coris_workspace`; the reopen rule is in `startup.rs`, plain functions with unit tests, as `reopen_last` today. The window registry, dialogs and action routing are GPUI glue in `coris_ui`. |
| II. Core logic is tested | Pass: R12 (state round trip and migration, `reopen_windows`, window tests for every user story). |
| III. Repository code is untrusted | Pass: opening a window runs the existing open path (nothing executed); reopened windows restore sessions as Done; trust stays in SQLite and is re-read on activation (R10). |
| IV. No credentials | Pass: `open_window` holds workspace keys and paths only. |
| V. Protocol types stay inside | Pass: no ACP, LSP or `git2` type moves; the quota cache holds `QuotaPool`, already a `coris_agent` type used by `coris_ui`. |
| VI. Simplicity | Pass: no new crate, trait or dependency; one module for the registry; per-window `AgentSessions` kept rather than refactored (R3); globals hold only what must be shared (state connection, window list, quota, last menus). |

Re-checked after Phase 1: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/036-multi-window/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R12
├── data-model.md
├── quickstart.md
├── contracts/
│   └── ui.md            # actions, routing, dialogs, placement
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_workspace/src/
└── state.rs             # SCHEMA_VERSION 4, open_window table, OpenWindow, save_open_windows, open_windows + tests

crates/coris_ui/src/
├── windows.rs           # new: AppState, Windows (register, showing, open_windows), AgentQuota, MenusSent globals;
│                        #      app-level handlers (New Window, Open Folder/Workspace/Recent, Settings, Quit), on_reopen,
│                        #      on_window_closed; quit walk (R9) + window tests
├── lib.rs               # run: AppState once, reopen_windows → one open_main_window each; open_main_window registers
│                        #      and offsets (R11); Shell.state: Rc<StateStore>; activation: sync_menus, trust re-read
├── startup.rs           # Boot takes AppState; reopen_windows replaces reopen_last + tests
├── editing.rs           # begin_quit → confirm_close(title, then); Close Window path
├── dialog.rs            # running_agents / running_terminals with a title ("Close window?" / "Quit Coris?")
├── menus.rs             # NewWindow binding; sync_menus only when active; MenusSent; Quit moves to windows.rs
├── workspace_actions.rs # open_path_or_notify: Windows::showing first (FR-004)
├── palette.rs           # open_recent(new_window): Windows::showing first; AppState for the new Boot
├── agent_sessions.rs    # quota → AgentQuota global
├── agent_usage.rs       # reads AgentQuota
└── welcome.rs           # agents-running chip from Windows (FR-013)

docs/ARCHITECTURE.md     # Workspace: one workspace per window, several windows; open_window table; shared state connection
```

**Structure Decision**: one new `coris_ui` module for what is app-wide (the registry, the shared
globals, the actions that must work with no window, the quit walk), next to `lib.rs` which already
holds `run` and `open_main_window`; everything per window stays on `Shell`. Persistence goes in
`coris_workspace::state` beside the tables it resembles.

## Spec updates

- `001-app-shell` Assumptions: "multiple windows are not required yet" → see `036`.
- `035-menu-bar`: New Window gets Ctrl Shift N / ⇧⌘N and its owner becomes `036`; Close Window
  closes the focused window only.
- `009-welcome` Deviations: the "agents running" chip row can now show real data (FR-013).
- `027-agent-sessions` US5.6: the quit confirmation counts sessions of every window.

## Complexity Tracking

None.
