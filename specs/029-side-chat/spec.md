# Feature Specification: Side chat

**Feature Branch**: `feat/029-side-chat`

**Created**: 2026-12-13

**Status**: Implemented (the walk of `quickstart.md` with the real Claude Code adapter is still to do, T020)

**Input**: All cards of `SideChat.dc.html` (the side chat beside the session, how it opens, its rules) and the design changelog entry "Side chat" of 2026-12-13: a panel in the Chat tab where the user asks the agent about the session on a fork of it, so the session itself gains nothing and keeps running. Depends on `027-agent-sessions` (sessions, transcript, composer, permission cards, history) and `028-chat-details` (the selection menu, quotes, the turn footer).

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

**Screens**: `screens/SideChat.dc.html` (cards 1–3); `screens/ChatDetails.dc.html` (card 2, the selection menu)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Relation to other specs

- `027-agent-sessions`: a side chat is an agent session of the same agent, sharing its process (FR-004), rendered with the same transcript, status line and permission cards. Its rules hold: no auto-approval (constitution III; refusing is allowed, approving is not), no tokens spent on Coris's behalf (FR-018), usage as reported (FR-021).
- `028-chat-details`: "Ask in a Side Chat" is the first item of its selection menu (User Story 3); "Insert" uses its quotes; side chat answers carry its turn footer.
- The protocol: built on ACP's session fork, which the Claude Code adapter (0.117.1) advertises together with `close` and `delete`. An agent that cannot fork gets no side chat at all; Coris does not imitate a fork (for example by replaying the transcript into a new session, which `027` FR-018 forbids).

## Clarifications

### Session 2026-12-14

- Q: The main session runs in a mode that skips permission requests and the agent offers no read-only or asking mode for the fork. Hide the side chat, or offer it and rely on refusing the write and permission requests Coris sees? → A: Hide it: the header button, the selection menu item and the command are not shown for that session and Ctrl Shift ; does nothing, as for an agent without fork. Refusing only what Coris sees cannot stop tools the agent runs without asking (constitution III).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Ask about the session without adding to it (Priority: P1)

While the agent works on a task, the developer wonders why it chose 402 over 422. They select the sentence, choose "Ask in a Side Chat", and ask in a panel beside the chat. The agent answers from a copy of the session; the main session never sees the question and keeps running.

**Why this priority**: This is the feature: questions about the work without polluting the session's context or interrupting its turn.

**Independent Test**: With the fake agent supporting fork, start a turn in a session, select text in an agent reply, choose Ask in a Side Chat, send "Why?": the panel opens with the quote, the fake receives the question on a forked session id, the main session's turn continues and its transcript gains nothing.

**Acceptance Scenarios**:

1. **Given** a selection in an agent reply, **When** the user chooses "Ask in a Side Chat" from its context menu, **Then** the side chat panel opens on the right of the chat with the selection as a quote in its draft and the focus in its composer.
2. **Given** a chat session, **When** the user presses the side chat button in the session header, presses Ctrl Shift ;, or runs "Session: Open Side Chat", **Then** the panel opens with an empty draft; the header button stays lit while the panel is open.
3. **Given** the panel, **When** it renders, **Then** it is 340 px wide inside the Chat tab, on the right of the chat, with a purple top line and the side chat icon, the title "Side chat", a first line "Knows everything in "<session title>" up to <time>. Nothing here goes back to it.", the transcript, and a composer with the placeholder "Ask about this session" and a "Read only" chip with the agent's name.
4. **Given** the panel's left border, **When** the user drags it, **Then** the width follows between 280 and 480 px.
5. **Given** the first question, **When** it is sent, **Then** Coris forks the session with the agent and sends the question to the fork; later questions go to the same fork. The fork is made at the first send, not when the panel opens.
6. **Given** a running turn in the main session, **When** the fork is made, **Then** the copy ends at the last finished step of that turn, and the panel's first line names the time of that step; the main session is not paused, its status line and permission cards stay in place, and both can be answered at the same time.
7. **Given** an answer, **When** it ends, **Then** it carries the turn footer of `028-chat-details` without the agent and model, which are the session's ("<time> · <cost> · <duration>", cost only when reported).
8. **Given** an open side chat, **When** the user chooses Ask in a Side Chat again, **Then** the new selection is added as a quote to the panel's draft; there is one side chat per session.
9. **Given** an agent that does not advertise fork, **When** the session renders, **Then** the header button, the selection menu item and the command are not shown, and Ctrl Shift ; does nothing.

