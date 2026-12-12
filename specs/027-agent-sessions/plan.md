# Implementation Plan: Agent sessions over ACP

**Branch**: `feat/027-agent-sessions` | **Date**: 2026-12-12 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/027-agent-sessions/spec.md` (milestone M6). It is the Part B of `003-main-shell` (sessions, chat, composer), `006-new-session` (the whole dialog), `012-main-window-controls` User Story 1 (permission card) and, for two chats side by side, `011-split-view`.

**Design reference**: `corisdev/coris-design` @ `26e4c8c`. Screens: `Main.dc.html`, `NewSession.dc.html`, `Split.dc.html`, `Dialogs.dc.html`.

**References**: Zed @ `7d0c075` and Athas @ `937fe4a`, read for how they use ACP. Each decision in [research.md](./research.md) names the one it follows. The user's direction: take the better of the two, prefer faster and lighter, spend no agent tokens Coris does not need, and give the chat the polish of Claude Code for VS Code.

## Summary

Coris talks ACP v1 to each agent's adapter through the official `agent-client-protocol` crate, with no features. It spawns the adapter itself and bridges the pipes to the SDK's `Lines` transport with plain threads (R1).

- **`coris_agent`**:
  - **`Registry`**:
    - merges the built-ins (with pinned npm install recipes) and `[agents.<id>]` from the user settings;
    - resolves each adapter from Coris's data folder, then the login `PATH`, then pinned `npx`, running nothing to do so;
    - installs on the user's click (R12, R13).
  - **`AgentProcess`**: one process and one driver thread per agent, shared by all of its sessions. Agent requests are routed by session, start races the process exit, there is no hard timeout, and the stop sequence is SIGTERM then SIGKILL. An idle process stops after 30 min and a crash reconnects through `session/load` (R2, R9).
  - **`Conversation`**: the merge rules of Zed and Athas, with message ids, tool call upserts, plan updates and echo dedupe (R8).
  - **Permissions**: by option kind, never auto-approved.
  - **`ReviewStore`**: applies writes at once and records them. It snapshots edits the agent writes itself, and offers Keep/Reject per hunk, file or turn (R4, R5).
  - `SavedSession` (R7), worktree naming (R11), and a redacted traffic log (R16).
  - The scripted fake agent `testing::Script` runs in process or as `coris-fake-agent` (R3).
- **`coris_git`**: `diff_texts` and `DiffSide::Proposed` (R10); `add_worktree`, `remove_worktree`, `worktrees`, `default_branch` (R11).
- **`coris_settings`**: `[sessions]`, and `[agents]` from the user layer only (R12).
- **`coris_workspace`**: the `agent_session` table (R7).
- **`coris_terminal`**: `login_environment()` (R13).
- **`coris_ui`**:
  - new modules `agent_sessions` (processes, sessions, event pump, save and restore) and `new_session` (the dialog, with Install);
  - the sidebar, the chat (R15), the composer, the counters and the review tab;
  - the other-session dialog, quit confirmation, editor reads and writes through buffers, terminal sessions, panes bound to sessions, and the ACP log tab.

## Technical Context

**Language/Version**: Rust, edition 2024, with the toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**:
- New: `agent-client-protocol` 5.9, with no features. It brings `futures`, `futures-concurrency`, `serde_json`, `uuid`, `rustc-hash`, `anyhow` and `tracing`, but no async runtime.
- Added to existing crates:
  - `coris_agent`: `futures`, `serde`, `serde_json`, `coris_git` (for `diff_texts`), `nix` (process-group signals; already in the workspace, gains its `signal` feature), and `tempfile` (dev).
  - `coris_ui`: `coris_agent`, plus `coris_agent/test-support` in dev.
- Already in use: `git2`, `rusqlite`, and `gpui-kit` (`list`, Markdown `TextView`, spinner, input).

**Storage**:
- The state database: the `agent_session` table, schema version 2.
- User settings: `[agents]`. Settings in every layer: `[sessions]`.
- Worktrees live under `[sessions] worktree_location`, and adapters installed by Coris under `<data dir>/agents/<id>`.

**Testing**:
- **`coris_agent` unit tests**:
  - registry merge and resolution order;
  - the reducer's merge rules (message ids, upserts, echo, plan ops);
  - option mapping and cancel paths;
  - path containment;
  - `ReviewStore` (record, snapshot, keep, reject, no longer applies, close turn);
  - naming, saved-session round trip, redaction.
- **In-process tests with the fake agent**:
  - start and version check;
  - two sessions on one process with routing, and updates buffered before the session id;
  - streaming, permissions, reads (2 s fallback), writes, edits written behind Coris's back;
  - cancel (abort error, 10 s local end);
  - load with replay dropped, resume, cannot resume, context lost, login needed, malformed lines.
- **Process tests** (`tests/process.rs`): missing program, initialize racing exit, stderr hint, a crash with reconnect, killing one of two agents (SC-007), the stop sequence, the idle stop.
- **`coris_git`**: worktree tests and `diff_texts`.
- **`coris_settings` and `coris_workspace`**: unit tests.
- **`coris_ui` window tests** with the fake agent: dialog and Install (stubbed), streamed reply, tool row states, the three permission outcomes with number keys, review Keep/Reject, the other-session dialog, drafts kept, Stop, restore (SC-008).

**Target Platform**: macOS and Linux desktop.

**Project Type**: a desktop application in a Cargo workspace. This feature touches `crates/coris_agent`, `coris_git`, `coris_settings`, `coris_workspace`, `coris_terminal`, `coris_ui` and `docs/ARCHITECTURE.md`.

**Performance Goals**:
- One process per agent (SC-010).
- A second session opens without a process start.
- A restored chat renders from the local copy in under 200 ms (SC-011).
- Text is buffered per frame, and the list is virtualised (SC-003).
- No protocol work runs on the main thread.

**Constraints**:
- No agent tokens are spent by Coris (FR-018, R14).
- Nothing runs when a folder opens or a session is restored; installs happen only on click (Principle III).
- No permission is answered without the user (FR-011).
- No credential is stored or logged (Principle IV).
- ACP types stay inside `coris_agent::acp` (Principle V).
- `unsafe` is forbidden.

**Scale/Scope**:
- One new dependency.
- 9 new modules in `coris_agent`, 2 in `coris_ui`, and the worktree module in `coris_git`.
- Seven existing views rewired.
- One table and two settings tables.

All Technical Context items are resolved in [research.md](./research.md).

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. Driver threads use `futures` channels (R2). The registry, reducer, permissions, review, naming, saving and traffic log live in `coris_agent`. `coris_agent → coris_git` is core on core. |
| II. Core logic tested | Pass. Unit tests, plus tests against the fake agent in process and as a subprocess (R3), plus window tests. The real adapters are checked by hand (quickstart §5). |
| III. Untrusted repositories | Pass. Agents start only on the user's start, resume or message. Installs happen only on click, at pinned versions. `[agents]` comes from the user layer only. Detection runs nothing (R12 drops Athas's `--version` probe). Every permission waits for the user. Reads and writes are confined to the session's directory, and every write is reviewable (R4, R5). Worktree writes pass the trust check. |
| IV. No credentials | Pass. `authenticate` is sent only for a method the user picked and never with a secret. Logins happen in the agent's CLI. `ANTHROPIC_API_KEY` is cleared, not stored. `env` values are never logged, and the traffic log redacts tokens (R13, R16). |
| V. Library types behind ours | Pass. `coris_agent::acp` is the only module that names the SDK. `git2` stays in `coris_git`, and `rusqlite` in `coris_workspace`. |
| VI. Simplicity | Pass. One new dependency, pinned. No new crate or trait. One diff implementation (`coris_git::diff_texts`). The fake agent is a script interpreter. |
| Platforms | Note. Process groups and SIGTERM are Unix-only; on Windows the process is killed. The login environment uses the login shell on Unix and falls back to the process environment elsewhere. Install uses `npm` from the login `PATH`. Paths go through `std::path`. |

Re-checked after the Phase 1 design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/027-agent-sessions/
├── plan.md
├── research.md            # R1–R16, with the Zed and Athas sources
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md
│   └── ui.md
└── tasks.md               # /speckit-tasks
```

