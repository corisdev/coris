# Data model: Multiple windows

## Persisted (`coris_workspace`, `state.sqlite3`)

### `OpenWindow` (new, table `open_window`, schema version 4)

| Field | Type | Rule |
|---|---|---|
| `position` | integer, primary key | Opening order, 0 first. |
| `key` | `WorkspaceKey` | The workspace's identity (folder or workspace file). Unique in the list (FR-004). |
| `path` | path | What `open_path` reopens: the workspace file, or the folder. |
| `focused` | bool | The window focused last; at most one row is `true`. |

- Written only by `StateStore::save_open_windows(&[OpenWindow])`, which replaces every row in one
  transaction: when Quit is confirmed, and when the last window is about to close (research R6).
- Read by `StateStore::open_windows()` at start when "When Coris starts" is "Reopen last
  workspace".
- Welcome windows are never written. No credentials, no settings values (FR-014).
- A database from before version 4 gains the empty table on open (existing
  `CREATE TABLE IF NOT EXISTS` schema); an empty table falls back to the most recent workspace.

Unchanged: `recent`, `layout`, `trusted_folder`, `agent_session` stay keyed by `WorkspaceKey`;
FR-004 (one window per workspace) is what keeps two windows from writing the same rows.

## In memory (`coris_ui`, app globals)

### `AppState` (GPUI global, new)

| Field | Meaning |
|---|---|
| `state: Rc<StateStore>` | The one connection every window uses (R4). |
| `agents_dir: PathBuf` | Where adapters are installed, as `Boot.agents_dir` today. |
| `notices: Vec<String>` | Start-up problems (state database unreadable), shown by the first window. |

### `Windows` (GPUI global, new)

Ordered list of `(WindowHandle<Root>, WeakEntity<Shell>)`, in opening order.

- Added by `open_main_window`; removed by `App::on_window_closed`.
- `showing(&WorkspaceKey) -> Option<WindowHandle<Root>>`: the window whose `Shell` shows that
  workspace (FR-004).
- `open_windows(cx) -> Vec<OpenWindow>`: the rows to save (welcome windows skipped, the active
  window marked `focused`).

### `AgentQuota` (GPUI global, moved from `AgentSessions.quota`)

`BTreeMap<agent id, (Vec<QuotaPool>, u64 unix ms)>`: the last snapshot reported by any window's
process (R7).

### `MenusSent` (GPUI global, moved from `Shell.menus_sent`)

The last `MenuState` handed to `set_menus`, so a window that becomes active resends when its state
differs (R8).

## Per window (unchanged ownership)

`Shell` keeps its workspace, `SettingsStore` (with that workspace's layers), editors, groups,
terminals, `AgentSessions` (sessions and processes), file watcher and layout. `Shell.state`
becomes `Rc<StateStore>` from `AppState`.

## State transitions

```text
Window:  Welcome ──open workspace (not shown elsewhere)──▶ Workspace(key)
         Welcome/Workspace ──open workspace shown in window W──▶ unchanged; W activated
         any ──Close Window, confirmed──▶ closed (if last: save_open_windows([it]))
App:     running(windows ≥ 1) ──Quit, confirmed──▶ save_open_windows(all) ──▶ quit
         running(windows = 0, macOS) ──Dock / New Window──▶ running(1 welcome window)
         running(windows = 0, macOS) ──Open Folder… / Recent──▶ running(1 window with it)
         running(windows = 0, macOS) ──Quit──▶ quit (nothing written)
```
