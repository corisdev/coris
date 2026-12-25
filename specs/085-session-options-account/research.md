# Research: Session options, account and folders (085)

Each entry: the decision, why, and what else was weighed. Nothing in the spec is left open.

**Tried on 2026-12-25** with a one-shot ACP client in temporary folders: Claude Code 0.117.1 and
0.119.2 and Codex 2.14.1 over version 1, Claude Code 0.119.2 over version 2. Two one-line prompts
each on Claude Code 0.119.2 (Haiku) and Codex, both over version 1.

| | Claude Code 0.117.1 | Claude Code 0.119.2 | Codex 2.14.1 |
|---|---|---|---|
| Model and effort in `session/new` | yes | yes | yes |
| Boolean options, when the client declares them | Ultracode | Ultracode | none on the account's models; the code has Fast and Ultrafast mode |
| `auth/status`, logout declared | yes | yes | yes |
| `additionalDirectories` declared | yes | yes | yes |
| `session/resume` of a live session with another folder list | accepted | accepted, conversation kept, folder known | accepted, conversation kept, folder known |
| A wrong model | refused, −32602 | refused, −32602 | refused, −32602 |

Fast mode did not show on the models tried; its form was read in the adapters' code
(`session-fast-mode.js`, `FastModeConfig.ts`).

## R1. The pinned adapter versions stay

**Decision.** `CLAUDE_AGENT_ACP_VERSION` 0.117.1 and `CODEX_ACP_VERSION` 2.14.1 are not raised.

**Why.** Both offer everything this feature needs (table).

## R2. The draft's options come from its warm session

**Decision.** `warm_up` (`043`) already opens a session without a prompt; `on_session_event` keeps
only its `Commands`. It keeps `Config` and `State` too, by agent and folder. A choice made in the
draft is sent to the warm session with `set_config`, and the answer is the new list, so the efforts
and options of the picked model show (US1.3) and most refusals are seen before Send. At Send the
real session gets the same choices again (R3); the warm one closes as today.

**Why.** No new process, and the list is the one of the chosen folder.

**Alternatives.** ACP's `session/options`: made for this and offered by both adapters, but behind
`unstable_session_options`, and the warm session exists anyway. Turning the warm session into the
real one: wrong folder for a worktree, and it would change `043`.

## R3. A message waits for the choices, in the driver

**Decision.** The driver keeps, per session, the last reported options and a queue of choices. It
sends one at a time: model, then effort, then the rest in the agent's order, because a new model
changes the other options. While the queue is not empty no prompt goes out: `prompt` and
`begin_turn` hold the message. When a choice is refused, or its option is gone, the rest of the
queue is dropped, the options go back to the last reported ones, and the driver emits
`SessionEvent::ChoiceRefused` with the held message, which the window puts back in the composer
with its attachments. With no message held only a line says why (US2.3).

**Why.** Today `set_config` and the prompt are sent one after the other without waiting, and a
failed `ConfigSet` is dropped silently: the prompt then runs on another model. One queue in the
driver covers Send, the draft, a queued message and a change just before Send (SC-003).

**Consequence.** A refusal that shows only on the real session comes after the worktree was made.
The session stays, idle, with the message in its composer; "Choose a Model" and "Send with Default"
work there. Nothing is lost (FR-003).

**Alternatives.** Waiting in `coris_ui`: several send paths, and the queue sends from the driver.

## R4. Choices are applied again whenever a session is opened again

**Decision.** `Open` carries the choices to hold: those of the draft for a new session, and the
saved `SessionInfo.config` for a load, resume or change of folders; Clear and a fork take those of
their session. Values that the agent already reports are skipped. An option that is gone is left
out, except the model: the agent is asked, and its refusal counts. After the agent's CLI had the
session nothing is applied: what the CLI left holds. The mode is not applied again, as that could
bring back a looser mode without the user.

**Why.** Tried: on a session that never had a prompt, `session/resume` put the model from `haiku`
back to `default`. After a prompt it was kept. Without this the next message could run on another
model than the one the composer showed.

## R5. Options by category; a switch only for a boolean

**Decision.** `ConfigKind` gains `Speed` (`speed`) and `ModelSetting` (`model_config`). Coris
declares `session.configOptions.boolean` over version 1; version 2 has booleans without it. A
boolean becomes a `ConfigChoice` with `switch: true` and the values `false` and `true`. The menu
draws a switch for a boolean, a row of choices for two to four values and a menu for more.
"Faster" (FR-006) is a boolean that is on, or a list whose current value is not the first: ACP asks
for speeds from slowest to fastest.

**Why.** Without the capability Claude Code sends lists "on"/"off", in one order for Fast mode and
in the other for Ultracode, so which value is "on" would have to be guessed from names. A list of
two values is therefore not drawn as a switch (spec adjusted, US2.2).

