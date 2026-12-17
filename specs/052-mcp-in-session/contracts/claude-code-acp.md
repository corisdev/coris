# Contract: what Coris uses of Claude Code's ACP adapter for `/mcp`

Version checked: `claude-agent-acp` 0.117.1 (research R1–R5). Everything here stays inside
`crates/coris_agent/src/acp.rs` (Constitution V); the rest of Coris sees `coris_agent` types.

## Session requests (`session/new|load|resume|fork`)

```jsonc
"_meta": {
  "claudeCode": {
    "options": { "disallowedTools": [ /* 051 */ ] },
    "emitRawSDKMessages": [ { "type": "system", "subtype": "init" } ]
  }
}
```

## Ext notification `_claude/sdkMessage` (agent → client)

```jsonc
{ "sessionId": "…",
  "message": { "type": "system", "subtype": "init",
               "mcp_servers": [ { "name": "docs", "status": "needs-auth", "source": "project" } ],
               "tools": [ "mcp__docs__search", "Read", … ] } }
```

Any other `message.type`/`subtype` is ignored. Unknown fields are ignored.

## `/mcp` (hidden `session/prompt`, one text block)

| Text | Effect |
|---|---|
| `/mcp` | Markdown list (groups Failed, Needs authentication, Connecting, Connected; `**Disabled:**` line) |
| `/mcp reconnect [<name>]` | Reconnects; for a `needs-auth` server, starts OAuth after the turn |
| `/mcp enable <name>` / `/mcp disable <name>` | Turns it on or off for the session |

Answer: `agent_message_chunk` text, `stopReason: end_turn`, zero tokens. A failed line:
`` - `name`: <error> `` (Markdown-escaped).

## Sign-in

- `elicitation/create` `{ mode: "url", sessionId, message: "Authenticate with MCP server <name>",
  url, elicitationId }` → Coris answers `accept` once the page is opened, `decline` on Cancel.
- `elicitation/complete { elicitationId }` when the server is connected.

## Failure notice

`agent_message_chunk` with `_meta.claudeCode = { kind: "mcpServerStatus", server | servers, status }`.
