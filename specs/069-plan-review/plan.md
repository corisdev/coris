# Implementation Plan: Plan review

**Branch**: `feat/069-plan-review` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/069-plan-review/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `ad6d444`: `screens/PlanReview.dc.html`.

## Summary

Both agents ask with a permission request of kind `switch_mode` that holds the plan; Coris drops the
plan and shows the buttons. The request gets its own kind, and with its text becomes one new
transcript entry (R1, R2). Coris announces the `plan` capability so that a plan sent as text arrives
as a plan and not as a message, and joins the two (R3). A new core module, `coris_agent::plan`,
decides the order of the choices, the rounds, the parts, the comparison and the comments' message
(R4, R6–R9). Changes go to the head of the queue, then the request is refused (R5). `coris_ui` draws
the card and a tab, and the dialog and notification lose their Allow once for plans (R10–R12).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: `agent-client-protocol` 5.9, `gpui-kit` 0.13. New direct dependency:
`markdown` 1.0, only inside `coris_agent::plan`; already in `Cargo.lock` through `gpui-kit` (R7).

**Storage**: agent sessions as in `070`. No schema change (R13).

**Testing**: units in `coris_agent`; driver tests and GPUI window tests with the fake agent; an
ignored timing test in release; the two real agents by hand ([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux; nothing specific to either.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: SC-006: 2,000 lines in under 200 ms, scrolling as without the plan.

**Constraints**: nothing but the user's act on the card, its tab or the composer answers a plan
(FR-002); no draft is lost (FR-010); nothing of a plan in logs or notifications (FR-015).

**Scale/Scope**: two built-in agents and any other that asks the same way; plans of several thousand
lines.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Everything FR-017 lists is in `coris_agent::plan`, the queue and `Conversation`. `coris_ui` draws and forwards. |
| II. Core logic is tested | yes | Units with each function, driver tests for each answer, window tests per story. |
| III. Untrusted until the user says | yes | Stricter than today: no key, rule, dialog or notification approves an unread plan. Plans load no picture and draw no HTML. |
| IV. No credentials | yes | None involved. |
| V. Protocols behind our own types | yes | ACP stays in `acp.rs`; `markdown` types stay private to `plan`. |
| VI. Simplicity | yes | No crate or trait. One dependency, used in this change and already built. |

## Project Structure

### Documentation (this feature)

```text
specs/069-plan-review/
├── plan.md
├── research.md              # R0–R13
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md          # coris_agent
│   ├── comment-message.md   # the text sent to the agent
│   └── ui.md                # card, keys, tab, dialog, notification
└── tasks.md                 # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                                    # markdown in [workspace.dependencies]
crates/coris_agent/src/plan.rs                # new: PlanReview, choices, rounds
crates/coris_agent/src/plan/parts.rs          # new: parts, line count
crates/coris_agent/src/plan/compare.rs        # new: comparison of two plans
crates/coris_agent/src/plan/comments.rs       # new: PlanComments and their message
crates/coris_agent/src/acp.rs                 # capability, switch_mode, plan text, removed id
crates/coris_agent/src/conversation.rs        # Entry::PlanReview, joining text and request
crates/coris_agent/src/driver.rs              # plan requests, decide(None), turn end, remote quiet
crates/coris_agent/src/queue.rs               # push_next
crates/coris_agent/src/permissions.rs         # PermissionKind::Plan never allowed
crates/coris_agent/src/{saved,transcript,process,lib,testing}.rs
crates/coris_ui/src/plan_card.rs              # new: card, answered line, approving, keys
crates/coris_ui/src/plan_tab.rs               # new: tab, comment field, bar
crates/coris_ui/src/plan_tests.rs             # new: window tests
crates/coris_ui/src/agent_sessions.rs         # ask_for_changes, comments, dialog, reveal
crates/coris_ui/src/agent_sessions/checkpoints.rs  # comments in forks and copies
crates/coris_ui/examples/shot.rs              # the view `plan`
crates/coris_ui/src/{chat,composer,dialog,general_view,sessions,groups_view,tab_menu,diff_view,theme,visual,lib}.rs
docs/ARCHITECTURE.md                          # FR-018; the markdown dependency
specs/{014,015,027,028,030}-*/spec.md         # one line each, pointing here
```

**Structure Decision**: `coris_agent::plan` is one module with three children, as `mcp` is. The UI goes
into two new files because `chat.rs` and `agent_sessions.rs` are already the largest of the crate.

## Order of work

1. **Confirm the agents** (quickstart §1). R0 decides R1, R3 and R4.
2. **Shared core**: `PermissionKind::Plan`, `PlanReview`, the capability, joining, the fake agent.
3. **US1 and US2 together**: card, choices, keys, dialog, notification. One without the other still
   lets a plan be approved unread.
4. **US3**: queue, `ask_for_changes`, rounds, comparison.
5. **US5**: answered line, saving. Before US4, so that comments are saved from the start.
6. **US4**: tab and comments.
7. **US6**: the grey card. Its core part is in step 2.
8. **Close**: timing, design comparison, documents, full gates.

## Spec adjustments found while planning

Made in `spec.md` with this plan; the first two change words of the spec, so please check them.

- **A mode request without a plan** (Edge Cases). Claude Code also asks to *enter* its plan mode, with
  the same kind of request and no plan. It keeps the careful button and keys, but its dialog and
  notification cannot say "has a plan" (R12).
- **FR-011**: a plan that was only shown is not numbered or compared, because no approval ends its
  round (R6).
- **Deviations**: the message with comments does not name the step, as the design does; FR-008 already
  rules it out.
- **Assumptions**: confirmed in the code of a second Claude Code adapter version (0.119.0), and that
  Codex sends its plan as a message to a client that does not announce plans.

## Risks

| Risk | Handling |
|---|---|
| The real agents differ from their code as read | Step 1, before anything depends on it. |
| An adapter renames its choices: the careful one becomes unknown, and the main button would be accept edits or auto, the present problem | R4 reads words of id and label, and a test holds both adapters' lists. When an adapter's pinned version is raised, the list is checked again. The menu always shows every choice. |
| Announcing `plan` changes how the to-do list arrives | R3; driver tests with `items`, `plan_removed` and both ids. |
| "Show all" of 2,000 lines in one row of the chat | Measured right after the card is built (T009), and again at the end. If over 200 ms, "Show all" opens the tab for plans that long, which needs a word in the spec. |
| A comment sits on the wrong part after a parser update | The quote is stored; when the part's text no longer holds it, the comment is drawn at the end of the plan. |

## Complexity Tracking

None.
