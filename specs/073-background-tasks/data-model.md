# Data model: Background tasks (073)

All types are in `coris_agent` and have no protocol type in them.

## `BackgroundTask` (`tasks.rs`)

| Field | Type | Rules |
|---|---|---|
| `id` | `TaskId(String)` | the agent's; unique in the session |
| `owner` | `Option<String>` | the sub-agent's id, for its own tasks |
| `name` | `String` | the command, else the call's title; drawn as one line, whole in the tooltip |
| `kind` | `Command`, `Monitor`, `Other` | R3 |
| `call` | `Option<String>` | the tool call that has its card |
| `can_stop` | `bool` | the agent's `cancel` capability; false once ended |
| `state` | `TaskState` | below |
| `started_at`, `ended_at` | unix ms | never changed by a repeated report |
| `reason` | `Option<String>` | "exit code 3", or the agent's text |
| `stop_failed` | `bool` | draws "Could not be stopped"; cleared by the next Stop or the end |
| `output` | `TaskOutput` | not in the driver's copy |

## `TaskState`

```text
             Stop pressed            end reported
 Running ───────────────► Stopping ───────────────► Stopped(ByUser)
   ▲  │                      │
   │  │                      └── error, or 10 s ──► Running + stop_failed
   │  │
   │  ├── exit code 0, completed ─────────────────► Finished
   │  ├── other code, signal, failed ─────────────► Failed
   │  ├── cancelled ──────────────────────────────► Stopped(ByAgent)
   │  ├── end without a result, or off the list ──► Ended
   │  ├── Coris ended the session or process ─────► Stopped(ByUser)
   │  ├── the process exited by itself ───────────► NotKnown
   │  └── loaded from a saved session ────────────► Stopped(CorisClosed)
 (first report)
```

- An end state is final, with one exception: `Ended` takes a result that arrives later.
- An end for an unknown id makes the task, already ended.
- `Stopping` counts as running everywhere except on its own Stop button.

## `TaskOutput`

| Field | Rules |
|---|---|
| `bytes` | at most 1 MB (1,048,576); the front is cut after a line feed, or anywhere in a line longer than that |
| `cut` | something was dropped |
| `shared` | the agent has sent output, or can: false draws "does not share" |

`set` replaces (the agent sends a snapshot; one that only goes on from what is kept is an append),
`push` appends. `since(OutputPlace)` gives what came after a place, and whether it replaces what was
read before, so an open tab reads only what is new; `end()` is the place to go on from. `saved()` gives the last 200 lines, at
most 64 KB.

## `TaskList`

One per session, in order of start.

| Operation | Result |
|---|---|
| `apply(TaskChange)` | returns whether something visible changed |
| `running()` | newest first |
| `ended()` | last 10 that ended, newest first |
| `of_call(id)` | the card's task |
| `running_names()` | for the questions |
| `close(End)` | every running task, by cause |
| `take_unsaved()` | for `SaveState` |

Kept: every task with a card in the transcript, every running one, and the last 10 ended.

## Changed types

| Type | Change |
|---|---|
| `SessionEvent` | `Task(TaskChange)` |
| `Entry` | `SelfStarted { reason: Option<String>, at: u64 }`, `at` being where the turn's time counts from; an older Coris cannot read a session with it, as with earlier entries |
| `SavedSession` | `tasks: Vec<BackgroundTask>`, `#[serde(default)]` |
| `SavedRows` | `tasks: Vec<(String, Option<String>)>`; `None` deletes the row |
| `Timeouts` | `task_stop`: 10 s |
| `AgentInfo` | `reports_turns`: the agent says itself when it works (version 2) |

## Storage: schema 14

```sql
CREATE TABLE IF NOT EXISTS session_task (
  workspace_key TEXT NOT NULL,
  id            TEXT NOT NULL,   -- the session
  task          TEXT NOT NULL,
  json          TEXT NOT NULL,
  PRIMARY KEY (workspace_key, id, task)
);
```

Copied with a workspace saved under a new name and deleted with its session, as `session_file` is. A
session with no rows opens with no tasks.
