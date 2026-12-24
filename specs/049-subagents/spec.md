# Feature Specification: Subagents

**Feature Branch**: `feat/049-subagents` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-16

**Status**: Draft

**Input**: User description: update the subagent design (full: transcript blocks, Stop, the subagent's transcript, the sessions list, the composer chip and the Agent map).

**Design reference**: `shoaldev/shoal-design` @ `adafc19`. Screens: `Subagents.dc.html` (five cards: blocks in the transcript, the subagent's transcript, the sessions list, the Agent map, states and rules) and `Main.dc.html` (the block in a turn, the "1 agent" chip and the Agent map). Changelog entry "Subagents in Main; Agent map" (2026-12-16). Replaces the subagent chip and its list from `037`.

## Clarifications

### Session 2026-12-16

- Q: Where do subagents come from? → A: Coris announces `clientCapabilities.subagents` in `initialize` (ACP draft "Subagents", in `agent-client-protocol` 5.9 without a feature flag). Claude Code's adapter (0.117.1) then reports each subagent as a child session: `subagent_update` on its parent (title, type as `description`, `capabilities.cancel`, state `running` / `requires_action` / `idle` with a stop reason / `unknown`), its prompt and answer as `session_message`, and its own tool calls and messages as updates of the child session id. Its permission requests carry the child's id. On `session/load` the children are reported again, then their current state. The draft is read in `coris_agent/src/acp.rs` only.
- Q: Without that support? → A: an adapter that does not report children but marks calls with `_meta.claudeCode.parentToolUseId` (`037`) gives the same blocks from its Agent tool call; Stop then stops the whole turn. An agent with neither shows its tool calls as today.
- Q: Board or Main where they differ? → A: Main draws the block (one row: chevron, state, bot, type chip, task, counts, Stop, arrow; purple spinner; steps indented 50; the chip 28 high). The board's rules decide behaviour: a running block shows its last four steps, a finished one folds and shows what it returned, the group header with "Stop all" when a turn started two or more.
- Q: Tokens per subagent? → A: the adapter reports none (no `usage_update` for a child, `idle.usage` empty). Counts read "N tools · 31s"; the Agent map shows the time only. Deviation.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A subagent in the transcript (Priority: P1)

- **Given** the main agent starts a subagent, **Then** a block appears where it started, on the timeline with a purple dot: border `#3e4452`, a 2 px purple left edge (`#c678dd`), radius 8, background `#252a33`.
- Its header row: chevron, state icon, `bot` (14, purple), the type as a chip (purple text, border `#5a3f66`), the task (title) in `#d7dae0` with an ellipsis, the counts in mono 11.5 (`4 tools · 1m 12s`), Stop (`square`, tooltip "Stop this subagent") while it runs or waits, and the arrow (`arrow-up-right`, tooltip "Open the subagent's transcript").
- While it runs or waits it is open and shows its last four steps under a separator (icon by tool kind, mono label, the running step with a spinner and `#d7dae0`); "Show all N steps" opens its transcript when there are more. The chevron folds and opens it.
- **Given** it ends, **Then** it folds to its header (Stop gone) and "Returned: “…”" follows under it (indented 26, left border `#323842`, 12.5, `#9da5b4`) when it returned text: three lines of plain words while folded, the whole text as Markdown while open. A block with no steps shows only its header.
- **Given** a turn started two or more, **Then** a header sits above the first: "N SUBAGENTS", "2 running · 1 waiting for you · 1 done", and "Stop all" while any runs.
- The calls a subagent made, and its messages, are not drawn as the main agent's.

### User Story 2 - Stop (Priority: P1)

- **Given** an agent that can stop a child (`capabilities.cancel`), **When** the user presses Stop on a block, **Then** Coris sends `session/cancel` for the child's session only; the main turn goes on, and the block shows Stopped when the agent reports it. "Stop all" stops every running child of the session and not the main agent.
- **Given** a subagent that cannot be stopped alone, **Then** Stop stops the whole turn (tooltip "Stop the turn").

### User Story 3 - Waiting for you (Priority: P1)

- **Given** a subagent asks for a permission, **Then** its block's border turns `#7d6347`, its state is an orange dot, and the request is inside the block: border `#7d6347`, background orange at 8%, radius 7, "<type> wants to run `cmd`" (or the request's title), "Allow once" (orange, dark text, semibold) and "Deny". The session counts as needing approval, as for any request.

### User Story 4 - The subagent's transcript (Priority: P2)

- The arrow, "Show all N steps", a row of the Agent map or of the sessions list opens the subagent's transcript on the right of the chat, as the side chat (`029`), in place of it: header 34 with a purple top line (`bot`, type in semibold, task muted, Stop while it runs, ×), the line "Started at HH:MM · own context", the task card ("TASK FROM THE MAIN AGENT" and the prompt), every step with its full title, and its messages (a grey dot, then the text). No composer: a dashed note "Subagents take instructions only from the main agent. Ask the main agent to change its task." Esc or × closes it.

### User Story 5 - Sessions list (Priority: P2)

- A session that started subagents shows `bot` (11, purple) and their number on its second line.
- The selected session lists, under its row, each subagent that runs or waits (22 high, indented 26): spinner or orange dot, "Type · task". A click scrolls the chat to its block.

### User Story 6 - The composer chip and the Agent map (Priority: P2)

- While any subagent of the session runs or waits (also after the main turn ended), the composer shows, after the agent picker, a button 28 high (radius 6, `#2c313a` while open): two purple dots (3 at 50%, then 6) and "1 agent" / "N agents"; label "Agent map: N subagents running", tooltip "Agent map". It goes when none runs.
- It opens the Agent map (480 wide, radius 10, `#2c313a`, border `#3e4452`, shadow): title "Agent map" and ×; "Main agent and N subagents running"; the main agent's row (state dot, session title, "Main agent · <agent> · working / waiting for you / idle", tokens in context and "in context"), which opens Context (`048`); a row per subagent of the session, latest first, under a tree line (state, task, "Type · <what it does now>", time), which opens its transcript. Esc, × or a click outside closes it.

### User Story 7 - States (Priority: P2)

| State | Icon | When |
|---|---|---|
| Running | purple spinner | `running` |
| Waiting for you | orange dot | `requires_action`, or a pending request from one of its calls |
| Done | `check` `#98c379` | `idle` with `end_turn` (or its Agent call completed) |
| Stopped | `square` `#9da5b4` | `idle` with `cancelled` |
| Failed | `x` `#e06c75` | `idle` with an error (its message shown under the block), or its Agent call failed |
| Unknown | `circle-dashed` `#636b78` | `unknown`, or a saved session reopened without the agent |

## Requirements *(mandatory)*

- **FR-001**: `initialize` MUST announce `subagents`; `subagent_update` and `session_message` MUST be read in `acp.rs` and leave no ACP type in `coris_agent`'s public API. Tests with the fake agent.
- **FR-002**: The driver MUST route a child session's updates, permission requests, questions and file requests to its root session, its tool calls marked with the child; a child's title, mode, config, usage and commands never change the root. Updates of a child after the root's turn MUST NOT start a turn. Tests.
- **FR-003**: `Conversation` MUST hold each subagent as one tool call entry (kind, task, prompt, state, whether it can be stopped, what it returned, its messages), created by the first `subagent_update` or the `037` Agent call. Saved, then reopened without the agent, a running one reads Unknown. Tests.
- **FR-004**: Stop on one subagent sends `session/cancel` for its child only, or cancels the turn when it cannot be stopped alone; Stop all cancels each running child. Tests (the fake agent logs the cancel).
- **FR-005**: The transcript, the pane, the sessions list, the chip and the Agent map follow US1–US7. Window tests.
- **FR-006**: The `037` chip and its list (`SubagentRow`, `ComposerMenu::Subagents`) MUST go.

## Deviations

- No tokens per subagent (Clarifications).
- The board's "Waiting for 2 subagents" bar under a group is not drawn: the status line under the turn already says the turn runs.
- A subagent's steps in its block and transcript are not expandable to their output: the main agent's steps are.
- The main agent's row in the Agent map reads "waiting for you" only when it has a pending request; while subagents run it reads "working".

## Success Criteria *(mandatory)*

- **SC-001**: Stopping one subagent never stops the main agent when the agent supports it.
- **SC-002**: No call or message of a subagent appears as the main agent's in the transcript.
