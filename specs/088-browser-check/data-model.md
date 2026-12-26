# Data model: Browser check

## Saved with the transcript

`ToolCall` gains two fields, both left out of the JSON when empty, so older sessions read as before.

| Field | Type | Rule |
|---|---|---|
| `ToolCall.mcp` | `Option<McpCall>` | Set for a call of an MCP server (research R2) |
| `ToolCall.pictures` | `Vec<ToolPicture>` | In the order the agent sent them |

| Field | Rule |
|---|---|
| `McpCall.server`, `McpCall.tool` | As the agent names them |
| `McpCall.detail` | At most 500 characters, one line; empty when the input has no text |

| Field | Rule |
|---|---|
| `ToolPicture.mime` | As sent, at most 40 characters |
| `ToolPicture.bytes` | Size of the data; of the text's three quarters when it was not decoded |
| `ToolPicture.size` | Width and height in pixels, `None` when the head could not be read |
| `ToolPicture.at` | Unix milliseconds it came |
| `ToolPicture.data` | The file as sent, base64 when saved; `None` when `left_out` is set. Never in `Debug` |
| `ToolPicture.left_out` | `TooLarge`, `Broken`, `Kind`, `TooMany` (in one call), `Old` (dropped later) |

`Old` is set by the conversation when a new picture takes the session past the limits of R6: the oldest lose their data first, and their
entries count as changed, so the saved session shrinks too.

## Kept on this computer

`mcp_browser(key TEXT PRIMARY KEY)` in the state database: `trust_key` of a server the user marked. Written by "Trust and add" of the
Browser entry and by "Use one I have…"; removed with the server.

## Worked out, never kept

**The browser of a session's folder**: the first server that is on, has no problem, is marked, and has a tool left on.

**What a press of "Check in Browser" shows**, with the request always put into the message box first:

| Found | Shows |
|---|---|
| The agent takes no servers | The card, with that said and only "Close" |
| No browser server | The card with "Add Browser…", "Use one I have…", "Not now" |
| One that is not trusted | "“browser” is not trusted yet", "Review and Trust…" |
| One that cannot start (`McpLaunch.left_out`) | "MCP server “browser” failed to start", its reason, "Settings" |
| One that can | Nothing more. "Servers changed" stands there by itself when the session has not got it yet |

**The request**: `Open http://localhost:<port> in the browser, try what you changed, and report what works and what does not.` The
message box holds it when one of its lines is exactly this text.

## Kept while the window is open

| Where | Field | Meaning |
|---|---|---|
| `RunningCommand` | `listening` | Its port accepted a connection last time |
| `SessionView` | `check: CheckState` | The card or its list, the line about the app |
| `CheckState.app` | `Ended { name, code }` or `Silent { name, port }` | Goes with the next message, with its ×, or with Run Again |
| `AgentSessions` | decoded pictures | The 16 used last |

`Ended` comes when a command ends by itself during a turn that looks at it: the message that began the turn, or a call in it, holds
`localhost:<port>`. `Silent` comes when a call in the turn fails with a refused connection to the port of a command that still runs.
"web is not running" is not kept: it shows while the message box holds the request for a port Coris gave to a command of this working copy
that does not run.
