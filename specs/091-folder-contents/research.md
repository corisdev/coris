# Research: See what a folder brings before trusting it (091)

Each entry: the decision, why, and what else was weighed. Nothing in the spec is left open.

**Tried on 2026-12-26** on macOS (Node.js 26.15) in temporary repositories, over ACP without Coris: Claude Code
adapter 0.119.2 with a small model, Codex adapter 2.14.1. Every hook, server and command only touched a file. The
user's own settings were in place, so what they allow counted too. Nothing was tried on Linux.

| Claude Code | Ran |
|---|---|
| A hook written into `.claude/settings.json` from outside while the session was open, then a message | the new hook |
| The same, written by the agent itself and used later in the same turn | the new hook |
| Both again with Coris's `ConfigChange` hook of R5 | nothing |
| A command in a skill (`` !`…` ``) changed while the session was open, then `/skill` | the new command, without a request |
| The same with the `ConfigChange` hook for every source | the old, already read command |
| The same with that hook for settings only | the new command |
| A server written into `.mcp.json` while the session was open | nothing, until the next session |
| An `ask` rule `Edit(**/.claude/**)` in the settings Coris passes, then the agent writes there | the request reached Coris |
| The same rule written `Edit(/.claude/**)` | no request: this form does not match |
| Session in a subfolder of a repository | the parent's `.mcp.json`, and the `settings.local.json` of the repository's root; not the parent's `settings.json` |
| Session in a linked worktree | its own `settings.json` and `.mcp.json`, and the `settings.local.json` of the **main checkout** |

| Codex, session in a linked worktree with a server in `.codex/config.toml` | Ran |
|---|---|
| Neither folder named in `CODEX_CONFIG` | the server (the adapter trusts it) |
| Main folder trusted, worktree untrusted | nothing |
| Main folder untrusted, worktree not named | nothing |
| Main folder untrusted, worktree trusted | the server |
| The process alone, before any session | nothing |
| Configuration changed while a session is open | nothing there; the next session reads it |

## R1. Where it lives

**Decision.** A new module `coris_project::brings`: it finds the files, reads them as data and compares them with
what the user answered. `coris_workspace` keeps the answers. `coris_agent` learns only the outcome.

**Why.** `coris_project` owns what one folder holds and already has the readers for TOML, YAML and JSON. The formats
of these files are not a protocol, so principle V is not touched.

**Weighed.** `coris_agent`: it would need three more dependencies, for work that has nothing to do with a session.

## R2. What is read, and from where

**Decision.** `dir` is where the session works, `root` the top of its checkout, `main` the top of the main checkout
(found by reading `.git` and `commondir`, without git).

| Agent | From | Entries |
|---|---|---|
| Claude Code | `.claude/settings.json` in `dir`; `.claude/settings.local.json` in `dir`, `root` and `main` | hooks, keys (R3) |
| | `.mcp.json` in `dir` and every folder above it, also above `root` | servers |
| | `.claude/{skills,commands,agents}` in `dir` and up to `root`; in a worktree that has none, those of `main`; outside of git in every folder above but the home folder | R4; a skill folder with `.claude-plugin/` is a plugin |
| | `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md`, `.claude/{rules,output-styles}` | read only |
| Codex | `.codex/config.toml` in `dir` and up to `root` | servers, hooks, keys (R3) |
| | `.codex/hooks.json` the same, and at the same place in `main` | hooks |
| | `.codex/rules/*.rules` | one entry per file: rules for commands |
| | `.codex/agents/*.toml` | keys (R3): a subagent can bring servers and permissions |
| | `.agents/skills`, `AGENTS.md`, `AGENTS.override.md` | read only; a server named in a skill's `openai.yaml` is a server |
| Coris | `.coris/settings.json` of the workspace folder | mode, actions and rules that allow more (`015` FR-014) |

**Folders below `dir`.** Claude Code loads the skills of a folder below once it works on a file there. Looking for
`.claude/skills` in the whole tree takes too long before each message. They are found in the background with the
ignore rules of the folder, when it is opened and when the watcher reports a new one; the check reads those known.
Ignored folders, such as `node_modules`, are not searched, and the page says so.

**Weighed.** Leaving out the parents, as the spec's title says "folder": the trial shows that servers of the parent
start. The list gives their path.

## R3. Which settings count

**Decision.** The other way round: a list of keys that only change looks, the model, or make things stricter
(`permissions.deny`, `permissions.ask`, `sandbox.*.deny*`, `model`, `language`, …) is kept per agent. **Every other
key is something that runs**, known to Coris or not; an unknown one is listed under its own name. The keys that
Codex documents as ignored in a project are left out. Such keys stand with the other programs, so the group is called
"programs and settings".

**Why.** Claude Code documents 265 keys and Codex 563, and both add some every month. A list of the dangerous ones
would be wrong with the next version, and silently. This way a new key asks once too often.

**Shown.** Hooks: event, matcher and command. Rules: each one. `env`: the name, the value as `***`. Headers and the
`env` of servers alike. An address without its user part and query.

## R4. Skills, commands and subagents

