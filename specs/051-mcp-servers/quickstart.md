# Quickstart: check MCP servers end to end

Prerequisites: Node.js (for `npx`), Claude Code's adapter found (Welcome reads Found), a folder open.

1. **Add from Settings**: Settings › MCP servers › Add server → npm package → `@modelcontextprotocol/server-everything` → name `everything` → User → Trust and start. Expect: the row goes Starting… then Running with "N of N tools"; the user `settings.json` has the entry; nothing else in the file changed.
2. **Untick a tool** (`echo`): the row reads "N−1 of N tools"; `tools_off` is written.
3. **Session**: New session lists `everything` under MCP. Ask Claude "list your MCP tools": `echo` is absent, the others present.
4. **Trust from a project file**: add `{ "name": "local", "command": "node", "args": ["server.js"] }` to the folder's `.coris/settings.json`. Expect: "Not trusted", not in New session, no `node` process started (`ps`). Trust… → it starts.
5. **Changed bar**: with the session from step 3 open, turn `everything` off. Expect: "Servers changed: − everything", Reload session restarts it with the transcript kept.
6. **Failure**: a server `{ "name": "pg", "command": "uvx", "args": ["postgres-mcp"], "env": { "DATABASE_URL": "${env:NOT_SET_HERE}" } }`. Expect: Failed to start, "NOT_SET_HERE is not set.", Output shows it, the value of any set variable never appears.
7. **Other agent** (Codex, if installed): an HTTP server is left out when Codex does not announce HTTP; "which agents get it" says so. A turned-off tool's call is refused with "Turned off in Settings › MCP servers" (research R3 risk: note the title format seen).

Automated: `cargo test -p coris_agent mcp`, `cargo test -p coris_workspace mcp_trust`, `cargo test -p coris_ui mcp`.
