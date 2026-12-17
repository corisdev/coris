# Data model: MCP servers in a session

Core types live in `coris_agent::mcp::session` (new file `crates/coris_agent/src/mcp/session.rs`);
none carries an ACP type (Constitution V). UI state lives in `coris_ui::mcp_popover`.

## LiveStatus

`Connected` · `Connecting` (`pending`) · `NeedsSignIn` (`needs-auth`) · `Failed` · `Off`
(`disabled`) · `Unknown(String)` (any other value, shown as written, plain text).

## LiveSource

`Passed` (a server of `SessionInfo.mcp`, by name: its level comes from `051`) ·
`ClaudeCode { from: Project | Own }` (`source` `project` → “from .mcp.json in <folder>”, anything
else → “from Claude Code's own settings”).

## LiveServer (one row)

| Field | From |
|---|---|
| `name` | `system/init` `mcp_servers[].name` (untrusted text) |
| `status` | `system/init` `mcp_servers[].status` |
| `source` | `source` and `SessionInfo.mcp` |
| `tools` | `system/init` `tools`, those with the server's prefix (research R2), prefix removed |
| `tools_off` | for a `Passed` server, its `051` entry's `tools_off` |
| `error` | `/mcp` Markdown, Failed group, by name; `None` if absent |
| `also_claude` | a `Passed` server whose name Claude Code also reported from its own source |

## LiveServers (per session)

`servers: Vec<LiveServer>`, `read_at: Option<Instant>`, `state: Idle | Reading | Failed(String)`.
Built by `live_servers(init, markdown, passed) -> Vec<LiveServer>`; a `system/init` of a normal turn
replaces `status`, `source` and `tools` and keeps `error`.

## McpAction

`Read` (`/mcp`) · `Reconnect(Option<name>)` (`/mcp reconnect [name]`) · `Enable(name)` ·
`Disable(name)` · `SignIn(name)` (= `Reconnect(name)` + a pending sign-in). `command(&self) ->
String` gives the text; every action but `Read` is followed by a `Read`.

## PendingSignIn (in `coris_ui`, per session)

`server`, `started` (Unix ms), `state: Asking | Waiting { request, url } | Refused { url }`; the
sign-in ends by being removed.

```text
Asking ─link request “Authenticate with MCP server <server>”→ Waiting (accepted, page opened)
Asking ─same request, not http(s)→ Refused (declined; address shown, not opened)
Waiting ─link_done→ removed, Read (notice “Signed in to <server> · N tools ready”)
Asking|Waiting ─Cancel or 10 min→ removed (row: Needs sign-in; an accepted link cannot be declined)
```

## McpNotice (session event)

`servers: Vec<String>`, `status: LiveStatus`, `error: Option<String>` (what the adapter said after “Its tools are unavailable in this session.”), from a
chunk whose `_meta.claudeCode.kind` is `mcpServerStatus`. Two or more servers with one error are
one notice (the adapter groups them already).

## Queued actions (in `coris_ui`, per session)

`Vec<McpAction>` run in order when the session turns idle; the row of each reads “After this turn”.
