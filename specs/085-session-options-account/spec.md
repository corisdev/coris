# Feature Specification: Session options, account and folders

**Feature Branch**: `feat/085-session-options-account` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-25

**Status**: Draft

**Input**: User description: "One spec for the commands of the agents' terminals that Coris has no control for: Fast and Ultracode, the account with log in and log out, and more folders for a session. And choose the model and effort already in a new session, once the agent is chosen"

**Design reference**: `shoaldev/shoal-design` @ `5e78eed`, folder `coris/`

**Screens**: `screens/NewSession.dc.html` (model button and menu, "Also work in"), `screens/Main.dc.html` (Fast mode in the model menu, ACCOUNT in the usage panel, "Add folder…"), `screens/SessionOptions.dc.html` (all states)

**Depends on**: `027-agent-sessions` (draft, model menu, usage panel, login notice), `043-workbench-feedback` (the draft starts its agent early), `015-settings-permissions` (rules, trust). Works with `064-checkpoints-fork` and `066-parallel-attempts`.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

An agent's terminal has commands such as `/model`, `/fast`, `/login`, `/logout` and `/add-dir`. Over the protocol most of them are not commands but answer "isn't available in this environment", so Coris needs controls of its own. The model and effort have one, but only after the first message was sent, on a model the user could not choose.

| Left out | Where it goes |
|---|---|
| A default model or effort in Settings | Not planned: each agent has its own setting for it, and two places would disagree |
| Choosing the permission mode in the draft | `015` has the default; a later spec, if asked for |
| A model for each attempt of `066` | A later spec; here the choice counts for the first attempt's agent (FR-008) |
| Several accounts kept at once, to switch without logging in | Not possible: the agents keep one |
| Entering an API key in Coris | Not planned (constitution IV) |
| Checkpoints and worktrees for the added folders | A later spec, if asked for |
| `/color`, `/focus`, `/doctor` and other commands about the terminal itself | Not planned |

## Clarifications

### Session 2026-12-25

Choices made while writing this spec; each can still be changed before the plan.

- Q: Can the draft know the models before the agent runs? → A: Yes. In a trusted folder the draft's agent already starts early and opens a session without a prompt (`043`), and that session reports its models and options. Coris only ignores them today.
- Q: And in a folder that is not trusted, where nothing starts? → A: The list the same agent gave last. With none known the button reads "Default model" and opens nothing.
- Q: What if the agent does not take the chosen model? → A: The message is not sent. Another model may cost more or be worse, and the user chose.
- Q: Is the last choice remembered for the next draft? → A: No. A new draft starts at the agent's default, as its own terminal does.
- Q: Which options show? → A: Those the agent puts in the protocol's categories for speed and for the model's settings, by category and not by name, so that another agent's options work without a change. Coris does not guess what an option of another category means.
- Q: Is Log Out safe to offer? → A: It logs out the agent for the whole computer, the user's terminal too. The dialog says so, and nothing in Coris presses it for the user.
- Q: What did planning change? → A: A list of two values is not drawn as a switch, a change of folders waits for background tasks, and attempts take no added folders (research R5, R10, R12).
- Q: Do added folders loosen anything? → A: They widen where the agent may work, so only the user adds one, it must be trusted, and the rules of Permissions stay the same.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Choose the model before the first message (Priority: P1)

The developer opens a new session, picks Claude Code, picks a cheaper model and a low effort for a small task, and sends. The first turn already runs on them.

**Why this priority**: Asked for by the user. The first message is often the most expensive one, and today it always runs on the default.

**Independent Test**: With a fake agent of three models, open a draft in a trusted folder, pick the second model and an effort, and send: the agent gets both choices before the prompt. In a folder that is not trusted no agent starts and the known list shows.

**Acceptance Scenarios**:

1. **Given** a chat draft in a trusted folder, **When** its agent has answered, **Then** the composer shows the model and effort where "Default model" was, and a click opens the model menu of a running session, with the agent's models, effort and options.
2. **Given** the agent has not answered yet, **When** the draft shows, **Then** the button reads "Reading models…" if no list is known, else it shows the last known list. The message can be written and sent. In a folder that is not trusted the agent does not start, and a line over the composer says so with "Trust Folder…"; once the user confirms, the agent starts and its models and skills show.
3. **Given** a model picked in the draft, **When** the agent offers other efforts or options for it, **Then** the menu shows those of the picked model.
4. **Given** choices in the draft, **When** the user sends the first message, **Then** the new session takes them before the message goes out, and its composer shows them.
5. **Given** the agent refuses one, **When** the message would go out, **Then** it does not: a line reads "Claude Code did not take Fable 5.2. Your message was not sent." with "Choose a Model" and "Send with Default", and the text and attachments are still there.
6. **Given** a draft, **When** the user picks another agent, **Then** the button shows that agent's models; going back brings the earlier choice back while the draft is open.
7. **Given** Run as Terminal, **When** the draft shows, **Then** the text "Opens Claude Code in a terminal" stands there, as today.
8. **Given** an agent that offers no models and no options, **When** the draft shows, **Then** it reads "Default model" and is not a button.

