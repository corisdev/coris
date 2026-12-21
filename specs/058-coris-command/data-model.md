# Data model: The coris command

All types are in `coris_workspace::command` unless said otherwise.

## `Invocation` (from the arguments)

`Help` | `Version` | `Open(OpenRequest)` | usage error (text, exit 2).

| Field of `OpenRequest` | Type | Rule |
|---|---|---|
| `targets` | list of `Target` | Absolute, existing. Empty: come to the front. |
| `window` | `Auto`, `New`, `Reuse`, `Add` | At most one of `-n`, `-r`, `-a`. `Add` takes exactly one folder. |
| `diff` | bool | Exactly two files; excludes `-n -r -a`. |
| `wait` | bool | At least one file, or `diff`. |
| `origin` | optional `Origin` | From `CORIS_WINDOW` and `CORIS_AGENT`. |

- `Target`: `Folder(path)`, `WorkspaceFile(path)` or
  `File { path, line: Option<u32>, column: Option<u32> }`, both counted from 1.
- `Origin`: `{ process: u32, window: u64, agent: bool }`. Used only if `process`
  is the Coris that receives it. `agent` is true only for a command run by an
  agent: terminals and a newly started app never inherit it (research R10).
- More than one `WorkspaceFile`, or one with folders: a usage error.

## `WindowInfo` (given by the UI, last active first)

`{ id, workspace: Option<WorkspaceKey>, roots: Vec<PathBuf>, welcome: bool }`

## `route(request, windows) -> Vec<Step>`

`Step`: `Front(window)`, `Replace(window, folders)`, `OpenIn(welcome window, folders)`,
`OpenNew(folders)`, `Add(window, folder)`, `File(window, file)`, `Diff(window, a, b)`.
`folders` is one folder, one workspace file, or several folders. A step may name
the window the step before it opened.

"Its window" is `origin`'s when there is one, else the last active.

| Request | Steps |
|---|---|
| nothing | front of the last active window; a welcome window when none (macOS with no window open; a Coris that is starting has opened its windows already, research R2) |
| a folder or workspace file shown by a window | `Front` of it, whatever `-n` or `-r` says |
| … not shown, `Auto` | `OpenIn` when the last active window is on the welcome screen, else `OpenNew` |
| … not shown, `New` | `OpenNew` |
| … not shown, `Reuse` | `Replace` in its window; `OpenNew` when none |
| several folders, one of them shown | `Front` of that window, `Add` for each other folder |
| several folders, none shown | as one folder, with all of them |
| `Add` | `Add` in its window; when none shows a workspace, as `Auto` |
| a file, no folder given | `File` in: its window when the command came from Coris; else the first window that contains it; else the first with a workspace; else its folder as `Auto`, then `File` |
| a file with folders | `File` in the folders' window |
| `diff` | `Diff` in its window with a workspace, else the folder of `a` as `Auto`, then `Diff` |

"Shown" compares `WorkspaceKey`s, which resolve links. A window contains a file
when one of its roots does.

## `LinkState`

| State | Condition | Row | Actions |
|---|---|---|---|
| `Installed` | Coris's link, target is this program | Installed at … | Uninstall |
| `ByInstaller` | the script's link, or the package marker beside this program | Installed by the installer · … | none |
| `NotInstalled` | nothing at Coris's place, and no script's link | Open folders from a terminal with coris . | Install |
| `OtherCopy(target)` | a link to another Coris that exists | Points to another copy · … | Install (asks: Replace) |
| `TargetGone(target)` | a link to a Coris that does not exist | Points to a copy that is gone · … | Install (no question) |
| `SomethingElse` | a file, a folder, or a link to no Coris | Something else is at … | Install (fails, naming the path) |

- Coris's place: `/usr/local/bin/coris` on macOS, `~/.local/bin/coris` on Linux.
- macOS, both links there: the one whose folder is first on the login `PATH`.
- Whether this copy may be installed: `Refusal::{SourceBuild, DiskImage, Translocated}`
  or none.

## Persisted

`command_link_notice (id INTEGER PRIMARY KEY CHECK (id = 0), target TEXT NOT NULL)`
in `state.sqlite3`, schema version 8 → 9. The link target last shown as gone.

Files in `<user data folder>/run/` (mode 0700): `lock`, `coris.sock`.
Neither holds data.

## In memory (`coris_ui`)

- `Waiting` (global): connection → open tabs, and the name on the bar. A tab is
  `{ window, File(DocId) | Diff(DiffId) }`; closing its window closes it. An entry
  ends when its last tab closes (answer `done`), when the command goes away
  (bars removed) or when Coris quits (answer `done`).
- `Windows`: gains the order of activation, and whether a quit is being asked.
  The latter is set when the quit flow starts and cleared on every way out that
  does not quit (research R5); the held requests are handled then.
