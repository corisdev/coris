# Contract: files and storage

## Workspace file (`*.coris-workspace`, JSON)

As in `docs/ARCHITECTURE.md`:

```json
{
  "folders": [{ "path": "api" }, { "path": "/srv/web", "name": "Web" }],
  "settings": { "files": { "hide_ignored": false } }
}
```

- `folders[].path`: relative to the file's directory, or absolute. Saved relative when the folder
  is under that directory.
- `folders[].name`: optional display name.
- `settings`: the workspace layer, same keys as the TOML files. Unknown top-level keys are kept
  on save.

## Settings files (TOML)

| Layer | File |
|---|---|
| User | `$XDG_CONFIG_HOME/coris/settings.toml`, default `~/.config/coris/settings.toml` (macOS too) |
| Workspace | `settings` key of the workspace file |
| Folder | `<folder>/.coris/settings.toml` |

Keys added by this feature:

```toml
[files]
hide_ignored = true      # any layer

[startup]
open = "last"            # "last" | "welcome"; user only
```

## State database

`<user data>/state.sqlite3`, where user data is `$XDG_DATA_HOME/coris` or
`~/.local/share/coris` on Linux and `~/Library/Application Support/Coris` on macOS.
`PRAGMA user_version = 1`.

```sql
CREATE TABLE recent (
  key          TEXT PRIMARY KEY,   -- WorkspaceKey: 'file:<canonical path>' or 'folder:<canonical path>'
  path         TEXT NOT NULL,
  name         TEXT NOT NULL,
  folder_count INTEGER NOT NULL,
  opened_at    INTEGER NOT NULL    -- Unix seconds
);

CREATE TABLE layout (
  key  TEXT PRIMARY KEY,           -- WorkspaceKey
  json TEXT NOT NULL               -- data-model.md Layout
);

CREATE TABLE trusted_folder (
  path TEXT PRIMARY KEY            -- canonical path
);
```

Rules: `recent` keeps the 20 newest rows. Paths are stored as UTF-8; a path that is not valid
UTF-8 is not stored in `recent` or `layout` (the workspace still opens). A database with a higher
`user_version` is opened read-only.