---

### User Story 2 - Fast mode, Ultracode and the like (Priority: P1)

The developer turns on Fast mode for one session from the same menu, and sees that it is on.

**Why this priority**: The agent already offers them and Coris hides them.

**Independent Test**: A fake agent offers an on/off option for speed, one for the model's settings and one of an unknown category: the first two show in the menu as switches, the third does not; a switch reaches the agent.

**Acceptance Scenarios**:

1. **Given** a session or a draft whose agent offers options for speed or for the model's settings, **When** the model menu opens, **Then** each has a row under Effort, with the agent's name and description for it.
2. **Given** an option, **When** it is on or off, **Then** it is a switch; a list of two to four values is a row of choices; a longer one a menu.
3. **Given** the user changes one, **When** the agent takes it, **Then** the menu stays open and shows it. When the agent refuses, it goes back and a line says why.
4. **Given** a speed that is not the slowest, **When** the composer shows, **Then** the model button has a rocket, with the option's name and value in its tooltip.
5. **Given** the agent says why an option is not possible, **When** the menu opens, **Then** its text shows in the row. The switch can still be pressed.
6. **Given** the agent changes an option by itself, **When** it reports it, **Then** the menu and the button follow, and the agent's message about it shows in the chat.
7. **Given** a model without the option, **When** it is picked, **Then** the row and the rocket are gone.

---

### User Story 3 - See who is logged in, switch and log out (Priority: P2)

The developer has a private and a company account. They see which one Claude Code uses, and change it without opening a terminal of their own.

**Why this priority**: Today a login can be started only when the agent refuses to work. Nothing shows which account pays.

**Independent Test**: With a fake agent that reports an account, open the usage panel: name and address show. Log Out asks first, Cancel sends nothing, Log Out reaches the agent once and the panel then reads "Not logged in".

**Acceptance Scenarios**:

1. **Given** an agent that reports its account, **When** the usage panel opens at it, **Then** ACCOUNT shows its name, organization and address, as far as reported, with "Switch…" and "Log Out…".
2. **Given** an agent that is not logged in, **When** the sidebar shows, **Then** its row reads "Log in" in place of the percentage, and the panel "Not logged in" with "Log In…".
3. **Given** "Log In…" or "Switch…", **When** the user presses it, **Then** the agent's own ways to log in are listed (with one, it starts at once), and the chosen one runs as from the login notice of `027`.
4. **Given** a login that ended, **When** the agent reports the account, **Then** the panel, the row and any "Login needed" notice of that agent follow without a restart.
5. **Given** "Log Out…", **When** the dialog opens, **Then** it says that the account is logged out on this computer, also in the terminal, and how many sessions of the agent are working. Cancel has the focus.
6. **Given** Log Out confirmed, **When** the agent has done it, **Then** the panel shows what the agent reports next: "Not logged in", or a key it still uses with where it comes from and "Logging out does not remove it."
7. **Given** logging out failed, **When** the agent answers, **Then** a toast gives its message and "Try Again", and the account shown is the one still reported.
8. **Given** an agent that cannot log out over the protocol, or does not report an account, **When** the panel opens, **Then** the button, or the account's text, is left out. No text guesses.

---

### User Story 4 - Work in more than one folder (Priority: P2)

A change in the API needs one in the web client. The developer lets the session work in both folders.

**Why this priority**: Workspaces have several folders, but a session reaches only one. Today the second half needs a second session that knows nothing of the first.

**Independent Test**: Start a session in one folder with another added: the fake agent gets both, may read and write in both under the same rules, and is still refused in a third.

**Acceptance Scenarios**:

