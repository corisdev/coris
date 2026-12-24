# Feature Specification: MCP servers in a session

**Feature Branch**: `feat/052-mcp-in-session` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-17

**Status**: Draft

**Input**: User description: a folder's `.mcp.json` is read by Claude Code itself, not by Coris. Typing `/mcp` in the composer opens a popover listing the session's servers; a server that needs it can be signed in from there; once signed in, Claude can use its tools in the same session. This is the `052` part of `051`'s split: `/mcp` in the composer, what a running session reports per server, sign-in asked from a session, a server that failed in a session (Reconnect), Reconnect and Turn off for a session.

**Design reference**: `shoaldev/shoal-design` @ `7c0beff`. Screens: `Main.dc.html` (the slash menu with “/mcp” typed, the MCP servers popover, its server pages and its Add server form; the same in `Tasks.dc.html` and `Timeline.dc.html`), `McpComposer.dc.html` (the six composer states), `McpServers.dc.html` cards 1 “Sign in from a session” and 2 “A server failed to start” (cards 3 and 4 are `051`). Changelog entries “/mcp in the composer” and “MCP panel: add, sign in, reconnect” (2026-12-17).

**Depends on**: `051` (servers passed to sessions, Settings › MCP servers, its Output).

## Clarifications

### Session 2026-12-17

- Q: Should Coris read a folder's `.mcp.json`? → A: No. Claude Code reads `<folder>/.mcp.json` and its own settings when a session starts. Coris shows those servers in the session, under “Claude Code”, and acts on them through the agent; it never reads, writes or approves them itself.
- Q: Where does the list come from? → A: From the agent's own `/mcp` (status, reconnect, enable, disable), run in the background: no message in the chat, no turn, no model tokens (design changelog). An agent without `/mcp` shows only the servers Coris passed, without live status.
- Q: Where does sign-in happen? → A: In the browser, through the agent's request to open a page (`040` US5, links from MCP servers). The agent keeps the token; Coris never sees, stores or shows it (Constitution IV).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See the session's servers with `/mcp` (Priority: P1)

In a Claude Code session in a folder with `.mcp.json`, the user types `/mcp` and sees every server the session has, where it comes from and whether it works, without sending anything to the agent.

**Why this priority**: Without it the user cannot tell whether `.mcp.json` was loaded, which is the reason for this spec.

**Independent Test**: With the fake agent reporting four servers (one from Coris's User level, one from `.mcp.json`, one from Claude Code's user settings, one failed), type `/mcp` and Enter; the popover lists them by group with their statuses, and the agent received no prompt.

**Acceptance Scenarios**:

