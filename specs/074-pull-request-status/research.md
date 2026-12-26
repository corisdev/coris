# Research: Pull request status

Tried or read on 2026-12-26 with `gh` 2.108.0. "Tried" means run against public repositories, reading only. "Read" means read in the
schema GitHub reports or in the source of `gh`. **Nothing that writes was tried**: that needs a repository made for it (quickstart, by hand).

## R1 — One command for everything

**Decision**: `gh api -i graphql --hostname <host> --input -`, with `{query, variables}` on standard input; for logs `gh api repos/<o>/<r>/actions/jobs/<id>[/logs]`.
Names and branches go in as variables, never in the query's text. No `gh pr …`, no `gh run …`.

**Why**: one request answers what `gh pr view`, `gh pr checks` and `gh repo view` need several for; standard input keeps titles and branches
out of the list of processes; `-i` brings the headers on limits. The parts that `gh pr merge` decides by itself (R6) stay with Coris.

**Tried**: exit 4 without a login, with nothing on standard output; exit 0 or 1 with a body when GitHub answers with errors; a repository the login cannot see is
`null` with an error `NOT_FOUND` and the others in the same answer are whole. So an answer is read for its body first, then for its exit.

**Least version**: none for reading; `gh api` with these flags is years old. One flag depends on it (R5).

**Alternatives**: a GitHub client in Rust (would need the token: constitution IV); `gh pr view --json` for each (more requests, no rules, no repository settings).

## R2 — Where `gh` runs, and what it is told

**Decision**: found on the login `PATH` as other tools are, started with that environment, in Coris's own data folder, no shell, no input but the query, ended after 20 seconds. Set:
`GH_PROMPT_DISABLED`, `GH_NO_UPDATE_NOTIFIER`, `GH_NO_EXTENSION_UPDATE_NOTIFIER`, `GH_SPINNER_DISABLED`, `NO_COLOR`, `GH_PAGER=cat`. Taken out:
`GH_REPO`, `GH_HOST`, `GH_DEBUG`, `DEBUG`, `GH_FORCE_TTY`, `CLICOLOR_FORCE`. A token in the environment is passed on as it is; Coris does not look at it.
Standard error is kept for the reason shown to the user, its first line only.

Coris never runs `gh auth token`, `gh auth status` or `gh config`. Exit 4 says that there is no login.

**Two logins on one host**: `gh` uses its active one. A repository that login cannot see shows no chip.

## R3 — Which hosts

**Decision**: `github.com` and `*.ghe.com`. A remote on any other host shows nothing. GitHub Enterprise Server has older schemas, on which one unknown field
fails the whole query, and there is none here to try. A name that only `~/.ssh/config` knows ("github-work") cannot be told from any other host without running
`ssh`: nothing shows.

## R4 — Finding and reading

**Finding**: the branch's remote and its name there come from git (`branch.<b>.remote`, `branch.<b>.merge`, else the remote-tracking ref of the default remote). No such ref: the
branch was never pushed and `gh` is not run. One request asks `pullRequests(headRefName:)` of that repository **and of its `parent`**, for all branches of a host.
Of the answers, only those whose `headRepository` is the remote's count: **tried**, 20 pull requests of one repository came from other people's branches called `main`.
The repository's name is compared as GitHub returns it, since a renamed one still answers to its old name.

The branch's own `associatedPullRequests` is shorter but is gone when the branch is deleted after a merge, which is when it is needed.

**Reading**: `node(id:)` for each known pull request, with checks, reviews, threads (only whether they are resolved), rules of the base, settings of the repository.

| Pull requests in one request | Points of 5,000 per hour | Time | Answer |
|---|---|---|---|
| 1 | 1 | 1.3 s | 5 KB |
| 10 | 1 | 4.9 s | 72 KB |
| 20 | 1 | 8.5 s | 242 KB |

**Decision**: at most 5 in one request, one request at a time for each host. **SC-003**: ten sessions whose checks all run need 2 requests every 30 s and 1 every 5 minutes for
finding: about 250 points an hour, a twentieth. The limit is the user's, shared with everything else that uses it.

More than 100 checks: the next pages are read when there are any, ten at most; the counts are of all that were read. GitHub's own `checkRunCountsByState` also counts the
earlier runs of a check that ran again, so it would show a failure that is over.

`mergeStateStatus: UNKNOWN` means that GitHub is still working it out: read again after 5 s, three times at most.

## R5 — The end of a failed step's log

**Decision**: two requests at the press: `actions/jobs/<id>` for the steps and `actions/jobs/<id>/logs` for the text, read as a stream. Kept are the last 200 lines between
the failed step's start and end, up to its last `##[error]` line. Time stamps, colours and `##[…]` marks are taken out.

**Tried**: `gh run view --log-failed` took 7.4 s, downloads the log of the whole run, and called every line `UNKNOWN STEP`, with 20 lines of later steps at the end. The job's
log alone took 1.8 s; each line has its time, the steps have theirs to the second.

