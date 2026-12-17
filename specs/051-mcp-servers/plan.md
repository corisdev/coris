# Implementation Plan: MCP servers

**Spec**: `spec.md` · **Branch**: `feat/051-mcp-servers` · **Research**: `research.md` · **Data model**: `data-model.md` · **Contract**: `contracts/settings.md` · **Check**: `quickstart.md`

## Approach

- **Core (`coris_agent::mcp`, new module)**: `ServerEntry` parsing and validation, `merge(layers, folder) -> Vec<Server>` (User < Workspace < Folder, `enabled: false` overrides), `TrustKey`, `Status`, `${env:}` / `${input:}` resolution against the login environment, `launch_servers(servers, caps) -> (Vec<LaunchServer>, disallowed)`, and the probe (`probe(server, env) -> ProbeResult` on a background thread: stdio JSON-RPC, HTTP/SSE through `curl`, 30 s). Tool-call matching for turned-off tools (research R3). Tests with a fake stdio server (`coris-fake-mcp-server`, a `test-support` binary like `coris-fake-agent`) and fake `curl` answers.
- **Protocol (`coris_agent/src/acp.rs`)**: reads `mcpCapabilities` from `initialize` into `AgentCaps { mcp_http, mcp_sse }`; `LaunchServer` → `McpServer` on new, load, resume and fork; `disallowedTools` into `_meta.claudeCode.options` (merged with the meta already sent). The driver refuses a turned-off tool's permission request before the `Policy`. `SessionInfo.mcp: Vec<(name, fingerprint)>` saved with the session. Tests with the fake agent (it records the requests' `mcpServers` and `_meta`).
- **Trust (`coris_workspace::state`)**: schema 8, `mcp_trust (key, trusted_at)`; `trust_mcp(key)`, `is_mcp_trusted(key)`, `forget_mcp(key)`. Tests.
- **Settings (`coris_settings`)**: no new type; `mcp` stays a merged-at-every-level key read raw through `layer_value`. A test that `mcp.servers` is writable at every scope.
- **UI (`coris_ui`)**:
  - `mcp_view.rs` (new): Settings › MCP servers (list, detail, inline Output, Edit config, Uninstall with `dialog.rs`), nav entry after Agents in `settings_view.rs`.
  - `McpModel` (in `mcp_view.rs`, one per app): probes, logs and statuses by trust key; probes on page open, Add, Start, Restart and entry change; notifies views.
  - `palette.rs`: the Add server mode (four steps, as `clone_mode`), then the trust dialog (`dialog.rs`); command "MCP: Add Server" in the palette's command table.
  - `new_session.rs`: the MCP chips. `chat.rs`: the "Servers changed" bar above the composer, Reload session (existing reload path), ×.
  - Window tests per story.
- **Spec fixes (done)** (research R1, R6): Output opens inline in the detail card (no bottom panel); "Saved as" heads the JSON with the file's path.
- **Docs**: `docs/ARCHITECTURE.md` gains "MCP servers" under Agents (merge, trust table, probe, passing, R3 matching); the Dependencies table is unchanged.
- No new crate, dependency or trait.

## Constitution check

- **I** (core without GPUI): merging, trust keys, the probe and the ACP mapping are in `coris_agent` / `coris_workspace`; `mcp_view.rs` renders `McpModel` and forwards actions.
- **II** (tests): unit tests for merge, validation, resolution, trust keys, matching and the probe; fake-agent tests for what sessions receive; window tests for the page, Add server, chips and the bar.
- **III** (untrusted code): no server is probed or passed before its trust key is in `mcp_trust`; a project or workspace file can only add untrusted entries; changing the command, arguments, URL, `env` or `headers` re-asks.
- **IV** (credentials, 1.1.0): this spec stores no secret; `${env:}` values are resolved only into the child's environment and the ACP request, never logged (`Debug` masks them, server stderr is masked before it is kept), never shown. Keychain use is the later spec.
- **V** (protocols behind our types): `McpServer`, `McpCapabilities` stay in `acp.rs`; MCP JSON-RPC stays in `coris_agent::mcp`.
- **VI** (simplicity): no crate, no dependency; the probe is three requests on `serde_json`, `std::process` and `curl`.

No deviation; Complexity Tracking empty.
