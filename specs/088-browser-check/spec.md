# Feature Specification: Browser check

**Feature Branch**: `feat/088-browser-check` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-25

**Status**: Draft

**Input**: User description: "Browser: Coris has a ready-made 'Browser' in Add server, and a button 'Check in browser' beside the running port that sends the agent a request. This uses MCP and Run, which exist, and works with Claude and Codex"

**Design reference**: `shoaldev/shoal-design` @ `94ba595`, folder `coris/`

**Screens**: `screens/BrowserCheck.dc.html` (cards 1 to 12), `screens/Main.dc.html` (the running chip, Add server in the composer), `screens/SettingsMcp.dc.html` ("Browser" in Add server), `screens/McpComposer.dc.html` (card 3), `screens/Checkpoints.dc.html` (card 8), `screens/MenuBar.dc.html`, `screens/CommandPalette.dc.html`

**Depends on**: `065-worktree-setup-run` (Run, its port and chip), `051-mcp-servers` and `052-mcp-in-session` (Add server, trust, "Servers changed"), `027-agent-sessions` (tool calls, permissions).

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

The agent opens the running app in a browser of its own, tries it and reports. The browser is a separate window that an MCP server controls. There is no browser inside Coris.

| Left out | Where it goes |
|---|---|
| A browser pane inside Coris | Not planned here; a later spec, if asked for |
| A check that starts by itself, for example after a turn | Not planned: it spends the user's plan |
| Recording a video, comparing pictures | Not planned |
| Signing in to the app for the agent | Not planned (constitution IV) |
| "Browse the web" in the "+" menu | Still open in `027` |

## Clarifications

### Session 2026-12-25

Choices made while writing this spec; each can still be changed before the plan.

- Q: How does Coris know that a session has a browser? → A: By the user's word only: the server was added with the "Browser" entry, or chosen once under "Use one I have…". Never by a server's name or tools.
- Q: Which server is behind the entry? → A: Playwright's, with `--isolated`: its own window, a profile that is forgotten. The name, the command and where to save can be changed before adding.
- Q: Are pictures from a tool new? → A: Yes. Coris shows "[image]" in place of a picture an agent's tool returns. This spec draws them, for every tool.
- Q: Does Coris say whether the app passed? → A: No. The result is the agent's words.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Ask for a check of the running app (Priority: P1)

The agent changed a form. The app runs at `:5173`. The developer presses "Check in Browser", adds "also with an empty amount", and presses Enter.

**Why this priority**: It is the short way from a running app to an agent that looks at it.

**Independent Test**: With a run command on port 5173 and a server marked as browser, press "Check in Browser": the message box holds the request with `http://localhost:5173`, and the fake agent has got nothing until Enter.

**Acceptance Scenarios**:

1. **Given** a running command that listens on its port, **When** the session header has room, **Then** the chip reads "web :5173", "Check in Browser", "Stop". The port opens the user's own browser, as before.
2. **Given** a header without the room, **When** it renders, **Then** the chip has the port and "▾", whose menu holds "Open in Your Browser", "Check in Browser" and "Stop" as words. They never become icons alone.
3. **Given** a command that does not listen yet, **When** the chip shows, **Then** it reads "web · starting…" and offers only Stop.
4. **Given** "Check in Browser", **When** pressed, **Then** the message box gets "Open http://localhost:5173 in the browser, try what you changed, and report what works and what does not." and the focus. Nothing is sent. A draft stays, with the request on a new line under it. A second press does not add it twice.
5. **Given** the agent works, **When** the user sends it, **Then** it is queued as any message.
6. **Given** several running commands of the session, **When** the chip shows, **Then** it reads "web :5173 +1", its menu has a group for each, and the command in the palette asks which one.
7. **Given** another session's app runs too, **When** the request is written, **Then** it holds the port of this session's working copy.
8. **Given** no app of the session runs, **When** the Session menu or the palette opens, **Then** "Check in Browser" is disabled.

---

### User Story 2 - Give the agent a browser (Priority: P1)

The developer has no browser server. Coris offers one, they press "Trust and add", reload the session, and the request is still there.

**Why this priority**: Nobody has one at first, so User Story 1 ends here for every new user.

**Independent Test**: Without a browser server press "Check in Browser", then "Add Browser…", then "Trust and add": the entry is written once, the bar "Servers changed" shows, and the message box holds the request before and after the reload.

**Acceptance Scenarios**:

