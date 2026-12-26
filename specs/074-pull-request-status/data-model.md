# Data model: Pull request status

## In memory: what was read (`coris_git::github`)

`Place { host, repo, branch, tip, pushed: Option }`: where a working copy's branch is on GitHub. `repo` is `owner/name`, `branch` its name there, `tip` the local commit, `pushed` the
remote-tracking one. None for a detached HEAD, a branch never pushed, a host of research R3 that is not GitHub.
`is_of_branch(root, tip, pr)`: an ended pull request belongs to the branch only while one of the two holds the other's last commit, so that a name used again shows nothing old.

`PullRequest`:

| Field | Type | Rule |
|---|---|---|
| `id`, `host` | `String` | `id` is GitHub's; both only for requests |
| `repo`, `number`, `url`, `title` | | `repo` is the one it goes to |
| `state` | `Open`, `Draft`, `Merged`, `Closed` | |
| `head` | `Head { repo, branch, commit }` | `commit` is what "Merge Now" merges |
| `base` | `String` | |
| `additions`, `deletions`, `files`, `opened_at` | | |
| `ended_at`, `merged_by` | `Option` | |
| `checks` | `Vec<Check>` | failed first, then running, waiting, passed, skipped; each group by name; of one that ran twice for the same event the later. The counts are of these |
| `review` | `Review { decision, reviewers, approvals, changes_at, open_threads }` | `decision`: `None`, `Required`, `ChangesRequested`, `Approved` |
| `merge` | `Merging` | below |
| `read_at` | `u64` | Unix milliseconds |

`Check { name, workflow, state, cancelled, required, started_at, ended_at, url, log, summary }`. `state`: `Waiting`, `Running`, `Passed`, `Failed`, `Skipped`. `log`: the job's repository and number, for checks of GitHub Actions only.

| GitHub says | `Check.state` |
|---|---|
| `QUEUED`, `REQUESTED`, `WAITING`, `PENDING`, `EXPECTED`, `ACTION_REQUIRED`; a required one that never reported | `Waiting` |
| `IN_PROGRESS`; a status that is `PENDING` | `Running` |
| `SUCCESS`, `NEUTRAL` | `Passed` |
| `SKIPPED`, `STALE` | `Skipped` |
| `FAILURE`, `ERROR`, `TIMED_OUT`, `CANCELLED`, `STARTUP_FAILURE`, and what is not known | `Failed`, with `cancelled` for the fourth |

`Merging { ready, unknown, conflict, on, waits, methods, method, queue, queued, blocked, turned_off }`:

| Field | Rule |
|---|---|
| `ready` | open, no draft, and GitHub's state is `CLEAN`, `HAS_HOOKS` or `UNSTABLE` |
| `unknown` | GitHub is still working it out |
| `on` | `Option<AutoMerge { by, by_you, method }>` |
| `waits` | `Vec<Wait>`: `Check(name, state)`, `Approvals(n)`, `Changes`, `Conversations(n)`, `Conflict`, `Behind`, `Rules`; empty when `ready` |
| `methods` | those the repository and the base allow, in the order Squash, Merge commit, Rebase |
| `blocked` | `Option<Impossible>`: `Draft`, `NoAccess`, `OffInRepository`, `Other`; `OffInRepository` only while not `ready` |
| `turned_off` | the last time it went off: by whom or why (research R9) |

`Trouble`, why a read brought nothing: `NoGh`, `NotSignedIn { host }`, `Offline`, `Limit { until }`, `Failed(line)`. The last `PullRequest` stays, with its `read_at`.

`Threads { open, general, more }` of `Thread { place: Option<(path, Option<line>)>, line_text, author, bot, text, url, replies, id }`: read when the user presses Show, not kept after the list closes.
`Log { step, lines, cut }`: read at the press.

## Saved with the session

`SessionInfo.pull_request: Option<SavedPullRequest>`:

| Field | Rule |
|---|---|
| `SavedPullRequest.repo`, `.number` | |
| `SavedPullRequest.state` | `Open`, `Draft`, `Merged`, `Closed` |
| `SavedPullRequest.told` | what was told already: `failed`, the commit whose checks failed; `changes`, when the changes were requested; `turned_off`, when it went off. Merged and closed follow from `state` |
| `SavedPullRequest.awaited` | "Merge when ready" was on when it was last read |
| `SavedPullRequest.went_off` | GitHub turned it off, and since then nobody turned it on or closed the bar |
| `SavedPullRequest.put_away` | the `state` whose bar the user closed |

