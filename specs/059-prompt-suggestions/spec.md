# Feature Specification: Suggested next message

**Feature Branch**: `feat/059-prompt-suggestions` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: "A suggestion of the next message under the chat, from the agent, one at a time." Covers: the grey suggestion in the empty composer, using, replacing and ignoring it, when there is none, and the setting that turns it off with its cost.

**Design reference**: `shoaldev/shoal-design` @ `02430e5`

**Screens**: `screens/PromptSuggestions.dc.html` (cards 1 to 6), `screens/SettingsGeneral.dc.html` and `screens/SettingsGeneralWorkspace.dc.html` ("Chat · user only")

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-22

- Q: One suggestion, or a few as buttons? → A: One. The agent predicts it itself; Coris adds nothing to the user's messages and asks nothing of the agent in the conversation.

### Session 2026-12-25

- Q: Does Esc dismiss a shown suggestion? → A: No (asked by the user, replaces the first version of US2.3). Esc leaves it; typing hides it, and the setting turns it off.

## Relation to other specs

- `014-settings-general`: the General page gains the section "CHAT · USER ONLY" under NOTIFICATIONS, with its rules for user-only sections.
- `027-agent-sessions`: the composer. Its rules stay: Esc never stops a turn, Shift Tab switches the mode, Enter and Esc answer a waiting permission request.
- `028-chat-details`: the "/" and "@" menus, the queue and the attachment chips.
- `029-side-chat`: the side chat's composer gets no suggestion.
- `040-agent-polish`: while a question waits, the composer's text is "Answer above, or type to reply instead"; it wins.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Use the suggestion (Priority: P1)

The agent has added an endpoint. The empty composer shows, in grey, "Add a test for a refund larger than the order total". The developer presses Tab, then Enter, and the agent goes on.

**Why this priority**: it is the feature; everything else keeps it out of the way.

**Independent Test**: with the fake agent sending a suggestion after its second turn, the text shows in the empty composer; Tab puts it in, Enter sends exactly that text as the user's message.

**Acceptance Scenarios**:

1. **Given** a turn ended and the agent sent a suggestion, **When** the composer is empty, **Then** it shows the suggestion in grey in place of "Ask <agent>", on one line, with a "Tab" key at the right of the line; the composer keeps its height and the chat does not move.
2. **Given** a suggestion is shown and the composer has the focus, **When** the user presses Tab, **Then** the text is in the composer as if typed, with the cursor at the end, and nothing is sent.
3. **Given** a suggestion is shown, **When** the user clicks the "Tab" key, **Then** the same happens, and the composer takes the focus.
4. **Given** the text was put in, **When** the user edits it and presses Enter, **Then** what the composer holds is sent like any message.
5. **Given** a suggestion is shown, **When** the user presses Enter or the Send button without having used it, **Then** the suggestion is not sent.
6. **Given** the text was put in, **When** the user undoes, **Then** the composer is empty and the suggestion is shown again.
7. **Given** a suggestion longer than the line, **When** it is shown, **Then** it is cut with "…", hovering it shows all of it, and after Tab the composer holds all of it and grows as for any draft.
8. **Given** files are attached and there is no text, **When** the agent sends a suggestion, **Then** it is shown under the chips; Tab keeps the chips.

---

### User Story 2 - Ignore it (Priority: P1)

The developer has something else in mind and just types.

**Why this priority**: a suggestion that gets in the way is worse than none.

**Independent Test**: with a suggestion shown, type a letter, delete it, press Esc: the suggestion goes, comes back, and stays.

**Acceptance Scenarios**:

1. **Given** a suggestion is shown, **When** the user types or pastes anything, **Then** it disappears at once and never mixes with the text.
2. **Given** the user deletes everything they typed, **When** the composer is empty again and no message was sent, **Then** the suggestion is shown again.
3. **Given** a suggestion is shown, **When** the user presses Esc, **Then** the suggestion stays; Esc still closes a popup or a sub-agent's transcript.
4. **Given** no suggestion is shown, **When** the user presses Tab, **Then** it does what it does today.
5. **Given** a suggestion is shown, **When** the user presses Shift Tab, **Then** the mode switches as today and the suggestion stays.
6. **Given** a suggestion is shown, **When** the user types "/" or "@", **Then** the menu opens as today; Tab in it picks from the menu.

