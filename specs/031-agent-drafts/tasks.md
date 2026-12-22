# Tasks: Agent drafts: commit message and pull request

**Input**: `specs/031-agent-drafts/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/draft-prompts.md`, `contracts/compare-url.md`, `quickstart.md`)

**Tests**: the constitution (II) requires them. Every task that adds core behavior ships its tests in the same change. Interactive UI (the sparkle, typing, Undo and Again, the dialog's fields and keys, the settings selectors) gets GPUI window tests that start the fake agent through `Starter::Fake`. No test runs a real adapter or reaches the network. Pull requests are tested against a local bare remote.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` marks a task that touches different files and depends on no unfinished task.

## Phase 1: Setup

No setup task: there is no new crate, dependency or feature flag (plan, Technical Context).

## Phase 2: Foundational (blocks every user story)

- [X] T001 [P] Add the setting `chat.draft_agent` in `crates/coris_settings/src/lib.rs`, following `data-model.md` `ChatSettings::draft_agent`:
  - Add `draft_agent: Option<String>` to `ChatSettings`, with `None` as its default.
  - Add `"chat.draft_agent"` to `USER_ONLY`.
  - Tests: absent and `null` read as `None`; the user layer sets it; a workspace or project layer is ignored; `write` at a non-user scope is refused.
- [X] T002 [P] Add `Policy::deny_all()` in `crates/coris_agent/src/permissions.rs`, with every action at `Level::Deny` and no rules (research R2). Tests: `decide` returns `Deny` for each `PermissionKind`, including Read and Fetch.
- [X] T003 Add `AgentProcess::open_draft(session, workdir)` in `crates/coris_agent/src/driver.rs` (research R1; contracts/draft-prompts.md "Session" steps 1–5). It adds an `AgentCommand::OpenDraft`, which opens through `session/new` like `open`, then:
  - sets `read_only`;
  - opens without prompt suggestions (the same `promptSuggestions: false` meta as a side fork);
  - when the agent reports its modes, sends `session/set_mode` with `SessionModes::side_mode()` for `Set(id)` (keeping the mode for `Keep`/`Unavailable`) before the queued prompt.

  Also change `READ_ONLY_REASON` in `crates/coris_agent/src/lib.rs` to "Refused: this session is read only" and update the side-chat tests that assert it.

  Tests in `crates/coris_agent/src/driver/tests.rs` with a fake script that has `modes` (`default`, `plan`):
  - `Script::calls` shows `session/set_mode:plan` before `session/prompt:<text>`;
  - with `Policy::deny_all()` set, a `Write` step is refused and `AskPermission` for read, edit and command is refused with no `pending_request`;
  - an `Ask` step is declined;
  - no `promptSuggestions` is offered;
  - with no plan mode, the prompt goes out and writes are still refused.

  (depends on T002)
- [X] T004 [P] Create the module `crates/coris_agent/src/drafts.rs` (with `mod drafts` and re-exports in `crates/coris_agent/src/lib.rs`), with these shared pieces (research R4, R9):
  - `DraftKind`.
  - `DraftState` (`data-model.md` `CommitDraft.state`).
  - `DraftAgentError` (`data-model.md` `DraftAgentError.NotInstalled`, `DraftAgentError.NoAgent`) with its `Display`.
  - `draft_agent(&Registry, Option<&str>)`.
  - `streaming(&str)`, which drops a leading fence line and a trailing fence.

  Tests:
  - `draft_agent`: the set agent when it is an installed chat agent; unset gives the first installed chat agent in registry order (Claude Code before Codex); a set agent that is missing or CLI-only gives `NotInstalled`; nothing installed gives `NoAgent`.
  - `streaming` on partial fences.
- [X] T005 Add `AgentSessions` draft plumbing in new `crates/coris_ui/src/agent_sessions/drafts.rs` and `crates/coris_ui/src/agent_sessions.rs` (`data-model.md` `DraftRun.tag` with `DraftTag`, `DraftRun.process`, `DraftRun.session`, `DraftRun.agent_session`, `DraftRun.text`, "Events"; research R1, R3):
  - `drafts: Vec<DraftRun>` and `DraftTag`.
  - `start_draft(agent, workdir, prompt, tag)`: `ensure_process`, then `open_draft`, then `set_policy(Policy::deny_all())`, then `prompt`. It never calls `send_policy`.
  - `stop_draft(tag)`.
  - In `on_session_event`, route draft ids first (before side chats and resolvers). Emit `AgentSessionsEvent::DraftText { tag, text }` when the joined `Entry::Agent` text grows. On `TurnEnded` or a failure, emit `DraftEnded { tag, outcome }`.
  - End through `close_side` and add the agent session id to `hidden_forks`.
  - Drafts count as at work for the idle stop and `replace_outdated`.
  - Drafts stay out of `sessions`, alerts, title-bar counts and saved state.

  Window test with a fake `Say` script:
  - two drafts with different tags run at once on one process, and each gets its own text and end;
  - the sidebar and history list no new session;
  - nothing is saved.

  (depends on T003, T004)

**Checkpoint**: a hidden, read-only draft session can be started and streamed. No feature uses it yet.

## Phase 3: User Story 1 — Draft the commit message (P1) 🎯 MVP

**Goal**: the sparkle drafts a message into the commit box from staged (or all) changes, in the style of recent commits. The box offers Undo and Again and never commits.

**Independent test**: two staged files, fake agent as the agent for drafts. Pressing the sparkle streams text into the empty box and "Drafted by Fake from 2 staged files · Undo · Again" appears. Nothing is committed and no session appears in the sidebar.

- [X] T006 [P] [US1] Add the git reads for the commit draft in new `crates/coris_git/src/drafts.rs`, with trait methods in `crates/coris_git/src/lib.rs` (research R5; `data-model.md` `CommitDraftSource.patch`, `.cut`, `.paths`, `.staged`, `.subjects`):
  - `Repository::recent_subjects(n)`: a revwalk from HEAD, newest first; empty on an unborn HEAD.
  - `Repository::commit_draft_input(limit)`:
    - staged paths only when something is staged;
    - otherwise staged, unstaged and untracked changes against HEAD, or against the empty tree on an unborn HEAD;
    - the patch built with `patch_text`, with `cut` taken from its marker.

  Integration tests on `tempfile` repositories: staged only; nothing staged; unborn HEAD; a 40,000-byte change is cut while `paths` lists every file; 25 commits give 20 subjects.
- [X] T007 [P] [US1] Add the commit prompt and its rules in `crates/coris_agent/src/drafts.rs`:
  - `commit_prompt(&CommitDraftSource)`, exactly as in contracts/draft-prompts.md "Commit message prompt";
  - `clean_commit(&str)` (research R4);
  - `CommitDraft` with `start`, `stream`, `finish`, `fail`, `stop`, `user_edit`, `undo`, `again` and the "Drafted by" line text (`data-model.md` `CommitDraft.before`, `.text`, `.count`, `.staged`, `.agent`, `.state` and its Transitions table).

  Tests:
  - the prompt holds the subjects, the file list, the cut note only when cut, and no remote URL;
  - `clean_commit` on a bare message, a fenced message, a preamble with a colon and a blank line, and an empty reply;
  - one test per row of the Transitions table, including Again keeping the original `before`;
  - a box that had text before the draft: the change raised by setting `before` or a streamed text is not a user edit (`CommitDraft.text` equals it).

  (depends on T004)
- [X] T008 [US1] Remove the 004 ask:
  - In `crates/coris_agent/src/lib.rs`: `commit_message_prompt`, `commit_message_reply` and their tests.
  - In `crates/coris_ui/src/agent_sessions.rs`: `Shell::ask_for_message`, `take_asked_message`, `Shell.asked_message` and its observer.
  - In `crates/coris_ui/src/git_panel.rs`: `AskForMessage` and `fill_message`, if it becomes unused.

  Keep `MESSAGE_DIFF_LIMIT`. Update or remove the window tests that relied on the old visible turn. (depends on T007)
- [X] T009 [US1] Build the sparkle and the draft flow in `crates/coris_ui/src/git_panel.rs` (plan "Design notes › Commit box"; spec US1.1–US1.9):
  - **Sparkle button.**
    - Button `commit-ai-{name}` with label "Draft commit message", `Codicon::Sparkle` in the `AGENT` color.
    - Enabled when the block has any change and `draft_agent` is `Ok`. Otherwise disabled with the reason as tooltip: "No changes", "<agent> is not installed", or "Install an agent in Settings › Agents".
    - While running it is Stop (`Codicon::DebugStop`).
  - **Trust.** In an untrusted block, `ask_trust` comes first.
  - **Starting.** Read `commit_draft_input` and `recent_subjects` on the background executor, then `start_draft` with `DraftTag::Commit(root)`. Keep `Option<CommitDraft>` on `SourceBlock`.
  - **Streaming.** On `DraftText`, set the textarea to the streamed text. On `DraftEnded`, finish or fail.
  - **Typing.** A textarea change whose value differs from `CommitDraft.text` stops the draft.
  - **Line under the box.** "Drafted by <agent> from <n> staged files" or "changed files", with Undo · Again. In Failed, the reason with Again.
  - **Removal.** The line goes on commit or when the box is cleared.

  Window tests with the fake agent and a temporary repository:
  - US1 Independent Test, and HEAD and the index unchanged (SC-003);
  - US1.1 disabled with no changes and with the agent missing;
  - US1.3 "from 3 changed files";
  - US1.4 Stop shown and the box editable;
  - SC-002: after the fake's first `Say` chunk, the box holds that text on the next frame (no wait on the turn's end);
  - US1.5 typing stops and keeps the text, and Stop does the same;
  - US1.6 Undo and Again;
  - US1.7 Commit stays disabled with nothing staged;
  - US1.8 empty reply and process exit restore the text, with the reason;
  - US1.9 clear removes the line;
  - an untrusted folder asks before the agent starts;
  - a draft keeps running after the selected repository changes.

  (depends on T005, T006, T007, T008)
