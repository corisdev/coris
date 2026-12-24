# Data model: Tests (077)

All in `coris_project::testing`, in memory. Nothing is saved except the open tab in `Layout`.

## Finding

| Type | Fields | Notes |
|---|---|---|
| `Tool` | `Cargo`, `Vitest`, `Jest` | An enum, no trait |
| `FolderTests` | `root`, `language`, `packages`, `unread` | One per folder or worktree, in the order of the Tasks view |
| `Package` | `name`, `dir`, `tool`, `run_dir`, `base`, `targets` | `run_dir`: the Cargo workspace, or where the script tool runs. `base`: what paths in the output are relative to |
| `Target` | `kind`, `file`, `features`, `items` | `kind`: `Lib`, `Bin(name)`, `Test(name)` for Cargo; `File(path)` for scripts |
| `Item` | `name`, `file`, `line`, `end_line`, `kind`, `children` | `kind`: `Module` (a Rust file's or inline `mod`), `Group` (`describe`), `Test`. Lines are 1-based |
| `Item.pattern` | text or none | Its name in the code when the tests get theirs while running (`it.each`) |
| `Item.skipped` | `bool` | `#[ignore]`, `.skip`, `.todo` |
| `TestId` | `root`, `package`, `target`, `path` | `path`: names from the outermost group. Identifies a test or group across listings |
| `Pick` | `Folder(root)`, `Package(root, dir, tool)`, `Item(TestId)` | What is chosen to run, and what a row stands for |

- `package` is the manifest's directory relative to `root`, since two packages may share a name.
- An empty `path` is the target or file itself. Its result holds the target's time, "Ended the test program", or why the
  file did not load. It is not in `Counts`.
- Two items with the same `TestId` (same names in one script file) share one result.

## Results

| Type | Fields |
|---|---|
| `State` | `NotRun`, `Running`, `Passed`, `Failed`, `Skipped` |
| `TestResult` | `state`, `time`, `failure`, `run`, `at`, `out_of_date`, `line` (of the test when it ran, so a failure moves with it) |
| `Look` | `state`, `out_of_date`: what a mark or a row shows |
| `Failure` | `message`, `expected`, `actual`, `place` (`file`, `line`, only when in the folder) |
| `Counts` | `passed`, `failed`, `skipped`, `time` |
| `TestRun` | `id`, `root`, `picks`, `commands`, `at`, `counts`, `started`, `took`, `end`, and the results from before it |
| `RunEnd` | `Done`, `Stopped`, `DidNotBuild`, `ProgramEnded`, `Incomplete { reported, read }` |

`ProgramEnded`: a target ended without its summary, so there is nothing to compare the counts with. The first of several
ends that is not `Done` is kept.

A message is kept up to 8 KB, an expected or actual value up to 4 KB.

### State of a test

```text
NotRun ──run──▶ Running ──result──▶ Passed | Failed | Skipped
   ▲               │
   └── Stop, did not build, program ended: back to the state and result before the run
Passed | Failed | Skipped ── file of the package changes ──▶ the same, out of date
                          ── run ──▶ Running
```

- A result for a test nobody found adds an `Item` with `line` 0 under its package (FR-003). It stays until a listing
  finds it or its package goes.
- A test that a new listing no longer has loses its result, as does one a run told of when its file is gone.
- A group's state: running, failed, not run, passed, skipped, the first that any test in it has. It is out of
  date when one of the results behind that state is.
- One run at a time per folder or worktree. Run while one goes on starts nothing and shows
  "Tests are already running"; the rows that run have Stop.

## Commands

`TestCommand { tool, shown, script, env, dir, tests }`: `shown` for the row and Copy Command, `script` and `env` for the
terminal, `tests` for the states while it runs.

## Events

`Event` is opaque: only `Results::apply` looks into it. It tells of a target that began or finished with its time, a test
that started or ended, the reason of a failure, the tool's sums beside those read, a build that failed, a program that
ended early, a file that did not load, and output that is missing.

## Changes elsewhere

- `RunList::start` takes a run that is not a task; `last()` stays the last task.
- `LayoutTab::Tests`, `RightTab::Tests`.
- `editor_menu::Place.tests`: the file has tests; shows the Tests group of `084`.
