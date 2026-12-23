# Feature Specification: Plan review

**Feature Branch**: `feat/069-plan-review` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Implemented (the walk-through in the window with the real Claude Code and Codex, `quickstart.md` §3, is still to be done)

**Input**: User description: "Review the agent's plan: read it, comment on it, then approve it." Covers: the plan in the chat when an agent in its plan mode asks to start work, the ways to approve it, the plan in a tab with comments, asking for changes and the next plan, answered plans, and agents that send a plan without asking.

**Design reference**: `corisdev/coris-design` @ `ad6d444`

**Screens**: `screens/PlanReview.dc.html` (cards 1 to 6)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Terms

- **Plan**: the text an agent writes in its plan mode, before it changes anything. The to-do list an agent ticks off while it works (`027` User Story 2, scenario 9) is a different thing and is called the *to-do list* here.
- **Plan request**: the agent's question whether it may start on the plan. Until it is answered, the agent waits.

## What happens today

Checked in the code of `main` on 2026-12-22.

- A plan request is an ordinary permission card: its title and one button per choice. The plan itself is not in the card.
- The main button, and Enter in an empty composer, take the first choice that allows. For Claude Code that is usually "Yes, and use auto mode": one stray Enter approves a plan the user has not read and stops the agent from asking about edits.
- The dialog for a session that is not on screen and the system notification offer Allow once, also for a plan.

## Relation to other specs

- `014-settings-general`: "Agent needs you" covers plan requests. A plan's notification has no "Allow once" (changes User Story 5, scenario 4, for plans only).
- `015-settings-permissions`: its rules never approve a plan. They still decide what the agent does after approval.
- `027-agent-sessions`: the plan request keeps FR-009, answered only by the user with a choice the agent offered. For plans only, this spec replaces the number keys and Enter in an empty composer, and the dialog of User Story 3 for sessions not on screen.
- `028-chat-details`: the queue. Changes asked for go before messages already queued.
- `029-side-chat`, `031-agent-drafts`: read-only sessions refuse a plan request as today.
- `030-agent-review`: plan comments look and work like its line comments. Ctrl Enter keeps its meaning, send and follow, whenever the composer has text.
- `049-subagents`: a sub-agent's own plan is not reviewed here. Its request keeps the permission card of today, with the main button, keys, dialog and notification of a request without a plan (Edge Cases), so it cannot be approved by a stray key either.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Read the plan and approve it (Priority: P1)

The developer asks for a plan for partial refunds. When the agent is ready, its whole plan is in the chat. They read it and press "Approve, ask for edits"; the agent starts and asks before each edit.

**Why this priority**: approving a plan that cannot be read is the present problem; this alone is worth shipping.

**Independent Test**: with the fake agent sending a plan request that holds a 46-line plan and four choices, with auto first, the card shows the plan and its main button answers with the choice that asks for edits.

**Acceptance Scenarios**:

1. **Given** the agent sends a plan request with a plan, **When** it arrives, **Then** the chat shows one plan card with the title, "Plan", Open in a tab, Copy as Markdown, the plan drawn as Markdown like the agent's messages, and the buttons. No permission card is shown beside it.
2. **Given** a plan that starts with a heading, **When** the card renders, **Then** that heading is the title and is not repeated in the text; without one the title is "Plan".
3. **Given** a plan longer than 12 lines as drawn, **When** the card renders, **Then** it is cut there with "Show all · <n> lines", which opens it in place and becomes "Show less".
4. **Given** the choices of a plan request, **When** the buttons render, **Then** the main button is the most careful choice that allows (FR-004), whatever order the agent gave; a menu beside it lists every choice that allows, from most to least careful; "Keep planning" is the choice that refuses.
5. **Given** only one choice allows, **When** the buttons render, **Then** the main button reads "Approve" and has no menu.
6. **Given** a choice that turns off all permission questions, **When** the user picks it, **Then** a confirmation (`013-dialogs`, destructive) comes first; Cancel leaves the request waiting.
7. **Given** a choice Coris does not know, **When** the menu renders, **Then** it shows the agent's own text and is never the main button while a known one is offered.
8. **Given** the user approves, **When** the agent goes on, **Then** the composer's mode shows the mode the agent reports.
9. **Given** the composer is empty and a plan waits, **When** the user presses Ctrl Enter, **Then** the main button's choice is given; Esc gives "Keep planning"; Enter and the number keys do nothing.

---

### User Story 2 - Never approve unread (Priority: P1)

