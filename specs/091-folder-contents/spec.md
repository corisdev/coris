# Feature Specification: See what a folder brings before trusting it

**Feature Branch**: `feat/091-folder-contents` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-26

**Status**: Draft

**Input**: User description: "Before the user trusts a repository, show what it brings: hooks, MCP servers, allow rules and skills; and ask again when they change"

**Design reference**: `shoaldev/shoal-design` @ `139346c` (branch `feat/clever-cerf-d9fiqc`), folder `coris/`. Different on purpose:

- The switch in Settings trusts without allowing what runs (FR-006); card 10 says it allows what the page shows.
- No "Allowed. Takes effect after a reload." (card 7): open sessions follow by themselves (FR-010).
- In Settings a restricted folder shows its counts, such as "2 hooks, 1 server" (US3.1); card 10 shows "Not reviewed" there, which is kept for trusted folders.
- MCP servers of Coris's own list and commands of `.coris/worktree.toml` are not listed: `051` and `065` ask for them. No line "Looking…": reading takes milliseconds.
- "programs and settings" instead of "programs", since unknown settings stand there too, and "rules that let agents do more" where not all of them are commands. A rule is shown as it stands in the file, such as `Bash(npm run *)`.
- Hidden characters are shown as `⟨U+200B⟩`. The length of a very long command stands in the text where it is cut.
- On the page each skill has a row of its own. "Not reviewed" reads "You have not seen this list since you trusted the folder", and a folder with nothing that runs has the state "Nothing to allow".
- After Cancel the bar stays, but the session counts in "need you" only while something of it is held back.
- The narrow window of card 12 cannot happen: a window is at least 1180 wide.

**Screens**: `screens/FolderContents.dc.html` (cards 1 to 12), `screens/SettingsPermissions.dc.html` (the end of each row in TRUSTED FOLDERS)

