# Tasks: Chat with the Claude Code installed on this computer

**Input**: `specs/062-local-claude-code/` (`spec.md`, `plan.md`)

## Phase 1: Foundational

- [X] T001 [P] `chat.installed_claude_code` (default off) and its `USER_ONLY` entry in `crates/coris_settings/src/lib.rs` (FR-001). Tests: default, on, ignored in workspace and project
- [X] T002 [P] `use_installed_claude(agents, lookup)` in `crates/coris_agent/src/registry.rs` (FR-002, FR-003, FR-004, FR-005). Tests: the link's own path, nothing run, missing `claude`, Codex untouched
- [X] T003 `replace_outdated` in `crates/coris_ui/src/agent_sessions.rs` (FR-006, plan D4). Window tests: replaced when idle and the other session reconnects, kept while a turn runs

## Phase 2: User Story 1 (P1)

- [X] T004 [US1] `set_installed_claude` in `crates/coris_ui/src/agent_sessions.rs`, passed on from `crates/coris_ui/src/editing.rs` (depends on T001, T002)
- [X] T005 [US1] The switch and its line under Claude Code in `crates/coris_ui/src/settings_view.rs` (FR-007) (depends on T004). Window tests: off, on with a file, on without one, only on Claude Code

## Phase 3: User Story 2 (P1)

- [X] T006 [US2] "Use the adapter's Claude Code" in `Notice::Failed` in `crates/coris_ui/src/chat.rs` (FR-008) (depends on T003, T004). Window tests: turns the option off and starts again; absent when off

## Phase 4: Polish

- [X] T007 [P] `docs/ARCHITECTURE.md`
- [X] T008 Quality gates of `CLAUDE.md`
- [X] T009 "Check by hand" of `plan.md`, with the result recorded there
  *Accepted as done by the user on 2026-12-25, without a recorded check*
