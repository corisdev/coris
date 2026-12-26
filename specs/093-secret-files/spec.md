# Feature Specification: Ask before an agent reads a secret file

**Feature Branch**: `feat/093-secret-files` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-26

**Status**: Draft

**Input**: User description: "Protect files that hold secrets, such as .env and private keys: always ask before an agent reads them"

**Design reference**: none yet. The screens listed below must be drawn in `shoaldev/shoal-design`, folder `coris/`, before the plan.

**Screens**: to be drawn: the action and the list of files in `screens/SettingsPermissions.dc.html`, the request to read a secret file, the mark of a hidden content in the chat, the question before attaching one

**Depends on**: `092-command-sandbox` (without it commands cannot be kept from a file), `015-settings-permissions` (actions, layers), `027-agent-sessions` (requests, saved chats, attached files).

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

A project's `.env` stands in the folder the agent works in. *Tried* on 2026-12-26: asked for it, Claude Code read a `.env` with its own tool, with `cat` and with `grep`, and none of the three asked Coris. What it reads goes to the provider of the model, and into the chat that Coris saves.

With this feature a file that holds secrets is not like other files: an agent's reading it is always the user's decision, and commands cannot read it at all while they run in the sandbox.

Words used here: a **secret file** is one whose name is on the list of User Story 3. Coris goes by the name; it does not look for secrets inside files.

| Left out | Where it goes |
|---|---|
| Finding secrets inside other files, or in what a command prints | Not planned here. The masking of the traffic log stays as it is |
| Secret files outside the workspace (`~/.ssh`, `~/.aws`) | `015` "Read or write outside the workspace" for the agent's tools, `092` FR-003 for commands |
| Secrets committed to git, read from the history | Not covered; the page says so. A secret in the history is known to everyone who has the repository |
| Hooks and MCP servers that read files | Not covered: they run outside the sandbox, and trust decides about them (`091`, `051`) |
| Storing or filling in secrets | Not planned (constitution IV) |
| Agents the user added | Coris can only decide what they ask; the session says so |

## Clarifications

### Session 2026-12-26

Choices made while writing this spec; each can still be changed before the plan.

- Q: Ask or refuse? → A: Ask, for the agent's own reading. Now and then the user wants help with exactly that file. It can be set to Deny, not to Allow.
- Q: Does mode Auto answer it? → A: No. A secret that has left the computer cannot be taken back, so this always asks, like sending a message between sessions (`089`).
- Q: And commands? → A: They are kept from the file by the sandbox, without a question: nobody can tell from `npm test` whether it reads `.env`. That needs `092`.
- Q: Then a dev server or a test that needs `.env` fails in the sandbox? → A: Yes, until the user lets the commands of that session read the file (User Story 2). This is the price of the feature, so the way out must be one click.
- Q: What without the sandbox? → A: The agent's own reading still asks, and Settings say in plain words that commands can read the files. Coris does not claim a protection it does not have.
- Q: Does the user's yes put the content into Coris's saved chat? → A: No. Coris keeps no credentials (constitution IV). The chat says that the file was read, not what is in it.
- Q: Does changing a secret file ask as well? → A: It follows "Edit files". An agent that must read it first is asked for the reading.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The agent asks for the file (Priority: P1)

The developer asks why the app does not reach its database. The agent wants to look into `.env`. Coris asks "Let Claude Code read .env?" and says that its contents go to the agent's provider. The developer refuses and answers the question themselves.

**Why this priority**: It is the feature, and it closes a gap that exists today: the file is read without a word.

**Independent Test**: In a folder with a made-up `.env`, in mode Auto, have the real Claude Code read it: a request shows and waits. Deny: the made-up value is in no answer, no chat and no log. Allow once: the agent has it, and Coris's saved chat does not.

**Acceptance Scenarios**:

1. **Given** "Read secret files" is Ask, in any mode and with any Allow rule, **When** an agent wants to read a secret file with its own tool, **Then** a request shows the file's path and says that its contents go to the agent, with "Allow once", "Allow for this session" and "Deny".
2. **Given** "Read secret files" is Deny, **When** the agent tries, **Then** it is refused without asking, and the chat says so.
3. **Given** a search by the agent's own tool over the folder, **When** a secret file would match, **Then** its lines are not in the result, unless the user allowed that file.
4. **Given** the user allowed one file, **When** the agent wants another one, **Then** it asks again.
5. **Given** the user allowed a file, **When** the chat shows it, **Then** the entry reads "Read .env · contents not kept". The contents are not in Coris's saved chat, its copy or export, its search, its log or a notification; a diff of such a file shows its values while the session is open and is not kept either.

