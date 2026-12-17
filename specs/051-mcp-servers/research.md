# Research: MCP servers

## R1 · How servers reach an agent

- **Decision**: `session/new`, `session/load`, `session/resume` and `session/fork` carry `mcpServers` (`agent-client-protocol` 5.9, schema 1.25: `McpServer::{Stdio, Http, Sse}`). HTTP and SSE are sent only when `initialize` answered `agentCapabilities.mcpCapabilities.http` / `.sse`.
- **Rationale**: The protocol's own field; every agent must accept stdio. `McpServerStdio.command` is an absolute path, so Coris resolves the command on the login `PATH` the way it finds agents (`coris_agent::registry`), and a command not found fails the server ("npx was not found.").
- **Alternatives**: writing servers into each agent's own config (`.mcp.json`, Codex's `config.toml`): touches files the user owns, per agent. Rejected.

## R2 · Claude Code: tools to hide

- **Decision**: `_meta.claudeCode.options.disallowedTools = ["mcp__<server>__<tool>", …]` on every session request.
- **Rationale**: `claude-agent-acp` 0.117.1 (`dist/new-session-meta.d.ts`) documents `options.disallowedTools` as "merged with ACP's disallowedTools"; `createSession` reads it for new, load, resume and fork alike (`dist/v1/acp-agent.js` 8203, 8382). Its `initialize` answers `mcpCapabilities: { http: true, sse: true }`.
- **Alternatives**: deny each call when asked: Claude would still see the tool and spend tokens on it. Kept only for agents without such an option (R3).

## R3 · Other agents: tools turned off

- **Decision**: When a permission request is for a turned-off tool, the driver refuses it with the reason "Turned off in Settings › MCP servers", before the `Policy`. A call is matched by `_meta.claudeCode.toolName` when present, else by its title in the forms `mcp__<server>__<tool>`, `<server>/<tool>`, `<server>.<tool>` or `<server>: <tool>`.
- **Rationale**: ACP has no generic "hide tools"; the request is the one place Coris can act. An agent that calls an MCP tool without asking cannot be stopped by Coris; the spec's "refused when the agent asks" says so.
- **Risk**: Codex's title format is not verified (no `codex-acp` install here); the fake agent tests the listed forms. Recheck with the real adapter during the quickstart.

## R4 · Listing tools (the probe)

- **Decision**: A small MCP client in `coris_agent::mcp`, written on `serde_json` and `std::process`: `initialize` → `notifications/initialized` → `tools/list` (following `nextCursor`) → close. Stdio: newline-delimited JSON-RPC on the child's stdin/stdout, stderr kept as the log. HTTP (Streamable HTTP) and SSE: through the `curl` CLI, as `coris_workspace::updates::fetch` does, carrying `Mcp-Session-Id` between calls and reading a JSON or `text/event-stream` answer. 30 s for the whole probe, then the child is killed. A Folder server runs in that folder, a User or Workspace server in the workspace's first folder, as agents start servers in the session's folder.
- **Rationale**: Three requests do not justify `rmcp` (Tokio, `reqwest`, TLS); the repository keeps the network on CLIs (`docs/ARCHITECTURE.md`, Updates; Constitution VI).
- **Statuses**: answered → Running with its tools; HTTP 401 (or 403 with `WWW-Authenticate`) → Needs sign-in; spawn error "not found" → "<program> was not found."; exit → "Exited with code N: <last stderr line>"; timeout → "Did not answer in 30 s."; a line on stdout that is not JSON-RPC → "Not an MCP server: <line>".

## R5 · Where things live

- **Decision**:
  - Entries: `mcp.servers` in each settings layer, read raw with `SettingsStore::layer_value` and merged in `coris_agent::mcp` (as `permissions` does); written whole with `SettingsStore::write(scope, "mcp.servers", list)`.
  - Trust: SQLite table `mcp_trust` in `coris_workspace::state` (schema 8), like `trusted_folder`: never a settings layer (Constitution III).
  - Tool lists and logs: in memory, in `coris_ui`'s `McpModel` (one per app), keyed by the trust key.
  - What a session started with: `SessionInfo.mcp` (names and fingerprints), saved with the session.
- **Alternatives**: a new `coris_mcp` crate: one user (`coris_agent`) today; rejected (Constitution VI).

## R6 · Output without a bottom panel

- **Decision**: Coris has no bottom panel. Output opens the log under the selected server's buttons, in the detail card (mono 11.5, `#1d1f23`, 200 high, scrolling, newest at the bottom), and "Output" toggles it. Deviation recorded in the spec.
- **Alternatives**: a center tab for one log: heavier than the need.

## R7 · The Add server quick pick

- **Decision**: A mode of the existing palette (`palette.rs`), as its `clone_mode` (Clone Repository) already is: the same frame at the top of the window, title row with "Step N of 4", the input, then choices. The command "MCP: Add Server" opens it.
- **Alternatives**: a separate view: duplicates the palette's frame, focus and Esc handling.

## R8 · `${env:NAME}` and `${input:id}`

- **Decision**: `${env:NAME}` is replaced from the login environment (`coris_terminal::login_environment`, already held by `AgentSessions`) when a server is probed or passed. A missing variable fails the server with "NAME is not set.". `${input:…}` is recognised and marks the server "Needs a value · not supported yet" until the keychain spec. Values are resolved into the request and the child's environment only; `Debug` of a resolved server prints `***` for values.
