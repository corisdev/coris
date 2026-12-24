# Tasks: Problems from tasks, and tasks from tasks.json (076)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R1–R9). A core task includes
its unit tests; each story ends with its window tests.

## Phase 1: Shared

- [x] T001 Branch `feat/076-task-problems`; the core tests pass before any change
- [x] T002 `crates/coris_terminal/src/tap.rs`: the copy of a program's output, its limit and gap (R1)
- [x] T003 `crates/coris_project/src/problems/lines.rs`: colours, carriage returns, long lines, bytes cut anywhere (R2)
- [x] T004 `crates/coris_project/src/problems/{matcher,builtin}.rs`: patterns of the file, built-in ones, refusals (R3)
- [x] T005 `crates/coris_project/src/problems.rs`: `Reader`: paths, limit, rounds (R3, R4); recorded output per tool, passing runs and other programs (SC-002)
- [x] T006 `crates/coris_lsp/src/{diagnostics,registry}.rs`: problems of runs (R5): merge, one row for the same problem, edits, clearing, limit

## Phase 2: User Story 1 (P1): a task's errors in PROBLEMS

- [x] T007 [US1] `crates/coris_ui/src/task_problems.rs`: read every run of a task and put its problems in the store
- [x] T008 [US1] `crates/coris_ui/src/{problems,lsp,status_bar}.rs`: the list, "Clear Task Problems", the line for servers that are off, the counts, "First 1,000 shown"
- [x] T009 [US1] The number on a run's row, which opens PROBLEMS for the run's folder
- [x] T010 [US1] Window tests for US1.1–1.7 and a run in a worktree

## Phase 3: User Story 2 (P1): the tasks of tasks.json

- [x] T011 [US2] `crates/coris_project/src/tasks/vscode.rs` and the source in `tasks.rs` (R8, FR-007, FR-008, FR-010); `tests/tasks_no_process.rs` with `runOn: folderOpen` (SC-003)
- [x] T012 [US2] `crates/coris_project/src/tasks/fill.rs` (R6, FR-009, FR-011), with a real shell for SC-005
- [x] T013 [US2] `crates/coris_ui/src/task_prompt.rs` and `task_launch.rs`: inputs, directory, environment, messages
- [x] T014 [US2] The view: hidden and disabled tasks, notes, the watch on `.vscode`
- [x] T015 [US2] Window tests for US2.1–2.7

## Phase 4: User Story 3 (P2): tasks that need other tasks

- [x] T016 [US3] `crates/coris_project/src/tasks/{chain,runs}.rs` (R7)
- [x] T017 [US3] Chains in `crates/coris_ui/src/task_launch.rs`, and window tests for US3.1–3.5

## Phase 5: User Story 4 (P2): matchers and watchers

- [x] T018 [US4] The matcher of a task of the file, its refusal on the row, rounds; window tests for US4.1–4.3

## Phase 6: Close

- [x] T019 SC-004 measured in a release build, the result in `quickstart.md`
- [x] T020 FR-017: `specs/033-tasks/spec.md`, `specs/019-lsp/spec.md`, `docs/ARCHITECTURE.md`
- [x] T021 Full gates (SC-001)
