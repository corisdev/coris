# Research: Browser check

Everything below was tried or read on 2026-12-26 with `@playwright/mcp` 0.0.88, `@agentclientprotocol/claude-agent-acp` 0.119.2 and
`@agentclientprotocol/codex-acp` 2.14.1. "Tried" means run; "read" means read in the installed package.

## R1 — Do the agents pass a tool's picture on?

**Yes, both, but not in the same place.**

| Agent | Where | How known |
|---|---|---|
| Claude Code | `content` of the finished call: text, then `{type: image, mimeType, data}` | Tried over version 1 with a real turn: `image/png`, 9,044 characters. Version 2 renders with the same function (read) |
| Codex | Only `rawOutput`: `{result: {content: […MCP blocks…]}, error}`. The call has no `content` at all | Read. Not tried: it needs a signed-in Codex |

**Decision**: `acp::v1::tool_fields`, which version 2 shares, reads `raw_output.result.content` when a call has no `content`. This also
brings the text of every MCP call of Codex into the chat, which today shows none.

**Alternatives**: reading `raw_output` always; rejected, since Claude Code fills both and the output would stand twice.

A picture given by an address is already turned into the text `[image: <address>]` by Claude's adapter. A block with an address and no
data becomes the same text in Coris (spec, edge case).

## R2 — What a call is named

Claude Code: `name` = `mcp__browser__browser_navigate`, title `browser: browser_navigate`, `rawInput` = the arguments, first `{}` and
then whole. Codex: no `name`, title `browser: browser_navigate`, kind `execute`, `rawInput` = `{server, tool, arguments}`.

**Decision**: `ToolCall.mcp = {server, tool, detail}`, filled from either form. `detail` is the first of `url`, `text`, `element`,
`key`, `query` in the arguments, else their first text. An address is shown without `http://`. The row reads `browser · navigate`: a tool's
name loses the server's name in front of it. The kind of such a call is `Other`, so that a group does not say "Ran 3 commands" for
Codex. The kind of a *permission* is left as the agent says it, so the rules of `015` are not touched (FR-007).

## R3 — Does the server end with the session?

**Yes.** Tried: two sessions in one process of Claude's adapter had one server each. `session/close` for the first ended its server
within the 3 s waited and left the other. When the adapter ended, none was left. The server itself ends, with its window, 55 ms after its
input closes. Codex closes the thread (`thread/unsubscribe`, read); whether its server ends then or with the process was not tried.

So the deviation for design card 12 stays: Coris closes the session and starts nothing itself.

## R4 — What the server does by itself

- It opens Chrome when that is installed. **It downloads nothing**: without a browser the call fails with
  `Browser "firefox" is not installed; … Run \`npx @playwright/mcp install-browser firefox\` to install` (tried). The agent gets this
  text and can offer to run it; that is a command like any other and asks. Coris adds nothing.
- It writes snapshots and screenshots into `.playwright-mcp/` of the folder the agent works in, with a `.gitignore` of its own, so they do
  not show under Changes (tried). The site's page says so.
- `browser_take_screenshot` with a `filename` returns **no** picture (tried). That is User Story 3, scenario 4.
- Nothing listening gives a failed call with `net::ERR_CONNECTION_REFUSED at http://localhost:55858/` (tried). Claude's adapter escapes
  errors as Markdown, so the text arrives as `ERR\_CONNECTION\_REFUSED` (read). Firefox says `NS_ERROR_CONNECTION_REFUSED`, WebKit
  "Could not connect".

## R5 — Options that reach real accounts

`--extension`, `--user-data-dir`, `--cdp-endpoint`, `--endpoint`, `--storage-state`, and `--config`, whose file can hold any of
them. Each has an environment variable too: `PLAYWRIGHT_MCP_EXTENSION`, `…_USER_DATA_DIR`, `…_CDP_ENDPOINT`, `…_STORAGE_STATE`,
`…_CONFIG` (read).

**Decision**: both forms are looked for, `--x v` and `--x=v`, in servers the user marked as browser and in any whose command names
`playwright`. For others these names mean other things. No text ever says that a server is safe.

## R6 — Limits for pictures

| Limit | Value | Why |
|---|---|---|
| Kinds | PNG, JPEG, WebP, GIF (its first picture) | What tools return; first picture only, so an animation cannot fill the memory |
| Data | 10 MB each | Checked on the length of the text before it is decoded. A full page of 1280 × 720 took 6 to 25 KB |
| Size | 50 million pixels, 20,000 on a side | Read from the head of the file before the picture is decoded |
| In one call | 8 | |
| In one session | the newest 100, and 50 MB | One rule for the running and the saved session |
| Decoded at once | 16 in a window | A decoded 1280 × 720 takes 3.5 MB; 50 would take 180 MB (SC-006) |

The head is read with the crate `image`, which is already in the workspace and in the lock file with every one of these kinds through
GPUI. **Alternative**: reading the four headers by hand; rejected, more code for the same.

## R7 — Where a picture is kept

**In the call's entry**, base64 in its JSON row. `070` writes only entries that changed, so a picture is written once. **Alternatives**: files
beside the database (a second thing to clean up and to copy with a fork) or a table of their own (a new schema for one field).

## R8 — Does the app listen?

A connection to `127.0.0.1`, then `::1`, closed at once: Vite listens on `localhost`, which can be the second alone. Asked every
500 ms until it answers and every 3 s after that, off the interface's thread, only while the command runs. Nothing is written to the
connection (FR-003).

## R9 — An agent that takes no servers

Version 1 obliges every agent to take servers over stdio. In version 2 it says so (`session.mcp.stdio`). A new `caps.mcp_stdio` holds
it, and only the offer reads it.

## R10 — The mark of a browser

A table `mcp_browser(key)` beside `mcp_trust`, with the same key: level, file, name, command, arguments, environment. A changed command
is another key, so mark and trust go together. State schema 17.
