# UI contract: Split view

## Actions and keys

| Action | Key | Effect |
|---|---|---|
| `split::SplitRight` | `ctrl-\` (shell context; `NoAction` in `Terminal`) | Opens the split (no-op when open) and shows the Chat tab. |

## Element ids

| Id | Where |
|---|---|
| `split-right` | Tab bar button, without the split |
| `close-split`, `show-sidebar` | Tab bar buttons, in the split (`show-sidebar` only while the sidebar is hidden) |
| `split` | The row holding both panes |
| `pane-left`, `pane-right` | Each pane; a mouse down focuses it |
| `pane-header-left`, `pane-header-right` | 30-high headers |
| `pane-note-left`, `pane-note-right` | The note for a deleted session or a terminal session without a terminal |
| `status-panes` | "2 panes" in the status bar |
| `status-drag-hint` | "Drag a tab to an edge to split", on the right of the status bar, in the split |
| `split-drop-left`, `split-drop-right` | Drop zones on the center column's edges, under the tab bar (R8) |

Inside a pane, the chat keeps its ids (`chat-view`, `composer-*`, permission buttons), scoped by the pane's id.

## Shell methods (`split.rs`)

- `split_right(&mut self, cx)`
- `close_split(&mut self, cx)` — a focused session gone from the sidebar gives way to the other pane's, else the newest
- `drop_session(&mut self, id, right: bool, window, cx)` — a session dropped on an edge (R8)
- `remove_session(&mut self, id, delete: bool, cx)` — Close or Delete session; in the split the focused pane stays on it
- `show_split_sidebar(&mut self, cx)`
- `focus_pane(&mut self, right: bool, window, cx)` — also moves the keys to the pane's terminal or composer (US3.3)
- `pane_sessions(&self, cx) -> Option<(Option<SessionId>, Option<SessionId>)>` — left and right, when split
- `shows_session(&self, id, cx) -> bool` — the selected session, or the other pane's while the Chat tab shows the panes
- `save_split(&self, layout: &mut Layout, cx)`, `restore_split(&mut self, layout: &Layout, cx)`

## Rendering

- Pane header: `PANE_HEADER_HEIGHT` (30) on `PANEL`, border bottom; state dot; title `FOREGROUND_BRIGHT`; "<agent> · <folder>" `MUTED` with " · terminal" for a terminal session; branch chip (`pane-branch-<side>`) in the code font on the right: the worktree's branch, else the current branch of the folder's repository.
- Chat in a pane: as the Chat tab without its title row.
- Terminal in a pane: the session's terminal, code font, `TEXT_BASE` (13), `LINE_HEIGHT_CODE` (21), on `BACKGROUND`.
- Status bar in the split: "2 panes" and each pane's branch (as in the header), in place of the single session's agent and branch.
