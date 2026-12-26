# Implementation Plan: Code review results

**Branch**: `feat/087-code-review-results` | **Date**: 2026-12-26 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/087-code-review-results/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `94ba595`: `screens/CodeReview.dc.html` cards 1–12.

## Summary

The first question of the spec is answered: the findings arrive as data over both protocol versions, but only when Coris sets
`CLAUDE_CODE_REPORT_FINDINGS=1` for Claude Code's adapter (R1). A new module `coris_agent::findings` turns the list
into a transcript entry, works out the state of each finding from the queue, the turns and the review store, follows its
lines, and writes the message of a fix. `coris_ui` draws the card and puts the findings into the diffs through the rows that already
hold comments.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: none new. `git2` in `coris_git` gives the blob id (R5).

**Storage**: a new kind of entry and a new part of the session's head. No new table, no new state schema, no setting.

**Testing**: `cargo test` with the fake agent; GPUI window tests; one ignored test with the real adapter ([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux; nothing that is harder on Windows.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: a card with 200 findings scrolls as a transcript without it (SC-004).

**Constraints**: files are read off the interface's thread; states and places are worked out once per change, not per frame.

**Scale/Scope**: the tool gives up to 32 findings, Coris reads up to 200; six user stories.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Reading, order, counts, states, places and messages are in `coris_agent::findings`. `coris_ui` draws and forwards. |
| II. Core logic is tested | yes | Quickstart's core table; window tests of FR-013. |
| III. Untrusted until the user says | yes | Nothing starts without a press. A fix is an ordinary message; its edits and commands ask as before. Texts are drawn without pictures and HTML; places open only inside the session's folders. |
| IV. No credentials | yes | None involved. The variable is a plain switch. |
| V. Protocols behind our own types | yes | The tool's name and fields are known only to `acp` and `findings::read`; the JSON type is not in the public API. |
| VI. Simplicity | yes | One module, no trait, no dependency, no table. States are worked out, not kept. |

## Project Structure

### Documentation (this feature)

```text
specs/087-code-review-results/
├── spec.md
├── plan.md
├── research.md            # R1–R8
├── data-model.md
├── contracts/{wire,core-api,ui}.md
├── quickstart.md
└── tasks.md               # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_git/src/                      # blob_id
crates/coris_agent/src/
├── findings.rs                            # NEW: types, read, states, counts, message
├── findings/{place,tests}.rs              # NEW: anchors and following lines
├── acp/{v1,v2}.rs                         # findings_call, report
├── conversation.rs                        # Entry::CodeReview, joining by call id
├── driver.rs                              # places at hand-over, files of a fix, FixEnded
├── process.rs                             # the variable
├── compose.rs                             # OutgoingMessage::findings
├── saved.rs                               # Findings in the head
├── transcript.rs                          # the card as Markdown
└── testing.rs                             # a step that hands over a list
crates/coris_agent/tests/acp_versions.rs   # ignored: one real review
crates/coris_ui/src/
├── review_card.rs                         # NEW: the card, its keys, its actions
├── agent_sessions.rs                      # Findings of a session, fix, dismiss
├── chat.rs                                # draws the entry
├── diff_comments.rs                       # findings under lines
├── review_diff.rs                         # "For: …", opening at a change
└── visual.rs                              # views for screenshots
docs/ARCHITECTURE.md                       # agent section, after Plan review
specs/030-agent-review/spec.md             # what stands in the diff
site/content/docs/agents/review.mdx
```

**Structure Decision**: beside `plan` and `comments` in `coris_agent`, which do the same for plans and diffs.

## Design notes

**When the card comes.** On the call's completion, in the place of the call. Before that it is the tool call it is today.

**One source for a state.** `findings::states` is the only place that knows the rules (data-model). The card, the diff and the
buttons read its result, kept with the session's view and made again when the entries, the queue, the review store or
`Findings` change.

**A turn that fixes.** `begin_turn` sees the references of the message, tells the window the turn as today, and keeps the
files' texts. `end_turn` compares and emits `FixEnded` before `TurnEnded`, so the state is right when the next queued message goes
out. A message that never went out begins no run.

**Steered messages** belong to the turn they join. Edits that turn made earlier to the same file count too; Coris cannot
tell them apart, and "Changed" claims no more than an edit in that turn.

**Places** are worked out in the background when the list arrives, when the session is selected, at the end of a turn, after an edit of the agent, on a
save, and on a file event, with the text of an open editor before the one on disk.

## Order of work

1. **The way in**: the variable, `acp`, `read`, `Conversation`, the fake agent's step. Then the real test, since everything
   rests on it.
2. **US1**: entry, saving, order and counts, the card.
3. **US2**: messages, queue, runs, `FixEnded`, all states, ticks, Dismiss, keys. The states are whole here, as a finding needs a
   true one once its turn has ended. **US1 and US2 can ship here.**
4. **US3**: the states after a turn on the card, Review.
5. **US5**: places on the card, a second review. Anchors are taken from step 1 on, so earlier reviews have them.
6. **US4**: findings in the diffs; after US5, since they stand where the line is now. Walk Through comes last in it.
7. US6 needs a test only. Documents (FR-014), gates, screenshots, checks by hand.

## Risks

| Risk | Handling |
|---|---|
| The variable is not in the documentation as far as it could be read, and may go with a release | Coris pins the adapter's version; the ignored test is run when it changes. Without it the answer comes as text, as today |
| The review now runs in the conversation and fills its context | Accepted by the user on 2026-12-26. Written in the site's page and in the change's notes. The way out is the entry's `env` (R1) |
| The agent fixes through a shell command | "File changed" (R3) |
| An older Coris cannot read the new kind of entry | As with the plan's card (`069`): that session cannot be opened there |
| Agents report the same line for two findings | Each has its own row; both stand under the line |

## Spec adjustments found while planning

Made in `spec.md`, marked "Planning, 2026-12-26":

1. The assumption "not tried yet" is replaced by R1.
2. An eighth state, "File changed" (R3): FR-005, User Story 3.
3. "the code around it has changed" beside "these lines are gone" (R5): User Story 5.
4. The title shows what the user typed after the command, as the data does not say what was reviewed (R2).
5. The agent's closing words stay below the card; "Nothing to review" stays a message (R2, R7).
6. The mark "code has changed" looks at files that have findings (R5).
7. "Walk Through" in the diff, asked for by the user: User Story 4. It has no design yet.
8. What "skipped" and "no change needed" of `--fix` become (data-model).

## Complexity Tracking

No violation.
