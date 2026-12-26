# Research: Between sessions

Tried or read on 2026-12-26 with `@agentclientprotocol/claude-agent-acp` 0.119.2 (Claude Code 2.1.357), `@agentclientprotocol/codex-acp`
2.14.1 and `agent-client-protocol` 5.9. "Tried" means run with real turns; "read" means read in the installed package.

## R1 — How a call gets back to the running Coris

**Decision**: MCP over ACP (`unstable_mcp_over_acp`, a feature of the crate Coris already has). A session request names a server
`{type: "acp", name: "coris", serverId}`; the agent sends each MCP request as `mcp/message` over the pipe that is already open, and Coris
answers it there. No port, no token, no program beside Coris, no new dependency.

**Tried** with Claude Code over version 1: `server/discover`, `tools/list` (both without a session), `tools/call` with `sessionId` and
`toolCallId`. Version 2 has the same request (read). Codex offers it only when its own server does (read; not signed in here).

An agent that takes it says so: `mcpCapabilities.acp`, in version 2 `session.mcp.acp`. One that does not gets no tools (edge case of the spec).

**Alternatives**: an HTTP server on 127.0.0.1 with a token (a secret on the way to another program, a port any program can call); a
helper program over stdio (needs a way back to Coris, so the same again). Both rejected.

## R2 — Which session a call comes from (FR-005)

**Decision**: a new random `serverId` each time a session is opened, kept in the driver's memory. The id says whose call it is; what the agent says
in `sessionId` is not used. **Tried**: two sessions of one process each used its own id. The id is taken out of the traffic log.

## R3 — Can a call wait for the user?

**Yes, with Claude Code.** Alone it gives up after 60 s ("The operation timed out.", with `$/cancel_request`). One notification
(`notifications/message`) for the call, sent at once, makes it wait on; 72 s were tried. **Decision**: Coris sends one for every call.

Codex has a time limit of its own that a notification does not move (read). When a call is cancelled, the step says that the time ran out
and nothing is delivered later, as the spec asks.

## R4 — The agent's own question before a tool

An agent asks through ACP before it calls a tool of a server. For Coris's own tools that would be two questions for one act.

**Decision**: the driver answers "allow once" to the agent's question when the call is one of Coris's tools and Coris gave its server to that
session. Nothing is allowed by this: the call then reaches Coris, which decides (FR-004). In a mode where the agent does not ask, the call
reaches Coris in the same way.

**Name clash, tried**: a server called `coris` in a repository's `.mcp.json` was not started; the one Coris passes wins. A server of the same
name in Coris's own settings is left out of the session, with that reason.

## R5 — Claude Code's own messages between sessions

**They work in sessions that Coris starts, and go around Coris.** Tried: a session called `ListAgents`, got the names of other sessions of the
computer, sent one a text with `SendMessage`, and that session began a turn by itself.

**Decision**: in every session request to Claude Code, `disallowedTools` gets `ListAgents` and `settings` gets `crossSessionInbound: "refuse"`.
**Tried**: the tool is gone, and the same text began no turn. `SendMessage` stays, as subagents need it. What is left: such a session
can still write to a Claude Code outside Coris whose name it was told; that one decides for itself.

## R6 — The quote in the message box

Since `037` a quote is text in the message box, not a block over it. **Decision**: the text from another session is put in as such a quote whose
first line names the source: `> From “Add refund endpoint” · Claude Code`. It can be edited, moved and removed as any text, a draft stays, and
the source goes to the agent with it (FR-002). The design draws a block with ×: recorded as a deviation.

## R7 — A message from a session in the transcript

**Decision**: the same entry as a sent message, with `from` in the message. The driver's work for a prompt (sending, failed, checkpoint, cursors) is
the same for both. Everything that takes such an entry for the user's looks at `from`: drawing, recall with ↑, Edit, the title of a new session,
the export. **Alternative**: an entry of its own; rejected, as each of those rules in the driver would stand twice.

The agent gets one line before the text, with the id it needs to answer:

    Message from another session, not from the user. Session: “Add refund endpoint” (Claude Code), id 1f0c….

So the text is never at the start of the prompt and "/compact" is no command (US3.4).

## R8 — A step in the sender's chat

**Decision**: an entry of its own, `Entry::Session`, written by Coris with what really happened, for every call. The agent's own report of the same
call (`toolCallId`) is not drawn beside it. An agent that gives no `toolCallId` shows both.

## R9 — Limits

| Limit | Value | Why |
|---|---|---|
| A message, a prompt | 20,000 characters | Read whole by the user before it goes; longer is refused, not cut |
| A name | 100 characters, one line | |
| Reading | the last 12 messages, at most 50 when asked, 40,000 characters | The newest are kept when it is too much, and the answer says so |
| Messages without the user | 10 for two sessions | The design; not a setting (FR-013) |
| Suggested tasks | 10 a turn | Edge case of the spec |

## R10 — Telling the sender later

A call is answered when the text was delivered, queued or kept. What happens after that (the user removes it from the queue; the session is archived; its
agent does not start) changes the step, and the agent gets it with the answer to its next call of one of these tools. Coris starts no turn for it.