---

### User Story 2 - Commands cannot read it (Priority: P1)

The agent, refused, tries `cat .env`. The system refuses that as well. Later the developer wants the agent to start the dev server, which needs `.env`; they allow the commands of this session to read it.

**Why this priority**: Without it, User Story 1 is a sign on an open door. With it but without the way out, the feature would be turned off on the first day.

**Independent Test**: With the sandbox on, have the real agent run `cat`, `grep -r` and a script that opens the file: none gets the made-up value. "Let Commands Read It": the script does, in this session only.

**Acceptance Scenarios**:

1. **Given** the sandbox (`092`) is on, **When** any command opens a secret file in the session's folders, also through a script, **Then** it cannot read it.
2. **Given** a command that failed for this reason, as far as the agent says so, **When** it shows, **Then** its line says "Could not read .env" with "Let Commands Read It".
3. **Given** that button, **When** the user presses it, **Then** Coris says that the commands of this session, and through them the agent, can then read the file. After the yes it holds from the next message until the session ends, and the session shows it, with a way to take it back.
4. **Given** the sandbox is off or not available, **When** the session or Settings say what is protected, **Then** they read "Commands can read these files. Turn on Sandbox to keep them out".
5. **Given** an agent that reads files only by commands, as Codex does, **When** it wants a secret file, **Then** it is refused in the sandbox, and the button of scenario 2 is the way to allow it.

---

### User Story 3 - Say which files are secret (Priority: P2)

**Why this priority**: The list Coris brings covers most projects. Others have their own names.

**Independent Test**: Add `config/keys.json` to the list: a session asks for it from its next message on. Add `!.env.test`: that file no longer asks. A folder's settings file can add a name but not take one away.

**Acceptance Scenarios**:

1. **Given** Settings › Permissions, **When** it shows, **Then** SECRET FILES lists the names that count, those Coris brings and the user's own, and what the open folders have of them, by path only.
2. **Given** the list Coris brings, **When** nothing was changed, **Then** it holds `.env` and `.env.*` but not their examples (`.env.example`, `.env.sample`, `.env.template`), private keys (`*.pem`, `*.key`, `*.p12`, `*.pfx`, `id_rsa`, `id_ed25519` and their kind), `.netrc`, `.pgpass`, `.git-credentials` and password stores (`*.kdbx`).
3. **Given** a name or pattern, **When** the user adds it, **Then** it counts from the next message of every session; a pattern that starts with `!` takes files out again.
4. **Given** a workspace's or folder's settings, **When** they name files, **Then** they can add to the list and never take away, also in a trusted folder.

---

### User Story 4 - Not by the user's own slip (Priority: P2)

The developer types `@` and picks `.env.local` instead of `env.ts`.

**Why this priority**: It is the same leak by another way. It is rare, and the user acts themselves, so it comes after the rest.

**Independent Test**: Attach a secret file and send: a question comes first. Cancel: nothing is sent and the message is still in the box.

**Acceptance Scenarios**:

1. **Given** a message with a secret file attached, or one mentioned with `@`, **When** the user sends it, **Then** Coris asks once "Send .env.local to Claude Code?" with "Send", "Remove It and Send" and "Cancel".
2. **Given** "Send", **When** the message goes, **Then** the file's contents are not kept in Coris's saved chat, as in User Story 1.

### Edge Cases

- **A link to a secret file, or a secret file that is a link**: both the name and what it leads to count.
- **A command renames, copies or packs the file**: it must not open it to commands under another name. Copying and packing need reading and fail; for renaming the plan tests each sandbox, and where one lets it through the page says so.
- **A secret file made during the session**: it counts too. Where an agent's sandbox looks for the files only when a command starts, the plan measures the gap and the page names it.
- **Names in another case**, as `.ENV`, on a disk that does not tell them apart: they count.
- **A `.env` that the worktree setup copied (`065`)**: it is a secret file there as well.
- **Added folders (`085`)**: the list holds in them.
- **A command in the chat whose text holds the value**, as `API_KEY=… npm start`: not covered here; the masking Coris has applies where it applies today.
- **The user pastes a secret into the message**: not covered. It is the user's own text.
- **The editor**: opening and editing `.env` in Coris works as today; no agent learns of it.
- **Subagents**: as their session. A yes given in the session holds for them.
- **The saved chat of the agent itself** (`~/.claude`, `~/.codex`) holds what the agent read. Coris cannot change that, and the request says "goes to Claude Code and its provider".
- **Sessions saved before this feature**: Coris does not search them. The change log says that they may hold such contents and that deleting a session removes them from Coris.
- **A restricted folder**: reading asks and commands are refused, as everywhere.