1. **Given** no browser server in the session, **When** "Check in Browser" is pressed, **Then** a card says that the agent has no browser and what one is, with "Do not use a browser that is signed in to your real accounts.", and offers "Add Browser…", "Use one I have…" and "Not now". "Not now" closes it and keeps nothing.
2. **Given** Add server, in the composer or in Settings, **When** its types show, **Then** "Browser" is one of them, first in Settings. It fills in name and command, which can be changed, and asks where to save as always.
3. **Given** a browser server is installed already, **When** the types show, **Then** the entry reads 'Installed as "browser" · User' and shows that server. No second one is added.
4. **Given** the entry is added, **When** the user confirms, **Then** the trust question of `051` is asked, with the line about real accounts. In the composer "Trust and add" is that answer. Cancel writes nothing and starts nothing.
5. **Given** a browser server whose command uses a profile, a running browser or saved sign-ins, **When** trust is asked, **Then** a yellow line warns that it may act in the user's name.
6. **Given** "Use one I have…", **When** pressed, **Then** it lists the session's servers with level and command. The chosen one is remembered on this computer; when its command changes, it is no longer taken for a browser and trust is asked again.
7. **Given** the server was added while the session was open, **When** the request is in the message box, **Then** "Servers changed: + browser" offers "Reload session". Enter pressed while it reloads sends once the agent is back. Sent without a reload, the message goes out as it is. *Implementation, 2026-12-26*: until now the message box took no key while a session opened again; it does now, and a second message waits in the queue.

---

### User Story 3 - See what the agent did (Priority: P1)

The chat shows "navigate", "type", "click" and a picture of the page, then the agent's answer.

**Why this priority**: Without the picture the user has only the agent's word for it. Today the chat says "[image]".

**Independent Test**: A fake agent returns a tool call with a PNG: it shows in the chat at its size, a click opens it large, and it is there after a restart. A tool call with a broken picture shows a line instead.

**Acceptance Scenarios**:

1. **Given** browser calls, **When** they show, **Then** each is a step as any tool call, with the server, the tool, and the address or text it was given.
2. **Given** a call that needs permission, **When** it comes, **Then** the usual card asks. Nothing is allowed because it is a browser.
3. **Given** a tool that returns a picture, **When** it arrives, **Then** it shows under the step, no wider than the chat and cut at 320 px of height with "Show all"; a click opens it large. *Planning, 2026-12-26*: it stays in view when the group of steps around it closes.
4. **Given** a screenshot tool that returned no picture, **When** the step ends, **Then** it says "The agent took a picture but did not pass it on."
5. **Given** the answer, **When** it shows, **Then** it is an ordinary message. Coris adds no badge, no pass and no fail.

---

### User Story 4 - When it does not work (Priority: P2)

**Why this priority**: Each of these happens, and the agent's error text alone does not say what to press.

**Independent Test**: Stop the app before sending: the line "web is not running" shows with Run, and the message can still be sent. End it during the turn: a line says so with its exit code.

**Acceptance Scenarios**:

1. **Given** a browser server that is not trusted, **When** "Check in Browser" is pressed, **Then** a line says so with "Review and Trust…"; the request is kept.
2. **Given** the server failed to start, **When** the session reports it, **Then** a line gives the reason with Settings, Output and Reconnect, as `052` does.
3. **Given** the app stopped before the request was sent, **When** the message box holds the request, **Then** a line reads "web is not running" with Run. Sending is still possible.
4. **Given** the app ends while the turn runs, **When** it ends, **Then** a line gives its exit code, "Show Output" and "Run Again".
5. **Given** the app runs but nothing answers on its port, **When** the agent's call fails for that, **Then** a line says so with "Show Output" and "Open in Your Browser".
6. **Given** any of these, **When** they show, **Then** Coris starts nothing again by itself.

### Edge Cases

