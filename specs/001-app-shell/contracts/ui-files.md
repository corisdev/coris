# UI contract: Files tab and workspace chip

What window tests and later features may rely on. Extends
`specs/003-main-shell/contracts/ui-shell.md`; `files-view` and `title-bar` keep their ids. Sizes and
colors are `theme.rs` constants already used by `003-main-shell`; new ones are listed at the end.

## Files tab (`files-view`)

| Part | Element id | Size and style |
|---|---|---|
| Scrolling list | `files-list` | fills `files-view`, top padding `SPACE_6`; a `uniform_list` of rows of `ROW_HEIGHT` 26 |
| Root row | `files-root-<name>` | left inset `SPACE_8`, weight 600, ▾/▸ in `MUTED`, LSP chip at the right end; `SPACE_6` above every root but the first |
| Missing root | `files-root-<name>` | as a root row, name and "Folder not found" in `MUTED`, no arrow, no LSP chip |
| Directory row | `files-row-<name>-<path>` | inset `TREE_DIR_INSET + TREE_INDENT × depth`, ▾/▸ in `MUTED` |
| File row | `files-row-<name>-<path>` | inset `TREE_FILE_INSET + TREE_INDENT × depth`; status letter at the right end in its status color |
| Ignored row (hide off) | same | text in `MUTED` (status color wins when a file has a status) |
| Symlink cycle | same | arrow in `SUBTLE`, does not expand |
| "Cannot read" | `files-msg-<name>-<path>` | file inset one level deeper, `MUTED` |
| Selected row | same | `SELECTED` background |
| Add folder | `files-add-folder` | "+ Add folder to workspace", inset `SPACE_8`, `MUTED`, `SPACE_6` above |

`<name>` is the folder's display name with `-2`, `-3`, … for repeated names, as in
`ui-git-panel.md`. `<path>` is relative to the folder root with `/` separators.

| Control | Effect |
|---|---|
| Click a root row | collapse or expand the folder |
| Click a directory row | collapse or expand it; reads it the first time |
| Click a file row | select it (opening is M2) |
| Click `files-add-folder` | system folder picker, then `Workspace::add_folder` |

## Workspace chip (`workspace-chip` in `title-bar`)

Text: `<workspace name>` in `FOREGROUND_BRIGHT`, then `workspace · <n> folder(s) ▾` in `MUTED`
("1 folder", "2 folders"). With no folder: `No folder open ▾`.

Click opens `workspace-menu`, a dropdown styled as `Menus.dc.html`:

| Item | Element id | Effect |
|---|---|---|
| Open folder… | `menu-open-folder` | folder picker; replaces the workspace after saving its layout |
| Open workspace file… | `menu-open-workspace` | file picker for `*.coris-workspace`; same |
| Add folder to workspace… | `menu-add-folder` | as `files-add-folder` |
| Remove folder ▸ | `menu-remove-<name>` per folder | removes it from the workspace; disabled with one folder |
| Save workspace as… | `menu-save-as` | save picker, `.coris-workspace` extension added when missing |

## Messages

| Case | Kind | Text |
|---|---|---|
| Folder already in workspace | toast | `<folder> is already in this workspace` |
| Settings file does not parse | window banner `banner-settings` | `Settings not applied: <file>:<line>:<column> <message>` |
| State database unavailable | window banner `banner-state` | `Recent workspaces and layout won't be saved: <reason>` |

## New theme constants

None expected; any added during implementation are listed in the spec's Deviations table if they
differ from the design.
