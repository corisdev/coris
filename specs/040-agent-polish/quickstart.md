# Quickstart: validating Agent chat polish

## Prerequisites

- The toolchain from `rust-toolchain.toml`.
- For §3, you need the following:
  - the Claude Code adapter `@agentclientprotocol/claude-agent-acp` 0.117.1
  - a logged-in `claude` CLI
  - a claude.ai account with Remote Control, or the Claude mobile app

## 1. Quality gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

While iterating:

```sh
cargo test -p coris_agent --features test-support   # questions, reply, remote turn, hidden command, context_report, tool_usage, reopen_notice
cargo test -p coris_ui                               # composer font, scroll, question card, remote turn window tests
```

## 2. Fake-agent checks

| Check | Expected |
|---|---|
| `after_prompt`: user chunk "Fix the" + " tests" (same id), reply, `usage_update` | One user bubble "Fix the tests". The state goes Running, then waiting. The turn footer is shown. |
| No update for 31 min after `/remote-control` | The process is not idle-stopped. |
| `/remote-control off`, then 31 min | The process is idle-stopped. |
| `Step::ask` with 2 questions, answered `1`, `Tab`, `Space 1`, `Space 2`, `Ctrl Enter` | The fake receives `question_0 = <label 1>` and `question_1 = [<label 1>, <label 2>]`. The card folds. |
| Pick 1, type Other "but log it", Submit | `question_0_custom = "but log it"`. The folded line shows the note in grey. |
| Esc | Decline. "Questions dismissed · Esc at hh:mm". |
| Cancel the turn while asked | The card shows "Questions withdrawn". |
| `Step::form` with a required number | Send is disabled until the number is valid. |
| `Step::link`, then `Step::complete_link` | Nothing opens without the click. The card folds on completion. |
| `local_command("/context", fixture)`, open the panel | The categories match the fixture. The transcript is unchanged. No turn footer is added. |
| Open the panel during a turn | Nothing is sent. The panel shows "Refresh after this turn". |

## 3. With the real adapter

1. Reproduce first (R3 f):
   - Run `/remote-control` in a chat and open the URL on the phone.
   - Send a message there.
   - Check that the chat shows it live. Save the ACP traffic log if it does not.
2. Leave the session driven only from the phone for more than 30 minutes. Coris must keep it
   alive and show every message.
3. Ask Claude: "Ask me two multiple-choice questions before you start, using your question
   tool." The card appears and answering works. The sidebar shows "Answer" and "needs you",
   and a system notification appears when Coris is in the background.
4. Restart Coris and reopen a session with context. The centered notice shows the tokens, then
   disappears after the first message.
5. Click the context ring and check the following:
   - The panel shows the squares, categories, MCP servers, memory files and skills.
   - Nothing appears in the transcript.
   - The ACP traffic log shows one `session/prompt` of `/context`, and its response reports 0
     tokens.
   - Save the answer as `crates/coris_agent/tests/fixtures/context.md`.
6. With an unused MCP server, the tip offers "Turn off for this session". After clicking it,
   Refresh shows the server gone.

## 4. Visual checks

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png>
```

Compare the following:
- the question card with `AskQuestion.dc.html` cards 1–7,
- the context panel, ring and popover with `ContextUsage.dc.html` cards 1–5,
- the New session composer with a chat composer at the same zoom.
