# Data model: Main window shell

Nothing here is stored or loaded. There are two kinds of data: the view state of the window, and
fixed placeholder content in `crates/coris_ui/src/sample.rs` (FR-003). Each placeholder is replaced
by the milestone that builds the real thing (see `docs/ARCHITECTURE.md`): file tree M1, editor M2,
terminal M3, changes M4, agent sessions M6.

## View state

### `Shell` (root view, `lib.rs`)

| Field | Type | Initial | Notes |
|---|---|---|---|
| `center` | `CenterTab` | `Chat` | Changed only by `select_center` |
| `right` | `RightTab` | `Files` | Changed only by `select_right` |
| `composer` | `Entity<InputState>` | placeholder `Ask <agent>` | Text can be typed; sending does nothing |
| `mark` | `Arc<Image>` | `assets/brand/coris-mark.svg` | Drawn at `MARK_SIZE` (22) |

`CenterTab`: `Chat | Terminal | File`. `RightTab`: `Files | Changes | Search`.

Transitions: any → any, by clicking a tab, or by the in-content links: "Open" on a tool call →
`File`; "Show changes" → right `Changes`; "Send to agent" in problems → `Chat`. No other control
changes state (FR-006).

### `Fonts` (global, `widgets.rs`)

`ui` and `mono` family names, resolved once at start (research R2).

## Placeholder content (`sample.rs`)

| Item | Fields | Rules |
|---|---|---|
| `WORKSPACE_NAME` | `&str` | Shown after the mark in the title bar |
| `Folder` | `name`, `language`, `lsp_on`, `expanded`, `tree: &[TreeRow]` | Three folders (US2 scenario 1) |
| `Session` | `folder`, `title`, `agent`, `branch?`, `note?`, `added`, `removed`, `own_worktree`, `state`, `selected` | `folder` names a `Folder`; exactly one is `selected` (`selected_session()` falls back to the first) |
| `SessionState` | `NeedsApproval \| Running(&str) \| Done` | Drives the state indicator; `running_count()`, `approval_count()` feed the status bar |
| `AGENTS`, `MODEL_NAME`, `MODEL_EFFORT`, `PERMISSION_MODE`, `ATTACHED_FILE` | strings | Composer controls |
| `TreeRow` | `depth`, `name`, `dir: Option<expanded>`, `status?: (letter, color token)` | Folders before files at each depth (US4 scenario 2) |
| `Change` | `name`, `dir`, `status`, `color` (token), `staged` | Grouped into staged and unstaged (US4 scenario 3) |
| Chat | `USER_PROMPT`, `AGENT_REPLY`, `TOOL_CALLS`, `PENDING_COMMAND`, `PERMISSION_CHOICES`, `CHANGE_SUMMARY` | Conversation of the selected session (US3) |
| Terminal | `TERMINAL_TABS`, `TERMINAL_LINES` | Terminal tab |
| Open file | `OPEN_FILE`, `OPEN_FILE_STATUS`, `OPEN_FILE_PATH`, `CODE_LINES`, `AGENT_LINES_FROM`, `ERROR_LINE` | File tab |
| `Problem` | `error`, `message`, `location` | Problems list under the file |
| Status bar | `AHEAD_BEHIND`, `LSP_STATUS`, `AGENT_PROTOCOL` | Status bar |

Validation: colors in sample data are theme constants, never literals (FR-001). Text that can be
long (session titles, file names) is drawn on one line and truncated (edge case).
