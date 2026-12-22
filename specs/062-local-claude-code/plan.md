# Implementation Plan: Chat with the Claude Code installed on this computer

**Branch**: `feat/062-local-claude-code` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

## Summary

The Claude adapter runs the program that `CLAUDE_CODE_EXECUTABLE` names, else the one it ships.
With `chat.installed_claude_code` on, Coris adds that variable to the built-in's environment, with
the `claude` found on the login `PATH`. The rest of the path from an agent's `env` to its process
exists. A process started with another program or environment than the registry now says is
replaced when a session is opened and nothing runs in it.

## Technical Context

**Language/Version**: Rust, edition 2024 (unchanged). **Dependencies**: none new.
**Storage**: one key in the user settings. **Testing**: `cargo test`; core unit tests with
temporary folders, GPUI window tests with the fake agent. No test runs `claude` or the network.
**Platform**: macOS and Linux; on Windows `candidates` also finds `claude.cmd`, which the adapter
may not be able to start (not tested, as the rest of Windows).

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | The variable is set in `coris_agent::registry`, the setting is in `coris_settings`; `coris_ui` shows them and restarts the process it owns. |
| II. Core logic is tested | yes | See the FRs' tests. |
| III. Untrusted until the user says | yes | User layer only; off by default; found by a file check, run only by a session the user opens. It is the same `claude` the user's terminal sessions run. |
| IV. No credentials | yes | A path only. |
| V. Protocols behind our own types | yes | No ACP type involved. |
| VI. Simplicity | yes | One setting, one function, no new type. |

No violation.

## Decisions

- **D1. The key is `chat.installed_claude_code`.** Not under `agents.claude-code`: an entry there
  replaces the built-in. It joins `USER_ONLY`, which already takes dotted keys.
- **D2. The built-in's `env` carries the path.** `registry::use_installed_claude(agents, lookup)`
  sets it before the registry is built, so chat, the login in a terminal and the comparison of D4
  read one value. As with any `env` value, the path is redacted in the ACP log.
- **D3. The path as found, not resolved.** `~/.local/bin/claude` links to a version folder; the
  link follows `claude update`, its target does not. The adapter starts the program per session.
- **D4. Replacing an outdated process.** `AgentSessions` remembers the program and `env` each
  process started with. `start`, `warm_up` and `reconnect` first call `replace_outdated`: when they
  differ from the registry's, no session of the agent is starting or at work, and it has no side
  chat or merge resolver (whose forks live only in the process), the process gets the idle stop
  on a background thread and `ensure_process` starts another. A fork does not: it needs the source
  session's process. A late "disconnected" from the replaced process is ignored, as the session may
  be open in the new one.
- **D5. The too-old message is the adapter's.** It already names the file, the version needed and
  the remedy; Coris adds the button.

## Source

```text
crates/coris_settings/src/lib.rs     # chat.installed_claude_code, USER_ONLY
crates/coris_agent/src/registry.rs   # use_installed_claude
crates/coris_ui/src/
├── agent_sessions.rs                # set_installed_claude, replace_outdated
├── editing.rs                       # passes the setting on, with the chat font size
├── settings_view.rs                 # the switch and its line
└── chat.rs                          # "Use the adapter's Claude Code"
docs/ARCHITECTURE.md                 # Registry and process paragraphs
```

## Check by hand

1. Turn the option on. The line names `~/.local/bin/claude`. Start a session, send a message; the
   model list is that of the installed `claude`.
2. Point `PATH` at a `claude` older than 2.1.328: the session fails with "too old"; press "Use the
   adapter's Claude Code": the session starts and the option is off.

## Results

2026-12-22, macOS: ACP `session/new` against adapter 0.117.1 with `CLAUDE_CODE_EXECUTABLE` set to
the installed 2.1.353 answered with its models (no Opus 5.6), and a prompt was answered with that
`claude` as the adapter's child process. The steps above, in a running Coris, are **not done** yet;
window tests cover them with a fake agent, but not the adapter's real "too old" message.
