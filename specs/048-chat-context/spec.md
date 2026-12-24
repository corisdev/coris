# Feature Specification: Chat bubble, composer and the Context popover

**Feature Branch**: `feat/048-chat-context` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-16

**Status**: Draft

**Input**: User description: the user's message fits its text, with a max width as in VS Code; update the composer to the design, also on the new session screen, where icons are missing; find out why the context shows nothing and make it work.

**Design reference**: `shoaldev/shoal-design` @ `adafc19`. Screens: `Main.dc.html` (user message, composer, the context ring and its popover), `NewSession.dc.html` (pills and composer), `ContextUsage.dc.html` (four cards: the popover, groups open, the ring states, where the numbers come from). Changelog entries "Context, simpler" (2026-12-16) and, for the composer only, "Subagents in Main; Agent map" (the Agent map chip itself is `049`).

## Clarifications

### Session 2026-12-16

- Q: Why is the context empty? → A: Claude Code answers `/context` in full (checked on 0.117.1: "Tokens: 29.3k / 400k (7%)" and every table). The ring and the usage popover read only `usage_update`, which the adapter sends after a turn, never at `session/new`; a session with no turn yet has no number, so the ring is missing and the popover's Context section is empty. The new popover runs the hidden `/context` when it opens and uses its total until a usage report comes; the ring is always shown, empty until a number is known.
- Q: The user message's max width? → A: 85% of the transcript column (as `.bub` in the design boards and Claude Code for VS Code), not the 520 px of `Main.dc.html`. Replaces the `028` deviation "The bubble fills the transcript's column".
- Q: "Auto-compact at"? → A: shown, not changed: "Auto · about N" from the `/context` buffer row. Claude Code's `/autocompact <tokens>` may change its global configuration (not verified) and has no Off, so no menu until that is known.
- Q: Dictate, the Attach menu ("Add to the message"), the agent picker's menu? → A: not built (Deviations).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A message as wide as its text (Priority: P1)

- **Given** a short message, **Then** its bubble is as wide as the text plus padding and sits on the right of the transcript column.
- **Given** a long message, **Then** the bubble is at most 85% of the column and its text wraps; "Show N more lines" counts lines at that width.
- Padding 10 / 14, radius 10, background `#323842`, line height 22, as now.

### User Story 2 - The context, at any time (Priority: P1)

- **Given** a Claude Code session with no turn yet, **When** the user presses the ring in the composer, **Then** the Context popover opens, runs `/context` in the background (no message in the chat, no tokens) and shows "7% used", "29.3K / 400K" and the categories; the ring then shows 7%.
- The popover (380 wide, above the composer at its right, padding 14 14 10, radius 10, `#21252b`, border `#3e4452`, shadow): header "Context" and ×; "N% used" (15, semibold) with "used / size" on the right; a bar 6 high, one segment per category in its colour, free space as the track; the row "Auto-compact at" with "Auto · about N" when the report has a buffer; one row per category, largest first (swatch 11, name, tokens 64 wide, % 52 wide), free space last with an outlined swatch; under a separator, the deferred rows ("MCP tools (deferred)", "System tools (deferred)") with "—"; groups that open with a chevron and show their count: MCP tools ("server · tool" and tokens), Skills (name and tokens), Memory files (path and tokens), each list at most 156 high and scrolled; footer "Not compacted yet" or "Compacted earlier", "· as of HH:MM", and a refresh button.
- Colours: Messages `#61afef`, System tools `#98c379`, MCP tools `#e5c07b`, System prompt, MCP server instructions, Memory files, Skills and others `#7f848e`, Autocompact buffer `#4b5263`, Free space an outline of `#4b5263`.
- **Given** a turn is running, **Then** `/context` is not sent: the popover keeps the last report and says "Updates when the turn ends".
- **Given** an agent without `/context` (Codex), **Then** the popover shows the total and bar when the agent reported them and "Not reported by Codex".
- **Given** an answer that is not a report, **Then** its text is shown as it is.
- Esc, ×, a click outside, or the ring again close it. The command "Session: Show Context" opens it.

### User Story 3 - The ring as drawn (Priority: P2)

- A button 28×28, radius 6 (background `#2c313a` while the popover is open) holding a ring 18 across: track `#3e4452`, an arc from the top clockwise for the share used, stroke 2.4. Grey `#9da5b4` below 60%, yellow `#e5c07b` from 60%, red `#e06c75` from 80%. No number inside.
- Tooltip "24% used · 48.2K / 200K" ("Compacts soon" added from 80%); label "Context: 24% used, 48.2K of 200K tokens"; with no number yet "Context".
- Token counts in the popover and ring are written "48.2K", "200K", "950".

### User Story 4 - The composers as drawn (Priority: P2)

- Session composer: the mode letter's circle has a 1.5 border and a 10 px letter; the input's top padding is 8.
- New session pills: icons 14; the Agent dot 8; Run as shows `message-square` for Chat and `terminal` for Terminal.
- New session composer: radius 10; on the left an Attach button (26×26, `plus` 16, tooltip "Attach") that picks files as the session composer's does, then the mode the session will start in (the folder's `permissions.mode`: Ask, Accept edits or Auto) with a `shield` icon 14, as text; for a terminal run the mode is not shown. The Start button has the icon 16 and the tooltip "Start session (Enter)".

### Removed

- The session header's gauge button and its usage popover (Environment, Context, Usage this session): the environment is in the header chips, cost in the turn footer and Agents · Usage.
- The 860 px context panel, its 100-square grid, the Tools used tab, the per-tool estimates and the "Turn off for this session" tip.

## Requirements *(mandatory)*

- **FR-001**: The user bubble fits its content up to 85% of the transcript column (US1). Window test.
- **FR-002**: `coris_agent::context_report` MUST also return each MCP tool's tokens, each skill's name and tokens, and the deferred and instruction rows as their own categories. Tests on the real fixture.
- **FR-003**: Opening the popover MUST run the hidden `/context` under the rules of `040` R6 (idle, connected, listed); the ring and the popover use the usage report's total when there is one, else the last report's.
- **FR-004**: The popover, ring and composers follow US2–US4. Window tests: open from the ring with the fake agent's `/context`, close, group open, not reported, busy.
- **FR-005**: The code the Removed section names MUST go, with its tests and theme values.
- **FR-006**: Nothing is sent to set auto-compact.

## Deviations

- Dictate (`mic-off` in the session composer) is not built: Coris has no dictation.
- Attach opens the file dialog at once, not the "Add to the message" menu: Mention file is `@`, and "Browse the web" depends on the agent.
- The agent picker in a session's composer has no menu: a session keeps its agent.
- "Auto-compact at" has no menu and no hint line (Clarifications).
- "Compacted earlier" has no time: a compaction entry carries none.
- The "1 agent" chip and the Agent map are `049`.

## Success Criteria *(mandatory)*

- **SC-001**: A Claude Code session that has not run a turn shows its context after one press on the ring.
- **SC-002**: No `/context` answer or request appears in the transcript, and none is sent during a turn.