**Tried**: `gh` refuses an answer with colours ("the response contains terminal escape sequences") unless it gets `--allow-escape-sequences`, which came with 2.97.0. Older ones
do not know the flag and do not refuse. Coris reads `gh --version` once and passes it from 2.97.0 on.

## R6 — Turning on "Merge when ready" without merging (FR-017)

**Read**: `gh pr merge --auto` drops `--auto` when the state is `CLEAN`, `HAS_HOOKS` or `UNSTABLE`, and merges. So it is not used.

**Decision**: GitHub's own request `enablePullRequestAutoMerge {pullRequestId, mergeMethod, expectedHeadOid}`. GitHub refuses it when nothing is left to wait for ("Pull request is
in clean status", reported by many), so it cannot merge at once. Coris reads the state right before; if it is ready, the dialog asks again with "now".

**With a merge queue** the same request puts a pull request that is ready into the queue. Between Coris's read and the request there is about a second in which it can become
ready. The dialog says that GitHub adds it to the queue; the queue still runs its checks.

**Turning off**: `disablePullRequestAutoMerge {pullRequestId}`.

## R7 — "Merge Now" merges what was shown, and past no rule (FR-002, FR-018)

**Decision**: `mergePullRequest {pullRequestId, mergeMethod, expectedHeadOid}`; with a queue `enqueuePullRequest {pullRequestId, expectedHeadOid}`. GitHub refuses when the head moved.

**Read**: this request goes past the rules of a branch when the user is an administrator and the rules do not cover administrators; `gh` keeps from it only by looking at the state first. Coris does
the same: it reads right before, and sends nothing unless the state is `CLEAN`, `HAS_HOOKS` or `UNSTABLE`. A rule that begins to apply in the second between cannot be seen. There is no request that
closes this gap.

## R8 — What GitHub waits for, and why it is not possible (FR-020)

**Tried** with a login that can only read: all of this is reported.

| Shown | From |
|---|---|
| Methods | `squashMergeAllowed`, `mergeCommitAllowed`, `rebaseMergeAllowed`, less what the rules of the base leave out (`allowedMergeMethods`, linear history) |
| The one chosen first | `viewerDefaultMergeMethod`, if it is among them |
| Required checks | `isRequired` of each check; those that never reported are in the rules (`RequiredStatusChecksParameters`, `refUpdateRule.requiredStatusCheckContexts`) |
| Approvals missing | the highest `requiredApprovingReviewCount`, less approvals of people who can push |
| Conversations | `requiredReviewThreadResolution`, `requiresConversationResolution`, and open threads |
| Conflict, behind | `mergeStateStatus` `DIRTY`, `BEHIND` |
| Queue | `isMergeQueueEnabled`, `isInMergeQueue` |
| Auto-merge is off here | `autoMergeAllowed` |
| No write access | `viewerPermission` |

When the state is `BLOCKED` and none of these explains it, the line says "the rules of main".

## R9 — Who turned it off

`AutoMergeDisabledEvent {reasonCode, reason, disabler}` in the timeline. **Tried**: `manually_disabled` with the person, and `push_from_non_writer` ("Head branch was pushed to by a user
without write access"). The list of codes is not documented. **Decision**: `manually_disabled` reads "By you" or "By <login>"; anything else is GitHub's doing, with its `reason` as it comes.

## R10 — When to read

**Decision**: a table in the core (`Schedule`): 30 s while checks run or a merge is awaited and a window is in use, else 5 minutes. After a failure 1, 2, 4 … 30 minutes, or as long as `Retry-After` or
`X-RateLimit-Reset` say.

**A push, by whoever made it**: every 15 s while a window is in use Coris looks in the repository, without network, whether the branch checked out or its remote-tracking ref changed.
If so it reads at once. Git moves that ref for a push from a terminal, from the agent and from Coris alike.

## R11 — "The same error" (US5.4)

**Decision**: for each failed check its name, the failed step, and the last 50 lines of the log with digits and hexadecimal names replaced. Two tries are the same when these are equal
for all failed checks. Without a log: name and step.

## R12 — Commits the merge did not have (US4.5, US7.12)

The merged pull request's `headRefOid` is what went in, also when it was squashed. Commits of the local branch that it does not reach are counted with git. When that commit is not in the repository, the
number is unknown: the branch counts as not merged and the dialog says why.

`git branch -d` refuses a branch that was squashed. When the pull request is merged and no commit is left over, the ticked "Delete branch" uses `-D`.

## R13 — Lines in the chat

The transcript belongs to the driver while the agent's process runs. **Decision**: one new command, `note`, puts an entry into it; without a process the entry is appended where
the chat is kept, as restored sessions are. The agent is not told.

## R14 — Conflicts, and the merge editor (US7.8)

A merge in Coris that conflicts is taken back at once (`023` FR-002), so nothing would open. **Decision**: a second way to merge that leaves the conflicts in place. "Open Merge Editor" asks first, naming
both branches and the folder; then it fetches the base, merges it and opens the first file. It is not offered while the agent works or with uncommitted changes. An unfinished merge just opens.
