# Implementation Plan: Git panel in the Changes tab

**Branch**: `feat/004-git-panel` | **Date**: 2026-12-11 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/004-git-panel/spec.md`

**Design reference**: `corisdev/coris-design` @ `c6021cd` (`screens/Main.dc.html` Changes tab,
`screens/SourceControl.dc.html` right sidebar). Current with the design repository's HEAD.

## Summary

Replace the flat change list of `003-main-shell` with the designed git panel: one collapsible
block per repository (commit field, Commit button, Merge Changes / Staged Changes / Changes in
list or tree view, per-file stage and unstage, discard with confirmation) above a 312 px ref
panel (Branches / Remotes / Stashes / Tags, grouped by repository, with Refresh).

The panel talks to repositories only through the `coris_git::Repository` trait. Part A drives it
with an in-memory `SampleRepository` in `coris_ui`; Part B adds `GitRepository` in `coris_git`,
backed by `git2` for reads (status, head, refs) and by the `git` CLI for every write (stage,
unstage, discard, commit, sync), so hooks, filters and signing behave as in the terminal and in
VS Code. The pure
rules the panel depends on (grouping changes, the Commit button's state, the tree of directories)
live in `coris_git` and are unit tested without a window.

Delivery is in three steps, because two inputs of Part B belong to other milestones:

1. **Part A** (this branch): the whole interface over `SampleRepository`. Done when SC-001 to
   SC-003 pass.
2. **Part B, core** (this branch): `GitRepository` with status, stage, unstage, stage all,
   discard, commit, refs and sync, tested against temporary repositories.
3. **Part B, wiring** (after `001-app-shell` delivers the workspace and the file watcher, M1):
   blocks come from the workspace's folders, refresh follows the watcher (FR-010). FR-014,
   "Ask the agent to write the message", waits for `coris_agent` (M6) and FR-015 (agent branches)
   for its session records; until then real repositories show no agent dots. Real repositories
   are wired only once the trust check of FR-019 exists (trusted folders of
   `015-settings-permissions`), so no write runs repository code without it.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: `gpui-kit` 0.13 (existing; uses `InputState`/`Input` for the commit
field and `WindowExt::open_alert_dialog` for the destructive and error dialogs of
`Dialogs.dc.html`, research R5). New in
`coris_git`: `git2` 0.21 (the version `docs/ARCHITECTURE.md` names for M4), with default features
off (no HTTPS or SSH transport: network goes through the `git` CLI) and `vendored-libgit2` on, so
the build needs no system libgit2 (R2). Development only: `tempfile` for
temporary repositories in tests (R6). The `git` executable is required at run time for every write (R2).

**Storage**: None of Coris's own. Reads and writes the repositories' `.git` directories through
git. Panel state (expanded blocks, list or tree, ref tab, drafts) lives in memory for the session
(spec Assumptions).

**Testing**: `cargo test --workspace`: unit tests for the pure rules and integration tests for
`GitRepository` on temporary repositories in `crates/coris_git/tests/`; `#[gpui_kit::test]`
window tests for the panel in `crates/coris_ui` (SC-003); visual comparison with the design by
running the app.

**Target Platform**: macOS and Linux desktop

**Project Type**: Desktop application, Cargo workspace; touches `crates/coris_git` and
`crates/coris_ui`, plus the workspace `Cargo.toml` and `docs/ARCHITECTURE.md`.

**Performance Goals**: A repository with hundreds of changed files renders without stalling a
frame (rows drawn in a list that only lays out visible rows, R4). Git calls never run on the UI
thread (R3). Part B wiring: a change on disk shows within 1 s (SC-005).

**Constraints**: Core crates do not depend on GPUI (I); no `git2` type in `coris_git`'s public
API (V); no credentials stored or prompted (IV, FR-013); colors and sizes only from `theme.rs`,
sample content only from `sample.rs` (FR-007); no `unsafe`.

