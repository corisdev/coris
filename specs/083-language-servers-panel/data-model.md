# Data model: Language servers panel (083)

## `Settings.lsp.expanded_folders` in the workspace file

```json
{
  "folders": [{ "path": "api" }, { "path": "infra" }],
  "settings": { "lsp": { "expanded_folders": ["api"] } }
}
```

| Rule | |
|---|---|
| Value | A list of paths, each written as `folders` writes it: relative under the file's folder, else absolute |
| Order | The order of the workspace's folders |
| Empty | `[]` is written when the last folder is collapsed |
| Read | Only from the workspace layer, when the workspace opens |
| Ignored | Entries that name no workspace folder, entries that are not text, a value that is not a list |
| Written | On each fold, expand, Collapse All, Expand All; never without a workspace file |
| Save As | Rewritten for the new file's folder |

In the window: `Shell.lsp_expanded`, a set of folder roots, as today. It is what the panel
shows, also when the file could not be written.

## `LspPanel` (on `Shell`, while open)

| Field | Meaning |
|---|---|
| `query` | The search field; empty at each opening |
| `first` | The folders that were on when it opened, listed first |
| `highlight` | None, or a `Spot` |
| `row` | The highlight's row; kept while the footer is highlighted, for Shift Tab |
| `rows` | The rows last drawn, to find the nearest one |
| `scroll` | The list's scroll handle |
| `restore` | What had the focus before |
| `tick` | Redraws once a minute (R3) |

`Spot` (`LspPanel.highlight`): `FoldAll`, `Folder(root)`, `FolderToggle(root)`, `Server(key)`, `ServerButton(key, n)`,
`Install(root, package)`, `InstallAction(root, package)`, `Footer(n)`. None means the field.

Transitions: opening sets None. Typing keeps a highlight whose row is still shown, else None. A row
that disappears hands the highlight to the row before it, or the first one, else None.

## Urgency (`coris_lsp`)

| `ServerState` | `Urgency` | Dot |
|---|---|---|
| `Failed` | `Failed` | `danger` |
| `Starting`, `NotInstalled`, `Running` with progress | `Waiting` | `warning` |
| `Running` | `Running` | `success` |
| `Off`, `Stopped` | `Stopped` | `subtle` |

A folder: the maximum of its servers; `Stopped` with none.
