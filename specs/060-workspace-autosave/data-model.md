# Data model: Workspace autosave

No new table, no schema version change. One new field on `Workspace`, one new folder in the user data directory.

## Workspace (`coris_workspace::Workspace`)

| Field | Change | Meaning |
|---|---|---|
| `file: Option<PathBuf>` | unchanged | The workspace file; for an Untitled workspace, its file under `<user data>/workspaces/`. |
| `projects` | unchanged | Folders, in order. |
| `settings` | unchanged | Copy read at open; not the source of truth for writes (research R1). |
| `untitled: bool` | **new** | The file is one Coris created for an unsaved multi-folder workspace (research R2). |

`name()`: "Untitled" when `untitled`; else as today (file stem, first folder, "Untitled").
`key()`: unchanged; an Untitled workspace has `file:<path>`.

### States and transitions

| From | Event | To | Effects |
|---|---|---|---|
| Folder alone, or no folders | an add makes it 2 or more folders | Untitled | write the Untitled file, copy the state rows |
| Untitled | add or remove a folder | Untitled (even at 1 or 0 folders) | `write_folders` |
| Untitled | Save As | Saved | write the chosen file, copy then forget the state, delete the Untitled file |
| Untitled | close or replace, Don't save | gone | forget the state, delete the Untitled file |
| Untitled | close or replace, Cancel | Untitled | none |
| Untitled | Quit or crash | Untitled | reopened at the next start without a path |
| Saved | add or remove a folder | Saved | `write_folders` |

`is_unsaved()`: `untitled`, or no file and 2 or more folders (the Untitled file could not be written).

## Untitled file

- Path: `<user data>/workspaces/<unix millis>[-<n>].coris-workspace`.
- Content: the normal workspace file (`folders` with absolute paths, `settings`, unknown keys).
- Deleted only by Don't save and by Save As from it (spec Assumptions).

## State rows (`StateStore`, unchanged schema)

| Table | On becoming Untitled | On Save As from Untitled | On Don't save |
|---|---|---|---|
| `layout` | copied; the folder keeps its own | copied, old deleted | deleted |
| `agent_session` | copied; the folder keeps its own | copied, old deleted | deleted |
| `palette_recent` | copied; the folder keeps its own | copied, old deleted | deleted |
| `recent` | none added; the folder's row stays | row added for the file | none to delete |
| `open_window` | written as today | written as today | a row left behind names a missing file and is skipped at start |
