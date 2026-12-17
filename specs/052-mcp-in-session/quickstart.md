# Quickstart: check `/mcp` in a session end to end

Prerequisites: `051` merged; Claude Code's adapter found and signed in; a folder open whose
`.mcp.json` holds:

```json
{ "mcpServers": {
  "broken": { "command": "/nonexistent/mcp" },
  "notion": { "type": "http", "url": "https://mcp.notion.com/mcp" }
} }
```

1. **Loaded by Claude Code** (R1): start a Claude Code session in the folder, type `/mcp`, Enter.
   Expect: the popover opens within 2 s, nothing appears in the chat, the session title is
   unchanged; group “Claude Code (N)” lists `broken` (Failed) and `notion` (Needs sign-in), each
   “from .mcp.json in <folder>”. `ps` shows no process Coris started for them.
2. **Error** (R2): open `broken`: “ENOENT: no such file or directory …”, Reconnect, Output, Settings.
3. **Sign in** (R4): open `notion` → Sign in. Expect: the browser opens Notion's authorization page,
   the page reads “Waiting for you in the browser…”. Finish in the browser. Expect: Connected with
   its tools as chips, a notice “Signed in to notion · N tools ready”. Ask Claude to use a Notion
   tool: it calls `mcp__notion__…` in the same session, no reload.
4. **Cancel**: `/mcp reconnect notion` after signing out of it (or another OAuth server), Cancel →
   Needs sign-in again.
5. **Turn off for this session**: on `notion` → the row reads Off; ask Claude to list its MCP
   tools: none of `notion`. Turn on for this session → Connected again. No settings file changed
   (`git status`, user `settings.json`).
6. **During a turn** (R3): ask Claude something long, open `/mcp` meanwhile: “Updated <time> ago”;
   Reconnect reads “After this turn” and runs once the turn ends.
7. **Reload** (R3): reload the session: no `/mcp` turn appears in the replayed transcript.
8. **Failure notice** (R5): add in Settings a User server `{ "name": "bad", "command":
   "/nonexistent/x" }`, trust it, start a new session: the notice “MCP server “bad” failed to start”
   sits at the top; Reconnect retries it.
9. **Another agent** (R6, if Codex is installed): `/mcp` lists only the servers Coris passed, no
   status, no session actions.
10. **Recheck R1** on each adapter update: if `.mcp.json` servers stop loading without approval,
    record it in research R1; Coris must still not approve them.

Automated: `cargo test -p coris_agent mcp::session`, `cargo test -p coris_agent driver::tests::mcp`,
`cargo test -p coris_ui mcp_popover`.
