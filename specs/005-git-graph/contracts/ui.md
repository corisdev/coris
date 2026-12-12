# Contract: UI of the Git Graph tab

Sizes and colors are theme tokens (`crates/coris_ui/src/theme.rs`). Element ids are stable for window tests.

## Opening

| From | Result |
|---|---|
| `center-tab-Graph` in the tab bar (after Terminal) | shows the tab on the repository last shown, else the first one |
| `graph-<repo>` in the git panel header (enabled) | shows the tab on that repository |
| "Review diff" in the chat | shows the tab |
| the branch name in the status bar (`status-branch`) | shows the tab |
| `ShowGraph`, Ctrl+Shift+G | shows the tab |

## The tab (`graph-view`)

- Toolbar (the tab bar's right side): chips `graph-repo` (repository name ▾), `graph-filter` ("All branches" ▾ or the branch), then the Agent (`agent` dot) and You (`primary` dot) legend. A chip opens a menu under it: `graph-repo-<name>` rows, `graph-filter-all` and `graph-filter-<branch>` rows; picking one rebuilds the graph.
- Header `graph-header`, 26 high: GRAPH 64, DESCRIPTION (rest), AUTHOR 110, DATE 76, COMMIT 64; upper case, weight 600, `muted`, 11 px, letter spacing 0.06 em.
- Rows `graph-row-<n>` in a `uniform_list`, 30 high, padding-left 8, gap 8: the 64-wide graph cell (canvas), ref chips (a branch chip in its lane's color, HEAD `foreground-bright`, a tag `warning`, a remote branch like a branch), the message (ellipsis), the author (110; "You" in `foreground`, other names in `foreground` too until agents exist), the age (`muted`, 76: "2 min", "1 hour", "yesterday", "2 days"), the short id (code font, `muted`, 64). The selected row has the `selected` background.
- Paging: when the list shows a row within 40 of the last loaded one and the walk is not done, the next 200 rows load; `graph-loading` shows at the end while one is read.
- Empty repository: `graph-empty` "No commits yet".
- Action bar `graph-actions`, 44 high, `panel` background, top border: message (`foreground-bright`, 600, ellipsis), "short id · author · age" (`muted`, 12), then `graph-checkout`, `graph-cherry-pick`, `graph-revert`, `graph-branch`. With nothing selected the bar is empty and the buttons are disabled.
- Diff pane under the bar: `diff-view` of the selected commit (the header names "<short id> compared with its parent", Unified and Split chips, group file rows); no hunk actions. With nothing selected: `graph-diff-empty` "Select a commit to see its changes".
- Select with a click, Up and Down move the selection when the list has focus.

## Actions

| Button | Before | Call | After |
|---|---|---|---|
| Checkout | trust check | `checkout_commit` | status and graph reload; HEAD chip moves; refused with local changes: the failure dialog lists the files |
| Cherry-pick | trust check | `cherry_pick` | a new commit at the top |
| Revert | trust check | `revert_commit` | a new commit at the top |
| Branch | none | opens the branch picker at its name step with the commit as start | on Enter, `create_branch(name, Some(id))`, then the picker closes and the graph reloads |

Failures open the error dialog of `004` titled after the action ("Couldn't cherry-pick the commit", ...), git's output under Details; the repository is unchanged.

## Status bar on this screen

Branch, ahead and behind, "N staged · M changed", conflict count in `warning` when not zero, and at the right "X commits shown of Y" (`status-graph-count`).
