# Quickstart: checking the tests feature (077)

## Tests

Without other tools:

```sh
cargo test -p coris_project testing                 # finding, commands, reading, results
cargo test -p coris_project --test tests_no_process # SC-004
cargo test -p coris_agent test_failures
cargo test -p coris_ui --lib test                   # window tests: marks, view, sending
```

With real tools (Cargo; Node.js, and Vitest and Jest installed in a folder named by `CORIS_JS_TESTS`):

```sh
cargo test -p coris_project --test tests_real_tools -- --ignored
cargo test --release -p coris_project testing::tests::ten_thousand -- --ignored --nocapture
```

| Criterion | Where |
|---|---|
| SC-002 95% by reading, 100% after a run | `tests_real_tools`: this repository's list against `cargo test --workspace --tests -- --list` with the features of R4; after a full run, every test the tool ran has a row |
| SC-003 counts equal the summary | `tests_real_tools`: fixed projects with passing, failing, ignored, panicking and crashing tests, one that does not build; Vitest and Jest with groups, `each`, `skip` |
| SC-004 nothing starts | `tests_no_process`, with stubs on the `PATH`; a window test that opens the view with a terminal factory that fails |
| SC-005 10,000 tests in 2 s | `ten_thousand`, which also times the rows after a change of the filter (100 ms); and the UI thread: see Results |
| SC-006 one click, then two | window tests of US1 and US3 |
| FR-006 only what was chosen | `testing::command`, and `tests_real_tools`: `v/a.test.ts` beside `sub/v/a.test.ts` |
| FR-007 no file changed | `tests_real_tools`: the folder's files before and after, without `target` and tool caches |
| FR-010 order and place of the marks | window test with blame, agent lines, a warning and a mark on one line |

Then the gates of `CLAUDE.md`.

## By hand

1. Open a Rust folder and a file with tests. Marks are there, nothing has run. Click one: only that test runs, and its
   mark turns green or red without the text moving.
2. Break an assertion, save, run: the message is at the failing line; rest the mouse on it for both values.
3. Edit the file: its marks lose their colour and keep their shape.
4. Tests view: Run All. The counts equal Cargo's last lines added up. Filter "Failed", then Run Failed.
5. "Send failures": the message box holds them, nothing is sent. Close the session: the button is off and says why.
6. Break the build and run: "Did not build", with the errors in PROBLEMS.
7. Run and press Stop: tests without a result are as before.
8. A Vitest folder: run one test in two nested groups. Rename `node_modules` and run: a message, and no download.
9. A folder that is not trusted: tests are listed; Run asks.
10. Compare with the design: `cargo run -p coris_ui --features visual-test --example shot -- <folder> tests.png tests`.

## Results

2026-12-24, macOS on Apple silicon.

| Criterion | Result |
|---|---|
| SC-002 | 3,285 tests listed by `cargo test`; all of them found by reading (100%). Two more were found that this platform does not build. A full run through Coris: 3,259 passed, 0 failed, 26 skipped, equal to Cargo's own sums, and every test has a row |
| SC-003, FR-006, FR-007 | Pass with Cargo, Vitest 3.2.7 and 5.1.2, Jest 30.5.2 |
| SC-005 | 10,000 tests in 200 files, release build: listed in 0.12 s, the rows made in 2.4 ms, filtered in 2.5 ms |
| SC-005, UI thread | The same folder in a window test of an unoptimized build, each step timed: at most 34 ms (starting a run of all 10,000), 19 ms for a batch of results, 10 ms for a new listing, 5 ms for a frame or a key in the filter. The listing itself is on another thread |

Steps 1, 2, 4, 6, 8 and 10 of "By hand" were looked at in screenshots of the real window, with real Cargo, Vitest and Jest;
the runs were started by the screenshot tool, not by hand. The rest is covered by window tests only: out of date (3), Run Failed (4),
sending (5), Stop (7), a tool that is missing (8), trust (9).

## Not checked yet

A walk by hand in the running app, with an agent's session; Linux; Jest below 30; Vitest 4; Yarn without `node_modules`.