**Depends on**: `015-settings-permissions` (trust, FR-017, FR-018), `051-mcp-servers` (trust for each server of Coris's own list), `065-worktree-setup-run` (approval of `.coris/worktree.toml`), `085-session-options-account` (added folders).

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

Coris asks "Trust web?" and says that the agent "may run its hooks and load its skills". It does not say which, or whether there are any. The user decides without the facts. And the answer lasts: a hook that arrives a month later with a pull runs without a word.

With this feature the question names what the folder brings, and a change to what can run is a new question.

Words used here: **what runs** is anything in the folder that an agent starts by itself or that lets the agent do more without asking. **What it reads** is text for the agent: instructions, and the text of skills.

| Left out | Where it goes |
|---|---|
| Judging whether a hook or a server is harmful | Not planned. Coris shows it; the user decides |
| Allowing one hook and refusing another | A later spec, if asked for. The agent takes a folder's settings as a whole |
| What the user's own settings bring (`~/.claude`, `~/.codex`) | Not planned: that is the user's own choice |
| Language servers, tasks, formatters, `.coris/worktree.toml`, MCP servers in Coris's own list | Unchanged: `019`, `033`, `086`, `065` and `051` each ask for themselves |
| What an agent added by the user reads from a folder | Not known to Coris; it says so (FR-004) |

## Clarifications

### Session 2026-12-26

Choices made while writing this spec; each can still be changed before the plan.

- Q: Which files count? → A: Those that Claude Code and Codex document, and Coris's own `.coris/settings.json`, as a trusted folder's settings may allow more (`015` FR-014). The list is the same whichever agent the user has, since trust is given to the folder.
- Q: What brings the question again? → A: Only what runs. `CLAUDE.md`, `AGENTS.md` and the text of skills change often and run nothing; they are listed and do not ask.
- Q: And when a hook's own line stays the same but the script it starts changes? → A: That is a change too, for scripts in the folder that the line names. What such a script starts in turn is not followed, and the page says so.
- Q: What can the user do when something changed? → A: Allow it, or start the agent without anything the folder brings, as in a restricted folder. The folder stays trusted for everything else.
- Q: Does a worktree of the folder ask for itself? → A: Only where it differs. What the user allowed for the folder counts in its worktrees while it is the same.
- Q: What about folders that are trusted already? → A: Coris asks once, when an agent next starts there, and only where the folder brings something that runs. Taking it as allowed would hide what this feature is there to show.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Know what you trust (Priority: P1)

The developer clones a project and starts a session. Coris asks "Trust web?" and lists: one hook that runs at every session start, with its command, one MCP server, two commands allowed without asking, and four skills. The hook surprises them; they open the file and read it before they answer.

**Why this priority**: It is the feature: the one decision that lets a repository run code is today made blind.

**Independent Test**: Open a folder with a hook, a `.mcp.json` server, an allow rule and a skill, and start a session. The dialog names each of them with its command, no process of the folder has run, and Cancel leaves the folder restricted.

**Acceptance Scenarios**:

1. **Given** a folder that is not trusted, **When** any question about trusting it shows, whatever caused it, **Then** it lists what runs, in groups: hooks, MCP servers, other programs, allowed without asking. Each entry has its name or event, its command or address, and the agent it is for.
2. **Given** the list, **When** it is longer than the dialog holds, **Then** it shows a count for each group and the first entries, and "Show All" opens the whole on a page, where the question can be answered too.
3. **Given** an entry, **When** the user picks it, **Then** the file opens at its place in the editor as any other; nothing runs.
4. **Given** what the folder gives the agent to read, **When** the dialog shows, **Then** one line counts it: "Also gives agents 4 skills and 2 instruction files".
5. **Given** a folder that brings nothing Coris knows of, **When** the dialog shows, **Then** it says "Coris found no hooks, servers or rules for agents in this folder." It never says that the folder is safe.
6. **Given** a settings file that cannot be read, **When** the dialog shows, **Then** it names the file and says that Coris cannot tell what it brings.
7. **Given** the user trusts the folder, **When** the agent starts, **Then** what was listed is what counts as allowed. If it changed while the dialog was open, the question shows again with the new list.

---

### User Story 2 - Asked again when it changes (Priority: P1)

After a pull the project has a new hook. The developer sends the next message. Coris first asks: "web brings something new for agents", with the new hook marked. They start without it, and ask the author.

**Why this priority**: Trust given to what was there last month says nothing about today. Without this, User Story 1 protects only the first day.

**Independent Test**: Trust a folder with one hook. Change the hook's command, then send a message: no hook ran, and the question shows the old and the new command. "Start Without Them": the agent works, and neither hook runs. "Allow Changes": the new one runs.

**Acceptance Scenarios**:

1. **Given** a trusted folder in which something that runs was added or changed since the user allowed it, **When** an agent would start there or the user sends the next message, **Then** Coris asks first, and lists what is new and what changed. While Coris still has the list from before, it also shows the text before a change and what is gone.
2. **Given** that question, **When** the user picks "Allow Changes", **Then** the agent starts with them, and the message goes.
3. **Given** that question, **When** the user picks "Start Without Them", **Then** the agent starts without any settings the folder brings for it, the message goes, and the session says so in one line with "Review". It is not asked again until the folder changes again or the user picks "Review".
4. **Given** that question, **When** the user cancels, **Then** nothing is sent, and the message stays in the box.
5. **Given** something was only taken away, or only text for the agent to read changed, **When** the user sends, **Then** nothing is asked.
6. **Given** a session that works while the files change, **When** its turn ends, **Then** the question comes with the next message. The running turn is not stopped.
7. **Given** a worktree, **When** it brings the same as the folder the user allowed, **Then** nothing is asked; when it differs, the question names the worktree's branch, and the answer counts for that content, also in the folder itself.
8. **Given** a change to `.coris/settings.json` that lets agents do more, **When** it is not allowed yet, **Then** that file only tightens, as a restricted folder's does.

---

### User Story 3 - Look at it at any time (Priority: P2)

**Why this priority**: The dialog is there for a moment; the question "what does this project run?" comes later as well. Until this is built, the files can be opened by hand.

**Independent Test**: Open Settings › Permissions with a trusted and a restricted folder: each row counts what the folder brings, and opens a page with the whole list. No agent is running and none starts.

**Acceptance Scenarios**:

1. **Given** Settings › Permissions, **When** TRUSTED FOLDERS shows, **Then** each row says what the folder brings, such as "2 hooks, 1 server", or "Changed" while something is not allowed yet, and opens the page.
2. **Given** the page "What web brings", **When** it shows, **Then** it lists everything of User Story 1 with file and line, also what agents read, and says when the user allowed it.
3. **Given** something not allowed yet, **When** the page shows, **Then** it is marked, with "Allow Changes".
4. **Given** the page is open, **When** the files change, **Then** it follows.

### Edge Cases

- **A folder added to a session (`085`)**: the question about it lists what it brings, and a change in it asks as in User Story 2. One that is trusted already but not reviewed is asked about with the next message, not when it is added.
- **Settings in a parent of the folder**, as in a workspace of packages: they count when the agent reads them from there. The list gives their path. Coris follows what each agent documents.
- **A file that is a link out of the folder**: it is listed with where it leads, and counts as something that runs; its contents are not shown.
- **Very large files, thousands of entries, or deep folders**: reading stops at a limit the plan sets, and the list says that it is not whole. Such a folder counts as changed whenever Coris cannot tell.
- **Text made to deceive**: names and commands from the folder are shown as plain text, with characters that are invisible or change the reading direction made visible, and long lines cut in the middle with their length.
- **Values that may be secret**, as in `env` or headers: the name is shown, the value as `***`.
- **An agent writes such a file itself**: with its own tool, the edit asks in every mode (FR-011). However it was written, it counts only after the question before the next message.
- **A command changes a script that an allowed hook names**, and the hook runs in the same turn: the new script runs. Coris cannot prevent it; the page says so.
- **A worktree**: Claude Code also reads the `settings.local.json` of the main checkout there. It is listed with its place.
- **Skills in folders below**, which Claude Code loads once it works there: they are listed too, except in folders that git ignores; the page says so.
- **The user approves a command for good in Claude Code's own terminal**: that adds a rule to the folder's settings, so Coris asks about it. An agent could have written it as well.
- **The user changes a skill of their own (`~/.claude`) while a session is open**: it is there once the session is opened again, since Coris holds back changes for the running agent.
- **Two sessions of the folder wait for the same question**: one answer counts for both.
- **An answer from a second window**: the open question closes.
- **A message sent by itself** (queued, results of a split `090`, a message from another session `089`): it waits for the answer, and the session counts in "need you".
- **Switching branches back and forth**: content the user allowed once is not asked again.
- **Trust taken away**: everything allowed for the folder is forgotten.
- **Codex holds back a hook that was not reviewed in Codex itself**: that stays so; Coris does not review it for Codex.

## Requirements *(mandatory)*

### Functional Requirements

**Finding out**

- **FR-001**: Coris MUST read what a folder brings as data. Nothing of the folder MUST run for it, and no agent MUST start for it (constitution III).
- **FR-002**: It MUST know, for Claude Code and Codex as far as they document it: hooks, also those in skills and subagents; MCP servers; programs the settings start, such as a status line or a helper for keys; plugins and where they come from; commands that skills run when they load; rules, modes, folders and sandbox options that let the agent do more; and environment variables set for the agent.
- **FR-003**: It MUST also list the parts of the folder's `.coris/settings.json` that let an agent do more.
- **FR-004**: The question and the page MUST say what the list cannot know: what a listed script starts, and what an agent other than Claude Code and Codex reads.
- **FR-005**: Coris MUST NOT read files outside the folder for the list, except parents as in the edge cases, and MUST NOT connect to a listed address.

**Asking**

- **FR-006**: Every question whose yes makes a folder trusted MUST show the list, also those for git, tasks, language servers and formatters, since the same yes lets agents run what the folder brings. The switch in Settings › Permissions asks nothing (`015` US3.4): it MUST trust the folder without allowing what runs, so that the first agent asks.
- **FR-007**: The answer MUST be kept in Coris's database with the folder's trust, as a mark of the content the user saw. It MUST hold no contents of the files. No settings layer and no file of a repository MUST give it.
- **FR-008**: An agent MUST NOT start in a trusted folder, nor get another message there, with something that runs which the user has not allowed. "Start Without Them" MUST use the same means as a restricted folder (`015` FR-017). This holds for Claude Code and Codex in the chat; other agents and sessions in a terminal follow their own rules, and the page MUST say so.
- **FR-009**: Scripts in the folder that a listed command names MUST count as part of it.
- **FR-010**: After "Allow Changes" or "Start Without Them", open sessions of the folder MUST follow before their next message, as `015` FR-018 has it for trust.
- **FR-011**: Changed settings and skills of the folder MUST NOT count within a running turn, whoever changed them. An edit of such a file, or of a script it names, that reaches Coris MUST ask the user in every mode and with every setting that is not Deny, and agents MUST be told to ask for it.
- **FR-012**: The check MUST NOT delay a message by more than SC-004 allows.

**All of it**

- **FR-013**: Finding, comparing and deciding MUST live in core crates and be tested without a window (constitution I, II).
- **FR-014**: Tests MUST prove that nothing runs to make the list; that every kind of FR-002 is found; that a changed hook, server, script and allow rule each ask again; that text alone does not; that hostile names are shown as text; and that no value of an environment variable is shown, logged or kept.
- **FR-015**: Tests with the real agents, run by hand as those of `015`, MUST prove that a changed hook does not run before the answer, nor after "Start Without Them".
- **FR-016**: Window tests MUST cover the dialog with an empty, a short and a long list, the question after a change with each answer, and the page.
- **FR-017**: Everything MUST work by keyboard and give names to screen readers. Cancel MUST stay the default of each question.
- **FR-018**: The same change MUST update `015` (trust, FR-017, FR-018), `085` (added folders), `docs/ARCHITECTURE.md`, and the site's pages on permissions and trust.

### Commands

| Command | Key | Where |
|---|---|---|
| Show What This Folder Brings… | none | The palette, the row in Settings › Permissions, the folder's menu |

### Key Entities

- **Entry**: its kind, name or event, command or address, the agent it is for, file and line, and whether it runs or is only read.
- **What a folder brings**: all its entries, and whether the list is whole.
- **Allowed content**: a folder, a mark of the entries that run as the user saw them, and when. A folder can have several, one for each content the user allowed.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: For a fixed set of sample folders that together hold every kind of FR-002, 100% of the entries are named in the question before the folder is trusted.
- **SC-003**: In 100% of the test runs with a changed hook, server, script or rule, it neither ran nor counted before the user allowed it.
- **SC-004**: With 200 skills in the folder, the check before a message takes less than 100 ms on a developer's machine.
- **SC-005**: Over a month of work in a folder whose hooks, servers and rules do not change, the user is asked once.

## Assumptions

- *Tried* on 2026-12-26 for `015`: with Claude Code (adapter 0.119.2) and Codex (adapter 2.14.1) hooks or servers of a folder started when a session opened, before any message, and without a question of the agent's own. That is why the check comes before the start and not before the first message.
- *Tried* in the same run: with the user's settings only (Claude Code) and with the folder marked as not trusted (Codex), neither ran. "Start Without Them" rests on this.
- *Tried* for the plan (`research.md`): Claude Code ran a hook that was written while the session was open, also one it had written itself in the same turn. With one setting from Coris it did not. Codex reads such changes only with the next session.
- Known from the agents' documentation: the kinds of FR-002. Where each is read from stands in `research.md`, R2; hooks, servers, skills and the places in a worktree were tried.
- Codex learns whether it may trust a folder when its process starts, so the limits of `015` FR-017 hold here as well.
- User Stories 1 and 2 ship together; 3 can follow.
