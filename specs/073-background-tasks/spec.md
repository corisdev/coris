# Feature Specification: Background tasks

**Feature Branch**: `feat/073-background-tasks` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: "Background tasks: see, read and stop what the agent leaves running." Covers: a background command's card in the chat, the list of a session's tasks, their output, turns the agent starts by itself when a task ends, and not ending tasks without asking.

**Design reference**: `corisdev/coris-design` @ `b882446`

**Screens**: `screens/BackgroundTasks.dc.html` (cards 1 to 6)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Terms

- **Background task**: work an agent started and left running while it goes on or ends its turn: a command such as a dev server or a long test run, or a monitor that waits for something. Sub-agents are not background tasks here (`049`).
- **Turn the agent starts by itself**: work without a new message from the user, for example because a task ended.

## What happens today

Checked in the code of `main` (`56a7c79`) and of the adapters Coris installs, on 2026-12-22, and tried with both agents on 2026-12-23 (`research.md` R0).

- A background command's card reads as done as soon as the command has started. Nothing shows that it runs, for how long, or how it ended.
- The agents report background tasks only over version 2 of the Agent Client Protocol, or to a client that announces another client's extension. Coris does neither.
- The idle stop (`027` User Story 5, scenario 10) looks only at turns: 30 minutes after the last one it ends the agent's process, also when a quiet dev server of it still runs.

## Relation to other specs

- `027-agent-sessions`: changes the idle stop (User Story 5, scenario 10) and adds tasks to the questions before End session and Quit. FR-018 holds: Coris itself asks nothing of the agent.
- `028-chat-details`: a turn the agent starts by itself queues messages like any turn.
- `033-tasks` and Run of `065-worktree-setup-run`: commands the user starts, in the terminal. They are not listed here, and background tasks are not listed there. Archive (`065` User Story 3) also names background tasks.
- `040-agent-polish`: turns another client starts through Remote Control keep their own wording.
- `049-subagents`: keeps its chip and map. A task that a sub-agent started belongs to its session's list.
- `051-mcp-servers`: version 2 of the protocol has no SSE. Claude Code no longer gets a server of type SSE set in Coris, and the page names it as an agent that does not accept it, as for Codex. stdio and HTTP servers, and those in Claude Code's own settings, are not affected.
- `052-mcp-in-session`: Claude Code no longer sends its server list when a turn starts. The popover reads it when it opens, with each server's state and number of tools, without the tools' names.
- `059-prompt-suggestions`: none is shown while a turn the agent started by itself runs.
- `061-adapter-updates`: an update of an adapter waits for running tasks.
- `070-session-saving`: tasks and the kept end of their output are part of what is saved.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See that it runs, and how it ended (Priority: P1)

The agent starts the dev server and the full test suite in the background and ends its turn. The developer sees both running, and six minutes later that the tests passed.

**Why this priority**: today the chat says something false; the rest builds on this.

**Independent Test**: with the fake agent sending a command to the background and ending its turn, the card and the chip show it running; when the agent reports its end, the card reads "Finished" with its time.

**Acceptance Scenarios**:

1. **Given** the agent sends a command to the background, **When** it reports the task, **Then** the command's card shows a spinner, "In background · <time>", Stop, the last two lines of output, if any, and "Open output".
2. **Given** a task runs, **When** the turn ends or another starts, **Then** its card stays where it is and goes on counting.
3. **Given** a task ends, **When** the agent reports it, **Then** the card reads "Finished", "Failed" or "Stopped" with its time, and the agent's reason when it gives one. An agent that reports the end but not the result, as Claude Code does for commands, gives "Ended" with the time and the last line of output.
4. **Given** at least one task runs in the session, **When** the composer renders, **Then** a chip "<n> running" is beside the sub-agents' chip; it goes when none runs.
5. **Given** the chip, **When** pressed, **Then** a list opens with RUNNING, newest first, and ENDED, the last 10 of this session: name, last line of output or state, time, Open output, and Stop for running ones. Esc, × or a click outside closes it.
6. **Given** a task without a card in the chat, such as a monitor, **When** it runs, **Then** it is in the list only, with "Monitor" and what it waits for.
7. **Given** a session with running tasks, **When** its sidebar row renders, **Then** it shows a terminal icon and their number, also while the session is Idle, with the tooltip "<n> background tasks". It does not count as running in the Sessions header.
8. **Given** a click on a task's name in the list, **When** it has a card, **Then** the chat scrolls to it.

---

### User Story 2 - Stop one task (Priority: P1)

The dev server holds a port the developer needs. They stop it; the agent goes on with its work.

**Why this priority**: without it the only ways are ending the session or asking the agent, which costs a turn.

**Independent Test**: with a turn and two tasks running, press Stop on one: the fake agent gets a stop for that task only, and the turn and the other task go on.

**Acceptance Scenarios**:

