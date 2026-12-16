# Tasks: Subagents

**Input**: `specs/049-subagents/` (`spec.md`, `plan.md`). Tests first within each story.

## Core

- [X] T001 Fake agent: `Step::Child { session, steps }` plays steps on a child session id; `Step::Notify(json)` sends a raw `session/update` (`crates/coris_agent/src/testing.rs`)
- [X] T002 Conversation tests: a subagent upsert, prompt, chunks, returned, states from report and from status, waiting from a pending request, Unknown when saved (`conversation.rs`)
- [X] T003 `Subagent` fields, `SubagentState`, the new `Update`s, `subagents()`, `subagent_waiting`, `steps_of`
- [X] T004 Driver tests: a child's calls land in the root marked with it, its permission is asked in the root, updates after the turn start no turn, Stop sends `session/cancel` for the child, Stop without cancel cancels the turn, replay registers children (`driver.rs` / `lib.rs` tests)
- [X] T005 `initialize` announces subagents; `convert_update` for `subagent_update`, `session_message`, chunks with a parent; driver routing; `StopSubagent`, `StopSubagents`

## UI

- [X] T006 [US1] Window tests: block with task, counts, last four steps; a child's calls are not drawn as the main agent's; done folds with Returned; group header with two (`agent_sessions.rs`)
- [X] T007 [US1] [US7] Block, group header, state icons (`subagents.rs`, `chat.rs`, `theme.rs`, icons `bot`, `square`, `arrow-up-right`, `circle-dashed`)
- [X] T008 [US2] [US3] Window tests and code: Stop, Stop all, the permission inside the block
- [X] T009 [US4] Window tests and code: the pane opens from the arrow, closes with × and Esc, has no composer
- [X] T010 [US5] Window tests and code: the sessions row count and the selected session's list
- [X] T011 [US6] Window tests and code: the chip and the Agent map; remove `SubagentRow`, `ComposerMenu::Subagents`

## Polish

- [X] T012 `docs/ARCHITECTURE.md`; quality gates; a visual shot compared with `Main.dc.html`
