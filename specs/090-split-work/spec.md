# Feature Specification: Split work between sessions

**Feature Branch**: `feat/090-split-work` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-26

**Status**: Draft

**Input**: User description: "Orchestration with approval: an agent proposes splitting a task into several sessions, the user approves the split once, Coris opens those sessions each in its own worktree, and the results are gathered back to the session that proposed it"

**Design reference**: `shoaldev/shoal-design` @ `457c74c`, folder `coris/`

**Screens**: `screens/SplitWork.dc.html` (cards 1 to 12), `screens/SettingsPermissions.dc.html` (one new action)

**Depends on**: `027-agent-sessions` (sessions, "need you"), `015-settings-permissions` (actions, modes), `065-worktree-setup-run` (setup, archive), `066-parallel-attempts` (groups in Sessions, one worktree each), `089-session-messages` (how agents get Coris's tools, messages from a session, suggested tasks).

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

With `066` the user gives the same task to several agents. With `089` an agent can suggest a task, and the user starts each one by hand and carries the result back. This spec covers the case between: one large task, different parts, one decision.

Words used here: the **lead** is the session that proposes; a **part** is one piece of the work and the session that does it; a **split** is the lead with its parts.

| Left out | Where it goes |
|---|---|
| Merging the parts | The lead or the user does it, as with any branch. Coris merges nothing |
| Parts that wait for other parts | Not in this version. The lead proposes a second split after the first |
| A part that splits its own work | Not planned: one approval must not grow into more sessions |
| Sessions in another workspace, on another computer or in the cloud | Not planned here |
| Starting a split by schedule | A later spec, if asked for |
| An agent's own subagents (`049`) | Unchanged. They share the session's folder and agent; parts have their own worktree and can be another agent |

## Clarifications

### Session 2026-12-26

Choices made while writing this spec; each can still be changed before the plan.

- Q: `089` says that an agent which starts a session is not planned. What changes? → A: An agent still starts none. It proposes, and Coris starts the sessions after the user pressed. Suggested tasks (`089` User Story 7) stay for work that is not part of the task at hand.
- Q: What does the one approval cover? → A: Starting the parts shown, with the prompts shown, and one message with their results to the lead, which starts one turn there. Nothing else: each part asks for its own permissions, and messages between the sessions follow `089`.
- Q: Can the approval be given ahead, by a setting or by mode Auto? → A: No. Each split is asked. The setting is Ask or Deny.
- Q: How many parts? → A: 2 to 4, as many as `066` allows attempts. One open split for each lead.
- Q: In which mode do parts run? → A: The lead's mode, shown on the card, where the user can choose another one the folder allows. What the user allowed in the lead "for this session" does not carry over.
- Q: When do the results go back? → A: Once, when no part is working or waiting. The user can send what is there earlier.
- Q: From which code do parts start? → A: The lead's last commit. Uncommitted changes of the lead are not in the parts, and the card says so with their number.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Approve a split (Priority: P1)

The developer asks Claude Code to add refunds to the API, the web page and the docs. It proposes three parts. The developer reads the three prompts, gives the docs to Codex, removes nothing and presses "Start 3 Sessions".

**Why this priority**: Nothing else exists without it, and it is the only point where the user decides about the cost and the work.

**Independent Test**: In mode Auto the fake agent proposes three parts: a card shows them and no session, branch or worktree exists. Change one agent, remove one part, press "Start 2 Sessions": two sessions run on two new branches, and each fake agent got exactly the prompt the card showed.

**Acceptance Scenarios**:

1. **Given** an agent that proposes a split, in any mode, **When** the proposal comes, **Then** a card in its chat shows the reason, and for each part its title, agent, branch and whole prompt. It says how many sessions will run, that they use the plan of their agents, from which commit they start, and that their results come back here and start a turn.
2. **Given** the card, **When** the user changes a part, **Then** they can choose another installed agent, edit the prompt and remove the part. The button counts along: "Start 3 Sessions", "Start 2 Sessions", "Start 1 Session"; with no part left only Deny works.
3. **Given** the button, **When** pressed, **Then** Coris makes one branch and worktree for each part from the same commit, sets each up (`065`), and sends each agent the prompt as the card showed it.
4. **Given** the parts start, **When** the lead is told, **Then** it learns which parts run, with agent and branch, and what the user changed or removed.
5. **Given** Deny, **When** pressed, **Then** nothing starts, the lead is told and goes on with its turn, and another split in that turn is refused without asking.
6. **Given** the lead has uncommitted changes, **When** the card shows, **Then** it says "4 uncommitted files are not in these sessions".
7. **Given** the lead's session is not on screen, **When** the card waits, **Then** the session counts in "need you". A dialog, toast or notification can only open it, not approve.
8. **Given** the action is set to Deny in Settings, **When** the agent proposes, **Then** it is refused without asking.
9. **Given** one part that fails to start, **When** it fails, **Then** the others go on, and that part shows the reason with "Try Again".

---

### User Story 2 - Get the results back (Priority: P1)

All three parts are done. The lead gets one message with what each did and on which branch, and goes on: it reads the branches and proposes how to put them together.

**Why this priority**: Without it the user carries three answers by hand, which is what `089` already offers.

**Independent Test**: Let two fake parts finish at different times: the lead gets nothing after the first and exactly one message after the second, with both last answers, branches and change sizes, and one turn starts.

**Acceptance Scenarios**:

1. **Given** a split, **When** every part has finished, failed or been stopped, **Then** the lead gets one message: for each part its title, agent, outcome, branch, size of the change, number of uncommitted files and its last answer.
2. **Given** that message, **When** the lead is idle, **Then** one turn starts. When it works or waits for the user, the message joins its queue, as in `089` User Story 3, and answers nothing that waits.
3. **Given** the message in the chat, **When** it shows, **Then** it is marked as results of the parts and not as the user's words, each part with a link to its session and "Review Changes".
4. **Given** a part that waits for a permission, a question or a plan, **When** the others are done, **Then** nothing is sent yet, and the lead's row says which part needs the user.
5. **Given** some parts still work, **When** the user presses "Send Results Now", **Then** the message goes with what is there and names the parts that still work. Their later results are not sent by themselves.
6. **Given** a part has finished and the user writes to it before the results went, **When** it works again, **Then** the split waits for it again.
7. **Given** a last answer longer than the limit, **When** the message is made, **Then** it is shortened there, says so, and the whole stays in the part's session.

---

### User Story 3 - See and stop the whole split (Priority: P1)

The developer sees that the parts go the wrong way and stops all of them at once.

**Why this priority**: Up to five agents spend plans at the same time. It ships with User Story 1 or not at all.

**Independent Test**: With three running parts, the lead's row shows them under it with their states; "Stop All Parts" ends the three turns, leaves worktrees and changes, and sends nothing to the lead.

**Acceptance Scenarios**:

1. **Given** a split, **When** Sessions shows, **Then** the parts stand under the lead's row, each with title, agent, branch, change size and state, as attempts do in `066`. The group folds and keeps showing that a part needs the user.
2. **Given** the lead's chat, **When** parts run, **Then** a line over the message box reads "3 parts · 1 done, 1 working, 1 needs you" with "Send Results Now" and "Stop All Parts".
3. **Given** "Stop All Parts", **When** pressed, **Then** every running turn of the parts ends, parts that have not started do not start, and no results are sent by themselves. Worktrees, branches and changes stay. "Send Results Now" is still there.
4. **Given** a part, **When** the user opens it, **Then** it is a session as any other: they can write to it, stop it, review and archive it. It names its lead with a link.
5. **Given** a part that asks for a permission, **When** the card shows, **Then** only the user can answer it, never the lead.
6. **Given** the results went back, **When** the user is done with the parts, **Then** "Archive Parts…" on the lead opens one dialog that lists what each part would lose, by the rules of `065`: worktrees with uncommitted files are not ticked, and branches that are not merged stay.

---

### User Story 4 - Go on after a restart (Priority: P2)

**Why this priority**: Parts run for a long time, and Coris may be closed or updated meanwhile. Until this is built the parts are still there as sessions.

**Independent Test**: Close Coris while one of two parts works, open it again: the split is there, the cut turn is shown as stopped, no agent has started and nothing was sent.

**Acceptance Scenarios**:

1. **Given** Coris was closed during a split, **When** it opens, **Then** the lead, its parts and their states are shown again, and no turn starts by itself.
2. **Given** all parts had finished or were cut off, **When** the split is shown, **Then** the results are not sent by themselves; "Send Results Now" sends them.
3. **Given** a card that was not answered when Coris was closed, **When** it opens, **Then** the card reads as expired, and nothing starts from it.

### Edge Cases

- **The folder is not a git repository, or has no commit**: refused with the reason; the agent goes on alone.
- **The folder is not trusted**: the agent does not get the tool, as in `089`.
- **The lead works in a worktree itself**: parts start from the last commit of the lead's branch, and that branch is their base for merging and archiving.
- **The lead commits while the card is open**: parts start from the commit the card names. If that commit is gone, the button asks to propose again.
- **A proposal with one part, more than four, an empty prompt, or a prompt over the limit**: refused with the reason, no card.
- **A second split while one is open**: refused, with the parts that still work. A split is open until its results were sent, or all its parts are archived.
- **A part, a side chat or an attempt of `066` proposes a split**: refused; only an ordinary session can lead.
- **An agent the lead names is not installed or not signed in**: the card says so at that part, and the button waits until the user chooses another agent or removes the part.
- **An agent that does not take Coris's tools**: it can be a part, not a lead.
- **The agent stops waiting before the user answers, or its turn is stopped**: the card says so and starts nothing.
- **The lead is archived or closed while parts work**: archiving says how many parts work and leaves them as ordinary sessions; the results have nowhere to go. For a closed lead they are kept as in `089` User Story 6.
- **A part is archived before the results went**: it counts as stopped, with its last answer.
- **A part changed nothing**: its result says "No changes".
- **A part left changes without a commit**: the result says how many files; Coris commits nothing for it.
- **Two parts changed the same file**: allowed, each in its worktree. The results name the files that more than one part changed.
- **A branch name is taken**: a number is added, as for any new branch, and the card shows the name that will be used.
- **The worktree setup asks for approval of its commands (`065`)**: it is asked once for all parts, not once for each.

## Requirements *(mandatory)*

### Functional Requirements

**Propose and approve**

- **FR-001**: Coris MUST offer a tool to propose a split to every agent that takes its tools, by the same rules, and never in a folder that is not trusted.
- **FR-002**: No session, branch or worktree MUST exist and no prompt be sent before the user pressed the button on that card. This MUST hold in every mode and with every setting.
- **FR-003**: `permissions` MUST get one action, `session_split`, Ask by default. Allow MUST NOT be possible; written in a file by hand it MUST count as Ask, as `015` FR-016 has it for sending messages.
- **FR-004**: The card MUST show each prompt whole. Each agent MUST be sent exactly the prompt that the card showed when the user pressed, with their edits.
- **FR-005**: A split MUST have 2 to 4 proposed parts, and a lead at most one open split. A part MUST NOT be able to propose one. These numbers MUST NOT be settings, and no agent may change them.
- **FR-006**: Coris MUST know by itself which session proposes, as in `089` FR-005.

**Parts**

- **FR-007**: Each part MUST get its own branch and worktree from the one commit that the card names, and be set up by `065` with its rules for trust and approval.
- **FR-008**: A part MUST start in the mode that the card shows, never looser than the folder's settings allow. Permissions given in the lead MUST NOT apply in a part.
- **FR-009**: A part's permission, question or plan MUST be answered by the user only.
- **FR-010**: The approval MUST NOT allow messages between the sessions beyond the one with the results. Any other follows `089`.

**Results**

- **FR-011**: The results MUST go to the lead at most once for each split by themselves, and only when no part works, waits for the user or has yet to start.
- **FR-012**: The results MUST hold only what User Story 2, scenario 1 names, taken from the part's session and its git state. Coris MUST NOT ask an agent to sum up. They MUST NOT hold tool output, permissions, account or usage.
- **FR-013**: The results MUST be marked in the chat, in the queue, in the saved session and to the agent as coming from other sessions and not from the user. They MUST NOT answer or allow anything, run a command or steer into a running turn.
- **FR-014**: The turn that the results start is an exception to `027` FR-018, given by the approval. Coris MUST start no other turn for a split.
- **FR-015**: Coris MUST NOT merge, commit, push or delete anything because parts are done.

**Control**

- **FR-016**: The user MUST be able to stop all parts with one action, from the lead's chat and from Sessions. After it nothing of the split starts by itself.
- **FR-017**: A split MUST be saved with its lead and shown again after a restart, without starting a turn or sending results.
- **FR-018**: Prompts and results MUST NOT be in a log or a notification.

**All of it**

- **FR-019**: The rules for who may propose, the limits, the states and when results go MUST live in core crates and be tested without a window (constitution I, II). Types of the protocol for tools MUST stay in the crate that wraps it (constitution V).
- **FR-020**: Tests MUST prove that nothing starts before the approval, in every mode; that the prompt sent is the one shown; that a part cannot split; that a lead cannot answer a part's permission; that results go once; and that nothing starts after "Stop All Parts" or a restart.
- **FR-021**: Window tests MUST cover the card with an edited, a changed and a removed part, Deny, the group in Sessions, both actions over the message box, and the results message idle and busy.
- **FR-022**: Everything MUST work by keyboard and give names to screen readers. The card MUST NOT take the keys from the message box, and Enter MUST decide nothing in the first 500 ms (`013` FR-011a).
- **FR-023**: The same change MUST update `015` (action, modes), `027` (FR-018), `065` (archiving several), `066` (groups), `089` (its table of what is left out), `docs/ARCHITECTURE.md`, and the site's pages on chat, permissions and privacy.

### Commands

| Command | Key | Where |
|---|---|---|
| Send Results Now | none | Over the lead's message box, the lead's "⋯" menu, the palette |
| Stop All Parts | none | The same |
| Archive Parts… | none | The lead's "⋯" menu, the palette |

### Key Entities

- **Split**: the lead, the turn it was proposed in, the reason, the commit the parts start from, the parts in order, and its state: proposed, denied, expired, running, stopped, results sent.
- **Part**: title, prompt as approved, agent, mode, branch, its session, and its state: starting, setting up, working, needs the user, done, failed, stopped.
- **Results**: for each part the outcome, branch, size of the change, uncommitted files and last answer; the files that several parts changed; when it was sent, and whether by itself or by the user.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: From the card on screen, three parts run after one press, without another question from Coris about starting them, unless the worktree setup needs its own approval.
- **SC-003**: In 100% of test runs, in every mode, no session starts that the user did not approve.
- **SC-004**: The user copies no text between the sessions from the proposal to the results.
- **SC-005**: One split runs with a Claude Code lead and a Codex part, and the lead names the right branch of each part afterwards.
- **SC-006**: "Stop All Parts" ends every turn of four parts within 5 seconds, and no change in a worktree is lost.

## Assumptions

- The tools of `089` can carry this one, and a call can wait for the user with Claude Code. *Tried with Codex on 2026-12-26*, over the same way Coris gives its tools: it gives up after 300 seconds, with adapter 2.14.1 and 2.18.0 alike, and the notification that keeps Claude Code waiting does not change that. With 2.18.0 Coris can give its own server a longer limit; with one hour set, an answer after 420 seconds arrived. 2.14.1, the pinned version, drops that setting by its code (read, not tried). So Codex can lead with a newer adapter; with an older one the card expires after five minutes, as the edge case says.
- The lead writes better prompts when the tool tells it what a part does not know: the lead's conversation, its uncommitted changes, and that a part should commit its work. That is the tool's description, not text that Coris adds to a prompt.
- Branches of the parts are in the same repository, so the lead can read committed work without access to the other worktrees. Reading a worktree itself asks as any path outside its folder.
- Coris does not guess what a split will cost. The card names the number of sessions and their agents; use is shown as for every session.
- User Stories 1 to 3 ship together; 4 can follow.
