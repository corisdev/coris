# Data Model: Settings, General page

## Settings keys (`coris_settings`)

The keys the page reads and writes. Existing keys are unchanged; the new ones are research R2.

| Row | Key | Type | Default | Layering | Status |
|---|---|---|---|---|---|
| When Coris starts | `startup.open` | `StartupOpen` (`last` \| `welcome`) | `last` | user only | exists |
| Restore sessions | `startup.restore_sessions` | bool | `true` | user only | **new** |
| Confirm before quitting | `startup.confirm_quit` | bool | `true` | user only | **new** (`036` FR-007a) |
| Auto save | `editor.auto_save` | `AutoSave` (`off` \| `after_delay` \| `on_focus_change`) | `off` | layered | exists |
| Hide ignored files | `files.hide_ignored` | bool | `false` | layered | exists |
| Use ignore files in search | `search.use_ignore_files` | bool | `true` | layered | added 2026-12-24 |
| Confirm before closing unsaved tabs | `editor.confirm_close_unsaved` | bool | `true` | layered | exists |
| Play a sound | `notifications.sound` | bool | `false` | user only | **new** |
| Default agent | `sessions.default_agent` | string (registry id) | `claude-code` | layered | exists |
| Run in | `sessions.run_in` | `RunIn` (`worktree` \| `folder`) | `worktree` | layered | exists |
| Worktree location | `sessions.worktree_location` | string, `~` expanded | `~/.coris/worktrees` | layered | exists |
| Branch prefix | `sessions.branch_prefix` | string, may be empty | `agent/` | layered | exists |
| Remove worktree after merge | `sessions.remove_after_merge` | bool | `true` | layered | **new** |
| Update channel | `updates.channel` | `UpdateChannel` (`stable` \| `preview`) | `stable` | user only | **new** |

- **`USER_ONLY`** becomes `["startup", "terminal", "agents", "notifications", "updates"]`.
- **Validation**:
  - an unknown enum value makes the layer fail to deserialize, and `resolve` drops that layer, which is the existing rule;
  - `branch_prefix` may be empty (spec edge case);
  - `worktree_location` is not checked when written (spec edge case: the problem is reported when a session starts).

The new structs:

```text
StartupSettings  { open: StartupOpen, restore_sessions: bool, confirm_quit: bool }
SessionSettings  { default_agent, run_in, worktree_location, branch_prefix, remove_after_merge: bool }
NotificationSettings { sound: bool }
UpdateSettings   { channel: UpdateChannel }
Settings         { …, notifications: NotificationSettings, updates: UpdateSettings }
```

## `SettingsStore` additions (`coris_settings`, R3)

| Function | Returns | Rule |
|---|---|---|
| `resolve_at(scope)` | `Settings` | User: the user layer and the defaults. Workspace: user and workspace. Project(root): user, workspace and that project. User-only keys are taken from the user layer only, as in `resolve`. |
| `origin(scope, key)` | `Option<SettingsScope>` | The most specific layer at or below `scope` whose table holds the dotted `key`. A user-only key looks at User only. `None` when no layer sets it. |
| `remove(scope, key)` | `Result<PathBuf, SettingsError>` | Deletes `key` from the layer's file and keeps the rest of the text. An object left empty stays. A missing key or file is a no-op that returns the path. Errors are those of `write`, `UserOnly` included. Reloads the layer and sets `last_written`. |
| `file(scope)` | `Option<&Path>` | The layer's file. `None` for a workspace without a file and for an unknown project. |

## Update check (`coris_workspace::updates`, R8)

```text
UpdateChannel   Stable | Preview                       (from coris_settings)
Release         { version: semver::Version, url: String }
UpdateError     Parse(String)
newest(json: &str, current: &str, channel) -> Result<Option<Release>, UpdateError>
```

- The input is the JSON array of GitHub's `GET /repos/{owner}/{repo}/releases`.
- Fields read: `tag_name`, `draft`, `prerelease`, `html_url`. Others are ignored.
- A tag that is not semver after stripping one leading `v` is skipped.
- The result is the greatest version above `current`, or `None` when there is none.
- `semver` stays inside this module's implementation. `Release.version` is exposed as a `String` so `semver` does not reach `coris_ui`'s API.

The view's state for the check (`coris_ui`):

```text
UpdateCheck  NotChecked | Checking | Available { version, url } | UpToDate | Failed(String)
```

The state is kept for the run only and is never saved.

## Notifications (`coris_agent`, R9)

```text
NoticeKind   Approval | Finished | Failed
notice_for(prev: &SessionState, next: &SessionState, on_screen: bool, window_active: bool) -> Option<NoticeKind>
```

| prev → next | Condition | Result |
|---|---|---|
| any but `NeedsApproval` → `NeedsApproval` | `!on_screen` | `Approval` |
| a live turn (`Running`, `NeedsApproval`) → `Idle` or `Done` (a turn ends) | `!window_active` | `Finished` |
| any but `Failed` → `Failed` | `!window_active` | `Failed` |
| anything else | | `None` |

The text is built in `coris_ui` from `agent_name` and the folder's file name only.

## Worktree sweep (`coris_git`, `coris_agent`, R10)

```text
Repository::is_merged(branch: &str, into: &str) -> Result<bool, GitError>
worktrees_to_check(sessions: &[SessionInfo]) -> Vec<WorktreeCandidate>
WorktreeCandidate { id: SessionId, folder: PathBuf, project: PathBuf, worktree: PathBuf, branch: String, base: String }
```

- **`is_merged`**:
  - true when both refs resolve, `tip(branch) != tip(into)`, and `tip(into)` descends from `tip(branch)`;
  - a missing ref gives `Ok(false)`;
  - `into` may be a local branch or a remote-tracking name such as `origin/main`, as `base` is stored.
- **A candidate** is a session with `SessionWorkdir::Worktree` whose state is not `Starting`, `Running` or `NeedsApproval`, and whose worktree directory exists.

The sweep has two states, Idle and Running. When a trigger arrives while it is Running, nothing more is done (R10).

## Page state (`coris_ui`)

```text
GeneralScope  User | Workspace | Folder(PathBuf)       Shell.general_scope, default User
GeneralPage   { prefix: Entity<InputState>, location: Entity<InputState>, update: UpdateCheck }
```

- `GeneralScope` maps to `coris_settings::Scope` (`Folder(root)` → `Project(&root)`).
- When the selected folder leaves the workspace, the scope resets to `User`.
- Moving to another scope reloads the inputs from `resolve_at`.
