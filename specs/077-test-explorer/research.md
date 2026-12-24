# Research: Tests (077)

"Tried" means run on 2026-12-24 on macOS, outside the repository, with small projects made for it.

## R1. Reading source files

**Decision**: parse with `tree-sitter`, in `coris_project::testing`.
**Why**: it reads files with errors in them, gives exact lines, and covers Rust, TypeScript and TSX with one approach.
The crates are already in the lock file through `gpui-kit`, so nothing new is compiled for the app.
**Tried**: 314 files of this repository, 10 MB: 3,049 tests in 0.45 s on one thread, 0.15 s on four.
**Alternatives**: `syn` rejects a file with one error and knows only Rust. Regular expressions are fooled by strings,
comments and nested groups. Asking the tool (`cargo test -- --list`) builds and runs the project's code (constitution III).

A folder is listed in the background when the Tests view or a file that may hold tests is first opened, not when the
workspace opens. Files come from `files::list_files`, ignored ones left out, and those in `node_modules` in any case. Worktrees are listed as in the Tasks view.

## R2. Finding Rust tests

- Packages: every `Cargo.toml` that is not ignored and has `[package]`. Members of one workspace share its root, which
  may be above the folder; only its manifest is read there.
- Targets: `lib`, `bin`, `test`, as Cargo finds them, with `path`, `name`, `test = false`, `harness = false` (left out:
  such a target does not print libtest's lines), `autotests`, `autobins` and `required-features`.
- Modules are followed from each target's root through `mod x;`, `#[path]` and inline modules, because a test's name
  is its module path. A file no target reaches has no tests.
- A test is a function whose attribute's last path segment ends in `test` (`test`, `tokio::test`, `gpui_kit::test`).
  `#[ignore]` is noted. `cfg` is not evaluated: a test that is not built stays "not run".
- A file reached from two targets (`lib.rs` and `main.rs`) gives a test in each. Its mark stands for both.
- Tests that macros make come from the run (FR-003).

The tree shows a unit test's module path without a last `tests`, as the design does. The tooltip, the command and the
text for the agent have the full name.

## R3. Finding Vitest and Jest tests

- A test file belongs to its nearest `package.json`. The tool is the one that package, or the nearest one above it in
  the folder, depends on; it runs in that directory. With both, Vitest is used if its config file exists, else Jest.
- Files: `*.test.*` and `*.spec.*` with a JavaScript or TypeScript ending; for Jest also those in `__tests__`. Other
  patterns are in config files that are programs, so such files appear after the first run.
- `describe`, `it`, `test` and their `.only`, `.skip`, `.todo`, `.concurrent`, `.each`, `.for`. A name that is not a plain
  string is one row with its source text; what a run reports from the same line goes under it.
- `.ts`, `.mts` and `.cts` use the TypeScript grammar, all others TSX.

## R4. Commands for Rust

| Selection | Command |
|---|---|
| Folder | `cargo test --workspace --tests --no-fail-fast`; `-p` when it has one package or lies inside a workspace |
| Package | `cargo test -p api --tests --no-fail-fast` |
| Target | `cargo test -p api --test refunds --no-fail-fast` |
| Tests, a module, Run Failed | `cargo test -p api --lib --no-fail-fast -- --exact a::b a::c` |

- `--tests` leaves out doc tests, which the spec does not cover.
- A module uses its path as the filter when no known test outside it contains that text; otherwise `--exact` names.
- `--exact` names apply to every target of a command. Several targets go into one command only if no name of the
  selection exists unselected in another of them; else one command per target. Names are also split at 30,000 characters.
- An ignored test runs with `--include-ignored` only when it alone was chosen by its own mark or row.
- `--features` names the `required-features` of every target in the selection, as `api/fake` for a folder. **Tried**:
  without them Cargo refuses a target asked for by name, and with `--tests` leaves it out without a word and ends with 0.
- Several commands run one after another, each in a terminal and with a row of its own. Stop ends the one that runs
  and drops the rest. `Chain` of `076` is not used: it stops at the first failure.

A folder can hold several Cargo workspaces; each gets its command.

## R5. Commands for Vitest and Jest

The program is `node_modules/.bin/vitest` or `jest`, looked for from the package up to the folder. Not there: nothing
runs, and the message offers the folder's install task. `npx` is not used, as it can download. The version is read from
the tool's `package.json`.

| Tool | Command |
|---|---|
| Vitest | `vitest run <file> --exclude <other> -t <pattern> --reporter=default --reporter=<ours>` |
| Jest | `jest --runTestsByPath <file> -t <pattern> --reporters=default --reporters=<ours> --testLocationInResults` |

- **Tried**, Vitest: a file argument selects every file whose path contains it, also when absolute. `v/a.test.ts` ran
  `sub/v/a.test.ts` too. So known files that contain a chosen path and are not chosen are given to `--exclude`.
- **Tried**, Vitest: `file:line` is refused as a way to select. Other files that match run whole, and choosing a group
  this way ran its `it.skip` test.
- **Tried**, Vitest: names are joined by a space in 3.2.7 and by ` > ` in 5.1.2. `^outer( > | )inner( > | )adds$` chose the
  one test in both. A group ends in the separator instead of `$`. Jest joins with a space.
- Names are escaped for the pattern. One command covers several files only when the pattern picks nothing else in them.
- Two tests in one file with the same joined name cannot be told apart by either tool: both run, and both get results.
- A row made while running (`it.each`) runs with its fixed parts. `%i` and `%d` become a whole number, `%f` a number,
  `%#` and `%$` digits, and anything else `.*`, as a value may be empty. A test that still matches is the exception of FR-006.

**Values in a command**: names, paths and package names come from the folder. One that is not made of plain characters goes
in through a variable of the terminal's environment, as in `076` R6, never as shell text. Rows and Copy Command show it in
single quotes. A path that starts with `-` gets `./` before it.

## R6. Reading `cargo test`

**Decision**: read the text. libtest's JSON form is refused by a stable compiler (tried).

- `Running … (target/…/name-hash)` starts a target; `running N tests` starts its results; `test NAME ... ok | FAILED |
  ignored[, reason]` is one, with ` - should panic` taken off; `test result:` has the counts to compare with.
- Result lines count only between `running N tests` and `failures:` or `test result:`. A test's own output is printed
  after that, so a printed `test x ... ok` is not taken for a result.
- `---- NAME stdout ----` starts the reason: `thread 'NAME' (1234) panicked at FILE:LINE:COL:` (the number is new; older
  tools leave it out), then the message. Paths are relative to the Cargo workspace. The last panic in the test's own
  thread counts, else the last one of any thread.
- For `left == right` the right value is shown as expected and the left as actual, as in the design. Other
  assertions show their message only.
- No result line per test has a time, so only the target's `finished in` is shown.
- **Did not build**: `error: could not compile` before any target ran. The errors are in PROBLEMS through `$rustc`.
- **The program ended**: `process didn't exit successfully` without a `test result:`. Tried with `exit(3)` and a stack
  overflow: with parallel tests nothing says which ran, except `thread 'NAME' has overflowed its stack`. So the test is
  marked when it is named or is the only one without a result; else the target is. Running the rest again one by one
  would find it, but that runs code nobody asked for.

## R7. Reading Vitest and Jest

**Decision**: a reporter of Coris, beside the tool's own, that writes each event as a terminal sequence no terminal shows:
`ESC ] 7077 ; … BEL`. **Tried** in a PTY with Vitest 3.2.7, 5.1.2 and Jest 30.5.2: events came whole and in order between
the tools' own redraws. The form is in [contracts/reporter.md](./contracts/reporter.md).
**Why**: the text of the default reporters is made for people and is redrawn. Their JSON reporters write at the end only,
while FR-008 wants results as tests end.
**Alternatives**: a file or socket: test output would lie on disk, or a second channel would need care at the end of a run.
The reporters are written to Coris's data folder before a run, so the project's folder is not touched (FR-007).
Naming reporters on the command line replaces those of the project's config for this run. That also keeps such a
reporter from writing files.

Vitest 3 gives the place of a failure only as text of a stack, which the reader takes apart.
At the end the reporter sends the tool's own totals, which are compared with the events read. Tests that `-t` left out are
reported as skipped; a "skipped" for a test that was not chosen is ignored in the counts and the tree.

One thread reads the terminal's copy (`tap`) and gives the bytes to the problem reader and the test reader: a tap has
one reader. When output was left out (over 8 MB waiting), the run says that results may be incomplete.

## R8. States

- A group shows, in this order: running, failed, not run, passed, skipped. "Not run" is before "passed", so that a
  tick on a group means that everything in it was run.
- Tests asked for are "running" from the start of the run, as libtest does not say when one starts. On Stop, or when
  the program ends early, those without a result get back what they had.
- A new result replaces the old one. A run of one test leaves the others as they are.
- The counts under the title are those of the last run, also after a click on one mark, with the runs of other folders
  that were going when it began. After Stop, what the program still prints is not read.
- A target or file has a result of its own (`TestId` without names): its time, "Ended the test program", or why it did not
  load. It counts for the state of its row only, not in the counts.
- While a run goes on in a folder or worktree, Run there starts nothing and says so.

## R9. Following files, and "out of date"

- Every directory with files that are not ignored is followed. A change re-lists that directory and parses only files
  whose time or size changed, 300 ms after the last change but at most 1 s after the first, so that a folder that never
  rests is still followed; new directories join.
- **Watching**: `notify` gives macOS a budget of a tenth of the open-file limit in paths, 25 with the usual 256. So on
  macOS the folder gets one recursive watch, and events are dropped unless their directory is a followed one, which
  costs one lookup. It is a second watcher of the platform, so that the one of the file tree stays as it was. On Linux a recursive watch would add every directory of `target` and `node_modules`, so each
  followed directory is watched, added in one batch. If watching fails, the title row says so and Refresh still works.
- A result is out of date when a file of its package has a change time after the start of its run, or was deleted since.
  A file a test writes in its package while it runs counts too: that may say "out of date" once too often, never too late.
  An unsaved edit makes the marks of that file out of date at once.
- Marks follow the text being edited: the open file is parsed again in the background, 100 ms after an edit, and tests are
  matched by name.

## R10. Marks in the editor

The editor's gutter has four columns; from the left: decorations (the agent bar), icons (severity marks), line numbers,
fold arrows. Icons hold one icon per line, so a test mark there would cover a warning.
**Decision**: the marks use the decorations column, 18 px wider in files with tests. The component would paint
the bar over all of it, so in these files its colour is transparent. A canvas over the editor draws the 3 px bar at the
left edge, the marks beside it, the tint and the text of failures. The component goes on tracking the ranges through edits.
This gives the order of FR-010: blame, agent bar, mark, line number, light bulb. The column exists as long as the
file has tests, whatever the results.

- Each visible mark is an element with a role, a name ("rejects_too_much, failed") and a state, placed in prepaint after
  the editor's own, whose row positions are then known. Clicks and right clicks go to the mark, not the text.
- By keyboard: Run Test at Cursor, the context menu, and the tree, whose rows have every action of a mark in their context menu.
- The failure text stands after the end of the line, as inline blame does; blame is not shown on that line. A row that
  failed has the error tint. Out of date, the text is grey and the tint goes.
- The hover card is a tooltip the mouse can enter. It does not open over a menu.

**Tried** in the real window (2026-12-24, macOS), each in a screenshot: a file scrolled to its end; a wrapped line, where the
mark is at its first row, the tint covers all of them and the text follows the last; a fold between marks, which move
with their lines; an error and a warning on lines with a mark, their icons right of it; the bar of agent lines; blame
with its gutter, all shifted alike. Nothing overlapped, so no fallback is needed.

**Alternatives**: a strip left of the editor puts the mark before the agent bar; the space between numbers and text
belongs to the fold arrow and the light bulb; a custom number column is not offered by `gpui-component`.

## R11. Text for the agent

`coris_agent::test_failures_message` writes the form of the design: how many fail and where, each with its full name,
`file:line` and message, then the command that runs just those. At most 16 KB (`TASK_OUTPUT_BYTES`); the last line then
says how many are left out. The command is kept when the text is cut. Messages are fenced as in `task_failure_message`.
"Did not build" sends the errors of that run from PROBLEMS as `task_failure_message` does, or the end of the output when
there are none.
It goes into the composer as "Send to agent" of `033` does, to the target session of the folder or worktree.

## R12. Runs under RUNNING AND RECENT

`RunList` gets a run as from a task, named "test" with the package or test after it. It does not become the "last task":
Run Last Task runs tasks, Run Last Test Again runs tests. "Send to agent" there keeps sending the output, as for any run.
A run with unsaved files in its folder says so in its row: "api · without unsaved changes".

## R13. Not trusted, no session, no tests

Trust, target session and their texts are those of `033`. The question is asked once for each folder of the workspace.
A folder without tests has a row "No tests found". A file that
cannot be read is left out and counted in the folder's tooltip.
