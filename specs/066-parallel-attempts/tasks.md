# Tasks: One task, several agents, and Compare (066)

**Input**: [plan.md](./plan.md), [research.md](./research.md), [data-model.md](./data-model.md),
[quickstart.md](./quickstart.md)

## Phase 1: Foundational

- [x] T001 [P] `coris_agent::attempts`: `AttemptOf`, letters, `attempt_branches` (R1), `working_secs`, `tokens_text`, `test_counts`, `is_test_command`, `last_agent_test`, `FileSize`, `file_rows`, `changes_text`; tests
- [x] T002 `SessionInfo.attempt` (serde default), `StartSession.attempt`, `AgentSessions::set_attempt`

## Phase 2: User Story 1 — Start the same task with two agents (P1)

- [x] T003 [US1] New session: "+ agent" (disabled with its tooltip in the folder itself), attempt pickers with ×, "<N> attempts, one worktree each", "Start both" / "Start all"
- [x] T004 [US1] `Shell::start_attempts`: worktrees from one base, base commit read, setup and first message each; failures in toasts (R2)
- [x] T005 [US1] Sessions: attempts together under "▾ <title>", Compare once two have changes, rows "<letter> · <agent>" and the branch. Window tests

## Phase 3: User Story 2 — Compare attempts and keep one (P1)

- [x] T006 [US2] `CenterTab::Compare` and `compare_view`: columns (Changes, Tests, Time, Tokens, Keep disabled while running), files table, three-way view with the pair picker, reload when an attempt's turn ends (R5, R6)
- [x] T007 [US2] Keep: attempt cleared, the others archived (branch kept, dirty worktree kept, runs stopped), the kept worktree's changes opened (R7). Window test

## Phase 4: Polish

- [x] T008 `docs/ARCHITECTURE.md`
- [x] T009 Quality gates
- [x] T010 Attempt rows' state as the design words it ("Done · 4m", "1 test failed" in red) when idle; running and waiting keep the usual state
- [ ] T011 Review diff (`030`) for the kept attempt once it exists; today the worktree's Changes diff opens
- [x] T012 A failed attempt shows its reason in its own row under the group (US1.6), dismissed with ×
- [ ] T013 The three-way view with `032`'s layout (aligned, highlighted); today three plain read-only text panes
