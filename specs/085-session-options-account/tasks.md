# Tasks: Session options, account and folders

**Input**: `specs/085-session-options-account/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/acp.md`, `quickstart.md`)

**Tests**: required by the constitution (II). Every task that adds core behavior ships its tests in the same change; driver tests run over both protocol versions. Interactive UI gets GPUI window tests with the fake agent. No test runs a real adapter.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [X] T001 Add the empty modules `crates/coris_agent/src/folders.rs` and `crates/coris_ui/src/agent_sessions/options.rs` with their `mod` lines in the same change as their first use (T020, T008); no dependency and no feature flag is added (research R1, `contracts/acp.md`)

## Phase 2: Foundational (blocks US1 and US2)

- [X] T002 Options in `crates/coris_agent/src/lib.rs`: `ConfigKind::Speed` and `ModelSetting`, the new fields of `ConfigChoice`, `is_faster()`, `Choice`. Follow `data-model.md` for `ConfigChoice.kind`, `ConfigChoice.description`, `ConfigChoice.switch` and the lengths names and descriptions are cut at. Tests: a session saved before reads as before; `is_faster` for a boolean and a list; long and multi-line texts
- [X] T003 ACP in `crates/coris_agent/src/acp.rs`, `acp/v1.rs`, `acp/v2.rs`: declare boolean options over version 1; read booleans, categories and descriptions into `ConfigChoice`; send a boolean as a boolean (`contracts/acp.md`; research R5). Tests: boolean, list, grouped list, unknown category, both versions (depends on T002)
- [X] T004 Fake agent in `crates/coris_agent/src/testing.rs` and `testing/wire_v2.rs`: `options`, `refuse_config`, `resume_forgets_config`; efforts that depend on the model; each `set_config_option` recorded in order with the prompts (`contracts/acp.md`, "The fake agent") (depends on T003)
- [X] T005 Queue of choices in `crates/coris_agent/src/driver.rs`: last reported options per session; one choice at a time in the order of `data-model.md` "Choice"; prompts held while it is not empty; `SessionEvent::ChoiceRefused` with the held message; replaces `queued_config` and the silent `Done::ConfigSet` failure (research R3). Tests in `driver/tests.rs`: order, refused, gone, a change just before Send, a queued message, Stop while holding (depends on T004)
- [X] T006 `Open` carries the choices to hold; they are applied again after load and resume, skipping what the agent already reports, in `crates/coris_agent/src/driver.rs`; `reconnect` passes the saved ones in `crates/coris_ui/src/agent_sessions.rs` (research R4). Tests: a resume that forgets the model sets it before the prompt; an option that is gone is left out; a model that is gone is refused (depends on T005)

**Checkpoint**: no message can go out on another model than the one shown. Useful alone, also without the rest.

## Phase 3: User Story 1 — Choose the model before the first message (P1) 🎯 MVP

**Goal**: the draft has the model menu, and the first turn runs on the choice.

**Independent test**: a fake agent of three models; pick the second and an effort in a trusted folder and send: both are recorded before the prompt. Not trusted: no agent starts, the last known list shows.

- [X] T007 [P] [US1] State schema 15, `agent_options`, with read and write in `crates/coris_workspace/src/state.rs` (research R6; `data-model.md` "Last known options"). Tests: migration from 14, round trip, survives a reopen
- [X] T008 [US1] Warm session in `crates/coris_ui/src/agent_sessions.rs` and `agent_sessions/options.rs`: keep `Config` and `State` by agent and folder; send draft choices to it; write the last known options at the first report, before a choice (research R2, R6). Tests: kept, replaced when the agent answers, dropped with the draft (depends on T006, T007)
- [X] T009 [US1] `model_menu` in `crates/coris_ui/src/composer.rs` takes options, agent name and a callback instead of `SessionInfo` (plan, "One model menu"); a session's menu looks and works as before
- [X] T010 [US1] Model button in `crates/coris_ui/src/new_session.rs`: model and effort, "Reading models…", "Default model" as text when there is nothing to pick, the terminal's text (US1.1, 1.2, 1.7, 1.8); `NewSession.choices` per agent (US1.3, 1.6); a chosen model that is gone goes back to the default and the button says so. Window tests: the independent test, US1.6 (depends on T008, T009)
- [X] T011 [US1] Choices from the draft to the new session: `Request` and `StartSession` in `crates/coris_ui/src/new_session.rs` and `agent_sessions.rs`; `attempt_requests` gives them to attempts with the first attempt's agent, and the line under the composer says so (FR-008). Tests: US1.4; attempts with two agents (depends on T010)
- [X] T012 [US1] The refused line with "Choose a Model" and "Send with Default" over the composer of the draft and of a session, message and attachments back in the composer, in `crates/coris_ui/src/agent_sessions/options.rs` and `composer.rs` (US1.5; design card 2). Window tests: both buttons; no prompt recorded before one is pressed (depends on T011)
- [X] T013 [US1] Palette "Choose Model…" opens the menu of the shown draft or session, in `crates/coris_ui/src/palette.rs` and `menus.rs`. Window test

