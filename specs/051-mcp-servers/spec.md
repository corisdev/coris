# Feature Specification: MCP servers

**Feature Branch**: `feat/051-mcp-servers` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-17

**Status**: Draft

**Input**: User description: implement the MCP servers design: Settings › MCP servers (installed list, the selected server, Add server, trust), the servers passed to agents, the server chips in New session and the "Servers changed · Reload session" bar. Browse the MCP Registry is a later spec; `/mcp` in the composer (live status in a session, sign-in, reconnect) is `052`. Secrets: `${env:NAME}` here; keychain secrets and sign-in from Settings follow in their own spec (Constitution IV, 1.1.0).

**Design reference**: `shoaldev/shoal-design` @ `78be485`. Screens: `SettingsMcp.dc.html` (Settings › MCP servers, the Add server quick pick, the trust dialog), `McpServers.dc.html` (card 3 "Settings changed, session open" and card 4 "Where it comes from"; cards 1 and 2 are `052`), and the Settings nav of `Settings`, `SettingsGeneral`, `SettingsGeneralWorkspace`, `SettingsAppearance`, `SettingsKeymap`, `SettingsPermissions`, `SettingsGit`. Changelog entry "MCP servers" (2026-12-17).

## Clarifications

### Session 2026-12-17

- Q: How are specs split? → A: `051` (this): the servers' settings, the Settings page, Add server, trust, listing tools, passing servers to agents, tools turned off, New session chips, the Servers changed bar. `052`: `/mcp` in the composer, what a running session reports per server (status, "Also loaded by Claude Code"), sign-in asked from a session, a server that failed in a session (Reconnect), Reconnect and Turn off for a session. Browse the MCP Registry: a later spec.
- Q: Secrets ("keychain references" in the design)? → A: Constitution IV (1.1.0) now allows an MCP server's secrets in the OS keychain only. Like VS Code's `mcp.json`, two references: `${env:NAME}`, read from the login environment when the server starts (this spec), and `${input:id}`, asked once and kept in the keychain (a later spec, with sign-in from Settings). In this spec Coris never asks for a token, never writes one, and never shows a resolved value. An `${input:…}` reference reads "Needs a value · not supported yet" and the server is not passed.
- Q: Sign in from Settings? → A: The design has Coris sign in itself and keep the token in the keychain. Constitution IV (1.1.0) allows it, but it is left to the later keychain spec. Here a server that needs sign-in reads "Needs sign-in", and its row says that a session asks for it when it starts (`052`).
- Q: The design saves TOML (`[[mcp.servers]]`). → A: Coris's settings are JSON with comments (`docs/ARCHITECTURE.md`, Settings). The servers are the `mcp.servers` list in the same three layers, and "Saved as" shows the JSON entry. The design decides labels, not the format.
- Q: Status "Running · up 2h · 3 sessions"? → A: The agent runs the servers it is given, so Coris cannot tell how long they ran or in how many sessions. Settings shows what Coris learned when it started the server itself to list its tools (FR-006): "Running" with "N of M tools", "Needs sign-in", "Failed to start" with when, "Off", "Starting…", and "Not trusted". Live status per session is `052`.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See and switch servers in Settings (Priority: P1)

The user opens Settings › MCP servers and sees every server that applies to the open workspace, where each comes from, and whether it works. They turn one off and on.

**Why this priority**: Without the list there is nothing to configure or check; it is the base every other story uses.

**Independent Test**: With servers in the user file and a folder's file, open Settings › MCP servers; the rows, levels and statuses match, and the switch writes `enabled` to the right file.

**Acceptance Scenarios**:

