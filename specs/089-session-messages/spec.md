# Feature Specification: Between sessions

**Feature Branch**: `feat/089-session-messages` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-25

**Status**: Draft

**Input**: User description: "Between sessions: an agent lists, reads, messages, renames and archives other sessions; and suggests work to open a new session for"

**Design reference**: `shoaldev/shoal-design` @ `94ba595`, folder `coris/`

**Screens**: `screens/SessionMessages.dc.html` (cards 1 to 12), `screens/SettingsPermissions.dc.html` (four new actions), `screens/NewSession.dc.html` (a draft from a suggested task), `screens/Main.dc.html` and `screens/ChatDetails.dc.html` (Send to Session…), `screens/SideChat.dc.html` (selection menu), `screens/AgentFlow.dc.html` (notes of cards 1 and 7), `screens/MenuBar.dc.html`, `screens/CommandPalette.dc.html`

**Depends on**: `027-agent-sessions` (sessions, permission card, "need you"), `028-chat-details` (queue, quotes, message toolbar), `015-settings-permissions` (actions), `051-mcp-servers` (how agents get tools), `065-worktree-setup-run` (archive).

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

A session knows nothing of the others. The user carries text between them by hand. This spec lets the user send text to another session in two steps, and lets an agent do so under the user's control, also between different agents.

| Left out | Where it goes |
|---|---|
| Messages to several sessions at once | A later spec, if asked for |
| Between workspaces, windows of other workspaces, or computers | Not planned |
| Sending files | Not planned; the text can name a path |
| An agent that starts a session | Not planned: it can only suggest one. Several for one task are in `090-split-work`: the agent proposes, the user approves the whole card, and Coris starts them |
| Claude Code's own messages between its sessions | Switched off in Coris: only Claude Code has them, and they would go around Coris's question and count |

## Clarifications

### Session 2026-12-25

Choices made while writing this spec; each can still be changed before the plan.

- Q: What does an agent see? → A: Sessions of the same workspace, not side chats, not subagents, not those of another workspace. Reading gives messages, not files and not the output of tools.
- Q: Is a message from another session the user's word? → A: Never. It approves nothing and answers nothing, and the receiving session keeps its own mode and rules.
- Q: What is allowed at first? → A: Nothing without a question: all four actions are Ask. The design has Allow for listing and reading, but what was said in a Claude Code session would then reach Codex's provider, and the other way round, unasked. The user can set it to Allow. Sending and archiving cannot be set to Allow. (Deviation)
- Q: How long does "Allow for these two sessions" hold? → A: Until it is stopped, one of the two is archived, or Coris is closed. The design does not name the last. (Deviation)
- Q: And a session in a folder that is not trusted? → A: Its agent gets none of these tools. The user can still send from and to it. Otherwise text from an untrusted repository could reach the other sessions through its agent. (Choice of this spec)
- Q: What if the ten are used up and the two are not allowed? → A: The pause comes, not the permission card. It shows the whole text, and Continue allows that one message. (Planning, 2026-12-26)
- Q: How does the agent learn what happened after its call was answered, such as a message the user removed from the queue? → A: The step changes at once; the agent is told with its next call of one of these tools. Coris starts no turn for it. (Planning, 2026-12-26)
- Q: What are the limits? → A: 20,000 characters for a message or a prompt, 100 for a name; reading gives 12 messages, at most 50 and 40,000 characters. (Planning, 2026-12-26)
- Q: What counts as "a word from the user"? → A: A message the user sends in one of the two sessions. An answer to a permission does not.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Send text to another session (Priority: P1)

The API session answers that orders have a new field. The developer presses "Send to Session…", picks the cart test session, adds a line there and presses Enter.

**Why this priority**: It works with every agent, needs no permission, and is useful alone.

**Independent Test**: With two sessions of different agents, send an answer from one to the other: the second's message box holds it as a quote with its source, its draft is still there, and neither agent has got anything until Enter.

**Acceptance Scenarios**:

1. **Given** a message, a selection in one, or the session's "⋯" menu, **When** the user picks "Send to Session…", **Then** a picker lists the workspace's other sessions, the latest first, with agent, folder, branch and state, and "New session". From the "⋯" menu it takes the agent's last answer.
2. **Given** the picker, **When** the user types, **Then** it filters by name, agent, folder and branch. ↑ ↓ choose, Enter sends to the message box, Ctrl Enter also opens that session, Esc closes and changes nothing.
3. **Given** a session that cannot take text, such as one in a terminal, **When** the picker shows, **Then** it stays in the list, disabled, with the reason.
4. **Given** a chosen session, **When** the text lands, **Then** its message box has it as a quote that names the session and agent it came from. The quote can be edited or removed, a draft stays, and nothing is sent. The user stays where they are; a toast offers Open, and the other row reads "Draft".
5. **Given** the user sends it, **When** the agent gets it, **Then** it is the user's message with the quote and its source.
6. **Given** "New session", **When** chosen, **Then** a draft opens with the text in it, not sent.
7. **Given** no other session, **When** the picker opens, **Then** it says so and offers "New session".

---

### User Story 2 - An agent sends a message, once the user agrees (Priority: P1)

Claude Code, in the API session, wants to tell the Codex session about the field. The developer reads the whole text and presses "Allow once".

**Why this priority**: The core of the request, and the part that must not go wrong.

**Independent Test**: In Auto mode the fake agent sends a message to another session: the card shows from, to and the full text; Deny delivers nothing and the agent gets the reason; "Allow once" delivers that text and the next one asks again.

**Acceptance Scenarios**:

1. **Given** an agent that wants to send the first message to a session, in any mode, **When** the call comes, **Then** a card shows both sessions with agent, folder and state, the full text, that it starts a turn there and uses that agent's plan, and "Allow once", "Allow for these two sessions" and "Deny".
2. **Given** "Allow for these two sessions", **When** pressed, **Then** later messages between them go through in both directions, and both show "Exchanges messages with <name> · 3 of 10" with "Stop Messages" over the message box.
3. **Given** Deny, **When** pressed, **Then** the agent is told, and the same text to the same session in that turn is refused without asking again.
4. **Given** the sender's session is not on screen, **When** the card waits, **Then** the session counts in "need you". A dialog, toast or notification can only open it, not allow.
5. **Given** the action is set to Deny in Settings, **When** the agent tries, **Then** it is refused without asking.
6. **Given** a message was delivered, **When** the chat shows, **Then** the sender has a step "Sent a message to <name>" that opens the text, with who allowed it.

---

### User Story 3 - Receive a message (Priority: P1)

**Why this priority**: The other half of User Story 2.

**Independent Test**: Deliver to an idle session: a turn starts and the card is not the user's bubble. Deliver to one that works: it waits in the queue. Deliver while a permission waits: that permission is still open.

**Acceptance Scenarios**:

1. **Given** an idle session, **When** a message arrives, **Then** a card on the left with an envelope, the sender's name as a link, its agent and the time shows, and a turn starts.
2. **Given** a session that works or waits for the user, **When** it arrives, **Then** it joins the queue with an envelope and the sender's name. It can be moved or removed, not edited; removed, the sender is told. It never steers into the running turn.
3. **Given** a permission, a question or a plan that waits, **When** a message arrives, **Then** none of them is answered by it.
4. **Given** the text holds "/compact" or another command, **When** it is delivered, **Then** it is text; no command runs.
5. **Given** the receiving agent gets it, **When** it reads it, **Then** the message says that it comes from another session and not from the user.

---

### User Story 4 - No endless conversations (Priority: P1)

**Why this priority**: Two agents that answer each other spend two plans while nobody looks. It ships with User Story 2 or not at all.

**Independent Test**: Let two fake agents answer each other without end: exactly ten messages are delivered, the eleventh waits, and both sessions show the pause. Continue delivers it and nine more.

**Acceptance Scenarios**:

1. **Given** 10 messages between two sessions, both directions together, with no word from the user in either, **When** the next comes, **Then** it is held, both sessions show "Messages are paused" with the waiting text, "Continue" and "Stop Messages", and count in "need you".
2. **Given** Continue, **When** pressed, **Then** the waiting message is delivered and counts as the first of 10 more.
3. **Given** "Stop Messages", here or over the message box, **When** pressed, **Then** the permission ends, the waiting message is not sent, its sender is told, and the turns that run go on. The next message asks again.
4. **Given** the user sends a message in one of the two, **When** it goes out, **Then** the count starts again.
5. **Given** it is answered in one session, **When** the other shows, **Then** the pause is gone there too.

---

### User Story 5 - An agent looks around and tidies up (Priority: P2)

**Why this priority**: Without a list an agent does not know whom to write to, so listing ships with User Story 2. Reading, renaming and archiving can follow.

**Independent Test**: The fake agent lists sessions and gets those of the workspace only; it asks to archive one with three uncommitted files: the card names them, Deny has the focus, and after "Archive Session" the worktree is still there.

**Acceptance Scenarios**:

1. **Given** listing and reading is set to Ask and the mode is not Auto, **When** the agent first lists or reads sessions, **Then** a card says which agent asks, for the list or for which session, and that what it reads goes to its provider, with "Allow once", "Allow for this session" and "Deny". "This session" is the asking one, for both listing and reading, until Coris is closed.
2. **Given** listing is allowed, **When** the agent lists sessions, **Then** it gets name, agent, folder, branch and state of each session of the workspace, and the chat shows one step with the number.
3. **Given** reading is allowed, **When** the agent reads a session, **Then** it gets the last messages up to a limit, and the step says how many and of which session. A session of another workspace is refused with that reason.
4. **Given** renaming is set to Ask and the mode is not Auto, **When** the agent renames a session, **Then** a card shows the old and the new name with "Allow once", "Always allow renaming" and "Deny"; afterwards the step has Undo.
5. **Given** archiving, **When** the agent asks for it, in any mode, **Then** a card says what would end or be lost, with numbers: the running turn and its time, running commands, uncommitted files, the worktree with its size. Deny has the focus.
6. **Given** that card, **When** it shows, **Then** "Also remove the worktree" is not ticked; ticked, it says how many files are lost and the button reads "Archive and Remove Worktree". The branch and the transcript stay.
7. **Given** the agent's own session, **When** it wants to archive it or message it, **Then** it is refused.

---

### User Story 6 - Know why it did not arrive (Priority: P2)

**Why this priority**: A message that vanishes makes an agent wait or repeat itself.

**Independent Test**: Send to an archived, a closed, a waiting, a terminal and a signed-out session: each gives the sender the words of the table, and no session is opened.

**Acceptance Scenarios**:

1. **Given** the other session cannot take it, **When** the message is sent, **Then** it goes as this table says, and the step and the agent get the same words:

   | The other session | What happens | Offered |
   |---|---|---|
   | Archived | Not sent | Reopen |
   | Closed | Kept, delivered when the user opens it | Open |
   | Waits for the user | Queued behind the answer | Open |
   | In a terminal | Not sent | Copy |
   | Its agent does not start | Kept, with the reason | Try again |
   | Denied | Not sent | |

2. **Given** a kept message, **When** the user opens that session, **Then** it stands there with "It came while this session was closed.", "Start Turn" and "Remove". No turn starts by itself.
3. **Given** any of these, **When** it happens, **Then** Coris does not try again and opens no session by itself.

---

### User Story 7 - Suggested tasks (Priority: P3)

While it works, the agent notices a library with a known bug. It suggests that as a task of its own and goes on.

**Why this priority**: Useful, but nothing else needs it.

**Independent Test**: The fake agent suggests three tasks: one card shows them, no session starts. "Start Session" opens a draft with folder and prompt that says who suggested it, and nothing is sent.

**Acceptance Scenarios**:

1. **Given** an agent suggests a task, **When** it arrives, **Then** a card shows title, reason and the prompt, with "Start Session", "Do It Here" and "Dismiss". Several from one turn are one card, whose rows open.
2. **Given** "Start Session", **When** pressed, **Then** a New session draft opens with folder and prompt filled in and "Suggested by Claude Code in <name> · not sent", with Clear.
3. **Given** "Do It Here", **When** pressed, **Then** the prompt goes into this message box, after a draft, and is not sent.
4. **Given** Dismiss, **When** pressed, **Then** the task goes, with Undo. The agent is told nothing.

