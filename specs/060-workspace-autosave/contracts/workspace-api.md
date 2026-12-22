# Contract: core API added for 060

Behavior every implementation must keep; each row has a unit test.

## `coris_workspace::Workspace`

| Call | Given | Then |
|---|---|---|
| `write_folders()` | `file` is `None` | `Ok(())`, nothing written |
| `write_folders()` | file on disk `{folders, settings:{a:1}, x:2}`, projects changed | file has the new `folders`; `settings` and `x` as on disk |
| `write_folders()` | file on disk does not parse | `Err(Parse { .. })`; file byte for byte as it was |
| `write_folders()` | file on disk is missing | written from memory |
| `write_folders()` | folder under the file's directory / elsewhere | written relative / absolute (as `save_as`) |
| `write_folders()` | file's folder read-only | `Err(Io { path, .. })`; `projects` unchanged; no temp file left |
| `make_untitled(dir)` | no file, ≥ 1 folder | `dir` created; file `dir/<millis>.coris-workspace` with absolute folders; `file` set; `untitled == true` |
| `make_untitled(dir)` | name taken | `-1`, `-2`… suffix |
| `mark_untitled(dir)` | `file` parent is `dir` / is not | `untitled` true / false |
| `name()` | `untitled` | `"Untitled"` |
| `is_unsaved()` | `untitled`, or no file and ≥ 2 folders / otherwise | true / false |
| `save_as(path)` | current file on disk has newer `settings` | new file has the on-disk `settings` |

## `coris_workspace::StateStore`

| Call | Then |
|---|---|
| `copy_workspace(old, new)` | `layout`, `agent_session`, `palette_recent` rows of `old` also under `new`; rows already under `new` replaced; `old` and other keys untouched; one transaction |
| `forget_workspace(key)` | those rows and the `recent` row of `key` deleted; other keys untouched |

## `coris_ui::startup`

| Call | Then |
|---|---|
| `open_path(path, untitled_dir)` | as today, plus `mark_untitled(untitled_dir)` on a workspace file |
| `Boot::open_all(None, ..)` | also opens every Untitled file not already among the windows, whatever `startup.open` says |
| `Boot::open_all(Some(path), ..)` | opens `path` only; Untitled files stay on disk |
| `touch_recent(state, ws)` | no row written when `ws.untitled` |
