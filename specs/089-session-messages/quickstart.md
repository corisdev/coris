# Quickstart: Between sessions

## Core

```sh
cargo test -p coris_agent --features test-support between
cargo test -p coris_agent --features test-support driver
```

| Proves (FR-019) | Where |
|---|---|
| Nothing is delivered before the user agreed, in each mode and with each value in the settings | `between` |
| Nothing is listed or read before that when it is Ask, outside Auto | `between` |
| A call belongs to the session whose server it came to, whatever it says | `driver` |
| Another workspace, a side chat, another attempt cannot be reached | `between` |
| The eleventh message waits; Continue, Stop Messages, a word of the user | `between` |
| Each row of User Story 6 | `between` |
| Limits; what a call leaves out; what the agent is told | `between` |
| Over both versions: server given or not, a call that waits, one that is cancelled, the log without texts and ids | `driver`, `process` |

## Window

`cargo test -p coris_ui between_tests` covers FR-020: the picker by keyboard, each card with each answer, a received message idle and busy, the pause
answered in the other session, the archive card with its tick, a suggested task to its draft, and that a message answers no permission.

## With a real agent

Uses the plan of whoever runs it:

```sh
CORIS_RECORD_ADAPTER=<path of claude-agent-acp> cargo test -p coris_agent --features test-support \
  --test acp_versions a_session_lists_the_others -- --ignored
```

## By hand

1. Two sessions, Claude Code and Codex, in one workspace. "Send to Session…" on an answer; Enter; the other row says "Draft"; send it there.
2. In Auto: "Tell the other session what you changed." The card asks. Allow for these two sessions; the other one answers (SC-005).
3. Let the two talk until they pause.
4. "Archive the other session": the card counts; tick the worktree; Deny.
5. Sign Codex out and send to it.

## Screenshots

`cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> sessions[=picker|ask|read|rename|archive|paused|received|queue|kept|tasks|task|draft|narrow]`
against `screens/SessionMessages.dc.html`.