---

### User Story 2 - Bring an answer back (Priority: P1)

The side chat's answer is useful for the main task; the developer presses Insert on it, and it lands in the session's draft as a quote.

**Why this priority**: Insert is the only way anything travels from the side chat to the session; without it the user must copy by hand.

**Independent Test**: In a side chat with one answer, press Insert: the answer appears as a quote above the main session's draft; nothing is sent.

**Acceptance Scenarios**:

1. **Given** an answer in the side chat, **When** the pointer or focus is on it, **Then** its toolbar shows Copy and Insert.
2. **Given** Insert, **When** pressed, **Then** the whole answer is added as a quote (`028-chat-details` User Story 3) above the main session's draft, nothing is sent, and the main composer takes the focus.
3. **Given** a selection inside a side chat answer, **When** the user right-clicks, **Then** the menu offers Insert as quote and Copy.

---

### User Story 3 - Close it or keep it (Priority: P2)

Done asking, the developer closes the side chat and its copy is deleted; or the side chat turned into real work and they keep it as a session of its own.

**Why this priority**: The lifecycle matters for not leaving forks behind, but a first version can be tried with Close alone.

**Independent Test**: Close a side chat with one answer: Coris asks once, then the panel closes and the fork is deleted with the agent. Open another, ask, choose "Keep as a session": a session "Side: <question>" appears in the sidebar under the same folder, writable.

**Acceptance Scenarios**:

1. **Given** an open side chat with at least one answer, **When** the user presses × or Esc in the panel, **Then** Coris asks once "Close the side chat? Its answers are deleted." with Cancel and Close; without answers it closes at once.
2. **Given** Close, **When** confirmed, **Then** the panel closes, the fork is closed with the agent and deleted when the agent supports delete; the main session is unchanged.
3. **Given** the panel's "Keep as a session" action, **When** chosen, **Then** the fork becomes an ordinary session of the same agent, folder and working directory, listed in the sidebar under that folder, titled "Side: <first line of the first question>", its transcript as it was; the panel closes and the main session is unchanged.
4. **Given** a kept session, **When** it renders, **Then** it is no longer read only: edits and commands go through the permission cards of `027-agent-sessions` like any session, in the mode the main session used.
5. **Given** a side chat, **When** the main session is closed, ended, deleted or Coris quits, **Then** the side chat is closed without asking and its fork deleted as in scenario 2; side chats are not restored after a restart.

### Edge Cases