- [X] T010 [US1] Hook up Git › Draft Commit Message and the palette in `crates/coris_ui/src/menus.rs`: register the handler for `menu::DraftCommitMessage` in `Shell::menu_handlers`. It runs the T009 start on the selected repository block and focuses its box. When nothing applies, a toast gives the reason. Window test: the palette entry "Git: Draft Commit Message" is enabled and starts a draft. (depends on T009)

**Checkpoint**: MVP. A commit message is drafted, edited and committed by the user.

## Phase 4: User Story 2 — Draft and create a pull request (P2)

**Goal**: "Create Pull Request…" opens a dialog with a drafted title and body against a chosen base. Create pushes with git, then opens the provider's compare page. Nothing leaves the machine before that.

**Independent test**: a branch two commits ahead of `main` with a local bare remote. The dialog shows "feature into main ▾" and a drafted title and body that follow the PR template. Cancel leaves the remote untouched. Create pushes the branch and opens the compare URL.

- [X] T011 [P] [US2] Add the pull request settings in `crates/coris_settings/src/lib.rs` (`data-model.md` `GitSettings::pull_request`: `PullRequestSettings.provider`, `.source`, `.destination`, `.destination_branch`; `PullRequestProvider`):
  - serde names `"github"` and `"gitlab"`;
  - every field defaults to `None`.

  Tests: defaults; parse; an unknown provider is rejected as other enums are; the keys are written and read at the project scope.
