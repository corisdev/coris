# Contract: UI of the diff tab, hunk actions, branch picker and switch dialog

Sizes and colors are theme tokens (`crates/coris_ui/src/theme.rs`, FR-014). Element ids are stable for window tests.

## Opening a diff

| From | Opens |
|---|---|
| Click on a row of Changes (`file-<repo>-changes-<path>`) | `DiffKey::File { side: Unstaged }` |
| Click on a row of Staged Changes | `DiffKey::File { side: Staged }` |
| Click on a row of Merge Changes | nothing new (selects the row; 3-way is `005`) |
| `view-changes-<repo>`, `view-staged-<repo>` (now enabled) | `DiffKey::Group` |

The git panel emits `OpenDiff(DiffKey)`; the shell opens or shows the tab and makes it active. Selecting the row stays as in `004`.

## Diff tab

- Tab in the center bar after file tabs: id `center-tab-diff-<id>`, label "<file> (Working Tree)" / "<file> (Index)" / "Changes" / "Staged Changes", close mark as file tabs.
- Body `diff-view`:
  - Header `diff-header`, height `DIFF_HEADER_HEIGHT` (36), `panel` background, bottom `border`: path (code font, `foreground-bright`), what is compared (`muted`): "Index compared with working tree" / "HEAD compared with index"; at the right the chips `diff-mode-unified`, `diff-mode-split` (24 high; active: `primary` border, `foreground-bright` text; inactive: `border-strong`, `foreground`).
  - Lines: `uniform_list` `diff-lines`, row height `LINE_HEIGHT_CODE` (21), code font 13, padding 6 above and below.
  - Unified row: line number column `LINE_NUMBER_WIDTH` (34, `line-number`, the new number, or the old one for removed lines), sign (`+` `success`, `-` `danger`, space `muted`), text with syntax colors; background `added-background` / `removed-background` / none.
  - Hunk header row `hunk-<n>`: `elevated` background, `muted` text `@@ … @@`, left inset 52; group hover shows at the right `hunk-stage-<n>` ("Stage hunk") or `hunk-unstage-<n>` ("Unstage hunk"), and on the Unstaged side `hunk-discard-<n>` ("Discard hunk"), icon buttons as `004`'s row actions.
  - Split: two equal columns divided by `border`; each column has a header `diff-split-old` / `diff-split-new` of `SPLIT_HEADER_HEIGHT` (28): old "Index" or "HEAD <short id>", new "Working tree" or "Index" plus `+N` in `success` and `-M` in `danger`. A missing line on one side is an empty row on `panel`. Hunk actions sit in the new column's hunk header.
  - Group tab: before each file a `diff-file-<path>` row naming the file.
  - States: `diff-binary` ("Binary file not shown"), `diff-empty` ("No changes"), reading (the previous rows stay until the new read arrives).

## Hunk actions

| Action | Before | Call | After |
|---|---|---|---|
| Stage hunk | trust check (`004` FR-019) | `stage_hunk` | status, diff tabs of that repository reload |
| Unstage hunk | trust check | `unstage_hunk` | same |
| Discard hunk | destructive dialog "Discard this change in <file>?", "This can't be undone.", Cancel default, `dialog-confirm` "Discard hunk"; then trust check | `discard_hunk` | same |

Failures open `004`'s error dialog titled after the action ("Couldn't stage the hunk"), with git's output under Details; the diff is read again.

## Branch button and picker

- `branch-<repo>` in the repository header is enabled; tooltip "Switch branch". Detached HEAD shows the short id.
- Pressing it opens `branch-picker`: an overlay anchored under the title bar, centered on the window, width `PICKER_WIDTH` (520), `elevated` background, `border-strong`, `RADIUS_CARD`, shadow; a field `branch-picker-input` (placeholder "Select a branch to switch to"), then rows of `MENU_ITEM_HEIGHT` (28):
  - `branch-create` "+ Create new branch…", `branch-create-from` "+ Create new branch from…";
  - a `muted` section label "branches", then local branches `branch-row-<name>` (branch icon, name, `muted` age; the current one with a check);
  - "remote branches", then `branch-row-<remote>/<name>` (cloud icon).
- Typing filters rows (case-insensitive substring; the create rows stay). Up/Down move the highlight (`selected` background), Enter runs it, Escape or a click outside closes.
- `NewName` step: the field's placeholder becomes "Branch name", the list hides; Enter creates; an invalid or existing name shows `branch-picker-error` in `danger` under the field and nothing runs. `PickStart`: the list returns with the placeholder "Select a ref to create '<name>' from".
- Every switch or create passes the trust check first; on success the picker closes, and the git panel reloads status and refs.

## Switch refused dialog

`GitError::WouldOverwrite { files }` opens the confirm level of `Dialogs.dc.html`:

- Title "Switch to <branch>?"; body "Your local changes would be overwritten:" then the files in the code font (first 10, then "and N more").
- Buttons: `dialog-cancel` "Cancel" (default), `dialog-stash` "Stash & Switch", `dialog-migrate` "Migrate Changes", `dialog-force` "Force Switch" (`danger` text).
- Force Switch opens the destructive level: "Discard local changes to N files?", "This can't be undone.", Cancel default, "Discard and switch".
- `MigratedWithConflicts`: a warning notification "Changes migrated with conflicts. Resolve them in Merge Changes; the stash was kept."
