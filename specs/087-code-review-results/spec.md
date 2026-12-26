# Feature Specification: Code review results

**Feature Branch**: `feat/087-code-review-results` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-25

**Status**: Draft

**Input**: User description: "Review: the results of /code-review show as a card, with a button to fix each finding"

**Design reference**: `shoaldev/shoal-design` @ `94ba595`, folder `coris/`

**Screens**: `screens/CodeReview.dc.html` (cards 1 to 12), `screens/AgentFlow.dc.html` (notes of cards 3 and 4)

**Depends on**: `027-agent-sessions` (transcript, tool calls, recorded edits), `028-chat-details` (queue), `030-agent-review` (Review diff, comments on lines, Keep and Reject). Works with `049-subagents`.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

The user runs the agent's own review command. Today its result is a long text, or a tool call that shows nothing useful. Coris draws the findings as one card, keeps track of each, and hands the chosen ones back to the agent.

| Left out | Where it goes |
|---|---|
| Running a review by itself, also after a turn | Not planned: it spends the user's plan |
| Reading findings out of an agent's prose | Not planned: it would be a guess |
| Sending findings to GitHub, sharing them between sessions | A later spec, if asked for |
| Changing a finding's text or level | Not planned: they are the agent's words |
| "Start code review" of the Git Graph | Unchanged; there the user ticks files they have read |

## Clarifications

### Session 2026-12-25

Choices made while writing this spec; each can still be changed before the plan.

- Q: Which agents get the card? → A: Any that hands its findings over as data. Claude Code has a tool for it. Codex's `/review` answers in text and stays an ordinary message.
- Q: How do the agent's levels become the card's three words? → A: "important" is Important, "nit" is Minor, "pre-existing" is Older. A finding without a level gets no word and stands after those with one.
- Q: When is a finding "Changed"? → A: When the turn that got it edited its file. That says nothing about whether the problem is solved, and the card says so.
- Q: And when the turn edited only other files? → A: The design would call that "Could not fix", which may be wrong: the cause can be in another file. It reads "No edit to this file", with Review for what was edited. (Deviation)
- Q: What if the agent hands over a list that says what it did with each finding, as after a review that also fixes? → A: The states come from that list, in the same words; "fixed" is Changed.

### Planning, 2026-12-26

Found by trying it (`research.md`):

- Claude Code hands its findings over only when the program that starts it asks for that. Coris asks. The review then runs in the conversation itself and no longer in a subagent, so what it reads stays in the session's context. **Confirmed by the user on 2026-12-26.**
- An agent may fix by a shell command. Coris does not record such an edit, so "Could not fix" would be wrong. A new state, "File changed", says only that the file differs. (Deviation)
- "Fixed" in the agent's own list is Changed only if Coris recorded an edit of that file. "Skipped" and "no change needed" are Open, with these words.
- The data does not say what was reviewed. The title shows what the user typed after the command.
- "Walk Through" goes from finding to finding in the diff, as Claude Desktop's "Walk through in changes" does. Added to User Story 4 with the user's agreement on 2026-12-26. (Deviation)

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Read the findings at a glance (Priority: P1)

The developer runs `/code-review`. In place of a page of text they see "4 findings · 2 important, 1 minor, 1 older" and four rows with their places.

**Why this priority**: Everything else acts on this card.

**Independent Test**: A fake agent hands over four findings with three levels: one card shows with the counts and the rows, most severe first; a click on a row opens its explanation, a click on its place opens the file at the line.

**Acceptance Scenarios**:

1. **Given** a turn in which the agent hands over findings, **When** they arrive, **Then** one card shows in the transcript with what the user typed after the command, the number of findings, the count per level, and a row for each: summary, level, `file:line`. The tool call itself is not drawn a second time; what the agent writes after it stays below as an ordinary message.
2. **Given** the rows, **When** they show, **Then** the order is Important, Minor, Older, without a level, and within each the agent's order.
3. **Given** a row, **When** clicked or opened with Enter, **Then** it shows the explanation, "WHEN IT GOES WRONG" if the agent gave one, and Fix This, Show in Diff and Dismiss. Several can be open.
4. **Given** a place, **When** clicked, **Then** the file opens at that line in the session's working copy.
5. **Given** no findings, **When** the card shows, **Then** it reads "No findings." and "The agent found nothing to report. That does not prove the code is right."
6. **Given** thirty findings, **When** the card shows, **Then** every important one and at least six rows show, then "Show 24 more", which opens the rest in place without moving the chat.
7. **Given** a review that runs, **When** the transcript shows, **Then** it is a normal turn that Esc stops. Stopped or failed before the hand-over, a card says so with the reason and "Run again", which puts the command in the message box and sends nothing. Findings that came before are kept.
8. **Given** a saved session, **When** it is opened again, **Then** its cards are there with the states of their findings.

---

### User Story 2 - Hand findings back to the agent (Priority: P1)

The developer presses "Fix This" on one finding, or ticks two and presses "Fix 2 Selected".

**Why this priority**: This replaces the copying of text, which is the work today.

**Independent Test**: Press "Fix This": the fake agent gets one message with the summary, place and explanation of that finding only. While it works, press it on another: the message is queued, and removing it from the queue opens the finding again.

**Acceptance Scenarios**:

1. **Given** an open finding and an idle agent, **When** the user presses "Fix This", **Then** one message goes out as the user's, visible in the chat, and the finding reads "Fixing".
2. **Given** the agent works, **When** the user presses it, **Then** the message joins the queue and the finding reads "Queued" with Show. Edited there, the finding stays queued; removed, it is Open again.
3. **Given** the rows, **When** the card shows, **Then** none is ticked. "Select important" ticks the important open ones. Queued, fixing and dismissed findings cannot be ticked. Esc clears the ticks.
4. **Given** ticked findings, **When** "Fix <n> Selected" is pressed, **Then** they go out as one message, in one turn.
5. **Given** a draft in the message box, **When** a fix is sent, **Then** the draft stays as it is.
6. **Given** Dismiss, **When** pressed, **Then** the row is struck through at the end of the list with Undo, and the agent is told nothing. "Dismiss <n>" does so for the ticked ones.

---

### User Story 3 - See what became of each finding (Priority: P2)

After the turn the card reads "4 findings · 1 open, 2 changed, 1 dismissed", and the developer looks at the two edits.

**Why this priority**: Without it the user keeps count by themselves; the first two stories already save the copying.

**Independent Test**: Let the fake agent edit the file of one finding and not of the other: the first reads "Changed +4 −1", the second "Could not fix" with the agent's last line. Reject the edit: the first is Open again.

**Acceptance Scenarios**:

1. **Given** a finding being fixed, **When** the turn ends and edited its file, **Then** it reads "Changed" with the lines added and removed, and Review.
2. **Given** the turn ended without any edit, failed, or was stopped, **When** it ends, **Then** the finding reads "Could not fix" with the agent's last line and "Try again".
3. **Given** the turn edited other files only, **When** it ends, **Then** it reads "No edit to this file", with Review and "Try again". If its own file differs but Coris recorded no edit of it, it reads "File changed" with Show in Diff and "Try again".
4. **Given** Review, **When** pressed, **Then** Review diff opens at the first change of that turn in the file, and the change names the finding under its title.
5. **Given** every change of the fix is rejected, **When** the last one is, **Then** the finding is Open with "its fix was rejected"; undoing the reject brings "Changed" back. Keep leaves it Changed.
6. **Given** the agent waits for a permission in that turn, **When** the card shows, **Then** the finding stays "Fixing".

---

### User Story 4 - Findings beside the code (Priority: P2)

In the diff the developer sees the finding at line 42 and answers it there.

**Why this priority**: The code decides whether a finding is right; the card alone sends the user back and forth.

