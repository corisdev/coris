# Feature Specification: One task, several agents, and Compare

**Feature Branch**: `feat/066-parallel-attempts` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: cards 5–6 of the design's “Checkpoints, forks and worktrees” board (2026-12-21). In New session, “+ agent” adds a second attempt at the same prompt; each attempt runs in its own branch and worktree, grouped under one row in Sessions. Once two attempts have changes, Compare opens an editor tab with the size of each change, tests, time and tokens, the files each one touched, a three-way view per file, and Keep A / Keep B. Builds on `064-checkpoints-fork` and `065-worktree-setup-run`.

**Design reference**: `shoaldev/shoal-design` @ `3f880c2` (content from `cae9856`). Screens: `Checkpoints.dc.html` cards 5 “One task, two agents” and 6 “Compare attempts”. Changelog entry “Checkpoints, forks and worktrees” (2026-12-21). New session (`NewSession.dc.html`, `027` US1b) and the Sessions sidebar are not redrawn; the card shows the additions.

**Depends on**: `027-agent-sessions` (New session tab and pickers, Sessions sidebar), `032-merge-editor` (three-way view), `030-agent-review` / `021-source-control-review` (Review diff), `033-tasks` (test runs), `065-worktree-setup-run` (setup per worktree, Archive).

## Clarifications

### Session 2026-12-22

- Q: Where does “Tests” in Compare come from? → A: The last test run Coris saw in that attempt's worktree: a test task run from Tasks (`033`), or a command the agent ran that Coris recognises as a test command, with its passed / failed counts when the output gives them, or a run of the Tests view there (`077`), started by the user or after a turn (`082`); “—” when none (card 6: “the last test run Coris saw”).
- Q: What does “Keep” do to the code? → A: Nothing yet (card 6): it marks that attempt as the session, archives the others (`065` Archive, branches kept since unmerged) and opens Review diff for the kept one. Merging is the user's next step, as for any session.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Start the same task with two agents (Priority: P1)

The user is not sure which agent will do a task better. In New session they add a second agent, type the task once and start both; each works in its own branch and worktree.

**Why this priority**: The attempts must exist before they can be compared.

**Independent Test**: In New session pick Claude Code, press “+ agent”, pick Codex, type a task and press “Start both”: two worktrees on two new branches exist, each fake agent received the task, and Sessions shows one group row with A and B under it.

**Acceptance Scenarios**:

1. **Given** the New session tab with New worktree selected, **When** its pickers render, **Then** after the agent picker a “+ agent” chip adds another attempt with its own agent picker (defaulting to an installed agent not yet picked); up to 4 attempts; each extra one has × to remove it.
2. **Given** two or more attempts, **When** the composer renders, **Then** the line under it reads “<N> attempts, one worktree each” and the send button reads “Start both” (two) or “Start all” (three or four).
3. **Given** “+ agent”, **When** “The folder itself” is selected, **Then** “+ agent” is disabled with the tooltip “Several attempts need a worktree each”.
4. **Given** Start, **When** pressed, **Then** one branch and worktree per attempt is created from the same base (branch names: the typed one for A, then `-b`, `-c`, `-d`), each worktree is set up (`065`), and each agent receives the same first message.
5. **Given** attempts started, **When** Sessions renders, **Then** they sit under one group row “▾ <title>” with Compare on the right (shown once two attempts have changes); each attempt row reads “<letter> · <agent>” and below it “<branch> · +<added> −<removed>” and its state (“Done · 4m”, “1 test failed” in `#e06c75`, running, waiting for approval).
6. **Given** one attempt that fails to start, **When** it fails, **Then** the others still start, and the failed one shows its reason in its row.

---

### User Story 2 - Compare attempts and keep one (Priority: P1)

Both agents finished. The user opens Compare, sees size, tests, time and tokens side by side, looks at the files that differ, and keeps the better attempt.

**Why this priority**: The reason to run two attempts.

