# Feature Specification: A log of what agents were allowed to do

**Feature Branch**: `feat/094-decision-log` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-26

**Status**: Draft

**Input**: User description: "A decision log: which agent did what, and which rule allowed it, across all sessions"

**Design reference**: none yet. The screens listed below must be drawn in `shoaldev/shoal-design`, folder `coris/`, before the plan.

**Screens**: to be drawn: the tab "Decisions" with its filters, one opened entry, the empty state, the link in `screens/SettingsPermissions.dc.html`

**Depends on**: `015-settings-permissions` (how decisions are made, their reason), `027-agent-sessions` (requests, history), `089-session-messages` and `090-split-work` (decisions about sessions). With `091`, `092` and `093` their decisions are logged as well.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

A chat says "Allowed: mode Auto" beside a command. To know what four agents did this afternoon, the user has to open four chats and scroll. Nobody does that, and so rules and modes that let too much through go unseen.

This feature puts every decision in one list: when, which agent, in which session, what, whether it was allowed, and by whom: the user, a rule, an action, a mode, or nobody, because the agent never asked.

| Left out | Where it goes |
|---|---|
| What commands printed and what is in files | The chat of the session has it |
| Reading and searching that the agent did without asking | The chat has it. There are hundreds in each session, and they would hide the rest |
| Undoing what was done | Checkpoints (`064`) and git |
| Sending the log anywhere, or an account of a team | Not planned here |
| Export to a file | A later spec, if asked for |
| Proof against someone who changes the log | Not claimed: it is a file on the user's computer |
| Decisions from before this feature | Not taken over. The chats keep them |

## Clarifications

### Session 2026-12-26

Choices made while writing this spec; each can still be changed before the plan.

- Q: What of calls that never reached Coris, as an agent's own rules let them run? → A: Commands, edits and fetches of that kind are listed as "Not asked". They are not decisions, but a log without them would look complete and not be so.
- Q: How long is it kept? → A: 90 days. No setting at first.
- Q: Is it deleted with the session? → A: Yes. A user who deletes a session expects its words to be gone, and a command can say much. Archiving and closing keep it.
- Q: Does it hold prompts or answers? → A: No. Only what was to be done, and the decision.
- Q: Can the user act from it? → A: Yes, on what decides from now on: open the rule that allowed it, or deny such commands. It undoes nothing.
- Q: Does a failure to write the log stop the agent? → A: No. The user is told once.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See what happened (Priority: P1)

The developer comes back after an hour with three agents in mode Auto. They open Decisions, pick "Last hour" and "Commands", and see 41 commands: 38 allowed by the mode, two by a rule, one that they denied themselves. One command they did not expect; a click opens the chat at that place.

**Why this priority**: It is the feature. Working with several agents at once is what Coris is for, and trust in them needs a look back.

**Independent Test**: With two fake agents in two folders, make one request each that the user allows, a rule allows, mode Auto allows, a Deny rule refuses, and one command that never asks. Decisions shows all of them, newest first, each with the right reason, and a click opens the right chat at the right place.

**Acceptance Scenarios**:

1. **Given** a decision in any session of this workspace, **When** it is made, **Then** it is in the list: time, session, agent, folder, what (a command, a file, an address, another session), the outcome, and what decided.
2. **Given** an entry, **When** it shows what decided, **Then** it reads one of: "You, once", "You, for this session", "You, always", "Rule `cargo test *` · User", "Action Edit files · api", "Mode Auto", "Restricted folder", "In the sandbox", or "Not asked".
3. **Given** "Not asked", **When** the user points at it, **Then** it explains: "Claude Code ran this by its own rules, without asking Coris."
4. **Given** the filters, **When** the user picks a session, a folder, an agent, a kind, an outcome, what decided or a time, or types text, **Then** the list follows at once and says how many entries match.
5. **Given** an entry, **When** the user opens it, **Then** the whole command or path is shown, and "Open in Chat" goes to its place in the session, also an archived one.
6. **Given** the list is open, **When** new decisions come, **Then** they appear without moving what the user is looking at.
7. **Given** no entry yet, **When** the tab opens, **Then** it says since when Coris keeps the log and what will be in it.