**Independent Test**: Open Review diff with one finding and one comment of the user on neighbouring lines: each has its own edge, icon and name; Fix This works from there.

**Acceptance Scenarios**:

1. **Given** open findings, **When** Review diff or the Changes diff of the session's working copy shows their file, **Then** each stands under its line with the review icon, its level, the agent's name, an orange edge, and Fix This, Comment and Dismiss. The user's comments keep their blue edge and "You".
2. **Given** a finding in the diff, **When** it is important, **Then** it starts open; others start folded to a mark beside the line.
3. **Given** Comment, **When** pressed, **Then** a comment of the user starts on that line, as in `030`.
4. **Given** "Show in Diff" on a line that is in no diff, **When** pressed, **Then** the file opens at the line instead.
5. **Given** a dismissed finding, **When** the diff shows, **Then** it is not there.
6. **Given** a card with findings that stand in the Changes diff, **When** the user presses "Walk Through", **Then** the diff opens at the first of them in the card's order, open, with "1 of 3", Previous and Next. Next goes to the following one, also in another file; the ends do not wrap.
7. **Given** that walk, **When** a finding is fixed or dismissed there, **Then** nothing moves by itself; Next goes on from there, and a dismissed one is no longer counted.
8. **Given** findings that stand in no diff, **When** the walk runs, **Then** they are left out and the card says how many ("2 are not in the diff"). If none stands in it, the button is disabled and says why.

---

### User Story 5 - When the code moves on (Priority: P2)

An hour later the lines have moved, one file is gone, and the developer runs a second review.

**Why this priority**: A finding that points at the wrong line is worse than none.

**Independent Test**: Insert five lines above a finding, delete the lines of another and the file of a third: they read "was line 42", "these lines are gone" and "the file is gone".

**Acceptance Scenarios**:

1. **Given** lines were added or removed above a finding, **When** the card shows, **Then** its place follows and says which line it was.
2. **Given** its lines or its file are gone, **When** the card shows, **Then** it says so, and does not point anywhere else. If the line is still there but cannot be told apart for certain, it reads "the code around it has changed".
3. **Given** files that have findings have changed, **When** the card shows, **Then** a line says "The code has changed since this review" with "Review again", which puts the command in the message box.
4. **Given** such a finding whose file is still there, **When** the user presses Fix This, **Then** the message says that the code has changed since. With the file gone only Dismiss is offered.
5. **Given** a second review, **When** its card comes, **Then** the older one folds to one line with its counts. Nothing is matched or closed between them.

---

### User Story 6 - Agents that answer in words (Priority: P3)

**Why this priority**: Nothing is lost against today.

**Independent Test**: A fake agent answers a review command with prose that names files and lines: an ordinary message shows and no card.

**Acceptance Scenarios**:

1. **Given** an agent that answers in words, **When** its answer comes, **Then** it is an ordinary message: no card, no marks in the diff.

### Edge Cases