- **The request was changed or removed by hand**: another press adds it again; Coris compares only its own unchanged text.
- **The address after the port**: Coris writes only `http://localhost:<port>`; the user adds a path.
- **Two sessions in one working copy** share the running app, as in `065`; each has its own request.
- **An agent that takes no servers**: the card of User Story 2 says that this agent cannot get one, and offers nothing.
- **A browser server that is switched off, or its tools unticked**: it counts as not there; "Add Browser…" shows the installed one.
- **A picture that is very large, broken, or of a kind Coris cannot draw**: a line with its kind and size stands in its place.
- **A picture given by an address only**: it is not loaded; the address shows as text.
- **Many pictures in one session**: the oldest are left out of the saved session beyond a limit the plan sets, with a line in their place.
- **Text from the page** that reads like an order: it is output of a tool; Coris acts on none of it.
- **The browser window stays open after the session closed**: the server belongs to the agent. Coris closes the session; see Assumptions.
- **Node.js is missing**: the server fails to start and says "npx was not found".

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: "Check in Browser" MUST only change the message box. Coris MUST NOT send the request, open a browser or start a server because of it.
- **FR-002**: The request MUST hold the address of a running command of this session's working copy.
- **FR-003**: The chip MUST offer the check only while the command runs and its port accepts a connection. Finding that out MUST NOT send a request to the app beyond opening a connection on this computer.
- **FR-004**: A server MUST count as a browser only if the user added it with the entry or chose it. This MUST be kept on this computer, tied to the server as `051` FR-003 ties trust, and MUST NOT be read from a settings file of a workspace or folder.
- **FR-005**: The entry MUST go through Add server and the trust question of `051` unchanged. Coris MUST NOT install or start it before that.
- **FR-006**: The warning about real accounts MUST show for options that join a running browser, use a stored profile or load saved sign-ins. The list is part of the plan; an unknown option is not called safe. *Planning, 2026-12-26*: `--config` and the environment variables of these options count too (research R5).
- **FR-007**: Browser calls MUST be decided by the mode, the rules of `015` and the agent as any tool call.
- **FR-008**: Pictures that a tool returns MUST be drawn from the data in the answer only. Coris MUST NOT load one from an address or a path that a tool names. Size, kind and number MUST be limited before a picture is decoded.
- **FR-009**: Pictures MUST be saved with the session, MUST NOT be logged, and MUST be left out of the text of Copy transcript and Export, where a line names them.
- **FR-010**: The request MUST stay in the message box through adding, trusting, reloading and failing.
- **FR-011**: Every part of the chip and its menu MUST be reachable by keyboard and named for screen readers; a picture's name says which tool took it and when.
- **FR-012**: When the check is offered, what the request says, which server is the browser, and the limits for pictures MUST live in core crates with tests (constitution I, II).
- **FR-013**: Window tests MUST cover the wide and the narrow chip, the request with and without a draft, the offer with each answer, a picture in the chat, and a stopped app.
- **FR-014**: The same change MUST update `065` (User Story 2, scenario 4 and FR-005: the chip), `051` (the types of Add server), `027` (pictures in tool calls), `docs/ARCHITECTURE.md`, and the site's pages on worktrees and MCP servers.

### Commands

| Command | Key | Where |
|---|---|---|
| Check in Browser | none | The running chip, the Session menu, the palette |
| Open in Your Browser | none | The running chip |

### Key Entities

- **Browser server**: an MCP server the user marked as the one that gives agents a browser. The mark is on this computer.
- **Check request**: text in the message box; nothing is kept of it once it is sent.
- **Tool picture**: kind, size and data, the tool call it belongs to, when it came.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| Card 5 | Warns at `--extension` and `--user-data-dir` | Also at options that join a running browser by its address or load saved sign-ins | They reach real accounts just the same |
| Card 12 | "Closing the session stops the app and the server's window" | The app, yes; the window as far as the agent ends its server | Coris does not run the server; the plan tries it |
| Card 8 | Page text as a quote with its source | As the agent writes it | The answer is the agent's Markdown; Coris cannot tell which words are the page's |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: With a browser server in place, a check takes two actions: the button and Enter.
- **SC-003**: Without one, a new user gets from the button to a sent request in under a minute, not counting downloads, without typing a command.
- **SC-004**: The same request works with Claude Code and with Codex.
- **SC-005**: In 100% of test runs nothing is sent, started or opened before the user pressed Enter, trusted the server, or pressed the port.
- **SC-006**: A session with 50 pictures opens and scrolls as smoothly as one without.

## Assumptions

- Seen on 2026-12-25: `@playwright/mcp` 0.0.88 has `--isolated`, and besides `--extension` and `--user-data-dir` also `--cdp-endpoint`, `--endpoint` and `--storage-state`, which can reach a signed-in browser. It shows its window unless told otherwise.
- The command names no fixed version (`@latest`), as the design has it. A new release then runs without a new question, as with every server added this way in `051`. The user can write a version into the command.
- *Planning, 2026-12-26*: tried with Claude Code: a tool's picture comes over the protocol, and the server ends with its window when the session is closed, also when one agent process serves several (research R1, R3). Codex was read, not tried: it hands the picture over in another field, which Coris reads now.
- *Planning, 2026-12-26*: the server downloads no browser. Without one its call fails with the command that installs it; the agent tells the user, and running it asks like any command (research R4).
- *Planning, 2026-12-26*: limits for pictures: PNG, JPEG, WebP and the first picture of a GIF; 10 MB and 50 million pixels each; 8 in a call; the newest 100 or 50 MB in a session (research R6).
- User Stories 1 and 2 ship together. 3 is useful alone, for any tool that returns a picture, and can come first.
