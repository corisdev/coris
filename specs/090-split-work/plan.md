# Implementation Plan: Split work between sessions

**Branch**: `feat/090-split-work` | **Date**: 2026-12-26 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/090-split-work/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `457c74c`: `screens/SplitWork.dc.html` cards 1–12, `screens/SettingsPermissions.dc.html`.

## Summary

One more tool of Coris's own server, `split_work`, over the way `089` built. A new core module `split` holds the proposal, the card's draft, the split
with its parts, the state of each part, when results go, and all words. The split is saved in the lead's `SessionInfo`; each part names its lead.
`AgentSessions` reads git before it shows a card, starts the parts after the press, and brings one message back. `coris_ui::split_view` draws the card,
the line over the message box and the results; the group in Sessions follows that of `066`.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: none new.

**Storage**: fields in the saved session's head (`split`, `part`, `mode`) and in a message (`proposed_by`, `results`); one key in `permissions`. No new table.

**Testing**: `cargo test` with the fake agent, which calls the tool; GPUI window tests ([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux; nothing that is harder on Windows.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: git is read and worktrees are made off the interface's thread; a card is up within a second in an ordinary repository.

**Constraints**: nothing starts before the press on that card (SC-003).

**Scale/Scope**: 2 to 4 parts, one open split for each lead; four user stories.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Proposal, draft, states, "may results go", the message and the words are in `coris_agent::split`; the interface reads git, starts sessions and draws. |
| II. Core logic is tested | yes | The table of the quickstart; window tests of FR-020 and FR-021. |
| III. Untrusted until the user says | yes | No tool in a folder that is not trusted, checked again at the press. `session_split` cannot be Allow. A part's mode can only be stricter than the settings. Setup commands need their own approval (`065`), asked once. |
| IV. No credentials | yes | None is touched. Prompts and results stay out of the traffic log. |
| V. Protocols behind our own types | yes | `split_work` arrives as `SessionCall::Split`; `git2` stays in `coris_git`. |
| VI. Simplicity | yes | One module in core and two in the interface; worktrees, setup, queue, archive and cards are those of `065`, `066` and `089`. No trait, no crate, no dependency. |

## Project Structure

### Documentation (this feature)

```text
specs/090-split-work/
├── spec.md
├── plan.md
├── research.md            # R1–R10
├── data-model.md
├── contracts/{core-api,ui}.md
├── quickstart.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/coris_agent/src/
├── split.rs, split/tests.rs         # NEW: proposal, draft, split, states, results, words
├── between.rs, between/tools.rs     # SessionCall::Split, who may propose, the tool
├── permissions.rs                   # the action, a session's stricter mode
├── lib.rs                           # SessionInfo.{split, part, mode}
├── compose.rs, queue.rs             # OutgoingMessage.{proposed_by, results}
├── conversation.rs, saved.rs        # an open card and a split after a restart
└── process.rs, driver.rs, transcript.rs   # the log, the export

crates/coris_ui/src/
├── agent_sessions/split.rs          # NEW: ground, start, stop, results
├── agent_sessions/split_tests.rs    # NEW: window tests
├── split_view.rs                    # NEW: card, line over the message box, prompt, results, Archive Parts
├── agent_sessions.rs, agent_sessions/between.rs, worktree_run.rs
├── session_messages.rs, chat.rs, composer.rs, sessions.rs, session_menu.rs, menus.rs, dialog.rs
├── permissions_view.rs
└── visual.rs                        # the view `split`
```

## Design notes

- **Before the card** (R2). The rules that need no git decide first. Then a background task reads the last commit, the branch, uncommitted files and
  the branches that exist. No repository or commit is a refusal without a card. Until the answer is there the call counts nowhere as "needs you".
- **The press** (R3). The call leaves the list of open calls first, so no second press starts anything. The split is saved as running, the worktrees are
  made one after the other, each part that has one is started, and the lead's call is answered with what runs.
- **The state of a part** is never stored where it can be read: it comes from its session, except how its last turn ended, which the transcript does not
  say and the split keeps (`Part.ended`).
- **Results** (R5) go when `Split::due` says so: looked at after each event of a part, once more after git was read, and only in a running split.
  Stop, a restart and an early send leave that state for good.
- **Setup** (R6). The parts share one question for the commands of `.coris/worktree.toml`; the rest is that of one session.

## Order of work

1. Core: `split`, the call in `between`, the permission, the saved fields, the log.
2. User Story 1: ground, card, start, answer.
3. User Story 2: states, results, the message idle and busy.
4. User Story 3: Sessions, the line, Stop All Parts, Archive Parts….
5. User Story 4: restart.
6. Settings, menus, documents, screenshots, gates.

## Risks

| Risk | Answer |
|---|---|
| Results go too early, in the moment between two turns of a part | A part with a message on its way, or a queue that goes on, works. Looked at again after git was read. |
| Results go twice | A split leaves `Running` in the same update in which the message is handed over. |
| The agent stops waiting while the worktrees are made | The parts the user approved run; the step says so afterwards. |
| Stop All Parts during a setup | The command is stopped, the setup is dropped, and the prompt waits in the part's paused queue. |
| Codex gives up after five minutes | The card expires as the spec says; nothing was started. |

## Spec adjustments found while planning

- **Branch names** come from the part's title, as those of a new session come from its task. The tool takes no branch: one thing less to check.
- **The mode** on the card is Coris's own (Ask, Accept edits, Auto), which holds for every agent. The agents' own modes have other names in each agent,
  and a part starts in its agent's default like any new session. A part keeps the mode as an upper bound: a stricter setting later still wins.
- **When no part could start**, the lead is told so in the answer to its call and no results follow: the same sentence would start a second turn.
- **After "Send Results Now" with parts at work**, the button is there again for those parts once one of them ends.

## Complexity Tracking

No deviation from the constitution.