- A tool call that edits a file or runs a command arrives in the side chat: the permission request is answered Deny by Coris and its card reads "Refused: the side chat is read only"; an `fs/write_text_file` request from the fork is refused. Read and search requests are shown as permission cards as usual.
- The main session runs in a mode that skips permission requests: the fork is set to the agent's read-only mode when it offers one; if it offers no mode that asks before acting, the side chat is not offered for that session (Clarifications 2026-12-14): an agent that runs its own tools without asking cannot be stopped by refusing what Coris sees.
- The fork fails (agent refuses, process exits): the question stays "Not sent" with the reason and Retry (`028-chat-details` User Story 1, scenario 3); the panel stays open.
- The main session is restored and not open with its agent: the first question opens it with the agent as `027-agent-sessions` User Story 5, scenario 8 does, then forks; a session the agent cannot load or resume cannot be forked, and the panel says so.
- The agent lists sessions (`session/list`) while a fork exists: the fork is left out of the history until it is kept.
- The fork's turn is running when the user closes the side chat: it is cancelled before the fork is closed.
- The main session is selected away and back: the side chat stays open with its draft, as the main draft does.
- The Chat tab is narrower than the chat's minimum plus 280 px: the panel takes 280 px and the chat narrows; Coris does not hide the panel on its own.
- Usage: the side chat counts toward the agent's limits like any session; its tokens and cost are not added to the main session's usage popover.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The side chat MUST be built only on the agent's session fork; every entry point MUST be hidden when the agent does not advertise fork, and Coris MUST NOT replay the transcript to imitate one.
- **FR-002**: Nothing typed or answered in a side chat MUST reach the main session except through Insert, which only edits the main draft.
- **FR-003**: Opening, using or closing a side chat MUST NOT pause, cancel or otherwise change the main session's turn, transcript, queue or permission requests.
- **FR-004**: Until kept, the side chat MUST be read only: Coris MUST refuse its file writes and deny its permission requests for edits and commands; Coris MUST NOT approve any request on the user's behalf (constitution III).
- **FR-005**: There MUST be at most one side chat per session; the fork MUST be made at the first question, not when the panel opens.
- **FR-006**: Closing MUST ask once when there are answers, and MUST close the fork with the agent and delete it when the agent supports delete; forks of closed side chats MUST NOT appear in the history.
- **FR-007**: "Keep as a session" MUST turn the fork into an ordinary saved session with the same agent, folder and working directory, titled "Side: <first question>", and lift the read-only rule.
- **FR-008**: The panel MUST be 340 px by default, resizable between 280 and 480 px, with the purple top line; colors and sizes come from the theme.
- **FR-009**: The fork's session id and the read-only rule MUST be handled in the agent crate; protocol types MUST NOT leave it (constitution V), and the logic MUST be tested in core crates against the fake agent.

### Key Entities

- **Side chat**: the session it belongs to, the fork's session id (none until the first question), the time the copy reaches up to, its transcript, draft and width, read-only flag.
- **Session** (from 027) gains: an optional open side chat, and an origin ("kept from a side chat of <session>") for a kept one.

## Out of scope

- Several side chats per session, or a side chat of a side chat.
- Saving an unkept side chat across restarts.
- Side chats for terminal sessions or agents without fork.
- Moving anything from the side chat to the session other than Insert as a quote.

## Deviations from the design

| Where | Design | Spec | Why |
|---|---|---|---|
| Answer footer (card 1) | Footer of the main chat | Agent and model left out of the footer | The side chat's agent and model are always the session's; the design's sample footer shows only time, cost and duration |
| Entry points | Shown on every session whose agent can fork | Shown once the session has been opened in this run | Fork support and the modes are known only after the agent answers `session/new` or `session/load` |
| Intro line (card 1) | "up to now" | "up to <time>" once the first question forks the session, "up to now" before | The fork is made at the first question, so that is the moment the side chat knows the session up to |
| Kept session | Notes where it was kept from | Title "Side: <first line>" only | The title already ties it to its source; no other field is stored |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; fork, read-only refusals, close with delete and keep are tested against the scripted fake agent.
- **SC-002**: With a turn running in the main session, a side chat question and answer complete while the main turn's updates keep arriving without delay, and the main transcript gains no entry.
- **SC-003**: In a test session, no edit or command requested by an unkept side chat is executed through Coris.
- **SC-004**: After closing a side chat, the agent's session list (fake agent) no longer holds the fork.
- **SC-005**: Window tests cover the three entry points, the panel's width limits, Insert into the main draft, the close confirmation and Keep as a session.

## Assumptions

- "Keep as a session" is an action in the panel's header (the design names it but does not place it).
- The side chat shares the agent's process with the main session (`027-agent-sessions` FR-004); no new process starts for it.
- The fork has the main session's working directory, folder, branch and worktree.
- The time in the panel's first line is the end of the last finished step the fork includes.
- Sample texts, titles and times in the screens are illustrative.
