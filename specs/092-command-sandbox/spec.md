# Feature Specification: Run an agent's commands in a sandbox

**Feature Branch**: `feat/092-command-sandbox` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-26

**Status**: Draft

**Input**: User description: "An operating system sandbox for the commands an agent runs, using Claude Code's and Codex's own sandboxes where possible"

**Design reference**: none yet. The screens listed below must be drawn in `shoaldev/shoal-design`, folder `coris/`, before the plan.

**Screens**: to be drawn: the section "Sandbox" in `screens/SettingsPermissions.dc.html`, the request for a network address, the request to run a command outside the sandbox, the mark in the session

**Depends on**: `015-settings-permissions` (actions, modes, rules), `027-agent-sessions` (requests, modes of the agent), `065-worktree-setup-run` (worktrees), `085-session-options-account` (added folders). `091-folder-contents` lists what a repository says about the sandbox.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

Coris decides on what a command says. It cannot know what the command does: `npm test` runs whatever the project calls a test, and "Read or write outside the workspace: Deny" looks at the paths an agent names, not at those a script opens. Only the operating system can hold that line.

Claude Code and Codex each bring a sandbox. This feature lets the user turn it on in one place, makes what it asks part of Coris's permissions, and says plainly where it does not reach.

In the sandbox a command can write to the session's folders and a temporary folder, and reach only network addresses that were allowed.

| Left out | Where it goes |
|---|---|
| A sandbox of Coris's own around the whole agent | Not planned here. The agents' own already hold for the commands, and the agent itself needs the network and its settings |
| Agents the user added, and agents without a sandbox | They run as today, and the session says so |
| The agent's own tools for reading and editing, hooks and MCP servers | They run outside the agents' sandboxes. Tools ask as in `015`; hooks and servers are covered by trust (`091`, `051`) |
| The user's terminals, tasks, git and tests in Coris | Unchanged: the user starts them |
| A list of addresses that are always allowed | A later spec, if asked for |
| Containers, virtual machines, the cloud | Not planned |
| Hiding the project's own secret files from commands | `093-secret-files` |

## Clarifications

### Session 2026-12-26

Choices made while writing this spec; each can still be changed before the plan.

- Q: Coris's own sandbox or the agents'? → A: The agents'. *Tried*: both can be turned on by Coris without a file in the project, and both held (Assumptions). Writing one again for two systems is much work for the same result.
- Q: Is it on from the start? → A: No. Tools that need the network, another folder or a running service (package managers, Docker, `gh`) meet the sandbox, and a user who did not choose it would see broken commands. Codex keeps the sandbox its own mode has today.
- Q: Does a command still ask when it runs in the sandbox? → A: Yes, as set in "Run terminal commands". The user can let commands in the sandbox run without asking (User Story 4), which is the main gain: fewer questions, with a limit that holds.
- Q: May a command leave the sandbox? → A: Only when the user says so for that one command. Mode Auto and Allow rules do not count for it: they were given for work within the limit.
- Q: What if the sandbox cannot start? → A: No command runs without it silently. The session says why, and the user can turn it off for that session.
- Q: Can a project turn it off? → A: No, not even a trusted one. A project can turn it on.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Commands stay in the folder (Priority: P1)

The developer turns on "Sandbox" and lets Claude Code run the project's scripts. One of them tries to change a file in the home folder. It fails, and the chat says that the sandbox stopped it.

**Why this priority**: This is the feature: a limit that holds whatever the command turns out to do.

**Independent Test**: With the sandbox on, have the real agent run a script that writes one file in the folder and one in the home folder: the first is there, the second is not. With it off both are there.

**Acceptance Scenarios**:

1. **Given** Settings › Permissions, **When** the user turns "Sandbox" on, **Then** new sessions of Claude Code and Codex run their commands in it, and open sessions from their next message on, a running turn ending first.
2. **Given** the sandbox is on, **When** a command writes outside the session's folders and the temporary folder, also through a script it starts, **Then** the write fails, whatever mode, rule or earlier answer allowed the command.
3. **Given** a session, **When** the sandbox is on for it, **Then** the session shows it beside the mode, and a click says what commands can write and reach, and what is not covered: the agent's own tools, hooks and MCP servers.
4. **Given** an agent without a sandbox, **When** its session shows, **Then** it reads "No sandbox for this agent", and the rest works as today.
5. **Given** a session in a worktree, **When** the agent commits there, **Then** it works, though git keeps its data in the main folder; the hooks and the configuration of that repository cannot be changed by it.
6. **Given** a command that failed because of the sandbox, as far as the agent says so, **When** it shows in the chat, **Then** it is marked "Stopped by the sandbox".

---

### User Story 2 - Decide about the network by address (Priority: P1)

The agent runs `npm install`. Coris asks "Connect to registry.npmjs.org?". The developer allows it for this session. Later a script wants to reach an address they do not know, and they refuse.

