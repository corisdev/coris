# Tasks: Worktree setup, Run and archive after merge (065)

**Input**: [plan.md](./plan.md), [research.md](./research.md), [data-model.md](./data-model.md),
[quickstart.md](./quickstart.md)

## Phase 1: Foundational

- [x] T001 [P] `coris_project::worktree_config`: parse with lines, `commands_key`, `copy_path` (R1, R3), `Ports` (R6); tests
- [x] T002 [P] `coris_project::worktree_setup`: `Setup` steps, `CommandRun` through `/bin/sh` or `cmd /C`, Stop (R4); tests
- [x] T003 [P] `worktree_commands` table, `commands_approved` / `approve_commands` in `coris_workspace/src/state.rs`, schema 11 (R2); test
- [x] T004 [P] `coris_git`: `attach_worktree`, `discard_worktree`, `changed_files`; test

## Phase 2: User Story 1 — A new worktree is ready (P1)

- [x] T005 [US1] `StartSession.setup`, `SessionView.setup`; the first message and later ones held until setup is done (R5) in `crates/coris_ui/src/agent_sessions.rs`
- [x] T006 [US1] `crates/coris_ui/src/worktree_run.rs`: `plan_setup`, approval dialog (`dialog::approve_commands`), steps on the background executor, Retry, Skip, Stop, Trust folder; setup card above the composer; forks of `064` set up too. Window tests: US1 independent test, US1.3

## Phase 3: User Story 2 — Run and preview (P2)

- [x] T007 [US2] Run button, menu (commands, other working copies, Edit run commands…), running chip with Open and Stop in the session header; `open_run_terminal` with `PORT` and a fixed "Run" label; runs stop on End, Close, Archive and quit. Window tests: US2 independent test, no `[run]`

## Phase 4: User Story 3 — Archive after merge (P2)

- [x] T008 [US3] Merge sweep records merged sessions; Archive button; "Archive session" on a worktree session opens `dialog::archive_session`; steps with failures reported; mark done. Window tests: US3 independent test, US3.3, US3.4
- [x] T009 [US3] Reopen of a session whose worktree is gone: attach to its branch, set up, not swept again (US3.6)

## Phase 5: Polish

- [x] T010 README "Worktree setup and Run" (FR-010); `docs/ARCHITECTURE.md`
- [x] T011 Quality gates
- [x] T012 A terminal-mode (CLI) session on a new worktree opens its CLI before setup ends; holding it is not done
- [x] T013 The archive dialog's "<time> ago" uses the base's last commit time, an approximation of the merge time
