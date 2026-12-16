# UI contract: the git panel

What window tests and later features (`005-git-graph`, which opens the 3-way view from a Merge
Changes row) may rely on. Extends `specs/003-main-shell/contracts/ui-shell.md`; `changes-view`
keeps its id. Values are `theme.rs` constants (research R8 lists new ones).

## Layout inside `changes-view`

| Part | Element id | Size |
|---|---|---|
| Changes area | `git-changes` | fills the height above the ref panel, scrolls |
| Repository header | `repo-<name>` | height `ROW_HEIGHT` 26 |
| Commit field | `commit-field-<name>` | height `CONTROL_HEIGHT` 28 |
| Commit button | `commit-<name>` | height `FIELD_HEIGHT` 26 |
| More commit actions | `commit-more-<name>` | 26 wide, no effect (FR-008) |
| Group header | `group-<name>-<merge\|staged\|changes>` | height `ROW_HEIGHT_COMPACT` 22 |
| File row | `file-<name>-<group>-<path>` | height 22 |
| Ref panel | `git-refs` | height `REF_PANEL_HEIGHT` 312, `BORDER` top |
| Ref tab | `ref-tab-<Branch\|Remote\|Stash\|Tag>` | `REF_TAB_SIZE` 32 square |
| Refresh | `refs-refresh` | 22 square |
| Ref repository row | `ref-repo-<name>` | height 22 |

`<path>` uses `/` separators on every platform. `<name>` is the folder name; when two workspace
folders share a name, the second and later get `-2`, `-3`, … in workspace folder order.

## Controls and effects

| Control (label) | Element id | Effect |
|---|---|---|
| Arrow and name in header | `repo-toggle-<name>` | collapse / expand block |
| View as list / tree | `view-list`, `view-tree` | set `ChangeView` for all blocks; active icon `PRIMARY` |
| Sync | `sync-<name>` | `Repository::sync`; disabled with tooltip "Not on a branch" (`Head::Detached`) or "No upstream branch" (`upstream: None`) |
| Stage all | `stage-all-<name>` | `Repository::stage_all` |
| More | `more-<name>` | opens the repository's menu `repo-menu` (FR-022): `repo-menu-pull`, `-push`, `-fetch`, `-checkout`, `-stage-all`, `-unstage-all`, `-discard-all`, `-stash` |
| `+` "Stage <file>" | `stage-<name>-<path>` | `stage` |
| `−` "Unstage <file>" | `unstage-<name>-<path>` | `unstage` |
| `↗` "Resolve <file>" | `resolve-<name>-<path>` | emits `OpenMerge { repo, path }`; handled by `005-git-graph`, no effect before it |
| Open file | `open-<name>-<path>` | no effect until the editor (M2) |
| Discard changes | `discard-<name>-<path>` | destructive dialog (`Dialogs.dc.html`), then `discard` |
| Ask the agent to write the message | `commit-ai-<name>` | asks the selected session of the folder; disabled while nothing is staged (FR-014) |
| Commit / Ctrl+Enter in field | `commit-<name>` | `commit` with the field's text when `CommitAction::Commit` |

Clicking a file row selects it (`SELECTED` background, shows Open file; rows in Changes also show Discard, rows in Staged Changes and Merge Changes do not).

## Colors

| Use | Token |
|---|---|
| Repository name | `FOREGROUND_BRIGHT`, semibold |
| Branch, hints, arrows, icons | `MUTED` |
| Added and untracked file | `SUCCESS` |
| Modified file, "Merge Changes" label | `WARNING` |
| Deleted file | `DANGER` |
| Renamed file | `SUCCESS` (not in the design; recorded as a deviation) |
| Commit field | `SUNKEN` fill, `BORDER_STRONG` outline |
| Commit button | `PRIMARY` fill, `PANEL` text and divider |
| Agent message button | `AGENT` |
| Count badge | `BORDER_STRONG` fill, `FOREGROUND_BRIGHT` text |
| Active ref tab | `FOREGROUND_BRIGHT` icon, `PRIMARY` underline; inactive `MUTED` |
| Current branch | `SUCCESS` check, `FOREGROUND_BRIGHT` name, `SELECTED` row |
| Empty ref line | `SUBTLE` |

The Changes tab chip counts all changes across repositories (one per path, even when a path is in
two groups).

Failures open the error dialog of `Dialogs.dc.html`; dialog ids are `dialog`, `dialog-cancel`,
`dialog-confirm` and `dialog-details` (`013-dialogs`).
