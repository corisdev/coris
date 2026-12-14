# Implementation Plan: Welcome screen

**Branch**: `feat/009-welcome` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/009-welcome/spec.md`; its open questions were settled
on 2026-12-14 (clone through the palette and the system folder dialog; install guides inside Coris;
SC-004 reworded).

**Design reference**: `corisdev/coris-design` @ `c6021cd` (`Welcome.dc.html` is unchanged up to
`dae88b2`; the title-bar mark removed by `10401d7` stays removed, research R3).

## Summary

Most of the data side already exists: recent workspaces in SQLite, `open_path`, reopen-last on
start, the agent registry with file-only detection (R1). This feature adds the screen: a
`welcome.rs` view that the `Shell` renders instead of the sidebars and center while no workspace is
open, with a reduced title bar and status bar (R2–R5). Clone repository becomes a palette prompt for
the URL, then the system folder dialog, then `git clone` through the CLI in a new
`coris_git::clone_repository` (R6). Install guide shows a bundled Markdown guide from
`coris_agent::install_guide` in the welcome column (R7). Sample rows in `sample.rs` serve the window
tests and the visual check (R9).

## Technical Context

**Language/Version**: Rust, edition 2024, the toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency. `gpui-kit` (layout, `TextView::markdown`,
`prompt_for_paths`), the `git` CLI for clone, `coris_agent` registry.

**Storage**: none new; reads `StateStore::recent` (SQLite) and `touch_recent` on open (existing).

**Testing**: `coris_git` unit and temp-repository tests (clone from a local bare repository);
`coris_agent` unit test; `coris_ui` window tests and a `fit_rows` unit test (R11).

**Target Platform**: macOS and Linux; paths through `std::path`, `git` as a program with no shell.

**Project Type**: desktop application in a Cargo workspace; touches `coris_git`, `coris_agent`,
`coris_ui`, `docs/ARCHITECTURE.md`.

**Performance Goals**: SC-003: a recent workspace reopens with one click in under 3 s (same path as
File › Open Recent). Clone runs off the foreground executor.

**Constraints**: FR-007 (opening runs nothing from the folder), FR-008 (credential helper and SSH
agent; no credential asked or stored), FR-009 and SC-004 as reworded (detection looks commands up;
no agent runs).

**Scale/Scope**: one view module (~500 lines with tests), two small core additions (~150 lines with
tests), two guide files, edits to title bar, status bar, palette, shell render and `shot`.

## Constitution Check

| Principle | Check |
|---|---|
| I. Core crates do not depend on GPUI | Pass: URL naming and clone in `coris_git`, guides in `coris_agent`, recents in `coris_workspace`; the view renders and forwards. Row fitting (R5) is layout arithmetic in the view, unit tested. |
| II. Core logic is tested | Pass: R11 (clone, URL names, guides, window tests for every user story). |
| III. Repository code is untrusted | Pass: opening reuses the existing paths that run nothing; `git clone` runs no code from the remote (no active hooks in a fresh clone; `--` before the URL; git's default refusal of `ext::`); detection runs nothing. |
| IV. No credentials | Pass: clone through the `git` CLI with `GIT_TERMINAL_PROMPT=0`; credential helper and SSH agent do the work. |
| V. Protocol types stay inside | Pass: no `git2` or ACP type crosses; clone returns `GitError`. |
| VI. Simplicity | Pass: no new crate, trait or dependency; clone is a free function (no repository exists yet); palette gets one flag beside `recent_mode`. |

Re-checked after Phase 1: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/009-welcome/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R11
├── data-model.md
├── quickstart.md
├── contracts/
│   └── ui.md            # ids, palette prompt, actions, messages
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_git/src/
├── clone.rs             # repo_name_from_url, clone_repository (git CLI) + tests (local bare repo)
└── lib.rs               # re-exports; GitError::DestinationExists

crates/coris_agent/
├── guides/claude-code.md, guides/codex.md
└── src/lib.rs           # install_guide(id) + test

crates/coris_ui/src/
├── welcome.rs           # the view: lockup, actions, recent card, agents card, guide page, fit_rows + window tests
├── lib.rs               # mod welcome; welcome condition in Render (body swap, handler gating); clone state on Shell
├── title_bar.rs         # welcome variant: "No workspace open" in muted only
├── status_bar.rs        # welcome variant: "Ready" / "Cloning <name>…"
├── palette.rs           # clone_mode: prompt row, Enter → folder dialog → clone
├── workspace_actions.rs # clone_into(url, parent): background clone, then open_path_or_notify or failure dialog
├── theme.rs             # WELCOME_* sizes (R4)
├── sample.rs            # WELCOME_RECENT, WELCOME_AGENTS (R9)
└── visual.rs, examples/shot.rs  # `welcome` view

docs/ARCHITECTURE.md     # git CLI row: add clone; coris_agent: bundled install guides
```

**Structure Decision**: one new view module in `coris_ui`, following how `general_view.rs` and
`palette.rs` sit beside the `Shell`; clone is a small new `coris_git` module (a free function: no
repository exists yet; `remote.rs` holds `git2` reads only), guides sit with `coris_agent`'s
built-in definitions.

## Spec updates

- Clarifications recorded (2026-12-14); US2.6, US3.2 and SC-004 rewritten accordingly.
- Deviations table, to fill during implementation: title-bar mark (R3), install guide page without a
  design (R7).
- Open, not decided here: what Help › Welcome does while a workspace is open (R10).

## Complexity Tracking

None.
