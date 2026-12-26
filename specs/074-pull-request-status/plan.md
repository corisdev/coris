# Implementation Plan: Pull request status

**Branch**: `feat/074-pull-request-status` | **Date**: 2026-12-26 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/074-pull-request-status/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `94ba595`: `screens/PullRequest.dc.html` cards 1–15.

## Summary

The questions the spec left to the plan are answered (research R1, R4, R6, R8, R9). One request reads a pull request with its checks, reviews, rules and the settings of its repository;
ten sessions need about a twentieth of the user's hourly limit. `gh pr merge --auto` merges at once when nothing is left to wait for, so Coris sends GitHub's own
request instead, which refuses then. A module `github` in `coris_git` runs `gh` and decides the merge switch and the timing; a module `pull_request` in `coris_agent` holds
the messages, what is told, and the rules of "Fix failing checks". One reader in `coris_ui` serves all windows.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new crate in the workspace; `serde_json`, already there, is used in `coris_git` too. Outside: `gh`, optional.

**Storage**: a field in the saved session, a new transcript entry, a field in a message; a table `hint_closed` in the state database, schema 18; two user settings.

**Testing**: `cargo test` with a stand-in for `gh` and no network; GPUI window tests; one ignored test that reads a public repository ([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux; nothing that is harder on Windows.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: a failure shows within 45 s (SC-001); 10 sessions stay under 500 points an hour (SC-003).

**Constraints**: `gh` and git run off the interface's thread; a log is read as a stream and only its last lines are kept.

**Scale/Scope**: eight user stories; up to hundreds of checks for a pull request.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Reading, timing, marks, the switch and its questions are in `coris_git`; messages, news and `Fixing` in `coris_agent`. |
| II. Core logic is tested | yes | Tables of `data-model.md` as tests; window tests of both dialogs. |
| III. Untrusted until the user says | yes | Only trusted folders; `gh` runs outside of them, without a shell, told host and repository. Text from GitHub is quoted, never obeyed. "Fix failing checks" allows no tool call. |
| IV. No credentials | yes | `gh` holds the login. No command that prints a token, nothing logged, the environment's token passed on unread. |
| V. Protocols behind our own types | yes | GitHub's JSON is read inside `coris_git::github`; `PullRequest` and its parts are Coris's. |
| VI. Simplicity | yes | Two core modules, no crate, no trait. The stand-in replaces the program, not a type. |

## Project Structure

### Documentation (this feature)

```text
specs/074-pull-request-status/
├── spec.md
├── plan.md
├── research.md            # R1–R14
├── data-model.md
├── contracts/{gh,core-api,ui}.md
├── quickstart.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/coris_git/src/
├── github.rs                              # NEW: Place, PullRequest, Check, Mark, Trouble
├── github/{gh,query,log,schedule,merge}.rs# NEW: the process, requests and answers, a log's end, timing, the switch
└── repo.rs                                # merge_keeping_conflicts, left_over
crates/coris_git/tests/
├── github.rs, github_live.rs              # NEW; the second is ignored
└── fixtures/gh                            # NEW: the stand-in
crates/coris_agent/src/
├── pull_request.rs                        # NEW: messages, news, Fixing, SavedPullRequest, PrLine
├── compose.rs, transcript.rs, saved.rs    # AttachmentSource::Text, OutgoingMessage.fixing, the entry
└── conversation.rs, driver.rs             # Entry::PullRequest, note
crates/coris_settings/src/lib.rs           # two keys
crates/coris_workspace/src/state.rs        # hint_closed, schema 18
crates/coris_ui/src/
├── github.rs                              # NEW: the reader all windows share
├── github/{chip,popover,comments,switches,merge_dialogs,fixing,bars,news}.rs  # NEW
├── chat.rs, sessions.rs, composer.rs      # chip, line, attachment
├── worktree_run.rs, dialog.rs             # Archive with "Merged in #n"
├── general_view.rs, git_settings_view.rs  # notifications, the switch
└── visual.rs                              # views for screenshots
docs/ARCHITECTURE.md
specs/{014,023,026,027,028,065}-*/spec.md
site/content/docs/                         # git, agents, privacy, planned
```

**Structure Decision**: `coris_git` already knows remotes, forges and compare pages, and `coris_agent` depends on it. The dialog that creates a pull request (`031`, `pull_request.rs` in `coris_ui`) stays as it is.

## Design notes

**What GitHub reports is the only truth.** The switch, the marks and the row follow the last read. A press changes nothing but "Turning on…" until then (FR-019).

**A merge can only come from a question.** `Change` has private fields; the way to one that merges goes through `Question::press` with a fresh read. A window cannot send one by mistake (FR-016, FR-017).

**One reader.** Windows tell it which working copies they show; it reads for all, one request at a time for each host. With no open, trusted folder that has a branch on GitHub it does nothing.

**A push is seen in git, not guessed.** The remote-tracking ref moves whoever pushed.

**A try is an ordinary message.** It goes through the same door as the user's, with a mark. Permissions and modes do not know of it.

## Order of work

1. Core: `gh`, reading, marks, timing. Then the reader and the setting that switches it off.
2. **US1** and **US6** together: a chip that cannot say why it is missing would raise questions.
3. **US2**, then **US3**, **US4**. *These can ship: Coris only reads.*
4. **US7**, then **US5**, then **US8**.
5. Documents, gates, screenshots, checks by hand.

## Risks

| Risk | Handling |
|---|---|
| The requests that change something were read, not tried | Quickstart, by hand 5 to 8, before US7 is released |
| An administrator's merge goes past rules without a word (R7) | Nothing is sent unless a read right before says ready; about a second is left |
| With a queue, a pull request that gets ready in that second is queued, not refused (R6) | The dialog says that GitHub adds it to the queue |
| GitHub adds states or renames reasons | Unknown words have a meaning in `data-model.md`; reasons are shown as they come |
| A log leads the agent astray while the user is away | US5 is off by default, three tries, no text of people, the mode's rules for every tool |
| The hourly limit is shared with the user's other tools | The answer's headers say when to come back |

## Spec adjustments found while planning

Made in `spec.md`, marked "Planning, 2026-12-26":

1. `github.com` and `*.ghe.com` only; GitHub Enterprise Server shows nothing (R3).
2. The message of "Fix failing checks" also asks to commit and push. Without it a try would end without a new commit, and the switch would go off after the first.
3. In a merge queue there is no switch but a line; "Merge Now" adds to the queue (R6, R7).
4. "Open Merge Editor" asks, then merges the base into the branch here (R14).
5. Notifications also for merged and for "GitHub turned it off", as card 13 has it.
6. One request at a time for a host, not for a repository.
7. The lines in the chat are saved with it.
8. The assumptions on `gh`, on the settings of the repository and on the reasons are replaced by what was tried.

## Complexity Tracking

No violation.
