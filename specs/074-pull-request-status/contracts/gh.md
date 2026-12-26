# Contract: `gh`

What Coris runs, and all it runs. Environment, folder and time limit: research R2.

| When | Command | Standard input |
|---|---|---|
| Once, before the first log | `gh --version` | |
| Finding (R4) | `gh api -i --hostname <host> graphql --input -` | `Find`: for each branch the pull requests of its repository and of the parent |
| Reading (R4) | the same | `Read`: at most 5 pull requests; `viewer { login }` |
| Show comments | the same | `Threads`: threads with replies, reviews with text, comments of the whole |
| Add to message, a try | `gh api --hostname <host> repos/<o>/<r>/actions/jobs/<id>` and `…/logs` | |
| The dialog of User Story 7 | the first form | `enablePullRequestAutoMerge`, `mergePullRequest` or `enqueuePullRequest`, each with `expectedHeadOid` |
| The switch turned off | the same | `disablePullRequestAutoMerge` |

A test holds the whole list: the crate has no other text that begins with `mutation`, and no other argument for `gh`.

## Reading the answer

| `gh` ends with | Means |
|---|---|
| a body with `data` | read it; what is `null` with an error is not there for this login |
| 4 | `NotSignedIn` |
| an error `RATE_LIMITED`, or status 403 or 429 with `Retry-After` or `X-RateLimit-Remaining: 0` | `Limit`, until the time given, else as a failure |
| no status line | `Offline` when standard error speaks of the connection, else `Failed` with its first line |
| does not end in 20 s | killed, `Failed("gh did not answer")` |

For a change, no answer is not a failure: the next read says what happened, and nothing is sent again (FR-019).

Nothing of a request or an answer is logged. An unknown word of GitHub's never fails a read: `data-model.md` says what it counts as.
