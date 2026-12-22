# Contract: UI of 030

Labels, element ids, actions and keys that the window tests rely on. Colors, sizes and fonts
come from `crates/coris_ui/src/theme.rs` (FR-014).

## Actions and keys

| Action | macOS | Linux | Context | Effect |
|---|---|---|---|---|
| `composer::SendAndFollow` | `ctrl-enter` | `ctrl-enter` | `Composer > Input` | Turn following on for the session, then send as Enter does (US1.2). |
| `menu::FollowAgent` | none | none | menu | Toggle following of the selected session; checked while on. |
| `menu::ReviewChanges` | none | none | menu | Open or select the Review diff of the selected session. |
| `agent::KeepAgentHunk` | `cmd-y` | `ctrl-shift-y` | `Shell` (editor bar, as `027`) and `DiffView` | In a Review tab: keep the focused change and move to the next undecided one. |
| `agent::RejectAgentHunk` | `cmd-alt-n` | `ctrl-alt-n` | same | In a Review tab: reject the focused change and move to the next undecided one. |
| `agent::NextAgentChange` | `alt-down` | `alt-down` | `DiffView`, Review only | Focus and scroll to the next undecided change. |
| `agent::PreviousAgentChange` | `alt-up` | `alt-up` | `DiffView`, Review only | Focus and scroll to the previous undecided change. |

The new actions appear in Settings › Keymap with these names:
- "Send and follow"
- "Next agent change"
- "Previous agent change"

The two existing entries keep their names.

## Follow the agent (User Story 1)

| Id | Where | Content |
|---|---|---|
| `chat-follow` | Chat status line, while a turn runs | Crosshair icon button, tooltip "Follow the agent". While on it uses the `agent` color with an `agent` outline. |
| `follow-bar` | Top of the followed editor | Crosshair, "Following <agent>", the verb, `<file>:<line>` in the code font, and `follow-stop` "Stop". |
| `follow-bar` (paused) | same | "Paused, click to resume"; a click resumes. |
| followed line | editor | The line's background in the `agent` color (low alpha, as the theme gives). |
| preview tab | tab bar | The title is drawn in italic. |

Focus stays in the composer through every follow move (SC-002).

## Review diff (User Story 3)

| Id | Content |
|---|---|
| tab title | "Review · <session title>" |
| `review-header` | "<n> changes in <m> files", plus `review-reject-all` "Reject all" and `review-keep-all` "Keep all". |
| `review-change-<i>` | Header "<file> · @@ <line>,<count>" with `review-reject-<i>` "Reject" and `review-keep-<i>` "Keep". Removed lines are drawn in `danger`, added lines in `success`. The focused change has the `primary` bar. |
| `review-change-<i>` (decided) | Collapsed to "Kept" or "Rejected", with `review-undo-<i>` "Undo". |

A change that no longer applies stays undecided, and a toast shows `027`'s message
("<path> changed since; this hunk no longer applies").

## Chat bar (FR-013)

| Id | Content |
|---|---|
| `changes-bar` | "<n> files changed +a −r" (undecided only), `show-changes` "Show changes", `review-diff` "Review diff". It is drawn once per session, under the last turn summary with changes, and hidden when nothing is undecided. |

## Line comments (User Story 2)

| Id | Content |
|---|---|
| `comment-add-<file>-<row>` | Gutter icon on line hover. Only in the Review diff, and in a `021` diff owned by one session (R13). |
| `comment-field` | Textarea under the line, with `comment-cancel` "Cancel" and `comment-save` "Comment". |
| `comment-<id>` | Card with "You", "line <n>" / "lines <a>–<b>" / "removed line <n>", `comment-edit-<id>` "Edit" · `comment-delete-<id>` "Delete", and the text. A sent card is greyed and has no Edit or Delete. |
| `comments-bar` | "<n> comments in <m> files", `comments-discard` "Discard", and `comments-send` "Send to <agent>". |
| Discard dialog | `dialog::destructive`: title "Discard <n> comments?", confirm "Discard". |

The sent message is defined in [comment-message.md](./comment-message.md).
