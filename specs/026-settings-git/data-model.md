# Data Model: Git settings page

## Settings keys (`coris_settings`, research R2)

| Row | Key | Type | Default | Layering |
|---|---|---|---|---|
| Initial branches | `git.graph.branches` | `GraphBranches` (`all` \| `current_and_main` \| `current`) | `all` | layered |
| Show stashes | `git.graph.show_stashes` | bool | `true` | layered |
| Show tags | `git.graph.show_tags` | bool | `true` | layered |
| Include reflog-only commits | `git.graph.include_reflog_commits` | bool | `false` | layered |
| First parent only | `git.graph.first_parent_only` | bool | `false` | layered |

```text
GraphBranches  { All (default), CurrentAndMain, Current }      // serde snake_case
GraphSettings  { branches, show_stashes, show_tags, include_reflog_commits, first_parent_only }
GitSettings    { graph: GraphSettings }
Settings       { …, git: GitSettings }
```

- `USER_ONLY` is unchanged.
- **Validation**: an unknown `branches` value makes the layer fail to deserialize and `resolve` drops it (existing rule).
- Dot, origin and Reset use `SettingsStore::origin`, `write` and `remove` from `014`; no store change.

## Graph options (`coris_git`, R3, R4)

```text
GraphOptions {
    filter: Vec<String>,   // was Option<String>; empty = every branch. Names: local, remote, or "HEAD"
    remotes: bool,
    stashes: bool,
    tags: bool,
    reflog: bool,          // new: also walk HEAD's reflog ids (only when filter is empty)
    first_parent: bool,    // new: simplify_first_parent; rows keep their first parent only
}
```

Default: `filter` empty, `remotes`, `stashes`, `tags` true, `reflog`, `first_parent` false.

The UI maps settings to options (`coris_ui`, R3, R5):

| Setting | Option | When |
|---|---|---|
| `branches` | `filter` | the repository opens in the graph |
| `show_stashes` | `stashes` | open and every settings change (reload if different) |
| `show_tags` | `tags` | same |
| `include_reflog_commits` | `reflog` | same |
| `first_parent_only` | `first_parent` | same |

`branches` → `filter`: `All` → `[]`; `Current` → `[current branch]` or `["HEAD"]` when detached; `CurrentAndMain` → `[current, default_branch]`, deduplicated, `default_branch` omitted when `None`.

## Repository identity (`coris_git`, R7)

```text
IdentityField  { Name, Email }                 // user.name, user.email
IdentityValue  { value: Option<String>, local: bool }
Identity       { name: IdentityValue, email: IdentityValue }
```

| Method on `Repository` | Through | Result |
|---|---|---|
| `identity() -> Result<Identity, GitError>` | `git2` config snapshot; `local` when the entry's level is `Local` or `Worktree` | values Git would use |
| `set_identity(field, Option<&str>) -> Result<(), GitError>` | `git config user.<f> <v>` / `git config --unset user.<f>` (exit 5 = already unset → `Ok`) | — |

## Remotes (`coris_git`, R8)

```text
RemoteInfo { name: String, fetch_url: String, push_url: Option<String>, default: bool }
RemoteEdit { name: String, fetch_url: String, push_url: Option<String> }
fn mask_url(url: &str) -> String   // "scheme://user:secret@host…" → "scheme://user:•••@host…"; others unchanged
```

| Method on `Repository` | Through |
|---|---|
| `remotes() -> Result<Vec<RemoteInfo>, GitError>` | `git2::Repository::remotes`, `find_remote`, `url`, `pushurl`; `default` from the current branch's upstream remote, else `origin` |
| `add_remote(&RemoteEdit)` | `git remote add`, then `git remote set-url --push` when `push_url` is `Some` |
| `edit_remote(old: &str, &RemoteEdit)` | `git remote rename`; `git remote set-url`; `git remote set-url --push` or `git config --unset-all remote.<n>.pushurl` — each only when changed |
| `remove_remote(name)` | `git remote remove` |
| `fetch_remote(name)` | `git fetch <name>` |
| `prune_remote(name)` | `git remote prune <name>` |

- New trait methods default to `Err(GitError::Unsupported)`, so the test doubles in `coris_ui` need no change; `GitRepository` implements them all.
- `RemoteInfo` and `Identity` are plain types; no `git2` type leaves the crate (constitution V).
- **Validation**: name and fetch URL not blank (checked in the dialog); everything else is git's to refuse, and its stderr becomes `GitError::Command`.

**Notes** shown beside a remote: `default` → "default"; `push_url == Some("no_push")` → "read only"; both can apply ("default · read only").

## Page state (`coris_ui`, R6, R11)

```text
GeneralScope (existing, shared by General and Git)  { User, Workspace, Folder(PathBuf) }

GitPage {
    root: Option<PathBuf>,         // the repository folder shown: the scope's folder, or the first repository folder at User/Workspace
    repo: RepoState,               // Reading | NotARepository | Loaded { identity, remotes } | Failed(String)
    busy: HashSet<(String, RemoteOp)>, // running Fetch / Prune per remote
    branches_menu: bool,           // Initial branches menu open
    name_field, email_field: Option<Entity<InputState>>,
}
RemoteOp { Fetch, Prune }
```

**Transitions**:

- Page shown, scope changed, or a write finished → `Reading` (only on first read; later reads keep the old data until the new arrives) → `Loaded` or `Failed`.
- Scope is a folder with no `RepoBlock` → `NotARepository`; no read.
- Remote write or identity write → run on the background executor → re-read → graph reload if it shows `root`.

`SettingsSection` gains `Git` (after `Permissions`). `ALL` is `[General, Agents, Permissions, Git, Appearance, Keymap]`.