1. **Given** a draft, **When** the user opens the folder picker, **Then** "Also work in" lists the other folders of the workspace with a check each, and "Another Folder…". The picker reads "api +1", and the line under the composer names the added ones.
2. **Given** a running session, **When** the user picks "Add folder…" in the composer's "+", **Then** a list of the session's folders opens, with "Add Folder…" and a × on each added one.
3. **Given** a folder that is not trusted, **When** the user adds it, **Then** Coris asks "Trust web?" and lists the hooks, servers and rules it brings (`091`). Cancel adds nothing.
4. **Given** a turn that goes on, **When** a folder is added or removed, **Then** it happens after the turn, with a line that says so and Cancel. The conversation is kept and no message is sent. While background tasks of the session run it waits for them too; "Add Now" asks first and names what ends.
5. **Given** an added folder, **When** the agent edits a file in it, **Then** the rules of Permissions hold as in the session's own folder, the change shows in the chat and in Review diff with the folder's name, and it can be kept or rejected.
6. **Given** a session in a worktree, **When** a folder is added, **Then** the list says "Edits in web go straight into that folder, not into a worktree. Checkpoints do not cover it."
7. **Given** a saved session with added folders, **When** it is opened again, **Then** it has them again, except those no longer trusted or no longer there, which a line names.
8. **Given** an agent that works in one folder only, **When** the menus open, **Then** the entries are disabled with "Gemini CLI works in one folder only".

---

### User Story 5 - Type the command one knows (Priority: P3)

The developer types `/logout` out of habit and is shown Coris's own control.

**Why this priority**: A small help; the rest works without it.

**Independent Test**: Send `/logout` with an agent that does not offer it: nothing reaches the agent and the line shows. With an agent that offers it, it is sent as any command.

**Acceptance Scenarios**:

1. **Given** a message that is only `/model`, `/effort`, `/fast`, `/login`, `/logout` or `/add-dir`, **When** the agent does not offer that command and the user sends it, **Then** it is not sent, and a line reads "Claude Code has no /logout here. Coris has its own." with a button that opens it.
2. **Given** an agent that offers the command itself, **When** it is sent, **Then** it goes to the agent.

### Edge Cases

- **Sent before the models are read**: the message goes out with the agent's default, or with the choice made from the known list (US1.5 if refused).
- **A known list that is out of date**: when the agent answers, the list is replaced; a chosen model that is gone goes back to the default and the button says so before anything is sent.
- **The agent cannot start, or needs a login**: the draft shows it as today; the model button keeps the last known list.
- **Attempts (`066`)**: the choice counts for every attempt with the first attempt's agent; other agents use their default, and the line under the composer says so.
- **Attempts and added folders**: with more than one attempt "Also work in" is disabled, with "Attempts work in their own worktrees only": they would all write into the same folder at once.
- **Fork, side chat, clear**: they start with the options and folders of their session, as far as the agent takes them.
- **A queued message**: a change of model or option made meanwhile counts for it, as today.
- **An option that vanishes while its menu is open**: the row goes; nothing is sent.
- **Two windows**: an account change shows in both.
- **Logged in or out in a terminal**: Coris follows when the agent reports it, which some do only at the next message. The panel's Refresh asks.
- **The agent is not running**: the panel shows no account and does not start the agent only for that. Log In… and Log Out… start it, in a folder of Coris's own and never in a folder of the user, so that no hook of a repository runs.
- **An added folder inside the session's folder, or around it**: the first is refused as already included; the second is allowed only after the question of trust for that folder.
- **An added folder reached by a link**: its real place counts, for trust and for the limits.
- **An added folder that another session works in**: a warning as in `027`, "Another session already works in this folder's working copy."
- **An added folder taken from the workspace**: the session keeps it until it is removed there.
- **Reopening the conversation fails after a folder was added**: the session goes on with the folders it had, and says so.

## Requirements *(mandatory)*

### Functional Requirements

**Model and options**

- **FR-001**: The draft MUST offer the models, efforts and options that its agent reports for the chosen folder, with the menu of a running session. It MUST NOT start an agent in a folder that is not trusted, and MUST NOT send a prompt to learn them (`027` FR-018).
- **FR-002**: Until the agent reports, the draft MUST use the list the same agent reported last, on this computer. The list MUST NOT contain anything of a repository.
- **FR-003**: The first message MUST go out only after the agent has taken every choice of the draft. If one is refused, nothing MUST be sent and nothing of the draft lost.
- **FR-004**: Choices MUST count for that session only and MUST be saved with it, as today.
- **FR-005**: The model menu MUST show every option of the protocol's categories for speed and for the model's settings, in the agent's order and words. Options of other categories MUST NOT show. No agent's name or option's name MUST be special in the code.
- **FR-006**: A speed other than the first the agent lists MUST show on the model button.
- **FR-007**: Names and descriptions from an agent MUST be shown as plain text, cut at a length the plan sets.
- **FR-008**: With several attempts the choices MUST go to those with the first attempt's agent.

**Account**

