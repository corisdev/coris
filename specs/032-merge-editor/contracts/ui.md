# UI contract: Merge editor

Element ids used by window tests and the visual check. `<n>` is the conflict's index from 0.

## Tab

| Id | What |
|---|---|
| `center-tab-Merge-<id>` | the tab: merge icon, "Merging: <file>" in `danger`, bold `!`, the unsaved dot, close |
| `merge-path` | the 24-high path bar; `merge-operation` its right side |
| `merge-toolbar-<action>` | `agent`, `open-file`, `prev`, `next`, `prev-revision`, `line-commit`, `next-revision`, `collapse`, `annotations`, `more` |

## Panes

| Id | What |
|---|---|
| `merge-pane-incoming`, `merge-pane-current`, `merge-pane-result`, `merge-pane-base` | the panes |
| `merge-accept-incoming-<n>`, `merge-accept-current-<n>` | "Accept Incoming"/"Remove Incoming", "Accept Current"/"Remove Current" |
| `merge-combine-incoming-<n>`, `merge-combine-current-<n>` | "Accept Combination (Incoming First)", "(Current First)" when offered |
| `merge-ignore-incoming-<n>`, `merge-ignore-current-<n>` | Ignore in each side |
| `merge-label-<n>` | the Result label (aria label = the label text) |
| `merge-reset-<n>` | "Reset to base" in the label row |
| `merge-remaining` | the Result header's count |
| `merge-reset-all` | the Result header's "Reset to base" |
| `merge-accept-all-incoming`, `merge-accept-all-current` | pane header actions |
| `merge-compare-incoming`, `merge-compare-current` | "Compare … with base" |
| `merge-complete` | Complete Merge (floating) |
| `merge-hidden-<line>` | a "N hidden lines" row |
| `merge-border-<0/1>` | the drag handles |
| `merge-stale` | "This file is no longer in conflict" |

## Dialogs

- Complete with unhandled conflicts: 440 wide, title "Complete the merge of <file> with unhandled
  conflicts?", buttons `dialog-cancel` (default) and `dialog-confirm` "Complete with Conflicts".
- Close a changed tab: title "Do you want to save the changes you made to <file>?", body per US2.1,
  `dialog-discard` "Don't Save", `dialog-cancel`, `dialog-confirm` "Save with Conflicts" or "Save"
  (default).

## Status bar

`status-conflicts` "N conflict(s)" in `warning` while the active repository has conflicted files;
`status-merging` "Merging main into agent/refund · mod.rs" while a merge tab is active.