**Why this priority**: A command that reads the project and can send it anywhere is the larger half of the risk. Without the question every install would simply fail.

**Independent Test**: With "Use the network" at Ask and a sandboxed session, have the agent fetch from a local test server under a name: a card names the address. Deny: the command fails and the server saw nothing. Allow: it works.

**Acceptance Scenarios**:

1. **Given** the sandbox is on and "Use the network" is Ask, **When** a command reaches for an address not yet allowed, **Then** a request shows the address and the command, with "Allow once", "Allow for this session" and "Deny".
2. **Given** "Use the network" is Deny, **When** a command reaches out, **Then** it is refused without asking; at Allow, or in mode Auto unless it is Deny, it goes through.
3. **Given** an agent that cannot ask for an address but only for the network as a whole, **When** it asks, **Then** the request says so in these words and is not shown as one for an address.
4. **Given** the sandbox is off, **When** Settings show, **Then** "Use the network" says that commands can reach the network without this question, as it is today.

---

### User Story 3 - When a command needs more (Priority: P1)

The agent wants to run `docker compose up`, which cannot work in the sandbox. Coris asks whether this one command may run outside it.

**Why this priority**: Without a way out for one command, users would turn the whole sandbox off.

**Independent Test**: In mode Auto with an Allow rule for the command, have the fake agent ask to run it outside the sandbox: a card shows and waits. Allow once: it runs outside; the next command is in the sandbox again.

**Acceptance Scenarios**:

1. **Given** an agent that asks to run a command outside the sandbox, **When** the request shows, **Then** it says "Run outside the sandbox?" with the command and the reason the agent gives. It offers "Allow once" and "Deny", nothing that lasts.
2. **Given** mode Auto, an Allow rule or User Story 4, **When** such a request comes, **Then** the user is asked all the same. A Deny rule refuses it without asking.
3. **Given** the session's sandbox control, **When** the user turns it off for this session, **Then** Coris asks once and says what that means; the session shows "Sandbox off" for as long as it lasts, and other sessions keep theirs.
4. **Given** a mode of the agent's own that has no sandbox, **When** the user picks it while the sandbox is on, **Then** the same question comes first.

---

### User Story 4 - Fewer questions in the sandbox (Priority: P2)

**Why this priority**: It is what users get for the sandbox day by day. The first three stories are of use without it.

**Independent Test**: Set "Commands in the sandbox" to Allow, mode Ask: `cargo test` runs without a card in a sandboxed session, and asks in a session without a sandbox. A Deny rule still refuses.

**Acceptance Scenarios**:

1. **Given** the sandbox is on, **When** the user sets "Commands in the sandbox" to Allow, **Then** a command that runs in it does not ask, also in mode Ask, and its line in the chat says "Allowed: in the sandbox".
2. **Given** that setting, **When** a command matches a Deny rule, pushes to a remote with "Push to a remote" at Ask or Deny, or runs in a session without the sandbox, **Then** the setting does not count.
3. **Given** the default, **When** nothing was chosen, **Then** it reads "As Run terminal commands", and nothing changes.

---

### User Story 5 - Tell when it does not work (Priority: P1)

**Why this priority**: A sandbox that is believed to be on and is not, is worse than none. It ships with User Story 1.

**Independent Test**: On Linux without the needed programs, start a session with the sandbox on: no command runs, the session names what is missing, and "Turn Off for This Session" goes on without it.

**Acceptance Scenarios**:

1. **Given** the system lacks what the sandbox needs, **When** a session would start with it, **Then** the session says what is missing and how to install it, with "Try Again" and "Turn Off for This Session". No command runs until then.
2. **Given** the same, **When** Settings show, **Then** the section says so beside the switch.
3. **Given** an agent too old to be told about the sandbox, **When** its session starts, **Then** it reads as an agent without one and never as sandboxed.

### Edge Cases

- **A restricted folder**: commands are refused there anyway (`015`); nothing changes.
- **Added folders (`085`)**: commands can write in them too, from the moment they are part of the session.
- **A symbolic link in the folder that leads outside**: a write through it fails.
- **Builds that write to a cache in the home folder** (`~/.cargo`, `~/.npm`): they fail or ask to run outside. Which common ones can be opened without risk is for the plan; a cache whose contents run later in other projects is not one of them.
- **The project's settings loosen the sandbox** (commands left out of it, more folders, more addresses): in a restricted folder they are not read. In a trusted one they are listed by `091` as something that lets the agent do more, and count only once allowed. If the agent then runs a command outside the sandbox, Coris must not call it sandboxed.
- **The user's own settings of the agent already turn its sandbox on**: Coris leaves it on, whatever its own switch says, and shows it as on.
- **The agent's own auto mode refuses a new address without a request**, as Claude Code's does: Coris cannot answer what it is not asked. The command fails, and its line says that the agent refused the address by itself.
- **Subagents and commands in the background**: they are in the same sandbox.
- **`git push` in the sandbox**: it reaches for the network and may need keys that the sandbox hides. The request of User Story 3 is the way out.
- **Ports**: a server the agent starts can listen on this computer for the browser check (`088`) and for the user; whether it needs a setting is for the plan.
- **The switch is changed while a turn runs**: it holds from the next message on, and the session says so.
- **Windows**: the agents have no sandbox there; the section says "Not available on this system".

