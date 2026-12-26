# Quickstart: Split work between sessions

## Tests

```sh
cargo test -p coris_agent split
cargo test -p coris_agent between
cargo test -p coris_ui split
```

| What must hold | Where |
|---|---|
| Every mode and every setting asks; a file cannot allow it | `between/tests.rs`, `permissions.rs`, window |
| No session, branch or worktree before the press | window |
| A part, an attempt, a second split, 1 or 5 parts are refused | `between/tests.rs` |
| The prompt sent is the one shown, edited or not | `split/tests.rs`, window |
| Each state of a part; when results are due | `split/tests.rs` |
| Results go once, to an idle and to a busy lead | window |
| A lead cannot answer for a part | window |
| Nothing after Stop All Parts, after an early send, after a restart | `split/tests.rs`, window |
| Prompts and results are not in the traffic log | `process.rs` |

## Screens

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/split.png split
```

`split=edited`, `split=problem`, `split=running`, `split=part`, `split=results`, `split=stopped`, `split=archive`, `split=narrow`. Compare each with the card.

## By hand

With a real Claude Code, in a trusted repository: "Split this into two parts: … Give the second to Codex." Read the prompts, start, close no window. The lead
must name the branch of each part after the results came (SC-005). Then once more with "Stop All Parts" while both work.
