# Contract: core API and what agents are told (091)

## `coris_project::brings`

| Function | Does |
|---|---|
| `read(dir, folder, below) -> Contents` | Reads files as data. Starts nothing, connects nowhere, writes nothing |
| `read_own(folder) -> Contents` | Only `.coris/settings.json`, for the policy |
| `find_below(dir) -> Vec<PathBuf>` | Folders below with `.claude/skills`; for a background thread |
| `judge`, `coris_allowed`, `changes` | Pure |
| `Contents::{runs, for_agent, digest}` | The entries that run, those of one agent, one hash of them |
| `guarded(contents) -> Vec<String>` | Paths in the checkout that must ask before an edit (R5) |

## `coris_workspace::StateStore`

`folder_answers(folder) -> Answers`, `trust_with(folder, marks)` (trust and marks in one transaction),
`answer_contents(folder, marks, allowed)`; `set_trusted(_, false)` deletes.

## `coris_agent`

- `McpLaunch`: `restricted` stays; new `guarded: Vec<String>`, and `brings`, which the driver asks right before it opens a
  session (R7).
- `Spawn`: `restricted: BTreeSet<PathBuf>` becomes `trust: BTreeMap<PathBuf, bool>`.
- `Policy`: new `guarded: Vec<PathBuf>`. An edit of a guarded path, or of a file of the list in R5, is `Ask` where it
  would be `Allow`. Deny and restricted folders come first.

### Claude Code, `_meta.claudeCode.options`, folder allowed

```json
{ "settings": {
    "crossSessionInbound": "refuse",
    "hooks": { "ConfigChange": [ { "matcher": "project_settings|local_settings|skills",
      "hooks": [ { "type": "command", "command": "exit 2" } ] } ] },
    "permissions": { "ask": [ "Edit(**/.claude/settings.json)", "Edit(**/.claude/settings.local.json)",
      "Edit(**/.claude/skills/**)", "Edit(**/.claude/commands/**)", "Edit(**/.claude/agents/**)",
      "Edit(**/.mcp.json)", "Edit(**/.codex/**)", "Edit(**/.agents/**)", "Edit(**/.coris/settings.json)",
      "Edit(**/<guarded>)" ] } } }
```

Folder restricted, or "without": `"settingSources": ["user"]` and neither of the two.

### Codex, `CODEX_CONFIG`

`projects.<path>.trust_level` is `"trusted"` or `"untrusted"` for each folder and each worktree with a session.
Other keys the user has there stay.

## `AgentSessions` (`coris_ui`)

| Function | Does |
|---|---|
| `set_answers(map)`, `set_below(map)` | From the shell, as `set_policies` |
| `review(id) -> Option<&Review>` | What waits for the user's answer, for the bar and the dialog |
| `answer_review(folder, answer)` | Goes on for every session of the folder that waits |

Event `ReviewNeeded(id)`. `waiting()` counts such a session, oldest first.
