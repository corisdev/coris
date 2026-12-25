# Contract: texts, commands and the tab (080)

## The message

````text
Move these to the new one.

Results for “refund_order” (match case, in api, files *.rs): 11 in 4 files
From api on main, not from this worktree; lines may differ

```
src/routes/orders.rs
11: pub async fn refund_order(
48: let cents = refund_order(&order, None).await?;
src/routes/webhooks.rs
40: refund_order(&order, Some(event.amount)).await?;
```
… and 8 more in 2 files
````

| When | Text |
|---|---|
| The list stopped at its limit | `Results for “refund”: the first 10,000` |
| References, callers | `References to refund: 4 in 3 files`; `Callers of refund: 2 in 2 files` |
| One match | the mention `@orders.rs:11`, a space, the line as a code span and a space |
| One match, New session | the same with the path as text, as from PROBLEMS |

Options, in this order: match case; whole word; regular expression; in `<folder>`; files `<patterns>`; not
`<patterns>`; open editors only; ignored files too.

## Commands

| Name | Action | On when |
|---|---|---|
| Open New Search Editor | `search::NewSearchEditor` | always |
| Open Search Results in Editor | `search::OpenResultsInEditor` | the Search view has results and its search ended |
| Send Search Results to Agent | `search::SendResultsToAgent` | the same |

In the palette and in Settings › Keymap, under Files & Search. No keys by default.

## Search view and References tab

| Part | Behaviour |
|---|---|
| "Open in editor", "Send to agent" | Work as buttons, colours as drawn. While the search runs: faded, "available when the search ends". Not there without results or with an error |
| The summary while the search runs | Ends in "…": "4 results in 2 files…" |
| "Open New Search Editor" in the title row | Opens an empty tab |
| A tree of calls | "Send to agent" beside its summary, once the first level is there |

**Menu of a row** in the Search view, by right click or Shift F10:

| Row | Items |
|---|---|
| Folder, directory | Send to Agent, Copy, separator, Dismiss |
| File, match | Open, Send to Agent, Copy, separator, Dismiss |

Copy of a match gives `src/routes/orders.rs:11: pub async fn refund_order(`; of any other row the text of
its listing.

## The tab

Title: "Search: refund"; "Search" while empty; "References: refund" for a list of places. Long names are cut.

| Part | Holds |
|---|---|
| Top | Query with Match Case, Match Whole Word, Use Regular Expression; files to include; files to exclude. For references, the heading |
| Counts | "11 results in 4 files · in api"; the error of an expression in `danger`; "No results" |
| Right of the counts | Send to agent, Context Lines (toggle), Copy All, Refresh |
| Rows | File: icon, name, directory, "6 results". Line: number, text with its indent, matches marked. The number of a match is brighter |

The fields search 200 ms after the last key and at once on Enter, as in the view.

| Key | Does |
|---|---|
| ↑ ↓, Page Up, Page Down, Home, End | Move the selected row |
| Enter, double click | On a line: opens the file at that match, or at that context line. On a file: at its first match |
| ⌘ F / Ctrl F | Find in the tab; from row to row with Enter and Shift Enter, Escape closes it |
| ⌘ C / Ctrl C | Copies the selected text, else the selected line |
| Tab, Shift Tab | Through the fields, the buttons and the rows; Enter or Space presses a button |

The tab's own menu, middle click, split and moving to another group work as for a diagram's tab.

## Element ids for tests

`search-open-in-editor`, `search-send-to-agent`, `search-new-editor`, `references-open-in-editor`,
`references-send-to-agent` (all exist), `results-tab-{n}`, `results-query`,
`results-include`, `results-exclude`, `results-counts`, `results-send`, `results-context`, `results-copy`,
`results-refresh`, `results-find`, `results-row-{n}`, `center-tab-results-{n}`.
