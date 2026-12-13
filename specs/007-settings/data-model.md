# Data model: Settings screen

## Settings layer (`coris_settings::Layer`)

| Field | Type | Notes |
|---|---|---|
| `scope` | `SettingsScope` | user, workspace or project (unchanged) |
| `path` | `PathBuf` | user: `<config>/coris/settings.json`; project: `<folder>/.coris/settings.json`; workspace: the `.coris-workspace` file |
| `table` | `serde_json::Map<String, Value>` (was `toml::Table`) | last valid content; empty when the file is missing or empty |
| `error` | `Option<LayerError>` | last parse error with 1-based `line` and `column`; cleared by a valid read |
| `notes` | `Vec<LayerError>` | `agents` outside the user layer, or an agent entry that does not read (unchanged) |

Validation:
- The file's top level must be an object; anything else is an error at line 1, column 1.
- Comments and trailing commas are accepted in user and project files (FR-012); the workspace file is strict JSON (research R3).
- A value of the wrong type for its key drops that layer from `resolve`, as today.
- A `null` value means "not set": it is dropped at every depth when a layer is read, so the layer below (or the default) applies.
- A `settings.toml` beside the JSON file is not read.

## Settings store (`coris_settings::SettingsStore`)

| Field | Type | Notes |
|---|---|---|
| `user` | `Layer` | |
| `workspace` | `Option<Layer>` | |
| `projects` | `BTreeMap<PathBuf, Layer>` | |
| `last_written` | `Option<PathBuf>` | new: file of the last successful `write` (research R7) |

Resolution order is unchanged: user, then workspace, then the folder, per key; `USER_ONLY` keys (`startup`, `terminal`, `agents`) come from the user layer alone.

## Workspace (`coris_workspace::Workspace`)

| Field | Type | Notes |
|---|---|---|
| `settings` | `serde_json::Map<String, Value>` (was `toml::Table`) | the `settings` key of the file, kept in its order |

## Settings section (`coris_ui::settings_view::SettingsSection`)

`General | Agents | Permissions | Appearance | Keymap`, in navigation order. Held by the Shell, default `Agents`, not saved. Labels are the variant names.

## Agent row (rendered from `coris_agent::AgentEntry`)

| Column | Source | Width |
|---|---|---|
| Name | the definition's name | 100 |
| Chat command | resolved ACP program and arguments, else the configured command, else "—"; redacted (research R6) | rest, code font, ellipsis + tooltip + aria label |
| CLI command | `cli()` file name, else "—" | 60 |
| State | `is_found()`: "Found" (`success`) or "Not found" (`muted`) | fit |
| Edit | button, no effect | fit |

Row height 44.
