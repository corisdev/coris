# Implementation Plan: Worktree setup, Run and archive after merge

**Branch**: `feat/065-worktree-setup-run` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/065-worktree-setup-run/spec.md`

**Design reference**: `corisdev/coris-design` @ `3f880c2`: `screens/Checkpoints.dc.html` cards 7–9;
`screens/Main.dc.html` (Run in the session header, the running chip).

## Summary

`coris_project` reads a folder's `.coris/worktree.toml` (R1), copies `[setup].copy` paths that stay
inside the folder (R3), steps through setup (R4) and gives ports (R6). The state database keeps the
exact command list the user approved per folder (R2). When a worktree is created for a session or a
fork, the session holds its first message while the UI runs the steps on the background executor
and draws a setup card with Retry, Skip and Stop (R4, R5). Run in the session header starts a
`[run]` command in a terminal tab named "Run" with `PORT` set; a green chip shows it and opens the
local address (R6). Sessions whose branch the merge sweep finds merged offer Archive: stop
commands, remove the worktree (forced only when the user ticks losing changes), delete the merged
branch, mark done (R7). A session whose worktree is gone offers Reopen, which attaches a worktree
to its branch again and sets it up.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new dependency. `toml` 1 (already in `coris_project`), `git2` and the
`git` CLI through `coris_git`, `coris_terminal` for Run tabs, `gpui-kit` 0.13.

**Storage**: `worktree_commands (folder, commands)` in the state database, schema version 11.

**Testing**: `coris_project` unit tests (parse, copy refusal, steps, a real `/bin/sh` command and
Stop, ports); `coris_workspace` state test; `coris_git` worktree test (count, force remove, attach);
`coris_ui` window tests per [quickstart](./quickstart.md).

**Target Platform**: macOS and Linux; Windows not made harder (`cmd /C` for setup commands).

**Project Type**: desktop app (Cargo workspace).

**Constraints**: nothing from the repository runs before trust and approval; copies never leave the
folder; Archive never deletes the transcript, an unmerged branch, or uncommitted changes unasked.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Config, copy, setup steps, command runs and ports in `coris_project`; approvals in `coris_workspace`; git in `coris_git`. `coris_ui::worktree_run` drives them and draws. |
| II. Core logic is tested | yes | Unit tests per module; window tests for US1–US3. |
| III. Untrusted until the user says | yes | Commands need a trusted folder and the user's approval of that exact list, kept in SQLite (FR-002). Copying runs nothing. |
| IV. No credentials | yes | Copied files (`.env`) are copied, never read, logged or shown. |
| V. Protocols behind our own types | yes | No protocol involved. |
| VI. Simplicity | yes | No crate, trait or dependency. Two modules in `coris_project`, one in `coris_ui`. |

## Project Structure

```text
crates/coris_project/src/worktree_config.rs   # R1, R3, R6
crates/coris_project/src/worktree_setup.rs    # R4
crates/coris_workspace/src/state.rs           # R2
crates/coris_git/src/{lib,repo,worktree}.rs   # attach_worktree, discard_worktree, changed_files
crates/coris_ui/src/worktree_run.rs           # setup card, Run, Archive, Reopen
crates/coris_ui/src/{agent_sessions,chat,dialog,terminals,general_view,session_menu,split}.rs
README.md                                     # FR-010
```

## Complexity Tracking

None.
