# Quickstart: Run tests after the agent's turn

## Tests

```sh
cargo test -p coris_project after_turn
cargo test -p coris_agent tests_line
cargo test -p coris_workspace tests_after_turn
cargo test -p coris_ui after_turn
```

| What must hold | Where |
|---|---|
| Files written by a command count; ignored ones do not | `after_turn/tests.rs`, window |
| The packages of the changed files; none for a file in no package | `after_turn/tests.rs` |
| One run at a time, in the order the turns ended; one run for two sessions in a copy | `after_turn/tests.rs`, window |
| A new turn stops the run, and the files stay for the next | `after_turn/tests.rs`, window |
| Off, not trusted, trust taken, a repository that asks for it: nothing runs | `state.rs`, window |
| The dialog; Cancel leaves it off | window |
| "Send failures" fills the box and sends nothing | window |
| Every state has words; what ran when Coris quit is stopped | `tests_line.rs` |

## Screens

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/after.png after-turn
```

`after-turn`, `after-turn=running`, `after-turn=dialog`, `after-turn=menu`, `after-turn=several`, `after-turn=stopped`, `after-turn=none`. Compare each with the card.

## By hand

In a trusted Rust repository, turn on Changed Packages. Ask a real agent to break a test: the line must say so without a click, and the agent must stay idle (SC-002, SC-004).
Send a message while tests run: they must stop within 5 seconds (SC-006).