A plan arrives while the developer is in another session or another app. They are told, and one click takes them to the plan. Nothing on the way there can approve it.

**Why this priority**: a one-click Allow outside the chat would bring the present problem back.

**Independent Test**: let a session that is not on screen send a plan request: the dialog and the notification offer to read the plan, and neither offers to allow it.

**Acceptance Scenarios**:

1. **Given** a plan request, **When** it waits, **Then** its session counts in "N needs you", its row shows the chip "Plan", and "go to it" leads to the plan card.
2. **Given** the session is not on screen, **When** the plan arrives, **Then** the dialog of `027` reads "<agent> has a plan", with the session, the folder and the plan's title, and the buttons Later and "Read plan"; "Read plan" opens the session at the card.
3. **Given** a system notification for a plan, **When** it is shown, **Then** it reads "<agent> has a plan", offers only Open where the system has buttons, and holds the session's title but none of the plan's text.
4. **Given** Settings › Permissions in any mode, **When** a plan request arrives, **Then** Coris does not approve it by itself.

---

### User Story 3 - Say what to change (Priority: P1)

The developer agrees with most of the plan but wants another status code. They write it, the agent plans again, and the new card shows what changed.

**Why this priority**: without it "Keep planning" is a dead end: the agent stops and has not been told why.

**Independent Test**: with a plan waiting, send a message: the fake agent receives the refusal, then exactly that message as the next one, before a message that was queued earlier.

**Acceptance Scenarios**:

1. **Given** a plan waits, **When** the user sends a message from the composer, **Then** Coris answers "Keep planning" and the message is the next one the agent gets, unchanged; the mode stays Plan.
2. **Given** messages were queued before, **When** changes are sent, **Then** they go before the queued ones, which stay in their order.
3. **Given** a plan waits, **When** the user presses "Keep planning", **Then** it is answered, nothing is sent, and the composer takes the focus.
4. **Given** the agent then sends another plan in this session, **When** its card renders, **Then** it reads "Plan 2" and so on, with "<n> changed, <n> added, <n> removed since plan 1" (zero parts left out) and "Show changes".
5. **Given** "Show changes", **When** pressed, **Then** changed and added parts are marked and removed ones are struck through, against the plan before it; pressing again shows the plan alone.
6. **Given** a plan was approved, **When** the agent sends a plan later for other work, **Then** its numbering starts again and it is compared with nothing.

---

### User Story 4 - Comment on the plan in a tab (Priority: P2)

For a long plan the developer opens it beside the chat, comments on two steps, and sends both comments at once.

**Why this priority**: precise and quick for long plans, but a message (User Story 3) already does the job.

**Independent Test**: open a waiting plan in a tab, comment on step 2 and on selected words of step 3, press "Send and keep planning": one message holds both quotes with their comments, in the order of the plan.

**Acceptance Scenarios**:

1. **Given** a plan card, **When** the user presses Open in a tab, **Then** the whole plan opens in a center tab titled with the plan's title, or its open tab is selected; the tab can be moved and split like any other (`011-split-view`).
2. **Given** a waiting plan in a tab, **When** the pointer is over a paragraph, a list item, a heading or a code block, **Then** a comment button appears; it opens a field under that part with Cancel and Comment.
3. **Given** text selected inside one part, **When** the user comments, **Then** the comment quotes the selected text, otherwise the whole part.
4. **Given** draft comments, **When** the tab renders, **Then** each is under its part with "You · draft", Edit and Delete, and a bar at the foot reads "<n> comments" with Discard, which asks first, and "Send and keep planning".
5. **Given** "Send and keep planning", **When** pressed, **Then** it does what User Story 3, scenario 1 does with one ordinary message that holds each quote and its comment in the order of the plan, and nothing else.
6. **Given** draft comments, **When** the card in the chat renders, **Then** it says "<n> comments not sent"; approving asks "Approve without sending <n> comments?".
7. **Given** draft comments and a message sent from the composer, **When** it is sent, **Then** the comments go in the same message, before its text.
8. **Given** the next plan arrives, **When** the tab of the earlier one is open, **Then** the tab shows the new plan, and the earlier one stays readable from the chat.

---

### User Story 5 - Look back at an answered plan (Priority: P2)

Two weeks later a reviewer asks why refunds are in that file. The developer opens the session and reads the plan they approved.

**Why this priority**: the plan is the reason for the changes; keeping it costs little.

**Independent Test**: approve a plan, quit Coris, start it again: the session shows "Plan approved" and Open shows the same plan with its comments, read-only.

**Acceptance Scenarios**:

