# Implementation Plan: See what a folder brings before trusting it

**Branch**: `feat/091-folder-contents` | **Date**: 2026-12-26 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/091-folder-contents/spec.md`

**Design reference**: none yet. The core (steps 1 and 2 below) does not need it; the screens must be drawn before
step 3.

## Summary

A new module `coris_project::brings` reads what a folder gives to Claude Code, Codex and Coris itself, and gives each
thing that can run a mark. `coris_workspace` keeps which marks the user allowed. `AgentSessions` compares the two each
time an agent would start or get a message, and holds the message while something is new. "Without" is the restricted
folder of `015`. The trials found that Claude Code takes up a changed hook within the running turn, even one it wrote
itself; Coris now tells it not to, and what changed counts only after the user's answer (R5).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: `sha2` 0.10 in `coris_project`, already in the workspace for `coris_workspace` (R6). `toml`,
`saphyr`, `serde_json` and `ignore` are there. Nothing new is compiled.

**Storage**: state schema 20 with `folder_contents` (data model). No new setting.

**Testing**: `cargo test`; GPUI window tests with the fake agent; ignored tests with the real agents
([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux. Claude Code runs the one hook Coris passes in its own shell.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: the check before a message under 100 ms with 200 skills (SC-004); 2.5 ms measured for reading
and hashing them.

**Constraints**: nothing of the folder runs for the list; no contents in the database or a log; no message is lost
or sent twice.

**Scale/Scope**: two agents and Coris's own file, up to 2,000 files, three user stories.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Reading, comparing and judging are in `coris_project`, the answers in `coris_workspace`, what agents are told and the guarded edits in `coris_agent`. `coris_ui` holds messages and draws. |
| II. Core logic is tested | yes | Quickstart's core table; window tests per story (FR-016). |
| III. Untrusted until the user says | yes | This makes it stricter: trust covers what the user saw. Only the database holds the answer. |
| IV. No credentials | yes | Values of `env` and headers are never shown, logged or kept. A mark is a SHA-256 that also covers them; the value cannot be read from it. |
| V. Protocols behind our own types | yes | No type of a protocol is involved outside `coris_agent`. |
| VI. Simplicity | yes | One module, one table, no trait. "Without", holding a message, and forgetting with the trust exist already and are used again. |

## Project Structure

### Documentation (this feature)

```text
specs/091-folder-contents/
├── spec.md
├── plan.md
├── research.md            # R1–R10, with what was tried
├── data-model.md
├── contracts/{core-api,ui}.md
├── quickstart.md
└── tasks.md               # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_project/src/
├── brings.rs                              # NEW: Entry, Contents, read, judge, changes
└── brings/{claude,codex,coris,mark}.rs    # NEW: the files of each, marks and scripts
crates/coris_project/tests/brings_no_process.rs   # NEW
crates/coris_workspace/src/state.rs        # schema 20, trust_with, answers
crates/coris_agent/src/
├── acp.rs, mcp.rs                         # the ConfigChange hook, ask rules, guarded
├── process.rs                             # Spawn::trust
└── permissions.rs                         # guarded edits ask
crates/coris_agent/tests/restricted_real.rs       # the trials of research.md
crates/coris_ui/src/
├── agent_sessions.rs                      # the check in process_for and reconnect
├── agent_sessions/{review,review_tests}.rs       # NEW: held messages, answers
├── agent_sessions/{drafts,folders}.rs     # through process_for; ask_trust
├── folder_contents.rs                     # NEW: ask_trust, the question, the page
├── dialog.rs                              # the list in the trust dialogs
├── {chat,permissions_view,palette}.rs     # the bar, the rows, the command
└── {tasking,after_turn,worktree_run,git_panel,lsp,project_formatter,terminal_commands,testing,lib}.rs   # ask_trust
docs/ARCHITECTURE.md                       # crate table, dependencies, Session state, agents
specs/{015-settings-permissions,085-session-options-account}/spec.md
site/content/docs/{agents/permissions,reference/privacy}.mdx
```

**Structure Decision**: `coris_project` owns what one folder holds and has the readers (R1). The check stands in
`AgentSessions`, where the trust of `015` is already applied (R7).

## Design notes

**Two places, all paths.** `start`, `warm_up`, `reconnect`, `release_cli` and forks go through `process_for`; every
message goes through `reconnect`, except one steered into a running turn, which does not ask. `start_draft` is the one
that does not yet.

**Held, not refused.** `send_message` keeps returning `Ok`: the message waits on the session as it does during a
worktree's setup. Callers such as `089`, `090` and `074` need no change.

**Opened again.** Since Claude Code no longer takes up changes by itself, a session whose folder changed is closed and
opened before its next message. This happens only when a digest differs, also when just the text of a skill did.

**Trust changes in one place.** `ask_trust` replaces the dialogs' own `set_trusted(…, true)`. The switch in Settings
keeps saving at once.

## Order of work

1. **Core**: `brings` with every row of R2, marks, `judge`; the table; `coris_agent`'s options and guarded edits. The
   tests with the real agents come here, since US2 rests on them. Linux included.
2. **The check** in `AgentSessions` with held messages, tested through its functions with the fake agent.
3. **US1 and US2 together**: the list in every trust question, the question after a change, the bar. Needs the
   drawings.
4. **US3**: the page, the rows in Settings, the command.
5. Documents (FR-018), gates, screenshots, checks by hand.

## Risks

| Risk | Handling |
|---|---|
| A new version of Claude Code no longer honours the `ConfigChange` hook | The ignored test fails; the `ask` rules still show edits, and the question still comes before the next message |
| An agent starts to read a new file | Coris does not know it until R2's table is extended. To check with each adapter update, beside the ignored tests |
| Users press "Allow" without reading | Only what runs asks, removals and texts do not, and what changed stands on top |
| Claude Code in a terminal adds rules, and Coris asks | One click with the rule in sight (R10) |
| The change of all trust questions breaks one of them | A window test for each before it moves to `ask_trust` |

## Spec adjustments found while planning

1. **FR-011, Edge Cases**: Claude Code does take up changes within a turn. Coris holds them back and such edits ask.
2. **US2.1**: the text before a change is shown only while Coris still has it, as the database holds no contents.
3. **FR-008**: agents the user added and sessions in a terminal are not held back; the page says so.
4. **FR-006**: the switch in Settings trusts without a list; the first agent then asks.
5. **Edge Cases**: the main checkout's `settings.local.json`, skills in folders below, the user's own skills, approvals
   made in a terminal.
6. **US1.3**: a file opens in the editor as any other.

## Complexity Tracking

No violation.