---

### User Story 2 - From an entry to the rule (Priority: P1)

The unexpected command was allowed by the rule `npm *`, which the developer had added weeks ago. From the entry they open the rule and remove it.

**Why this priority**: Seeing that a rule is too wide is of use only if the user can find and change it.

**Independent Test**: Open an entry allowed by a rule and choose "Show Rule": Settings › Permissions opens at the right scope with that rule marked. Choose "Deny Such Commands" on another: a field with the suggested pattern shows, and nothing is saved before the yes.

**Acceptance Scenarios**:

1. **Given** an entry decided by a rule, an action or a mode, **When** the user chooses "Show Rule" or "Show Setting", **Then** Settings › Permissions opens at the scope where it is written, with it marked. If it is no longer there, the entry says "Removed since".
2. **Given** an entry about a command, **When** the user chooses "Deny Such Commands…", **Then** Coris suggests a pattern and the scope, both can be changed, and only the yes adds the Deny rule.
3. **Given** a rule added this way, **When** the next request comes in any session, **Then** it counts (`015` US4.7). The entry in the log stays as it was.

---

### User Story 3 - See what the user changed (Priority: P2)

**Why this priority**: Why something was allowed on Tuesday often lies in what was changed on Monday. The first two stories work without it.

**Independent Test**: Trust a folder, add a rule, choose mode Auto: three entries by "You" show, in their order between the commands.

**Acceptance Scenarios**:

1. **Given** trust given to or taken from a folder, a change to the permissions in Settings, or an "Always" answer, **When** it happens, **Then** an entry names it with the value before and after.
2. **Given** a settings file changed outside Coris, by an editor, a pull or an agent, **When** Coris takes it over, **Then** an entry says which file changed what about permissions, and that it was not changed in Coris.
3. **Given** `091`, `092` or `093`, **When** the user allows changed contents of a folder, turns the sandbox off for a session, lets a command run outside it, or lets an agent read a secret file, **Then** that is an entry too.
4. **Given** a filter "Changes to permissions", **When** picked, **Then** only these show.

---

### User Story 4 - Clear it (Priority: P2)

**Why this priority**: The log is the user's own data. Until this is built, deleting a session removes its part.

**Independent Test**: Clear the log: the list is empty, the database holds none of the old commands, and settings, rules, trust and chats are as before.

**Acceptance Scenarios**:

1. **Given** "Clear Decision Log…", **When** the user confirms, **Then** all entries of this workspace are gone, and the log starts again.
2. **Given** a session, **When** the user deletes it, **Then** its entries are deleted with it, and the dialog says so.

### Edge Cases

- **A request that was cancelled**, as the turn was stopped or Coris closed: "Cancelled", decided by nobody.
- **A permission given "for this session" that the agent keeps itself**: later calls do not reach Coris and read "Not asked". The first entry says so.
- **A plan, a question or a split answered**: a split and messages between sessions are entries; questions and plans are talk and are not.
- **A command with several commands in it**: one entry with the whole line, and the rule or rules that decided.
- **The same command many times in a row**: each is an entry; in the list, equal ones that follow each other fold into one with their number.
- **A command that holds a secret**: masked as in the traffic log before it is written. What the masking does not know stays readable; the site's page on privacy says so.
- **A secret file (`093`)**: its path is logged, never its contents.
- **A subagent**: the entry is its session's and names the subagent.
- **A side chat, a draft's session, attempts and parts of a split**: logged like any session, under their own title.
- **A session renamed later**: the list shows its present title.
- **A folder removed from the workspace**: its entries stay.
- **Two windows**: one log, the same list in both.
- **The disk is full or the database locked**: the decision holds, the agent goes on, and one message says since when the log has a gap. The list shows the gap as well.
- **Thousands of entries in an hour**: scrolling stays smooth, and writing never holds up an agent.
- **Text made to deceive**: commands are shown as plain text, with invisible characters made visible.

## Requirements *(mandatory)*

### Functional Requirements