Another branch, or another pull request for it, replaces it.

`Entry::PullRequest(PrLine)` in the transcript, `PrLine { number, at, kind }`:

| `kind` | Drawn as |
|---|---|
| `Checks { failed, passed }` (T025) | "Checks run again · 8 passed". Only for the commit a try of "Fix failing checks" pushed |
| `Merged { base, by_github }` | "GitHub merged #128 into main · 17:20"; "#128 was merged into main" when it was not awaited. The commits that are only here can change: the bar counts them |
| `Closed` | "#128 was closed without merging · 17:20" |
| `TurnedOff { reason }` | "Merge when ready went off: …" |
| `FixingEnded(why)` (T025) | "Fix failing checks went off: …" |

`OutgoingMessage.fixing: Option<FixOf { number, try_no, checks }>`: the message was sent by "Fix failing checks". No Edit and no Fork before it.

`AttachmentSource::Text { content }`: text that stands in no file, saved with the message, at most 200 lines of 2,000 characters.

## Saved for the computer

State database, schema 18: `hint_closed(name TEXT PRIMARY KEY)`; one name, `github`.

Settings, user only: `git.pull_request.status` (`true`), `notifications.pull_request` (`background`).

## In memory: `Fixing`, one for a pull request

`{ id, tries, last: Option<Errors>, sent_for: Option<commit>, turn, ran_for }`, held by the session it is on in; `coris_ui::github` knows that session for each pull request. Gone when Coris closes.
`Seen { pr, read_since, logs, busy }` is what it looks at. The logs of the failed checks are asked for (`ReadLogs`) before step 7, and anew for each try.

What happens next, in this order; the first that applies:

1. The pull request is merged or closed, or is not the session's branch's any more: over, `Gone`.
2. The user stopped the turn of a try: over, `Stopped`.
3. The turn of a try runs: wait.
4. The turn of a try ended, a read that began later still has the commit of the try: over, `NoCommit`.
5. A check runs or waits: wait.
6. No check failed, or only cancelled ones: nothing to do; `tries` stays.
7. The errors are the last try's (research R11): over, `SameError`.
8. `tries` is 3: over, `UsedUp`.
9. The agent works, a request, question or call waits, a message is queued, the message box is not empty, the session is in a terminal or cannot take a message: wait. When it is over, all is looked at again.
10. Send; `tries` goes up.

`Gone` counts not in "need you"; the others do, except `Stopped`.

## What is told

| Change, compared with `told` | Notification | Counts in "need you" |
|---|---|---|
| All checks ended, one failed, a new commit | "A check failed" | no |
| Changes requested, a new review | "Changes requested" | no |
| Merged | "Merged into <base>" | no |
| GitHub turned "Merge when ready" off | "Merge when ready went off" | yes |
| "Fix failing checks" is over | "Fix failing checks went off" | yes, but for `Stopped` and `Gone` |

While "Fix failing checks" is on, "A check failed" is not told: a try follows. The first read after Coris starts tells nothing in the system, and a pull request that is over when it is first seen is no news at all; "merged" and "turned off" still get their line in the chat.
"Need you" ends when the user opens the pull request's popover or sends a message in the session.

## The switch "Merge when ready"

| Read | Row |
|---|---|
| merged, closed | no row |
| `queued` | "In the merge queue of main", with "Open on GitHub"; no switch |
| `on` | On, with method, who (if not you) and `waits` |
| a request is under way | "Turning on…", "Turning off…", "Merging…" |
| `Trouble` | dimmed, with the reason |
| `blocked` | dimmed, with the reason |
| `unknown` | dimmed, "GitHub is still working out whether it can be merged" |
| `ready` | "Merge Now…" |
| else | Off |

`Question { kind: WhenReady or Now, shown: PullRequest, method, fixing }` is what a dialog asks. `press(fresh, fixing)`; that "Fix failing checks" went on meanwhile is a difference too:

| `kind` | The fresh read | Result |
|---|---|---|
| `WhenReady` | not ready, the same commit, base, `waits` and methods | `Go(Change)` |
| `WhenReady` | ready | ask again, `Now` |
| `Now` | ready, the same commit and base, the same failed checks | `Go(Change)` |
| either | anything else that differs | ask again with what is now |
| either | `on`, merged, closed, blocked | close the dialog, and the row says it |

`Change` cannot be made in any other way (FR-016), except `TurnOff`.
