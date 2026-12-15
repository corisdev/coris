# Contract: interface

The question card, MCP forms, links, the "Answer" chip and "needs you" follow `AskQuestion.dc.html`
and the Sessions header; the context ring, the popover's Context section and the context panel
follow `ContextUsage.dc.html` and `Main`; all at `c1a87b0`. The reopen notice follows Claude Code
in VS Code and has no board (see the spec's Deviations). New sizes go in `theme.rs` and colors come from the theme. Views render core state
and forward actions (constitution I).

## Composers (US1)

- `composer::styled_input` is applied to the chat composer and to the New session composer. It
  sets text size `chat_font_size + 1` and line height `1.25 × TEXT_BASE / TEXT_INPUT`.
- Window test: both inputs report the same text size and line height. Changing
  `chat_font_size` changes both.

## Transcript scroll (US2)

- A changed row is re-measured in place, with no splice. An append also re-measures the row
  before it.
- The status row is re-measured each second, not spliced.
- A streaming Markdown row stays at its measured height until its parse commits.
- "↓ New messages" pill: unchanged. Sending scrolls to the end and follows.
- Window tests:
  1. Stream 200 lines at the end: the list follows, and the last line is visible after each
     chunk.
  2. Scroll up into the streaming reply (`scroll_by`), stream 50 chunks: `logical_scroll_top()`
     is unchanged.
  3. A tool call above the view gains output: the anchor row and offset are unchanged.
  4. Scroll back to the end: following resumes.

## Remote turn (US3)

- A remote turn looks like a local one:
  - the running dot in the sidebar,
  - a status line with elapsed time,
  - the caret,
  - a turn footer when it ends.
- Its user message shows as an ordinary user bubble, with no Sending state.
- The composer queues during it, as during any turn.
- Window test: fake `after_prompt` steps (a user chunk split in two, an agent reply, a tool call,
  `usage_update`). The chat shows the full user text and the reply live. The state goes
  Running, then waiting.

## Question card (US4), `chat.rs` → new `question_card.rs`

- Placement: the last transcript row while `Pending`. The transcript scrolls it into view once.
- Frame:
  - 1 px `info` (blue) border, radius 10.
  - Header: question icon and "<Agent> has a question" or "<Agent> has N questions".
- Chips: one per question with its `header`. The current one is outlined, and answered ones
  show a check. A click goes to that question.
- Body:
  - The question text, then "Choose any" when several answers are allowed.
  - Option rows show the number 1–9, a ring or a box, the label, a "Recommended" tag, and the
    description below in muted text.
  - The "Other" field comes last (placeholder "Something else…").
- Preview layout:
  - If any option has a preview, the list is 45% wide on the left. The highlighted option's
    preview fills the right in the editor font, with syntax colours (language guessed from the
    content, else plain).
  - Below 520 px of chat width the preview goes under the list.
- Footer:
  - "k of N". With several answers: "n selected". With a pick and Other text: "Sent as a note on
    “<label>”".
  - Buttons: Skip, Back (from the 2nd question on), and Next, which becomes "Submit answers" on
    the last question (or "Submit" for a single question). Each button shows its key hint.
- Keys, while the card has focus:
  - 1–9 pick, and Space toggles a box.
  - Up and Down move the highlight.
  - Tab and Shift Tab go to the next or previous question.
  - Enter submits from the last question (on other questions it goes to Next). Ctrl Enter
    submits from anywhere.
  - Esc dismisses.
  - Typing in Other goes to the field and keeps the pick.
- Focus: the card is focused when its session is opened from the chip, the count or the
  notification. It never takes focus otherwise.
- Composer while Pending: placeholder "Answer above, or type to reply instead". Sending a
  message dismisses the questions first, then sends.
- Status line: "Waiting for you".
- Folded (final states):
  - The header reads "You answered N questions · hh:mm", "Questions dismissed · Esc at hh:mm" or
    "Questions withdrawn", with a chevron.
  - Opened, it shows one line per question: header → answer (comma-joined, the note in grey), or
    "skipped".
- Window tests:
  - keyboard-only answering of a single-choice and a multiple-choice question,
  - Other with and without a pick,
  - Skip and Back,
  - Esc,
  - a message sent instead,
  - withdrawn on cancel,
  - preview layout above and below 520 px,
  - nothing sent before Submit.

## MCP form and link (US5)

- Form:
  - Same frame with a plug icon, "MCP server needs details" and the request message.
  - Fields: text input, number input, a dropdown (single choice), checkboxes (several), and a
    check box (boolean). Required fields are marked with "*".
  - Errors show under the field. Send is disabled while any check fails.
  - Buttons: Decline and Send (Enter). Esc cancels.
- Link: the address in full, in mono, and "Open in browser". Only that click opens it, and only
  for http(s). The card then says "Waiting for the browser…" until completion.
- Unsupported: "Coris cannot show this form" with Decline only.

## Sessions sidebar (US4.10)

- The chip is "Answer" (blue `info`) when the oldest pending request is a question, and
  "Approve" (orange) when it is a permission.
- "needs you" counts both kinds. Its tooltip names each session and why it waits ("2
  questions", "approval").
- Clicking the chip or the count opens the session with its card focused. The count cycles
  oldest first.

## Notification (US4.11)

- Same setting as "Agent needs you". The setting's description becomes "A session asks for
  permission or asks a question".
- Text: title "<Agent> has N questions", body "<session> · <header>, <header>". No "Allow once"
  action.

## Reopen notice (US6)

- Centered, muted `TEXT_SM`, max width 420, above the composer, with a gauge icon.
- Line 1: "Continuing this session sends about 84k tokens of earlier context (42% of the window)
  again, likely without the cache."
- Line 2, only with a reported cost: "So far this session cost $0.84."
- Hidden on send or on a new usage report.

## Context ring (US7.1), `composer.rs`

- A ring at the right of the composer, before Send, filled to `context_fill`.
  - Below 60%: grey, with the number on hover.
  - 60–80%: yellow, with the number shown.
  - Above 80%: red, with the tooltip "Compacts soon".
- It is hidden when the context is unknown. A click opens the panel.

## Usage popover: Context (US7.2)

- "About 48k tokens of 200k · 24%", and a bar by category.
- One line with the top three categories: "Messages 23.9k · System tools 11.8k · MCP 6.4k".
- "Context details…" opens the panel.
- "Usage · this session": input and output, plus cache read, cache write and thought when they
  are reported, then Cost.

## Context panel (US7.3–10), new `context_panel.rs`

- **Frame**: a floating panel 860 px wide over the chat. Esc or × closes it.
- **Header**: "Context" and "<session> · <agent>"; the tabs Overview and Tools used; "as of
  hh:mm" and Refresh (a spinner while `/context` runs).
- **Overview**:
  - Left column:
    - "48.2k of 200k tokens · 24%" and "Compacts automatically at about 155k".
    - A 10 × 10 grid of squares from `squares()`: filled with the category colour, outlined
      for free, hatched for the buffer.
    - The category rows: swatch, name, tokens and %.
  - Right column:
    - MCP TOOLS: each server with "N tools · not used yet" or "used N×", its tokens, and the
      first tool names.
    - MEMORY FILES: path and tokens.
    - SKILLS: "N skills", "descriptions only, until one runs", and tokens.
  - The tip box at the bottom, only when `context_tip` returns one. Its buttons are "Turn off
    for this session" and "Compact now · frees ≈ N".
  - After a compaction: "Compacted at hh:mm: 149k → 31.4k" and how much it freed.
- **Tools used**:
  - TOOL CALLS IN CONTEXT: name, "N×", "≈ tokens". A click filters the transcript to that tool's
    calls; the filter is shown as a chip above the transcript with ×.
  - LARGEST RESULTS: the title and "≈ tokens". A click scrolls to the entry.
  - A greyed "Before compaction" group.
- **States**:
  - Loading.
  - Not reported: "Not reported by <agent>"; Overview shows the total and the bar only.
  - Unreadable: the answer as plain mono text.
  - Busy (a turn runs): the last report, with "Refresh after this turn".
- **Opened from**: the ring, "Context details…", and the command "Session: Show Context".
- **Window tests**:
  - Opening it runs one hidden `/context` and adds nothing to the transcript.
  - Refresh during a turn sends nothing.
  - Turn off sends `/mcp disable <name>`.
  - The tool filter and the scroll to a result work.
  - The ring changes colour at 60 and 80%.