---

### User Story 3 - None when it does not fit (Priority: P1)

While the agent works, waits for an answer or has none to offer, the composer looks as it does today.

**Why this priority**: an old or misplaced suggestion would lead to a wrong message.

**Independent Test**: have the fake agent send a suggestion in each state of the list below; none shows, and none comes back later.

**Acceptance Scenarios**:

1. **Given** a suggestion is shown, **When** a message is sent, or the agent starts to work for another reason, **Then** the suggestion is gone for good.
2. **Given** the agent works or messages are queued, **When** a suggestion arrives, **Then** it is dropped, also for later.
3. **Given** a permission request or a question waits, **When** a suggestion is held, **Then** it is not shown.
4. **Given** a draft in the composer, **When** a suggestion arrives, **Then** the draft is untouched; the suggestion shows if the user empties the composer (User Story 2, scenario 2).
5. **Given** the agent withdraws its suggestion or sends an empty one, **When** the composer is empty, **Then** "Ask <agent>" shows.
6. **Given** the conversation is cleared, started again, or taken back to a checkpoint, **When** it changes, **Then** the suggestion is gone.
7. **Given** the agent sends none (its first turn, a failed turn, plan mode, close to the plan's usage limit, or an agent without this feature), **When** the turn ends, **Then** nothing says so.
8. **Given** two sessions with a suggestion each, **When** the user goes from one to the other and back, **Then** each shows its own.

---

### User Story 4 - Turn it off (Priority: P2)

The agent spends a small extra request per turn on the suggestion. A developer who watches their usage turns it off.

**Why this priority**: it uses the user's plan, so the choice must be theirs; the default serves most.

**Independent Test**: turn the setting off with a suggestion shown: it disappears. Start a new session: the agent is not asked for suggestions.

**Acceptance Scenarios**:

1. **Given** Settings › General at User, **When** it renders, **Then** "CHAT · USER ONLY" follows "NOTIFICATIONS · USER ONLY", with one row "Suggest the next message", the hint "One small extra request after each turn" and a switch, on by default.
2. **Given** a suggestion is shown, **When** the user turns the setting off, **Then** it disappears in every window at once, and none shows after that.
3. **Given** the setting is off, **When** a session starts, resumes or reconnects, **Then** its agent is not asked for suggestions and makes no request for them.
4. **Given** a session was connected when the setting was turned off, **When** its turns end, **Then** its agent may still make the request until the session is reconnected, and Coris shows nothing.
5. **Given** the setting is turned on again, **When** a turn ends in a session that was connected with it off, **Then** suggestions may come only after the session is reconnected.
6. **Given** the Workspace or a folder scope, **When** the page renders, **Then** the section is locked as `014` describes, and a value in a workspace's or folder's file is ignored.
7. **Given** Claude Code's own settings turn suggestions off, **When** Coris's setting is on, **Then** none come, and Coris does not change Claude Code's settings.

### Edge Cases

- The suggestion arrives after the user already sent the next message: dropped.
- The suggestion arrives as the turn ends, a moment before Coris has marked the turn as ended: it belongs to that turn and shows once the turn has ended.
- The suggestion holds line breaks: shown on one line with spaces; Tab puts it in with its line breaks.
- The agent sends several: the first one is used, the agent's most likely.
- The first suggestion is not plain text (a link to a file): the first that is plain text is used, else none.
- The suggestion starts with "/" or "@": it is shown and put in like any text; no command runs and no menu opens until the user types.
- A very long suggestion: shown cut; all of it is put in.
- The same session shown in two editor groups (`011`): both composers follow the same draft and suggestion.
- The composer of a new session, before its first message: no suggestion.
- Coris quits and the session is restored: no suggestion until the next turn.
- The chat is narrow (Split view): the text is cut sooner; the "Tab" key stays.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Coris MUST show at most one suggestion per session, only while its composer has no text, no turn runs, no message is queued and no request waits for the user.
- **FR-002**: A suggestion MUST come only from the agent of that session. Coris MUST NOT add text to a message or to the agent's instructions to obtain one, nor call a model itself.
- **FR-003**: A suggestion MUST NOT be sent without the user putting it in the composer and sending it. Tab and a click on its key are the only ways to put it in.
- **FR-004**: The suggested text MUST be treated as text from the agent: shown plainly, never run, and with no effect until the user sends it (constitution III).
- **FR-005**: A suggestion MUST end, and not come back, when a message is sent, a turn starts, the agent withdraws or replaces it, or the conversation is cleared or rewound. Typing only hides it, and Esc does nothing to it.
- **FR-006**: Tab, Esc, Enter and Shift Tab MUST keep their present meaning whenever no suggestion is shown, and in the "/" and "@" menus always.
- **FR-007**: The state MUST be decided outside the view, from the session's state, the composer being empty or not, and the setting. Tests: a table of these states and whether a suggestion shows.
- **FR-008**: "Suggest the next message" MUST be a user-only setting, on by default, saved at once. Off MUST hide suggestions at once in every window, and MUST NOT ask the agent for them in any session connected afterwards.
- **FR-009**: Side chats and the drafts Coris asks agents for (`031`) MUST NOT ask for or show suggestions.
- **FR-010**: Suggestions MUST NOT be saved with the session, copied into the transcript or written to a log.
- **FR-011**: Any agent that offers suggestions through the Agent Client Protocol MUST work without a change in Coris. An agent that offers none MUST behave exactly as before.
- **FR-012**: `docs/ARCHITECTURE.md` MUST name what Coris declares to agents for this and when.

### Key Entities

- **Suggestion**: the text, and the session it belongs to. Lives in memory from the end of a turn to one of the ends in FR-005.
- **Setting**: "Suggest the next message", on or off, in the user's layer only.

## Deviations

| Where | The design | This spec | Why |
|---|---|---|---|
| Card 3, Esc | Dismisses the suggestion; then "Tab moves the focus as usual" | Esc leaves it | Asked by the user 2026-12-25. |
| Card 5, screen readers | Announce the suggestion once | Not built | Coris has no screen reader support to announce it with. |
| Side chat | Not drawn | No suggestion | It is a short aside, and each one would cost a request on the whole session's context. |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A user sends a fitting suggestion with two keys, Tab and Enter, in under 2 seconds.
- **SC-002**: In 100 turns with the user typing at every moment, no typed character is lost or mixed with a suggestion.
- **SC-003**: No message is ever sent that the user did not put in and send, in every scenario above.
- **SC-004**: With the setting off, a session of 20 turns uses no more of the plan than before this feature.
- **SC-005**: The composer and the chat keep their size and place when a suggestion appears or goes.

## Assumptions

- The Claude Code adapter that Coris installs (0.117.1) sends one suggestion after a turn to a client that declares support, and withdraws it when work starts. The protocol part is still marked unstable, so a later version may change it.
- The Codex adapter Coris installs (2.14.1) sends none; its sessions stay as today.
- The cost is one extra request per turn that reads the session's cached context, so it grows with the length of the session. The agent decides when to skip it.
- Whether "off" can reach a session without reconnecting it, and how it is passed per session, is left to the plan; the scenarios above hold either way as the least that is promised.
- Several suggestions as buttons, sending with one click and suggestions while typing are out of scope.
- `031`'s hidden draft sessions are not built yet. Until they are, the commit-message ask of `004` (FR-014) is an ordinary turn of the selected session, and the suggestion after it is that of any turn (plan R8).
- After the setting is turned on, suggestions come once the session is opened again in an adapter process that started with the setting on (plan R2).
