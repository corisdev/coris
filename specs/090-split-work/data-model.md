# Data model: Split work between sessions

All in `coris_agent::split` unless said otherwise.

## Limits

| Name | Value |
|---|---|
| `MIN_PARTS`, `MAX_PARTS` | 2, 4 (`attempts::MAX_ATTEMPTS`) |
| `MAX_ANSWER` | 4,000 characters of a part's last answer in the results |
| title, reason, prompt | `MAX_NAME` 100, `MAX_REASON` 500, `MAX_TEXT` 20,000 of `089` |

## Proposed, saved with the step

`SessionCall::Split(Proposal)`

| Field | Rule |
|---|---|
| `Proposal.reason` | one line, required |
| `Proposal.parts` | any number is read; 2 to 4 are taken |
| `Proposed.title` | one line, required |
| `Proposed.prompt` | required, without the space around it |
| `Proposed.agent` | optional, the agent's id or name in any case; the lead's own when missing |

What came of it: `How::Split { started, changed }` (how many run, and the sentence on what the user changed) or `Why::NotPossible(reason)`; `Why::Closed`
for a card that stood when Coris was closed.

## The card, never saved

`Draft`: `commit`, `branch`, `uncommitted`, `mode`, `modes` (those the folder allows), `parts: Vec<DraftPart>`.
`DraftPart`: `title`, `prompt`, `branch`, `agent: PartAgent { id, name, problem }`, `removed`. The proposal is kept beside it to say what changed.

- A branch: `suggest_branch(prefix, title)`, free in the repository and among the parts.
- `can_start`: a part is left, no part left has a problem or an empty prompt.
- `changes()`: "You changed the prompt of “A”, gave “B” to Codex and removed “C”."

## The split, `SessionInfo.split` of the lead

| Field | |
|---|---|
| `at` | `SessionStep::at` of the step that proposed it |
| `commit`, `base` | where the parts start; the lead's branch |
| `mode` | of every part |
| `parts` | in order |
| `phase` | below |

`Part`: `title`, `prompt`, `agent_id`, `agent`, `branch`, `session: Option<SessionId>`, `not_started: Option<String>`,
`ended: Option<Ended>` (`Done`, `Stopped`, `Failed(reason)`), `sent` (its result went to the lead).

```text
Running ──all over──▶ Sent
   │ ──Send Results Now──▶ Sent
   ├──Stop All Parts, results taken out of the queue──▶ Stopped ──Send Results Now──▶ Sent
   └──Coris closed──▶ Closed ──Send Results Now──▶ Sent
```

Only `Running` sends by itself. `Sent` is saved in the update that hands the message over.
**Open** (no second split): not `Sent`, and a part is starting or has a session that is not archived.

## The state of a part

First that fits:

| `PartState` | When |
|---|---|
| `NotStarted(reason)` | its worktree or session could not be made |
| `Starting` | no session yet |
| `Stopped` | its session is archived or deleted |
| `NeedsUser` | its session waits for the user, or its setup failed or asks |
| `SettingUp { step, of }` | the worktree is set up |
| `Working` | a turn runs, a message is on its way, or its queue goes on |
| `Failed(reason)` | its session failed, or its last turn did |
| `Done`, `Stopped` | how its last turn ended |
| `Starting`, or `Stopped` in a split that does not run | no turn yet |

Over: `NotStarted`, `Failed`, `Done`, `Stopped`. **Due**: `Running`, a part is not sent, and every part is over.

## A part, `SessionInfo.part`

`PartOf { lead: Peer, at, number, of }`. It stays when the lead is archived: a part never leads, and names where it came from.
`SessionInfo.mode: Option<Mode>`: the strictest of it and the settings holds.

## Results, `OutgoingMessage.results`

`Results { parts: Vec<PartResult>, of, by_user, working: Vec<String>, shared: Vec<(PathBuf, Vec<String>)> }`

`PartResult`: `title`, `agent`, `session`, `outcome` (a state that is over), `branch`, `added`, `removed`, `files`, `uncommitted`, `answer`, `cut`.
Nothing else goes to the lead (FR-012). `OutgoingMessage.proposed_by: Option<Peer>` marks the prompt of a part.

## Settings

`permissions.session_split`: `"ask"` (default) or `"deny"`; `"allow"` is read as Ask and reported.
