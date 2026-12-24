# Implementation Plan: Git settings page

**Branch**: `feat/026-settings-git` | **Date**: 2026-12-13 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/026-settings-git/spec.md` (not clarified; open points decided in research.md).

**Design reference**: `shoaldev/shoal-design` @ `26e4c8c`, `screens/SettingsGit.dc.html`, `screens/Settings.dc.html`, `screens/SourceControl.dc.html`. Up to `8ccec54` only the window chrome of these screens changed.

## Summary

A "Git" page in Settings, between Permissions and Appearance, reusing General's scope chips, row anatomy and layering rules (`014`), and a gear in the Git Graph toolbar that opens it at the repository's folder.

- **Graph** (layered User → Workspace → folder): Initial branches, Show stashes, Show tags, Include reflog-only commits, First parent only. They are new keys under `git.graph` in the existing JSON layers (R1, R2). The graph reads them: the branch filter when a repository opens, the four switches on every settings change, reloading the graph (R3–R5).
- **User details** and **Remotes** (per repository, locked at User/Workspace): read with `git2`, written with the `git` CLI into `.git/config` (FR-001, R7, R8). Remotes get fetch, prune, add, edit and delete; a password in a URL is masked on screen.
- **Issue linking** and **Pull request creation**: drawn disabled with "Not available yet" (FR-003, R9).
- **Saved as** and the status bar say where values go (R12).

Changes by crate:

- **`coris_settings`**: `GitSettings`, `GraphSettings`, `GraphBranches` in `Settings`.
- **`coris_git`**:
  - `GraphOptions::filter` becomes `Vec<String>` (accepting `HEAD`), plus `reflog` and `first_parent`;
  - `Repository` gains `identity`, `set_identity`, `remotes`, `add_remote`, `edit_remote`, `remove_remote`, `fetch_remote`, `prune_remote` (default `Unsupported`), and the types `Identity`, `IdentityValue`, `IdentityField`, `RemoteInfo`, `RemoteEdit`, plus `mask_url`.
- **`coris_ui`**:
  - new module `git_settings_view.rs`: the page, `GitPage` state, the reads and writes, remote dialogs, window tests;
  - `settings_view.rs`: `SettingsSection::Git`;
  - `general_view.rs`: row widgets and `scope_row` become `pub(crate)` for reuse; no behavior change;
  - `graph_view.rs`: options from settings, `Vec` filter and its label, reload on settings change, the gear;
  - `workspace_actions.rs`: `apply_settings_change` asks the graph to re-check its options;
  - `dialog.rs`: Add/Edit remote dialog;
  - `status_bar` line for Git, `theme.rs` tokens if the design needs new ones, `visual.rs` and `examples/shot.rs` add a `git` mode.
- **`docs/ARCHITECTURE.md`**: the Git settings page, remote and identity management in `coris_git`.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency. Existing: `git2` (reads), the `git` CLI (writes and network), `serde`/`serde_json`, gpui-component's `Input` in `coris_ui`.

**Storage**:
- The settings layers of `007` (`~/.config/coris/settings.json`, `.coris-workspace` `settings`, `<folder>/.coris/settings.json`) for `git.graph.*`.
- The repository's Git config (`.git/config`), written only by `git config` / `git remote`.
- No state database change.

**Testing**:
- Unit tests in `coris_settings` (keys, defaults, parsing).
- `coris_git` integration tests against temporary repositories, with `GIT_CONFIG_GLOBAL` / `GIT_CONFIG_NOSYSTEM` pointing at temporary files for identity tests, and a local bare repository as the remote for prune.
- `coris_ui` window tests for the page, dialogs, lock states, graph reload and the gear (R13).

**Target Platform**: macOS and Linux desktop.

**Project Type**: desktop application in a Cargo workspace.

**Performance Goals**:
- A control's key is in its file within one second (synchronous write, as `014`).
- Identity and remotes are read on the background executor; the page draws at once with the previous data or "Reading…".
- A graph reload after a settings change takes as long as Refresh.

**Constraints**:
- `.git/config` is never edited directly (FR-001).
- Nothing from the repository runs on open; `git fetch` / `git remote prune` run only on a click (constitution III).
- No credential is stored, logged or sent; URL passwords are masked on screen (constitution IV, R8).
- `git2` types stay in `coris_git` (constitution V).
- Only `std::path` for paths; `git` is called with argument vectors, never a shell.

**Scale/Scope**:
- About 30 lines in `coris_settings` with tests.
- About 350 lines in `coris_git` (walker changes, identity, remotes) with tests.
- One UI module of about 900 lines with window tests; small edits to `graph_view.rs`, `settings_view.rs`, `general_view.rs`, `dialog.rs`, `workspace_actions.rs`, the status bar and the visual tooling.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. The keys live in `coris_settings`; the walk options, identity and remote reads and writes, and URL masking live in `coris_git`. `coris_ui` maps settings to options, draws and forwards clicks. |
| II. Core logic tested | Pass. Each new core function has unit or temporary-repository tests; window tests cover chips, rows, fields, dialogs, locks, the graph reload and the gear (R13). |
| III. Untrusted code | Pass. Opening a folder or the page reads config only. `git fetch` and `git remote prune` run only when the user clicks them. The new keys change only what the graph draws, so a folder's file may set them. |
| IV. No credentials | Pass. Coris reads remote URLs only to show and edit them, masks passwords in the table, and never logs them. Credentials stay with Git's helpers; out of scope per the spec. |
| V. Protocol types contained | Pass. `Identity`, `RemoteInfo`, `RemoteEdit` are plain `coris_git` types; no `git2` type is public outside it. |
| VI. Simplicity | Pass. No new crate, trait or dependency. The page reuses General's scope and row widgets instead of copying them (R6). Issue linking and PR creation get no keys until something reads them (R9). `Option<String>` → `Vec<String>` replaces a would-be second filter field (R3). |

Re-check after Phase 1: unchanged, all pass.

## Project Structure

### Documentation (this feature)

```text
specs/026-settings-git/
├── plan.md              # This file
├── research.md          # Decisions R1–R13
├── data-model.md        # Keys, GraphOptions, Identity, RemoteInfo, page state
├── quickstart.md        # Gates, shot, checks by hand
├── contracts/
│   └── ui.md            # Rows, ids, dialogs, locked states, gear, status bar
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/
├── coris_settings/src/lib.rs          # GitSettings, GraphSettings, GraphBranches; tests
├── coris_git/src/
│   ├── lib.rs                         # GraphOptions fields; Repository methods; Identity, RemoteInfo, RemoteEdit, mask_url
│   ├── graph.rs                       # Vec filter, HEAD, reflog, first parent
│   ├── remote.rs                      # new: identity and remote reads (git2) and writes (git CLI), mask_url, tests
│   └── repo.rs                        # GitRepository delegates to remote.rs
└── coris_ui/src/
    ├── git_settings_view.rs           # new: page, GitPage, reads/writes, window tests
    ├── settings_view.rs               # SettingsSection::Git, routing
    ├── general_view.rs                # pub(crate) row widgets and scope_row
    ├── graph_view.rs                  # settings → options, Vec filter label, reload, gear
    ├── dialog.rs                      # Add/Edit remote dialog
    ├── workspace_actions.rs           # apply_settings_change → graph re-check
    ├── status_bar.rs                  # Git "Saved to" line
    ├── lib.rs                         # mod git_settings_view, GitPage field
    └── visual.rs, examples/shot.rs    # git mode
docs/ARCHITECTURE.md                   # Git settings, remotes and identity in coris_git
```

**Structure Decision**: one new module in `coris_git` (`remote.rs`, keeping `repo.rs` from growing past its 1000 lines) and one in `coris_ui` (`git_settings_view.rs`, as `general_view.rs` and `keymap_view.rs`). No new crate.

## Complexity Tracking

No constitution violations.

## Spec corrections made with this plan

- "`<folder>/.coris/settings.toml`" → "`<folder>/.coris/settings.json`" (R1).
- Scenario 1 lists Agents, which exists since `007` (R6).
