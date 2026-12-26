# Tasks: See what a folder brings before trusting it

**Input**: `specs/091-folder-contents/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/core-api.md`, `contracts/ui.md`, `quickstart.md`)

**Tests**: required by the constitution (II) and FR-013 to FR-016. Every task ships its tests in the same change. The gates start no real agent; the tests that do are ignored and run by hand. Interactive UI gets GPUI window tests.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [X] T001 `sha2` in `crates/coris_project/Cargo.toml` from the workspace, landing with its first use (T003), and the module `crates/coris_project/src/brings.rs` with its line in `lib.rs` (research R1, R6)

## Phase 2: Foundational (blocks every story)

- [X] T002 `Entry`, `Contents`, reading under the limits, and the checkout of a folder (`dir`, `root`, `main`) in `crates/coris_project/src/brings.rs`; `Entry.kind` and `Entry.place` as defined in `data-model.md` "Entry"; `Entry.text` as defined there: plain, values `***`, invisible characters visible, cut in the middle (research R2, R3; FR-001, FR-005). Tests: subfolder, linked worktree, main checkout; broken file, link out of the folder and each limit give `Unread`; hostile and long text (depends on T001)
- [X] T003 Marks and the scripts a command names in new `crates/coris_project/src/brings/mark.rs`: `Entry.mark` and `Entry.key` as defined in `data-model.md` "Entry" and research R6 (FR-009). Tests: the same in a worktree; changed by command, script, server and rule; not by the order of keys (depends on T002)
- [X] T004 Claude Code in new `crates/coris_project/src/brings/claude.rs`: the rows of research R2, the harmless keys of R3, the skills of R4 (FR-002). Tests: each row and key; an unknown key is listed; text of a skill alone runs nothing; no value of `env` or a header in `text` or `Debug` (FR-014) (depends on T003)
- [X] T005 [P] Codex in new `crates/coris_project/src/brings/codex.rs`: the rows of research R2, the keys of R3 and those Codex ignores in a project (FR-002). Tests: each row and key (depends on T003)
- [X] T006 [P] Coris in new `crates/coris_project/src/brings/coris.rs`: what of `.coris/settings.json` allows more (FR-003). Tests: mode, actions and rules; what only tightens is not listed (depends on T003)
- [X] T007 `read`, `find_below`, `judge`, `changes` and `guarded` in `crates/coris_project/src/brings.rs` (`data-model.md` "Verdict"). Tests: every row of the tables "Verdict" and "How answers change"; removal; back to an earlier content; declined, then changed; ignored folders are not searched; 200 skills under the limit of SC-004; new `crates/coris_project/tests/brings_no_process.rs`: no process starts (depends on T004, T005, T006)
- [X] T008 [P] State schema 20 in `crates/coris_workspace/src/state.rs`: `folder_contents.folder`, `.mark`, `.key`, `.allowed` and `.at` as defined in `data-model.md` "Answers"; `folder_answers`, `trust_with`, `answer_contents`; `set_trusted(_, false)` deletes (FR-007). Tests: migration from 19; `trust_with` is all or nothing; trust taken away, also from a folder above
- [X] T009 [P] What agents are told in `crates/coris_agent/src/acp.rs`, `mcp.rs` and `process.rs`: `McpLaunch.guarded`, the hook and the `ask` rules of `contracts/core-api.md`, `Spawn.trust` in place of `restricted` (research R5, R8; FR-010, FR-011). Tests: the options allowed and restricted; `CODEX_CONFIG` with both words and the user's own keys
- [X] T010 [P] Guarded edits in `crates/coris_agent/src/permissions.rs` (`contracts/core-api.md`, `Policy.guarded`; FR-011). Tests: each mode, an Allow action, a Deny action, an Allow rule, a restricted folder, a path through `..`
- [X] T011 Ignored tests with the real agents in `crates/coris_agent/tests/restricted_real.rs`: the tables at the top of `research.md` (FR-015). Run on macOS here; Linux in T027 (depends on T009)
- [X] T012 The check in `crates/coris_ui/src/agent_sessions.rs` (`process_for`, `reconnect`) and new `crates/coris_ui/src/agent_sessions/review.rs`: held messages, `ReviewNeeded`, `waiting()`, `answer_review`, opened again when a digest differs, `start_draft` through `process_for` in `agent_sessions/drafts.rs`, a new session's early start waits, added folders in `agent_sessions/folders.rs` (`data-model.md` "Per session, in memory"; research R7, R8; FR-008, FR-010, FR-012). Tests in new `agent_sessions/review_tests.rs`, with the fake agent: nothing reaches it before the answer; each answer; sent once or given back; queued, from another session, results of a split; two sessions, one answer; the turn runs on; a worktree that differs and one that does not; changed text of a skill opens again without a question; drafts; Codex's folders (depends on T007, T008, T009, T010)

**Checkpoint**: nothing a folder brings runs without an answer, proved without any new screen.

## Phase 3: User Story 1 — Know what you trust (P1) 🎯 MVP

**Goal**: every question about trust lists what the folder brings.

**Independent test**: a folder with a hook, a server, an allow rule and a skill: the dialog names each with its command, nothing ran, Cancel leaves the folder restricted.

