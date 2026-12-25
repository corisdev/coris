# Data model: Search results to the agent, and in a tab (080)

All in memory. Nothing is saved.

## `coris_project::search`

| Type | Fields | Notes |
|---|---|---|
| `Request` | `query: Query`, `include`, `exclude: String`, `open_only`, `use_ignore: bool` | What the user asked. `use_ignore` is on by default |
| `Folder` | `name`, `root`, `hide_ignored` | A folder that can be searched |
| `Plan` | the matcher; for each folder searched its name, root and `SearchOptions` | Made by `Request::plan`; an empty query has none, a wrong expression or pattern is an error |

`LineMatch` stays as it is. A new constructor makes one from a whole line and its marks, for references.

## `coris_project::listing`

| Type | Fields | Notes |
|---|---|---|
| `Listing` | `subject`, `folders: Vec<(String, PathBuf)>`, `files: Vec<(usize, FileResult)>`, `first: bool` | `first`: the list stopped at its limit. Files in the order shown |
| `Subject` | `Search(Request)` or `Symbol { heading, name }` | `heading`: "References to", "Callers of" (`AskedKind::heading`) |
| `Reader` | `folders: Vec<PathBuf>`, `elsewhere: Vec<(String, Option<String>)>` | Who gets the text. Paths under one of `folders` (the worktree and the folder of the session) are relative to it, others in full. `elsewhere`: folders and branches for the worktree line; empty for none |
| `Around` | `line: u32`, `text: String` | A context line |
| `SheetRow` | `File(f)`, `Match(f, l)`, `Around(f, a)`, `Gap`, `Space` | A row of the tab, by index |

Rules:

- The count is the sum of `LineMatch::count`; files are those with at least one line.
- No file is without lines, and none is there twice for one folder.
- One line number is there once in a file. Lines keep the order of the list; `rows` puts them in the order of the file.
- `count(sent) + count(left out) = count(listing)` (SC-003).
- `add` keeps files in the order of folder, then path. It is for a listing that began empty (a search in
  a tab); a copied one keeps its order.
- An `Around` never has the number of a match; `Gap` is only between lines of one file that do not touch.

## `coris_lsp::calls`

`CallTree::direct`: the calls of the first level, folded or not, and whether there were more.

## `coris_workspace::nav`

`Place` + `Results(usize)`: a results tab by its number.

## `coris_ui`

| Type | Fields | Notes |
|---|---|---|
| `ResultsTabId` | `usize` | Never used twice in a window |
| `ResultsTab` | `listing`, `asked: Option<Asked>` (a symbol's, for Refresh), the three fields, options, `rows`, `show_context`, `context: Option<Vec<Vec<Around>>>`, `selected`, `find`, scroll, focus, `done`, `running`, `reading`, `cancel`, `error` | An entity. `context` is `None` while off or being read |
| `SearchEvent` | + `Send(Listing)`, `SendMatch(Listing)`, `OpenTab(Listing)`, `NewTab` | The shell acts |
| `CenterTab` | + `Results(ResultsTabId)` | Can be moved between groups; not saved |

States of a results tab:

```text
Empty ──query──► Searching ──done──► Listed ──Refresh, or a change of the search──► Searching
                     │                                                          (the run before is cancelled)
                     └──wrong expression or pattern──► Error ──change──► Searching
copied from a list ──► Listed          closed ──► its search and reading stop
```

"Send to agent" and Copy All act in `Listed` with at least one match.