1. **Given** a plan was answered, **When** the chat renders, **Then** the card is one line: "Plan approved · <title>" with the time and what was chosen, or "Plan <n> · changes asked" with the time and the number of comments, each with Open.
2. **Given** Open on an answered plan, **When** pressed, **Then** the plan opens in a tab, read-only, with the comments sent about it.
3. **Given** the turn is stopped, the agent ends, or Coris quits while a plan waits, **When** the chat renders afterwards, **Then** the line reads "Plan not answered" with Open and no buttons, and the session no longer counts in "N needs you".
4. **Given** a session is restored, **When** it renders, **Then** its plans, answers, sent comments and drafts are as before.
5. **Given** a session saved before this feature, **When** it opens, **Then** its old plan requests read as they do today.

---

### User Story 6 - Agents that do not ask (Priority: P3)

Another agent sends its plan as text and ends its turn. The developer reads it in the same kind of card and answers by writing.

**Why this priority**: neither built-in agent needs it; it keeps agents the user adds from losing their plan.

**Independent Test**: let the fake agent send a plan and no request: a grey card without buttons shows and nothing waits.

**Acceptance Scenarios**:

1. **Given** an agent sends a plan as text without a plan request, **When** it arrives, **Then** a grey card shows it folded with Show all, Open in a tab and Copy; there is nothing to approve and the session does not count in "N needs you".
2. **Given** an agent sends the same plan both as text and in a plan request, **When** both have arrived, in either order, **Then** the chat shows it once, in the card with the buttons.
3. **Given** an agent rewrites its plan while it works on it, **When** updates arrive, **Then** the same card changes in place.
4. **Given** an agent has no plan mode, **When** it works, **Then** the chat looks as it does today.

### Edge Cases

- A plan request without any plan text: the permission card of today, but with the main button, keys and dialog of this spec.
- An empty plan, or one of only spaces: as above.
- A request to change the mode that is not about a plan (Claude Code asks before it enters its plan mode): as above. The dialog keeps the request's own title, with Later and "Open session", and the notification its present text without "Allow once"; neither says "has a plan".
- A plan request that offers no choice to refuse: "Keep planning" cancels the request, and changes are still sent as the next message.
- A second plan request arrives while the first waits: it takes the first one's place, as today (`027`); drafts about the first are kept with it and are not sent.
- The request is withdrawn while the confirmation or the comment field is open: the confirmation closes and answers nothing; the comment stays as a draft.
- The agent does not end its turn after "Keep planning": the changes are sent as soon as it does. Coris does not stop the turn itself.
- Sending the changes fails (the agent has gone): they stay in the chat with Retry as any message (`028`), and drafts are not lost.
- A plan of several thousand lines: the card stays cut, and the chat stays as smooth as without it.
- Links in a plan open as links in the agent's messages do. Pictures from the network and HTML are not loaded.
- The plan names a file: the name is plain text or a link, as in the agent's messages.
- The session is shown in two editor groups: both show the same card, and an answer in one is seen in the other.
- Split view with a narrow chat: the buttons wrap; none is hidden.
- Files change while the plan waits: nothing happens to the plan.

## Requirements *(mandatory)*

### Functional Requirements

**The card and the choices**

- **FR-001**: A plan request that carries a plan MUST show the whole plan, readable in the chat without another step than "Show all", before or with the buttons that answer it.
- **FR-002**: A plan request MUST be answered only by the user's act on that request, with a choice the agent offered. No setting, rule, timer, notification or dialog outside the plan's card and tab may approve it (constitution III).
- **FR-003**: Every choice the agent offers MUST be reachable, and what is sent MUST be the agent's own choice, unchanged.
- **FR-004**: The main button MUST be the most careful choice that allows, in this order: asks for each edit; accepts edits; works by itself; asks nothing. A choice Coris does not know comes after the known ones. Tests: a table of offered choices, in different orders, and the main button for each.
- **FR-005**: A choice after which the agent asks nothing MUST be confirmed once more, every time.
- **FR-006**: Enter alone and the number keys MUST NOT answer a plan request. Ctrl Enter answers with the main button only while the composer is empty and the plan's session has the focus; with drafts waiting, or for a choice of FR-005, it asks first, as the button does.
- **FR-007**: Whether a request is a plan request MUST be known from what the agent says about it, not from its title or the agent's name.

**Changes**

