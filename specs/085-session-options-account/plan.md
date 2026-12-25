# Implementation Plan: Session options, account and folders

**Branch**: `feat/085-session-options-account` | **Date**: 2026-12-25 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/085-session-options-account/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `5e78eed`: `screens/SessionOptions.dc.html` cards 1–8,
`screens/NewSession.dc.html`, `screens/Main.dc.html` (model menu, usage panel, "+" menu).

## Summary

The draft's warm session (`043`) already knows the agent's models; Coris starts to keep them and
draws the model menu in the draft (R2). The driver applies the choices one after the other and holds
the message until the agent took them all, and again after every reopening, because a resumed session
can fall back to its default model (R3, R4). Options of the categories speed and model settings show
as switches or lists (R5). The account comes from ACP's `auth/status`, kept in memory only and hidden
from the protocol log; login and logout run from the usage panel (R7–R9). More folders go out as
`additionalDirectories`; on an open session Coris resumes the same session between two turns, which
was tried with Claude Code and Codex and keeps the conversation (R10).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: none new, no new feature flag. `agent-client-protocol` 5.9 has everything
in its stable part ([contract](./contracts/acp.md)). `gpui-kit` 0.13. Pinned adapters stay (R1).

**Storage**: state schema 15 with `agent_options`; `SessionInfo.extra_folders` and the new fields of
`ConfigChoice` in the saved session, with defaults. The account is not stored.

**Testing**: `cargo test`; driver tests with the fake agent over both protocol versions; GPUI window
tests; a check by hand with both agents ([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux; paths through `std::path`.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: with no choice made, the first message goes out as fast as today; each choice
adds one request to the agent.

**Constraints**: no message on a model other than the one shown; no agent started in a folder that is
not trusted, nor in a user's folder for login or logout; no account data on disk or in a log.

**Scale/Scope**: five user stories, built in three parts that work alone: options (US1, US2), account
(US3, US5), folders (US4).

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Choices, holding a message, account state, folder checks, limits and typed commands in `coris_agent`; the table in `coris_workspace`. `coris_ui` draws and forwards. |
| II. Core logic is tested | yes | Quickstart's core table; window tests for each story. |
| III. Untrusted until the user says | yes | The draft starts an agent only in a trusted folder, as today. Only the user adds a folder, after the question of trust; its settings can only make rules stricter. Login and logout run in Coris's own folder. |
| IV. No credentials | yes | The agent logs in and out. Coris sees a label and an address, in memory, hidden from the log (R8). |
| V. Protocols behind our own types | yes | Account, options and folders cross `acp.rs` as Coris's types. |
| VI. Simplicity | yes | No crate, trait or dependency. One new core module (`folders`), one table. |

Post-design re-check: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/085-session-options-account/
├── spec.md
├── plan.md
├── research.md            # R1–R13
├── data-model.md
├── contracts/acp.md
├── quickstart.md
└── tasks.md               # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_agent/src/
├── lib.rs                 # ConfigKind, ConfigChoice, SessionInfo.extra_folders, AgentInfo, Account
├── acp.rs, acp/v1.rs, acp/v2.rs   # boolean options, auth status and logout, additionalDirectories
├── driver.rs              # queue of choices, held message, SetFolders, roots in contained()
├── folders.rs             # new: check(), names of paths in several folders
├── permissions.rs         # added folders in roots and as a stricter layer
├── process.rs             # TrafficLog hides the account
├── follow.rs              # several roots
├── compose.rs             # own_control()
└── testing.rs, testing/wire_v2.rs  # the fake agent (contract)
crates/coris_workspace/src/state.rs  # schema 15: agent_options
crates/coris_ui/src/
├── agent_sessions.rs      # warm options, StartSession.choices and folders, login by agent
├── agent_sessions/options.rs       # new: choices, refusals, folder changes
├── new_session.rs         # model button, "Also work in"
├── composer.rs            # model menu shared with the draft, switches, rocket, "Add folder…"
├── agent_usage.rs         # ACCOUNT, "Log in" in the sidebar
├── windows.rs             # AgentAccount global
├── dialog.rs              # log out, trust and add, background tasks
├── chat.rs, review_diff.rs         # folder names, "Logged in" notice
├── permissions_view.rs    # policies with added folders
└── palette.rs, menus.rs   # four commands
docs/ARCHITECTURE.md, specs/{015,027,064}*/spec.md, site/content/docs/agents/{chat,permissions}.mdx
```

**Structure Decision**: the logic extends the modules that own it. `agent_sessions.rs` is past 13,000
lines, so its new flows go in a sibling module, as `checkpoints.rs` did.

## Design notes

**One model menu.** `composer::model_menu` takes the options, the agent's name and a callback in
place of a `SessionInfo`, so the draft and a session draw the same menu. Rows of speed and model
settings come after Effort, in the agent's order.

**Draft.** `NewSession.choices` holds the choices per agent. Its list is, in this order: the warm
session's, the last known one, none ("Reading models…" while the agent starts, else "Default
model"). Send puts the choices and folders in `Request`; `attempt_requests` copies the choices to the
attempts with the first attempt's agent.

**Refused.** The line of card 2 stands over the composer, in the draft when the warm session refused,
else in the new session. "Send with Default" drops the choices and sends the held message.

**Account.** ACCOUNT is the first section of the panel. Log Out… opens a dialog with the number of
sessions of that agent in a turn, over all windows; Cancel has the focus. Only its button calls
`logout()`.

**Folders.** The list over the composer's "+" and the draft's picker share their rows. The line
"web is added after this turn" stays while the driver waits, with Cancel, and "Add Now" when only
background tasks are left. The Restore dialog of `064` gets one line when there are added folders.

## Order

1. Options: the driver's queue first (R3, R4), as it also mends today's silent refusal; then the
   menu, then the draft.
2. Account: the log's mask (R8) before the first request for the account; then the panel, login,
   logout, typed commands.
3. Folders: limits and policy before anything is passed to an agent; then the draft, then a change
   on an open session.

## Spec adjustments found while planning

- **US2.2**: two values that are not a boolean are a row of choices, not a switch (R5).
- **US4.4**: a change of folders also waits for background tasks (R10).
- **Edge Cases**: no added folders with several attempts (R12).
- **Assumptions**: the open points are answered: the pinned versions are enough, both agents keep the
  conversation, both protocol versions can log out.

## Complexity Tracking

No violation.
