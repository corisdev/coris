# Implementation Plan: One task, several agents, and Compare

**Branch**: `feat/066-parallel-attempts` | **Date**: 2026-12-22, updated 2026-12-25 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/066-parallel-attempts/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `3f880c2`: `screens/Checkpoints.dc.html` cards 5–6.

## Summary

New session gets "+ agent" (up to four attempts, New worktree only). Starting creates one branch
and worktree per attempt from the same base, sets each up (`065`) and sends each agent the same
first message (R1, R2). `SessionInfo.attempt` ties the sessions into a group, saved with them (R3);
the Sessions sidebar lists them together under the task's title, with Compare once two have
changes (R4). Compare is a center tab that reads each worktree's diff against the base with
`Repository::diff_to`, the last test run, the working time and the reported tokens, lists every
touched file, and shows a read-only base / A / B view of one file (R5, R6). Keep clears the kept
session's attempt, archives the others with `065`'s steps and opens Review diff for the kept one
(R7).

## Status and what is left (2026-12-25)

The feature is on `main` since `dd16f48`; tasks T001–T010 and T012 are done. This update plans the
rest. `030` (Review diff) has since been built, so nothing blocks it.

| Left | Spec | Now | Planned |
|---|---|---|---|
| T011 | US2.4, FR-006 | Keep opens the worktree's unstaged changes, which are empty when the agent committed | `Shell::open_review` (R7) |
| T013 | US2.3, FR-005 | three plain text panes: not aligned, no colors, each scrolls alone; a binary or missing file shows as empty | the merge editor's panes, aligned by chunk, read only (R6) |
| New | US2.5 | Compare reads again only when a turn ends: Keep stays enabled when an attempt starts another turn, and an open file view goes stale | read again on every state change and file change (R8) |

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new dependency. `coris_git` (`diff_to`, `file_at`, `head_commit`),
`coris_project::tasks` runs, `gpui-kit` 0.13.

**Storage**: `SessionInfo.attempt` in the saved session JSON (serde default; older files load).

**Testing**: `coris_agent::attempts` unit tests (branches, test counts, the agent's last test run,
tokens, file rows); `coris_git::merge` unit tests (the rows of a comparison); `coris_ui` window
tests per [quickstart](./quickstart.md).

**Target Platform**: macOS and Linux; nothing platform-specific.

**Performance Goals**: diffs, file reads and chunking run off the UI thread; at most one read of a
group's worktrees runs at a time (R8). Files over `coris_project::doc::MAX_FILE_BYTES` are not shown.

**Constraints**: attempts never share a worktree (SC-002); Compare's numbers are git's (SC-003);
Keep merges nothing and deletes no branch (FR-006).

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Letters, branches, test counts, time, tokens and file rows in `coris_agent::attempts`; diffs, chunks and aligned rows in `coris_git`. `coris_ui` reads and draws. |
| II. Core logic is tested | yes | Unit tests in `attempts` and `merge`; window tests for US1 and US2, with one for each row of “what is left”. |
| III. Untrusted until the user says | yes | Worktrees are created only in a trusted folder; setup follows `065`'s approval. |
| IV. No credentials | yes | Nothing new is stored but the group, letter and base commit. |
| V. Protocols behind our own types | yes | No protocol type leaves its crate; `FileDiff` is `coris_git`'s own. |
| VI. Simplicity | yes | No crate, trait or dependency. `synced_panes` is taken out of `merge_view` because Compare is its second concrete use. |

## Project Structure

```text
crates/coris_agent/src/attempts.rs            # R1, R3, R5, R6
crates/coris_agent/src/lib.rs                 # SessionInfo.attempt
crates/coris_ui/src/new_session.rs            # "+ agent", attempt pickers, Start both / all
crates/coris_ui/src/agent_sessions.rs         # start_attempts, StartSession.attempt, set_attempt
crates/coris_ui/src/sessions.rs               # group row, attempt rows
crates/coris_ui/src/compare_view.rs           # Compare tab, three-way view, Keep
crates/coris_ui/src/{lib,chat,groups_view,editor,diff_view,theme,worktree_run}.rs

# What is left
crates/coris_git/src/merge.rs                 # R6: Layout::of_chunks; tests in merge/tests.rs
crates/coris_ui/src/synced_panes.rs           # R6: new, moved out of merge_view.rs
crates/coris_ui/src/merge_view.rs             # R6: uses synced_panes, behavior unchanged
crates/coris_ui/src/compare_file.rs           # R6: new, the read-only three-way view
crates/coris_ui/src/compare_view.rs           # R6, R7, R8
crates/coris_ui/src/agent_sessions.rs         # R8: which events read Compare again
docs/ARCHITECTURE.md                          # the 066 paragraph: Review diff, aligned view
```

**Structure Decision**: alignment is pure and stays beside the merge editor's in `coris_git::merge`;
the panes that scroll as one are shared inside `coris_ui`; Compare keeps its tab.

**Order**: R7 (alone, smallest), R8, then R6: the core rows, the move of `synced_panes` with
`merge_view`'s tests unchanged and passing, and the new view last.

The check was made again after the design of what is left: no violation.

## Complexity Tracking

None.
