# Contract: ACP version 2 in `coris_agent::acp`

The driver sees `Conn`, `Incoming` and `AgentUpdate` only. Which version runs is not visible above
the wrapper, apart from what `AgentInfo` says an agent can do.

## Connecting

1. Built-in agent: `initialize` with version 2. Any other agent: version 1, as today.
2. The answer says 1: the process is stopped and started once more with version 1.
3. Any other version, or an error: as today (`UnsupportedProtocol`, `Protocol`).

Announced: elicitation (form, url), terminal login, sub-agents, and `session` compaction, cursors,
rewind and, when on, prompt suggestions. **Never** `_meta.jetbrains`; a test checks both versions'
`initialize`.

## Agent to Coris

| Version 2 | Becomes |
|---|---|
| `state_update` `running` | turn started, unless a prompt of Coris is open |
| `state_update` `idle` with a stop reason | end of the open prompt, or of the turn that is not ours; tokens |
| `state_update` `idle` without one | no end of a turn |
| `state_update` `requires_action` | nothing; the request itself sets the state |
| `background`, on any state, also inside `subagent_update.state` | `TaskChange::Listed` for that session |
| `terminal_update` | output, exit status, command, `cancel` capability of that terminal |
| `terminal_output_chunk` | base64 bytes, appended |
| `tool_call_update` | `ToolCallUpdate`, which the conversation takes for a new id too; `null` clears |
| `tool_call_content_chunk` | ignored: neither adapter sends it |
| content `terminal` of a call that is not a task | its output as text at the end, as version 1 shows it |
| content `diff` | one `ProposedDiff` per hunk; paths from `changes`, never from the patch's header |
| `user_message`, `agent_message`, `agent_thought` | the whole message; empty content announces one |
| `…_chunk` of these | as today |
| `config_option_update` | config without the `mode` option, which gives the modes |
| `replay_complete` | end of a replay |
| `notice` | not drawn, as today |
| plan, commands, usage, title, cursors, compaction, suggestions, sub-agents, session messages, quota | as today |
| anything unknown | ignored |

A foreground command has a terminal too. It is a task only once it is listed. Its output is held
until then or until its end, within the 1 MB of a task.

## Coris to agent

| `Conn` | Version 2 |
|---|---|
| `new_session`, `clear_session` | `session/new` |
| `load_session` | `session/resume` with `replayFrom: start` |
| `resume_session` | `session/resume` |
| `fork_session`, `rewind`, `list_sessions`, `close_and_delete` | same names |
| `prompt` | `session/prompt`; completes at the `idle` that ends it |
| `steer` | `_session/steering` when offered; else a prompt while a turn runs, `PromptRequired` when none does |
| `cancel` | `session/cancel`; listed work goes on |
| `set_mode` | `session/set_config_option` on the `mode` option |
| `authenticate` | `auth/login` |
| `stop_task(session, task)` | `terminal/cancel` or `tool_call/cancel`; version 1: refused |

`_meta.claudeCode.options` of `session/new`, resume and fork stay as they are (tools turned off,
suggestions). `emitRawSDKMessages` is not sent: version 2 ignores it.

## Permission requests

`kind`, options and content come from `subject.toolCall`. A subject Coris does not know is
`PermissionKind::Other`, which a read-only session refuses and every other one asks. The policy of
`015` runs before the user, unchanged, also in a turn the agent started.
