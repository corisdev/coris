# Contract: what the Vitest and Jest reporters write

One event is `ESC ] 7077 ; <run> ; <json> BEL` on standard output.

- `<run>` is the value of `CORIS_TEST_RUN`, random per command. Events with another value are ignored, so a Vitest
  started by a test is not mistaken for the run. It guards against accidents, not against a test that wants to lie.
- `<json>` has no control characters (JSON escapes them) and at most 64 KB; the reporter cuts messages and values first.
- Without `CORIS_TEST_RUN` a reporter writes nothing. It never throws: an error in it must not fail the user's run.

| Event | Fields | When |
|---|---|---|
| `start` | `file`, `names` | a test starts |
| `end` | `file`, `names`, `state` (`passed`, `failed`, `skipped`), `line`, `ms`, `errors` | a test ends |
| `file` | `file`, `message` | a file could not be loaded |
| `done` | `passed`, `failed`, `skipped` | the run ends, with the tool's own totals |

`names` goes from the outermost group to the test. `errors` holds `message`, `expected`, `actual`, `file`, `line`; the
place is the first frame in the folder and outside `node_modules`.

| | Vitest | Jest |
|---|---|---|
| Module | ES module, default class | CommonJS class |
| `start`, `end` | `onTestCaseReady`, `onTestCaseResult` | `onTestCaseStart`, `onTestCaseResult` |
| `file` | module errors in `onTestModuleEnd` | `testExecError` in `onTestResult` |
| `done` | `onTestRunEnd`, counted over its modules | totals in `onRunComplete` |
