# Contract: interface

From `screens/TestsAfterTurn.dc.html`; sizes and colors are tokens of `theme`.

## The line (cards 1, 3, 4, 5)

Under the turn, in the frame of "2 files changed" (`ELEVATED`, `RADIUS_CARD`, 10/14): an icon or the spinner, the words, the actions. Links in `PRIMARY`, those that
go to the agent in `AGENT`. Passed in `SUCCESS`, failed and "did not build" in `DANGER`, the rest `MUTED`.

| State | Icon | Actions |
|---|---|---|
| Waiting | clock | Run Now, Cancel |
| Running | spinner | Stop |
| Done | check, or error | Show; Send failures with failures |
| Did not build | error | Show Problems (Show Output without any), Send to agent |
| Stopped by the user | stopped | Run Again |
| Stopped: new turn | stopped | none |
| Stopped after 10 minutes | stopped | Show Output |
| Did not start (Vitest, Jest) | error | as "did not build" |
| Not run | warning | Run install when the tool is missing and there is a task for it |

- Ids: `tests-line-<ix>`, `tests-line-<ix>-<action>`; role Status, the words as its label.
- "Running tests of api… 12s" counts on while it is shown.
- Done, did not build and stopped have actions while their run is the last of that working copy in this window.
- Show opens the Tests view; "Failed" is on when some failed, else off. Send failures and Send to agent fill the message box of *that* session.
- The list keeps its place: a chat that follows its end goes on following it, any other does not move.

## Sessions (card 3)

On the right of the row: "Testing…" in `PRIMARY`, "Tests wait" in `MUTED`, "2 tests failed" and "Tests did not build" in `DANGER`. A request that waits for the user, a running turn and a
part of a split keep their own words. Id: `session-tests-<id>`.

## The Tests view (card 2)

- The menu of a folder's row: "Run Tests", …, then "RUN AFTER EACH TURN" with Off, Changed Packages, All Tests, a check at the one in use.
- A worktree's row has no such choices: it follows its folder. It has the eye, since its tests run too.
- The eye (`tests-after-<row>`) at the end of the row, in `AGENT`, tooltip and label "Tests run after each turn: Changed Packages".

## The dialog

"Run tests after each turn in api?" · "Tests are code, and an agent may have written them. They will run after each turn without asking you." · the command in a sunken box ·
Cancel, Turn On. Cancel is the default. It comes when it was off; from Changed Packages to All Tests nothing is asked. A folder that is not trusted asks for that first.

## Command

"Run Tests After Each Turn…" in the palette, no key: it goes on in the palette with a row for each folder and choice, "Run Tests After Each Turn: api › Changed Packages", and
"· in use" at the one in use. The spec asks for the folder, then the choice; one list to type in answers both.
