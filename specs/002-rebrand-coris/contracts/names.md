# Contract: names

Every name that users, the file system or other developers depend on. After this feature only the
right-hand column exists.

## Seen by users

| What | Old | New |
|---|---|---|
| Binary, command line | `ade` | `coris` |
| Window title | `ADE` | `Coris` |
| Product name in prose | ADE | Coris |
| Category name in prose | Agent Development Environment | agent development environment (ADE), unchanged on purpose |

## On disk

| What | Old | New |
|---|---|---|
| Workspace file extension | `ade-workspace` | `coris-workspace` |
| User settings | `~/.config/ade/settings.toml` | `~/.config/coris/settings.toml` |
| Project settings | `<project>/.ade/settings.toml` | `<project>/.coris/settings.toml` |
| Brand assets | none | `assets/brand/*.svg` (8 files) |

## Seen by developers

| Old crate and directory | New |
|---|---|
| `ade` | `coris` |
| `ade_ui` | `coris_ui` |
| `ade_settings` | `coris_settings` |
| `ade_workspace` | `coris_workspace` |
| `ade_project` | `coris_project` |
| `ade_lsp` | `coris_lsp` |
| `ade_git` | `coris_git` |
| `ade_terminal` | `coris_terminal` |
| `ade_agent` | `coris_agent` |

Public constants whose value changes: `coris_ui::APP_NAME` (`"Coris"`),
`coris_workspace::WORKSPACE_FILE_EXTENSION` (`"coris-workspace"`).

## Writing rule

"Coris" with a capital B in sentences and headings. Lowercase `coris` only for the binary, crate
names and file names.