### Source Code

```text
crates/coris_agent/Cargo.toml                 # agent-client-protocol, futures, serde_json, coris_git, nix; feature test-support; [[bin]] coris-fake-agent
crates/coris_agent/src/lib.rs                 # re-exports; AgentDefinition + InstallRecipe; builtins pinned; SessionId; AgentError
crates/coris_agent/src/registry.rs            # new: Registry, AgentEntry, Installed, CommandLookup, ResolvedCommand, install_command
crates/coris_agent/src/conversation.rs        # new: Entry types, Update, Conversation::apply (R8)
crates/coris_agent/src/review.rs              # new: ReviewStore (R5)
crates/coris_agent/src/process.rs             # new: spawn, pipe threads, Lines bridge, stop sequence, stderr ring, TrafficLog (R1, R9, R16)
crates/coris_agent/src/driver.rs              # new: AgentProcess, commands/events, routing, path rule, responders, idle clock (R2, R4)
crates/coris_agent/src/acp.rs                 # new: the only module using agent_client_protocol: initialize, session calls, handlers, conversions
crates/coris_agent/src/saved.rs               # new: SavedSession
crates/coris_agent/src/worktree.rs            # new: suggest_branch, worktree_dir, expand_home
crates/coris_agent/src/testing.rs             # new (test-support): Script, in-process fake
crates/coris_agent/src/bin/coris-fake-agent.rs  # new (test-support)
crates/coris_agent/tests/process.rs           # new
crates/coris_git/src/worktree.rs              # new
crates/coris_git/src/diff.rs                  # diff_texts, DiffSide::Proposed
crates/coris_git/src/lib.rs                   # trait additions, WorktreeInfo
crates/coris_git/tests/worktree.rs            # new
crates/coris_settings/src/lib.rs, layers.rs   # SessionSettings, AgentSettings, agents() user-only
crates/coris_workspace/src/state.rs           # agent_session table, v2 migration
crates/coris_terminal/src/shell.rs            # login_environment()
crates/coris_ui/Cargo.toml                    # coris_agent (+ test-support in dev)
crates/coris_ui/src/agent_sessions.rs         # new: AgentProcesses, AgentSessions, SessionView, pump, save/restore, idle check, window tests
crates/coris_ui/src/new_session.rs            # new: dialog, Install, worktree creation, window tests
crates/coris_ui/src/sessions.rs               # real rows, menu
crates/coris_ui/src/chat.rs                   # entries per R15, list, permission card, notices, turn summary
crates/coris_ui/src/composer.rs               # send/stop, modes, model, drafts
crates/coris_ui/src/diff_view.rs              # Proposed diffs; review tab with Keep/Reject
crates/coris_ui/src/editor.rs                 # buffer reads/writes for agents; gutter Keep/Reject
crates/coris_ui/src/dialog.rs                 # other-session permission dialog; quit confirmation
crates/coris_ui/src/title_bar.rs, status_bar.rs   # counters
crates/coris_ui/src/terminals.rs              # terminal sessions; login methods in a terminal
crates/coris_ui/src/lib.rs                    # Shell holds AgentSessions; quit hook; pane ↔ session; ACP log tab
crates/coris_ui/src/sample.rs                 # agent session samples removed (test-only leftovers)
crates/coris_ui/src/theme.rs                  # sizes for thought row, plan rows, inline diff, notices, number hints
docs/ARCHITECTURE.md                          # Agents (process per agent, review, install, worktrees in coris_git); deps table; crate graph; M6 done
```

