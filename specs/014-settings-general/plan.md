# Implementation Plan: Settings, General page

**Branch**: `feat/014-settings-general` | **Date**: 2026-12-13 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/014-settings-general/spec.md`, clarified on 2026-12-13.

**Design reference**: `shoaldev/shoal-design` @ `8ccec54`, `screens/SettingsGeneral.dc.html`. It adds the layered scope (the dot, "From …", Reset, locked user-only sections) to what `c6021cd` drew.

## Summary

The General page has the following parts:

- **Sections**: five, laid out in two columns.
- **Scope chips**: User, Workspace, and one per folder. They choose which layer the page shows and writes.
- **Rows set at the chosen scope**: they carry a dot and a Reset chip.
- **Inherited rows**: they say "From User" or "From Workspace".
- **User-only sections**: locked whenever a wider scope is chosen.

Every control writes its key at once. Settings that already exist keep taking effect where they already do.

New behavior comes from the clarifications:

- **Restore sessions**: a switch.
- **Default agent**: a menu of the registry's agents (Q5).
- **System notifications**: through `notify-rust` (Q3).
- **Update check**: by hand only, against GitHub Releases (Q2).
- **Worktree cleanup**: merged worktrees are removed safely (Q4).
- **No usage data or crash-report rows** (Q1).

Changes by crate:

- **`coris_settings`**:
  - new keys: `startup.restore_sessions`, `notifications.sound`, `sessions.remove_after_merge`, `updates.channel`;
  - `notifications` and `updates` are added to `USER_ONLY`;
  - `SettingsStore` gains `resolve_at`, `origin`, `remove` and `file` (R2, R3).
- **`coris_workspace`**: a new module, `updates`, parses GitHub's release list and picks a newer version, using `semver` (R8).
- **`coris_agent`**: `notice_for`, the rule for when to notify, and `worktrees_to_check` (R9, R10).
- **`coris_git`**: `Repository::is_merged` (R10).
- **`coris_ui`**:
  - a new module, `general_view.rs`, holds the page, the scope, the writes, the agent menu, "Check now" through `curl`, notifications through `notify-rust`, and the worktree sweep;
  - `settings_view` routes General to the page;
  - `lib.rs` adds the scope state, the status bar line, the notification observer and the sweep triggers;
  - `agent_sessions.rs` gates restoring sessions;
  - `theme.rs` adds the `GENERAL_*` tokens;
  - `visual.rs` and `examples/shot.rs` add a `general` mode.
- **`docs/ARCHITECTURE.md`**: the two new dependencies, the update check, notifications and the sweep.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**:
- **New**:
  - `notify-rust` (system notifications, `coris_ui` only, FR-011);
  - `semver` (version order, `coris_workspace` only, R8).

  Both are pinned in `[workspace.dependencies]` and used in this change.
- **Existing**: `jsonc-parser` is used to remove keys; gpui-component's `PopupMenu` and `Input` are used in `coris_ui`.
- **External programs**:
  - the `curl` CLI, for "Check now" only;
  - the `git` CLI, already used, which removes worktrees.

**Storage**:
- The existing settings layers: `~/.config/coris/settings.json`, the `settings` key of `.coris-workspace`, and `<folder>/.coris/settings.json`.
- The state database: no change. Saved sessions stay even when Restore sessions is off.
- The update result is kept in memory for the run.

**Testing**:
- Unit tests:
  - `coris_settings`: the keys, `resolve_at`, `origin`, `remove` and `file`;
  - `coris_workspace::updates`;
  - `coris_agent`: `notice_for` and `worktrees_to_check`;
  - `coris_git`: `is_merged`, against temporary repositories.
- `coris_ui` window tests, with a recording notifier and a stubbed release source (R12).

**Target Platform**: macOS and Linux desktop. "Ctrl S" in the Auto save hint reads ⌘ S on macOS.

**Project Type**: desktop application in a Cargo workspace.

**Performance Goals**:
- A changed control is in its file within one second (SC-004); in practice the write is synchronous.
- The update check times out after 10 s.
- The worktree sweep runs in the background, at most one at a time.

**Constraints**:
- No network except "Check now" (FR-010).
- No usage data or crash reports are sent (FR-008).
- Notifications carry no prompt, code or output (constitution IV).
- Settings never run anything from a folder (FR-009). A worktree is removed only when it is merged, clean and not running.
- Sizes are within 1 px of the design (SC-002).
- Only `std::path` is used for paths.

**Scale/Scope**:
- About 250 lines of core code with tests in `coris_settings`, and about 150 across `coris_workspace`, `coris_agent` and `coris_git`.
- One UI module of about 900 lines with tests.
- Small edits in `lib.rs`, `settings_view.rs`, `agent_sessions.rs`, `theme.rs` and the visual tooling.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. The rules for values at a scope, origin, Reset, picking a release, when to notify, which worktrees to check, and the merge test live in core crates. `coris_ui` draws, runs `curl` and `notify-rust`, and calls the core. |
| II. Core logic tested | Pass. Every new core function has unit tests. Window tests cover the interactive parts: chips, switches, fields, menu, Check now, notifications and the sweep (R12). |
| III. Untrusted code | Pass. Nothing is run from a folder. The new user-only keys can only be set in the user layer. Removing a worktree needs it to be merged, clean and not running, and keeps the branch. |
| IV. No credentials | Pass. The update request sends no token or identifier. Notifications name only the agent and the folder. No usage data or crash reports. |
| V. Protocol types contained | Pass. The `git2` merge test stays in `coris_git` and returns a bool. `semver` stays inside `coris_workspace::updates`, which returns versions as strings. `notify-rust` is used only in `coris_ui`. |
| VI. Simplicity | Pass. No new crate or trait. Two dependencies, each used in this change and pinned: `notify-rust` is the one the spec names (FR-011), and `semver` replaces a version comparison that is easy to get wrong. The HTTP request uses the `curl` CLI rather than an HTTP and TLS stack (R8). Notification chips get no key because nothing can change them (R2). |

Re-check after Phase 1: unchanged, all pass.

## Project Structure

### Documentation (this feature)

```text
specs/014-settings-general/
├── plan.md              # This file
├── research.md          # Decisions R1–R12
├── data-model.md        # Keys, SettingsStore additions, updates, notices, sweep, page state
├── quickstart.md        # Gates, shot, checks by hand
├── contracts/
│   └── ui.md            # Rows and hints, element ids, Shell methods, visual contract
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                            # notify-rust, semver in [workspace.dependencies]
crates/
├── coris_settings/src/
│   ├── lib.rs                        # new keys and structs, USER_ONLY
│   ├── layers.rs                     # resolve_at, origin, file
│   └── write.rs                      # remove (JSONC and workspace JSON)
├── coris_workspace/src/
│   ├── updates.rs                    # new: newest(), Release, UpdateError, tests
│   └── lib.rs                        # pub mod updates
├── coris_agent/src/lib.rs            # NoticeKind, notice_for, WorktreeCandidate, worktrees_to_check
├── coris_git/src/
│   ├── lib.rs, repo.rs               # Repository::is_merged
│   └── tests/repository.rs           # is_merged tests
└── coris_ui/src/
    ├── general_view.rs               # new: page, scope, writes, menu, check now, notifier, sweep, window tests
    ├── settings_view.rs              # General → general_page
    ├── lib.rs                        # general_scope, status line, notification observer, sweep triggers, init
    ├── agent_sessions.rs             # restore gated by startup.restore_sessions
    ├── theme.rs                      # GENERAL_* tokens
    └── visual.rs, examples/shot.rs   # general mode
docs/ARCHITECTURE.md                  # dependencies, update check, notifications, sweep
```

**Structure Decision**: one new module each in `coris_workspace` and `coris_ui`, plus functions added to existing core modules. The split of core logic and view follows `017`. No new crate.

## Complexity Tracking

No constitution violations.
