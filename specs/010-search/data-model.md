# Data Model: Search in the workspace

## `Query` (coris_project::search)

| Field | Meaning |
|---|---|
| `text` | What was typed. Empty means no search. |
| `match_case` | Off: case-insensitive. |
| `whole_word` | Matches must start and end at word boundaries. |
| `regex` | `text` is a regular expression; otherwise it is literal. |

`Query::matcher() -> Result<Matcher, String>`; the error is the regex message.

## `LineMatch`

| Field | Meaning |
|---|---|
| `line` | Zero-based line number. |
| `column` | Zero-based character column of the first match in the full line. |
| `text` | The line, cut to at most 240 bytes plus "…" marks (research R4). |
| `ranges` | Byte ranges of the matches inside `text`; non-empty. |

## `FileResult`

`path` (relative to the folder root), `matches: Vec<LineMatch>` (non-empty, in line order).

## `SearchOptions`

`hide_ignored: bool`, `limit: usize` (10,000 in the app).

## `Outcome`

`truncated: bool` (the limit was reached), `cancelled: bool`.

## Panel state (coris_ui, not persisted)

Options, scope (`None` = all folders, or a `ProjectId`), per folder the files in path order with a `collapsed` flag, the total, `truncated`, `skipped_ignored`, `error`, the selected match, and the generation of the running search (results of an older generation are dropped).

## Document marks (coris_ui, per open file)

The text decoration collection, the line decoration collection, the current match index.
