# Implementation Plan: Chat bubble, composer and the Context popover

**Spec**: `spec.md` · **Branch**: `feat/048-chat-context`

## Approach

- **Core (`coris_agent`)**: `ContextReport` gains `mcp_tools: Vec<(server, tool, tokens)>` in place of the per-server sums the panel used, `skills: Vec<(name, tokens)>`, and `Category::{McpInstructions, McpToolsDeferred, SystemToolsDeferred}`; `Category::deferred()` tells the "—" rows apart. `squares`, `tool_usage`, `ToolUsage`, `context_tip`, `Tip` and `McpServerUsage` lose their last use and go. A `compact_count(tokens)` formatter ("48.2K") lives beside the report.
- **UI (`coris_ui`)**: `context_panel.rs` is rewritten as the popover (`context_popover.rs` would be a rename only; the file keeps its name). `AgentSessions::open_context` / `close_context` / `refresh_context` stay; `ContextTab` and the filter go. The ring in `composer.rs` is a `canvas` arc. `chat.rs` loses `usage_button` and its popover; `ComposerMenu::Usage` goes.
- **New session**: two icons (`message-square`, `terminal`) and `shield` join `icon_assets!` (lucide SVGs, as the other extras).
- No new crate, dependency or trait. Architecture unchanged; `docs/ARCHITECTURE.md` names the context panel only through spec `040`, which stays.

## Constitution check

I (core without GPUI): parsing stays in `coris_agent`. II (tests): parser tests on the fixture, window tests for the popover, ring, bubble and new-session composer. III (untrusted code): `/context` is local, never during a turn. No deviation.