- [X] T012 [P] [US2] Add the git reads for the pull request in `crates/coris_git/src/drafts.rs` and `crates/coris_git/src/lib.rs` (research R5, R6, R13; `data-model.md` `PullRequestSource.head`, `.base`, `.commits`, `.more`, `.patch`, `.cut`, `.paths`, `.template`):
  - `Repository::pull_request_source(head, base, limit)`: base is `<remote>/<branch>` when it exists, else the local branch; the merge base; commits oldest first, capped at 100; the diff of the head tree against the merge base; the template from the head commit's tree.
  - `pull_request_template`: the spec's order, any letter case, several files in a template folder give none, capped at 4,000 bytes.
  - Make the per-remote `refs::default_branch` public as `Repository::remote_default_branch(remote)`.

  Integration tests:
  - two commits ahead;
  - none ahead;
  - a template under `.GitHub/Pull_Request_Template.md`;
  - a template only on the head branch (not checked out);
  - several templates;
  - 120 commits;
  - `remote_default_branch` with and without `<remote>/HEAD`.
- [X] T013 [P] [US2] Add `Repository::push_to(remote, branch)` in `crates/coris_git/src/repo.rs` and `crates/coris_git/src/lib.rs` (research R11; contracts/compare-url.md "Push"; `data-model.md` `Pushed`):
  - the comparison is read through `git2`: equal, or the remote branch a descendant of the local one, gives `UpToDate`;
  - the push is `git push -u <remote> refs/heads/<b>:refs/heads/<b>` through `run_git_env`, never forced.

  Integration tests against `git init --bare`:
  - the first push creates the branch and sets the upstream;
  - a second call returns `UpToDate` without running git;
  - a remote branch ahead of the local one (fast-forward of it) returns `UpToDate` without running git;
  - a new local commit is pushed;
  - a diverged remote returns `GitError::Command` with git's output and the remote is unchanged;
  - pushing to a second remote named `fork`.