### Edge Cases

- **An agent that does not take Coris's tools**: it cannot list, read, send or suggest, and one line in the session says so when the user looks for it. User Story 1 works in both directions.
- **Three sessions in a circle**: each pair has its own permission and its own count of 10.
- **Two messages at once to one session**: they arrive in the order Coris got them.
- **The sender is archived or its turn stopped after sending**: a delivered or queued message stays; one that waits for permission is dropped.
- **The receiving session is archived while a message is queued**: it is not delivered; the sender is told.
- **The name changes while a card is open**: the card follows; the session is the one asked for, not one with the same name.
- **The text is longer than the limit**: refused with the limit, not cut.
- **A long text**: folded after six lines in the chat, never in the permission card.
- **Attempts (`066`)**: they are sessions as any other, but an attempt does not see the others of its group: they are meant to work apart.
- **A fork**: it starts without permissions and counts of its source.
- **Clear in one of the two**: the permission and the count stay.
- **Suggested folder that is not in the workspace**: the draft opens with the session's own folder and says so.
- **More than ten suggestions in one turn**: the rest is refused, and the agent is told.

## Requirements *(mandatory)*

### Functional Requirements

**The user sends**

- **FR-001**: "Send to Session…" MUST only change a message box or open a draft. It MUST be on a message, on a selection, in the session's menu, in the Session menu and in the palette.
- **FR-002**: The source MUST stay with the text until the user removes it, and MUST go to the agent with it.

**The agent acts**

- **FR-003**: Coris MUST offer agents tools to list, read, message, rename and archive sessions and to suggest a task, to every agent that takes them, by the same rules.
- **FR-004**: Every call MUST be decided by Coris, not by the agent's own permission mode: an agent in a mode that asks nothing MUST still be asked about here.
- **FR-005**: Which session a call comes from MUST be known to Coris by itself and MUST NOT rest on what the agent says. No other program and no other session may call in its name. What Coris uses for that MUST be kept in memory only, and MUST NOT be saved, logged or shown.
- **FR-006**: An agent MUST reach only sessions of the same workspace. Side chats, subagents and other attempts of its own group MUST NOT be listed. A session in a folder that is not trusted MUST get no tools.
- **FR-007**: `permissions` MUST get four actions: `session_read`, `session_message`, `session_rename` and `session_archive`, all Ask by default. Allow for `session_message` and `session_archive` MUST NOT be possible; written in a file by hand it MUST count as Ask. The layers MUST combine as in `015` FR-014, and Auto MUST NOT turn these two to Allow (an exception to `015` FR-012). Listing, reading and renaming follow Auto as every other action does.
- **FR-008**: The permission card MUST show the whole text that will be delivered. What is delivered MUST be exactly that text.
- **FR-009**: Archiving MUST ask every time, name what would end or be lost as measured when the card opens, and keep the worktree unless the user ticked it. If this has changed when the user presses, Coris MUST ask again.
- **FR-010**: Reading MUST give the messages of the user and the agent only, up to a limit the plan sets, without tool output, permissions, the account or usage.

**Delivery**

- **FR-011**: A message from a session MUST be marked as such in the chat, in the queue, in the saved session, and to the receiving agent, and MUST NOT be shown or saved as the user's.
- **FR-012**: It MUST NOT answer or allow anything, run a command, change a mode or a setting, or steer into a running turn.
- **FR-013**: After 10 messages between two sessions without a word from the user, Coris MUST hold the next one. The number MUST NOT be a setting, and no agent may change it.
- **FR-014**: A turn started by a message is the one exception to `027` FR-018 here, and only after the user allowed that message or the two sessions. Coris MUST add no text of its own beyond naming the source.
- **FR-015**: Kept messages MUST be saved with the session they are for. Permissions for two sessions MUST end when Coris is closed.
- **FR-016**: Texts of messages MUST NOT be in a log or a notification.