## Requirements *(mandatory)*

### Functional Requirements

**Deciding**

- **FR-001**: `permissions` MUST get an action "Read secret files", Ask by default. Allow MUST NOT be possible; in a file it MUST read as Ask and be listed as a problem, as `015` FR-016 has it.
- **FR-002**: No mode, no rule and no other action MUST answer it. "Allow for this session" MUST hold for one file in one session.
- **FR-003**: Coris MUST tell the agents, when a session opens, that these files need a request, so that they reach Coris at all. It MUST NOT write into the project or the user's settings of the agent for it.
- **FR-004**: The agent's own tools for reading and for searching MUST both be covered.
- **FR-005**: Whether a file is secret MUST be decided by its name and by its real place, with one rule in one place for tools, commands, attached files and the page.

**Commands**

- **FR-006**: With the sandbox on, no command MUST be able to read a secret file in the session's folders, except after "Let Commands Read It".
- **FR-007**: "Let Commands Read It" MUST come only from the user, hold for the files it names and this session, and not be saved as a setting.
- **FR-008**: Coris MUST NOT say or suggest that commands are kept out where the sandbox is off, not available, or known to leave a gap.

**Keeping nothing**

- **FR-009**: The contents of a secret file that pass through Coris MUST NOT be written to its database, saved chat, traffic log, export, notifications or decision log (`094`), whether an agent read it, changed it, or the user sent it.
- **FR-010**: Where Coris cannot tell that an output holds such contents, as after "Let Commands Read It", the question MUST say that they may appear in the chat and be saved with it.

**All of it**

- **FR-011**: The list, its patterns and the decision MUST live in core crates and be tested without a window (constitution I, II). The agents' own rules MUST NOT leave `coris_agent` (constitution V).
- **FR-012**: Unit tests MUST prove: the request in every mode and with an Allow rule for everything; the patterns with `!`, links and case; that a folder cannot take a name away; and that a made-up value is found nowhere in the database, the log and the export after an allowed read, a change and a sent file.
- **FR-013**: Tests with the real agents, run by hand with made-up values, MUST prove User Story 1, scenario 1 to 3, and User Story 2, scenario 1, for Claude Code and what holds of them for Codex.
- **FR-014**: Window tests MUST cover the request, the hidden contents, "Let Commands Read It", the list in Settings and the question before sending.
- **FR-015**: Everything MUST work by keyboard and give names to screen readers.
- **FR-016**: The same change MUST update `015` (actions, the list), `027` (saved chats, attached files), `092` (what the sandbox hides), `docs/ARCHITECTURE.md`, and the site's pages on permissions and privacy.

### Key Entities

- **Secret files list**: patterns in order, each with where it is set; those of Coris first.
- **Read request**: the file, the agent, the answer: once, for this session, denied.
- **Opened to commands**: a session, the files, since when.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: With a made-up `.env` and the sandbox on, the real Claude Code gets the value in 0 of these tries without the user's yes: its reading tool, its search tool, `cat`, `grep -r`, a script; in each of its modes that Coris offers.
- **SC-003**: After an allowed read, a search for the made-up value finds it in none of the files that Coris writes.
- **SC-004**: In a project without secret files, a session asks not one question more than before.
- **SC-005**: Starting a dev server that needs `.env`, in the sandbox, takes the user one button and one yes for each session.

## Assumptions

- *Tried* on 2026-12-26 with Claude Code (adapter 0.119.2) on macOS, a small model and a made-up `.env`. Without extra settings, its reading tool, `cat .env` and `grep -r` ran without a request to Coris. So "Read files in the workspace" at Ask or Deny does not hold for them today either; that is a gap of `015`, and the plan says whether the same means close it.
- *Tried* in the same run, with settings that Coris passes when it opens the session: a rule to ask made the reading tool ask, also in the agent's own auto mode, but not `cat` or `grep`. With the sandbox told to hide the file, `cat`, `grep` and a Python script could not read it, while the reading tool still asked. Both together give User Stories 1 and 2. The sandbox needed whole paths; a pattern without one had no effect.
- *Tried* with the sandbox of Codex CLI 0.177.4 by itself: one of its permission profiles kept `cat` and `grep` from `.env`. Whether its adapter can be told to use such a profile is open, and profiles are marked as beta. If it cannot, Codex sessions read "Commands can read these files", and the rest ships for Claude Code.
- By the documentation, Codex on Linux finds the files that match a pattern when a process starts.
- Not tried: the agent's own search tool, renaming the file, and Linux.
- User Stories 1 and 2 ship together, after `092`; 3 and 4 can follow.