- **FR-009**: Coris MUST show only what the agent reports of its account, and MUST NOT read the agent's files, the keychain or the environment for it.
- **FR-010**: The account MUST NOT be saved, logged or sent anywhere (constitution IV). It MUST show only in the usage panel, not in the sidebar, titles or notifications.
- **FR-011**: Logging in MUST use the ways the agent offers and run where `027` runs them. Coris MUST NOT take a password, a code or a key.
- **FR-012**: Coris MUST log out only after the user pressed Log Out in the dialog, never by itself.
- **FR-013**: Log In… and Log Out… MUST NOT start an agent in a folder of the user.

**Folders**

- **FR-014**: Only the user MUST be able to add a folder, in Coris. No settings layer, no file of a repository and no agent MUST add one (constitution III).
- **FR-015**: An added folder MUST be trusted, and what it brings for agents allowed (`091`); a session does without one whose contents the user declined. When trust is taken away it MUST leave the session before the next turn.
- **FR-016**: The limits on where an agent may read and write, and the action "Read or write outside the workspace", MUST treat an added folder as the session's own, and MUST still refuse everything else.
- **FR-017**: Rules of Permissions MUST hold unchanged there. A folder's own settings MUST only make them stricter, as in `015` FR-014.
- **FR-018**: A change in an added folder MUST be recorded for review like any other and name its folder. Restoring a checkpoint MUST NOT touch it, and the Restore dialog MUST say so when there is one.
- **FR-019**: Adding or removing a folder MUST keep the conversation and MUST NOT send a message.

**All of them**

- **FR-020**: Each control MUST be reachable by keyboard and named for screen readers; on, off, and logged out MUST be told by words, not colour alone.
- **FR-021**: What to show for an agent's options, when a message may go out, and which paths a session may reach MUST live in core crates and be tested without a window (constitution I, II).
- **FR-022**: Tests MUST prove that a refused model sends no message, that no agent starts in a folder that is not trusted, that the account is in no log and no database, that nothing but the dialog logs out, and that a path outside the session's folders is refused, also through a link.
- **FR-023**: Window tests MUST cover choosing a model in the draft, a switch in the model menu, logging out with its dialog, and adding a folder with the question of trust.
- **FR-024**: The same change MUST update `027` (User Story 1b, the model menu, its deviation "no Ultracode", the limits on files), `015` (outside the workspace), `064` (Restore), `docs/ARCHITECTURE.md`, and the pages on chat and permissions of the site.

### Commands

| Command | Key | Where |
|---|---|---|
| Choose Model… | none | Palette; opens the menu of the shown draft or session |
| Add Folder to Session… | none | Palette, the composer's "+" |
| Log In to Agent… | none | Palette (asks which agent), the usage panel |
| Log Out of Agent… | none | Palette (asks which agent), the usage panel |

### Key Entities

- **Agent option**: its name, description, category, values and the value in use, all from the agent. A session has several; the draft keeps the user's choice of each.
- **Last known options**: per agent, what it reported last. Nothing about the user or a repository.
- **Agent account**: whether the agent is logged in, the name of the account, and an address and organization if reported. In memory only, one per agent and not per session.
- **Session folders**: the session's own folder or worktree, and the added ones in order. Saved with the session.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| Fast mode, Ultracode | Drawn by name | Any option of the two categories | Another agent has others |
| Model names | Sample names | The agent's own | They change |
| `Main` "+" menu | "Browse the web" | Not part of this spec | Still open in `027` |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: A user starts a session on a model of their choice with at most two clicks more than on the default.
- **SC-003**: In 100% of test runs, no message goes out on another model than the one shown at sending.
- **SC-004**: An option that an agent adds later in one of the two categories shows without a change in Coris.
- **SC-005**: From the main window, the account in use is one click away, and switching or logging out at most three.
- **SC-006**: A search through Coris's database, settings and logs after a login and a logout finds no address, name or key of the account.
- **SC-007**: One session changes files in two folders of a workspace, and both changes can be reviewed in one place.

## Assumptions

- Seen on 2026-12-25 with the adapters of Claude Code (0.119.2) and Codex (2.18.0): both report models, efforts and a speed option, and take more folders; Claude Code reports Ultracode as an option of the model's settings; both can log out. The versions Coris starts by default (0.117.1 and 2.14.1) offer all that is needed and stay (research R1).
- Both protocol versions have a request for the account's state and one for logging out; Codex reports a name and an address (research R7).
- That an open conversation takes a changed list of folders when it is opened again was tried with both agents on 2026-12-25: the conversation was kept (research R10). An agent that cannot reopen a conversation gets more folders only in the draft.
- User Stories 1 and 2 ship together and are useful alone; 3 and 4 can follow in either order.
