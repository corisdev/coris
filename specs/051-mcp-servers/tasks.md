# Tasks: MCP servers

**Input**: `specs/051-mcp-servers/` (`spec.md`, `plan.md`, `research.md`, `data-model.md`, `contracts/settings.md`, `quickstart.md`). Tests first within each task group (Constitution II).

## Phase 1: Setup

- [X] T001 Fake stdio MCP server for tests, like `coris-fake-agent`: a `test-support` binary answering `initialize`, `tools/list` (two pages through `nextCursor`), with modes (by argument) for exit with stderr, no answer, a non-JSON line, and printing its environment to stderr, in `crates/coris_agent/src/bin/coris-fake-mcp-server.rs` and `crates/coris_agent/Cargo.toml`
- [X] T002 Fake agent records each session request's `mcpServers` and `_meta`, and can announce `mcpCapabilities` (`http`, `sse`) and send a permission request with a given title, in `crates/coris_agent/src/testing.rs`

## Phase 2: Foundational (core model, every story needs it)

- [X] T003 Tests then code: parse and validate `ServerEntry` (data-model.md `ServerEntry.name`, `.command`, `.args`, `.env`, `.url`, `.transport`, `.headers`, `.tools_off`, `.enabled`), problems "Needs a command or a url." and "Duplicate name in <file>", in `crates/coris_agent/src/mcp.rs` (new module, `pub mod mcp` in `lib.rs`)
- [X] T004 Tests then code: `merge(layers, folder)` by `Level` (data-model.md `Level`), the most specific entry winning, `enabled: false` turning off a broader one, in `crates/coris_agent/src/mcp.rs`
- [X] T005 Tests then code: `TrustKey` (data-model.md `TrustKey`; a changed `env` or `headers` value changes the key) and `Status` order (data-model.md `Status`), in `crates/coris_agent/src/mcp.rs`
- [X] T006 Tests then code: `${env:NAME}` resolution against a given environment, "NAME is not set.", `${input:…}` → Needs a value, `Debug` masking resolved values, `mask(line, resolved)` replacing every resolved value with `***`, in `crates/coris_agent/src/mcp.rs`
- [X] T007 [P] Tests then code: schema 8 table `mcp_trust (key, trusted_at)`, `trust_mcp`, `is_mcp_trusted`, `forget_mcp`, migration from 7, in `crates/coris_workspace/src/state.rs`
- [X] T008 [P] Test: `mcp.servers` is read raw with `layer_value` and written with `write` at User, Workspace and Project scopes, other keys and comments kept, in `crates/coris_settings/src/layers.rs` tests

## Phase 3: User Story 1 - See and switch servers in Settings (P1) 🎯 MVP

**Goal**: the page lists every server with level, transport, command or URL, status and switch.
**Independent test**: servers in the user and a folder file → rows match; the switch writes `enabled` in the right file.

- [X] T009 [US1] Tests then code: the probe (research R4): stdio `initialize` → `notifications/initialized` → `tools/list` with cursor, stderr as log (data-model.md `Probe`), 30 s timeout, failures "<program> was not found.", "Exited with code N: <line>", "Did not answer in 30 s.", "Not an MCP server: <line>", the child started in its folder (data-model.md `Level`), stderr lines masked with `mask` before kept (a test where the fake server prints its environment), using T001, in `crates/coris_agent/src/mcp/probe.rs`
- [X] T010 [US1] Tests then code: HTTP and SSE probe through `curl` (Mcp-Session-Id, JSON or event-stream answers, 401/403 → Needs sign-in), with a fake `curl` on `PATH`, in `crates/coris_agent/src/mcp/probe.rs`
- [X] T011 [US1] `McpModel`: servers per folder from the settings store, statuses, probes on a background executor when the page opens and on entry change (FR-006), logs by trust key, in `crates/coris_ui/src/mcp_view.rs`
- [X] T012 [US1] Window tests: nav entry "MCP servers" after Agents on every Settings page; the rows and the state table; the switch writes `enabled` at the entry's level; empty list shows only "Add server…", in `crates/coris_ui/src/mcp_view.rs` tests
- [X] T013 [US1] The page: header, scope note, "Add server", INSTALLED card, rows (54 high, selected bar), switch, row actions, footer, in `crates/coris_ui/src/mcp_view.rs`, `crates/coris_ui/src/settings_view.rs`, `crates/coris_ui/src/theme.rs`; icon `server` in `crates/coris_ui/src/assets.rs`

## Phase 4: User Story 2 - The selected server (P1)

**Goal**: details, tools with ticks, which agents get it, Saved as.
**Independent test**: untick a tool → struck through, "N of M on" drops, `tools_off` written.

- [X] T014 [US2] Window tests: detail card per state (main action, Restart, Output, more), the error box, tool ticks writing `tools_off`, the empty-tools lines, "which agents get it" from the agents' capabilities, Saved as JSON with the file path, Edit config, Uninstall with confirm, in `crates/coris_ui/src/mcp_view.rs` tests
- [X] T015 [US2] The detail card (360 wide), tools card, agents line, Saved as, more menu, Uninstall through `crates/coris_ui/src/dialog.rs`, Edit config opening the file at the entry, in `crates/coris_ui/src/mcp_view.rs`

## Phase 5: User Story 4 - Trust (P1)

**Goal**: nothing starts before it is trusted.
**Independent test**: a folder file adds a server → Not trusted, no process; Trust… → starts; changed args → Not trusted again.

