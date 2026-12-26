# Data model: See what a folder brings before trusting it (091)

Everything is in `coris_project::brings` unless said otherwise.

## Entry

`Entry { agent, kind, name, text, place, path, line, scripts, mark, key }`

| Field | Meaning |
|---|---|
| `agent` | `Claude`, `Codex` or `Coris` |
| `kind` | `Hook`, `Server`, `Program`, `Allows` (these run); `Skill`, `Instructions` (read only); `Unread` |
| `name` | Event and matcher, server, key, rule, or the skill's name |
| `text` | Command or address as shown: plain text, values as `***`, invisible characters made visible, cut in the middle |
| `place`, `line` | File, relative to the checkout or with "above this folder" / "main checkout" |
| `path` | The file itself, for opening it |
| `scripts` | Files of the checkout its command names (R6), for `guarded` |
| `mark`, `key` | R6. Skills have a mark too: it decides whether a session is opened again, never whether to ask |

`Unread`: a file that cannot be read or understood, a link out of the folder, or the rest beyond a limit. It counts
as something that runs. Its mark is of the bytes, or of name, target, size and time where these cannot be read.

## Contents

`Contents { entries, root, whole }` from `read(dir, folder, below)`. `folder`: the workspace folder, whose
`.coris/settings.json` counts in its worktrees too. `below`: the folders with skills found in the background. `root`: the
top of the checkout. `digest(agent)`: one hash of every mark that agent takes up.

## Answers (database, schema 20)

```sql
folder_contents(folder TEXT, mark TEXT, key TEXT, allowed INTEGER, at INTEGER, PRIMARY KEY (folder, mark))
```

`folder` is the canonical workspace folder, also for its worktrees; an added folder has its own. A row with an empty
`mark` says that the user saw the list, also when nothing in it ran; without any row the folder is "Not reviewed". `set_trusted(_,
false)` deletes the rows in the same transaction, as for `project_formatter`.

## Verdict

`judge(contents, answers, agent) -> Verdict`, a pure function over the entries that run for `agent` or for Coris:

| Verdict | When |
|---|---|
| `Ask` | At least one has no answer |
| `Without` | All have one, at least one was declined |
| `Allowed` | All are allowed, or there are none |

`changes(contents, answers, last) -> Changes { new, changed, gone }` for the question. `changed`: its key has a row,
its mark has none. The text before, and `gone`, come from `last`, the list this window saw before; without it `gone`
is empty.

## How answers change

| Pick | Effect |
|---|---|
| A trust question answered yes | Every entry that runs in the list shown: allowed |
| The switch in Settings on | Trust only, no rows |
| Allow Changes | Every entry that runs now: allowed, also those declined before |
| Start Without Them | Those without an answer: declined |
| Cancel | Nothing; the held messages of the user go back to the box, others stay in the queue, paused |
| Trust taken away | All rows of the folder deleted |

An entry of `Coris` that is not allowed makes that folder's layer count as `Folder { trusted: false }` in
`PermissionValues::combine` (US2.8).

## Per session, in memory (`coris_ui`)

- `opened`: whether the session was opened with what its folders bring, and the digest of each folder. When either
  differs, it is opened again before the next message.
- `asked`: the messages held, the failed one to send again, and whether the queue waits, while the verdict is `Ask`.
- `declined`: added folders whose contents were declined; the session does without them.
- `brought`: what the bar and the sidebar say.
- `let_go`: Coris closed the session to open it again, so its end is not shown as "Done".
