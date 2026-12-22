# Data model: Agent drafts (031)

Types are named as they will be in code. "Core" means a crate without GPUI.

## Settings (`coris_settings`)

### `ChatSettings::draft_agent: Option<String>`

The key is `chat.draft_agent`. It is user only and is added to `USER_ONLY`.

- `None` (absent or `null`) means the default: the first installed chat agent (R9).
- `Some(id)` names an agent of the registry. It is not checked when written; a missing agent is
  reported when a draft is asked for.

### `GitSettings::pull_request: PullRequestSettings`

The key is `git.pull_request`. It is written only at a repository folder's scope (R8).

| Field | Type | `None` means |
|---|---|---|
| `provider` | `Option<PullRequestProvider>` (`GitHub`, `GitLab`; serde `"github"`, `"gitlab"`) | guessed from the destination remote's host |
| `source` | `Option<String>` | the repository's default remote |
| `destination` | `Option<String>` | the same as `source` |
| `destination_branch` | `Option<String>` | the base order of US2.3 |

## Git reads (`coris_git`, plain structs, no `git2` types)

### `CommitDraftSource`

- `patch: String`: cut at the limit; ends in "[diff cut here]" when cut.
- `cut: bool`
- `paths: Vec<String>`: every changed path, including the ones past the cut.
- `staged: bool`: `true` when built from staged changes only.
- `subjects: Vec<String>`: up to 20 recent subjects of the current branch, newest first.

Count shown in the UI: `paths.len()`. The line reads "from <n> staged files" or "from <n>
changed files".

### `PullRequestSource`

- `head: String`, `base: String`
- `commits: Vec<(String, String)>`: each commit's summary and body, oldest first, at most 100.
- `more: usize`: commits past the cap.
- `patch`, `cut`, `paths`: as for `CommitDraftSource`, head against the merge base.
- `template: Option<String>`: the pull request template, capped at 4,000 bytes.

When `commits` is empty and `more == 0`, the head has nothing the base lacks.

### `CompareRequest` → `compare_url`

- `provider: Forge` (`GitHub`, `GitLab`; mapped from the setting in `coris_ui`)
- `source_url`, `destination_url`: the remotes' fetch URLs.
- `head`, `base`, `title`, `body`

It returns `CompareUrl { url: String, body_in_url: bool }`, or an error for a local or unparsable
remote: "<remote> is not on GitHub or GitLab".

### `Pushed`

`Pushed` is `Pushed` or `UpToDate` (the remote branch equals or contains the local one). Errors are `GitError::Command` carrying git's output.

## Drafts (`coris_agent::drafts`)

### `DraftKind`

`DraftKind` is `Commit` or `PullRequest`.

### `DraftAgentError`

`NotInstalled(String /* name or id */)` or `NoAgent`. Its `Display` gives the user-facing
reason.

### `CommitDraft`

This is the state of one commit box's draft. `GitPanel` holds one per repository block, as an
`Option`.

| Field | Meaning |
|---|---|
| `agent: String` | display name, for "Drafted by <agent>" |
| `before: String` | the box's text before the draft (for Undo, US1.6) |
| `text: String` | the text last put in the box by the draft |
| `count: usize`, `staged: bool` | for the "from <n> … files" line |
| `state: DraftState` | see below |

`DraftState` is one of `Running`, `Done`, `Stopped` or `Failed(String)`.

Transitions. `text` always holds what the box was last set to by the draft, so the change event
that the UI's own `set_value` raises compares equal and is not taken for a user edit:

| From | Event | To | Box text |
|---|---|---|---|
| — | `start(before, …)` sets `text = before` | Running | unchanged until text arrives |
| Running | `stream(raw)` sets `text = streaming(raw)` before returning it | Running | `streaming(raw)` (returned for the UI to set) |
| Running | `finish(raw)` with a non-empty `clean_commit(raw)` | Done | the cleaned message |
| Running | `finish(raw)` that cleans to empty, or `fail(reason)` | Failed(reason) | `before` (US1.8) |
| Running | `stop()` (Stop) | Stopped | unchanged (text so far, US1.5) |
| Running | `user_edit(value)` where value ≠ `text` | Stopped | the user's value |
| Done or Stopped | `undo()` | (draft removed) | `before` |
| Done, Stopped or Failed | `again()` | Running | unchanged; `before` keeps the original pre-draft text |
| any | committed, or box cleared (`value.trim().is_empty()`) | (draft removed) | — (US1.9) |

The line under the box is "Drafted by <agent> from <n> staged files" (or "changed files") with
"Undo · Again" in Done and Stopped. In Failed it shows the reason with "Again".

### `PullRequestForm`

This is the dialog's rule state. It lives in the UI's dialog entity.

- `head: String`, `base: String`, `bases: Vec<String>`
- `title_edited: bool`, `body_edited: bool`: set by a user edit and not by streamed text.
- `draft: Option<DraftState>`
- `ahead: Option<bool>`: `None` while the source is read.

Rules:

- `change_base(b)` returns whether to draft again: true when neither field has been edited
  (US2.6).
- `can_create()` requires a non-empty title, `ahead == Some(true)` and no push running.
- A draft streams into both fields through `split_pull_request(streaming(raw))`, but only while
  the field has not been edited. A user edit stops the draft for that field only. The draft
  keeps filling the other field.

### Free functions

- `commit_prompt(&CommitDraftSource) -> String`
- `pull_request_prompt(&PullRequestSource) -> String`
- `streaming(&str) -> String`
- `clean_commit(&str) -> String`
- `split_pull_request(&str) -> (String, String)`
- `draft_agent(&Registry, Option<&str>) -> Result<AgentId, DraftAgentError>`
- `initial_base(setting, worktree_base, remote_default) -> String`
- `pull_request_target(&Head, has_remote: bool) -> Result<String, &'static str>`

## Driver (`coris_agent`)

- `AgentProcess::open_draft(session, workdir)` opens a session that is read only, has
  suggestions off and gets the side mode before its prompt (R1).
- `Policy::deny_all()`: every action at Deny.
- `READ_ONLY_REASON` becomes "Refused: this session is read only".

## Session plumbing (`coris_ui::AgentSessions`)

### `DraftRun`

`DraftRun` sits beside `Resolver`:

- `tag: DraftTag`, where `DraftTag` is `Commit(PathBuf /* repo root */)` or `PullRequest(u64)`
  (a dialog id).
- `process` (an `AgentId`), `session: SessionId`, `agent_session: Option<String>`
- `text: String`: the agent text so far.

### Events

- `AgentSessionsEvent::DraftText { tag, text }`: emitted on each conversation batch that grows
  the text.
- `AgentSessionsEvent::DraftEnded { tag, outcome: Result<String, String> }`: emitted on
  `TurnEnded`, process failure or stop. The session is then closed through `close_side` and its
  agent session id is added to `hidden_forks`.

A draft session never enters `sessions`, `side`, alerts, title-bar counts or saved state. Its
`SessionId`s are in `drafts` only, and `on_session_event` routes them first, as it does for
resolvers.
