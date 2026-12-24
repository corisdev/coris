# Contract: the Interactive Rebase screen

Design: `screens/InteractiveRebase.dc.html` (`shoaldev/shoal-design` @ `26e4c8c`), center column. Module `coris_ui::rebase_view`; state in [data-model.md](../data-model.md).

## Opening

- Commit menu "Rebase current branch on this Commit…" (`graph-menu-rebase`, `graph_view.rs`): disabled on HEAD's row and on stash rows. Otherwise it reads `rebase_plan(onto)` on the background executor, then opens or replaces the `CenterTab::Rebase` tab in `Preparing`. If the repository's status already has `rebase: Some(_)`, it opens the tab in `Stopped` instead.
- Status bar: while the tab exists or the shown repository has a rebase in progress, the right side reads "Rebase in preparation · nothing changed yet", "Rebasing…" or "Rebase stopped at `<short id>` · N/M"; a click selects the tab.

## Tab strip

`Chat · Terminal · Git Graph · Interactive Rebase` (list icon). The tab closes on Done, on Abort, and from its close button while `Preparing` (same as Abort).

## Header (`rebase-header`)

"Interactive Rebase" · branch icon, `<head_name or short id>` mono · "onto" · commit icon, `<onto short id>` mono · a chip per `onto_labels` · "N commits" · spacer · "K commits after the rebase" (`commits_after`) · **Reset** chip (`rebase-reset`, `Preparing` only) · "Oldest first" chip (static).

While `Stopped`: "Stopped at `<short id>` `<summary>` · step/total" and the reason line:

| Reason | Text |
|---|---|
| `Conflict` | "Conflicts in N files. Resolve them in the Changes tab, stage them, then Continue." |
| `Edit` | "Stopped to amend. Change and stage files, then Continue." |
| `Message(out)` | "The message could not be set: `<out>`. Continue keeps the old message." |
| `Other(out)` | `out`, or "git stopped here." |

## Rows (`rebase-row-<i>`, oldest first)

Lane line and dot (hollow red for `drop`, filled otherwise, color per action: pick `#abb2bf`, reword `#61afef`, edit `#e5c07b`, squash/fixup `#c678dd`, drop `#e06c75`) · action chip (`rebase-action-<i>`, mono, chevron; click = `cycle`) · summary (line-through and dim for drop, dim for squash/fixup) · note · spacer · age · short id · grip `⋮⋮` (`rebase-grip-<i>`, drag source).

- Click selects; the selected row has the selected background.
- Drag a grip over a row: a 2 px primary line above or below; drop calls `move_to`.
- A group that `needs_message` shows, under its last row, a multi-line input (`rebase-message-<head>`) filled with `message(head)`; typing calls `set_message`.
- Base row (`rebase-base`), last: hollow grey dot, summary, label chips, "base, not changed", age, short id; no chip, no grip, no drop.

## Notices (under the rows)

- FR-002 (`rebase-published`), when `published_on` is not empty: the text of research R6, info icon, blue background `#2d3b4d`.
- Merges (`rebase-merges`), when `merges_skipped > 0`: "N merge commits are flattened: their commits are replayed in line."
- Nothing to rebase (`rebase-empty`) when `commits` is empty: "Nothing to rebase: the branch already sits on this commit." Start disabled.
- Problem (`rebase-problem`): the `TodoProblem` text, warning color, and Start disabled.
- Local changes: "Commit or stash your changes first." Start disabled.
- Error from a refused Start or Continue: git's output, kept until the next action.

## Footer (`rebase-footer`)

Legend: `p`ick `r`eword `e`dit `s`quash `f`ixup `d`rop · `alt ↑↓` move · spacer · **Start Rebase** `Ctrl+Enter` (`rebase-start`, primary) · **Abort** (`rebase-abort`).
While `Stopped`: **Continue** (`rebase-continue`, disabled while conflicts remain) · **Abort**. While `Running`: both disabled.

## Keys (context `InteractiveRebase`)

| Key | Action |
|---|---|
| `up` / `down` | select row |
| `alt-up` / `alt-down` | move the selected row |
| `p` `r` `e` `s` `f` `d` | set the selected row's action (a melding action on the first kept row is allowed here and shows the problem) |
| `ctrl-enter` | Start (or Continue when stopped) |
| `escape` | Abort |

## Operations

Start, Continue and Abort are `Op::{StartRebase, ContinueRebase, AbortRebase}` of the git panel: trust check, busy state, failure title ("Rebase did not start", "Rebase did not continue", "Abort failed"), then status and graph reload. `HeadMoved` reloads the plan and shows "The branch moved; the list was read again." `Done` closes the tab, selects Git Graph and reveals the new HEAD.

## Window tests (`#[gpui_kit::test]`)

- The menu entry opens the tab with N rows all `pick`, base last; disabled on HEAD.
- Clicking an action cycles it; the first row skips squash/fixup; `s` on the first row shows the problem and disables Start.
- `alt-down` moves the row; drag of a grip onto another row reorders.
- A reword shows the message field with the commit message; clearing it disables Start.
- The published notice shows for a pushed branch and not for a local one.
- Over `GitRepository` on temporary repositories: Start of a clean run closes the tab; a conflict stop shows Continue disabled while the status has a conflict; Abort restores the branch and closes; the trust check runs before each.
- The status bar text in each stage.
