# Implementation Plan: MCP servers in a session

**Branch**: `feat/052-mcp-in-session` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Research**: `research.md` · **Data model**: `data-model.md` · **Contract**: `contracts/claude-code-acp.md` · **Check**: `quickstart.md`

## Summary

`/mcp` in the composer opens a popover of the session's MCP servers, including those Claude Code
loads itself from the folder's `.mcp.json`. Coris reads them through Claude Code's own `/mcp`, run
hidden (no turn in the chat, zero tokens, research R2), with the structured `system/init` the
adapter forwards when asked (`emitRawSDKMessages`). Sign in reuses the adapter's OAuth: `/mcp
reconnect <name>`, then the URL elicitation Coris already handles (`040` US5) is opened at once and
followed to Connected (R4). Coris never reads `.mcp.json` and never sees a token.

## Technical Context

**Language/Version**: Rust (pinned in `rust-toolchain.toml`)

**Primary Dependencies**: `agent-client-protocol` 5.9 (existing), `serde_json`, `gpui-kit` (UI
only). No new dependency.

**Storage**: none new. Live status is in memory per session; `SessionInfo.mcp` (`051`) is reused.

**Testing**: `cargo test`; fake agent (`coris_agent::testing`) gains `/mcp` answers, the
`_claude/sdkMessage` init notification, URL elicitations and the `mcpServerStatus` chunk; GPUI
window tests for the slash menu, popover and sign-in.

**Target Platform**: macOS and Linux desktop.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: popover filled within 2 s of Enter (SC-001); a hidden read is one local
command.

**Constraints**: no model tokens for `/mcp` (FR-002); no file of Claude Code read or written
(FR-007); nothing opened before a user click (Constitution III).

**Scale/Scope**: tens of servers per session.

## Approach

- **Core (`coris_agent::mcp::session`, new file)**: `LiveStatus`, `LiveSource`, `LiveServer`,
  `McpAction` (data-model.md); `parse_init(&Value) -> Option<Init>`; `parse_status_markdown(&str) ->
  BTreeMap<name, error>` (Failed group, tolerant: unknown shape gives empty); `tool_prefix(name)`;
  `live_servers(init, errors, passed) -> Vec<LiveServer>`. Unit tests with the exact Markdown and
  init captured in research R2.
- **Protocol (`acp.rs`)**:
  - `emitRawSDKMessages: [{type: "system", subtype: "init"}]` added to the `_meta.claudeCode` built
    for every session request (beside `051`'s `options.disallowedTools`).
  - A notification type for `_claude/sdkMessage` (derived `JsonRpcNotification`), mapped to
    `AgentUpdate::McpInit(Init)` when it is a `system/init`.
  - An `agent_message_chunk` whose `_meta.claudeCode.kind` is `mcpServerStatus` maps to
    `AgentUpdate::McpNotice(McpNotice)` instead of text.
- **Driver (`driver.rs`)**:
  - `SessionEvent::McpInit` and `SessionEvent::McpNotice` emitted to the UI (init is emitted while
    a hidden command runs too, since the hidden `/mcp`'s init is the point).
  - `Title` dropped while a hidden command runs, and before the first visible prompt of a session
    in which only hidden commands ran (R3). Test with the fake agent sending a title during `/mcp`.
  - No new command path: reads and actions use `hidden()` (`040`).
- **UI (`coris_ui`)**:
  - `composer.rs` `commands_menu`: with text starting `/mcp`, sections Slash commands, Customize,
    MCP servers in this session (US1.1). Enter or a pick on `/mcp` opens the popover and clears the
    text; `/mcp reconnect` runs the action and opens it.
  - `mcp_popover.rs` (new): list, filter, groups, footer, server page by state, Esc/back (US1–US2);
    per-session `LiveServers`, queued actions (“After this turn”), `PendingSignIn` (US3); reads on
    open, after each action, after `link_done`, and on every `McpInit`.
  - `question_card.rs` / link handling: a link request matching a `PendingSignIn` is accepted and
    opened, not drawn; any other “Authenticate with MCP server <name>” link gets the texts of
    `McpServers` card 1 (US4).
  - `chat.rs`: the `McpNotice` card at the top of the session (US5).
  - Settings, Output, Turn on in Settings: open `051`'s page with the server selected.
- **Docs**: `docs/ARCHITECTURE.md`, Agents › MCP servers: “In a session” (hidden `/mcp`,
  `system/init`, sign-in through URL elicitation, Coris never reads `.mcp.json`).

## Constitution Check

- **I** (core without GPUI): parsing, merging and the status model in `coris_agent`; the popover
  renders them and forwards actions. ✅
- **II** (tests): unit tests for parsing and merging; fake-agent tests for hidden reads, actions,
  title dropping, init and notices; window tests for menu, popover, sign-in, notice. ✅
- **III** (untrusted code): Coris starts no server for `.mcp.json` and approves none; a page opens
  only after the user's Sign in or Open click, and only http(s). ✅
- **IV** (credentials): OAuth runs in Claude Code; Coris sees the authorization URL only, never a
  token, and writes nothing. ✅
- **V** (protocols behind our types): `_claude/sdkMessage`, `_meta` and elicitation types stay in
  `acp.rs`; `mcp::session` takes plain `serde_json::Value`/strings. ✅
- **VI** (simplicity): no crate, trait or dependency; one new core file, one new view file; reuses
  `hidden()`, the link request path and `051`'s Settings page. ✅

Re-check after design: no change. Complexity Tracking empty.

## Project Structure

```text
crates/coris_agent/src/mcp/session.rs   new: live status model and parsers
crates/coris_agent/src/acp.rs           _meta, _claude/sdkMessage, mcpServerStatus chunks
crates/coris_agent/src/driver.rs        McpInit/McpNotice events, title dropping
crates/coris_agent/src/testing.rs       fake agent: /mcp, init, url elicitation, notice
crates/coris_ui/src/mcp_popover.rs      new: popover, server pages, sign-in, queued actions
crates/coris_ui/src/composer.rs         /mcp sections of the slash menu
crates/coris_ui/src/question_card.rs    sign-in link texts (card 1)
crates/coris_ui/src/chat.rs             failure notice (card 2)
docs/ARCHITECTURE.md                    MCP servers › In a session
```

## Complexity Tracking

None.