**Checkpoint**: US1 works alone.

## Phase 4: User Story 2 — Fast mode, Ultracode and the like (P1)

**Goal**: the agent's own options are in the model menu.

**Independent test**: options for speed, for the model's settings and of an unknown category: the first two show, the third does not; a switch reaches the agent.

- [X] T014 [US2] Rows under Effort in `crates/coris_ui/src/composer.rs`: switch for a boolean, row of two to four choices, menu for more; name and description of the agent; the menu stays open; keyboard and screen reader names (US2.1, 2.2, 2.5, FR-020; design cards 3 and 4). Window tests: the independent test, each form (depends on T009)
- [X] T015 [US2] The rocket on the model button with its tooltip, gone with the option; a refused option goes back and a line says why, in `crates/coris_ui/src/composer.rs` and `agent_sessions/options.rs` (US2.3, 2.4, 2.6, 2.7). Window tests: refused, changed by the agent, a model without the option (depends on T012, T014)

**Checkpoint**: US1 and US2 ship together.

## Phase 5: User Story 3 — See who is logged in, switch and log out (P2)

**Goal**: the usage panel shows the account, and logs in and out.

**Independent test**: an agent that reports an account: name and address show; Log Out asks, Cancel sends nothing, Log Out reaches the agent once, then "Not logged in".

- [X] T016 [US3] Hide `accounts` and `authStatus` in `TrafficLog`, `crates/coris_agent/src/process.rs`, before anything asks for the account (research R8). Tests: request, answer and update, both directions, no address, name or organization left
- [X] T017 [US3] Account in the core: `AccountState` and `Account` per `data-model.md` "Agent account" (`Account` as defined there: no `Serialize`, a `Debug` without its fields), `AgentInfo.account` and `.logout` in `crates/coris_agent/src/lib.rs`; `auth_status`, `logout` and the update in `acp.rs`, `acp/v1.rs`, `acp/v2.rs`; commands, events and the answer of `authenticate` in `driver.rs`; the fake's `account` and `logout` in `testing.rs`, `testing/wire_v2.rs` (`contracts/acp.md`; research R7). Tests: every state, active accounts, an unknown state, logout and its failure, both versions (depends on T016)
- [X] T018 [US3] `AgentAccount` global in `crates/coris_ui/src/windows.rs`; ACCOUNT in the panel and "Log in" in the sidebar in `crates/coris_ui/src/agent_usage.rs`; asked when the panel opens, on Refresh and after a login or logout (US3.1, 3.2, 3.8; design card 5). Window tests: logged in, logged out, not reported, an agent that does not run and is not started (depends on T017)
- [X] T019 [US3] Login and logout: `login_in_terminal` by agent in `<data>/agents`, the list of ways to log in, the account asked when the terminal exits, "Login needed" notices that follow, in `crates/coris_ui/src/agent_sessions.rs`, `agent_usage.rs`, `chat.rs`; the Log Out dialog in `dialog.rs` with the working sessions of every window and Cancel in focus; the failure toast with "Try Again" (US3.3 to 3.7, FR-011 to 013; design card 6; research R9); palette "Log In to Agent…" and "Log Out of Agent…" in `palette.rs`. Window tests: the independent test, failure, one and several ways, no process in a user's folder, nothing but the dialog logs out (depends on T018)

**Checkpoint**: US3 works alone.

## Phase 6: User Story 4 — Work in more than one folder (P2)

**Goal**: one session reads and writes in several folders under the same rules.

**Independent test**: a session with an added folder: the fake gets both, reads and writes in both, and is refused in a third.