- **FR-008**: Asking for changes MUST answer "Keep planning" first and then send one ordinary user message, visible in the chat. It MUST hold only the user's text and, for comments, the quoted parts of the plan.
- **FR-009**: That message MUST be the next the agent gets, once its turn has ended, and MUST NOT be held by the queue's pause after a stopped turn; the messages queued before it stay queued as `028` says.
- **FR-010**: No draft comment may be lost by an answer, a new plan, a failed send or a restart; only Discard, Delete and a successful send end a draft. A send is successful once the message is in the queue or with the agent; from then on the message keeps the text (`028`).
- **FR-011**: Plans of one round, from the first plan to an approval or a cleared conversation, MUST be numbered, and each MUST be comparable with the one before it. A plan that was only shown (User Story 6) belongs to no round: it has no number and is compared with nothing. The comparison MUST be made by Coris, without asking the agent.

**Keeping**

- **FR-012**: The text of each plan, its number, its answer with the time, and its comments MUST be saved with the session and restored with it. Sessions saved earlier MUST still open.
- **FR-013**: The to-do list MUST stay as it is, separate from the plan.

**Safety and boundaries**

- **FR-014**: The plan MUST be treated as text from the agent: nothing in it runs, loads from the network or answers a request (constitution III).
- **FR-015**: No part of a plan or a comment may be written to a log or to a system notification.
- **FR-016**: Any agent that asks in the same way through the Agent Client Protocol MUST work without a change in Coris. An agent without plans MUST behave exactly as before.
- **FR-017**: Rounds, the order of the choices, the message built from comments and the comparison MUST be decided outside the view (constitution I), with tests in the same change (constitution II). Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`.
- **FR-018**: `docs/ARCHITECTURE.md` MUST describe how a plan reaches the chat and what is saved.

### Key Entities

- **Plan**: its session, title, text, number in its round, state (waiting, approved with the choice, changes asked, not answered, only shown) and the time of the answer.
- **Choice**: what the agent offered, its text, whether it allows, and how careful it is (FR-004) or unknown.
- **Plan comment**: the plan, the quoted part and where it is, the text, state (draft or sent).

## Deviations

| Where | The design | This spec | Why |
|---|---|---|---|
| Card 2 | The menu shows three ways to approve | As many as the agent offers | Claude Code offers "accept edits" only when neither auto nor bypass is available. |
| Card 4, "2 steps changed, 1 removed" | Counts steps | Counts parts (paragraphs, list items, headings, code blocks) | Not every plan is a list of steps. |
| The message with the comments | Names the step ("About step 2") | Only the quote and the comment | FR-008: nothing the user did not write, and not every part is a step. |
| Card 2, the notification | Shows the session's title and the plan's | Only the session's | The plan's title is text the agent wrote about the user's code, and the system may keep notifications (FR-015 here). |
| Card 2, sessions not on screen | Only the notification is drawn | The dialog of `027` changes too | It offers Allow once today, which would approve an unread plan. |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In every scenario above, no plan is approved without an act of the user on the plan's own card or tab.
- **SC-002**: With the choices of both built-in agents, in any order, one press of the main button never leads to a mode that asks less than the most careful one offered.
- **SC-003**: A user reads a 40-line plan, comments on two steps and sends them in under 2 minutes, without copying text by hand.
- **SC-004**: In 100 rounds of asking for changes, each message reaches the agent once, whole, and before any message queued earlier.
- **SC-005**: After a restart, 100 % of the plans, answers and comments of a session are there again.
- **SC-006**: A plan of 2,000 lines shows in under 200 ms, and scrolling the chat stays as smooth as without it.

## Assumptions

- Read in the code of the adapters Coris installs, and again on 2026-12-23 (also in 0.119.0 of Claude Code's), and confirmed with both agents on 2026-12-23 (`quickstart.md` §1):
  - Claude Code (0.117.1) sends the plan with its request, and offers auto, bypass or accept edits, "manually approve edits" and "keep planning", in an order that varies. Approving also switches its mode. Refusing stops the turn.
  - Codex (2.14.1) sends the plan with its request and offers one way to approve and one to refuse. Approving leaves its plan mode and starts the work in the permission mode already chosen. Refusing ends the turn. To a client that does not say it can show plans, it also sends the plan as an ordinary message, so Coris says that it can.
- Neither accepts text with the answer, which is why changes go as the next message.
- Codex's plan mode is turned on with its own "/plan" command. A place for it in Coris's mode menu is out of scope.
- Asking for changes costs one more turn, in which the agent usually writes the whole plan again.
- Out of scope: editing the plan's text, saving it as a file in the repository, starting a new session from a plan, and reviewing sub-agents' plans.
