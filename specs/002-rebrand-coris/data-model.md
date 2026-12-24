# Data Model: Rename the application to Coris

This feature adds no data and changes no format. Only the names under which existing data is
stored change. The authoritative list of names is [contracts/names.md](./contracts/names.md).

## Workspace file

- **Form**: JSON, unchanged: `{ "folders": [{ "path", "name"? }], "settings"? }`
- **Name**: `<name>.coris-workspace`, from `coris_workspace::WORKSPACE_FILE_EXTENSION`
- **Rule**: The extension is exactly `coris-workspace`, enforced by a unit test (research R6).
- **Old name**: `.ade-workspace` files are not recognized; no migration (spec Edge Cases).

## Settings layers

| Layer | Path | Format |
|---|---|---|
| User | `~/.config/coris/settings.toml` | TOML, unchanged |
| Workspace | `settings` key of the `*.coris-workspace` file | JSON, unchanged |
| Project | `<project>/.coris/settings.toml` | TOML, unchanged |

The precedence (user, then workspace, then project) does not change. Files under `~/.config/ade/`
or `<project>/.ade/` are ignored.

## Brand asset

- **Fields**: file name, bytes
- **Set**: the eight SVG files in `../shoal-design/coris/brand/` at commit `0a29a70`
- **Rule**: Each file in `assets/brand/` is byte-identical to its source (FR-006).