**Independent Test**: With two finished fake attempts (A: 3 files +51, tests 12 passed; B: 4 files +73 −8, 1 failed), open Compare: the columns and file rows match; click a file: a three-way view base / A / B opens; Keep A marks A as the session, archives B and opens Review diff for A.

**Acceptance Scenarios**:

1. **Given** Compare, **When** pressed, **Then** an editor tab “Compare · <title>” opens with a column per attempt: header “<letter> · <agent>”, then Changes (“+51 −0 · 3 files”), Tests (“12 passed”, “11 passed, 1 failed” with the failed part in `#e06c75`, or “—”), Time (the attempt's working time, “4m 10s”), Tokens (“61k” when the agent reports usage, “—” otherwise), and a Keep <letter> button.
2. **Given** the tab, **When** it renders the files, **Then** below the columns a table lists every file either attempt touched, one row each: the path in the code font, then per attempt “+a −r”, “new”, or “—” when untouched; with the hint “Click a file to see A and B side by side”.
3. **Given** a file row, **When** clicked, **Then** a three-way view opens read-only: base (the common starting point), A and B (`032-merge-editor`'s layout, without merge actions); for more than two attempts, the user picks which two.
4. **Given** Keep A, **When** pressed, **Then** A becomes the group's session (the group row turns into A's session row), the other attempts are archived (`065`, branches kept, worktrees removed unless they have uncommitted changes), and Review diff opens for A.
5. **Given** attempts still running, **When** Compare is open, **Then** the columns and files update as the attempts change; Keep is disabled for an attempt still running.

---

### Edge Cases

- Only one attempt has changes: Compare is not shown yet.
- An attempt the user stopped: it can still be compared and kept.
- An attempt forked (`064`) or edited after starting: Compare uses its worktree as it is now.
- Two attempts with the same agent: allowed; rows are told apart by letter and branch.
- The base branch moved on after the start: base in the three-way view stays the commit the attempts started from.
- Keep while another attempt has a running `[run]` command: archiving it stops the command (`065`).

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: New session MUST let the user add up to 4 attempts, each with its own agent, only when New worktree is selected.
- **FR-002**: Starting MUST create one branch and worktree per attempt from the same base, set each up (`065`), and send each agent the same first message; a failed attempt MUST NOT stop the others.
- **FR-003**: Attempts MUST be grouped under one row in Sessions, each showing letter, agent, branch, change size and state. The parts of a split (`090`) form another kind of group, under the session that proposed them: they do different work, so they have no letters, no Compare and no Keep.
- **FR-004**: Compare MUST be offered once two attempts have changes, and MUST open an editor tab with per-attempt Changes, Tests, Time, Tokens and Keep, and the files touched by any attempt with per-attempt sizes.
- **FR-005**: A file in Compare MUST open a read-only three-way view of base and two attempts.
- **FR-006**: Keep MUST make the chosen attempt the session, archive the others without deleting their branches, and open Review diff; it MUST NOT merge anything.
- **FR-007**: Tests MUST show the last test run Coris saw in that worktree, whoever started it: the agent, a task, or the Tests view, also after a turn (`077`, `082`); Tokens only what the agent reported; otherwise “—”, never estimated.

### Key Entities

- **Attempt group**: one task started with several agents: its title, base commit, and its attempts in order (A–D).
- **Attempt**: a session in the group with its letter, branch and worktree.
- **Attempt summary**: what Compare shows per attempt: change size and files, last test result, working time, tokens if reported.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Starting a task with two agents takes one action after typing it, and both agents start within the time of starting one plus the worktree setup.
- **SC-002**: Two attempts never write to each other's files (each has its own worktree).
- **SC-003**: Compare's numbers match what `git diff` reports between the base and each worktree.
- **SC-004**: After Keep, exactly one session remains in the group's place and the others are in Done with their branches intact.

## Assumptions

- “Time” is the sum of the attempt's turn durations, as shown in turn footers (`028`).
- Branch suffixes `-b`, `-c`, `-d` follow the design's `agent/refund-b`; a clash adds a number as for any new branch.
- The group and its letters are Coris's own data, saved with the sessions; agents know nothing about it.
