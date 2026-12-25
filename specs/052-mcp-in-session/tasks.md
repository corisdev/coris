# Tasks: MCP servers in a session

**Input**: `specs/052-mcp-in-session/` (`spec.md`, `plan.md`, `research.md`, `data-model.md`, `contracts/claude-code-acp.md`, `quickstart.md`). Tests first within each task (Constitution II). Requires `051` merged (`SessionInfo.mcp`, `mcp_view.rs`, `_meta.claudeCode.options`).

## Phase 1: Setup

- [X] T001 Fake agent: offers `mcp` in its commands; answers `/mcp`, `/mcp reconnect [name]`, `/mcp enable|disable <name>` with Markdown in the adapter's format (research R2, `contracts/claude-code-acp.md`) from a scripted server list it mutates (disable → disabled, enable/reconnect → connected or needs-auth); sends `_claude/sdkMessage` with `system/init` (`mcp_servers`, `tools`) at the start of every turn when the session request asked for it; can send a URL elicitation “Authenticate with MCP server <name>” after a reconnect of a needs-auth server and `elicitation/complete` when told; can send an `agent_message_chunk` with `_meta.claudeCode.kind = "mcpServerStatus"`; can send a title during a turn; in `crates/coris_agent/src/testing.rs`

## Phase 2: Foundational (core model and protocol, every story needs it)

- [X] T002 [P] Tests then code: `LiveStatus` from the agent's strings, `Unknown` kept as written (data-model.md `LiveStatus`); `parse_init(&Value)` reading `mcp_servers[].name/status/source` and `tools`, ignoring other messages and unknown fields; `tool_prefix(name)` turning every character outside `[A-Za-z0-9_-]` into `_` (research R2: `claude.ai Claude Docs` → `mcp__claude_ai_Claude_Docs__`); in `crates/coris_agent/src/mcp/session.rs` (new, `mod session` in `crates/coris_agent/src/mcp.rs`)
- [X] T003 [P] Tests then code: `parse_status_markdown(&str)` giving the error per failed server from the Failed group (Markdown escapes removed), empty for an unexpected shape, using the exact answers captured in research R2, in `crates/coris_agent/src/mcp/session.rs`
- [X] T004 Tests then code: `live_servers(init, errors, passed)` building data-model.md `LiveServer.name`, `.status`, `.source` (`LiveSource`: `Passed` by `SessionInfo.mcp` name, else `ClaudeCode { Project | Own }`), `.tools` (prefix removed), `.tools_off` (from the `051` entry), `.error`, `.also_claude`; a later init replacing status, source and tools and keeping the error (data-model.md `LiveServers`); in `crates/coris_agent/src/mcp/session.rs`
- [X] T005 Tests then code: `McpAction` (data-model.md `McpAction`) and `command()` giving `/mcp`, `/mcp reconnect [name]`, `/mcp enable <name>`, `/mcp disable <name>`; `SignIn(name)` giving the reconnect text; in `crates/coris_agent/src/mcp/session.rs`
- [X] T006 Tests then code: session requests (new, load, resume, fork) carry `_meta.claudeCode.emitRawSDKMessages = [{type: "system", subtype: "init"}]` beside `051`'s `options.disallowedTools` (`contracts/claude-code-acp.md`); a notification type for `_claude/sdkMessage` mapped to `AgentUpdate::McpInit` for a `system/init`; a chunk with `_meta.claudeCode.kind = "mcpServerStatus"` mapped to `AgentUpdate::McpNotice` (data-model.md `McpNotice`) instead of text; in `crates/coris_agent/src/acp.rs`
- [X] T007 Tests then code (fake agent): `SessionEvent::McpInit` and `SessionEvent::McpNotice` emitted, `McpInit` also while a hidden command runs; a `Title` dropped while a hidden command runs and before the first visible prompt of a session in which only hidden commands ran (research R3); a hidden `/mcp` adds nothing to the conversation and its usage is zero; in `crates/coris_agent/src/driver.rs` and `crates/coris_agent/src/driver/tests.rs`

## Phase 3: User Story 1 - See the session's servers with `/mcp` (P1) 🎯 MVP

