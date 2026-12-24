# Quickstart: checking problems from tasks and tasks.json (076)

## Tests

```sh
cargo test -p coris_terminal tap
cargo test -p coris_project problems     # recorded output per tool, matchers, rounds
cargo test -p coris_project tasks        # tasks.json, variables, chains, runs
cargo test -p coris_lsp diagnostics
cargo test -p coris_ui --lib task_
cargo test --release -p coris_ui --lib -- --ignored --nocapture reading_time   # SC-004
```

| Criterion | Where |
|---|---|
| SC-002 every error, and none in other output | `coris_project::problems`, with the output in `crates/coris_project/tests/output` |
| SC-003 listing starts nothing | `crates/coris_project/tests/tasks_no_process.rs`, with `runOn: folderOpen` |
| SC-004 at most 5% longer | the ignored test `reading_time` |
| SC-005 a value runs nothing | `coris_project::tasks::fill`: `sh`, `bash` and `zsh` run each form with each value |
| SC-006 two clicks to the first error | a click on the run's number, a click on the row: `coris_ui::task_problems` |
| FR-016 | window tests in `coris_ui::{task_problems, task_launch}` |

**SC-004** on 2026-12-24, macOS, release build, 100,000 lines, the middle of 25 runs each, with and without
reading in turn; three times: 86 ms without and 84 ms with (−2.4%, −2.5%, −2.5%). Reading ends with the task. Once,
while the test suites ran on the same machine, it was +12.1%.

## Not checked

- Linux, and the shells fish and nu.
- By hand in the app, with real projects: see below.

## By hand

1. A Cargo folder with servers off: break two lines, run "build" in Tasks. PROBLEMS and the counts show both; a
   click on the run's number, then on a row, goes to the error. Fix, build again: the list is empty.
2. A repository with `.vscode/tasks.json`: "Tasks" comes first; run one with variables and one with an input.
3. A task with `dependsOn` and a watcher (`tsc --watch`): the next starts when the watcher is ready; saving a fix
   empties the list.
