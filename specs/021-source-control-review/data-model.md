# Data model: Diff view, hunk staging and branches

Core types live in `coris_git` (no GPUI, no `git2` types); UI state in `coris_ui`.

## Core (`coris_git`)

### `DiffSide`

| Value | Old side | New side | Offered on hunks |
|---|---|---|---|
| `Unstaged` | index | working tree | Stage hunk, Discard hunk |
| `Staged` | HEAD (empty tree when there is no commit) | index | Unstage hunk |

Maps from `004`'s `Group`: `Unstaged` → `Unstaged`, `Staged` → `Staged`; `Merge` has no diff here (spec edge case).

### `FileDiff`

| Field | Type | Rule |
|---|---|---|
| `path` | `PathBuf` | repository-relative, the new path |
| `old_path` | `Option<PathBuf>` | set when renamed |
| `side` | `DiffSide` | |
| `status` | `ChangeKind` | `004`'s kind: Modified, Added, Deleted, Renamed, Untracked |
| `binary` | `bool` | true: `hunks` is empty, the view says the file is binary |
| `hunks` | `Vec<Hunk>` | in file order; empty when the sides are equal |
| `old_text` | `Option<String>` | full old content, for highlighting; `None` when absent or binary |
| `new_text` | `Option<String>` | full new content; same rule |
| `added`, `removed` | `usize` | line counts over all hunks (Split header) |
| `new_file`, `deleted_file` | `bool` | patch headers need the mode lines |
| `old_mode`, `new_mode` | `u32` | file modes for the patch header |

### `Hunk`

| Field | Type | Rule |
|---|---|---|
| `index` | `usize` | position in `FileDiff.hunks` |
| `old_start`, `old_lines` | `u32` | as in `@@ -old_start,old_lines` |
| `new_start`, `new_lines` | `u32` | as in `+new_start,new_lines @@` |
| `header` | `String` | the full `@@ … @@` line, with the section text git adds |
| `lines` | `Vec<DiffLine>` | context, added and removed, in order |

### `DiffLine`

| Field | Type | Rule |
|---|---|---|
| `kind` | `LineKind` | `Context`, `Added`, `Removed` |
| `old_no` | `Option<u32>` | set for Context and Removed |
| `new_no` | `Option<u32>` | set for Context and Added |
| `text` | `String` | without the trailing newline |
| `no_newline` | `bool` | the line has no newline at end of file |
| `old_range`, `new_range` | `Option<Range<usize>>` | byte range of the line in `old_text` / `new_text`, for highlighting |

### `BranchChoice`

| Field | Type | Rule |
|---|---|---|
| `name` | `String` | `main`, or `origin/feature` for a remote branch |
| `remote` | `bool` | |
| `current` | `bool` | HEAD points to it (local only) |
| `upstream` | `Option<String>` | for local branches |
| `time` | `Option<i64>` | last commit, seconds since the epoch |

Order: current, then local by `time` descending, then remote by `time` descending; `<remote>/HEAD` is left out.

### `SwitchOutcome`

`Switched` · `MigratedWithConflicts` (Migrate Changes applied the stash with conflicts; the stash is kept).

### `GitError` additions

- `WouldOverwrite { files: Vec<PathBuf> }`: a switch refused because these local (or untracked) files would be overwritten.
- `InvalidBranchName(String)`: the reason, for the picker's field.
- `Unsupported`: the repository implementation does not offer this call (test doubles).

## UI (`coris_ui`)

### `DiffKey`

`File { root: PathBuf, path: PathBuf, side: DiffSide }` or `Group { root: PathBuf, side: DiffSide }` (View Changes / View Staged Changes).

### `DiffTab` (in `Diffs`)

| Field | Rule |
|---|---|
| `id: DiffId` | stable while the tab is open |
| `key: DiffKey` | one tab per key (FR-001) |
| `repo: Arc<dyn Repository>` | the block's repository |
| `diffs: Vec<FileDiff>` | one for a file tab, one per file for a group tab |
| `rows: Vec<DisplayRow>` | flattened for the current mode |
| `styles` | highlight styles per side, filled in after the background run |
| `busy`, `error` | a read or a hunk call is running; the last failure |

### `DisplayRow`

`FileHeader { path }` (group tabs) · `HunkHeader { diff, hunk }` · `Unified { line }` · `Split { left: Option<line>, right: Option<line> }` · `Binary { path }` · `Empty` ("No changes").

### `Diffs`

`tabs: Vec<DiffTab>`, `mode: DiffMode` (`Unified` default, `Split`; one value for every tab, kept for the session).

### `BranchPicker`

| Field | Rule |
|---|---|
| `repo: RepoId` | the block whose header opened it |
| `query: Entity<InputState>` | the filter, or the new name in create steps |
| `step` | `Choose` · `NewName` · `NewNameFrom` · `PickStart { name }` |
| `choices: Vec<BranchChoice>` | loaded when it opens |
| `highlighted: usize` | Up/Down, Enter runs it |
| `error: Option<String>` | the field's message (invalid or existing name) |

State flow: `Choose` → (a branch) switch, close · (Create new branch…) `NewName` → Enter: create at HEAD, close · (Create new branch from…) `NewNameFrom` → Enter: `PickStart { name }` → a branch: create from it, close. Escape closes from any step.
