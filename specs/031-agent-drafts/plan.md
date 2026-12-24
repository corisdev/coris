# Implementation Plan: Agent drafts: commit message and pull request

**Branch**: `feat/031-agent-drafts` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/031-agent-drafts/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `dae88b2`: `screens/AgentFlow.dc.html` (cards
5 and 6), `SourceControl.dc.html`, `Settings.dc.html`, `SettingsGit.dc.html` and `MenuBar.dc.html`.
The later design commits up to `f57d32b` change these screens only by switching to Codicons and
renaming Boron to Coris. The sparkle is `Codicon::Sparkle`, as it already is in code.

## Summary

The sparkle in the commit box drafts a message, and "Create Pull Request…" drafts a pull request
in a dialog. In both cases Coris opens a short hidden session of the agent for drafts
(`chat.draft_agent`, user only; by default the first installed chat agent).

- **Hidden session.** `AgentProcess::open_draft` makes the session read only, turns its prompt
  suggestions off and sets the agent's plan or read mode before the prompt.
- **Policy.** The session gets a deny-all `Policy`, so nothing waits for a card.
- **Session plumbing.** `AgentSessions` runs it like the merge editor's resolver: it streams
  `DraftText` and ends with `DraftEnded`, then closes and deletes the agent session.
- **Prompts and rules.** `coris_agent::drafts` builds the prompts from plain structs that
  `coris_git` reads through `git2`: the staged or all changes, the recent subjects, the commits
  and diff from the merge base, and the pull request template from the head's tree. It cleans
  the reply and holds the rules: Undo, stop on edit, draft again only while untouched, which
  agent, and the base order.
- **Create pull request.** Pressing it builds the provider's compare URL first. Coris then
  pushes through the `git` CLI with a plain `push -u` to the Source remote, and only when that
  remote lacks or is behind the branch. Last, it opens GitHub's or GitLab's new pull request page
  with the title and body filled in (clarified). A body that would make the URL too long goes to
  the clipboard instead.
- **Settings.** Settings › Git › Pull request creation becomes real: four `git.pull_request`
  keys at the repository's folder scope. Settings › Agents gains "Agent for drafts".
- **Replaced.** The old visible-turn ask of `004` FR-014 is removed.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency.

- `git2` 0.21 for reads: merge base, revwalk, trees.
- The `git` CLI for the push.
- `agent-client-protocol` 5.9 with its current features, inside `acp.rs` only.
- `gpui-kit` 0.13 for the dialog, the textareas and `cx.open_url`.
- Percent-encoding is a small function beside the existing `encode_segment`.

**Storage**:

- `chat.draft_agent` in the user settings file.
- `git.pull_request.*` in the repository folder's `.coris/settings.json`.
- A draft and its session are in memory only. Nothing goes into SQLite.

**Testing**: `cargo test`, with no network. In detail:

- `coris_git`: temporary repositories and a local bare remote.
- `coris_agent`: the driver `Harness` and the scripted fake agent (modes, `Write`, permission
  steps).
- `coris_ui`: GPUI window tests with `Starter::Fake`.

