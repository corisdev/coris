# Feature Specification: Agent chat polish

**Feature Branch**: `feat/040-agent-polish` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-15

**Status**: Implemented

**Input**: User feedback on the agent chat: answer the agent's multiple-choice questions in
the chat (design exists); show the context in detail as Claude Desktop does (design: `ContextUsage.dc.html`); the chat stops
updating after Remote Control; the chat scroll jitters and jumps while the agent replies; warn
how many tokens continuing an ended session costs; the composer font in a new session is
smaller than in the chat.

**Design reference**: `corisdev/coris-design` @ `c1a87b0`. Boards: `AskQuestion.dc.html`
(Agent questions), `ContextUsage.dc.html` (Context details), and on `Main`, `Tasks`, `Timeline`
the Sessions header ("needs you" count, blue "Answer" chip), the usage popover's Context section
and the composer's context ring. The reopen notice has no board; the Deviations section says
where it comes from.

## Relation to other specs

- `027-agent-sessions`: sessions, the permission card, the "needs you" count, the usage
  popover, session history and reopening, the idle stop.
- `028-chat-details`: the transcript, the composer, the "Context N% full" notice.
- `006-new-session`: the New session tab and its composer.
- `AgentFlow` card 7 (system notifications): an agent question is one more "needs you" event.

## What the agent supports

Checked against the Claude ACP adapter 0.117.1 installed on this machine.

- **Questions**: the adapter turns Claude Code's question tool into a *form request* only when
  the client announces form support when it connects; a link request only when the client
  announces link support. Without that, Claude asks in plain text. The protocol part is still
  marked unstable.
- **Context**: the adapter reports the tokens in the context window and the window's size on
  every usage update, and input, output and cached tokens on the end of each turn. It does not
  send a breakdown by source in any update. Claude Code's `/context` command gives it; the
  adapter treats `/context` as a local-only command: answered without the model (no tokens),
  its user message not echoed, and hidden when the session is replayed. `/mcp disable <server>`
  turns an MCP server off for the session, also without the model.
- **Remote Control**: `/remote-control` is run by the adapter. While it is on, turns started
  from claude.ai or the Claude mobile app reach the same session; their messages arrive as
  ordinary session updates that the client did not ask for with a prompt.

## Clarifications

### Session 2026-12-15

- Q: Where is the design for the questions? → A: `AskQuestion.dc.html` @ `aaf2139`.
- Q: Context breakdown when the agent does not report one? → A: first answered "only what the
  protocol reports, no hidden `/context`"; superseded by the design `ContextUsage.dc.html`
  (`c1a87b0`): for Claude Code, Coris runs `/context` in the background when the panel opens and
  never shows it in the chat; it costs no tokens. Agents that report only a total get the total,
  the ring and Tools used.
- Q: Remote Control symptom? → A: after driving the session from claude.ai or the phone, the
  Coris chat stands still and the remote messages never appear.
- Q: When is the cost of continuing shown? → A: when an ended session is reopened, as centered
  text in the chat, like Claude Code in VS Code.
- Q (2026-12-23): Where does the user see that Remote Control is on? → A: a tag in the composer,
  as in VS Code. The design does not draw it. The adapter reports a start and an end only in
  words, so a connection that drops by itself is not seen.
- Q: Order of work? → A: the bugs first (font, scroll, Remote Control), then questions, reopen
  notice, context details.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Same font in a new session and in the chat (Priority: P1)

The composer of the New session tab uses a smaller font than the composer of a running chat,
so the text jumps in size when the first message creates the session.

**Independent Test**: open a New session tab and a running chat side by side and compare the
composer text and placeholder.

**Acceptance Scenarios**:

1. **Given** the New session tab, **When** the user types, **Then** the text and placeholder
   have the same font family, size and line height as the composer of a running chat.
2. **Given** the user changes the UI or chat font size in Settings, **Then** both composers
   follow it.

---

### User Story 2 - Steady scroll while the agent replies (Priority: P1)

While a reply streams in, the transcript jitters and jumps away from where the user is reading.