**Unavailable (US2.5).** The agent puts the reason into the option's description. Nothing to parse.

## R6. Last known options: a table per agent

**Decision.** State schema 15 adds `agent_options (agent_id, json)`, written when a warm or real
session first reports its options, before a choice of the user. It holds options of the four
categories (model, effort, speed, model settings), no folder and no path. The draft uses it when
the agent has not answered.

**Why.** FR-002 says on this computer; saved sessions belong to a workspace. `adapter_state` is for
the adapters of the built-ins only.

## R7. Account: `auth/status`, in memory, for the whole app

**Decision.** `Conn` gains `auth_status()` and `logout()`, and passes on `auth/status_update`.
Both are in the stable protocol, no feature flag. Version 1 declares `auth.status` and
`auth.logout`. Version 2 declares only `auth.status`; there `auth/logout` exists when the list of
login methods is not empty. The state lives in a GPUI global beside `AgentQuota`, so every window
shows it. Coris asks when the agent is ready, as it does for the quota, so that the sidebar can say "Log in"
(US3.2); when the usage panel opens, on Refresh, and after a login or logout.

**Read as.** `authenticated` shows the accounts marked active, else all; `unauthenticated` is "Not
logged in"; `not_required`, `unknown` and anything else show no text (US3.8). Codex answers
`unknown` until it has read the account and then sends an update.

**The agent does not run.** What it offers is unknown, so the panel shows "Log In…" and "Log Out…"
and no account. Either starts the process in `<data>/agents`, never in a folder of the user
(FR-013). If the agent turns out not to offer it, a toast says so.

**Alternatives.** The adapters' older `_auth/status_update`: private, and says the same.

## R8. The account must be hidden from the protocol log

**Decision.** `TrafficLog::push` replaces the values of `accounts` and `authStatus` by their length,
with the `hide` that `073` uses, in both directions.

**Why.** The log is in memory only, but FR-010 says not logged, and `redact` only knows secrets: an
address passes it. The types that hold an account get a `Debug` without its fields.

## R9. Login from anywhere

**Decision.** `login_in_terminal` takes an agent instead of a session and runs in `<data>/agents`.
When its terminal exits, Coris asks `auth_status`. Methods the agent runs itself go through
`authenticate`, whose answer today is dropped (`Done::Authenticated`): it now gives a result. When
an agent's state becomes `authenticated`, its "Login needed" notices lose their buttons and read
"Logged in".

**Why.** Claude Code's methods are of the terminal kind, Codex's of the agent kind.

## R10. More folders: `additionalDirectories` and `session/resume`

**Decision.** `SessionInfo.extra_folders` goes with every new, load, resume and fork request. A
change on an open session is `AgentCommand::SetFolders`: after the turn the driver sends
`session/resume` for the same session with the whole new list, then applies the choices again (R4).
Without `session/resume`, `session/load` with its replay dropped. When it fails the driver opens the
session with the folders it had and says so. The next queued message waits for it.

**Why.** Tried with both agents (table): the word given before was known after, and the folder too.
No close is needed; both adapters replace a live session.

**Background tasks.** Claude Code ends its process to do this, and with it whatever the agent left
running. So the change also waits for background tasks and sub-agents to end, or the user
presses "Add Now", whose question names them as End session does (`tasks::ending`, `073`).

## R11. The limits on files

**Decision.** `Session.workdir` stays the first of a list of canonical roots, and `contained` checks
all of them; the other places that compare with the working directory (`follow::target`, the names in
the chat and in Review diff) use the same list. `Policy.roots` gets the added folders with their
trust. An added folder's own `permissions` layer joins `PermissionValues::combine` as a layer that
may not loosen, for the whole session.

**Why.** `Policy::inside_workspace` already takes every folder of the workspace as inside, while
`fs/*` requests stay in the session's folder. Added folders have to be in both. Which folder a
command touches cannot be known, so a stricter rule of an added folder holds for all of the session
(FR-017), without a new kind of rule.

**Trust taken away.** The root leaves the driver and the policy at once, so its files are refused;
the agent is told with the next reopening, before the next turn (FR-015).

## R12. Which folder can be added

**Decision.** `coris_agent::folders::check(own, added, path)` resolves links and answers with the
real path or a reason: not a folder, already included, or the session's own. A folder around the
session's own is allowed. Trust is asked for the real path.

**Attempts (`066`).** With more than one attempt "Also work in" is disabled: every attempt would
write into the same added folder at the same time, which is what their worktrees prevent (spec
adjusted, Edge Cases).

## R13. Typed commands

**Decision.** `coris_agent::own_control(text, commands)` answers which control of Coris a message
that is only `/model`, `/effort`, `/fast`, `/login`, `/logout` or `/add-dir` means, or `None` when
the agent offers the command. The send path and the draft ask it before anything is sent. Codex
offers `/logout`, so there it goes to the agent.
