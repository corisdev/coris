# Implementation Plan: Subagents

**Spec**: `spec.md` · **Branch**: `feat/049-subagents`

## Approach

- **Protocol (`coris_agent/src/acp.rs`)**: `ClientCapabilities::subagents`; `convert_update` maps `SubagentUpdate` to `AgentUpdate::Subagent(SubagentPatch)` and `SessionMessage` (text only) to `AgentUpdate::Message { sender, recipient, text }`. Agent and thought chunks carrying `_meta.claudeCode.parentToolUseId` (`037` path) become `Update::SubagentChunk`.
- **Driver**: `children: HashMap<acp child id, (root SessionId, parent child id)>` filled by `subagent_update` (also while a hidden replay runs). An update of a child is rewritten for its root: tool calls get `parent = child`, agent chunks become `Update::SubagentChunk`, the rest is dropped; it goes straight to `apply` (no remote turn, no hidden capture). Permissions, questions and file requests of a child resolve to the root. `AgentCommand::StopSubagent { session, subagent }` and `StopSubagents { session }`: `conn.cancel(child)` when the child can be cancelled, else `cancel(root)`.
- **Conversation**: `Subagent` gains `task`, `state: Option<SubagentState>`, `cancel`, `returned`, `messages`; `Update::Subagent { id, parent, task, kind, state, cancel }` upserts the tool call; `Update::SubagentPrompt`, `SubagentReturned`, `SubagentChunk`. `ToolCall::subagent_state()` reads the reported state or the call's status; `Conversation::subagents()`, `subagent_waiting(id)`, `steps_of(id)` (was `calls_of`). Saved copies: `cancel_pending` turns a running subagent Unknown.
- **UI**: `subagents.rs` (new view module) draws the block, the group header, the pane and the Agent map; `chat.rs` hides a subagent's calls and permission rows and draws the block in place of its call; side chat's slot shows the pane when one is open (`AgentSessions::subagent_pane`). `sessions.rs` row count and list. `composer.rs` chip replaces `subagents_popup`; `ComposerMenu::AgentMap`.
- No new crate, dependency or trait. `docs/ARCHITECTURE.md`: the agent section gains the child session routing.

## Constitution check

I: routing and state stay in `coris_agent`; views render them. II: driver tests with the fake agent (`Step::Child`, `Step::Notify`), window tests for the views. III: a child's permission request is asked like any other, never auto-approved. V: the draft's types stay in `acp.rs`. No deviation.
