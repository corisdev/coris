# Research: MCP servers in a session

Checked on `claude-agent-acp` 0.117.1 (Claude Agent SDK 0.3.341) with a one-shot ACP client on
2026-12-17: `initialize` (elicitation `form` and `url`), `session/new` in a folder whose
`.mcp.json` holds a stdio server with a missing command and an HTTP server that needs OAuth, then
`session/prompt` of `/mcp reconnect spike-http`, `/mcp disable spike-missing` and `/mcp`.

## R1 · Claude Code loads `.mcp.json` by itself

- **Finding**: The adapter starts Claude Code with `settingSources: ["user", "project", "local"]`.
  Both servers of `.mcp.json` were loaded **without any approval** and reported with
  `source: "project"`; a claude.ai connector came with `source: "claudeai"`.
- **Decision**: Coris reads nothing of `.mcp.json` (spec FR-007). Servers whose `source` is not
  one Coris passed are listed under “Claude Code”; `project` reads “from .mcp.json in <folder>”,
  any other source “from Claude Code's own settings”.
- **Risk**: A later Claude Code may ask for approval in SDK mode; such a server would then be
  absent from the list (spec edge case). The quickstart rechecks it.
- **Rechecked 2026-12-17** (adapter 0.117.1): `.mcp.json` still loads without approval (three
  servers: a failed command, an unreachable HTTP one, one that never answers and stays
  "Connecting"). A hidden `/mcp` before any message gets its own `system/init` first, so the
  list fills without a prompt. `session/load` afterwards replays only the real turn: no `/mcp`
  message, no "/mcp" title.

## R2 · Where the structured status comes from

- **Finding**:
  - `/mcp` is answered locally: `stopReason: end_turn`, every token count 0. Its answer is Markdown
    (`mcp-command.js` `formatMcpStatus`): a summary line, groups **Failed**, **Needs
    authentication**, **Connecting**, **Connected**, a **Disabled:** line; a failed server's line is
    `` - `name`: <error> ``, a connected one's `` - `name`: N tools ``.
  - With `_meta.claudeCode.emitRawSDKMessages: [{ "type": "system", "subtype": "init" }]` on the
    session request, every turn (the `/mcp` ones included) first sends the ext notification
    `_claude/sdkMessage` holding `system/init`: `mcp_servers: [{ name, status, source }]` and
    `tools: [ "mcp__<server>__<tool>", … ]`.
  - `system/init` is the state **at the start** of the turn: after `/mcp disable x` it still read
    `failed`; the next `/mcp` read `disabled`.
- **Decision**: Status, source and tool names come from `system/init`; the error of a failed server
  comes from the `/mcp` Markdown (the only place it is given), matched by name, and is left empty
  when the Markdown does not look as expected. A read is a hidden `/mcp` (`040` R6 mechanism,
  `driver.rs` `hidden`). An action (`/mcp reconnect|enable|disable <name>`) is followed by one more
  hidden `/mcp`, whose `system/init` is the state after the action. Every normal turn also refreshes
  the list from its own `system/init`, for free.
- **Tool names**: Claude Code builds the prefix from the server name with every character outside
  `[A-Za-z0-9_-]` turned into `_` (`claude.ai Claude Docs` → `mcp__claude_ai_Claude_Docs__`).
  Coris groups `tools` by that prefix.
- **Alternatives**: Markdown only: no tool names, no source. `system/init` only: no error text, and
  no way to read without a turn. A new adapter extension method: not offered by 0.117.1.

## R3 · Side effects of a hidden `/mcp`

- **Finding**:
  - `/mcp` is in the adapter's `REPLAY_HIDDEN_COMMANDS`: a loaded session does not replay it.
  - It is **not** in `LOCAL_ONLY_COMMANDS`, so the adapter's titling sees it: the first one set the
    title to “/mcp”, and a few seconds later Claude Code's own titling sent
    “MCP server connection status”.
  - The adapter announces `promptQueueing`: a prompt sent while a turn runs is queued into that turn.
- **Decision**:
  - The driver drops a `Title` that arrives while a hidden command runs, and every `Title` before
    the session's first visible prompt when only hidden commands ran. Claude Code's own history may
    still name such a session from `/mcp`; recorded as a known limit.
  - Hidden commands stay refused while a turn runs (`HiddenError::Busy`, existing). The popover
    shows the last list read with “Updated <time> ago”; actions are queued in `coris_ui` and run
    when the session turns idle (spec edge case “After this turn”).

## R4 · Sign-in

- **Finding**: `/mcp reconnect <name>` on a `needs-auth` server answers “Couldn't reconnect …
  needs-auth”, ends the turn, then (adapter `afterDelivery`) sends `elicitation/create` with
  `mode: "url"`, `message: "Authenticate with MCP server <name>"`, the authorization URL and an
  `elicitationId` (`mcp-oauth-<uuid>`). Claude Code listens on a localhost callback; the adapter
  polls the status each second and sends `elicitation/complete` once the server is `connected`,
  giving up after 10 minutes. A `decline` answer stops it. Coris never sees a token.
- **Decision**: Coris already receives URL elicitations as `QuestionBody::Link` (`040` US5) and
  `elicitation/complete` as `link_done`. For a sign-in started from the popover, `coris_ui` holds a
  pending sign-in (session, server, started at); the next link request of that session whose
  message is “Authenticate with MCP server <name>” for that server is accepted and opened at once
  (the Sign in click is the consent, spec US3.2), and is not drawn as a card. Any other such request
  is drawn as the link card with the texts of `McpServers` card 1 (spec US4). On `link_done`, Coris
  runs a hidden `/mcp`; Connected with its tools gives the notice “Signed in to <name> · N tools
  ready”. Cancel declines the request; after 10 minutes Coris stops waiting as the adapter does.
- **Only http(s)**: as `040` FR edge case; the page is opened with the existing open-URL path.

## R5 · Failure notices

- **Finding**: For servers Coris passed, the adapter reports a failed start once per session as an
  `agent_message_chunk` (Coris does not announce notice support) with
  `_meta.claudeCode: { kind: "mcpServerStatus", server | servers, status }`. Servers from Claude
  Code's own settings are left to `/mcp`.
- **Decision**: `acp.rs` maps a chunk with that `_meta` to a session event `McpNotice { servers,
  status, text }` instead of conversation text; `coris_ui` draws `McpServers` card 2 at the top of
  the session. Reconnect runs `/mcp reconnect <name>` hidden, then a hidden `/mcp`.

## R6 · Agents without `/mcp`

- **Decision**: “Offers `/mcp`” is “`mcp` is in the session's commands” (the same test
  `HiddenError::Unsupported` uses). Otherwise the popover is built from the session's
  `SessionInfo.mcp` (`051`, what Coris passed), without status, and the pages have no session
  actions.

## R7 · The popover in the UI

- **Decision**: The slash menu (`composer.rs` `commands_menu`) gains the three sections when the
  text starts with `/mcp`. The popover is a composer popover like the context popover
  (`context_panel.rs`): its own file `mcp_popover.rs`, rendering `coris_agent` state and forwarding
  actions. Settings links reuse `051`'s `mcp_view.rs` selection (`select`, `open_output`).