**Independent Test**: stream a long reply with the fake agent; scroll up in the middle of it and
check that the visible text does not move; scroll back to the end and check that it follows.

**Acceptance Scenarios**:

1. **Given** the transcript is at its end, **When** text, tool calls or a plan arrive, **Then**
   the view stays pinned to the end, without visible jumps between frames.
2. **Given** the user has scrolled up, **When** anything arrives below or a block above grows
   (a tool call fills in its output, a group expands its summary line), **Then** the line the
   user is reading stays at the same place on screen.
3. **Given** the user has scrolled up, **When** they scroll back to the end (or press "Jump to
   latest"), **Then** following resumes.
4. **Given** the user sends a message, **Then** the view goes to the end and follows.

---

### User Story 3 - The chat keeps up with Remote Control (Priority: P1)

The user runs `/remote-control` in a Coris chat, continues the session from claude.ai or the
phone, and comes back: the Coris chat stood still and the remote messages are missing.

**Independent Test**: with the fake agent, start a turn the client did not ask for (as Remote
Control does) and check that its user message, reply and tool calls appear live.

**Acceptance Scenarios**:

1. **Given** Remote Control is on, **When** a turn starts from another device, **Then** its user
   message, the agent's reply, thoughts, tool calls and plan appear in the Coris chat as they
   stream, and the session shows as running.
2. **Given** such a turn asks for a permission or a question, **Then** the card appears in
   Coris as well; answering on either side settles it (the other side's card folds).
3. **Given** the remote turn ends, **Then** the session goes back to waiting for input, the turn
   footer and usage update, and the composer works as usual.
4. **Given** Remote Control is on, **Then** the idle stop never stops that session's agent while
   it stays on; it is stopped only when the user turns Remote Control off (`/remote-control off`)
   or closes the session.
5. **Given** Remote Control is on, by the command or because Claude Code starts it with the
   session, **Then** the composer shows a "Remote Control" tag, as in VS Code; a click opens the
   session's page on claude.ai. It goes when Remote Control is turned off or the agent stops.

---

### User Story 4 - Answer the agent's questions in the chat (Priority: P1)

The agent asks one or more multiple-choice questions; the user answers them in a card at the end
of the chat, as drawn in `AskQuestion.dc.html`.

**Independent Test**: with the fake agent sending a form request with two questions (one single
choice with a recommended option, one multiple choice), answer with the keyboard only and check
the answer the agent receives.

**Acceptance Scenarios**:

1. **Given** the agent asks questions, **Then** a card with a blue border and question icon
   appears at the end of the transcript (not a dialog), with "<Agent> has N questions", one chip
   per question (its short header; current outlined, answered checked), the question, numbered
   options with their descriptions and a "Recommended" mark, and an "Other" text field.
2. **Given** a single-choice question, **Then** options have rings; a multiple-choice question
   has boxes, "Choose any" under the question and a count of picks in the footer.
3. **Given** options with a preview, **Then** the list narrows to the left and the highlighted
   option's preview fills the right in the editor font with syntax colors; below 520 px of chat
   width the preview goes under the list. Pointer or arrow keys move the highlight without
   picking.
4. **Given** "Other" has text, **When** no option is picked, **Then** the text is the answer;
   **When** an option is picked, **Then** the text is sent as a note on it and the footer says
   "Sent as a note on “<option>”". Typing in Other never clears a pick.
5. Skip, Back, Next move between questions; on the last one Next becomes "Submit answers".
   Submitting a question with nothing picked counts as skipping it. Nothing is sent before
   Submit.
6. Keys: 1–9 pick, Space toggles a box, Tab / Shift Tab move between questions, Enter submits
   from the last question, Ctrl Enter submits from anywhere, Esc dismisses all the questions and
   tells the agent so.
7. **Given** the user sends an ordinary message from the composer instead, **Then** the
   questions are declined and the message is sent.
8. **After** Submit or Esc, the card folds to "You answered N questions · <time>" with one line
   per question (header → answer, several joined with commas, a note in grey; "skipped"), or
   "Questions dismissed · Esc at <time>". It opens with a chevron and cannot be answered again.
9. **Given** the turn is cancelled or the agent withdraws the questions, **Then** the card folds
   to "Questions withdrawn".
10. **While** it waits, the status line under the composer reads "Waiting for you"; the session
    counts in "needs you" in the Sessions header and shows a blue "Answer" chip (a permission
    keeps "Approve"); clicking the chip or the count opens the session with the card focused;
    with several waiting sessions "needs you" cycles through them oldest first.
11. **Given** Coris is not in front, **Then** a system notification names the session and the
    question headers, under the same Settings › Notifications rule as "needs approval";
    clicking it opens the session with the card focused.
12. The card takes focus only when the user opens its session; it never takes focus from
    another session or the editor. The card scrolls into view once.

---

### User Story 5 - Forms and links from MCP servers (Priority: P2)

An MCP server used by the agent asks for details or for a link to be opened.

**Acceptance Scenarios**:

1. **Given** a form request from a server, **Then** the same card shows with a plug icon, the
   server's name, "MCP server", and plain fields: text, number, a list, a check box, with
   required fields marked; Decline and Send; Esc cancels.
2. **Given** a field is invalid (required and empty, number out of range, not in the list),
   **Then** Send is disabled and the field says why.
3. **Given** a link request, **Then** the card shows the address in full and "Open in browser";
   nothing opens without that click. When the server reports the link step complete, the card
   folds.

---

### User Story 6 - What continuing an ended session costs (Priority: P2)

Reopening an ended session sends its whole conversation to the model again on the next message,
usually without the prompt cache. The user sees that before typing.

**Independent Test**: reopen a saved session whose last known context was 84,000 tokens of
200,000 and check the notice.

**Acceptance Scenarios**:

1. **Given** the user reopens an ended session (from session history, a session restored when
   Coris starts, a session in the Done group, or one whose agent was stopped by the idle stop),
   **And** its last context size is known, **Then** centered, muted text in the chat above the
   composer reads, for example: "Continuing this session sends about 84k tokens of earlier
   context (42% of the window) again, likely without the cache." While the session's prompt
   cache clock (`027` US10) is still warm, the end reads "again, likely from the cache (warm for
   about 28 min)." instead. When the agent has reported a cost for this session, a
   second line says what it has cost so far ("So far this session cost $0.84."); no cost is
   ever computed from a price list.
2. **Given** the last context size is unknown, **Then** no notice is shown.
3. **When** the user sends the first message, or the agent reports new usage, **Then** the notice
   disappears.

---

### User Story 7 - Context details (Priority: P3)

The user sees what fills the agent's context window, which tools used it and how many tokens
they take, as drawn in `ContextUsage.dc.html`.

**Independent Test**: with the fake agent answering `/context` with a known breakdown, open the
panel and check the squares, categories, MCP servers, memory files, skills and Tools used; check
that nothing appears in the transcript.

**Acceptance Scenarios**:

1. **Given** a session, **Then** a small ring at the right of the composer (before Send) shows
   how full the window is: grey below 60% (number on hover), yellow 60–80% (number shown), red
   above 80% (tooltip "Compacts soon"). It updates after every turn and opens the panel. So do
   "Context details…" in the usage popover and the command "Session: Show Context".
2. The usage popover's Context section reads "About 48k tokens of 200k · 24%", a bar by
   category, the top rows ("Messages 23.9k · System tools 11.8k · MCP 6.4k") and
   "Context details…".
3. **The panel** (860 px, floating over the chat) has the title "Context", the session and agent,
   tabs Overview and Tools used, "as of hh:mm" and Refresh.
4. **Overview**: "48.2k of 200k tokens · 24%", "Compacts automatically at about 155k", the
   window as 100 squares (1% each: filled by category in use, outlined free, hatched autocompact
   buffer), the categories with tokens and share (System prompt, System tools, MCP tools, Memory
   files, Skills, Messages, Free space, Autocompact buffer, as the agent reports them), and a
   right column: MCP TOOLS (each server, its tool count, "not used yet" or "used N×", tokens,
   the first tool names), MEMORY FILES (path, tokens), SKILLS (count, "descriptions only, until
   one runs", tokens).
5. **Tip**, only when one applies: an MCP server that costs tokens every turn and was not used
   in the session ("issue-tracker costs 3.9k on every turn and has not been used. Turn off for
   this session"), and "Compact now · frees ≈ N" from 85%. Turning off applies from the next
   turn, for this session only.
6. **Tools used**: TOOL CALLS IN CONTEXT (each tool, its number of calls and ≈ tokens of its
   results, sorted by size) and LARGEST RESULTS (≈ tokens). Counts come from the tool calls
   Coris has shown; sizes are Coris's estimate (about 4 characters per token). Clicking a tool
   filters the transcript to its calls; clicking a result scrolls to it. Results dropped by
   compaction go to a greyed "before compaction" group.
7. **Source of the breakdown**: for Claude Code, Coris runs `/context` in the background when the
   panel opens or on Refresh, only while no turn runs, and reads the answer; the command and its
   answer never appear in the transcript, the queue or the turn footer. The total always comes
   from the agent's usage report.
8. **Other agents** (no `/context`): the total, the ring and Tools used; the breakdown says "Not
   reported by <agent>".
9. **Unreadable answer**: the panel shows the answer as plain text instead of the squares.
10. **After compaction**: the panel and ring update from the agent's report; a line says "Compacted
    at 16:58: 149k → 31.4k" and how much was freed.

### Edge Cases

- Two question requests in one turn: they show one after another; the second waits until the
  first is answered.
- The session closes or its agent crashes while a card waits: the card folds to "Questions
  withdrawn".
- A question with more than 9 options: 1–9 pick the first nine; the rest need the pointer or
  arrows.
- A form schema Coris cannot show (nested objects, unknown types): the card says "Coris cannot
  show this form" with Decline only, so the agent is never left waiting.
- A link request to a non-http(s) address: shown, but "Open in browser" is disabled.
- Remote Control turns while the user is typing in Coris: the draft stays; Enter queues it as
  during any turn.
- A remote turn in a session the user is not looking at: the session's running dot and needs-you
  marks update as for a local turn.
- Reopen notice for a side chat or an agent that never reports context: none.
- The user scrolls up during a stream and the content above is replaced (a tool call collapses):
  the anchor line stays; if it no longer exists, the nearest one below it does.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001** Both composers (New session and chat) use one text style; a GPUI window test checks
  they render with the same font size and line height.
- **FR-002** The transcript follows the end only while the user is at the end (within a small
  threshold); otherwise it keeps the visible line in place as content above or below changes.
  Window tests cover streaming at the end, streaming while scrolled up, growth of a block above
  the view, and resuming follow.
- **FR-003** Session updates the client did not ask for with a prompt (a turn started by Remote
  Control) are shown live and mark the session running from their first update until the turn
  ends; a test with the fake agent covers a turn started without a prompt.
- **FR-004** While Remote Control is on for a session, the idle stop leaves its agent running.
- **FR-005** Coris announces form and link support when it connects to an agent, and handles the
  agent's form and link requests and the link-complete notice. Protocol types stay in
  `coris_agent`; the core crate exposes a question model (questions, options, descriptions,
  recommended mark, preview, single or several answers, Other) and a form model (text, number,
  list, check box, required) that the UI renders.
- **FR-006** Answer building lives in the core: picks, Other text, note on a pick, skip,
  dismiss, decline, cancel, withdraw. Unit tests cover each, including the answer sent to the
  adapter for the question tool and for an MCP form.
- **FR-007** The question card follows `AskQuestion.dc.html` cards 1–5; MCP forms and links
  follow card 7; keys and focus follow card 8. Window tests cover keyboard answering, multiple
  choice, Other with and without a pick, Esc, and sending a message instead.
- **FR-008** A waiting question counts as "needs you" with a blue "Answer" chip and raises the
  system notification of the "needs approval" event; the existing setting applies.
- **FR-009** On reopening an ended session, the last known context tokens and window size are
  kept with the saved session, and the notice of User Story 6 is shown; unit tests cover the
  text with and without a reported cost and its absence when unknown.
- **FR-010** The context ring, the popover's Context section and the panel follow
  `ContextUsage.dc.html`. Parsing the `/context` answer, the per-tool estimates and the tip
  rules live in the core with unit tests.
- **FR-011** The only commands Coris sends on its own are `/context` (when the panel opens or on
  Refresh, never during a turn) and `/mcp disable <server>` (on "Turn off"), and only to an agent
  that offers them in its available commands. Neither shows in the transcript, and neither may
  reach the model; if the agent does not offer the command, nothing is sent.

### Key Entities

- **Question request**: who asks (the agent, or an MCP server by name), questions or form fields,
  state (waiting, answered, dismissed, declined, withdrawn), time.
- **Question**: header, text, options (label, description, recommended, preview), several
  answers allowed, Other.
- **Answer**: per question the picks, Other text or note, or skipped.
- **Context report**: used, size, autocompact threshold, categories (name, tokens), MCP servers
  (name, tool count, tool names, tokens), memory files (path, tokens), skills (count, tokens),
  time of the report.
- **Tool usage**: per tool its calls and ≈ tokens; largest results; before-compaction group.
- **Reopen notice**: earlier context tokens, window size, reported session cost.

## Out of scope

- A breakdown for agents other than Claude Code: none reports one.
- Turning MCP servers off for good: that is Settings → MCP, not this spec.
- Prices per model: costs show only as the agent reports them.
- Turning Remote Control on or off from a button; the `/remote-control` command stays the way.
- Answering questions of agents that ask in plain text.

## Deviations from the design

- MCP form header: the design names the server ("issue-tracker needs details"); the adapter does
  not send the server's name, so the card reads "MCP server needs details".
- "Recommended": read from "(Recommended)" at the end of an option's label, which the model
  writes; the adapter sends no flag.

- Question card: the preview sits beside the option list and wraps under it when the chat is
  narrow (no exact 520 px switch), in the mono font without syntax colours. Esc on a form
  declines it; it does not cancel the tool call.
- Context ring: a coloured circle that shows the percentage from 60%, not a filled arc. The
  usage popover keeps its single bar; the bar by category and the top-three line are in the
  panel.
- Context panel: the adapter's `/context` has no "tools used" or "compacts at" lines, so the
  Tools used tab is built from the transcript (≈ four characters a token) and the compaction
  point is the window less the buffer row.
- Reopen notice: no board; centered muted text in the chat as in Claude Code for VS Code. A board
  should be added.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001** The New session composer and the chat composer render text at the same size.
- **SC-002** While scrolled up during a reply of at least 200 lines, the line being read moves by
  0 px; at the end, every new line is visible within one frame of arriving.
- **SC-003** 100% of messages of a turn started from another device appear in the Coris chat
  during that turn, without reopening the session.
- **SC-004** A two-question card can be answered with the keyboard alone in under 10 seconds, and
  no answer is sent before Submit.
- **SC-005** Every reopened session with a known context size shows its token estimate before
  the first message.
- **SC-006** The context panel never shows a made-up value: every number is reported by the
  agent or marked "≈" as Coris's estimate; opening it adds nothing to the transcript and spends
  no model tokens.

## Assumptions

- The ACP crate already in the workspace has the form and link request types; no new dependency
  is needed. If they sit behind an unstable feature, it is enabled in `[workspace.dependencies]`.
- An "ended" session is one whose agent process is not running when it is opened (history,
  restore at start, Done, idle stop); a session whose agent still runs is not ended.
- Transcript-based token counts are estimates (characters / 4) and are labelled as such.
- Remote Control's state is known to Coris from the adapter's reply to `/remote-control` and
  `/remote-control off` in that session.
