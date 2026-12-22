# Data Model: One task, several agents, and Compare (066)

## AttemptOf (`coris_agent::attempts`, saved in `SessionInfo.attempt`)

| Field | Type | Meaning |
|---|---|---|
| `group` | `String` | Same for all attempts of a task: A's branch name. |
| `letter` | `char` | `A`–`D`. |
| `base` | `String` | The commit every attempt started from: Compare's base. |

Cleared on every attempt of the group by Keep. Absent in older saved sessions (serde default).

## Request (`coris_ui::new_session`)

Gains `attempt: Option<AttemptOf>`; `base` is filled in once the worktree exists. `NewSession`
gains `attempts: Vec<String>` (the agents of B–D) and `Picker::Attempt(usize)`.

## CompareTab (`coris_ui::compare_view`, in memory)

| Field | Meaning |
|---|---|
| `group`, `title` | The group shown; the tab reads "Compare · <title>". |
| `columns` | Per attempt: session id, letter, agent, worktree, base, running, files (`(path, FileSize)`), tests (text, failed), time, tokens. |
| `rows` | `FileRow { path, sizes: Vec<Option<FileSize>> }`, every file any attempt touched. |
| `pair` | The two columns the three-way view shows. |
| `file` | The open three-way view: path and three (name, text) panes. |

`FileSize` is `New(lines) | Changed { added, removed } | Deleted`, shown as "new", "+a −r",
"deleted"; `None` (untouched) shows "—".
