# Contract: what Coris uses of ACP (085)

`agent-client-protocol` 5.9, schema 1.25.0. No new feature flag. All of it stays inside
`coris_agent::acp`.

| Use | Version 1 | Version 2 |
|---|---|---|
| Declare boolean options | `clientCapabilities.session.configOptions.boolean = {}` | nothing to declare |
| Set an option | `session/set_config_option`, `configId`, `value` a string, or `type: "boolean"` and a boolean | the same, a string value with `type: "id"` |
| Speed, model settings | `category: "speed"`, `"model_config"` | the same |
| Account offered | `agentCapabilities.auth.status` | `capabilities.auth.status` |
| Read the account | `auth/status` → `{ state, accounts }` | the same |
| Account changed | `auth/status_update` (notification) | the same |
| Logout offered | `agentCapabilities.auth.logout` | `authMethods` is not empty |
| Log out | `logout` | `auth/logout` |
| Log in | `authenticate`, or the method's terminal arguments | `auth/login`, or the same |
| More folders offered | `sessionCapabilities.additionalDirectories` | `capabilities.session.additionalDirectories` |
| Pass them | `additionalDirectories` on `session/new`, `load`, `resume`, `fork`: always the whole list | on `session/new`, `resume`, `fork` |

## What Coris relies on

- A refused option answers with an error and changes nothing. The answer to a taken one holds all
  options, and only that answer counts as "taken".
- `session/resume` may name a session that is open; `cwd` has to be the session's own. An empty list
  of folders means none.
- After it the options may be back at their defaults: Coris applies its choices again.
- `state` values Coris does not know read as "not reported".
- `accounts` is for display. It is never saved, compared between runs or logged.

## The fake agent (`coris_agent::testing::Script`)

New: `options` (boolean and list, with category and description), `refuse_config`, `account`,
`logout` (works, fails), `folders`, `refuse_folders`, `resume_forgets_config`. Its record gets `auth/logout`, each
`set_config_option` before the `prompt` it belongs to, and the folders of every open request. Both
protocol versions play them.