See [research R14](./research.md#r14-testing-without-network) and
[quickstart](./quickstart.md).

**Target Platform**: macOS and Linux. Paths use `std::path`, and git runs without a shell.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**:

- The first drafted words reach the field within 1 s of arriving (SC-002): one frame-batched
  event per update, as chat does.
- Git reads for a draft run on the background executor.

**Constraints**:

- Tokens are spent only on the user's press (027 FR-018).
- Nothing is committed, pushed or opened before Commit or Create pull request (FR-004, FR-007,
  SC-003).
- No credentials are stored, logged or sent (FR-010, SC-005).
- No ACP or `git2` type leaves its crate.

**Scale/Scope**:

- The diff is cut at 16,000 bytes, with every path listed.
- At most 100 commits and 20 subjects, and a template of up to 4,000 bytes.
- One draft per repository block and one per open dialog, run at the same time.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Prompts, the reply clean-up, `CommitDraft`, `PullRequestForm`, `draft_agent`, `initial_base` and `pull_request_target` are in `coris_agent::drafts`. Git reads, `push_to` and `compare_url` are in `coris_git`. The settings are in `coris_settings`. `coris_ui` renders, forwards presses and keys, and runs the session plumbing as it already does for resolvers. |
| II. Core logic is tested | yes | Each core function and transition has a unit or integration test; the sparkle, the dialog and the settings rows have window tests (R14). |
| III. Untrusted until the user says | yes | Drafts start only on a press. An untrusted folder asks with `trust_git` before the agent starts or git pushes. The draft session refuses every write, permission and question itself (R2), so it never approves anything on the user's behalf. The project-layer PR keys only name existing remotes and act only on the user's press (R8). |
| IV. No credentials | yes | The push uses the user's credential helper and SSH agent. The compare URL drops userinfo. No provider API or token is used (R7). The SC-005 test checks the prompt, the URL, the log and the state. |
| V. Protocols behind our own types | yes | `open_draft`, `Policy::deny_all` and `SessionModes` are Coris types. `CommitDraftSource`, `PullRequestSource`, `Pushed` and `CompareUrl` are plain structs. |
| VI. Simplicity | yes | No crate, trait or dependency is added. `DraftRun` follows `Resolver` rather than a shared abstraction (two uses with different starts: fork against new). The old `004` ask is removed, not kept beside it. |

No principle is violated, so there is no Complexity Tracking table.

The post-design re-check is unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/031-agent-drafts/
├── plan.md
├── research.md                  # R1–R14
├── data-model.md                # settings, git sources, CommitDraft, PullRequestForm, DraftRun
├── quickstart.md                # automated checks, manual walk-through
├── contracts/
│   ├── draft-prompts.md         # session steps, both prompts, what is never sent
│   └── compare-url.md           # push, GitHub/GitLab URLs, length rule, notices
└── tasks.md                     # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_settings/src/lib.rs     # ChatSettings::draft_agent; USER_ONLY += "chat.draft_agent";
                                     #   GitSettings::pull_request (PullRequestSettings, PullRequestProvider)
crates/coris_git/src/
├── lib.rs                           # trait: recent_subjects, commit_draft_input, pull_request_source,
│                                    #   push_to, remote_default_branch; CommitDraftSource, PullRequestSource, Pushed
├── drafts.rs                        # new: the three readers + pull_request_template (git2 only)
├── remote.rs                        # compare_url, CompareRequest, CompareUrl, Forge, encode_query
├── refs.rs                          # default_branch(repo, remote) made reachable through the trait
├── repo.rs                          # push_to via run_git_env
└── tests/                           # bare-remote push, sources, template, unborn HEAD
crates/coris_agent/src/
├── drafts.rs                        # new: prompts, streaming/clean_commit/split_pull_request,
│                                    #   CommitDraft, DraftState, PullRequestForm, draft_agent,
│                                    #   initial_base, pull_request_target + unit tests
├── permissions.rs                   # Policy::deny_all
├── driver.rs                        # AgentCommand::OpenDraft: read_only, no suggestions,
│                                    #   side mode applied before the queued prompt
├── lib.rs                           # mod drafts; READ_ONLY_REASON text; remove commit_message_prompt/_reply
└── driver/tests.rs                  # open_draft: plan mode before prompt, write/permission refused, no card
crates/coris_ui/src/
├── agent_sessions.rs                # drafts: Vec<DraftRun>; start_draft/stop_draft; DraftText/DraftEnded;
│                                    #   route first in on_session_event; hidden_forks; idle stop counts drafts;
│                                    #   remove ask_for_message/take_asked_message
├── agent_sessions/drafts.rs         # new: DraftRun and its event handling (beside side_chat.rs)
├── git_panel.rs                     # sparkle "Draft commit message" (enabled with any change), Stop,
│                                    #   the "Drafted by" line with Undo · Again or the reason; CommitDraft per
│                                    #   block; trust before the first draft; GitOp::PushTo; remove AskForMessage
├── pull_request.rs                  # new: the dialog view (head into base ▾, title, body, Cancel, Create)
│                                    #   over dialog.rs's frame; PullRequestForm; push then open_url, notice
├── dialog.rs                        # pull_request frame function (one dialog = one function there)
├── graph_view.rs                    # branch menu of a local chip: "Create Pull Request…"
├── session_menu.rs, chat.rs         # Item::CreatePullRequest for worktree sessions
├── menus.rs                         # handlers for menu::DraftCommitMessage, menu::CreatePullRequest
├── settings_view.rs                 # Agents: "Agent for drafts" row under the table
└── git_settings_view.rs             # Pull request creation rows become real controls at folder scope
docs/ARCHITECTURE.md                 # Agents: "Drafts (031)"; Source control: PR creation + push_to;
                                     #   Settings: git.pull_request and chat.draft_agent
```

**Structure Decision**: no new crate. `coris_agent::drafts` and `coris_git`'s `drafts.rs` are
single files beside `suggestion.rs`/`queue.rs` and `history.rs`, as earlier features did. The
dialog view gets its own file in `coris_ui` because it has state and its own tests, as
`rebase_view.rs` does. Its frame comes from `dialog.rs` (013).

## Design notes

**Commit box.**

- *The sparkle.* `icon_button("commit-ai-{name}", "Draft commit message", Codicon::Sparkle, AGENT)`
  replaces the 004 button.
  - It is enabled when the block has any change and `draft_agent` returns `Ok`. Otherwise it is
    disabled with the reason as its tooltip: "No changes", "<agent> is not installed" or
    "Install an agent in Settings › Agents".
  - While a draft runs, it is a Stop button (`Codicon::DebugStop`).
- *Starting a draft.* After the trust check, the panel reads `commit_draft_input` in the
  background. It then calls `AgentSessions::start_draft(agent, root, commit_prompt(..),
  DraftTag::Commit(root))` and keeps `CommitDraft::start(before = current text)`.
- *Streaming.* `DraftText` sets the textarea to `draft.stream(text)`. The textarea's `Change`
  event compares its value with `draft.text`; a difference is a user edit, which stops the draft
  (`stop_draft(tag)`).
- *The line under the box* is drawn from `CommitDraft`. A commit, or a box cleared to empty,
  drops the draft (US1.9).
- *Menu and palette.* Git › Draft Commit Message and the palette run the same start on the
  selected repository block and focus its box.

**Pull request dialog.** The entry points (graph branch menu, worktree session "⋯", Git menu, and
the palette) call `Shell::open_pull_request(root, head, worktree_base)`.

- *Opening.* After the trust check, the dialog opens at once with empty fields and "reading…".
  In the background it reads the settings and remotes, `initial_base`, the base list and
  `pull_request_source`.
  - When the head is ahead of the base, the dialog starts the draft. Otherwise it shows "<head>
    has no commits that <base> does not have" and Create stays disabled.
- *Streaming.* `DraftText` runs `split_pull_request(streaming(text))` and fills each field the
  user has not edited.
- *Changing the base.* When `PullRequestForm::change_base` says so, the running draft stops and
  the dialog reads the source and drafts again.
- *Closing.* Cancel and Escape stop the draft and close the dialog.
- *Create.*
  1. `compare_url` is built first. An error shows the failure dialog and nothing is pushed.
  2. `GitOp::PushTo { branch, remote: source }` runs through `GitPanel::run`, so the trust check
     and `dialog::failure` are shared.
  3. On `Pushed` or `UpToDate`, the body goes to the clipboard when `!body_in_url`, then
     `cx.open_url(url)` runs, the dialog closes and the toast of the contract appears.
  4. On an error, the dialog stays open with its text.

**Settings.**

- *Agent for drafts.* A row in `settings_view.rs`, after the agents table and before "+ Add
  agent", reuses `agent_control`'s dropdown. It writes `chat.draft_agent` to the user layer;
  the "(default)" choice removes it.
- *Pull request creation.* In `git_settings_view.rs`, the four rows read and write
  `git.pull_request.*` at the selected repository folder's scope. The group stays locked at
  User and Workspace. The SAVED AS card shows the keys.

**Architecture.** `docs/ARCHITECTURE.md` gets:

- a "Drafts (`031`)" item under Agents: the hidden read-only session, mode, deny-all policy,
  what is sent and that nothing is saved;
- under Source control, a sentence on `push_to` and the compare page;
- `git.pull_request` and `chat.draft_agent` in Settings.

## Spec adjustments found while planning

These are applied to `spec.md` in this change:

- **Clarifications.** Both are answered (2026-12-22): the compare page in the browser, and the
  first installed chat agent as the default. The references in US2, FR-009 and FR-011 are
  updated to match.
- **Git Graph entry.** `038-graph-branch-menu` added a branch menu after this spec was written.
  The entry is now "Create Pull Request…" in the branch menu of a local branch chip, not in the
  commit menu. US2.1 and FR-006 are updated, and the Deviations row is removed because the
  entry now matches the design.
- **Menu bar.** `035-menu-bar` exists and already declares both Git items for this spec. The
  Assumption "The menu bar has no spec yet" is replaced.
- **Long bodies.** When the body would make the compare URL longer than 8,000 bytes, it goes to
  the clipboard and the notice says so (R7). This is added to US2.10.
- **Providers.** Settings › Git › Pull request creation › Provider offers GitHub and GitLab
  (Bitbucket's page cannot take a title or body). This is added to Assumptions.

## Adjustments from `/speckit-analyze`

- **Push.** No push happens when the remote branch already holds the head's commits (equal, or
  the remote is a descendant). US2.8, R11, the contract and T013 now say so.
- **Disabled "Create Pull Request…".** Coris's own menus (graph branch menu, session "⋯") show
  the item disabled with its reason. The system menu bar and the palette show the reason as a
  toast instead. This is recorded in the spec's Deviations table and in R12.
- **GitLab forks.** The target project of a GitLab fork is left to GitLab, which proposes the
  fork's parent. This is recorded in the spec's Assumptions and in the contract.
- **Base.** The `main` fallback of R13 is now part of US2.3. US2.1 names the session header's
  "⋯" menu.
- **`CommitDraft.text`.** It starts at `before` and follows every text the draft sets, so the
  UI's own `set_value` is never taken for a user edit (data model, T007).
- **Tasks.** T009 gains a test for SC-002 and the quickstart a timed step for SC-004. T004, T005
  and T014 cite each data-model field.

## Adjustments found while building

- `AgentProcess::open_draft` sets the deny-all policy itself, so the UI does not call
  `set_policy` for a draft.
- A draft fails ("every mode of this agent acts without asking") when the agent has no mode
  that reads or asks (`SideMode::Unavailable`), instead of running in a mode that acts.
- `draft_agent` takes the registry's `&[AgentEntry]` and returns the entry.
- `compare_url` reuses `encode_segment` for the query; no separate `encode_query`.
- The recent commit subjects are part of `CommitDraftSource`; there is no separate
  `recent_subjects` trait method.
- `CommitDraft::line` also reads "Drafting with <agent>…" while the draft runs.
- `GitPanel::with_trust(root, then)` is the trust check shared by the sparkle and the pull
  request dialog; `GitPanel::push_to` runs `Op::PushTo` and reports `PushedTo`.
- The pull request dialog shows a missing agent's reason on its status line; there is no
  link to Settings › Agents in the dialog.
- `coris_git::web_repository(url)` gives "owner/repo" for the Source and Destination rows.
- The session "⋯" menu shows "No remote to push to" in a toast rather than as a disabled item
  (spec Deviations).
- SC-005's test cannot set `GH_TOKEN` in the test process (`std::env::set_var` is `unsafe` in
  edition 2024, and `unsafe` is forbidden). It covers a token in the remote URL and a credential
  helper's password across prompts, the opened page and every file Coris writes.
