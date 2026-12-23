# Quickstart: Background tasks (073)

```sh
cargo test -p coris_agent
cargo test -p coris_terminal output
cargo test -p coris_workspace state
cargo test -p coris_ui task_output
# SC-004, about 80 seconds once built
cargo test --release -p coris_ui output_time -- --ignored --nocapture
```

States: [data-model.md](./data-model.md). Texts: [contracts/ui.md](./contracts/ui.md).

| Scenario | Covered by |
|---|---|
| FR-002 the same conversation over versions 1 and 2, for each built-in agent | recordings in `tests/fixtures/acp/` |
| FR-002, FR-014 today's driver tests over both versions; an agent that only has version 1 | driver tests |
| `initialize` never announces the other client's extension | `acp` units |
| US1.1–1.3, edge cases: end before start, twice, same command twice, foreground then background | `tasks` units, driver tests |
| US1.4–1.8 card, chip, list, sidebar, scroll to the card | window tests |
| US2.1–2.4, SC-003 stop one of three, 100 times; refusal; no answer; stop of the turn | driver tests, window test |
| US3.1, FR-005 31 minutes with a task, then without; `replace_outdated` waits | driver tests with a short clock |
| US3.2, 3.3, FR-006, FR-007 every action of research R10, with and without a turn | window tests |
| US3.5, 3.6, FR-012 saved running, process gone, a session saved by schema 13 | `saved`, `state` units, driver test |
| US4.1–4.5, FR-010 tab, following, rewritten line, links, cut output, no replies, no clipboard | `coris_terminal` units, window tests |
| US5.1–5.5 line, Running, queue, Stop, permission, notification, review | driver tests, window tests |
| FR-008, SC-004 10,000 lines a second for a minute | an ignored test in release mode, run by hand |
| FR-010 the protocol log holds no output | `process` units |

## By hand, with both agents

Use a folder with a dev server and a test suite.

1. Ask for the server in the background and the tests too, then to end the turn. Both cards run on;
   the chip says 2; the sidebar shows the number while the session is Idle.
2. Stop the server from the list during a new turn. The turn goes on and the port is free.
3. Let a test fail. Codex: "Failed · exit code 1". Claude Code: "Ended", with its
   `[exited with code 1]` line. Claude Code then goes on by itself: line, Running, Stop.
4. Open the output of a running server. Scroll up, then Jump to the end. Click a link.
5. Leave a silent `sleep 3600` for 31 minutes: the agent's process still runs.
6. End session, Clear, Archive, Open in terminal and Quit: each names the tasks once.
7. Kill Coris with a task running and start it: "Stopped when Coris closed", nothing runs.
8. Walk through `028`, `040`, `049`, `051`, `052`, `059` and `064` once with each agent: steer,
   queue, a question form, a sub-agent and its Stop, an HTTP server, `/mcp`, a suggestion, rewind and
   fork. Log out and in once.

Visual check: `cargo run -p coris_ui --features visual-test --example shot -- <folder> out.png tasks-running`
(also `task-output`) against the design's cards.
