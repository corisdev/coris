# Data model: Welcome screen

No new storage. Recent workspaces stay in the SQLite state database (`StateStore`), agents in the
`027` registry. Below: what is read, and the small new types.

## Existing, read only

### `RecentWorkspace` (`coris_workspace::state`)

| Field | Use here |
|---|---|
| `key: WorkspaceKey` | row identity (`welcome-recent-<index>` in the UI) |
| `path: PathBuf` | the workspace file or the folder; what a click opens; shown with `~` |
| `name: String` | row title |
| `folder_count: u32` | "· 1 folder" / "· N folders" |
| `opened_at: i64` | order only (newest first, from `StateStore::recent`) |

### `AgentEntry` (`coris_agent::registry`)

| Field | Use here |
|---|---|
| `definition.id` | guide lookup, row identity |
| `definition.name` | row name (110 wide) |
| `definition.cli` / `definition.acp` | the command shown: `cli.program`, else `acp.program` |
| `is_found()` | "Found" in `success` / "Not found" in `muted` |

## New

### `coris_git` (core)

- `fn repo_name_from_url(url: &str) -> Option<String>`: folder name for a clone (R6). Rules:
  trim; reject blank or a leading `-`; take the text after the last `/` (or after `:` for
  `user@host:path`), drop a trailing `/` and `.git`; reject empty, `.`, `..`.
- `fn clone_repository(git: &Path, url: &str, dest: &Path) -> Result<(), GitError>`: R6.
- `GitError::DestinationExists(PathBuf)`: "<dest> already exists and is not empty"; nothing ran.

### `coris_agent` (core)

- `fn install_guide(id: &str) -> Option<&'static str>`: Markdown for `claude-code` and `codex`
  (`crates/coris_agent/guides/<id>.md`), `None` otherwise.

### `coris_ui::welcome` (view state)

```text
WelcomeRecent  { path: PathBuf, name: SharedString, detail: SharedString /* "~/code/x · 3 folders" */, running: u32 }
WelcomeAgent   { id: String, name: SharedString, command: SharedString, found: bool, guide: bool }
Welcome        { guide: Option<String> /* agent id whose guide is shown */, cloning: Option<SharedString> /* repo name */ }
```

`WelcomeRecent` and `WelcomeAgent` are built each render from the state store and the registry (or
from `sample.rs` in tests and the visual check); `Welcome` lives on the `Shell`.

### Palette

- `Palette.clone_mode: bool` beside `recent_mode`; R6.

## State transitions

```text
Welcome screen ──Open folder / Open workspace file / recent row / clone done──▶ Main window
     │  ▲                                                     (open_workspace; welcome condition false)
     │  └── Back ───────────── Install guide page
     ├── Install guide ──────▶ Install guide page (guide = Some(id))
     ├── Clone repository ──▶ palette (clone_mode) ──Enter──▶ folder dialog ──chosen──▶ cloning
     │                                    └─Esc──▶ Welcome          └─cancel─▶ Welcome   ├─ok─▶ Main window
     │                                                                                   └─error─▶ failure dialog, Welcome
     └── Settings (⌘,) ──────▶ Settings screen ──close──▶ Welcome
Start: startup.open = Last and the last workspace opens ─▶ Main window; otherwise ─▶ Welcome
```