- **A place outside the session's folders**, or a path that is not a file: the finding shows its text; its place is not a link, and Coris opens nothing.
- **A finding without a line**: it shows the file only, and stands at the top of the file's diff.
- **Data that cannot be read**, or without a summary: that entry is left out and the card says how many could not be shown. If none can be read, the tool call shows as any other.
- **Findings handed over twice in one turn**: the last list counts. One that says what was done updates the states of the same card.
- **Two findings at one line, or in one file**: each has its own row and state; an edit to the file marks all that were sent in that turn.
- **The user edits the file while the agent fixes**: only the agent's edits count for "Changed".
- **Handed over by a subagent**: the card stands in the session's transcript, not inside the subagent's block.
- **Clear, fork, restore a checkpoint**: Clear ends the marks in the diff; a fork takes the cards with their states; findings whose card was cut away leave the diff.
- **Two sessions in one working copy**: each sees only its own findings.
- **Very long texts and paths**: an open finding wraps; a long path keeps its file name and line.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Coris MUST draw findings that an agent hands over as data as one card, and MUST NOT read findings out of prose.
- **FR-002**: How an agent hands them over MUST be read in one place and turned into Coris's own type; the card and the diff MUST NOT know an agent's name for it (constitution V).
- **FR-003**: Coris MUST NOT start a review, a fix or any turn by itself (`027` FR-018). "Run again" and "Review again" MUST only change the message box.
- **FR-004**: A fix MUST be one message of the user's that shows all it holds, and MUST go through the queue as any other. It allows nothing: edits and commands ask as the mode and `015` say.
- **FR-005**: The states MUST be Open, Queued, Fixing, Changed, File changed, No edit to this file, Could not fix, and Dismissed, and MUST change only as User Stories 2 and 3 say. No text may call a finding solved, passed or safe.
- **FR-006**: "Changed" MUST rest on edits that Coris recorded for that turn (`027` FR-010).
- **FR-007**: Text of a finding MUST be shown as Markdown without pictures and without anything that loads or runs, cut at a length the plan sets.
- **FR-008**: A place MUST be opened only inside the session's folders, also when reached through a link.
- **FR-009**: Findings and their states MUST be saved with the session, and MUST NOT be logged.
- **FR-010**: A finding MUST follow its lines only while they can be followed for certain, and MUST say so otherwise.
- **FR-011**: The card MUST work by keyboard as card 12 shows (↑ ↓, Enter, Space, Ctrl Enter, Delete, Ctrl Z). Level and state MUST be told by words, not colour alone, also to screen readers.
- **FR-012**: Levels, order, counts, states, what a fix says, and following lines MUST live in a core crate with tests (constitution I, II).
- **FR-013**: Window tests MUST cover the card with none, four and thirty findings, Fix This idle and busy, ticking several, Dismiss with Undo, a finding in the diff beside a comment, a walk through two files, and the keys.
- **FR-014**: The same change MUST update `030` (what stands in the diff), `docs/ARCHITECTURE.md` and the site's page on review.

### Key Entities

- **Review**: the session, the turn, what was reviewed if the agent says so, when, how it ended, its findings.
- **Finding**: file, line, summary, explanation, when it goes wrong, level or none, all from the agent; its state, the turn that fixes it, and where its lines are now.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| Card 5 | "Could not fix" whenever the file was not edited | "No edit to this file" when others were | The cause can be in another file |
| Card 5 | No state for it | "File changed" | The agent may edit through a shell command, which Coris does not record |
| Card 1 | "agent/refund against main · 4 files" | What the user typed after the command | The data does not hold what was reviewed; Coris does not guess |
| Card 8 | A card "Nothing to review" | The agent's message | It comes as words |
| Card 10 | "these lines are gone" | Also "the code around it has changed" | The line may be there more than once |
| Cards 1 and 6 | No way from finding to finding in the diff | "Walk Through", Previous, Next; still to be drawn in `shoal-design` | The user asked for it after the design was made |
| Card 12 | Ctrl keys | The platform's key, as everywhere | macOS |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: From the card to the agent working on a chosen finding takes one click.
- **SC-003**: In 100% of test runs the message holds exactly the chosen findings, and no message goes out without a press.
- **SC-004**: A card with 200 findings opens and scrolls as smoothly as a transcript without it.
- **SC-005**: After lines were inserted above, every finding that can still be placed points at its own line; none points at another.

## Assumptions

- Tried on 2026-12-26 with adapter 0.119.2, over both protocol versions: when asked by its host, Claude Code's `/code-review` hands the whole list over through its tool `ReportFindings`, at the levels low and medium. Higher levels were not tried; the documentation says it holds for every level.
- The tool's list is not a promise to other programs and may change with a release; unknown fields are ignored, and a list Coris cannot read falls back to a plain tool call.
- User Stories 1 and 2 ship together; 3 to 5 can follow in any order.
