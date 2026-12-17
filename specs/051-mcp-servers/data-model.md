# Data model: MCP servers

All types live in `coris_agent::mcp` unless noted; none carries an ACP type (Constitution V).

## ServerEntry (one item of `mcp.servers`, as written)

| Field | Type | Rule |
|---|---|---|
| `name` | string | Required; `[A-Za-z0-9_-]+`; unique within one file |
| `command` | string | With `args`, `env`; excludes `url` |
| `args` | list of strings | Default empty |
| `env` | map string → string | Values may hold `${env:NAME}` / `${input:id}` |
| `url` | string | http or https; excludes `command` |
| `transport` | `"http"` \| `"sse"` | Default `http`; only with `url` |
| `headers` | map string → string | As `env` |
| `tools_off` | list of strings | Tool names |
| `enabled` | bool | Default true. An entry of only `name` + `enabled: false` turns a broader one off |

Invalid entries are kept as `Problem` rows ("Needs a command or a url.", "Duplicate name in <file>"), never passed.

## Level

`User` · `Workspace` · `Folder(root)`. `Folder(root)` is `coris_settings::Scope::Project(root)`; the UI says "Folder" as the design does. Merge order User < Workspace < Folder; for a name, the most specific entry with a `command` or `url` wins, then any more specific `enabled: false` turns it off.

## Server (merged, for one folder)

`entry`, `level`, `file` (path), `enabled`, `trust_key`, `trusted: bool`.

## TrustKey

`level` + folder root (for `Folder`) + `name` + `command` and `args`, or `url` + `env` and `headers` as written (sorted by name, unresolved). Stored as one string in `coris_workspace` table `mcp_trust (key TEXT PRIMARY KEY, trusted_at INTEGER)`. A different key means not trusted.

## Probe (per trust key, in memory)

```text
Unknown ─start→ Starting ─answer→ Running { tools: [Tool{name, description}], at }
                         ├─401→ NeedsSignIn
                         └─fail→ Failed { reason, at }
```

`log: Vec<String>` (stderr lines and protocol errors, last 500; resolved `${env:}` values masked as `***` before a line is kept).

## Status (what a row shows)

Off (not `enabled`) › Not trusted › Needs a value (`${input:}`) › Problem › the probe's state.

## LaunchServer (what a session gets)

`name`, `Stdio { command: absolute path, args, env: resolved }` or `Http/Sse { url, headers: resolved }`. Built per session from the folder's servers that are enabled, trusted, without problems, with every `${env:}` set, and accepted by the agent's capabilities. Converted to ACP only in `acp.rs`.

`disallowed: Vec<String>` = `mcp__<name>__<tool>` for every `tools_off`.

## SessionServers (saved with a session)

`Vec<(name, fingerprint)>`, fingerprint = hash of the LaunchServer without resolved values. Compared with the current list to draw "Servers changed: + a − b".
