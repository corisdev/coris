# Data model: Code review results (087)

All in `coris_agent::findings` unless said otherwise.

## Saved with the transcript: `Entry::CodeReview(Box<CodeReview>)`

| Field | Meaning |
|---|---|
| `call: String` | Id of the call that handed the list over; for a review without one, the id is made from `at` |
| `at: u64` | Unix milliseconds |
| `command: Option<String>` | The user's message, when it was the review command: for the title and "Run again" |
| `level: Option<String>` | Effort, as the agent says it |
| `findings: Vec<Finding>` | In the card's order |
| `unreadable: usize` | Entries left out |
| `ended: Option<ReviewEnd>` | `Stopped { after_ms }` or `Failed { reason }`, when the turn did not end by itself and handed over no list |
| `turn: u32` | The turn that handed the list over, for `Fixed` below |

`Finding`: `id: u32` (stable in its review), `file: String` as the agent wrote it, `path: Option<PathBuf>` (R6), `line: Option<u32>`,
`title: String`, `text: String`, `scenario: Option<String>`, `level: Option<Level>`, `outcome: Option<Outcome>`,
`anchor: Option<Anchor>`, `blob: Option<String>`.

`Level`: `Important`, `Minor`, `Older`. `Outcome`: `Fixed`, `Skipped`, `NoChangeNeeded`.
`Anchor`: `before: Vec<String>`, `line: String`, `after: Vec<String>`.

**Reading** (`read(&Value) -> Option<Report>`): `None` when `findings` is not a list. An entry needs a `file` and a
`summary`, else it counts as unreadable. Limits: 200 entries, 4,000 characters a text, 200 a title; cut at a character,
with "…". An unknown level is none. A line of 0 or less is none. Unknown fields are ignored. If the list has entries and none can be read, there is
no card and the call stays a tool call.

**A second list in one turn** replaces the first in place. A finding with the same `file` and `text` keeps its `id`; others get new
ones.

## Saved in the session's head: `Findings`

| Field | Meaning |
|---|---|
| `dismissed: Vec<FindingRef>` | In the order dismissed, so Undo knows the last |
| `runs: Vec<FixRun>` | One for each turn that carried findings |
| `settled: Vec<(FindingRef, State)>` | In a fork, the states from before it: a fork numbers its turns from one and has no recorded changes of the session it came from |

`FindingRef { review: String, finding: u32 }` · `FixRun { turn: u32, at: u64, findings: Vec<FindingRef>, differs: Option<Vec<PathBuf>>, last: String }`:
`at` is when the turn began, `differs` is `None` until it ends; `last` is the agent's last line, or why it ended.

Missing in older sessions: empty. A reference whose card is gone is ignored. So is a run that a restored checkpoint
cut away, for as long as its `Entry::Restore` stands (`without_cut`).

`OutgoingMessage` gets `findings: Vec<ToFix>`, left out when empty. `ToFix { finding: FindingRef, path: Option<PathBuf> }`:
the driver compares the file without knowing the card.

Ticks, open rows, "Show more" and the fold of older cards belong to the window and are not saved.

## State of a finding: `states(…) -> Vec<State>`

First rule that holds:

| # | When | State |
|---|---|---|
| 1 | Dismissed | Dismissed |
| 2 | A message that has not gone out has it | Queued |
| 3 | Its last run is of the turn under way | Fixing |
| 4 | That turn has recorded changes of its file, one or more not rejected | Changed +n −m (those not rejected) |
| 5 | The same, all rejected | Open, "its fix was rejected" |
| 6 | Its file is in `differs` | File changed |
| 7 | That turn recorded changes of other files | No edit to this file |
| 8 | It has a run | Could not fix, with `last` |
| 9 | `settled` has it | As it was when the session was forked |
| 10 | `Fixed` | As 4 to 7 with the turn of the list; "No edit to this file" if none holds |
| 11 | `Skipped`, `NoChangeNeeded` | Open, "skipped by the agent", "the agent says no change is needed" |
| 12 | | Open |

A run that never ended because Coris was closed counts as ended without `differs`.

Can be sent and ticked: Open, No edit to this file, Could not fix, File changed. Can be dismissed: all but Queued and Fixing.

## Place now: `place(&Finding, now: Option<&str>) -> Now`

`Same`, `Moved { line }`, `LineGone`, `Unclear`, `FileGone`, `NoLine` (R5), with whether the file differs since the review.
Not saved.

## The card's counts

Header: the number, then the count per level. When any finding is not Open: "4 findings · 1 open, 2 changed, 1
dismissed", in the order open, queued, fixing, changed, file changed, no edit, could not fix, dismissed; zeros left out.
Dismissed rows go last.
