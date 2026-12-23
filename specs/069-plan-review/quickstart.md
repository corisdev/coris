# Quickstart: Plan review (069)

What must be true is in the [spec](./spec.md); names are in the [contracts](./contracts/core-api.md).

## 1. First: the real agents

Research R0 was read in the adapters' code. Before building on it, run each agent once with a scratch
repository and record what it sends: the request's kind, input and options; `plan_update` before and
after the answer; the mode reported; how the turn ends after each answer.

| Agent | Approve | Refuse | As in R0? |
|---|---|---|---|
| Claude Code, adapter 0.119.0 | `exit-plan-default`: mode `default` reported at once, then the approved plan as `plan_update` (id `plan-mode`), the first edit asks, `end_turn` | `reject`: `cancelled` | yes, but for the order: "manually approve edits" came first, before auto and bypass |
| Codex, adapter 2.14.1 (`/plan` first) | `implement_plan`: works on in the same turn, `end_turn` | `revise_plan`: `end_turn` | yes; the streamed plan and the one in the request are the same text |

Run on 2026-12-23 with a small ACP client outside the repository, in place of a changed Coris and a
script around the adapter: it announces the capabilities, answers the plan and prints each message.
Two more facts: Codex's `/plan` takes no argument here, so the task is a second message; and in plan
mode Codex sometimes writes its plan as an ordinary message and asks nothing. Coris then shows that
message, as today. Without the `plan` capability Codex's plan came as a message and in the request.

If something differs, correct `research.md` and the fake agent's option lists before going on.

## 2. Automated checks

```sh
cargo test -p coris_agent plan
cargo test -p coris_agent queue
cargo test -p coris_agent --features test-support driver
cargo test -p coris_ui plan
```

| Covers | Check |
|---|---|
| FR-004, SC-002 | table: both agents' choices in every order, unknown ones, "don't ask", one choice |
| FR-007 | `switch_mode` with a plan, with a blank one, without; the same title with another kind |
| US6.2, US6.3 | text then request, request then text, rewritten text, approved text sent again: one entry |
| FR-013 | to-do list next to a plan; `plan_removed` for either |
| FR-002, US2.4 | driver with the mode and rules that allow everything: the plan still waits |
| US1.4–1.7 | window: main button with auto first, menu order, "Approve", bypass confirmed and cancelled |
| US1.9, FR-006 | window: Enter and 1–4 send nothing; Ctrl Enter and Esc answer; following stays off |
| US2.1–2.3 | window: chip, pill, dialog and notice; `AllowOnce` for a plan answers nothing |
| US3.1, US3.2, SC-004 | fake agent, 100 rounds, ending the turn both ways, with two messages queued: refusal, then the text, each once and first |
| Edge: no refusing choice; answer outside a turn; agent gone | driver and window tests |
| US3.4–3.6, FR-011 | units for `round`, `compare`, `change_line`: renumbered steps, moved, all new |
| US4 | units for parts and the message; window: two comments, order, Discard, US4.6–4.8 |
| FR-010 | window: drafts after Keep planning, a new plan, a failed send, a restart |
| US5, FR-012, SC-005 | round trip in parts and in one text; a session saved before; quit while waiting |
| FR-014 | window: a plan with a remote picture and HTML makes no request and draws the text |
| FR-015 | window: the notice holds no word of the plan; the log calls are read (T034) |
| SC-006 | below |

SC-006, an ignored test in release, results written here:

```sh
cargo test --release -p coris_ui plan_time -- --ignored --nocapture
```

| Measure, plan of 2,000 lines | Result | Limit |
|---|---|---|
| Taken in and drawn, card cut | 8.8 ms | 200 ms |
| Tab opened | 10.3 ms | 200 ms |
| "Show all" in the chat | 36 ms | 200 ms |
| Frame while scrolling, card cut (an empty chat: 0.2 ms) | 0.4 ms | no visible difference |
| Frame while scrolling the tab | 0.8 ms | no visible difference |
| Frame while scrolling, whole card (the same text as an agent's message: 11.6 ms) | 13.2 ms | as a message |

Run on 2026-12-23 on Apple M6, without a screen (layout and paint, no GPU). With 500 lines the whole
card takes 2.8 ms a frame, with 200 lines 1.2 ms. A whole card of several thousand lines is as heavy
as an equally long message; the tab is not.

## 3. By hand

1. `cargo run -p coris -- <a git folder>`, Claude Code in Plan mode: ask for a plan of 40 lines or
   more. Read it, open it in a tab beside the chat, comment on two steps, send (SC-003: under 2
   minutes).
2. The next card reads "Plan 2" with what changed; Show changes; approve with the main button. The
   composer's mode follows, and the first edit asks.
3. Repeat from another session and from another app: chip, dialog, notification.
4. Quit while a plan waits, start again: "Plan not answered", Open shows it.
5. Codex: `/plan`, a task, Approve; again with a message instead of an answer.
6. Compare with the design:

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> plan
```

Views: `plan`, `plan=menu`, `plan=tab`, `plan=changes`, `plan=answered`, `plan=shown`. Compared on
2026-12-23 with cards 1 to 6: as designed but for the deviations in the spec. Coris has one theme, a
dark one, so there is no light window to compare.

**Not walked through yet**: steps 1 to 5 in the window with the real agents, and with them the 2
minutes of SC-003. What the agents send and how they take each answer is confirmed (§1); the same
steps pass in window tests with the fake agent.

Then the full gates: `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
