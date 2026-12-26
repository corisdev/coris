# Feature Specification: Pull request status

**Feature Branch**: `feat/074-pull-request-status` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: "Follow the pull request of a session: checks and reviews, and hand them to the agent." Covers: the pull request of a session's branch in the header and the sidebar, its checks and reviews, putting a failed check or chosen comments in the message box, letting the agent fix failing checks, and what follows a merge. Extended on 2026-12-25: "Merge when ready", GitHub's own auto-merge switched on from the pull request's popover.

**Design reference**: `shoaldev/shoal-design` @ `94ba595`, folder `coris/` (cards 7 to 15 came with `3b9ea33`; cards 3 to 6 are as in `b882446`)

**Screens**: `screens/PullRequest.dc.html` (cards 1 to 15)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-22

- Q: How does Coris read a pull request without holding a login (constitution IV)? → A: Through `gh`, GitHub's own command line tool, with the login the user gave it. It is optional: without it everything else works as before. `031-agent-drafts` turned `gh` down for *creating* pull requests because the browser does that without any tool; for reading checks and comments there is no such way. (Confirmed by the user 2026-12-22.)
- Q: Does Coris change anything on GitHub? → A: No. It only reads. (Changed on 2026-12-25, see below.)

### Session 2026-12-25

- Q: May Coris merge? → A: Only through "Merge when ready", which the user turns on for one pull request after a question. The user asked for it. Everything else of FR-002 stays: Coris does not approve, answer, resolve, close or run a check again.
- Q: Who merges, Coris or GitHub? → A: GitHub, with its own auto-merge. It knows the rules of the repository and goes on while Coris is closed. Coris keeps no list of merges to do.
- Q: What if the pull request becomes ready between the question and the press? → A: Then turning it on would merge at once, which the question did not say. Coris must not let that happen: it asks again, with "now" (User Story 7, scenario 4). (Choice of this spec)
- Q: What does "Merge Now" merge? → A: The commit the dialog was drawn for. If another was pushed meanwhile, nothing is merged and Coris asks again. (Choice of this spec)

### Planning 2026-12-26

- Q: Which hosts are GitHub? → A: `github.com` and `*.ghe.com`. GitHub Enterprise Server and names that only the SSH configuration knows show nothing (research R3).
- Q: Does a try of "Fix failing checks" ask for the push? → A: Yes. Its message ends with "Commit the fix and push it to <branch>.", else it would end without a new commit. The mode and the rules of `015` still decide on the push.
- Q: What if an administrator could merge past the rules? → A: GitHub does not ask then. Coris reads the state right before and sends nothing unless GitHub reports it as ready (research R7).

## Relation to other specs