**Goal**: `/mcp` lists the session's servers, `.mcp.json` ones included, without a turn.
**Independent test**: fake agent with four servers (User, `.mcp.json`, Claude Code's own, failed) → `/mcp` + Enter → groups and statuses match; the agent received no visible prompt.

- [X] T008 [US1] Per-session `LiveServers` state (data-model.md `LiveServers.servers`, `.read_at`, `.state`) held by the shell: filled on `SessionEvent::McpInit`, refreshed by a hidden `/mcp` when the popover opens (init + Markdown errors through T004); a read failing or taking more than 5 s keeps the last list with “Not updated · Retry”; in `crates/coris_ui/src/mcp_popover.rs` (new, `mod mcp_popover` in `crates/coris_ui/src/lib.rs`)
- [X] T009 [US1] Window tests: typing “/mcp” shows Slash commands, Customize and MCP servers in this session with statuses; Enter on `/mcp` clears the text, opens the popover, sends no prompt; Customize opens Settings › MCP servers; a server row opens its page; Esc closes (or goes back from a page); in `crates/coris_ui/src/mcp_popover.rs` tests
- [X] T010 [US1] The slash menu's `/mcp` sections (US1.1: headings, rows 30 high, status dot and label, `arrow-up-right`), Enter/pick on `/mcp` opening the popover instead of sending, in `crates/coris_ui/src/composer.rs`
- [X] T011 [US1] The popover (US1.2–6 and the status table): 520 wide above the composer, title, Add server (opens `051` Add server), ×, “Filter servers…” focused and filtering, groups Workspace / User / Folder: <name> / Claude Code with counts, rows with status and `chevron-right`, scroll past 330, footer “N passed to this session · set when it starts” and “MCP settings”, close on Esc or outside click, in `crates/coris_ui/src/mcp_popover.rs` and `crates/coris_ui/src/theme.rs`

## Phase 4: User Story 2 - A server's page (P1)

**Goal**: a server's details and session actions in the popover.
**Independent test**: open a connected server, “Turn off for this session” → row Off, the agent's next init lists none of its tools; no settings file changes.

- [X] T012 [US2] Window tests: the page by state (Connected with tools “N of M” and struck-through ones, Needs sign-in, Failed with the error, Off in Settings, Off for this session, Claude Code from `.mcp.json` and from its own settings); Reconnect, Turn off/on for this session run the matching hidden command then a hidden `/mcp`; no settings file written; Settings, Output and Turn on in Settings open `051`'s page with the server selected (Output open); `/mcp reconnect` from the menu reconnects all and opens the popover; in `crates/coris_ui/src/mcp_popover.rs` tests
- [X] T013 [US2] The server page (US2.1–4): back, name, “<status> · <level>”, transport and command or URL, tool chips, texts and buttons by state, actions through `McpAction` (data-model.md `McpAction`) and `hidden()`, links into `crates/coris_ui/src/mcp_view.rs` selection and Output, in `crates/coris_ui/src/mcp_popover.rs`
- [X] T014 [US2] Queued actions (data-model.md “Queued actions”): while a turn runs the list shows “Updated <time> ago”, an action is queued with “After this turn” on its row and runs in order when the session turns idle, then a read; window test with the fake agent mid-turn; in `crates/coris_ui/src/mcp_popover.rs`

## Phase 5: User Story 3 - Sign in from the popover (P1)

**Goal**: Sign in → browser → Connected, tools usable in the same session.
**Independent test**: fake agent's `docs` needs sign-in; Sign in → link request opened at once (recorded opener), “Waiting for you in the browser…”; `elicitation/complete` → Connected with tools and the notice “Signed in to docs · N tools ready”; the next prompt's init lists `mcp__docs__…`.

- [X] T015 [US3] Window tests: the flow above; Cancel stops waiting and the row reads Needs sign-in; 10 minutes stops waiting; a non-http(s) address is shown, not opened, with “Coris opens only http and https pages.”; Sign in during a running turn still answers the request as it arrives; the session ending stops the wait; in `crates/coris_ui/src/mcp_popover.rs` tests
- [X] T016 [US3] `PendingSignIn` (data-model.md `PendingSignIn.server`, `.started`, `.state` and its transitions): Sign in runs `McpAction::SignIn`; the session's next link request whose message is “Authenticate with MCP server <server>” is accepted and opened through the existing open-URL path, not drawn as a card; “Signing in…” on the row; Cancel, “Open the page again”, the address under the text; on `link_done` a hidden `/mcp` and the notice; in `crates/coris_ui/src/mcp_popover.rs` and the link request routing in `crates/coris_ui/src/agent_sessions.rs`

## Phase 6: User Story 4 - Sign-in asked when a session starts (P2)

**Goal**: an unrequested “Authenticate with MCP server <name>” link reads as `McpServers` card 1.
**Independent test**: the fake agent asks at session start; the card shows the texts; nothing opens until “Open sign-in page”; Not now leaves Needs sign-in; 10 minutes fold it to “Not signed in · Sign in”.

- [X] T017 [US4] Window tests for the above, in `crates/coris_ui/src/question_card.rs` tests
- [X] T018 [US4] Link card texts for an MCP sign-in (“<name> needs you to sign in”, “Its tools stay off in this session until you do. The page opens in your browser.”, “Open sign-in page”, “Not now”, “Waiting for the browser… · Cancel”, “Signed in to <name> · N tools ready”, folded “Not signed in · Sign in” starting US3), in `crates/coris_ui/src/question_card.rs`

## Phase 7: User Story 5 - A server failed in a session (P2)

**Goal**: `McpServers` card 2 at the top of the session.
**Independent test**: the fake agent sends an `mcpServerStatus` chunk for `pg` → the notice with its error, Reconnect, Output, Settings; Reconnect → “Reconnected pg · 3 tools”; nothing of it is in the conversation text.

- [X] T019 [US5] Window tests for the above, two servers in one notice (“2 MCP servers failed to start”, “The tools of a and b …”), in `crates/coris_ui/src/chat.rs` tests
- [X] T020 [US5] The notice from `SessionEvent::McpNotice` (data-model.md `McpNotice.servers`, `.status`, `.text`): card at the top of the session, Reconnect through `McpAction::Reconnect` then a read, “Reconnected <name> · N tools”, Output and Settings as US2, in `crates/coris_ui/src/chat.rs`

## Phase 8: User Story 6 - Agents without `/mcp` (P3)

**Goal**: the popover still lists what Coris passed.
**Independent test**: a fake agent not offering `mcp` → popover lists `SessionInfo.mcp` with “Status not reported by <agent>”, no session actions, no `/mcp` slash entries.

- [X] T021 [US6] Window test and code: without `mcp` in the session's commands, build the list from `SessionInfo.mcp`, no status, no Reconnect or Turn off for this session, no Slash commands section; New session (no session yet) lists the servers that will be passed with “N will be passed when it starts”; in `crates/coris_ui/src/mcp_popover.rs` and `crates/coris_ui/src/composer.rs`

## Phase 9: Polish

- [X] T022 Edge cases: names and errors shown as plain text (a name with Markdown and a URL stays literal); a server passed by Coris and also from Claude Code listed once with “Also loaded by Claude Code”; the open popover following a new init within a second; a reloaded session replays no `/mcp` turn; in `crates/coris_ui/src/mcp_popover.rs` tests
- [X] T023 `docs/ARCHITECTURE.md`: Agents › MCP servers › “In a session” (hidden `/mcp`, `system/init` through `emitRawSDKMessages`, sign-in through URL elicitation, Coris never reads `.mcp.json`, titles dropped)
- [X] T024 Visual: `shot` example gains a `/mcp` popover view in `crates/coris_ui/examples/shot.rs` and `crates/coris_ui/src/visual.rs`; compare with `Main.dc.html` @ `78be485` (again at `7c0beff` in T029)
- [X] T025 Quality gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`); walk `quickstart.md` with the real adapter, recording in research R1 whether `.mcp.json` still loads without approval
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Phase 10: Design sync `7c0beff` (MCP panel: add, sign in, reconnect)

**Independent test**: as spec US1b and US1.7, US2.2.

- [X] T026 Statuses as the design draws them (US1.7): one function for label, color and hollow dot from the server, the sign-in and a reconnect running; the popover, its pages and the slash menu use it; in `crates/coris_ui/src/mcp_popover.rs`
- [X] T027 Reconnecting (US2.2): the servers a run reconnects read “Connecting…” until it ends; a failed server's page shows “Reconnecting in this session… If it fails again, the error comes back here.” in place of its buttons; window test; in `crates/coris_ui/src/mcp_popover.rs`
- [X] T028 Add server form (US1b): `McpPage::Add`, Type switch, Name, Command or URL, Save to (the places of `crates/coris_ui/src/mcp_view.rs` `mcp_places`), note, Cancel and “Trust and add” or “Add”; writing and trusting shared with `051`'s Add server; the row and footer “Added · reload to use”; window tests; in `crates/coris_ui/src/mcp_popover.rs` and `crates/coris_ui/src/mcp_view.rs`
- [X] T029 Visual: `chat=mcp-add` in `crates/coris_ui/src/visual.rs`; compare with `Main.dc.html` and `McpComposer.dc.html` @ `7c0beff`

## Dependencies

- `051` merged before everything.
- T001 before T007 and every window test. T002 ∥ T003; T004 after T002–T003; T005 independent; T006 before T007.
- Phase 2 before every story. US1 (T008–T011) before US2, US3 and US6 (they extend the popover).
- US2 before US3 (Sign in lives on the server page). US4 and US5 need only Phase 2 and T008.
- Order: Setup → Foundational → US1 → US2 → US3 → US4 → US5 → US6 → Polish.

## Parallel opportunities

- T002 ∥ T003 ∥ T005 (separate functions; same new file, so merge carefully or do in sequence).
- After US1: US4 (`question_card.rs`) ∥ US5 (`chat.rs`) ∥ US2/US3 (`mcp_popover.rs`): different files.
- T023 ∥ T024 at the end.

## Implementation strategy

- MVP: Setup, Foundational, US1: `/mcp` shows whether `.mcp.json` loaded, with statuses, at zero tokens.
- Then US2 and US3 together: the user's goal (sign in, then Claude uses the tools in the same session).
- Then US4, US5, US6 and Polish.