- [X] T014 [P] [US2] Add `compare_url` in `crates/coris_git/src/remote.rs` (research R7; contracts/compare-url.md "URL" and its table; `data-model.md` `CompareRequest.provider` (enum `Forge`), `CompareRequest.source_url`, `CompareRequest.destination_url`, `CompareRequest.head`, `CompareRequest.base`, `CompareRequest.title`, `CompareRequest.body`, `CompareUrl.url`, `CompareUrl.body_in_url`). It includes `encode_query` beside `encode_segment`. Unit tests:
  - GitHub same repository;
  - GitHub fork (`owner:head`);
  - GitHub Enterprise host;
  - GitLab with nested groups;
  - ssh, scp and https remotes;
  - `https://user:token@…` never leaks the token (SC-005);
  - a local path and `file://` are refused;
  - branch names with `/`, `#` and non-ASCII;
  - a 9,000-byte body is left out with `body_in_url == false`.
- [X] T015 [P] [US2] Add the pull request rules and prompt in `crates/coris_agent/src/drafts.rs` (research R4, R12, R13; `data-model.md` `PullRequestForm.head`, `.base`, `.bases`, `.title_edited`, `.body_edited`, `.draft`, `.ahead`):
  - `pull_request_prompt(&PullRequestSource)`, exactly as in contracts/draft-prompts.md "Pull request prompt";
  - `split_pull_request(&str)`;
  - `PullRequestForm` with `change_base`, `can_create`, user edits per field;
  - `initial_base(setting, worktree_base, remote_default)`;
  - `pull_request_target(&Head, has_remote)`, giving "Not on a branch" or "No remote to push to".

  Tests:
  - the prompt with and without a template, the "and N more" note, no remote URL;
  - `split_pull_request` with a `#`/`Title:` heading, quotes, fences and a title-only reply;
  - `change_base` before and after an edit;
  - `can_create` with an empty title, not ahead and ahead;
  - the base order of US2.3;
  - each target case.

  (depends on T004)
