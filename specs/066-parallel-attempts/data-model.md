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
| `pair` | The two attempts the three-way view shows, by session id (R8). |
| `path`, `file`, `file_read` | The file clicked, its view (`Entity<CompareFile>`) once read, and the read that runs. |
| `reading`, `again` | A read of the worktrees is running; one more is needed after it (R8). |

`FileSize` is `New(lines) | Changed { added, removed } | Deleted`, shown as "new", "+a −r",
"deleted"; `None` (untouched) shows "—".

## CompareFile (`coris_ui::compare_file`, in memory, R6)

| Field | Meaning |
|---|---|
| `path` | The file, relative to the worktrees' roots. |
| `names` | "Base", then "<letter> · <agent>" of the pair. |
| `read` | `Result<Versions, String>`: `Versions.texts` (base, A, B with LF line endings; `None`: not in this version) and `Versions.chunks`; `Err`: why the file cannot be shown. |
| `panes` | `SyncedPanes` in the order Base, Current (A), Incoming (B). |

## SyncedPanes (`coris_ui::synced_panes`, shared with `MergeView`, R6)

The panes' `EditorState`s, the shared `coris_git::merge::Layout` their spacers read, and the scroll
offset they follow. It knows nothing of conflicts or decisions.

## Layout::of_chunks (`coris_git::merge`, R6)

`&[Chunk]` to `Layout`: one `Unit` per chunk, `conflict: None`, `rows` the longest of base, current
and incoming, the Result's lines empty. Every line of the three versions is in exactly one unit.