- [X] T016 [US4] Tests: `McpModel` never probes an untrusted server; a changed command needs trust again; trust stored only in `mcp_trust`, in `crates/coris_ui/src/mcp_view.rs` tests
- [X] T017 [US4] The trust dialog ("Trust and start “name”?", command or URL in mono, "Open config", Cancel, "Trust and start"), Trust… on the row and in the detail, in `crates/coris_ui/src/mcp_view.rs`

## Phase 6: User Story 3 - Add a server (P1)

**Goal**: four steps, then trust, then it starts.
**Independent test**: "MCP: Add Server" → npm package → name → User → Trust and start → entry in the user file, row Starting then Running.

- [X] T018 [US3] Tests then code: entry from a kind and input (npm → `npx -y`, pip → `uvx`, Docker → `docker run -i --rm`, URL must be http(s)), default name from package, command or host, name rules (data-model.md `ServerEntry.name`), in `crates/coris_agent/src/mcp.rs`
- [X] T019 [US3] Window tests: the four steps and their titles, hints and "Step N of 4"; filtering step 1; empty input and duplicate name do not continue; Workspace only with a workspace file; Esc cancels; Trust and start writes, selects and probes, in `crates/coris_ui/src/palette.rs` tests
- [X] T020 [US3] The Add server mode of the palette (as `clone_mode`), the command "MCP: Add Server", "Add server" and "Add server…" opening it, in `crates/coris_ui/src/palette.rs`, `crates/coris_ui/src/mcp_view.rs`

## Phase 7: User Story 5 - Sessions get the servers (P1)

**Goal**: agents receive the folder's trusted, enabled servers.
**Independent test**: fake agent records a stdio server with absolute command, args and resolved env; HTTP only when announced.

- [X] T021 [US5] Tests then code: `launch_servers(servers, caps, env)` (data-model.md `LaunchServer`): enabled, trusted, no problem, every `${env:}` set, transport accepted, command resolved to an absolute path on the login `PATH`; `disallowed` names, in `crates/coris_agent/src/mcp.rs`
- [X] T022 [US5] Tests with the fake agent: `mcpServers` on new, load, resume and fork; HTTP/SSE dropped without the capability; `_meta.claudeCode.options.disallowedTools` merged with the meta already sent; `SessionInfo.mcp` saved (data-model.md `SessionServers`), in `crates/coris_agent/src/lib.rs` tests
- [X] T023 [US5] `mcpCapabilities` read from `initialize`; `LaunchServer` → `McpServer`; meta; `SessionInfo.mcp`, in `crates/coris_agent/src/acp.rs`, `crates/coris_agent/src/lib.rs`
- [X] T024 [US5] Tests then code: a permission request for a turned-off tool (research R3 title forms and `toolName`) is refused before the `Policy` with "Turned off in Settings › MCP servers", in `crates/coris_agent/src/driver.rs`
- [X] T025 [US5] `coris_ui` builds the session's servers from `McpModel` and the login environment when it starts, loads, resumes or forks a session, in `crates/coris_ui/src/agent_sessions.rs`
- [X] T026 [US5] Window tests then code: New session's MCP chips (`server` icon, name, folder in brackets), in `crates/coris_ui/src/new_session.rs`

## Phase 8: User Story 6 - Output (P2)

**Independent test**: a failing server → Output shows its stderr; Output again closes it.

- [X] T027 [US6] Window tests then code: Output from the row and the detail opens the inline log (200 high, newest at the bottom, last 500 lines) and toggles, in `crates/coris_ui/src/mcp_view.rs`

## Phase 9: User Story 7 - Settings changed while a session is open (P2)

**Independent test**: open session, turn a server off → "Servers changed: − name"; Reload session keeps the transcript; × hides until the next change.

- [X] T028 [US7] Tests then code: diff of `SessionInfo.mcp` with the current list → added and removed names, in `crates/coris_agent/src/mcp.rs`
- [X] T029 [US7] Window tests then code: the bar above the composer, Reload session through the existing reload path, × dismissed until the list changes, in `crates/coris_ui/src/chat.rs`, `crates/coris_ui/src/agent_sessions.rs`

## Phase 10: Polish

- [X] T030 Edge cases: an unparsable file named on the page, read-only file disabling writes with "Read-only file", the page following file changes, in `crates/coris_ui/src/mcp_view.rs` tests
- [X] T031 `docs/ARCHITECTURE.md`: "MCP servers" under Agents (merge, trust table, probe, passing, R3 matching)
- [X] T032 Quality gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`); a visual shot of Settings › MCP servers compared with `SettingsMcp.dc.html`; walk `quickstart.md`
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

- Phase 1 and 2 before every story. T007 and T008 are independent of T003–T006.
- US1 (T009–T013) before US2, US4, US3 and US6 (they extend the page and `McpModel`).
- US4 before US3 (Add ends in the trust dialog) and before US5 (only trusted servers are passed).
- US5 before US7 (the bar compares what a session got).
- Order: Setup → Foundational → US1 → US2 → US4 → US3 → US5 → US6 → US7 → Polish.

## Parallel opportunities

- T001 ∥ T002; T007 ∥ T008 ∥ T003–T006.
- Within US1: T009 ∥ T010 (same file, separate functions: do in sequence if editing together).
- After US1: US2 (detail) ∥ US6 (Output) are separate parts of `mcp_view.rs` but the same file, so keep them sequential; US5's core tasks T021–T024 can run beside US2/US3 UI work.

## Implementation strategy

- MVP: Setup, Foundational, US1, US4 and US5: servers listed, trusted and passed to sessions, edited by hand in the settings file.
- Then US2 and US3 (no JSON editing needed), then US6 and US7.