1. **Given** a running task that can be stopped, **When** the user presses Stop in the card, the list or the output tab, **Then** Coris asks the agent to stop that task only; it reads "Stopping…" until the agent reports the end.
2. **Given** a task the agent says cannot be stopped alone, **When** it renders, **Then** there is no Stop, and its tooltip in the list says "The agent ends this itself".
3. **Given** the agent refuses, or has not answered for 10 seconds, **When** this happens, **Then** the task reads as running again with "Could not be stopped" and Stop.
4. **Given** the user stops the turn, **When** tasks run, **Then** they go on unless the agent ends them, and Coris shows what the agent reports.

---

### User Story 3 - Nothing ends without a word (Priority: P1)

The developer leaves a dev server running over lunch. When they are back it still runs. When they quit Coris, it says what will stop.

**Why this priority**: today Coris ends such a task after 30 quiet minutes and says nothing.

**Independent Test**: with a task running and no turn for 31 minutes, the agent's process still runs; when the task ends, the 30 minutes start.

**Acceptance Scenarios**:

1. **Given** a task runs, **When** the agent has had no turn for 30 minutes, **Then** its process is not stopped. The 30 minutes count from the later of the last turn's and the last task's end.
2. **Given** tasks run in a session, **When** the user chooses End session, Mark as done, Clear or Archive, **Then** a question (`013-dialogs`, destructive) names up to three of them and the number of others before they stop. An action that already asks names them in its own question.
3. **Given** tasks run in any window, **When** the user quits, **Then** the question of `027` also gives their number; it is asked also when no session has a running turn.
4. **Given** an adapter update is ready, **When** tasks of that agent run, **Then** neither Coris nor the user's own Update stops them: the running process keeps its version, and the new one starts with the next session after they end.
5. **Given** Coris quit or crashed with tasks running, **When** the session is shown again, **Then** its tasks read "Stopped when Coris closed" and nothing is started again.
6. **Given** the agent's process ends by itself, **When** its tasks had not ended, **Then** they read "Not known" with "<agent> has gone; it may still run".

---

### User Story 4 - Read the output (Priority: P2)

A test run has failed. The developer opens its output, finds the failure and goes on.

**Why this priority**: the last lines in the card answer most questions; the rest needs the whole.

**Independent Test**: open the output of a running fake task: it follows new lines; scroll up: it stays; when the task ends, the whole output is there.

**Acceptance Scenarios**:

1. **Given** a task whose output the agent shares, **When** the user presses "Open output", **Then** a read-only center tab titled with the command opens, or its open tab is selected, with the state, the time, Find, Copy all and Stop.
2. **Given** the tab is at its end, **When** output arrives, **Then** it follows; scrolled up, it stays, with "Jump to the end".
3. **Given** output with colors, links or a progress line that rewrites itself, **When** it renders, **Then** it looks as in the terminal, and links open as there.
4. **Given** a task whose output the agent does not share, **When** its card, list row or tab renders, **Then** the two lines are left out and the tab reads "<agent> does not share this task's output" with the command and the time.
5. **Given** a task that wrote more than Coris keeps (FR-008), **When** the tab opens, **Then** it shows the end, with "Earlier output is not kept" at the top.

---

### User Story 5 - The agent goes on by itself (Priority: P2)

The browser tests fail after the agent's turn ended. The agent starts to look into it. The developer sees at once that it works, and why.

**Why this priority**: it already happens and uses the user's plan; the session must not read as idle meanwhile.

**Independent Test**: with no turn running, let the fake agent start work after a task ended: a line says why, the session reads Running, a message sent now is queued, and Stop ends the work.

**Acceptance Scenarios**:

1. **Given** no turn runs, **When** the agent starts work by itself, **Then** the chat shows a line "Went on by itself · <reason>", with the reason the agent gives or left out, and what follows is drawn as a turn, with the status line and Stop.
2. **Given** such a turn, **When** it runs, **Then** the session reads Running everywhere, messages are queued, and requests for permission ask as in any turn.
3. **Given** such a turn, **When** the user presses Stop, **Then** only that work ends.
4. **Given** it ends, **When** the session was not on screen, **Then** it notifies as any finished turn (`014`), and its files join the review (`027` User Story 3a).
5. **Given** a task ends and the agent does nothing, **When** this happens, **Then** there is no notification.

### Edge Cases