**Suggested tasks**

- **FR-017**: A suggestion MUST start nothing and send nothing. The prompt MUST be shown whole before the user acts on it.

**All of it**

- **FR-018**: The rules for who may reach whom, the decision, the count, delivery and its words MUST live in core crates and be tested without a window (constitution I, II). Types of the protocol for tools MUST stay in the crate that wraps it (constitution V).
- **FR-019**: Tests MUST prove that nothing is delivered before the user agreed, in every mode; that no session is listed or read before that when it is set to Ask, outside Auto; that a call cannot name another sender; that another workspace cannot be reached; that a message answers no permission; and that the eleventh message waits.
- **FR-020**: Window tests MUST cover the picker by keyboard, the permission card with each answer, a received card idle and busy, the pause answered in the other session, the archive card with its tick, and a suggested task to its draft.
- **FR-021**: Every card and list MUST work by keyboard and give names to screen readers; Enter MUST decide nothing in the first 500 ms (`013` FR-011a).
- **FR-022**: The same change MUST update `015` (actions, modes), `027` (FR-018, the permission dialog of another session, which only opens here), `028` (menus, queue), `065` (archive by an agent), `docs/ARCHITECTURE.md`, and the site's pages on chat, permissions and privacy.

### Commands

| Command | Key | Where |
|---|---|---|
| Send to Session… | none | A message, a selection, the session's "⋯" menu, the Session menu, the palette |

### Key Entities

- **Session message**: sender, receiver, text, when, who allowed it, and its state: waiting for permission, held, queued, delivered, kept, not sent with the reason.
- **Exchange**: two sessions, whether messages between them are allowed, the count since the user's last word, whether it is paused.
- **Suggested task**: title, reason, prompt, folder, the session and turn it came from, and what the user did with it.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| Card 5 | "until you stop it or one is archived" | Also until Coris is closed | A permission from days ago should not start turns unseen |
| Card 4 | "It belongs to another workspace" for "Billing report" | The reason, without the other session's name | A name tells something of the other workspace |
| Cards 4, 11 | Tools for every agent that takes them | Not in a folder that is not trusted | See Clarifications |
| `SettingsPermissions`, card 4 | "List and read sessions" is Allow | Ask, with a card that is still to be drawn | Text of one agent's session would go to another's provider unasked |
| Card 3 | The quote is a block with × over the text | A quote in the text, its first line names the source | Since `037` quotes stand in the text, where they can be edited and removed (Planning, 2026-12-26) |
| Card 6 | Numbers | Measured again when the user presses | The agent goes on working while the card waits |
| Card 4 | A click on the step of listing or reading opens what the agent got | They say how many, and do not open | What was read is the other session's text; it is not kept a second time |
| Card 6 | Deny has the focus | Only when the user opened the session for the card | A card that comes while the user types must not take their Enter |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: Handing an answer to another session takes under 10 seconds, without copying or leaving the session.
- **SC-003**: In 100% of test runs, in every mode, no message is delivered and no session archived that the user did not allow.
- **SC-004**: Two agents that answer each other without end stop after 10 messages.
- **SC-005**: A message goes from Claude Code to Codex and back, with the sender named on both sides.
- **SC-006**: Every message an agent sent has one of the outcomes of User Story 6 or was delivered; none is lost without a word.

## Assumptions

*Planning, 2026-12-26: the first three replace what was not tried yet; see `research.md` R1 to R5.*

- The tools go to the agent over the connection Coris already has with it. No port is opened and no secret exists.
- One agent process serves several sessions. Coris gives each its own server, so it knows whose call it is. An agent that does not take such a server gets no tools.
- A tool call can wait for the user with Claude Code. Codex has a time limit of its own: the step then says that the time ran out, nothing is delivered later, and the agent may ask again.
- Claude Code's own messages between sessions do work in sessions that Coris starts, and would go around Coris's question and count. Coris switches them off there.
- What was read or received becomes part of the other agent's conversation and goes to its provider. The card and the privacy page say so.
- User Story 1 ships alone, first. 2, 3, 4 and the list of 5 ship together. The rest can follow in any order.
