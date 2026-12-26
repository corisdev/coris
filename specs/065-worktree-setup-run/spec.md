# Feature Specification: Worktree setup, Run and archive after merge

**Feature Branch**: `feat/065-worktree-setup-run` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: cards 7–9 of the design's “Checkpoints, forks and worktrees” board (2026-12-21). A folder's `.coris/worktree.toml` says which ignored files to copy into a new worktree and which commands to run once before the agent's first turn (`[setup]`), and which commands run the project (`[run]`). Run in the session header starts one of them in that worktree with its own `$PORT`; a chip shows it running and opens it in the browser. After the session's branch is merged, the session offers Archive: remove the worktree, optionally delete the branch, stop what runs. Split from `064-checkpoints-fork`; `066-parallel-attempts` builds on it.

**Design reference**: `shoaldev/shoal-design` @ `3f880c2` (content from `cae9856`). Screens: `Checkpoints.dc.html` cards 7 “Set up each new worktree”, 8 “Run and preview a worktree”, 9 “Finish: merge, then archive”; `Main.dc.html` (also `Tasks.dc.html`, `Timeline.dc.html`): Run in the session header, “● api :8081 · Stop” while running. Changelog entry “Checkpoints, forks and worktrees” (2026-12-21).

**Depends on**: `027-agent-sessions` (worktree sessions, Done group), `014-settings-general` (worktree location, remove worktree after merge), `020-terminal` (terminal tabs), `064-checkpoints-fork` (forks create worktrees too).

## Clarifications

### Session 2026-12-22