**Scale/Scope**: 3 sample repositories, 6 sample files, 4 ref kinds. New modules: `git_panel.rs`
and `git_refs.rs` in `coris_ui`; `status.rs`, `refs.rs`, `rules.rs`, `repo.rs` in `coris_git`.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Core crates do not depend on GPUI | `coris_git` gains `git2` only. `coris_ui` gains a dependency on `coris_git`, which is allowed. | Pass |
| II. Core logic is tested | Grouping, button state and directory tree are pure functions with unit tests; every `GitRepository` operation has an integration test on a temporary repository; panel interactions have window tests. | Pass |
| III. Repository code is untrusted | Reads go through `git2`, which runs nothing from the repository. Writes run the `git` CLI, which runs the repository's hooks as git always does; they run only when the user presses Stage, Commit, Discard or Sync, never on open or refresh, and in a folder that is not trusted the first write asks through the warning dialog and saves the folder as trusted in the user's data (spec FR-019, `015-settings-permissions`). Recorded in R2. | Pass, see R2 |
| IV. Holds no credentials | Pull and push go through the `git` CLI, so the user's credential helper and SSH agent answer; Coris sets `GIT_TERMINAL_PROMPT=0` so git never waits on a prompt Coris would have to show, and logs no remote URL with userinfo. | Pass |
| V. External protocols behind own types | Public API uses `RepoStatus`, `FileChange`, `RefEntry`, `GitError`; `git2` stays private to `coris_git`. | Pass |
| VI. Simplicity | The existing `Repository` trait gets its second implementation (`SampleRepository`), so it now has two concrete uses. `graph` leaves the trait until `005-git-graph` implements it (R1). `git2` and `tempfile` are added in Phase 7 of the tasks, with their first use, and pinned in `[workspace.dependencies]`, so Part A can merge alone. No new crate. | Pass |
| Quality gates | fmt, clippy `-D warnings`, test (SC-001). | Required by tasks |
| Workflow | Implemented on `feat/004-git-panel` (CONTRIBUTING.md, Branches); `docs/ARCHITECTURE.md` dependency table marks `git2` in use, changes the Git row to "`git2` 0.21 for reads; the `git` CLI for writes (stage, commit, discard; hooks run as in a terminal) and for fetch, pull, push", and adds `tempfile` as a test dependency. | Pass |

Post-design re-check (after research, data model and contract): no new crate, no new trait
beyond the existing one, no protocol type in a public API. Hooks run only through the `git` CLI on an
explicit user action, as in a terminal; never on open or refresh. All gates pass.

## Project Structure

### Documentation (this feature)

```text
specs/004-git-panel/
├── spec.md
├── plan.md              # This file
├── research.md          # Phase 0
├── data-model.md        # Phase 1: core types, rules, view state
├── quickstart.md        # Phase 1: how to verify Part A and Part B core
├── contracts/
│   ├── repository.md    # Phase 1: the coris_git::Repository API
│   └── ui-git-panel.md  # Phase 1: element ids, sizes, tokens of the panel
├── checklists/requirements.md
└── tasks.md             # Phase 2 (/speckit-tasks), not created here
```

### Source Code (repository root)

```text
Cargo.toml                    # [workspace.dependencies]: coris_git, git2, tempfile
crates/coris_git/
├── Cargo.toml                # git2; dev: tempfile
├── src/
│   ├── lib.rs                # public types, Repository trait, re-exports
│   ├── rules.rs              # pure: group changes, commit action, directory tree
│   ├── repo.rs               # GitRepository: git2 reads, git CLI writes
│   ├── status.rs             # status mapping from git2 to FileChange
│   └── refs.rs               # branches, remotes, stashes, tags
└── tests/
    └── repository.rs         # integration tests on temporary repositories
crates/coris_ui/
├── Cargo.toml                # + coris_git
└── src/
    ├── lib.rs                # Shell owns Entity<GitPanel>; window tests
    ├── right_sidebar.rs      # Changes tab renders the GitPanel entity
    ├── git_panel.rs          # GitPanel entity: repository blocks, commit
    ├── dialog.rs             # destructive and error dialogs, unless 013-dialogs lands first
    ├── git_refs.rs           # ref panel: tabs, Refresh, grouped list
    ├── sample.rs             # SampleRepository data (repos, changes, refs)
    ├── sample_repo.rs        # SampleRepository: in-memory Repository implementation
    └── theme.rs              # new sizes of the panel (contract)
docs/ARCHITECTURE.md          # dependency table
```

**Structure Decision**: The panel becomes its own GPUI entity (`GitPanel`) because it now has
state of its own (drafts in input fields, expanded blocks, selection, the ref tab) that the
`Shell` should not carry; `right_sidebar.rs` keeps the tab bar and embeds it. Logic that does not
need a window goes to `coris_git` (constitution I, II). `SampleRepository` is kept apart from
`sample.rs` so that `sample.rs` stays plain data as FR-003 of `003-main-shell` intends.

## Complexity Tracking

No constitution violations to justify.
