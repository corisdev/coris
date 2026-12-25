# Data model: Session options, account and folders (085)

Core types live in `coris_agent` unless said otherwise. No protocol type is in them.

## Agent option: `ConfigChoice` (extended, saved with the session)

| Field | Change | Meaning |
|---|---|---|
| `kind` | + `Speed`, `ModelSetting` | From the category. `Other` never shows |
| `description: Option<String>` | new | The agent's text, also why it is not possible |
| `switch: bool` | new, default false | A boolean; `values` are `false` and `true` |

- `is_faster()`: `Speed`, and on, or not at its first value.
- Names are cut at 60 characters and descriptions at 200, as plain text (FR-007).
- Sessions saved before have neither new field and read as before.

## Choice

`Choice { option, value, name, kind, kept }`: `name` is what a refusal calls it, `kept` marks one the
session had before, which stops a message only for a model. In the draft: a list per agent, for as long as the draft
is open. Order when sent: model, effort, then the agent's order.

Per session in the driver:

```text
Settled ──set──▶ Applying(queue, held message?) ──all taken──▶ Settled, message sent
                        └──refused / gone──▶ Settled (last reported options),
                                             ChoiceRefused { name, reason, message }
```

## Last known options (state database, schema 15)

`agent_options(agent_id TEXT PRIMARY KEY, json TEXT NOT NULL)`: the `ConfigChoice`s of the four
kinds. No folder, no path, nothing about the account.

## Agent account (memory only)

| Type | Fields |
|---|---|
| `AccountState` | `LoggedIn(Vec<Account>)`, `LoggedOut`, `NotReported` |
| `Account` | `label`, `description`, `name`, `email`, `organization`; no `Serialize`, `Debug` prints none of them |
| `AgentInfo` | + `account: bool`, `logout: bool` |

`Notice::LoginNeeded` gets `done` (saved, default false): the agent was logged in since.

`coris_ui::windows::AgentAccount`: a global, agent id → `AccountState` and what it offers, removed when the agent's last
process ends.

## Session folders

| Field | Where | Rule |
|---|---|---|
| `SessionInfo.extra_folders: Vec<PathBuf>` | saved, default empty | Real paths, in order, none twice, none inside the session's own folder or another added one |
| `Driver.folders` | driver | Per session, the added ones that are trusted and exist; `Driver::roots` puts the working directory first |
| `Session.folder_change` | driver | The list waiting for the turn and background tasks to end |

```text
Same ──SetFolders──▶ Waiting ──turn and tasks over──▶ Reopening ──ok──▶ Same (new list)
                       └─Cancel─▶ Same                   └─failed─▶ Same (old list, notice)
```

Opened from saved state: folders that are gone or not trusted are left out and named in a line.

## Typed command

`OwnControl`: `Model`, `Login`, `Logout`, `Folders`. `/model`, `/effort` and `/fast` all open the
model menu.
