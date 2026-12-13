# Data model: Split view

## Split (`coris_ui::split`, in `Shell.split: Option<Split>`)

| Field | Type | Meaning |
|---|---|---|
| `other` | `Option<SessionId>` | The session of the pane without focus. `None` when there was no session to show, or when the saved session no longer exists. |
| `right_focused` | `bool` | The right pane has focus; the focused pane's session is `AgentSessions::selected` (R1). |
| `sidebar` | `bool` | The right sidebar is shown in the split ("Show sidebar"). Starts `false`. |
| `saved_focus` | `Option<SessionId>` | The focused pane's session at the last save, so a change of it (sidebar, start, close, delete) saves the layout. |

Derived: `left = if right_focused { other } else { selected }`, `right` the opposite.

Transitions:
- `None` → Split right → `Some { other: next running (R4), right_focused: false, sidebar: false }`.
- Click the unfocused pane → swap: `other` ↔ `selected`, `right_focused` flips.
- Sidebar selection → `selected` changes (the focused pane); `other` unchanged.
- Show sidebar → `sidebar = true`.
- Close split → `None`; `selected` stays (the focused pane's session).
- A session closed or deleted (`Shell::remove_session`): both panes keep their id; a closed one shows its conversation, a deleted one the note.
- Close split with the focused session closed or deleted → the other pane's session if open, else the newest open one.

## SplitLayout (`coris_workspace`, `Layout.split: Option<SplitLayout>`)

| Field | Type |
|---|---|
| `left` | `Option<String>` (session id) |
| `right` | `Option<String>` |
| `right_focused` | `bool` |
| `sidebar` | `bool` |

Saved on every split change and whenever the focused pane's session changes; read after the sessions are restored. An id no longer known becomes `None` (the pane shows the note); the focused id, when known, is selected.

## DraggedSession (`coris_ui::split`)

| Field | Type |
|---|---|
| `id` | `SessionId` |
| `title` | `SharedString` (the drag preview) |

Built from the Chat tab (selected session), the Terminal tab (its terminal's session, if any) or a sidebar row (R8).

## TerminalTab.session (`coris_ui::terminals`)

`session: Option<SessionId>` — set when the tab runs a terminal session (`open_cli_terminal` with `RunMode::Terminal`), else `None`.