- Q: `.coris/worktree.toml` comes from the repository, and running its commands executes repository code. When may Coris run them? → A: Only in a trusted folder (constitution III), and only after the user approved the file's commands: the first time, and again whenever they change. Copying files runs nothing, but only paths inside the folder are copied.
- Q: Does Run work outside a worktree session? → A: Yes. The session in the folder itself runs in the main checkout; `$PORT` is per working copy, so the main checkout and each worktree get their own (card 8's list shows `main` too).
- Q: Is Archive new, or `028`'s “Archive session”? → A: For a worktree session it now opens the archive dialog (card 9), which ends by marking the session done (`027` Done group) after cleaning up; for a session in the folder itself it stays as `028` says. The automatic removal of `014` (“Remove worktree after merge”) is unchanged.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A new worktree is ready to work in (Priority: P1)

The user starts a session on a new worktree in a project that needs `.env` files and installed dependencies. Coris copies the ignored files and runs the install before the agent's first turn, so the agent does not fail on missing setup.

**Why this priority**: Without it every worktree session starts broken in most real projects, which is what makes worktrees painful today.

**Independent Test**: In a trusted folder with a `.coris/worktree.toml` that copies `.env` and runs a command writing a marker file, start a worktree session with a first message: `.env` and the marker exist in the worktree before the fake agent receives the message; the session shows both steps done.

**Acceptance Scenarios**:

1. **Given** a folder with `.coris/worktree.toml` and a `[setup]` table (`copy` = list of paths, `run` = list of commands), **When** a worktree is created for a session or a fork, **Then** Coris copies each listed path from the main checkout into the same place in the worktree, then runs each command in order in the worktree, before the agent's first turn.
2. **Given** setup running, **When** the session renders, **Then** it shows “Setting up the worktree” with “step <i> of <n> · <elapsed>”, a line per step (“✓ copied .env, web/.env.local”, “› pnpm install --frozen-lockfile” for the one running), and the command's output can be opened. The first message waits and is sent when setup ends.
3. **Given** a step that fails (non-zero exit, missing path), **When** it fails, **Then** setup stops there with the step's log and Retry and Skip: Retry runs that step again, Skip goes on without it (and sends the waiting message when the rest is done).
4. **Given** no `.coris/worktree.toml`, or one without `[setup]`, **When** a worktree is created, **Then** nothing is copied or run.
5. **Given** a folder not trusted, **When** a worktree is created, **Then** files are copied but no command runs; the session says the commands were skipped because the folder is not trusted, with a way to trust it.
6. **Given** a trusted folder whose `[setup].run` or `[run]` commands Coris has not seen before, or that changed, **When** they would run, **Then** Coris shows them and asks once (“Run these commands from .coris/worktree.toml?”, Run / Skip); the answer is kept until they change.
7. **Given** a `copy` path outside the folder (absolute, `..`, or a link leading outside), **When** setup runs, **Then** it is refused and named in the step's log.

---

### User Story 2 - Run and preview a worktree (Priority: P2)

The user runs the app the agent changed, from the session, without colliding with another worktree that runs the same app.

**Why this priority**: Checking the agent's work by running it is the next step after setup; less common than setup itself.

**Independent Test**: With `[run] api = "… --port $PORT"`, press Run in the session header and pick `api`: a “Run” terminal tab runs the command in the worktree with `PORT` set; the header shows “● api :8081 · Stop”; a second worktree's Run of `api` gets a different port; Stop ends the process.

**Acceptance Scenarios**:

1. **Given** a session whose folder has `[run]` commands, **When** the session header renders, **Then** it has a Run button after the chips (22 high, padding 0 8, radius 5, 12, 1 px `#3e4452`, `#d7dae0`, a `run-all` icon and “Run”). Without `[run]` commands it is not shown.
2. **Given** Run, **When** pressed, **Then** a menu lists the commands (“api · cargo run -p api”, “web · pnpm --dir web dev”), then “Edit run commands…”, which opens `.coris/worktree.toml` in the editor; with one command, Run starts it directly and the menu opens on its chevron.
3. **Given** a command picked, **When** it starts, **Then** it runs in the session's working copy in a terminal tab named “Run” (one tab per running command, `020-terminal`), with `PORT` set to the port Coris gave that working copy for that command.
4. **Given** a command running, **When** the header renders, **Then** Run becomes the chip of `088` User Story 1: “<name> · starting…” and Stop until its port takes a connection, then “● <name> :<port>”, “Check in Browser” and Stop (green dot 7 `#98c379`, text `#98c379`, border `#4d6b3c`), or the port and “▾” when the header has no room; clicking the name and port opens `http://localhost:<port>` in the browser; Stop ends the command. (Until `088` the chip was “● <name> :<port> · Stop”.)
5. **Given** the Run menu, **When** commands run in other working copies of the folder, **Then** it lists them too, one row each: branch, command, port (“main web :5173”, “agent/cart-test web :5174”, “agent/refund api :8081”).
6. **Given** ports, **When** Coris picks one, **Then** it is free at that moment, differs from every port it gave to other running commands, and stays the same for that working copy and command until the session ends.
7. **Given** a session closed, ended or archived, **When** it closes, **Then** its running commands are stopped. Quitting Coris stops them all.
8. **Given** a command that exits by itself, **When** it exits, **Then** the chip goes back to Run and the terminal tab keeps the output with its exit code.

---

### User Story 3 - Archive after merge (Priority: P2)

When the session's branch has been merged, the user cleans up in one step: the worktree goes, the branch can go, what runs stops, and the transcript stays under Done.

**Why this priority**: Worktrees and branches pile up otherwise; it closes the loop of a session.

**Independent Test**: Merge a session's branch into `main`, then press Archive: the dialog says it was merged, Archive removes the worktree and the branch and stops the running command; the session is in Done with its transcript; Reopen recreates the worktree from the branch if the branch is kept.

**Acceptance Scenarios**:

1. **Given** a worktree session whose branch is merged into its base (from Source Control, the Git Graph or a pull request, seen when Coris reads the branches), **When** the session renders, **Then** its header offers Archive. A pull request that GitHub says is merged counts too, also after a squash, and its bar over the message box offers it (`074` User Story 4).
2. **Given** Archive, **When** chosen (from the header or the “⋯” menu), **Then** a dialog opens like `064`'s (460 wide): title “Archive “<title>”?”, the line “<branch> was merged into <base> <time> ago.” (branch and base in the code font), then ticks: “Remove the worktree” (“<path> · <size>”), “Delete the branch” (“Merged, so nothing is lost”), and “Stop <name> :<port>” for each running command; Cancel and Archive.
3. **Given** a branch not merged, **When** Archive is chosen, **Then** the dialog says so first (“<branch> is not merged into <base>.”), “Delete the branch” is not offered, and the branch is kept.
4. **Given** a worktree with uncommitted changes, **When** the dialog renders, **Then** “Remove the worktree” is unticked and says how many files would be lost; ticking it removes them.
5. **Given** Archive pressed, **When** it runs, **Then** the ticked steps happen (stop commands, remove the worktree, delete the branch with the git CLI), the session is marked done (`027` Done group) with its transcript, and a step that fails is reported without undoing the others.
6. **Given** an archived session whose branch still exists, **When** the user picks Reopen, **Then** the worktree is created again from the branch (and set up, US1) and the session can continue.
7. **Given** archiving, **When** it runs, **Then** the transcript is never deleted, and the checkpoints (`064`) of a branch that still exists are kept.

---

### Edge Cases

- A `worktree.toml` that does not parse: setup and Run report the error with its line, nothing runs; sessions still start.
- A copied path missing in the main checkout: that step fails with Retry / Skip (US1.3).
- A setup command that waits for input: its output is shown; Coris gives it no input; the user can stop it, which fails the step.
- The user sends while setup failed and waits on Retry / Skip: the message stays queued.
- A port Coris picked taken by another program before the command binds it: the command fails as it would in a terminal; the next Run picks another port.
- Two sessions share one working copy: they share its port and its running commands.
- `$PORT` used outside `[run]` (in `[setup]`): not set; setup commands get no port.
- On Windows (not a target today), commands run through the platform's shell; nothing assumes `sh`.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: When a worktree is created for a session or a fork, Coris MUST copy the `[setup].copy` paths from the main checkout and then run the `[setup].run` commands in order in the worktree, before the agent's first turn.
- **FR-002**: Commands from `.coris/worktree.toml` MUST run only in a trusted folder and only after the user approved that exact list of commands; a changed list MUST be asked again. Copy paths MUST stay inside the folder.
- **FR-003**: Setup MUST show its steps and progress in the session, stop on a failure with the log, and offer Retry and Skip; the first message MUST wait for setup.
- **FR-004**: Run MUST start a `[run]` command in the session's working copy in a terminal tab, with `PORT` set to a port unique to that working copy and command among Coris's running commands.
- **FR-005**: While a command runs, the session header MUST show its name, its port once it listens, and Stop, as `088` User Story 1 draws them; the name and port MUST open the local address in the browser; Stop MUST end it.
- **FR-006**: Closing, ending or archiving a session and quitting Coris MUST stop its running commands.
- **FR-007**: A worktree session whose branch is merged into its base MUST offer Archive; Archive MUST offer removing the worktree, deleting the branch (merged only) and stopping running commands, then mark the session done.
- **FR-008**: Archive MUST NOT delete the transcript, MUST NOT delete an unmerged branch, and MUST NOT remove uncommitted changes unless the user ticked it.
- **FR-009**: Reopen of an archived session MUST recreate its worktree from its branch when the branch exists.
- **FR-011**: When an agent asks to archive a session (`089` User Story 5), its card takes the place of the archive dialog: it says what would end or be lost, offers to remove the worktree, unticked, and never deletes the branch. The user MUST press for each one; Reopen MUST work as in FR-009.
- **FR-012**: "Archive Parts…" of a split (`090`) MUST ask once for all parts, with one tick for each part's worktree and, when merged, its branch. FR-008 holds for each: a part with uncommitted files starts unticked and says how many would be lost, an unmerged branch stays. The parts are archived one after another. The setup commands of a split's parts MUST be approved once for all of them (FR-002).
- **FR-010**: The file's format (`[setup].copy`, `[setup].run`, `[run].<name>`) and the trust rule MUST be described in the user documentation.

### Key Entities

- **Worktree config**: a folder's `.coris/worktree.toml`: files to copy, setup commands, named run commands. Read from the repository; never written by Coris.
- **Command approval**: the user's yes to a folder's exact list of commands, kept with the trusted folder in Coris's database.
- **Running command**: a `[run]` command running in a working copy: name, port, terminal tab, session.
- **Archive**: marking a session done after cleaning up its worktree, branch and running commands.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In a project that needs a copied `.env` and an install, a new worktree session's first turn finds both in place, with no action from the user after the one-time approval.
- **SC-002**: Two worktrees of the same project run the same `[run]` command at the same time without a port clash.
- **SC-003**: No command from a repository runs in an untrusted folder or before the user approved it (window and core tests).
- **SC-004**: After Archive of a merged session, no worktree directory, branch (if ticked) or process of that session remains, and its transcript opens from Done.

## Assumptions

- The file lives at `.coris/worktree.toml` in the folder's main checkout; the worktree's own copy (same content when tracked) is not read separately.
- Setup and run commands run in the user's login shell environment, like terminal tabs (`020`).
- “Merged” is decided as `014` already does (branch reachable from the base when Coris reads the branches).
- Sizes in the archive dialog are measured when it opens; a very large worktree may show “measuring…” first.