- `014-settings-general`: a new event "Pull request needs you" under notifications.
- `026-settings-git`: a new switch "Show status from GitHub" under Pull request creation, on by default, user only.
- `027-agent-sessions`: the chip in the session header and the sidebar row. FR-018 (no agent use on Coris's own behalf) holds with one exception the user switches on per pull request: User Story 5.
- `028-chat-details`: attachments in the message box, and the queue.
- `031-agent-drafts`: creates pull requests in the browser, as before.
- `064-checkpoints-fork`, `065-worktree-setup-run`: worktrees; Archive after a merge (`065` User Story 3).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Know how the pull request stands (Priority: P1)

The developer opened a pull request from a session's branch and works on something else. A look at the session tells them that a check failed.

**Why this priority**: it replaces the most frequent trip to the browser; everything else starts here.

**Independent Test**: with a stand-in for `gh` that reports one failed and seven passed checks, the chip shows "#128" with the failed mark, and the popover lists the failed check first.

**Acceptance Scenarios**:

1. **Given** a session whose branch has a pull request on GitHub, whoever opened it, **When** Coris has read it, **Then** the session header shows a chip with the pull request's icon and number, and one mark: the first that applies of failed, conflicts, changes requested or open comments, checks running, passed. A draft, merged or closed one shows its own icon. While "Merge when ready" is on, a second mark (`git-merge`, `primary`) stands beside it.
2. **Given** a branch without a pull request, **When** the header renders, **Then** there is no chip and no hint of one.
3. **Given** the chip, **When** pressed, **Then** a popover shows the number, "<head> into <base>", title, files and lines, how long it has been open, the checks, the review, when it was read, "Check now" and "Open on GitHub".
4. **Given** the checks, **When** listed, **Then** failed ones come first with how long they ran, then running ones, then one line "<n> passed" that opens; skipped ones are counted in that line.
5. **Given** the sidebar, **When** a row's session has a pull request, **Then** the row shows the same chip where it has room; the session's own state comes first.
6. **Given** checks run and a Coris window is in use, **When** time passes, **Then** the state is read again every 30 seconds; otherwise every 5 minutes; after a push from Coris or the agent, within 30 seconds.
7. **Given** a branch with several pull requests, **When** the chip renders, **Then** it is the open one, the newest when there are several, else the newest of the others.

---

### User Story 2 - Hand a failed check to the agent (Priority: P1)

The test on Linux failed. The developer presses "Add to message", sees the log's end in the message box, and presses Enter.

**Why this priority**: it saves the copying of logs, which is the actual work today.

**Independent Test**: press "Add to message" on a failed check: the message box holds the sentence and an attachment with the log's end; the fake agent has received nothing until Enter.

**Acceptance Scenarios**:

1. **Given** a failed check, **When** the user presses "Add to message", **Then** the message box gets "The check “<name>” of #<n> failed. Find out why and fix it." and an attachment with the last 200 lines of the failed step's log; nothing is sent.
2. **Given** a draft in the message box, **When** this is added, **Then** the draft stays and the text follows it on a new line.
3. **Given** the attachment, **When** clicked, **Then** the exact text that will be sent is shown; × removes it.
4. **Given** a log that cannot be read, or a check that is not from GitHub Actions, **When** added, **Then** the message holds the check's name, its summary if there is one, and its link.
5. **Given** the agent works, **When** the user sends the message, **Then** it is queued as any other.

---

### User Story 3 - Hand review comments to the agent (Priority: P2)

A reviewer left three comments. The developer picks two and sends them to the agent.

**Why this priority**: as useful as checks, but the words come from other people, so choosing takes a moment.

**Independent Test**: open the comments, tick two of three, press "Add 2 to message": the message box holds those two with file, line and author, and not the third.

**Acceptance Scenarios**:

1. **Given** open comments, **When** the user presses Show, **Then** they are listed with author, file and line, and text, in the order of the files; none is ticked. Resolved ones are left out.
2. **Given** ticked comments, **When** the user presses "Add <n> to message", **Then** the message box gets them as quotes with author, file and line, and nothing is sent.
3. **Given** the list, **When** it renders, **Then** a line says that these are other people's words, to be read before sending.
4. **Given** the file and line, **When** clicked, **Then** the file opens there in the session's working copy, or says that the line is no longer there.
5. **Given** a thread with replies, **When** listed, **Then** it is one entry with its replies.
6. **Given** comments on the pull request as a whole, **When** listed, **Then** they are under "General", from people only; those of bots are folded.

---

### User Story 4 - Be told, and finish (Priority: P2)

While the developer writes in another app, Coris tells them that a check failed. Two days later the pull request is merged and Coris offers to tidy up.

**Why this priority**: without it the user has to look by themselves; the chip still answers when they do.

**Independent Test**: let the stand-in go from running to failed while Coris is in the background: one notification; let it go to merged: the session offers Archive and nothing is removed.

**Acceptance Scenarios**:

1. **Given** Coris is in the background, **When** all checks have ended and one failed, or a reviewer requests changes, **Then** one system notification names the session and the number, with "A check failed" or "Changes requested"; a click opens the session. The same goes for "Merged into <base>" and for GitHub turning "Merge when ready" off (Planning, 2026-12-26). Its row under Settings › General › Notifications is "Pull request needs you", by default when Coris is in the background.
2. **Given** the same state is read again, **When** nothing changed, **Then** there is no further notification; a new commit starts anew.
3. **Given** Coris starts, **When** it finds a state that was there before, **Then** it does not notify.
4. **Given** the pull request is merged, **When** Coris reads it, **Then** the session shows "#<n> was merged into <base>" with "Archive…", which opens `065`'s dialog with "Merged in #<n>". This holds also when the commits were squashed and the branch itself is not in the base.
5. **Given** commits on the branch that the merged pull request did not have, **When** the dialog opens, **Then** it treats the branch as not merged and says how many commits there are.
6. **Given** any merge or close, **When** it is read, **Then** Coris removes, archives and ends nothing by itself.

---

### User Story 5 - Let the agent keep fixing (Priority: P3)

The checks take 20 minutes. The developer switches on "Fix failing checks" for this pull request and goes to lunch.

**Why this priority**: strong, but it spends the user's plan while they are away; the stories before it work without it.

**Independent Test**: switch it on and let the stand-in fail three times with different errors: three messages are sent, each after the agent is idle and all checks have ended; a fourth is not.

**Acceptance Scenarios**:

1. **Given** an open pull request, **When** its popover renders, **Then** at its foot is a switch "Fix failing checks", off for every new pull request, with "Each try uses your plan".
2. **Given** it is on, **When** all checks of the newest commit have ended and at least one failed, **Then** Coris sends the message of User Story 2 for the failed checks, in one message that also asks to commit and push (Planning, 2026-12-26), visible in the chat and marked "Sent by Fix failing checks".
3. **Given** the agent works, a request waits for the user, messages are queued, or the message box has a draft, **When** a try is due, **Then** it waits, and is dropped if the checks have changed meanwhile.
4. **Given** 3 tries were made, or the same checks fail with the same error after a try, or the agent ended a try without a new commit on the pull request, **When** the next would be due, **Then** it switches off, says why in the chat, and the session counts in "N need you".
5. **Given** the user stops the turn of a try, **When** it ends, **Then** the switch goes off.
6. **Given** the pull request is merged or closed, or its branch no longer is the session's, **When** this is read, **Then** the switch goes off.
7. **Given** Coris was closed, **When** it starts, **Then** the switch is off.
8. **Given** a try runs, **When** the agent wants to edit, run a command or push, **Then** the rules of `015` and the session's mode apply as in any turn; the switch allows nothing.

---

### User Story 6 - Set it up, or leave it (Priority: P2)

The developer has no `gh`. Coris says once what it would be good for, and otherwise stays quiet.

**Why this priority**: most new users meet this state first.

**Independent Test**: without `gh`, open a session whose branch is on GitHub: the hint shows; close it: it does not come back, also after a restart.

**Acceptance Scenarios**:

1. **Given** a branch pushed to GitHub and no `gh`, **When** the session renders, **Then** a hint "See checks and reviews here" offers "How" and ×; × ends it for good on this computer.
2. **Given** `gh` without a login for that host, **When** the popover or the hint renders, **Then** it says so and offers "Open terminal", which opens a terminal with `gh auth login` typed and not run.
3. **Given** "Show status from GitHub" is switched off, **When** a session renders, **Then** there is no chip and no hint, and Coris does not run `gh`.
4. **Given** no network, or GitHub refuses because of too many requests, **When** a read fails, **Then** the chip stays with its last state in grey, its tooltip says when it was read, and the next read waits longer each time, up to 30 minutes, or as long as GitHub asks.
5. **Given** a remote on GitLab or another host that is not `github.com` or `*.ghe.com`, **When** the session renders, **Then** nothing of this shows.

### User Story 7 - Merge when ready (Priority: P2)

The review is done and two checks still run. The developer turns on "Merge when ready", closes the laptop, and GitHub merges the pull request when the checks pass.

**Why this priority**: it ends the waiting for the last check. It changes something on GitHub, so it comes after everything that only reads.

**Independent Test**: with the stand-in for `gh`, turn the switch on for a pull request that waits for two checks: the dialog names both, Cancel changes nothing, "Merge When Ready" makes one request, and the switch shows "On" only after the stand-in reports it.

**Acceptance Scenarios**:

1. **Given** an open pull request, **When** its popover renders, **Then** "Merge when ready" stands under "Fix failing checks", off for every new pull request, with "Off · GitHub merges it once checks and review pass".
2. **Given** the switch is off, **When** the user turns it on, **Then** a dialog asks "Merge #<n> once it is ready?" with the title, both branches, the merge method, what GitHub still waits for, and that what is pushed until then goes in too. Cancel has the focus, and nothing has changed on GitHub yet.
3. **Given** the methods, **When** the dialog renders, **Then** only those the repository allows are offered, and one alone is a line of text. With a merge queue on the base branch the queue chooses, and the text says "GitHub adds it to the merge queue". Once it is in the queue, a line says so in place of the switch (Planning, 2026-12-26).
4. **Given** "Merge When Ready" pressed, **When** Coris reads the state again and it has changed, **Then** the dialog shows the new state and asks again. A pull request that is ready by then is never merged by this button.
5. **Given** the request was sent, **When** GitHub has not answered, **Then** the row reads "Turning on…"; **When** GitHub reports it, **Then** "On · <method> · waits for …". On a failure it is off again, with the reason and "Try again".
6. **Given** a pull request for which GitHub waits for nothing, **When** the popover renders, **Then** a button "Merge Now…" stands in place of the switch. Its dialog says "Merge #<n> into <base> now?" and that this cannot be undone here.
7. **Given** the base branch requires no checks and one runs or has failed, **When** that dialog opens, **Then** it names the check and says that GitHub does not wait for it.
8. **Given** the switch is on, **When** a check fails, the branch conflicts, or changes are requested, **Then** it stays on, and the line says what holds the merge, with "Add to message", "Open Merge Editor" or "Show". "Open Merge Editor" asks first, then merges the base into the branch in the session's working copy and leaves the conflicts there (Planning, 2026-12-26).
9. **Given** the switch is on, **When** the user turns it off, **Then** it goes off without a question.
10. **Given** someone turned it on or off on GitHub, **When** this is read, **Then** the switch follows and names who. When GitHub itself turned it off, Coris says why as far as GitHub tells, does not turn it on again, and the session counts in "need you".
11. **Given** it is not possible, **When** the popover renders, **Then** the switch is dimmed, can be reached with Tab, and gives the reason: auto-merge is off in the repository, no write access, a draft, `gh` not signed in, or offline with the time of the last read.
12. **Given** GitHub merged, also while Coris was closed, **When** this is read, **Then** the chat has "GitHub merged #<n> into <base>" with the time, and User Story 4 follows. Commits that are only on this computer or were pushed after the merge are counted and named.
13. **Given** the pull request was closed and is opened again, **When** this is read, **Then** both switches are off.

---

### User Story 8 - Both switches on (Priority: P3)

The developer lets the agent fix failing checks and GitHub merge the result.

**Why this priority**: it follows from User Stories 5 and 7, but the user must know that a fix can then be merged unseen.

**Independent Test**: turn on one switch, then the other, in both orders: each time the second asks, and Cancel leaves it off.

**Acceptance Scenarios**:

1. **Given** one switch is on, **When** the user turns on the other, **Then** Coris says "The agent's fix can then be merged into <base> without you looking at it." and turns it on only after "Turn On" (in the dialog of User Story 7 the sentence is part of the question).
2. **Given** both are on, **When** the popover renders, **Then** a yellow line says so for as long as it is true.
3. **Given** a try of User Story 5 pushed a fix, **When** the required checks pass and no review is missing, **Then** GitHub merges, and the chat shows failed, edited and pushed, checks, and merged in that order.
4. **Given** the tries of User Story 5 are used up, **When** a required check still fails, **Then** nothing is merged and the session counts in "need you" once.
5. **Given** Coris was closed with both on, **When** it starts, **Then** "Fix failing checks" is off (User Story 5, scenario 7), and "Merge when ready" is as GitHub reports it.

### Edge Cases

- The pull request comes from a fork, or goes to another repository: it is found by its head repository and branch.
- The session works in the folder itself, not a worktree: the branch is the one checked out; switching it changes the chip.
- Two sessions on one branch: both show the chip; "Fix failing checks" can be on in one only.
- A detached HEAD, or a branch never pushed: no chip, and `gh` is not run.
- A check that starts again: it is running again; the old failure is not sent.
- A required check that never starts: listed as "Waiting"; "all checks have ended" is then not reached.
- Hundreds of checks: the list scrolls; the counts are of all.
- A log with colors and time stamps: they are left out of the message.
- A log that holds what looks like a secret: GitHub hides the secrets it knows; Coris adds no filter and shows what will be sent (User Story 2, scenario 3). With User Story 5 it is sent unseen, and the switch's tooltip says so.
- Comments or titles with Markdown, HTML or pictures: shown as text and links; no picture is loaded.
- `gh` hangs: it is ended after 20 seconds and counts as a failed read.
- Several windows: one read serves them all. A dialog for a merge is open in one of them only.
- "Merge when ready" is on and the session is archived or closed: it stays on, since it is GitHub's. The archive dialog says so.
- A pull request from a fork, or whose head is not this session's branch: "Merge when ready" follows the rights of the user on the base repository.
- The agent runs `gh pr merge` as a command: a command as any other, decided by the mode and the rules of `015`. The switch shows what GitHub reports afterwards.
- GitHub accepted the request, but the answer was lost: the next read decides what the switch shows; Coris does not send the request again.
- A required check that never starts: the merge waits, and the line names it.

## Requirements *(mandatory)*

### Functional Requirements

**Reading**

- **FR-001**: Coris MUST read pull requests only through `gh`. It MUST NOT ask for, read, store, log or send a token, and MUST NOT run `gh` commands that print one (constitution IV).
- **FR-002**: Coris MUST only read, with one exception: turning GitHub's auto-merge on or off, and merging a pull request that is ready, as in User Story 7. It MUST NOT create, approve, answer, resolve, close or run anything on GitHub, MUST NOT merge past a rule of the repository with an administrator's rights, and MUST have no code path to do so.
- **FR-003**: `gh` MUST be run outside the user's folders and be told the repository, so that nothing in a folder can change what it does (constitution III); never through a shell; with its prompts, pager and update notice off.
- **FR-004**: Reads MUST be made only for sessions listed under an open folder that is trusted, not in Done, whose branch is on GitHub; one at a time per host (Planning, 2026-12-26), joined where one request can answer several.
- **FR-005**: Reading MUST NOT use an agent or the user's plan.
- **FR-006**: What was read MUST be kept in memory; only the number, the last state and whether it was notified are saved with the session, and the lines of the chat with the chat (Planning, 2026-12-26).

**Handing over**

- **FR-007**: "Add to message" MUST only change the message box. The message goes to the agent when the user sends it.
- **FR-008**: What is added MUST hold only what the user can see there: for checks the name, the log's end and the link; for comments the ticked ones.
- **FR-009**: Text from GitHub MUST be marked as quoted in the message, with its source, and MUST be treated as text from outside: nothing in it runs, answers a request or changes a setting.

**Fix failing checks**

- **FR-010**: It MUST be off until the user switches it on for that pull request in that session, and MUST end as User Story 5 says. No setting, workspace file or agent may switch it on.
- **FR-011**: It MUST NOT send review comments, titles, descriptions or any other text written by people on GitHub, and MUST NOT run for a pull request whose head is not the session's own branch.
- **FR-012**: Its rules (when due, when waiting, when over) MUST be decided in a core crate. Tests: a table of states and what happens.

**Merge when ready**

- **FR-016**: Only a press of the user in the dialog of User Story 7 MUST turn it on or merge. No setting, workspace file, agent, tool, text from GitHub or start of Coris may do so or answer the dialog.
- **FR-017**: Turning it on MUST NOT merge at once. If the pull request is ready by then, Coris MUST ask again with "now".
- **FR-018**: "Merge Now" MUST merge only the commit the dialog was shown for.
- **FR-019**: The switch MUST show what GitHub reports, not what Coris asked for. Coris MUST NOT repeat a request by itself, and MUST NOT turn it on again after it went off.
- **FR-020**: The method, what GitHub waits for and why it is not possible MUST come from GitHub. Coris MUST NOT change a setting of the repository, and MUST NOT delete a branch with the merge.
- **FR-021**: What the switch shows, when the button takes its place, and when to ask again MUST be decided in a core crate. Tests: a table of states; that Cancel makes no request; that a pull request that became ready is not merged by "Merge When Ready"; that a moved head is not merged. Window tests: both dialogs by keyboard, with the focus on Cancel.

**General**

- **FR-013**: Without `gh`, without a login, without a network, and on other hosts, everything else MUST work as before, and no error dialog may open.
- **FR-014**: The logic MUST be outside the view (constitution I), tested with a stand-in for `gh` and no network (constitution II). Types of `gh`'s answers MUST NOT leave the crate that runs it (constitution V).
- **FR-015**: `docs/ARCHITECTURE.md` MUST name `gh` as an optional external tool, what it is run for and when.

### Key Entities

- **Pull request**: repository, number, title, head (repository, branch, commit), base, state (open, draft, merged, closed), whether it conflicts, review state, when it was read.
- **Check**: name, state (waiting, running, passed, failed, skipped), start, end, link, where its log is.
- **Review thread**: author, file and line or general, text, replies, whether it is resolved.
- **Merge when ready**: on or off, who turned it on, the method, what it waits for, whether it is possible and why not. Held by GitHub; Coris keeps what it read last.
- **Fixing**: the session, the pull request, on or off, tries, the errors seen, why it ended.

## Deviations

| Where | The design | This spec | Why |
|---|---|---|---|
| Card 5 | Stops after 3 tries, the same failure twice, or a stopped turn | Also when a try brings no new commit, when Coris was closed, and when the branch changes | Each would let it go on without effect or unseen. |
| Card 6, notifications | Not in Settings | A row "Pull request needs you" | Every notification of `014` has its row. |
| Card 8 | Asks again if the state has changed | The same, and never merges at once from this button | GitHub merges at once when nothing is left to wait for; the question said it would wait. |
| Card 9 | "Merge Now" | Only the commit that was shown | A push in between would be merged unseen. |
| Card 12 | The second switch asks in a small dialog | When the second is "Merge when ready", the sentence is in its own dialog | Two questions for one press. |
| Card 10 | "Open Merge Editor" | Asks before it merges the base into the branch | The merge changes the working copy. |
| `SettingsGit.dc.html` | No switch | "Show status from GitHub" | The user must be able to keep Coris from asking GitHub. |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With a window in use, a failed check shows within 45 seconds of its end on GitHub.
- **SC-002**: From seeing the failed mark to the message being sent takes under 10 seconds and no browser.
- **SC-003**: With 10 sessions with pull requests open for 8 hours, Coris uses less than a tenth of the requests GitHub allows the user per hour.
- **SC-004**: In every scenario above, nothing on GitHub changes and no message is sent that the user did not send, press or switch on. In 100% of test runs a pull request is merged only after a dialog that said so.
- **SC-005**: Without `gh`, Coris starts no process and makes no request for this feature beyond looking for `gh`.

## Assumptions

- Tried on 2026-12-26 with `gh` 2.108.0 (research R1, R4): one request gives checks, reviews, open threads and the rules of the base; ten sessions need about a twentieth of the hourly limit. Any `gh` of the last years does.
- Logs can be read only for checks of GitHub Actions; other services give a link.
- The agent pushes by itself where the mode or the user allows it. Coris does not push for it in this version.
- A log can hold text that others control, for example from a dependency or a test. FR-011 keeps people's comments out, and the permission rules are what stops the rest; this is why User Story 5 is off by default and limited.
- GitLab has a tool of the same kind and can follow later; the words "pull request" and the parts of the interface are chosen so that it fits.
- `gh`'s own command to turn auto-merge on merges at once when nothing is left to wait for, so Coris sends GitHub's request for it instead, which is refused then (research R6). Whether the repository allows it, and what is missing, is reported also to someone who can only read (R8). The requests that change something were not tried yet: quickstart, by hand.
- When auto-merge goes off, GitHub names the person, or a reason of its own; Coris shows that reason as it comes (R9).
- The merge is made with the user's login in `gh`, so GitHub names the user as the one who merged.
- User Stories 7 and 8 can ship after 1 to 6.
- Out of scope: approving, answering comments, running checks again, a list of all pull requests, and reviewing other people's pull requests.