**Writing**

- **FR-001**: Every permission request that Coris or the user answered or that was cancelled MUST be one entry, with what decided it as the decision itself knew it, not worked out afterwards.
- **FR-002**: Every command, edit and fetch that an agent reports and for which no request came MUST be one entry "Not asked". It MUST NOT be shown as allowed by the user or by Coris.
- **FR-003**: An entry MUST hold only what User Story 1, scenario 1 names, the rule, action or mode with its scope, and where it is in the chat. It MUST NOT hold prompts, answers, output, contents of files, account or usage.
- **FR-004**: Text MUST be masked as in the traffic log before it is written (constitution IV), and cut at a length the plan sets.
- **FR-005**: The log MUST stay in Coris's database on this computer. Nothing of it MUST be sent, given to an agent, or offered by Coris's own tools for agents (`089`).
- **FR-006**: Writing MUST NOT delay or change a decision, whatever happens to the log.
- **FR-007**: Entries older than 90 days MUST be removed, and those of a session with the session.

**Showing**

- **FR-008**: "Decisions" MUST be a tab of the window for all sessions of the workspace, with the filters of User Story 1. A session's menu MUST open it for that session.
- **FR-009**: The tab MUST say what is not in it: reading without a question, and what hooks, MCP servers and the scripts behind a command did.
- **FR-010**: Each entry MUST lead to its place in the chat while the session exists.
- **FR-011**: Acting from an entry MUST only open Settings or add a Deny rule after a yes. It MUST NOT offer to allow.

**All of it**

- **FR-012**: Making, masking, storing and finding entries MUST live in core crates and be tested without a window (constitution I, II).
- **FR-013**: Tests MUST prove, for each way a decision can be made (`015` FR-006), the right entry; that a call without a request reads "Not asked"; that a token in a command is not in the database; that the entries of a deleted session are gone; and that a log that cannot be written changes no decision.
- **FR-014**: Window tests MUST cover the list with each filter, an opened entry, "Open in Chat", "Show Rule", "Deny Such Commands…", clearing, and new entries while scrolled.
- **FR-015**: Everything MUST work by keyboard and give names to screen readers.
- **FR-016**: The same change MUST update `015` (a link to the log), `027` (deleting a session), `docs/ARCHITECTURE.md`, and the site's pages on permissions and privacy.

### Commands

| Command | Key | Where |
|---|---|---|
| Show Decisions | none | The palette, Settings › Permissions, the session's "⋯" menu for that session |
| Clear Decision Log… | none | The tab's menu, the palette |

### Key Entities

- **Entry**: time; session, agent and folder; kind; the command, path, address or session it is about; outcome: allowed, denied, cancelled, not asked; what decided it; its place in the chat.
- **What decided**: the user with how long it holds; a rule, an action or a mode with its scope; a restricted folder; the sandbox; or nobody.
- **Change to permissions**: what changed, before and after, and whether in Coris or in a file.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: For a fixed run with several fake agents, the log holds 100% of the requests and of the commands, edits and fetches without one, each once and with the right reason.
- **SC-003**: With 50,000 entries the tab opens, and a filter answers, within half a second on a developer's machine.
- **SC-004**: From opening the tab, a user finds which rule let a given command through in at most three steps, without opening a chat.
- **SC-005**: A made-up token in a command is in none of the files that Coris writes for the log.

## Assumptions

- Coris already keeps the reason of a decision with the request in each saved chat, and has the masking of the traffic log. The log takes the reason from the decision and not from its text in the chat.
- *Tried* on 2026-12-26: Claude Code (adapter 0.119.2) ran a reading of a file, `cat` and `grep` in the folder without a request, while a write outside the folder and `curl` did ask. So "Not asked" will be common for Claude Code.
- An agent reports the tools it uses. What it does not report cannot be in the log.
- `091`, `092` and `093` are not needed for this feature. Whichever is built later adds its entries (User Story 3, scenario 3).
- An agent that can write everywhere on the computer can also change this log. With `092` its commands cannot.
- User Stories 1 and 2 ship together; 3 and 4 can follow.