**Structure Decision**:
- `acp.rs` is the only file that knows the SDK. A protocol upgrade touches it alone (ARCHITECTURE Risks).
- `process.rs` (OS pipes) is separate from `driver.rs` (sessions and routing), so the fake runs in process through the same driver with the `Channel` transport.
- In `coris_ui`, the state in `agent_sessions` is separate from the views (`sessions`, `chat`, `composer`, the review tab), because several views and panes read one session.

## Phases

1. **Core foundations**: the dependency, `SessionId`, `Conversation` with the R8 rules, `Registry` and `CommandLookup` with install recipes, `ReviewStore`, naming, `SavedSession`, redaction. Unit tests for all.
2. **Driver and process (US1, US2)**: `process.rs` (spawn, pipes, `Lines`, stop sequence, stderr ring, traffic log), `acp.rs` (initialize racing exit, new session, prompt, updates, conversions), `driver.rs` (routing, buffering before the session id, states), the fake agent and scripts, in-process tests, the bin and `tests/process.rs`.
3. **Permissions, files and review (US3, US3a)**: option kinds, the cancel paths, the path rule, reads (2 s fallback), writes, snapshot capture, `FileChanged` into `ReviewStore`. Tests.
4. **Lifecycle (US5)**: cancel (abort error, 10 s), close, crash and reconnect, idle stop, load with replay dropped, resume, cannot resume, context lost, login methods. Tests.
5. **Other cores**: the settings tables, the state table, `login_environment`, `coris_git` worktrees and `diff_texts`. Tests.
6. **UI, sessions and chat (US1, US2)**: `agent_sessions` (processes, pump, per-frame coalescing, save), the sidebar, the chat entries per R15, the composer, the counters. Window tests.
7. **UI, the dialog and worktrees (US1, US4)**: `new_session` with Install, validation, worktree creation, the shared-copy warning, Remove worktree. Window tests.
8. **UI, permissions and review (US3, US3a)**: the inline card with number keys, the other-session dialog, the review tab, the editor gutter, buffer reads and writes. Window tests.
9. **UI, lifecycle (US5, US6)**: Stop, End, Reconnect, Restart, restore at start, idle dot, quit confirmation, terminal sessions and login, panes bound to sessions, modes and models, the ACP log tab. Window tests.
10. **Polish**: remove the sample sessions; update Deviations, `ARCHITECTURE.md` and the M6 row; walk through `quickstart.md`, including the real adapters (SC-002) and the memory check (SC-010); compare with `shot`, and with the R15 patterns side by side.

## Deviations to record in `spec.md`

To be confirmed while building. Expected now:

| Where | Design | Built | Why |
|---|---|---|---|
| Permission card buttons | Three fixed buttons | The agent's offered options (one to four), with number hints | FR-009 and R5. Number keys follow R15 |
| Permission mode chip | Ask / Accept edits / Auto | The agent's own modes | FR-011, R6 |
| Composer agent selector | An agent menu | The session's agent only | FR-003 |
| Thought, plan, inline diff, turn summary, review tab, notices | Not drawn | As R15 | The spec needs them; built from existing tokens |
| Tool call card | Rows with dividers | Rows stacked in one quiet frame without inner dividers | R15 (Look and feel) |

## Complexity Tracking

There are no violations. Choices noted for review:

- **A binary in a core crate** (`coris-fake-agent`, test-support only). Subprocess tests need a real executable, and `CARGO_BIN_EXE_*` exists only for bins of the same package. It is not built by `cargo build` (the default member is `coris`) and is not shipped.
- **Four threads per agent process** (the driver plus three pipe threads), instead of an async runtime (R1, R2). There are a few agents at most, and it avoids a reactor dependency.
- **`coris_agent` depends on `coris_git`** only for the pure `diff_texts`, so there is one diff implementation.
