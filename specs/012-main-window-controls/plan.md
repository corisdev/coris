# Implementation Plan: Main window controls not covered by other specs

**Branch**: `feat/012-main-window-controls` | **Date**: 2026-12-18 | **Spec**: [spec.md](./spec.md)

**Research**: `research.md` · **Data model**: `data-model.md` · **Contracts**: `contracts/cli-handoff.md`,
`contracts/ui.md` · **Check**: `quickstart.md`

## Summary

This plan covers four pieces the other specs left out.

1. **The Terminal tab of a chat session runs the agent's CLI on the same conversation.**
   - An agent's CLI gains an optional `resume` argument list (R1).
   - While the CLI runs, the session is closed in the adapter and the chat is locked (R2).
   - When the CLI exits, the chat reloads the conversation from the agent with the replay shown, so
     the CLI's turns appear (R3).
2. **A 3 px green bar marks the lines the selected session's agent added.** A pure function over the
   review store computes them (R5), and the editor's gutter decoration strip draws them (R6).
3. **File tabs show the git status letter** taken from the Changes tab's data (R7).
4. **The composer's agent control becomes a menu.** Picking another agent opens a New session
   draft that holds the text (R8).

## Technical Context

**Language/Version**: Rust (pinned in `rust-toolchain.toml`)

**Primary Dependencies**:

- No new dependency.
- `coris_git::diff_texts` is used for line mapping.
- The gpui-kit editor's `GutterDecoration` draws the bar.
- The ACP calls (`session/close`, `session/load`) are already wrapped in `coris_agent::acp`.

**Storage**:

- No new table.
- New optional settings key `[agents.<id>.cli].resume` (user layer).
- The hand-off state is runtime only.

**Testing**:

- `cargo test`.
- `coris_agent` unit tests cover `resume_command` and `agent_lines` (several turns, rejected hunks,
  user edits, created and deleted files).
- Driver tests with the fake agent of `coris_agent::testing` cover the hand-off: close, refusal
  while `in_terminal`, and the reload appending only the turns after the local copy (R3).
- A `coris_git` test covers `RepoStatus::kind_of`.
- `coris_ui` window tests cover the agent menu, the tab letter, the bar after edits, and the locked
  composer and its unlock when a fake terminal exits.

**Target Platform**: macOS and Linux. The CLI starts through `coris_terminal` with `std::path` and
no shell wrapping, as today.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**:

- The CLI is on screen within 3 s (SC-002).
- The tab letter follows the Changes tab within 1 s (SC-004).
- Typing is not slowed: the bar is recomputed on the background executor, latest wins.

**Constraints**:

- One writer per conversation (FR-005).
- No credentials (FR-003).
- No git authorship for the bar (FR-008).
- Nothing is sent to an agent when picking another agent (FR-011).
- A load costs no model tokens.

**Scale/Scope**: files up to a few thousand lines for the bar; a handful of sessions per window.

## Approach

### Core: `coris_agent`

| Module | Change |
|---|---|
| `lib.rs` | `Command.resume: Option<Vec<String>>`. Built-in `resume` for Claude Code and Codex. `AgentDefinition::resume_command`. `cli_launch` and `CliLaunch`: the pure choice of what the Terminal tab starts (data-model.md). `SessionInfo.in_terminal` (`#[serde(skip)]`). |
| `driver.rs` | `hand_off(session)`: refuses during a turn; `session/close` when offered, else a local forget; the driver forgets the session, so nothing can be sent to it until it is reloaded. `reload(…, users)` (`OpenMode::ReloadFromAgent`): loads with the replay gathered unseen and emits only the turns after the local copy's `users` user messages (R3). |
| `lib.rs` / `AgentProcess` | `hand_off(id)` and `reload(id)` passed to the driver. |
| `review.rs` | `agent_lines(path, current) -> Vec<Range<usize>>` (R5). |
| `testing.rs` | The fake agent records `session/close` and replays a scripted history on `session/load`. |

### Core: `coris_git` and `coris_settings`

| Crate | Change |
|---|---|
| `coris_git` | `RepoStatus::kind_of(rel_path) -> Option<ChangeKind>` |
| `coris_settings` | `CommandSettings.resume: Option<Vec<String>>`; schema and defaults updated |

### UI: `coris_ui`

