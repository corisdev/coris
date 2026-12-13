# Quickstart: validating Chat details

## Prerequisites

- The toolchain from `rust-toolchain.toml`.
- For §4, the Claude Code adapter `@agentclientprotocol/claude-agent-acp` 0.117.1 (installed through 027's Install, or found by `npx`) and a logged-in `claude` CLI.

## 1. Quality gates (SC-001)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

To work on one crate at a time:

```sh
cargo test -p coris_agent --features test-support   # compose, queue, transcript, driver with the fake agent
cargo test -p coris_git diff_to
cargo test -p coris_terminal last_lines
cargo test -p coris_ui chat_details                 # window tests (SC-007)
```

## 2. Core checks with the fake agent

| Check | Expected |
|---|---|
| A prompt with `AcceptLate(500)` | The entry is `Sending` until the first update and `Sent` after it. The UI test sees it drawn in the frame of Send (SC-002). |
| `RefusePrompt("busy")` | `SendFailed`. Retry records the identical `session/prompt:` line. |
| Two queued rows over three turns | Exactly one `session/prompt` per finished turn, in order. After `WaitCancel` and Stop, none is sent until `resume()` (SC-003). |
| `steering = true`, Alt Enter during a turn | One `session/steering:` is recorded and the turn is not cancelled. With `steering = false`, the message is queued. |
| `caps(image=false, embedded=false, fork=false, …)` | Window tests show no Edit, no Steer and no Compact; Sessions, Problems, Changes and Terminal are absent from "@"; an attached image blocks Send (SC-004). |
| `echo_ids` + `cursors` | Edit appears on every prompt that has a cursor. Edit records `session/fork` with that cursor, and the new session's composer holds the message. The source is unchanged. |
| `Compact { summary }` with `Usage` before and after | "Compacting…", then a divider "Context compacted · a → b tokens" that expands to the summary. |
| Clear | `session/close`, then `session/new` with the same cwd. The next reply has no earlier prompts (SC-006). A "(before clear)" session with the old transcript is saved, closed and read-only. |
| Export of a 2,000-entry saved session | Written in under 1 s, with every message in order (SC-005). |

## 3. Visual comparison

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/chat.png chat
```

Compare the result with `ChatDetails.dc.html` cards 1–7 and 9, and `AgentFlow.dc.html` cards 1, 8 and 9, at `b0b3d17`. Record every difference in the spec's Deviations.

## 4. By hand with Claude Code (adapter 0.117.1)

1. Send a message. It appears at once with "Sending…" and turns solid.
2. While the turn runs, queue two messages, set one to Steer and watch the agent take it at its next step.
3. Edit an earlier message. A new session opens, forked before it, with the text in the composer.
4. Paste a screenshot and drop a log file, then send. The agent describes both.
5. Type "@" and mention Changes and Terminal; type "/rev" and Tab.
6. Use "⋯" for Rename, Export, Clear (then check the "(before clear)" row in the history) and Compact.
7. Confirm that Coris started no extra prompt: the ACP log shows only the prompts typed.
