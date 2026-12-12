# Contract: Git Graph toolbar lists, stash rows, Changes tab

The sizes and colors come from `screens/SourceControl.dc.html` and `screens/Main.dc.html` at `26e4c8c`. The tokens are in `theme.rs`.

## Toolbar

The toolbar reads, left to right: `Repo:` [chip], `Branches:` [chip], the Show Remote Branches box, then [Stashes chip] [Tags chip], a spacer, the legend, and the Find, Fetch and Refresh buttons.

- **Stashes chip**: an archive icon, "Stashes", the count in muted text, and ▾. It is `graph-stashes`.
- **Tags chip**: a tag icon, "Tags", the count in muted text, and ▾. It is `graph-tags`. Its list opens aligned to the chip's right edge, as the design draws it.
- A chip's border is primary while its list is open.

## List frame (all four chips)

| Part | Spec |
|---|---|
| Frame | `ELEVATED` background, `BORDER_STRONG` border, `RADIUS_CARD`, shadow; 300 wide (Repo), 340 (Branches, Tags), 400 (Stashes); padding 8 at the top and 5 at the bottom |
| Filter field | 26 high, margin 0 8, `#1d1f23` background, primary border, radius 5; a 13 search icon; the placeholder "Filter repositories", "Filter branches", "Filter stashes" or "Filter tags"; focused when the list opens |
| Heading | 11, weight 600, letter spacing 0.06em, muted: `REPOSITORIES · 3`, or `· 2 of 3` while filtering |
| Row | a check column (12, green ✓), the kind icon in the row's tint, the name (mono, 12), the description (flexible width, ellipsis), and the age (muted, 11.5) |
| No matches | muted, padding 5 12 6 32 |
| Footer | a rule, then the hint in muted 11.5, wrapping |

The hints are:

- Repo: "The folders of this workspace that are Git repositories."
- Branches: "“Show All” draws every local branch, and remote ones while “Show Remote Branches” is on."
- Stashes: "Click a stash to show it in the graph. Right-click it there to apply, pop or drop it."
- Tags: "Click a tag to jump to its commit. Right-click a commit to add a tag."

Keys: typing filters the rows, Enter picks the first row shown, and Escape closes the list and focuses the table.

The element ids are `graph-menu-filter` for the field, `graph-menu-count` for the heading, `graph-menu-none` for "No matches", and rows keep the `graph-repo-*` and `graph-filter-*` ids, adding `graph-stash-<n>` and `graph-tag-<name>`.

## Stash row

- **Graph cell**: the stash lane in grey (`MUTED`). From the dot the lane goes down to the base. The dot is hollow: radius 4.5, filled with the editor background, a grey stroke, and a 1.6 grey center.
- **Ref chip**: grey border and text, an 11 archive icon, then `stash@{0}` in mono.
- **Message**: the stash message, in the commit summary column. Date, author and short id show as for a commit.
- **Details row**: as for a commit, with Parents showing the base only. Under the message a muted line reads "Stash · untracked files included" or "Stash · untracked files not included". The files are the tracked changes against the base.

## Stash menu (right-click on a stash row)

The menu opens straight on its first entry: no id header (see "Commit menu" below).

| Entry | Id | Action |
|---|---|---|
| Apply Stash… | `graph-menu-stash-apply` | `Op::ApplyStash` |
| Pop Stash… | `graph-menu-stash-pop` | `Op::PopStash` |
| Drop Stash… | `graph-menu-stash-drop` | destructive dialog "Drop stash@{n}?" with the message in the body; "Drop" runs `Op::DropStash` |
| — | | |
| Create Branch from Stash… | `graph-menu-stash-branch` | the branch picker at its name step; Create runs `Op::StashBranch` |
| — | | |
| Copy Stash Name to Clipboard | `graph-menu-stash-copy-name` | `stash@{n}` |
| Copy Stash Hash to Clipboard | `graph-menu-stash-copy-hash` | the full id |

The write entries fade while the block is busy. A `Conflicts` result shows the warning "Stash applied with conflicts. Resolve them in Merge Changes; the stash was kept." A failure opens the failure dialog: "Could not apply the stash", "Could not pop the stash", "Could not drop the stash" or "Could not create the branch". For `StashMoved` the text reads "The stash list changed. Refresh and try again."

## Commit menu (right-click on a commit row)

Since `afbc994` (a fix on `main`), the menu no longer has the line with the full commit id at the top (`005`, mono 11, muted). The menu starts with Add Tag…, keeping its top padding (`MENU_PADDING`), and the entries are unchanged. The full id stays in the details row and in Copy Commit Hash to Clipboard.

## Tag chips

Tag labels on rows use the tag icon before the name (`RefLabelKind::Tag`), in the tag color, as `005` draws them. When `show_tags` is off they are absent.

## Changes tab (`Main.dc.html`)

The Repositories section (header, the Branches, Remotes, Stashes and Tags tabs, the lists and Refresh) is removed. The Changes section header and its blocks fill the panel's height.

## Window tests (`#[gpui_kit::test]`)

- **Chips**: the chips show the stash and tag counts of a temporary repository.
- **Filter**: opening each list focuses the field; typing narrows the rows; the heading reads "N of M"; a query matching nothing shows "No matches"; Escape closes the list; the query is empty when the list opens again.
- **Reveal**: clicking a stash entry selects its row. Clicking a tag beyond the first page loads up to it and selects it. Clicking a tag outside the branch filter switches to Show All and selects it.
- **Stash row**: the stash row sits above its base, and its menu shows the six entries.
- **Commit menu**: the commit menu and the stash menu have no element with the full id, and their first child is the first entry.
- **Stash ops**: Apply keeps the row. Pop removes the row after the reload. Drop asks first; Cancel keeps the stash and Drop removes it. A conflicting Pop shows the warning and keeps the row. The trust dialog comes before each op.
- **Changes tab**: there is no `git-section-refs` or ref tabs, and the Changes section fills the height.