- [X] T016 [US2] Build the pull request dialog in new `crates/coris_ui/src/pull_request.rs`, with its frame function in `crates/coris_ui/src/dialog.rs` (plan "Design notes › Pull request dialog"; spec US2.2–US2.10, Edge Cases):
  - **Layout.** Top row: head, "into" and the base selector ▾ listing the destination remote's branches. Then a one-line title, a multi-line body, and a footer with Cancel and "Create pull request" (primary).
  - **Opening.** Trust check first; the source is read in the background. When ahead, `start_draft` with `DraftTag::PullRequest(id)` and stream into the fields the user has not edited. When not ahead, the edge-case message and Create disabled. A missing agent says "<agent> is not installed", with a link to Settings › Agents, and the fields stay usable.
  - **Base change.** Draft again per `change_base`.
  - **Closing.** Cancel and Escape stop the draft and close the dialog.
  - **Create.**
    1. `compare_url` first; an error shows the failure dialog and nothing is pushed.
    2. Push through `GitPanel::run` with a new `GitOp::PushTo { branch, remote }` in `crates/coris_ui/src/git_panel.rs`, so the trust check and `dialog::failure` are shared.
    3. On success: the clipboard when `!body_in_url`, then `cx.open_url`, close, and the toast of contracts/compare-url.md "Notices".
    4. On an error the dialog stays open with its text.

  Window tests with a temporary repository, a bare remote and the fake agent:
  - US2 Independent Test;
  - US2.4 streaming with the fields editable;
  - US2.5 template headings in the body;
  - US2.6 base change before and after an edit;
  - US2.7 Escape pushes nothing (the bare remote checked with `git2`, SC-003);
  - US2.8 push and the URL recorded by the test platform;
  - US2.9 a diverged remote shows the error and keeps the dialog;
  - "no commits ahead" disables Create.

  (depends on T005, T011–T015)
- [X] T017 [US2] Add the entry points (research R12; spec US2.1, FR-006, Edge Cases). Each one opens T016's dialog through `Shell::open_pull_request(root, head, worktree_base)`:
  - **Git Graph.** "Create Pull Request…" in `graph_branch_menu` for a local chip only, after Push Branch, in `crates/coris_ui/src/graph_view.rs`.
  - **Session menu.** `session_menu::Item::CreatePullRequest` for worktree sessions, with the session's branch and `base`, in `crates/coris_ui/src/session_menu.rs` and `crates/coris_ui/src/chat.rs`.
  - **Menu bar.** The `menu::CreatePullRequest` handler in `crates/coris_ui/src/menus.rs`: the selected repository's current branch, or a toast with the `pull_request_target` reason.

  Window tests:
  - each entry opens the dialog for the right head and base;
  - the item is absent on a remote chip (spec Deviations);
  - "Not on a branch" for a detached HEAD;
  - "No remote to push to" for a repository without remotes: a disabled item with that tooltip in the branch menu and the session menu (as `title_menu::disabled_because`), and a toast from the menu bar and palette (spec Deviations).

  (depends on T016)
- [X] T018 [US2] Wire Settings › Git › Pull request creation in `crates/coris_ui/src/git_settings_view.rs` (research R8):
  - replace `pull_rows`' static chips with Provider (GitHub, GitLab), Source and Destination (the repository's remotes, with owner/repository from the URL, "(missing)" for a stale name) and Destination branch (a text field);
  - write `git.pull_request.*` at the repository folder's scope;
  - remove the "Not available yet" caption;
  - keep the lock at User and Workspace;
  - show the keys in SAVED AS.

  Update the 026 test `per_repository_groups_lock_at_user_and_issue_and_pr_are_disabled` so that it checks only Issue linking stays disabled. Window tests: a pick writes the project file; the dialog then uses the chosen source remote and destination branch (US2.3, US2.8). (depends on T011, T016)

**Checkpoint**: a pull request goes from a branch to the provider's page without leaving Coris to write it.

## Phase 5: User Story 3 — Choose the agent for drafts (P2)

**Goal**: Settings › Agents chooses which agent writes drafts.

**Independent test**: set "Agent for drafts" to the fake agent. The next commit draft reads "Drafted by <fake agent>".

- [X] T019 [US3] Add the "Agent for drafts" row in `crates/coris_ui/src/settings_view.rs` (research R9; spec US3.1–US3.3):
  - It goes under the agents table and before "+ Add agent", with the description "Writes commit messages and pull requests. Runs read only.".
  - It is a dropdown of the installed chat agents, reusing the pattern of `agent_control` in `crates/coris_ui/src/general_view.rs`.
  - "<first agent> (default)" removes `chat.draft_agent`; another pick writes it to the user layer.
  - A stale value is drawn `SUBTLE` with "not installed".

  Window tests:
  - US3 Independent Test (the pick writes the user file and the next sparkle reads "Drafted by Fake");
  - US3.3 a missing agent disables the sparkle with "<agent> is not installed", and the dialog's fields stay editable.

  (depends on T001, T009)

