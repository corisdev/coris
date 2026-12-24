# Feature Specification: Chat with the Claude Code installed on this computer

**Feature Branch**: `feat/062-local-claude-code` (CONTRIBUTING.md, Branches), on top of `061`

**Created**: 2026-12-22

**Status**: Implemented

**Input**: User description: An option "Use the Claude Code installed on this computer" (off by default, user settings only) in Settings › Agents. On, Coris starts the Claude Code adapter with the `claude` found on the login search path, so the chat uses the CLI the user keeps up to date and a new model is there after `claude update`, without waiting for a new adapter. Off, the adapter uses the Claude Code that comes with it, as today. A missing or too old `claude` is said clearly, with a way back. It applies from the next start of the agent's process and stops no running session. Claude Code only; Codex is out of scope. Nothing is run to find the CLI, no credentials are stored. Builds on `061`.

**Design reference**: `../shoal-design` at `f57d32b`. `screens/Settings.dc.html`, Settings › Agents: the agents table. The design does not draw this option (Deviations).

## Clarifications

### Session 2026-12-22

- Q: Why is this needed? → A: the adapter brings its own Claude Code (0.119.0 brings 2.1.353), so a model a newer Claude Code knows reaches the chat only through a newer adapter (`061`). The user's own `claude` is updated separately and often sooner.
- Q: What happens when the option is on and `claude` is not found? → A: the chat keeps working with the adapter's own Claude Code and Settings says so. A missing file is known before anything starts, so failing would only cost the user a session.
- Q: What about a `claude` that is too old for the adapter? → A: Coris cannot know that without running it. The session fails with the adapter's own message, which names the version it needs, and offers the way back in place.
- Q: When does a change apply? → A: from the next session, if the agent is not at work. One process serves every session of an agent in a window, so Coris starts it again when a session is opened and nothing is running in it; the other sessions reconnect on their next message, as after the idle stop of `027`.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Chat with my own Claude Code (Priority: P1)

The user has updated `claude` in the terminal and it offers a new model. They open Settings › Agents, turn on "Use the Claude Code installed on this computer" under Claude Code, and start a session: the chat runs their `claude` and offers its models.

**Why this priority**: it is the whole point: new models without waiting for an adapter release.

**Independent Test**: with a `claude` on the search path, turn the option on and start a session: the adapter is told to use that file. Turn it off: it is not.

**Acceptance Scenarios**:

1. **Given** a new install of Coris, **When** Settings › Agents opens, **Then** the option is Off under Claude Code, and no other agent has it.
2. **Given** `claude` on the login search path, **When** the user turns the option on, **Then** the row names the file that will be used, and the next Claude Code process uses it.
3. **Given** the option on, **When** the user updates `claude` in place, **Then** sessions opened afterwards use the new version with no change in Coris.
4. **Given** the option on, **When** the user turns it off, **Then** the next Claude Code process uses the one that comes with the adapter.
5. **Given** Claude Code is running a turn, **When** the option changes, **Then** that turn is not stopped, and the row says "Used from the next session" until a process with the new choice runs.
6. **Given** Claude Code's process runs but no session in it is at work, **When** a session is opened or reconnected after the change, **Then** it uses the new choice.

---

### User Story 2 - Know when it does not work, and go back (Priority: P1)

The user's `claude` is missing, or too old for the adapter. Coris says which and the user is chatting again in one click.

**Why this priority**: the option runs a combination nobody tested; without the way back it can leave the user stuck.

**Independent Test**: with the option on and no `claude`, a session starts and Settings says the adapter's own is used. With the option on and a session that failed, the notice offers "Use the adapter's Claude Code", which turns the option off and starts the session again.

**Acceptance Scenarios**:

1. **Given** the option on and no `claude` on the search path, **When** the row renders, **Then** it says "claude not found on your search path; using the one that comes with the adapter", and sessions start with that one.
2. **Given** the option on and a session that failed, **When** its notice shows, **Then** it gives the adapter's reason and offers "Use the adapter's Claude Code" beside "Retry".
3. **Given** that action, **When** the user presses it, **Then** the option is turned off and the session is started again with the adapter's Claude Code.
4. **Given** the option off, or an agent other than Claude Code, **When** a session fails, **Then** the action is not offered.

### Edge Cases

- A workspace or project settings file sets the option: ignored. A repository must not choose which program runs.
- The user defined their own agent with the id `claude-code`: the option is not shown and changes nothing; that entry's environment is the user's.
- The adapter comes from the search path or `npx` (`061`): the option applies the same way.
- `claude` is installed or removed while Coris runs: seen when the agents are looked up again, as for every agent command.
- Two windows: the setting is one; each window applies it to its own process.
- The settings file cannot be written: the change is refused with the reason, as for other settings.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Coris MUST have a setting, off by default and readable from the user layer only, that makes the built-in Claude Code agent use the installed `claude`. Core tests: default, on, ignored in a workspace and a project layer.
- **FR-002**: With it on, the `claude` first on the login search path MUST be handed to the adapter as the program to use, by the path found there and not what it links to, so an update in place is followed. Core tests.
- **FR-003**: Finding it MUST be a file check; Coris MUST NOT run it to learn its version (constitution III).
- **FR-004**: With it on and no `claude` found, the adapter MUST be started as if it were off, and Settings › Agents MUST say so. Core and window tests.
- **FR-005**: It MUST apply to the built-in Claude Code only: not to Codex, a user's agent, or one that replaces the built-in. Core tests.
- **FR-006**: A change MUST NOT stop a session at work. When a session is opened or reconnected, a process that no longer matches what Coris would start MUST be replaced if none of its sessions is at work; its other sessions MUST reconnect on their next message. This also holds for a changed adapter version (`061` FR-007). Window tests: replaced when idle, kept when at work.
- **FR-007**: Settings › Agents MUST show the option under Claude Code with its state, the file used, or that none was found. Window tests.
- **FR-008**: A failed session of an agent using the installed `claude` MUST offer "Use the adapter's Claude Code", which turns the option off and starts the session again. Window tests.
- **FR-009**: No credential MUST be read, stored or sent (constitution IV); signing in stays with Claude Code.

## Deviations

- Settings › Agents gains a switch and a line that `Settings.dc.html` @ `f57d32b` does not draw.
- Makes `061` US1 scenario 5 true for "a new session": before, a new session joined the running process and kept the older adapter until that process stopped.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: After updating `claude`, a user with the option on has its models in the next new session, with no action in Coris.
- **SC-002**: Turning the option on or off takes one click, and no session at work is interrupted.
- **SC-003**: From a session that failed with the installed `claude`, the user is back on the adapter's in one click.
- **SC-004**: With the option off, nothing about how Claude Code starts differs from before.

## Assumptions

- The adapter supports being told which Claude Code to use; both 0.117.1 and 0.119.0 do, and need 2.1.328 or newer.
- A `claude` other than the one an adapter was released with is normally compatible; when it is not, User Story 2 is the remedy.
- The adapter still downloads its own Claude Code; saving that space is out of scope.
- A new model appears only if the installed `claude` offers it. On 2026-12-22, 2.1.353 does not list Opus 5.6.
