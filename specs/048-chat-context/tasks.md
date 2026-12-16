# Tasks: Chat bubble, composer and the Context popover

**Input**: `specs/048-chat-context/` (`spec.md`, `plan.md`). Tests first within each story.

## User Story 1 — bubble (P1)

- [X] T001 [US1] Window test: a short message's bubble is narrower than the column and right-aligned; a long one is at most 85% (`crates/coris_ui/src/chat.rs`)
- [X] T002 [US1] Bubble without `w_full`, `max_w(relative(0.85))`, line height 22; `user_text` counts columns at 85%; `028` deviation row updated

## User Story 2 — Context popover (P1)

- [X] T003 [US2] Parser tests on `tests/fixtures/context.md`: per-tool MCP tokens, skills with tokens, deferred and instruction categories (`crates/coris_agent/src/transcript.rs`)
- [X] T004 [US2] `ContextReport` and `Category` changes; remove `squares`, `tool_usage`, `context_tip` and their types and tests
- [X] T005 [US2] Window tests: the ring opens the popover and runs `/context` with no turn yet; totals, categories, groups open; refresh; busy; not reported; × and the ring again close it
- [X] T006 [US2] `context_panel.rs` rewritten as the popover; `ContextState` without tab and filter; the ring uses the report's total when no usage report came
- [X] T007 [US2] Remove the header gauge, its popover, `ComposerMenu::Usage` and the unused theme values (`chat.rs`, `theme.rs`)

## User Story 3 — ring (P2)

- [X] T008 [US3] Tests for `ring_style` (grey < 60, yellow 60–79, red ≥ 80) and the labels; the canvas ring in a 28 button (`composer.rs`)

## User Story 4 — composers (P2)

- [X] T009 [US4] Icons `MessageSquare`, `Terminal`, `Shield` in `icon_assets!`
- [X] T010 [US4] Window test: the new session composer has Attach, the mode for chat and none for terminal; Run as shows its icon (`new_session.rs`)
- [X] T011 [US4] Pills, Attach, mode, Start tooltip and sizes; session composer mode letter and input padding

## Polish

- [X] T012 Quality gates; a visual shot of the chat with the popover open, compared with `Main.dc.html`
