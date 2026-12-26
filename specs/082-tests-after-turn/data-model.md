# Data model: Run tests after the agent's turn

## Choice

Table `tests_after_turn` (schema 19): `folder TEXT PRIMARY KEY`, `choice TEXT NOT NULL`. Beside `trusted_folder`; the text is opaque to `coris_workspace`.
Taking trust from a folder deletes its row, and those of folders below that are not trusted without it. No row: Off.

`coris_project::testing::Choice`: `Off`, `ChangedPackages` (`"changed"`), `AllTests` (`"all"`). Any other text is Off.

## Files

`Base`: when the first turn since the last finished run began, and the listing of `077` made then (`FolderTests`: time and size of every file that is not ignored).
Never saved.

A file **changed** since a base when it is new, gone, has another time or size, or was written at or after the time of the base.
That time is when the message of the turn was sent, not when a window hears that the turn began: the agent may be faster. Before the listing is there, only the last holds.

## Turns, one for all of Coris, never saved

`Place`, by working copy:

| Field | |
|---|---|
| `base` | above |
| `busy` | the sessions in a turn there, with the turn |
| `due` | the turns whose tests wait: session and line |
| `picks` | what to run for them |

`Going`: the runs that go on: working copy, their turns, whether Run Now started it, whether a new turn stopped it.

| What happens | Effect |
|---|---|
| A turn starts | The session is busy; without a base there is one now. Turns that wait there, or a run that goes on there, are dropped; the base stays. |
| A turn ends, a newer one of the session runs | nothing |
| It is turned on or off | What was before does not count; lines that wait are stopped |
| It ends normally, a package has changed files | Its line waits; the working copy joins the order if it is not in it |
| It ends otherwise, files changed | The base stays for the next turn |
| It ends, nothing changed, nobody else is busy or waits | The base goes |
| Look | The first in order that is not busy and has no run of the user, when no automatic run goes on |
| Run Now | That one at once; it does not count as the automatic run |
| Cancel | The turn is dropped; with none left the base goes |
| A run is over | The base goes, unless a new turn stopped it |
| The session ends or is closed | Its turns and its busy mark go; a run for it alone is stopped |

## The line, `Entry::Tests(TestsLine)`

| Field | |
|---|---|
| `id` | Unix milliseconds when it was made; unique in the session |
| `what` | names of the packages, or the folder for All Tests |
| `state` | below |
| `notes` | "without unsaved changes", "Vitest is not installed in web" beside a run of other tests |

| `TestsState` | Words | Row in Sessions |
|---|---|---|
| `Waiting { turn }` | Tests wait for another run / for another turn | Tests wait |
| `Running { since }` | Running tests of api… 12s | Testing… |
| `Done { passed, failed, skipped, ms, at }` | Tests of api · 41 passed · 2 failed · 12s | 2 tests failed; none when all passed |
| `DidNotBuild` | Tests of api · did not build | Tests did not build |
| `DidNotStart` (Vitest, Jest) | Tests of web · did not start | Tests did not start |
| `Stopped { why, passed }` | `NewTurn`: Stopped: a new turn started. `ByUser`: Tests stopped · 20 passed before. `TooLong`: Stopped after 10 minutes. `Closed`: Tests stopped: the session was closed | none |
| `NotRun(reason)` | Tests did not run: the worktree is not set up / Vitest is not installed in web | none |

More than 5 names: "Tests of 7 packages". Zero counts are left out; "no test ran" when all are zero.
As saved, `Waiting` and `Running` are `Stopped { why: Closed }`.

The row's note stands from the last line of the session while no turn began after it, and while tests of the run are still failed if this window knows them.

## Limits

| Name | Value |
|---|---|
| `LONGEST` | 10 minutes |
| `NAMES` | 5 packages by name |
