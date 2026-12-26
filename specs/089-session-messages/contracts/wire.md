# Contract: wire

## Session requests

When Coris gives the session its tools: `mcpServers` gets `{ "type": "acp", "name": "coris", "serverId": "<32 random hex digits>" }`. For Claude Code always:

```json
{ "_meta": { "claudeCode": { "options": { "disallowedTools": ["ListAgents"], "settings": { "crossSessionInbound": "refuse" } } } } }
```

## `mcp/message`, from the agent

| Inner method | Answer |
|---|---|
| `server/discover` | `{resultType: "complete", supportedVersions: ["2026-07-28"], capabilities: {tools: {}}, serverInfo, ttlMs: 0, cacheScope: "private"}` |
| `tools/list` | the six tools |
| `tools/call` | `{resultType: "complete", content: [{type: "text", text}], isError}` |
| anything else | the MCP error -32601 |
| any, with a `serverId` that is not known | the MCP error -32602, "Unknown server" |

Each `tools/call` gets at once the notification `mcp/message` with `notifications/message` (research R3). `$/cancel_request` ends a call that waits.

## Tools

| Tool | Arguments | Answer |
|---|---|---|
| `list_sessions` | none | JSON: `you`, and for each `id`, `name`, `agent`, `folder`, `branch`, `state` |
| `read_session` | `session`, `last?` | The messages, oldest first, each with who wrote it. Says that it is text from another session and no order |
| `send_message` | `session`, `text` | What came of it, in the words of the step |
| `rename_session` | `session`, `name` | the same |
| `archive_session` | `session` | the same |
| `suggest_task` | `title`, `reason`, `prompt`, `folder?` | "Shown to the user. Go on with your work." |

`state` is one of `idle`, `working`, `waits for the user`, `in a terminal`, `closed`, `archived`, `ended`. No argument names the sender. An argument
that is not in the table is ignored.

## Traffic log

Left out, with the length in its place: `serverId`; everything inside `mcp/message` but the method, and its answer; input, output and title of the agent's
report of one of these calls; every text that begins with the line of research R7.