**Decision.** One counts as something that runs only by the parts that run or allow: `hooks`, `allowed-tools`,
`mcpServers` and `permissionMode` of its front matter, and the commands Claude Code runs when it loads
(`` !`…` `` at the start of a line or after a space, and ```` ```! ```` blocks). Its text does not count.

**Why.** Users change the text of skills often; asking each time would teach them to press the button.

## R5. A change while the agent works

**Decision.** With each session in a folder whose settings Claude Code reads, Coris passes in `settings`:

1. a `ConfigChange` hook for `project_settings|local_settings|skills` that ends with code 2, which Claude Code
   documents as "do not take up the change";
2. `ask` rules for edits of `.claude/settings.json`, `.claude/settings.local.json`, `.claude/{skills,commands,agents}`,
   `.mcp.json`, `.codex`, `.agents` and `.coris/settings.json` in any folder, and of the scripts that allowed hooks and
   servers name. Not all of `.claude`: worktrees of Claude Code stand in `.claude/worktrees`.

What changed is then read when the session is opened again, which Coris does before the next message (R7). In
`Policy::decide`, an edit of one of these files asks in every mode, after the Deny rules.

**Why both.** The hook alone stops the change from counting, whoever wrote it. The rules make the edit visible while
the turn runs, also in the agent's own auto mode, and cover scripts, which are not settings.

**What stays open**, and is said on the page and the site:

- A script changed by a *command* in the same turn runs in its new form when an allowed hook starts it.
- With `disableAllHooks`, or an organisation that allows only its own hooks, Coris's hook does not run. Hooks of the
  folder do not run then either, but new allow rules count within the turn.
- The hook also holds back changes to the user's own skills. They are there when the session is opened again.

Codex needs none of this: it read nothing new while a session was open.

**Weighed.** Stopping the turn when the watcher sees a change: too late, the hook has run by then. Passing the
settings ourselves instead of letting Claude Code read them: Coris would have to follow every rule of how they merge.

## R6. How an answer is remembered

**Decision.** Each entry that runs has a **mark**: the SHA-256 of its agent, kind, place in the checkout, its value
with sorted keys, and the contents of the scripts it names; a rule that allows something names none. The table `folder_contents` keeps, per folder, the marks
that were allowed and those declined, with a second hash for the place and name, to tell "changed" from "new".

- Nothing taken away can ask, since only marks that are there are looked up.
- Going back to an earlier branch does not ask, since its marks are still allowed.
- A worktree with the same content has the same marks, since the place is relative to the checkout.
- No contents are in the database (FR-007). So "before" can be shown only while the window still has the last list in
  memory; otherwise the entry says "Changed since you allowed it".

SHA-256 comes from `sha2`, in the workspace since `045` and new in `coris_project`. A hash of the standard library
will not do: a repository could be made to collide with it.

**Scripts named**: each word of a command that is a file in the checkout, after `${CLAUDE_PROJECT_DIR}` and
`$(git rev-parse --show-toplevel)` are replaced. Files over 1 MiB count by size and time.

**Weighed.** One hash for the whole folder: every removal and every switch of branch would ask, and nothing could say
what changed. Keeping the text: it may hold a secret (constitution IV).

## R7. Where the check stands

**Decision.** In `AgentSessions`, at the two places every start and message goes through: `process_for` and
`reconnect`. The check reads the files again each time, on the interface's thread, right before the agent gets
anything. Reading and hashing 200 skills of 8 KB took 2.5 ms here. Limits: 2,000 files, 1 MiB for each, 8 MiB in all.

| Outcome | Effect |
|---|---|
| Allowed | Opens as in a trusted folder. A session that was opened with other content is opened again first |
| Without | Opens as `015` FR-017 has it for a restricted folder |
| Ask | Opens as "without", so that the conversation shows. Messages are held on the session, as while a worktree is set up (`065`), and it counts in "need you" |

The driver can open a session again by itself, long after this check. It looks once more right before each opening
(`McpLaunch::brings`): what is not allowed by then is left out, or, with Codex, the session does not open.

Hidden sessions cannot ask: those that write a commit message or a pull request (`031`) open "without" unless all is
allowed, and the early start of a draft (`043`) waits. `start_draft` has to go through `process_for` for that.

**Why on that thread.** An answer from a background read could be old by the time the message goes, and every caller
of `send_message` would have to become a task. The watcher does not report everything: it leaves out ignored files,
and `settings.local.json` usually is one.

**Weighed.** The driver's thread in `coris_agent`: no wait for the interface, but Codex learns what to trust when its
process starts, which the interface decides before.

## R8. "Without" for each agent

**Decision.** Claude Code: `settingSources: ["user"]`, per session, as today. Codex: `Spawn::restricted` becomes a map
from folder to trusted or not, with the worktrees of open sessions, since the trial shows that a worktree can be told
apart from its folder both ways. The rules of `015` for replacing its process stay. An added folder (`085`) that is
not allowed leaves the session, as one that is no longer trusted does.

**Agents the user added, and sessions in a terminal.** Coris has no means to keep the folder's settings from them.
They are not asked about; the trust question says so (FR-004). In a terminal Claude Code asks about trust itself.

## R9. One way to trust

**Decision.** `Shell::ask_trust(folders, question, then)` reads the folders, opens the dialog, reads them again after
the yes, asks again if the list is not the one shown, and then saves trust and marks in one transaction. Every
place that opens a trust dialog and saves by itself today calls it.

**The switch in Settings › Permissions** is not a question and saves at once (`015` US3.4). It gives trust without
marks: the row reads "Not reviewed", and the first agent asks.

## R10. What could go wrong with the user's own approvals

A user who works with Claude Code in a terminal and picks "don't ask again" adds a rule to `settings.local.json`, and
Coris will ask about it. That is one click with the rule in sight. Leaving the file out was weighed: Claude Code
counts it as the user's own while git does not track it. But an agent can write it with one command, and it can hold
hooks. So it counts.
