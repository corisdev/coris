# Data model: Replace in Files (072)

## `coris_project::search`

**`LineMatch`** (existing `line`, `column`, `text`, `ranges`), plus:

| Field | Type | Meaning |
|---|---|---|
| `mark` | `SavedMark` | the whole line without its line ending, as it was found |
| `count` | `usize` | matches of the line in the list; ≥ `ranges.len()` when the line is cut |
| `long` | `Vec<Option<Vec<Option<String>>>>` | for a cut line, the groups of each shown match, group 0 first; `None` for a match over 1 KiB. Empty for a line that is not cut |

Rule: the sum of `count` over one search is at most `LIMIT`.

## `coris_project::results`

**`ResultList`** (moved from the Search panel, R10): folders with their files and matches, `view`, folded
rows, the rows shown with their depth, and:

| Field | Type | Meaning |
|---|---|---|
| `selected` | `Option<Row>` | a folder, directory, file or match row; it stays on its row when files are added. A directory is known by folder and path |

**`Row`**: `Folder`, `Dir`, `File`, `Match`, as in the panel today.

**`FileLines`**: the lines to replace in one file: `root`, `rel`, `lines: Vec<Listed>`.

**`Settled`**: what became of them: `path`, `listed: Vec<Listed>`, `outcomes: Vec<LineOutcome>`. A file
listed under two folders is settled in both.

## `coris_project::replace`

**`Replacement`**: `matcher: Matcher`, `with: String`, `preserve_case: bool`.

**`Listed`**: one line to replace: `line: u32`, `mark: SavedMark`, `count: usize`.

**`Piece`**: one replaced match: `at: usize` (byte in the new text), `len: usize` (of the new text),
`old: String`.

**`LineOutcome`**: per `Listed`, in order:

| Value | When | In the list |
|---|---|---|
| `Replaced { matches, added }` | at least one match changed; `matches` counts those only; `added` lines | leaves |
| `Changed` | the line is gone or its mark differs | stays, counted as skipped |
| `Same` | the new text equals the old for every match | stays, not counted |

**`Applied`**: `text: String`, `pieces: Vec<Piece>`, `outcomes: Vec<LineOutcome>`. With no piece, nothing
is written.

**`FileDone`**: `applied: Applied`, `disk: DiskVersion`.

**`FileError`**: `path` (in its folder), `reason`. Reasons: missing, not a file, reached through a link, read-only, over
5 MiB, binary, "is not UTF-8 text", changed while it was being replaced, or the system's own.

**`UndoText`**: `pieces: Vec<Piece>`, `left: SavedMark` (of the text after the replacement).

## `coris_ui`

**Request** (panel → shell): the search's generation, the `Replacement`, whether the list was cut, and
per file: root, relative path, `Vec<Listed>`.

**Progress** (shell → panel): files done, files in all, started at. Shown from one second on.

**Report**: matches and files replaced; matches skipped as changed; files left unsaved; failures
(`FileError`); cancelled or not. The shell keeps the failures of the last one (R11).

**Undo record** (`Shell.replacing.last`): per file its path, `UndoText`, and where the
change was made: `Disk` or `Tab`.

```text
none ──replacement that changed something──► record ──Undo──► none
                 record ──another one that changed something──► the new record
                 record ──window closed or workspace changed──► none
```

Undo while a replacement runs is disabled. A cancelled Undo leaves the files it did not reach in the
record.