| File | Change |
|---|---|
| `agent_sessions.rs` | `user_definition` carries `resume`. `open_session_cli(id)`: follows `cli_launch`, waits for the turn, calls `hand_off`, starts `resume_command` as a bound tab, observes its exit and then calls `reload`. `send_message` refuses while `in_terminal`. The draft is moved into `open_draft` for US4. |
| `terminals.rs` | `TerminalTab.bound`. On selecting the tab, a chat session with no bound tab starts its CLI. Legend and fallback slot on the right of the bar. `+` uses the selected session's directory. |
| `composer.rs` | `disabled_reason` covers `in_terminal` ("Continuing in Terminal") and adds a "Show Terminal" button. `ComposerMenu::Agent` and the agent menu (contracts/ui.md). |
| `new_session.rs` | `open_draft` accepts a preselected agent and a moved draft (text, attachments, tokens). |
| `settings_view.rs` | `open_settings_at(SettingsSection)`, used by "Add Agent…" in both menus (New session's now opens Agents too). |
| `editor.rs` | A gutter decoration collection per doc. `set_agent_lines(doc, rows)`. `FileView.agent_legend`. Legend in the path bar. |
| `lib.rs` | On `Edited`, on review changes and on a change of selected session, recompute agent lines in the background for the open docs. `file_tabs` fills `TabInfo.change` from `GitPanel::change_of`. |
| `git_panel.rs` | `change_of(abs_path)`. |
| `chat.rs` | Status letter in `file_tab`. |

### Docs

- `docs/ARCHITECTURE.md` › Agents: the **Terminal** bullet describes the hand-off (resume command,
  close, lock, reload from the agent), and the **Review after the write** bullet mentions the bar
  computed from the review store.
- Deviation rows that point at `012` are updated:
  - `018-editor` (status letter, Green bar);
  - `010-search` (status letter);
  - `020-terminal` ("Same session as Chat");
  - `019-lsp` (bar "Not drawn").

## Order of work (each step ends with its tests passing)

1. US3, the tab letter: `kind_of`, `change_of`, `TabInfo.change`, rendering, window test.
2. US2, the bar:
   1. `agent_lines` with unit tests.
   2. The gutter strip, the recompute triggers and the legend.
   3. A window test for the edit above a marked line and on one.
3. US1, the hand-off:
   1. `resume` in settings and the registry, then `resume_command`.
   2. The driver's `hand_off` and `ReloadFromAgent` with fake-agent tests.
   3. The terminal binding, the legend and the fallbacks.
   4. The composer lock with window tests.
   5. The walk-through for Claude Code and Codex (quickstart 1–3).
4. US4, the agent menu, moving the draft into a New session draft, and `open_settings_at`; window
   tests.
5. Docs, deviation rows, the visual comparison, and the full quality gates.

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates do not depend on GPUI | Pass. The resume command, the choice of what to launch (`cli_launch`, added after `/speckit-analyze` C1), hand-off, reload, line computation and status lookup are in `coris_agent`, `coris_git` and `coris_settings`; `coris_ui` renders and forwards. |
| II. Core logic is tested | Pass. Each core addition has unit or fake-agent tests in the same step (Order of work). |
| III. Repository code is untrusted | Pass. Nothing starts until the user selects the Terminal tab; the CLI is the user's installed program, not repository code. The worktree path is the session's, already trust-checked by `027`. No permission is decided for the user; inside the CLI, the CLI asks. |
| IV. No credentials | Pass. The CLI gets the login environment and the agent's `env` only; Coris reads no CLI credential. |
| V. Protocols behind own types | Pass. `session/close` and `session/load` stay inside `coris_agent::acp`; `resume_command` returns Coris's `Command`; `ChangeKind` is Coris's own type. |
| VI. Simplicity | Pass. No new crate, trait or dependency. The window's single terminal list is kept, with one field added (R4). `agent_lines` is one function. |

Re-checked after Phase 1 design: unchanged, pass.

## Project Structure

### Documentation (this feature)

```text
specs/012-main-window-controls/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R8
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── cli-handoff.md
│   └── ui.md
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source code

```text
crates/coris_agent/src/{lib.rs, driver.rs, review.rs, testing.rs}
crates/coris_git/src/lib.rs            # RepoStatus::kind_of
crates/coris_settings/src/lib.rs       # CommandSettings.resume
crates/coris_ui/src/{agent_sessions.rs, terminals.rs, composer.rs, new_session.rs,
                     settings_view.rs, editor.rs, lib.rs, git_panel.rs, chat.rs}
docs/ARCHITECTURE.md
```

**Structure Decision**: Existing crates only; the changes follow the module layout above.

## Complexity Tracking

No constitution violation.