- [X] T013 [US1] The drawn screens: record the design commit in `spec.md` "Design reference" and bring `contracts/ui.md` in line with the drawing
- [X] T014 [US1] The list in the dialogs of `crates/coris_ui/src/dialog.rs` (US1.1 to 1.6; `contracts/ui.md` "In every question about trust"; FR-004, FR-017). Window tests: empty, short, long and unreadable; several folders; an entry opens its file; Cancel is the default; names for screen readers (FR-016) (depends on T007, T013)
- [X] T015 [US1] `Shell::ask_trust` in new `crates/coris_ui/src/folder_contents.rs`: reads, asks, reads again, asks again when it differs, then `trust_with` (US1.7; research R9). Window tests: changed behind the dialog; the folder closed meanwhile (depends on T008, T014)
- [X] T016 [US1] Every place that asks for trust uses `ask_trust`: `crates/coris_ui/src/{tasking,after_turn,worktree_run,git_panel,lsp,project_formatter,terminal_commands,testing,agent_sessions,lib}.rs` and `agent_sessions/folders.rs`; the switch in `permissions_view.rs` stays (FR-006). Window tests: one per place, with the list shown and Cancel leaving the folder restricted (depends on T015)

**Checkpoint**: US1 works. It ships together with US2.

## Phase 4: User Story 2 — Asked again when it changes (P1)

**Goal**: a change to what runs is a new question, before anything runs.

**Independent test**: trust a folder with one hook, change its command, send: no hook ran, and the question shows both commands. Each answer does what it says.

- [X] T017 [US2] The question after a change in `crates/coris_ui/src/folder_contents.rs`: titles, New, Changed, Gone, the three buttons, by itself only after Send or Start here; one answer for every session and window (US2.1 to 2.4, 2.7; `contracts/ui.md` "The question after a change"). Window tests: the independent test; never reviewed; Cancel gives the message back; a worktree names its branch; answered in a second window (depends on T012, T015)
- [X] T018 [US2] The bar over the message box in `crates/coris_ui/src/chat.rs` and the count in "need you" (US2.3; `contracts/ui.md`). Window tests: waiting and "without", "Review…", gone when the files are back; keyboard (depends on T017)
- [X] T019 [US2] `.coris/settings.json` that is not allowed only tightens, in `crates/coris_ui/src/permissions_view.rs` (US2.8; `data-model.md` "How answers change"). Window tests: before the yes, after it, changed again (depends on T012)
- [X] T020 [US2] Folders below in `crates/coris_ui/src/folder_contents.rs`: found in the background when a folder opens and when the watcher reports a new one (research R2). Window test: a skill that appears below asks with the next message (depends on T012)

**Checkpoint**: US1 and US2 ship together.

## Phase 5: User Story 3 — Look at it at any time (P2)

**Goal**: the page, the rows in Settings and the command.

**Independent test**: Settings › Permissions with a trusted and a restricted folder: each row counts what it brings and opens the page; no agent starts.

- [X] T021 [US3] The page "What web brings" in `crates/coris_ui/src/folder_contents.rs`, as a tab: every entry with file and line, the state on top with its buttons, what the list cannot know, following the files (US3.2 to 3.4; US1.2; FR-004). Window tests: each state; an entry opens its file; a change on disk; keyboard (depends on T017)
- [X] T022 [US3] The rows in `crates/coris_ui/src/permissions_view.rs` and "Show What This Folder Brings…" in `crates/coris_ui/src/palette.rs` and the folder's menu (US3.1; Commands). Window tests: counts, "Changed", "Not reviewed"; several folders ask which (depends on T021)

**Checkpoint**: every story is built.

## Phase 6: Polish

- [X] T023 [P] `docs/ARCHITECTURE.md`: crate table, dependencies, session state, agents; `specs/015-settings-permissions/spec.md` (trust, FR-017, FR-018) and `specs/085-session-options-account/spec.md` (added folders) (FR-018)
- [X] T024 [P] `site/content/docs/agents/permissions.mdx` and `reference/privacy.mdx`: what the list holds, what it cannot know, what stays open within a turn (FR-018; research R5)
- [X] T025 Views for the list, the question, the bar, the page and the row in `crates/coris_ui/src/visual.rs`, listed in `crates/coris_ui/examples/shot.rs`; compare with the drawing (depends on T022)
- [X] T026 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (SC-001)
- [ ] T027 The checks by hand of `quickstart.md`; T011's tests on Linux (depends on T025). Done: T011's tests again on macOS, the views against the drawing. Open: the four steps in a window with a real agent, and Linux

## Dependencies

- T001 → T002 → T003 → T004, T005, T006 → T007; T008, T009 and T010 beside them; T012 needs T007 to T010.
- US1 needs T007, T008 and the drawing (T013). US2 needs T012 and T015; T019 and T020 need only T012. US3 needs T017.
- `folder_contents.rs` is edited by T015, T017, T020 and T021, `permissions_view.rs` by T019 and T022: never two at the same time.

## Parallel examples

- Foundation: T008 (`state.rs`), T009 (`acp.rs`, `process.rs`) and T010 (`permissions.rs`) beside T002 to T007; T005 with T006.
- US2: T019 beside T017. Polish: T023 with T024.

## Implementation strategy

1. Foundation, up to T011: if a real agent behaves otherwise than `research.md` says, the plan changes before any screen is built.
2. T012 closes the hole. T019 and T020 can be done before the drawings are there.
3. US1, the MVP, then US2; neither ships without the other. US3 last.

The gates of T026 run at the end of every phase, not only at the end.