## Requirements *(mandatory)*

### Functional Requirements

**The limit**

- **FR-001**: With the sandbox on, commands of Claude Code and Codex MUST run in the agent's own sandbox, told by Coris when the session or the agent starts. Coris MUST NOT write into the project or the user's settings of the agent for it.
- **FR-002**: A command in it MUST be able to write only in the session's folders, what git needs for a worktree, and a temporary folder.
- **FR-003**: Credentials of the user in known places (SSH, cloud tools) MUST stay unreadable to commands where the agent's sandbox can do so. Where it cannot, the page MUST say so.
- **FR-004**: If the sandbox cannot start, no command MUST run in its place without it.
- **FR-005**: The switch MUST be a setting under `permissions`. A workspace's or folder's layer can turn it on, never off, also in a trusted folder; this is an exception to `015` FR-014 and MUST be written there.
- **FR-006**: What a session shows MUST be what holds for it, by the agent's own word where it gives one, not what the setting says.

**Asking**

- **FR-007**: A request for a network address MUST be decided by "Use the network", with the address shown whole and as plain text.
- **FR-008**: A request to leave the sandbox MUST be told apart from others and MUST always be answered by the user, unless a Deny rule or action refuses it. If an agent leaves the sandbox without a request Coris can tell apart, Coris MUST turn that ability off.
- **FR-009**: "Commands in the sandbox" MUST count only for a command that Coris knows runs in it, MUST come after Deny rules, restricted folders and "Push to a remote", and MUST be at "As Run terminal commands" by default.
- **FR-010**: "Allow for this session" for an address MUST end with the session and not reach another one.

**All of it**

- **FR-011**: What is asked and allowed MUST be decided in `coris_agent`; the agents' own options and protocol types MUST NOT leave it (constitution I, V).
- **FR-012**: Unit tests MUST prove the order of FR-008 and FR-009 in every mode, that a folder cannot turn the switch off, and that an agent without a sandbox is never shown with one.
- **FR-013**: Tests with the real agents, run by hand on macOS and Linux, MUST prove for each: a write outside fails, also from a script and through a link; an address that was not allowed is not reached; a commit in a worktree works; nothing runs when the sandbox cannot start.
- **FR-014**: Window tests MUST cover the section in Settings, both requests, turning it off for a session, and the message of User Story 5.
- **FR-015**: Everything MUST work by keyboard and give names to screen readers.
- **FR-016**: The same change MUST update `015` (settings, order of decisions, FR-014), `docs/ARCHITECTURE.md`, and the site's page on permissions with what the sandbox does not cover.

### Key Entities

- **Sandbox setting**: on or off for each layer, and what "Commands in the sandbox" may do.
- **Sandbox of a session**: on, off by the user, not available with a reason, or none for this agent.
- **Network request**: the address, the command, the answer and how long it holds.
- **Request to leave the sandbox**: the command, the agent's reason, the answer for this one time.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: In the runs of FR-013 on both systems and with both agents, 0 writes outside and 0 connections to an address that was not allowed succeed.
- **SC-003**: In 100% of the tests where the sandbox cannot start, 0 commands run.
- **SC-004**: In a fixed task (edit, build, test, commit in a Rust and in a web project whose packages are there already), a session with "Commands in the sandbox" at Allow asks at most once, where mode Ask without a sandbox asks for each command.
- **SC-005**: A user can say from the session alone, without Settings, whether its commands are confined.

## Assumptions

- *Tried* on 2026-12-26 on macOS with Claude Code (adapter 0.119.2): given the sandbox options when the session opened, a command's write to the home folder failed with "operation not permitted"; `curl` brought a request that named the address `example.com`; in the agent's own auto mode the address was refused without a request. In the settings used, commands could not leave the sandbox. Whether a request to leave it can be told apart was not tried (FR-008).
- *Tried* on the same day on macOS with the sandbox of Codex CLI 0.177.4, by itself and not through its adapter: a write outside the folder failed; reading was open everywhere. The network is off by default by its documentation. Its adapter sends the sandbox with each turn; how a request to leave it looks is for the plan.
- Not tried: Linux. By the documentation Claude Code needs `bubblewrap` and `socat` there, and nothing more on macOS.
- By the documentation, only commands run in the sandbox of Claude Code. Its tools for files, hooks and local MCP servers do not.
- The sandboxes are the agents' work. A hole in one is theirs to close; Coris says which agent's sandbox it is.
- User Stories 1, 2, 3 and 5 ship together; 4 can follow.
