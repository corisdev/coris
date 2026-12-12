# Data model: Git panel

Core types are in `coris_git` (no GPUI); view state is in `coris_ui`. Names are indicative; the
contract in `contracts/repository.md` is what other code may rely on.

## Core (`coris_git`)

### RepoStatus

| Field | Type | Notes |
|---|---|---|
| `head` | `Head` | current branch or detached commit |
| `changes` | `Vec<FileChange>` | one entry per (path, staged); a file staged and modified again has two |

`dirty()` is true when `changes` is not empty (the header's trailing `*`).

### Head

`Branch { name: String, upstream: Option<String> }` or `Detached { short_id: String }` (7
characters). An unborn branch (no commit yet) is `Branch` with the configured name and no
upstream. Sync is enabled only for `Branch` with an upstream (spec FR-017).

### FileChange (exists; extended)

| Field | Type | Notes |
|---|---|---|
| `path` | `PathBuf` | relative to the repository root |
| `kind` | `ChangeKind` | `Added`, `Modified`, `Deleted`, `Renamed`, `Untracked`, `Conflicted` |
| `staged` | `bool` | index side when true, working tree side when false; always `false` for `Conflicted` |

Status letter (for the view): Added `A`, Modified `M`, Deleted `D`, Renamed `R`, Untracked `U`,
Conflicted `!`.

### Group

`Merge`, `Staged`, `Unstaged`. Rule: `Conflicted` → `Merge`; otherwise `staged` → `Staged`, else
`Unstaged`.

### CommitAction (rule, User Story 3)

| Condition, in order | Value | Label |
|---|---|---|
| any change in `Merge` | `ResolveConflictsFirst` | "Resolve conflicts first", disabled |
| `Staged` is empty | `NothingStaged` | "Commit", disabled |
| otherwise | `Commit { staged: n }` | "Commit n staged", enabled |

Commit also requires a non-empty trimmed message; with an empty message the button stays enabled
and pressing it focuses the field.

### Row (rule, User Story 1 and 4)

`rows(changes, view) -> Vec<Row>` builds the flat list drawn for one block:

- `GroupHeader { group, count }`: Merge and Staged only when their count is above 0, Changes
  always (the design's `web` block has no Staged header when nothing is staged).
- List view: `File { change, depth: 0, hint: Some(dir) }` under each header, in path order.
- Tree view: for each directory, in first-seen order, `Dir { label: "a / b", depth: 0 }` then
  `File { depth: 1, hint: None }`; files at the root come first with `depth: 0`.

`depth` is a level, not a size: the view turns 0 into `CHANGE_ROW_INSET` (34) and 1 into
`GIT_NESTED_INSET` (50) from `theme.rs` (spec FR-007), so no pixel value lives in `coris_git`.

### RefKind and RefEntry

`RefKind`: `Branch`, `Remote`, `Stash`, `Tag`.

| Field | Type | Notes |
|---|---|---|
| `kind` | `RefKind` | |
| `name` | `String` | branch name, remote name, `stash@{n}`, tag name |
| `current` | `bool` | the checked-out branch only |
| `detail` | `RefDetail` | upstream, ahead/behind and merged for branches; URL host and path for remotes (no userinfo); message for stashes; time for all where known |

The view formats `RefDetail` into the design's one line ("↑1 · 2 min ago", "origin/main · 1 hour
ago", "GitHub · owner/repo", "WIP on branch · 3 hours ago"). Remote hosts `github.com`,
`gitlab.com` and `bitbucket.org` are shown as "GitHub", "GitLab" and "Bitbucket"; any other host
is shown as it is ("git.example.com · owner/repo").

A branch is **merged** when it is not the default branch, its tip differs from the default
branch's tip, and its tip is in the default branch's history. The default branch is the one
`refs/remotes/<remote>/HEAD` points to for the branch's remote (or `origin`), else local `main`,
else `master`; with none of these, no branch is merged. Branch lines, first rule that applies:
"merged"; ahead of upstream → "↑n · age"; with an upstream → "<upstream> · age"; otherwise
"age". `age` is the time since the tip commit ("2 min ago"). These are the four lines the design
draws (`agent/axum-upgrade`, `agent/refund`, `main`, `agent/cart-test`).

### GitError (exists; extended)

`NotARepository(path)`, `Command(String)` (a `git` command that failed: its stderr and stdout,
trimmed, so a hook's message is kept), `GitMissing` (no `git` executable on `PATH`), `Git(String)`
(a `git2` read failed, message only), `Conflict` (pull stopped on conflicts; Sync did not push), `NothingToCommit`.

## View state (`coris_ui::git_panel::GitPanel`)

| Field | Type | Notes |
|---|---|---|
| `repos` | `Vec<RepoBlock>` | in workspace folder order |
| `view` | `ChangeView` | `List` or `Tree`, one for the tab (spec Assumptions); default `Tree` |
| `ref_kind` | `RefKind` | default `Branch` |
| `ref_expanded` | `HashSet<RepoId>` | default all |
| `selected` | `Option<(RepoId, PathBuf, Group)>` | the row with Open file and Discard |
| `agent_branches` | `HashSet<(RepoId, String)>` | R7 |

### RepoBlock

| Field | Type | Notes |
|---|---|---|
| `id` | `RepoId` | index in the workspace's folders |
| `name` | `String` | folder name |
| `repo` | `Arc<dyn Repository + Send + Sync>` | sample or real |
| `status` | `Option<RepoStatus>` | `None` until the first status arrives |
| `refs` | `Vec<RefEntry>` | for `ref_kind`, reloaded on tab change and Refresh |
| `expanded` | `bool` | Part A: from `sample.rs` (the design opens api and closes web); real repositories start expanded when they have changes |
| `draft` | `Option<Entity<InputState>>` | created on first expand |
| `busy` | `bool` | a git call is running for this block |
| `error` | `Option<GitError>` | last failure, shown once in the error dialog (FR-018); its output goes under Details |

### Transitions

- Stage / Unstage / Stage all → `busy` → new `status` (or `error`, status unchanged).
- Discard → destructive dialog → on confirm as above; on cancel no change.
- Any failure → error dialog; the block's rows, draft and staging stay as they were.
- Commit (enabled) → `busy` → new `status`, draft cleared; on error the draft and staging stay.
- Sync → `busy` → status and refs reloaded; `GitError::Conflict` leaves conflicted files in Merge.
- Refresh (ref panel) → refs of every block reloaded.
