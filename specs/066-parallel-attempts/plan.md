# Implementation Plan: One task, several agents, and Compare

**Branch**: `feat/066-parallel-attempts` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/066-parallel-attempts/spec.md`

**Design reference**: `corisdev/coris-design` @ `3f880c2`: `screens/Checkpoints.dc.html` cards 5–6.

## Summary

New session gets "+ agent" (up to four attempts, New worktree only). Starting creates one branch
and worktree per attempt from the same base, sets each up (`065`) and sends each agent the same
first message (R1, R2). `SessionInfo.attempt` ties the sessions into a group, saved with them (R3);
the Sessions sidebar lists them together under the task's title, with Compare once two have
changes (R4). Compare is a center tab that reads each worktree's diff against the base with
`Repository::diff_to`, the last test run, the working time and the reported tokens, lists every
touched file, and shows a read-only base / A / B view of one file (R5, R6). Keep clears the kept
session's attempt, archives the others with `065`'s steps and opens the kept worktree's changes
(R7).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new dependency. `coris_git` (`diff_to`, `file_at`, `head_commit`),
`coris_project::tasks` runs, `gpui-kit` 0.13.

**Storage**: `SessionInfo.attempt` in the saved session JSON (serde default; older files load).

**Testing**: `coris_agent::attempts` unit tests (branches, test counts, the agent's last test run,
tokens, file rows); `coris_ui` window tests per [quickstart](./quickstart.md).

**Target Platform**: macOS and Linux; nothing platform-specific.

**Constraints**: attempts never share a worktree (SC-002); Compare's numbers are git's (SC-003);
Keep merges nothing and deletes no branch (FR-006).

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Letters, branches, test counts, time, tokens and file rows in `coris_agent::attempts`; diffs in `coris_git`. `coris_ui::compare_view` reads and draws. |
| II. Core logic is tested | yes | Unit tests in `attempts`; window tests for US1 and US2. |
| III. Untrusted until the user says | yes | Worktrees are created only in a trusted folder; setup follows `065`'s approval. |
| IV. No credentials | yes | Nothing new is stored but the group, letter and base commit. |
| V. Protocols behind our own types | yes | No protocol type leaves its crate; `FileDiff` is `coris_git`'s own. |
| VI. Simplicity | yes | No crate, trait or dependency. One core module, one UI module. |

## Project Structure

```text
crates/coris_agent/src/attempts.rs            # R1, R3, R5, R6
crates/coris_agent/src/lib.rs                 # SessionInfo.attempt
crates/coris_ui/src/new_session.rs            # "+ agent", attempt pickers, Start both / all
crates/coris_ui/src/agent_sessions.rs         # start_attempts, StartSession.attempt, set_attempt
crates/coris_ui/src/sessions.rs               # group row, attempt rows
crates/coris_ui/src/compare_view.rs           # Compare tab, three-way view, Keep
crates/coris_ui/src/{lib,chat,groups_view,editor,diff_view,theme,worktree_run}.rs
```

## Complexity Tracking

None.