1. **Given** Settings is open, **Then** the nav lists "MCP servers" after "Agents", on every Settings page.
2. **Given** the page, **Then** it shows the title "MCP servers", the line "Tools and data that Coris hands to each agent when a session starts. Changes apply to new sessions.", the scope note "Servers from every level are merged; a folder can turn one off.", "Add server" (blue, `plus`), the heading "INSTALLED" and a card with one row per server: a status dot, the name (`#d7dae0`, 500), the level as a chip (User, Workspace, or the folder's name), the transport (`stdio`, `HTTP`, `SSE`), the command and its arguments or the URL (mono 11.5, muted, ellipsis), the status (12, in its color) over its detail (11.5, muted), an action chip when one applies, and an on/off switch (34 × 20). Rows are 54 high; the selected one has `#2c313a` and a blue left bar.
3. The last row of the card is "Add server…" with the shortcut and "MCP: Add Server" (38 high, muted).
4. **When** the user flips a switch, **Then** the server's `enabled` is written to the file of the level it comes from; turned off, it reads "Off" with "not passed to agents". A folder can turn off a server from a broader level by writing `enabled: false` for its name in its own file.
5. **Given** no server applies, **Then** the card holds only "Add server…".

| Status | Color | Detail | Row action |
|---|---|---|---|
| Starting… | `#61afef` | | |
| Running | `#98c379` | "N of M tools" | |
| Needs sign-in | `#e5c07b` | "OAuth" | |
| Failed to start | `#e06c75` | "exited 4m ago" | Show output |
| Off | `#636b78` | "not passed to agents" | |
| Not trusted | `#e5c07b` | "from <level> · not started" | Trust… |
| Needs a value | `#e5c07b` | "not supported yet" (an `${input:…}` reference) | |

---

### User Story 2 - The selected server (Priority: P1)

The user selects a server and sees its details on the right (360 wide): what it runs, its tools, which agents get it and how it is saved.

**Why this priority**: Checking why a server fails and which tools agents get is the main reason to open the page.

**Independent Test**: Select a running server, untick a tool; the tool is struck through, "N of M on" drops, and `tools_off` is written.

**Acceptance Scenarios**:

1. **Given** a selected server, **Then** a card shows its name (15, semibold), its status in its color, "stdio · <command>" or "HTTP · <url>" (mono), and buttons 26 high: the main action (Stop when Running or Starting, Start when Off or Failed, Trust… when Not trusted; none when it needs sign-in), Restart (`rotate-cw`), Output (`terminal`) and more (`ellipsis`: Edit config, Uninstall).
2. **Given** it failed, **Then** the error sits under the buttons (background `#3a2a2e`, `#e06c75`, 12), for example "Exited with code 1: DATABASE_URL is not set. Add it under env, then Start."
3. **Given** it runs, **Then** "TOOLS" with "N of M on", and a card with a row per tool (28 high): a box (ticked: blue fill and `check`; unticked: border `#4b5263`, name `#636b78`), the name (mono 12, 128 wide) and its description (muted). A click ticks or unticks it and writes `tools_off` in the file of its level.
4. **Given** it does not run, **Then** the tools card holds one line instead: Needs sign-in: "Start a session to sign in: the agent asks for it when the session starts."; Failed: "No tools: the server did not start. Output has the full log."; Off: "Off: not passed to agents. Turn it on to start it and list its tools."; Starting: "Starting… its tools appear once it answers."; Not trusted: "Not started: trust it to start it and list its tools."
5. Under it, which agents get it: "Passed to Claude Code and Codex when on." for stdio; for HTTP or SSE, the agents that accept it and those that do not ("Codex does not accept HTTP servers, so its sessions start without it."); with tools unticked, which agents never see them and which still do (US5).
6. "SAVED AS" and the JSON entry (mono 12, background `#1d1f23`, radius 6), headed by a comment with the file's path.
7. Stop writes `enabled: false`, Start writes `enabled: true` (or starts it again when it failed), Restart starts it again to list its tools, Output opens its log (US6).
8. Edit config opens the file of its level at the entry. Uninstall asks to confirm ("Remove “name” from <file>?") and removes the entry from that file.

---

### User Story 3 - Add a server (Priority: P1)

The user adds a server in four steps from a quick pick, then trusts it, and it starts.

**Why this priority**: Without it the user must write JSON by hand.

**Independent Test**: Run "MCP: Add Server", pick npm package, enter a package, a name and User; "Trust and start" adds the entry to the user file and the server is listed as Starting, then Running.

**Acceptance Scenarios**:

1. "Add server", "Add server…" and the command "MCP: Add Server" open a quick pick at the top of the window (620 wide): the step's title and "Step N of 4", an input, the choices (34 high: icon, label, muted description), and Esc to cancel.
2. Step 1, "Choose the type of MCP server to add": Browser "A window the agent opens and controls", which fills in the command and the name and, with one installed, shows that one (`088` User Story 2); Command (stdio) "Run a local command that speaks MCP", HTTP "Connect to a remote server (HTTP or SSE)", npm package "Run a package with npx", pip package "Run a package with uvx", Docker image "Run a server in a container". Typing filters.
3. Step 2, "Enter the command to run, with its arguments" or "Enter the server URL" (or the package, or the image), in mono, with the hint "Runs on your computer. You trust it before its first start." or "Servers that need sign-in ask in a session when it starts." An npm package becomes `npx -y <package>`, a pip package `uvx <package>`, an image `docker run -i --rm <image>`. A URL must be http or https; empty input does not continue.
4. Step 3, "Enter a name for the server", prefilled from the package, command or host, with the hint "Agents see its tools as mcp__<name>__<tool>." A name with other characters than letters, digits, `-` and `_` does not continue and says "Use letters, digits, - and _."; a name already used at that level does not continue and says so.
5. Step 4, "Where should Coris save “name”?": Workspace "<file> · everyone who opens it" (only with a workspace file open), User "All your workspaces, on this computer", and "Folder: <name>" "Only sessions in <name>" for each folder.
6. **Then** the trust dialog (US4) opens; "Trust and start" writes the entry, trusts it, selects it and starts it to list its tools. The footer of Settings reads "Saved to <file> · applies to new sessions".

---

### User Story 4 - Trust (Priority: P1)

A server runs with the user's access, so Coris never starts one the user has not trusted, even when a shared workspace or folder file adds it.

**Why this priority**: Constitution III: repository content is untrusted and opening a folder runs nothing.

**Independent Test**: Open a folder whose `.coris/settings.json` adds a server; nothing starts, it reads "Not trusted", no session receives it; Trust… then "Trust and start" starts it. Changing its arguments in the file makes it "Not trusted" again.

**Acceptance Scenarios**:

1. The dialog "Trust and start “name”?": "Coris will run this command on your computer, with your access to files and the network:" (or for a URL "Coris will connect to this server and send it what agents ask of its tools:"), the command or URL in mono, "Agents in this workspace can then call its tools. Each call still goes through Permissions. Saved to <file>.", and the buttons "Open config", Cancel and "Trust and start" (primary).
2. Coris records what it trusted: the server's name, its level and folder, its command with its arguments or its URL, and its environment variables and headers as written. A change to any of them asks again.
3. A server not trusted is never started by Coris nor passed to an agent; its row reads "Not trusted" with "Trust…".
4. Trust is kept on this computer, outside every settings file.
5. **Given** a trusted server, **When** a settings file adds or changes one of its `env` values (for example `NODE_OPTIONS`), **Then** it reads "Not trusted" and is neither started nor passed until trusted again.

---

### User Story 5 - Sessions get the servers (Priority: P1)

The user starts a session and the agent can call the servers' tools.

**Why this priority**: The point of the feature.

**Independent Test**: With a trusted, enabled stdio server, start a session with the fake agent; it receives the server with its command, arguments and environment. An HTTP server reaches only an agent that says it accepts HTTP.

**Acceptance Scenarios**:

1. **When** a session starts, is loaded, resumed or forked, **Then** Coris passes every server that applies to the session's folder, is on and is trusted: stdio with its command, arguments and environment; HTTP and SSE with the URL and headers, only to an agent that accepts that transport. Since `073` Claude Code is connected with version 2 of the protocol, which has no SSE: it gets no SSE server from Coris, and still loads those of its own settings.
2. `${env:NAME}` in an environment value or a header is replaced by that variable of the login environment. A server whose variable is not set is left out, and Settings says "Failed to start" with "NAME is not set."
3. Unticked tools: an agent that takes a list of tools to hide (Claude Code) is given `mcp__<name>__<tool>` for each; for other agents Coris refuses a permission request for such a tool without asking, with the reason "Turned off in Settings › MCP servers".
4. New session lists, under "MCP", a chip per server it will pass (`server` icon, the name, the folder in brackets for a folder's server), as in card 3 of `McpServers`.
5. A server is never passed twice: the most specific level wins for a name.

---

### User Story 6 - Output (Priority: P2)

The user reads why a server failed.

**Acceptance Scenarios**:

1. Output (row action, detail button) selects the server and opens its log under the detail card's buttons (mono 11.5, background `#1d1f23`, 200 high, scrolling, newest at the bottom); Output again closes it. The log is what Coris saw when it started the server itself (its error output and the protocol errors), the last 500 lines, kept for the life of the app. Every resolved `${env:…}` value is replaced by `***` in each line before it is kept.
2. A failure says how it ended: the exit code and the last line of its error output, a timeout after 30 seconds ("Did not answer in 30 s."), a program not found ("uvx was not found."), or the HTTP status.

---

### User Story 7 - Settings changed while a session is open (Priority: P2)

**Acceptance Scenarios**:

1. **Given** an open session and a change to the servers that apply to it (added, removed, turned on or off, trusted, changed), **Then** a bar sits above its composer: "Servers changed:" then "+ name" (green) and "− name" (red), "Reload session", and ×.
2. Reload session restarts the session with the new list and keeps the transcript (load, else resume). × hides the bar until the list changes again; the session keeps its servers until it ends.

### Edge Cases

- A settings file that does not parse: its servers are not read, and the page says which file could not be read; nothing is written to it.
- Two servers with the same name at the same level: the first is used and the row says "Duplicate name in <file>".
- A name written by hand with other characters: listed with "Use letters, digits, - and _.", never passed.
- A server without command or url, or with both: listed as "Failed to start" with "Needs a command or a url.", never passed.
- A read-only file: the switch, ticks, Uninstall and Add to it are disabled, with the tooltip "Read-only file".
- An agent that accepts neither HTTP nor SSE: its sessions start with the stdio servers only, and "which agents get it" names it for each HTTP or SSE server.
- The page is open while a file changes on disk: the list follows within a second, like other settings.
- A server that writes to stdout something other than the protocol: it fails to start with the protocol error in Output.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Settings MUST read a `mcp.servers` list in the user, workspace and project layers. An entry has `name`, either `command` with `args` and `env` or `url` with `transport` (`http` default, `sse`) and `headers`, `tools_off`, and `enabled` (default true). Entries merge by name, the most specific level winning; an entry with only `name` and `enabled: false` turns a broader one off. Writing changes only that entry's key. Tests.
- **FR-002**: Coris MUST NOT ask for, store, log or show a secret in this spec: Add server never asks for a token or key, `${env:NAME}` is resolved only when Coris starts a server or passes it to an agent, and a resolved value never reaches a file, a log, Output or the screen, including the server's own error output, where it is masked as `***`. A server with an `${input:…}` reference is not started nor passed. Tests.
- **FR-003**: Trust MUST be recorded on this computer outside the settings files, keyed by the server's level and folder, name, command with arguments or URL, and its `env` and `headers` as written (before `${…}` is resolved). Coris MUST NOT start, list or pass a server that is not trusted. Tests.
- **FR-004**: Settings › MCP servers MUST follow US1, US2 and the table of states. Window tests.
- **FR-005**: Add server MUST follow US3 and its four steps, writing the entry only after "Trust and start". Window tests.
- **FR-006**: Coris MUST start a trusted, enabled server by itself only to list its tools: when the page opens and the server has no list yet, after Add, Start, Restart, or a change to its entry; it stops it once listed or after 30 seconds. A Folder server runs in that folder; a User or Workspace server runs in the workspace's first folder. Lists are kept for the life of the app. Tests with a fake server.
- **FR-007**: Sessions MUST receive servers as US5 says, HTTP and SSE only to agents that say they accept them; the list a session started with MUST be kept with it. Tests with the fake agent.
- **FR-008**: Unticked tools MUST be hidden from agents that accept such a list and refused, without asking, for others. Tests.
- **FR-009**: New session MUST list the servers it will pass (US5.4); the Servers changed bar MUST follow US7. Window tests.
- **FR-010**: Output MUST hold each server's log as US6 says. Tests.
- **FR-011**: The command "MCP: Add Server" MUST be in the palette.

### Key Entities

- **MCP server entry**: name; how it runs (command, arguments, environment) or where it is (URL, transport, headers); tools turned off; on or off; the level and file it comes from.
- **Trust record**: what the user trusted for one entry at one level; changing what it runs ends it.
- **Tool list**: the tools a server answered with (name, description), and when; or how its start failed.
- **Session servers**: the servers a session was started with, for the Servers changed bar.

## Deviations

- Secrets: `${env:NAME}` only; `${input:id}` in the keychain is a later spec (Clarifications).
- No sign-in from Settings yet; a session asks for it (`052`).
- Status detail: no "up 2h · 3 sessions"; the status is what Coris saw when it listed the tools (Clarifications). Added state "Not trusted".
- "Saved as" shows JSON, not TOML.
- No "Browse" tab and no "Browse the MCP Registry…" in Add server (later spec); the segmented "Installed · Browse" control is not drawn.
- "Also loaded by Claude Code" is `052`: it needs what a session reports.
- Output opens inside the detail card: Coris has no bottom panel.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A user adds a server from a package name and an agent session can call its tools in under one minute, without editing a file.
- **SC-002**: Opening a folder or workspace starts no server the user has not trusted, in every test with a server added by a project file.
- **SC-003**: No secret value appears in any file Coris writes, in its logs, or on screen, when servers use `${env:NAME}` variables.
- **SC-004**: A server that fails to start shows why (exit code, missing program, missing variable, timeout or HTTP status) in its row and Output, without opening a terminal.
- **SC-005**: After the user changes the servers, every open session affected shows the change and can take it with one click, keeping its transcript.

## Assumptions

- Agents read MCP servers from the session start request, as ACP defines; Claude Code and Codex accept stdio, and say in their capabilities whether they accept HTTP or SSE (since `073` Claude Code accepts no SSE, see User Story 5).
- Claude Code accepts a list of tools to hide at session start; how is settled in the plan.
- `npx`, `uvx` and `docker` are found on the login `PATH`, as agents are; when not found, the start fails with "<program> was not found.".