## Phase 6: Polish & cross-cutting

- [X] T020 Add the credential test for SC-005 in `crates/coris_agent/src/drafts.rs` (or `crates/coris_ui/src/pull_request.rs` when it needs the window). The setup:
  - a repository whose remote URL carries a token;
  - a `credential.helper` script that prints a password;
  - `GH_TOKEN` set.

  Run a commit draft, a pull request draft, a push to a bare remote and `compare_url`. Assert that no secret appears in the prompts sent (fake `Script::calls`), the URL, the protocol log or the saved state. (depends on T009, T016)
- [X] T021 [P] Update `docs/ARCHITECTURE.md`:
  - **Agents:** a "Drafts (`031`)" item covering the hidden read-only session, the mode before the prompt, the deny-all policy, what is sent and that nothing is saved.
  - **Source control:** `push_to` and the compare page.
  - **Settings:** `git.pull_request` at the repository's scope, and `chat.draft_agent` as user only.
  - **The `coris_agent` crate row:** mention `drafts`.
- [X] T022 [P] Mark `004-git-panel` FR-014 and US3 scenario 6 as superseded by `031` in `specs/004-git-panel/spec.md`. Mark `026-settings-git` FR-003's Pull request creation as wired by `031` in `specs/026-settings-git/spec.md`.
- [X] T023 Check the visuals: run `cargo run -p coris_ui --features visual-test --example shot -- <repo> <out.png> changes` and compare the commit box (sparkle, the "Drafted by" line) with `AgentFlow.dc.html` card 5. Compare the dialog with card 6 by running the app. Record any difference in the spec's Deviations table.
- [ ] T024 Run the quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. Then walk through `quickstart.md` "Manual walk-through" with the real adapters.

## Dependencies

- **Phase 2:**
  - T001, T002 and T004 run in parallel.
  - T003 needs T002.
  - T005 needs T003 and T004.
- **US1 (Phase 3):**
  - T006 and T007 can start after T004, in parallel with T005.
  - T008 needs T007.
  - T009 needs T005–T008.
  - T010 needs T009.
- **US2 (Phase 4):**
  - T011–T015 need only Phase 2's T004 (T015) or nothing (T011–T014), and can start at once.
  - T016 needs T005 and T011–T015.
  - T017 and T018 need T016.
  - US2 does not need US1. It shares only the Phase 2 plumbing.
- **US3 (Phase 5):** T019 needs T001 and, for its test through the sparkle, T009.
- **Polish:** after the stories it covers. T024 is last.

Story order: US1 (MVP) → US2 → US3. US2 and US3 can run in parallel with US1 once Phase 2 is done.

## Parallel examples

- **Phase 2:** T001 (settings), T002 (permissions) and T004 (drafts module) touch different crates or files.
- **US1:** T006 (`coris_git/src/drafts.rs`) with T007 (`coris_agent/src/drafts.rs`).
- **US2:** T011 (settings), T012 (`coris_git/src/drafts.rs`), T013 (`coris_git/src/repo.rs`), T014 (`coris_git/src/remote.rs`) and T015 (`coris_agent/src/drafts.rs`) together. T012 and T013 both add trait methods in `coris_git/src/lib.rs`, so merge them with care.
- **Polish:** T021 with T022.

## Implementation strategy

1. **MVP.** Phase 2, then US1 (T001–T010). Stop and check the US1 Independent Test and the quality gates. This already replaces the 004 ask.
2. **Pull requests.** US2 (T011–T018): the core pieces first (all `[P]`), then the dialog, the entry points and the settings.
3. **Agent choice.** US3 (T019).
4. **Polish.** T020–T024, ending with the full gates and the manual walk-through.