- [X] T020 [P] [US4] `folders::check` and the names of paths in several folders in new `crates/coris_agent/src/folders.rs` (research R12). Tests: inside, around, twice, the own folder, a link, a file, a missing folder
- [X] T021 [US4] Limits: `Session.roots` per `data-model.md` "Session folders" (`Session.roots`) in `contained`, `crates/coris_agent/src/driver.rs`; several roots in `follow.rs`; added folders in `Policy.roots` and as a layer that may not loosen in `permissions.rs` and `crates/coris_ui/src/permissions_view.rs` (research R11, FR-015 to 017). Tests: added folder passes, third folder refused, a link out refused, a stricter rule holds, a looser one does not, trust taken away refuses at once (depends on T020)
- [X] T022 [US4] `SessionInfo.extra_folders` per `data-model.md` "Session folders" (`SessionInfo.extra_folders`) in `crates/coris_agent/src/lib.rs`; `additionalDirectories` on new, load, resume and fork and the capability in `acp.rs`, `acp/v1.rs`, `acp/v2.rs`; the fake's `folders` in `testing.rs`, `testing/wire_v2.rs` (`contracts/acp.md`). Tests: every request, saved and read again, a folder gone or not trusted left out and named (US4.7) (depends on T006, T021)
- [X] T023 [US4] `SetFolders` in `crates/coris_agent/src/driver.rs`: wait for the turn, background tasks and sub-agents; Cancel; `session/resume`, else `load` with its replay dropped; choices applied again; before the next queued message; a failure keeps the old list with a notice (`Session.folder_change` in `data-model.md`; research R10, FR-019). Tests: each of these, both versions (depends on T022)
- [X] T024 [US4] Draft: "Also work in" and "Another Folder…" in the folder picker, "api +1", the line under the composer, disabled with several attempts or an agent that cannot, in `crates/coris_ui/src/new_session.rs`; the question of trust in `dialog.rs`; the warning about another session in the same working copy (US4.1, 4.3, 4.8; design cards 7 and 8). Window tests: add with trust, Cancel adds nothing, attempts (depends on T022)
- [X] T025 [US4] Session: "Add folder…" in the composer's "+", the list with × and the worktree text, "added after this turn" with Cancel and "Add Now" whose question names what ends, in `crates/coris_ui/src/composer.rs`, `agent_sessions/options.rs`, `dialog.rs`; palette "Add Folder to Session…" in `palette.rs` (US4.2, 4.4, 4.6). Window tests: add, remove, wait and cancel, background tasks (depends on T023, T024)
- [X] T026 [US4] The folder's name with each change in `crates/coris_ui/src/chat.rs` and `review_diff.rs`, keep and reject there; the Restore dialog's line in `dialog.rs` (US4.5, FR-018). Tests: a change in an added folder is reviewed and rejected; Restore leaves it alone (depends on T022)

**Checkpoint**: US4 works alone.

## Phase 7: User Story 5 — Type the command one knows (P3)

**Goal**: a command that the agent has only in its terminal leads to Coris's control.

**Independent test**: `/logout` with an agent that does not offer it: nothing is sent and the line shows; with one that offers it, it is sent.

- [X] T027 [P] [US5] `own_control` in `crates/coris_agent/src/compose.rs` (research R13; `data-model.md` "Typed command"). Tests: each command, text after it, offered by the agent
- [X] T028 [US5] The line and its button on Send in a session and in the draft, in `crates/coris_ui/src/agent_sessions/options.rs`, `agent_sessions.rs`, `new_session.rs`; each button opens the control of T013, T019 or T025 (US5.1, 5.2; design card 2). Window tests: the independent test, the draft (depends on T013, T019, T025, T027)

## Phase 8: Polish

- [X] T029 [P] `docs/ARCHITECTURE.md` (Agents: options and held messages, account, folders; the state table) and the specs FR-024 names: `specs/027-agent-sessions/spec.md`, `specs/015-settings-permissions/spec.md`, `specs/064-checkpoints-fork/spec.md`
- [X] T030 [P] `site/content/docs/agents/chat.mdx`, `permissions.mdx`, and `site/content/docs/reference/privacy.mdx` for the account
- [X] T031 Compare the draft, model menu, usage panel and folder list with `SessionOptions.dc.html` through `crates/coris_ui/examples/shot.rs`; the check by hand in `quickstart.md` with both agents, over version 2 for Claude Code (only its resume without a prompt was tried). Step 5 logs out the whole computer: only with the user's word
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T032 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`

## Dependencies

- T002 → T003 → T004 → T005 → T006 → US1 → US2.
- US3 needs nothing of US1 or US2. US4 needs T006. US5 needs the controls of US1, US3 and US4.
- Two tasks that edit `driver.rs`, `composer.rs` or `agent_sessions.rs` do not run at the same time, also across stories.

## Parallel examples

- Beside the foundation: T007 (state), T016 (log), T020 (folders), T027 (typed commands).
- US1: T009 while T008 is in work. US4: T024 and T026 after T022, apart from `dialog.rs`. Polish: T029 with T030.

## Implementation strategy

1. Foundation, then US1: the MVP. It also ends the silent change of model.
2. US2, and ship both.
3. US3, then US4, each shipped when its checkpoint holds; US5 last.

T032's gates run at the end of every story, not only at the end.
