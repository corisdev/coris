# Contract: core API and programs (086)

## `coris_project::formatter`

| Function | Does |
|---|---|
| `place(base, file)`, `find_all(base)` | Reads names, and `package.json` / `package.yaml` as data. Starts nothing |
| `decide(trusted, answer, places)` | Pure: may something run, which one, and what to ask |
| `Answer::{agree, pick, keep, set, off, to_json, from_json}` | Pure: the table "How answers change" |
| `find_program(base, file, formatter)` | Script and version, or why not |
| `run(job, env, limit) -> Run` | Starts the program; `Run::{wait, stopper}`. Dropping it kills the group |
| `edits(old, new)` | Ranges in bytes of `old`, in order, not overlapping |
| `handles(formatter, path)` | By extension |

`run` takes a `Job` that only `decide` with `Run` and `find_program` lead to, so that no caller can skip the
answer. `base` and `file` are canonical, and `file` is inside `base`, or no job is made.

## Programs

Working folder: that of the configuration. Input: the text. No shell. `<file>` is absolute and canonical.

```text
node <script> --ignore-unknown [--ignore-path <p>]… --stdin-filepath <file>          Prettier
node <script> format --colors=off --stdin-file-path=<file>                           Biome
node <script> [--ignore-path=<p>]… --stdin-filepath=<file>                           oxfmt
```

Never `--write`, never `--use-server`.

## `coris_workspace::StateStore`

`project_formatter(folder) -> Option<String>`, `save_project_formatter(folder, json)`; `set_trusted(_, false)`
deletes (R9).