- A command ends before the agent has reported it as a background task: its card goes straight to its end state.
- The end is reported twice, or before the start: one task, with its end state.
- Two tasks run the same command: two entries, told apart by their start.
- A command that starts in the foreground and is then sent to the background: its card changes in place and the time counts from its start.
- A name of several lines, or a very long one: one line, cut, the whole in the tooltip.
- A task of a sub-agent: in the session's list with the sub-agent's name; its card is in the sub-agent's transcript.
- The conversation is taken back to before a task (`064`): the card goes with the messages; if the task still runs it stays in the list.
- A session forked (`064`) while a task runs: the task stays with the first session.
- A task that writes without end: the chat stays smooth, and what is kept stays within FR-008.
- The computer sleeps: the time shown is the time since the start.
- Side chats and drafts (`029`, `031`): read-only sessions start no commands; nothing changes.
- An agent that starts a process on its own without reporting it: Coris knows nothing of it and says nothing.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Coris MUST tell agents that it takes background tasks, and MUST show each task an agent reports, from its start to its end, once, in its own session.
- **FR-002**: Taking tasks MUST NOT change anything else an agent sends that Coris draws today: tool calls, permission requests, modes, diffs, plans, sub-agents. The only exceptions are the two under `051` and `052` above. Tests compare a recorded conversation of each built-in agent over both versions of the protocol.
- **FR-003**: Coris MUST show only what the agent reports. It MUST NOT guess tasks, or how one ended, from the text of a command or its output, and MUST NOT look for processes itself.
- **FR-004**: Stop MUST go to the agent for that one task. Coris MUST NOT end a process of an agent's task itself, except by ending the agent's process as `027` does.
- **FR-005**: The idle stop and automatic adapter restarts MUST NOT happen while a task of that agent runs. A task that reads "Not known" does not hold them.
- **FR-006**: No action in Coris may end a running task without a question that names it, except Stop on that task.
- **FR-007**: The question MUST be asked once per action, also when turns and commands of `065` stop with it.
- **FR-008**: Coris MUST keep at most the last 1 MB of output per running or ended task while it is open, and save at most the last 200 lines with the session. New output MUST be drawn at most 10 times a second.
- **FR-009**: Where the agent shares its output as a file, Coris MUST only read it, only the file the agent named for that task, and only a regular file; it MUST NOT delete it.
- **FR-010**: Output and names MUST be treated as text from outside: control sequences may set only what the terminal's text shows, and nothing in it runs or answers a request (constitution III). None of it may be written to a log or a notification.
- **FR-011**: Work an agent starts by itself MUST be shown as a turn, with the reason, and MUST obey the same permission rules (`015`) as a turn the user starts.
- **FR-012**: Tasks with their name, state, start, end and kept output MUST be saved with the session. Sessions saved earlier MUST still open.
- **FR-013**: The life of a task, what holds the idle stop, and what the questions name MUST be decided outside the view (constitution I), with tests in the same change (constitution II). Types of the protocol and its extensions MUST NOT leave `coris_agent` (constitution V).
- **FR-014**: An agent that reports no tasks MUST behave exactly as before.
- **FR-015**: `docs/ARCHITECTURE.md` MUST describe where tasks come from, what is announced to agents, and the idle stop's new rule.

### Key Entities

- **Background task**: the session, the agent's id for it, name, kind (command, monitor, other), the tool call it came from if any, whether it can be stopped, state (running, stopping, finished, failed, ended without a known result, stopped, not known), start, end, reason, output.
- **Self-started turn**: a turn without a user message, with the agent's reason if given.

## Deviations

| Where | The design | This spec | Why |
|---|---|---|---|
| Card 5 | "Clear, an update of the agent" ask first | An update asks nothing about tasks, also the user's own | It stops none: the new version waits until they end. |
| Cards 1, 2, 6 | "Finished" or "Failed" for every end | Also "Ended" | Claude Code does not report the result of a background command. |
| Card 6 | A finished task does not notify | The same; the turn it starts does | One event, one notification. |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For every task the agent reports, the chat never reads as done while it runs, and shows its end within 1 second of the report.
- **SC-002**: A task without output runs for 8 hours next to an idle session without Coris ending it.
- **SC-003**: Stopping one of three tasks leaves the turn and the other two running, in 100 of 100 tries.
- **SC-004**: With a task writing 10,000 lines a second for a minute, typing in the composer stays smooth, and memory grows by no more than 5 MB.
- **SC-005**: A user finds out what still runs, and since when, in one click from the chat.

## Assumptions

- Tried with the real adapters (Claude Code 0.119, Codex 2.14 and 2.17) on 2026-12-23; details in `research.md`:
  - The other client's extension cannot meet FR-002: with it, both agents leave out the output of Read calls, and sub-agents lose their type and their own Stop. Coris does not announce it.
  - Version 2 of the protocol reports background work of both agents, sends its output and stops one item. It is a preview and can change with an adapter version; Coris updates adapters on its own schedule (`061`). Agents the user added stay on version 1 and report no tasks (FR-014).
  - Claude Code comes first. Codex stays on version 1 and reports no tasks until its recordings pass FR-002 (decided with the user, 2026-12-23).
  - Claude Code reports that a background command ended, not whether it succeeded. Its own last line of output says so, and is shown as output only. Codex reports the exit code.
  - Both agents send the output themselves, so no file is read (FR-009 holds for an agent that would name one).
  - Neither agent gives a reason for a turn it starts by itself, so User Story 5, scenario 1 shows the line without one.
  - Claude Code's monitors can be stopped alone. User Story 2, scenario 2 is for an item the agent says cannot.
- What the agent does when a task ends is the agent's decision; Coris offers no switch for it.
- Out of scope: typing into a task, starting or restarting one, sending a running command to the background, and listing the tasks of all sessions in one place.