1. **Given** the composer, **When** the user types “/mcp”, **Then** the slash menu above it shows “SLASH COMMANDS” (`/mcp` “Manage MCP servers” with ↵, `/mcp reconnect` “Reconnect servers that are not connected”), “CUSTOMIZE” (“MCP servers” with “Settings › MCP servers: add, browse, tools” and an `arrow-up-right`, opening Settings › MCP servers) and “MCP SERVERS IN THIS SESSION” with a row per server: name (`#d7dae0`) and its status (dot 7 and label, 12.5, muted). Rows are 30 high.
2. **When** the user picks `/mcp` or presses Enter on it, **Then** the composer text is cleared, nothing is sent to the agent, and the MCP servers popover opens above the composer (520 wide, background `#2c313a`, border `#3e4452`, radius 10).
3. The popover has the title “MCP servers” (14, semibold), “Add server” (`plus`, opens the Add server form, US1b), × (closes), the field “Filter servers…” (focused, filters by name as the user types), then the servers grouped, each group headed by its name and count (“Workspace (2)”, “User (2)”, “Folder: api (1)”, “Claude Code (1)”). A row holds the name, the status and `chevron-right`; the list scrolls past 330 high. The footer reads “N passed to this session · set when it starts” and “MCP settings”.
4. The groups: the levels of `051` for the servers Coris passed (Workspace, User, Folder: <name>), then “Claude Code” for the servers the agent loaded itself (its own settings and the folder's `.mcp.json`).
5. Picking a server in the slash menu opens the popover at that server's page (US2).
6. Esc or a click outside closes the popover; Esc on a server page goes back to the list first.

7. Statuses are live, the same in the popover and in the slash menu (dot 7, a 1.5 border of the same color; “open” means a hollow dot):

| Status | Dot | Meaning |
|---|---|---|
| Connected | `#98c379` | its tools are available |
| Connecting… | open, `#d19a66` | the agent is starting it, or reconnecting it (US2.2) |
| Needs sign-in | `#e5c07b` | its tools are off until the user signs in |
| Signing in… | open, `#e5c07b` | the sign-in page is open (US3) |
| Failed | `#e06c75` | it did not start |
| Off | `#636b78` | turned off in Settings or for this session |
| Added · reload to use | `#61afef` (label too) | added from the popover; the running session keeps the servers it started with (US1b) |

---

### User Story 1b - Add a server from the popover (Priority: P2)

The user adds a server without leaving the session; it joins new sessions, and this one after a reload.

**Independent Test**: “Add server”, Command, `npx -y docs-search-mcp`, Save to Workspace, “Trust and add”: the entry is in the workspace file, trusted, the popover lists `docs-search` with “Added · reload to use” and its footer reads “docs-search added · reload the session to use it”; the agent received nothing.

**Acceptance Scenarios**:

1. “Add server” replaces the list with a form (‹ “Back to MCP servers”, the title “Add server”, ×): Type, a two-part switch “Command (stdio)” | “HTTP” (26 high; the chosen part `#3e4452` with `#d7dae0`, the other `#9da5b4`) and the link “npm, pip, Docker, registry…” (opens Settings › MCP servers, where `051`'s Add server offers them); Name; Command (mono) or URL; Save to: the places of `051` US3 step 4 (Workspace first, with its file name beside it). Labels are 64 wide, muted, 12.5; fields 28 high.
2. Under them a note (background `#21252b`, `#9da5b4`, 12.5): for a command “Runs on your computer with your access. Coris asks you to trust a command once, and again if it changes.”; for HTTP “If the server needs sign-in, Coris opens the page in your browser after you add it.”
3. The footer reads “Joins new sessions; reload this one to use it.” with Cancel (back to the list) and the primary button: “Trust and add” for a command, “Add” for HTTP. That click is the user's consent: the entry is written to the chosen file and trusted (`051` FR-003), with no second dialog, since the form shows the exact command or URL and where it is saved. The name defaults as in `051` (from the command or the host); errors of `051` (empty command or URL, invalid or taken name) show under the fields and nothing is written.
4. Back in the list, the new server's row reads “Added · reload to use” (`#61afef`) and the footer “<name> added · reload the session to use it”, until the session reloads.
5. An HTTP server that needs sign-in asks for it when a session starts with it (US4).

---

### User Story 2 - A server's page (Priority: P1)

The user opens a server and sees what it is and what can be done with it, in the same popover.

**Independent Test**: Open a connected server; its tools are listed and “Turn off for this session” turns it off, the row reads Off and the agent no longer offers its tools.

**Acceptance Scenarios**:

1. The page replaces the list (‹ “Back to MCP servers”): the name (14, semibold), “<status> · <level>” (the level as in US1.4, or “Claude Code” with “from .mcp.json” or “from Claude Code's own settings”), the transport and the command or URL (mono 12, muted), then by state:
   - Connected: “TOOLS · N of M” (or “TOOLS · N” when nothing is turned off) and the tools as chips, the ones turned off in Settings struck through; buttons Reconnect, “Turn off for this session”, Settings.
   - Needs sign-in: “Its tools stay off until you sign in. The sign-in page opens in your browser.”; buttons “Sign in” (primary), Settings (US3).
   - Failed: the error as the agent reports it (background `#3a2a2e`, `#e06c75`, 12), “Its tools are unavailable in this session.”; buttons Reconnect, Output, Settings.
   - Off in Settings: “Off in Settings, so this session started without it. Turn it on there, then reload the session.”; buttons “Turn on in Settings”, Settings.
   - Off for this session: “Turned off for this session.”; buttons “Turn on for this session”, Settings.
   - From Claude Code: also “Claude Code loads this server from its own settings. Coris shows it and can reconnect or turn it off for this session; edit it in Claude Code.” (for `.mcp.json`: “… from .mcp.json in <folder>. Edit it there.”).
2. Reconnect asks the agent to reconnect the server; the row (and the slash menu) reads “Connecting…” then its new status. On a failed server's page, while it runs, its buttons give way to “Reconnecting in this session… If it fails again, the error comes back here.” (background `#21252b`, `#9da5b4`, 12.5). “Turn off for this session” and “Turn on for this session” ask the agent to disable or enable it; neither writes a settings file.
3. Settings opens Settings › MCP servers with the server selected (for a Claude Code server: the page, unselected). Output opens Settings › MCP servers with the server selected and its Output open (`051` US6). “Turn on in Settings” opens Settings › MCP servers with the server selected.
4. `/mcp reconnect` from the slash menu reconnects every server that is not connected and not off, and opens the popover.

---

### User Story 3 - Sign in from the popover (Priority: P1)

A server from `.mcp.json` needs OAuth. The user signs in from its page; then Claude can use its tools in the same session.

**Why this priority**: The user's goal: after sign-in, Claude can use and interact with the server.

**Independent Test**: The fake agent reports `docs` as needing sign-in; “Sign in” makes the agent ask to open a page; Coris opens it in the browser and reads “Waiting for you in the browser…”; the agent reports the link step done and `docs` connected; the row reads Connected with its tools, and the next prompt in the session can call them without a reload.

**Acceptance Scenarios**:

1. **When** the user clicks “Sign in”, **Then** Coris asks the agent to reconnect the server; the status reads “Signing in…”.
2. **When** the agent then asks to open a page for that server, **Then** Coris opens it in the default browser (the click on Sign in is the consent), and the page reads “Waiting for you in the browser… Coris stops waiting after 10 minutes.” with Cancel and “Open the page again”. The address is shown in full (mono, muted) under it.
3. **When** the agent reports the step done and the server connected, **Then** the page shows it Connected with its tools, and a notice in the session reads “Signed in to <name> · N tools ready”. The agent can call its tools from the next prompt, in the same session.
4. Cancel stops the wait; the server reads “Needs sign-in” again. After 10 minutes without an answer the same happens. (The request was accepted when the page opened and a link cannot be taken back: the adapter itself gives up after 10 minutes.)
5. A request to open a non-http(s) address: shown, not opened, with “Coris opens only http and https pages.”.
6. **Given** a turn is running, **Then** Sign in still works: the request to open the page is answered as soon as it arrives.

---

### User Story 4 - Sign-in asked when a session starts (Priority: P2)

A server Coris passed needs sign-in; the agent asks for it as the session starts.

**Acceptance Scenarios**:

1. The request shows in the transcript as card 1 of `McpServers`: “<name> needs you to sign in”, “Its tools stay off in this session until you do. The page opens in your browser.”, “Open sign-in page” (primary) and “Not now”. Nothing opens before the click.
2. Open sign-in page: as US3.2–3, the card reading “Waiting for the browser… · Cancel”, then “Signed in to <name> · N tools ready”.
3. Not now leaves the session running without the server; it reads “Needs sign-in” in `/mcp`. After 10 minutes the card folds into “Not signed in · Sign in” (Sign in: US3).

---

### User Story 5 - A server failed in a session (Priority: P2)

**Acceptance Scenarios**:

1. **Given** the agent reports that a server failed to start, **Then** a notice sits at the top of the session as card 2 of `McpServers`: “MCP server “<name>” failed to start”, “Its tools are unavailable in this session.”, the error, and Reconnect, Output, Settings. Two or more with the same error share one notice: “N MCP servers failed to start”, “The tools of a and b are unavailable in this session.”.
2. Reconnect retries the server inside the running session; when it connects, the notice becomes “Reconnected <name> · N tools”. A notice takes no turn and costs no tokens.
3. A server from Claude Code's own settings that fails is not given a notice in every session; it shows Failed in `/mcp`.

---

### User Story 6 - Agents without `/mcp` (Priority: P3)

**Acceptance Scenarios**:

1. **Given** an agent that does not offer `/mcp`, **Then** the popover lists only the servers Coris passed, with no status (“Status not reported by <agent>”), and their pages have no Reconnect or Turn off for this session. The slash menu has no “SLASH COMMANDS” entries for `/mcp`.
2. A sign-in asked by such an agent still works as US4.

### Edge Cases

- `/mcp` with no session open (New session): the popover lists the servers Coris will pass, without status, and the footer reads “N will be passed when it starts”.
- The status read fails or takes more than 5 seconds: the list keeps the last status read, with “Not updated · Retry” in the footer.
- A turn is running when `/mcp` opens: the list shows the last status read, with “Updated <time> ago”; it is read again when the turn ends. Reconnect, Turn off and Turn on wait for the turn to end and the row reads “After this turn”.
- A server passed by Coris and also present in Claude Code's own settings or `.mcp.json` with the same name: listed once, under Coris's level, with “Also loaded by Claude Code”.
- A server of `.mcp.json` that Claude Code did not load (not approved in Claude Code): not listed; Coris never approves it for the user.
- Server names and errors from the agent are untrusted text: shown as plain text, never as links or markup.
- The session ends or is reloaded while signing in: the wait stops, the page reads the new status.
- The popover is open when the agent reports a change (a server connected, failed): the row follows within a second.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The slash menu MUST show the `/mcp` entries, the Settings link and the session's servers with their statuses when the text starts with “/mcp” (US1.1). Window tests.
- **FR-002**: `/mcp` and `/mcp reconnect` picked from the menu MUST NOT add a message to the transcript, start a model turn or spend model tokens. Tests with the fake agent.
- **FR-003**: The popover and its server pages MUST follow US1 and US2. Window tests.
- **FR-004**: Coris MUST read each server's name, status, source, tools and error from the agent, list the servers Claude Code loaded itself (including the folder's `.mcp.json`) under “Claude Code”, and refresh them when the popover opens, after each action, and when the agent reports a change. Tests with the fake agent.
- **FR-005**: Reconnect, Turn off for this session and Turn on for this session MUST act through the agent and MUST NOT write a settings file. Tests.
- **FR-006**: Sign in MUST follow US3: reconnect through the agent, open the page the agent asks for (http and https only) after the user's click, wait up to 10 minutes, and show the server connected with its tools in the same session. Tests with the fake agent.
- **FR-007**: Coris MUST NOT read, write, approve or reject a folder's `.mcp.json` or Claude Code's own settings, and MUST NOT see, store, log or show a sign-in token. Tests.
- **FR-008**: Sign-in cards and failure notices in the session MUST follow US4 and US5. Window tests.
- **FR-009**: An agent without `/mcp` MUST be handled as US6.
- **FR-010**: Add server in the popover MUST follow US1b: write and trust through `051`'s rules on the user's click, never touch the running session, and mark the server “Added · reload to use”. Window tests.

### Key Entities

- **Session server**: name; status (Connected, Connecting, Needs sign-in, Signing in, Failed, Off, Added); source (a level of `051`, or Claude Code with where it read it); tools (name, turned off); error; when it was read.
- **Sign-in**: the server, the page address, when it started, and how it ended (signed in, cancelled, timed out).

## Deviations

- “Signing in…” is the design's label for the row; the design's “Turn off for this session” has its pair “Turn on for this session” for a server turned off that way.
- Output opens Settings › MCP servers with the log open: Coris has no bottom panel (`051`, R6).
- “Updated <time> ago”, “After this turn” and “Not updated · Retry” are not in the design: they cover a running turn and a failed status read.
- Add server in the popover trusts on its own button, without `051`'s trust dialog: the design's “Trust and add” is that consent, and the form shows the command or URL and the file.
- Since `073` Claude Code is connected with version 2 of the protocol, which sends no report at the start of a turn. The servers come from the hidden `/mcp` alone, read as FR-004 says: name, status, error and the number of tools. So a connected server's page shows "N tools" and not the tools as chips (US2.1), and a server Claude Code loaded itself reads "from Claude Code's own settings", also when it came from `.mcp.json`. Over version 1 nothing changes.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In a folder with `.mcp.json`, a user can see within 2 seconds of typing `/mcp` and Enter whether each of its servers loaded.
- **SC-002**: A user signs in to a server that needs it from the popover and has the agent call one of its tools in the same session, in under one minute, without reloading the session or opening a terminal.
- **SC-003**: Opening `/mcp`, reconnecting or turning a server off adds nothing to the conversation and uses no model tokens.
- **SC-004**: No sign-in token appears in any file Coris writes, its logs, or on screen.
- **SC-005**: Opening a folder with `.mcp.json` makes Coris start no server itself.

## Assumptions

- Claude Code (through its ACP adapter) offers `/mcp` with status, reconnect, enable and disable, and runs it without a model turn; it signs in to a server through a request to open a page, then reports the step done. How Coris reads the structured status is settled in the plan (research R2: a hidden `/mcp` and the session's start report).
- Claude Code loads a folder's `.mcp.json` when it starts a session in that folder; checked on adapter 0.117.1, it loads them without asking for approval (research R1). A later version that asks would leave them out of the list (Edge Cases).
- The agent keeps the server's token after sign-in, so later sessions do not ask again.
