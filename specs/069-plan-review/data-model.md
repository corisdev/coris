# Data Model: Plan review (069)

Reasons are in [research.md](./research.md). No table or schema version changes.

## PlanReview (`Entry::PlanReview`, saved as an entry)

| Field | Type | Meaning |
|---|---|---|
| `at` | `u64` | Unix milliseconds it arrived, made unique in the conversation. Comments and tabs name the plan by it. |
| `agent_id` | `Option<String>` | The agent's id for the plan sent as text. |
| `text` | `String` | The Markdown, as sent. Never blank. |
| `request` | `Option<PermissionRequest>` | Kind `Plan`; `None` for a plan only shown. |
| `answered_at` | `Option<u64>` | When the user answered. |

The state is derived:

| `request.state` | `answered_at` | State | Reads |
|---|---|---|---|
| no request | – | `Shown` | grey card |
| `Pending` | – | `Waiting` | card with buttons |
| `Decided`, allows | set | `Approved` | "Plan approved · <title>", time and choice |
| `Decided`, refuses | set | `ChangesAsked` | "Plan <n> · changes asked", time and sent comments |
| `Cancelled` | set | `ChangesAsked` | the same (the agent offered no refusal) |
| `Cancelled` | none | `NotAnswered` | "Plan not answered" |

```text
 text ──► Shown ──request, same text──► Waiting ──approve──► Approved
 request ────────────────────────────►    │ └──keep planning / changes──► ChangesAsked
                                          └──stop, end, quit, withdrawn, next request──► NotAnswered
```

An answered plan never changes. `Entry::to_saved` cancels a waiting one, so it loads as
`NotAnswered`.

**Derived, never saved**: title (first heading if the plan starts with one, without markup, else
"Plan"), number, the plan before it, parts, comparison.

**Round**: the plans with a request since the last approved one. `Shown` plans are skipped;
`NotAnswered` ones count.

## Part

| Field | Type | Meaning |
|---|---|---|
| `kind` | `Heading`, `Paragraph`, `Item`, `Code`, `Other` | |
| `range` | `Range<usize>` | Bytes in the text that was parsed; the window parses `PlanReview::body`. |
| `source` | `String` | Its Markdown, without the list marker and the indent. |
| `depth` | `u8` | List nesting, 0 outside a list. |
| `marker` | `Option<String>` | "2." or "•". |

Every character of the plan outside white space, list markers and reference definitions is in exactly
one part. Parts are in the order of the plan.

## PlanComment (`PlanComments`, in the session's head)

| Field | Type | Meaning |
|---|---|---|
| `id` | `u32` | Unique in the session. |
| `plan` | `u64` | `PlanReview::at`. |
| `part` | `usize` | Index in the plan's parts. |
| `quote` | `String` | The selected text, or the part's source. Never refreshed. |
| `text` | `String` | Trimmed, not blank. |
| `state` | `CommentState` | `Draft` or `Sent` (the type of `030`). |

Rules:

- Add, edit: only while the plan is `Waiting`. Text in an open field when it stops waiting is kept as a
  draft.
- Send: the drafts of the newest plan, unless it is `Approved` or `Shown`, ordered by part, then id; all become `Sent` together when
  Coris takes the message: in the queue or with the agent, as in `030`.
- Delete: any draft. Discard: all drafts of one plan.
- Nothing else ends a draft (FR-010). A rewind keeps the comments of the plans it removes, unseen until
  those plans are restored.

## Other changes

| Where | Change |
|---|---|
| `PermissionKind` | `+ Plan` |
| `QueuedMessage` | `+ next: bool`, default false. `restored()` and `send_failed()` clear it; the row keeps its place. |
| `Head`, `SavedSession` | `+ plan_comments`, default empty |
| `Update` | `+ PlanText { id, text }`, `+ PlanRequest { request, text }`, `+ PermissionDismissed { id }` (answered without a choice); `PlanRemoved` gains `id: String` |

`Choice` is not stored: `plan::choices` builds it from the request's options.

## Window state (not saved)

| Where | What |
|---|---|
| `SessionView` | per plan: parts, line count, comparison; whether the changes are shown |
| `Shell.plan_tabs` | id, session, plan, whether it goes on to the next plan, scroll, open comment field |
