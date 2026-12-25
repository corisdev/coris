# Tasks: Supervise the agent's work: follow, line comments, per-change decisions

**Input**: `specs/030-agent-review/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/ui.md`, `contracts/comment-message.md`, `quickstart.md`)

**Tests**: required by the constitution (II). Each task that adds core behavior ships its tests
in the same change. Interactive UI (focus, keys, drag, the preview tab) gets GPUI window tests
with the scripted fake agent. No test runs a real adapter.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` means a different file and no
dependency on an unfinished task.

**Order**: User Story 3 (P1) comes first because User Story 2's Independent Test runs in the
Review diff. User Story 2 (P1) follows, then User Story 1 (P2).

## Phase 1: Setup

No dependency, crate or feature flag is added (plan, Technical Context). Nothing to set up.

## Phase 2: Foundational (blocks every user story)

- [X] T001 [P] Keep the ACP location line.
  - In `crates/coris_agent/src/conversation.rs`: add `line: Option<u32>` to `ToolCall` and
    `ToolCallFields`, with `#[serde(default)]` (data-model.md `ToolCall.line`). `Conversation::tool`
    applies it like the other fields.
  - In `crates/coris_agent/src/acp.rs` `tool_fields`: fill it from the first `ToolCallLocation::line`
    (research R1).
  - Tests: a tool call with a line, without one, and a later update that adds one; a transcript
    entry saved before this change still loads in `crates/coris_agent/src/saved.rs` tests.
- [X] T002 Add `Step::line(n)` to tool steps of the fake agent in `crates/coris_agent/src/testing.rs`.
  It sends the line on the step's first location (depends on T001). Used by T031 and the US1
  window tests.
- [X] T003 [P] Add `ReviewStore::changes()`, `ReviewChange` and `ChangeRef` in
  `crates/coris_agent/src/review.rs`, re-exported from `crates/coris_agent/src/lib.rs`.
  - Fields: data-model.md `ReviewChange.at`, `ReviewChange.hunk`, `ReviewChange.state`,
    `ReviewChange.source`.
  - Order: by path, then new-side line, then turn; every state is included.
  - Tests: order across two files and two turns; decided hunks are listed with their state.

**Checkpoint**: tool calls carry their line, and the review store can list a whole session's changes.

## Phase 3: User Story 3: Keep or reject each change in the Review diff (P1) 🎯 MVP

**Goal**: One diff tab of everything the session changed. Keep or Reject per change, Keep all
and Reject all, Undo, keyboard moves, a chat bar that counts only undecided changes. Nothing is
staged.

**Independent test**: A fake-agent session changes three hunks in two files. Open Review diff,
Reject the first change (gone on disk), Undo (back), and keep the second with the keep key. The
chat bar now reads one change in one file.

### Core

- [X] T004 [P] [US3] Add `ReviewStore::undo(turn, path, hunk, current)` and a private `apply_hunk`
  (the mirror of `reverse_hunk`) in `crates/coris_agent/src/review.rs` (research R8; data-model.md
  HunkState table).
  - Kept → Pending writes nothing.
  - Rejected → Pending re-applies the hunk.
  - When every hunk of the file was rejected and the current text is `before` (or absent for a
    created file), the result is `after`.
  - When the lines are not found, the result is `NoLongerApplies` and states are unchanged.
  - Tests (SC-004): byte-for-byte reject then undo over a created, a modified and a deleted file;
    one hunk of three; user-edited lines give `NoLongerApplies`; undo of a keep.
- [X] T005 [P] [US3] Add `ReviewStore::undecided() -> ChangeTally` and
  `ReviewStore::next_undecided(from, forward)` in `crates/coris_agent/src/review.rs` (data-model.md
  ReviewStore "New operations"; research R10, R11).
  - Tests: counts skip kept and rejected hunks; zero when everything is decided; the next and
    previous moves skip decided changes and stop at the ends.
- [X] T006 [P] [US3] Keep decisions on a second write in `crates/coris_agent/src/review.rs`
  `record` (research R18; data-model.md ReviewStore `record`).
  - Tests: a kept hunk stays kept when the agent writes again with it unchanged; a changed hunk
    becomes pending; a rejected hunk the agent leaves out is gone.
- [X] T007 [US3] Stop keeping undecided changes when a turn starts. Remove the `close_turn` loop on
  `SessionEvent::TurnStarted` in `crates/coris_ui/src/agent_sessions.rs`; Clear Conversation keeps
  its call (research R9).
  - Window test: a pending hunk of turn 1 is still pending after turn 2 starts; after Clear
    Conversation it is kept.
- [X] T008 [P] [US3] Integration test in `crates/coris_agent/tests/review_index.rs` (SC-006, FR-011).
  On a temporary git repository with a staged file and agent changes, run keep, reject, undo,
  keep all and reject all through the store, writing results to disk. The index is unchanged,
  checked by comparing the bytes of `.git/index` before and after.

### Review diff tab

- [X] T009 [US3] Add `DiffKey::Review { root, session }` in `crates/coris_ui/src/diff_view.rs`
  (research R7; contracts/ui.md "Review diff") (depends on T003).
  - `root()` and `side()` give `Proposed`; the tab is grouped and movable like other diff tabs.
  - Rows come from `ReviewStore::changes()`, re-read when `revision()` changes.
  - Each change is a block: a header "<file> · @@ <line>,<count>" (`review-change-<i>`), with
    the hunk's lines in the unified row code (removed lines in `danger`, added in `success`).
  - A decided change is one collapsed row, "Kept" or "Rejected", with `review-undo-<i>`.
  - Header `review-header`: "<n> changes in <m> files", where `n` and `m` count undecided changes.
  - Tab title: "Review · <session title>". The tab is not saved with the layout.
  - Give `DiffTab` a `FocusHandle` and the key context `DiffView` (research R11); a click in the
    tab and `open_review` focus it.
- [X] T010 [US3] Open the Review diff (depends on T009).
  - `Shell::open_review(session)` in `crates/coris_ui/src/lib.rs` opens or selects the session's tab.
  - The `menu::ReviewChanges` handler in `crates/coris_ui/src/menus.rs` calls it for the selected
    session. It is enabled only when that session has recorded changes.
  - Window test: US3.1 from the menu; a second open selects the same tab.
- [X] T011 [US3] Wire Keep, Reject and Undo beside `keep_review` / `reject_review` in
  `crates/coris_ui/src/chat.rs`: `keep_change`,
  `reject_change` and `undo_change` per `ChangeRef` (depends on T004, T009).
  - Each reads the current text from the open buffer or the disk.
  - Each writes through `editors.write_through` or `fs`; `None` deletes the file.
  - On `NoLongerApplies`, show 027's toast.
  - Mark the session dirty and update `info.changes`.
  - Buttons: `review-keep-<i>`, `review-reject-<i>`, `review-undo-<i>`, `review-keep-all`,
    `review-reject-all`. The two "all" buttons act on every undecided change, each keeping its
    own Undo (US3.7).
  - Window tests:
    - US3.3: Keep leaves the file untouched and the editor's hunk mark goes.
    - US3.4: Reject on disk and in an open editor; a no-longer-applies hunk stays undecided.
    - US3.5 and US3.6: Undo, including in an open editor, and the no-longer-applies message.
    - US3.7: the "all" buttons, with some hunks that no longer apply.
    - US3.12: decided blocks stay until the tab closes.
    - Edge case: a whole file rejected then undone comes back.
- [X] T012 [US3] Add keys in the Review diff (research R11; contracts/ui.md "Actions and keys")
  (depends on T005, T011).
  - Add `NextAgentChange` and `PreviousAgentChange` to the `agent` actions in
    `crates/coris_ui/src/agent_sessions.rs`, bound to `alt-down` / `alt-up` in the `DiffView`
    context (T009).
  - Bind `KeepAgentHunk` / `RejectAgentHunk` with the existing `KEEP_KEY` / `REJECT_KEY` in that
    context too.
  - In `crates/coris_ui/src/diff_view.rs`, a Review tab handles them on `DiffTab::current` and moves
    to `next_undecided`; other diff tabs propagate.
  - The focused change draws the `primary` bar and is scrolled into view.
  - List "Next agent change" and "Previous agent change" in `crates/coris_ui/src/keymap_view.rs`.
  - Window tests: US3.8, US3.9; the editor bar's keep and reject keys still work in a file tab;
    ten changes decided by keys alone (SC-003's time is checked by hand in T034).
- [X] T013 [US3] Make the chat bar session-wide in `crates/coris_ui/src/chat.rs` (research R10;
  contracts/ui.md "Chat bar") (depends on T005, T010).
  - `summary_element` draws `changes-bar` only under the last `TurnSummary` with recorded
    changes. It reads "<n> files changed +a −r" from `review.undecided()`, with `show-changes`
    "Show changes" and `review-diff` "Review diff" (which calls `open_review`).
  - It is hidden when nothing is undecided.
  - Remove the inline Review, Keep all and Reject all rows and the outcome text.
  - Remove `SessionView::review_outcome` from `crates/coris_ui/src/agent_sessions.rs`, along with
    any code this leaves unused.
  - Update existing chat tests that pressed the inline buttons so they use the Review diff.
  - Window tests: US3.1 from the bar; US3.11 counts drop as decisions are made, and the bar hides
    at zero; the US3 Independent Test end to end.

**Checkpoint**: MVP. Every change of a session can be decided, undone and reviewed by keyboard,
and the index is untouched.

## Phase 4: User Story 2: Comment on lines of the agent's diff (P1)

**Goal**: Draft comments on a line or range in the Review diff or in a session's `021` diff, and
send them all as one message.

**Independent test**: In the Review diff of a fake-agent session, comment on line 42 and on
lines 44–46, then press "Send to <agent>". One user message with both comments appears, and the
cards stay greyed.

### Core

- [X] T014 [P] [US2] Comment model in the new `crates/coris_agent/src/comments.rs`, with
  `mod comments` and re-exports in `crates/coris_agent/src/lib.rs` (research R12).
  - Types: `Comment`, `CommentSide`, `CommentState`, `Comments`.
  - Fields: data-model.md `Comment.id`, `Comment.path`, `Comment.side`, `Comment.lines`,
    `Comment.quote`, `Comment.text`, `Comment.state`.
  - Operations: data-model.md `Comments` (`add`, `edit`, `delete`, `discard`, `drafts`,
    `mark_sent`, `shown`).
  - Tests:
    - empty text is refused, and text is trimmed;
    - edit and delete on a sent comment are refused;
    - discard keeps sent comments;
    - `drafts` counts comments and files;
    - `shown` keeps a sent comment while its lines match `quote` and drops it once they change
      or are gone;
    - a draft keeps its quote after the agent changes those lines.
- [X] T015 [US2] `Comments::message()` in `crates/coris_agent/src/comments.rs`, per
  contracts/comment-message.md (FR-007) (depends on T014).
  - Tests: every row of the contract's "Tests" list; the example renders exactly; five comments
    over two files make one message naming each file, line and quote (SC-005).
- [X] T016 [P] [US2] Save comments in `crates/coris_agent/src/saved.rs`: add
  `SavedSession::comments: Comments` with `#[serde(default)]`, taken by `from_live` (US2.9)
  (depends on T014).
  - Tests: round trip with a draft and a sent comment; an older JSON without the field loads.
- [X] T017 [P] [US2] `owner_of(root, sessions)` in `crates/coris_agent/src/lib.rs` (data-model.md
  "Owner of a diff"; research R13).
  - Tests: one worktree session matches; a folder shared by two sessions gives none; terminal
    sessions are ignored; matching compares canonical paths.

### UI

- [X] T018 [US2] Keep comments per session in `crates/coris_ui/src/agent_sessions.rs` (depends on
  T015, T016).
  - Add `SessionView::comments` (data-model.md "coris_ui state" `SessionView.comments`). Restore it from `SavedSession`, pass it to `from_live`, and mark
    the session dirty on each change.
  - Add `AgentSessions::owner_of(root)` over the window's sessions (T017).
  - Add `Shell::send_comments(session)`: `send_message(id, text message, steer: false)`, then
    `mark_sent` (research R15).
- [X] T019 [US2] Add the gutter button and range drag in `crates/coris_ui/src/diff_view.rs`
  (research R14; contracts/ui.md "Line comments") (depends on T018).
  - Applies to a diff whose owner is a Review session, or `owner_of(root)` for `DiffKey::File`
    and `Group`. Never for Commit, CommitFile, Compare or Texts.
  - In unified mode, line rows show `comment-add-<file>-<row>` on hover.
  - A mouse down on a line number followed by a drag over numbers of the same file and side
    selects a range (`DiffTab::drag`; data-model.md "coris_ui state" `DiffTab.drag`).
  - The release, or a click on the icon, opens `comment-field` (`DiffTab::comment`; data-model.md
    "coris_ui state" `DiffTab.comment`) under the last line, with
    `comment-cancel` and `comment-save`.
  - Save quotes the lines of that side and calls `Comments::add`, citing data-model.md
    `Comment.side` and `Comment.lines`. A removed line uses `Old`.
- [X] T020 [US2] Draw cards and the foot bar in `crates/coris_ui/src/diff_view.rs` (depends on T019).
  - Cards (`comment-<id>`) are drawn as rows after their last line, from `Comments::shown`, in
    unified and split modes. Each shows "You", "line <n>", "lines <a>–<b>" or "removed line <n>",
    `comment-edit-<id>` · `comment-delete-<id>`, and the text.
  - Sent cards are greyed, with no Edit or Delete.
  - `comments-bar` reads "<n> comments in <m> files", with `comments-discard` and `comments-send`
    "Send to <agent>". It shows in every diff of a session that has drafts.
  - Discard opens `dialog::destructive` with "Discard <n> comments?" and confirm "Discard".
- [X] T021 [US2] Window tests in `crates/coris_ui/src/diff_view.rs` tests (depends on T020).
  - US2.1 to US2.8 in the Review diff, and US2.1 in the `021` diff of a worktree session.
  - US2.7: sending during a turn joins the `028` queue.
  - US2.9: restore after a save.
  - Edge cases:
    - no button in a folder shared by sessions;
    - a removed-line comment;
    - "Send to <agent>" on an ended session reopens it;
    - drafts written in two diffs count together.
  - The US2 Independent Test end to end.

**Checkpoint**: review turns into the next instruction without retyping paths or code.

## Phase 5: User Story 1: Follow the agent in the editor (P2)

**Goal**: While a turn runs, the editor shows the file and line the agent reads or edits, in a
preview tab right of the chat. The composer keeps focus.

**Independent test**: The fake agent reads `a.rs:10`, then edits `b.rs:4`, with following on.
The editor shows each place marked, the bar reads "Following <agent>", and the composer keeps
focus.

### Core

- [X] T022 [P] [US1] Follow logic in the new `crates/coris_agent/src/follow.rs`, with `mod follow`
  and re-exports in `crates/coris_agent/src/lib.rs` (research R2) (depends on T001).
  - Add `FollowTarget`, citing data-model.md `FollowTarget.path`, `FollowTarget.line` and
    `FollowTarget.verb`.
  - Add `follow::target(call, workdir)`.
  - Add `Follow`, citing data-model.md `Follow.paused`, `Follow.latest`, `Follow.shown` and
    `Follow.last_move`, with `report`, `due(now)`, `pause`, `resume` and `end_turn`.
  - Tests:
    - kinds accepted and refused;
    - a location outside the working directory is refused;
    - the line comes from `ToolCall::line`, else the first changed line of the first diff, else 1;
    - `due` gives at most one move per 250 ms and ends on the latest;
    - pause blocks moves, and resume returns the latest;
    - `end_turn` clears the state.
- [X] T023 [P] [US1] Add `SessionInfo::follow: bool` with `#[serde(default)]` in
  `crates/coris_agent/src/lib.rs` (data-model.md `SessionInfo.follow`; FR-001).
  - Tests: off for a new session; a saved session round trips it; an older JSON loads with it off.

### UI

- [X] T024 [US1] Add the preview tab in `crates/coris_ui/src/editor.rs` (research R4).
  - Add a `preview: bool` document flag (data-model.md "coris_ui state", `editor.rs` document
    `preview`). There is at most one per window.
  - Add `Editors::open_preview(path)`, which reuses or replaces the window's preview doc. It never
    replaces a modified one.
  - The user's first edit clears the flag.
  - The tab title is drawn in italic.
- [X] T025 [US1] Add the followed-line mark and the user-input event in `crates/coris_ui/src/editor.rs`
  (research R5).
  - `set_follow_row(id, Option<row>)` draws an `agent`-colored background on that row.
  - The editor emits an event on a user scroll, mouse down or edit. Scrolls from `set_pending` do
    not emit it.
- [X] T026 [US1] Add `Shell::follow_to(session, target)` in the new `crates/coris_ui/src/follow_view.rs`
  (research R3) (depends on T022, T024, T025).
  1. Find the editor group right of the chat's group; split right once when there is none
     (`coris_workspace::groups`).
  2. Select an existing normal tab of the path, or open it in the preview tab.
  3. Call `set_pending(line - 1, 0)` and set the follow row.
  4. Never call `select_doc` or move focus.
  5. Skip a file that does not exist and keep the last one.
- [X] T027 [US1] Wire following in `crates/coris_ui/src/agent_sessions.rs` and
  `crates/coris_ui/src/follow_view.rs` (research R17) (depends on T023, T026).
  - Add `SessionView::follow: Follow` (data-model.md "coris_ui state" `SessionView.follow`).
  - On each started `Entry::Tool`, for a session with `info.follow`, call `report(target(..))`,
    then `due(now)`. Arm a 250 ms timer while a target is pending.
  - Only the session of the focused chat pane moves the editor. Selecting a session that follows
    jumps to its latest place.
  - User input in the followed editor calls `pause()`.
  - `TurnEnded` calls `end_turn()` and clears the row and the bar. Tabs stay.
  - Add `AgentSessions::toggle_follow(id)`, which sets `info.follow` and marks the session dirty.
- [X] T028 [US1] Draw the follow bar in `crates/coris_ui/src/editor.rs` (rendered for the followed
  doc) and `crates/coris_ui/src/follow_view.rs` (contracts/ui.md "Follow the agent").
  - `follow-bar` shows the crosshair, "Following <agent>", the verb, `<file>:<line>` in the code
    font, and `follow-stop` "Stop" (which calls `toggle_follow`).
  - When paused it reads "Paused, click to resume"; a click calls `resume()` and goes to the
    latest place.
  - Depends on T027.
- [X] T029 [P] [US1] Add the status-line crosshair in `crates/coris_ui/src/chat.rs` `status_line`:
  `chat-follow`, with the tooltip "Follow the agent". While on it uses the `agent` color and an
  `agent` outline, and a click calls `toggle_follow` (US1.1) (depends on T027).
- [X] T030 [P] [US1] Add Ctrl Enter and the menu toggle (research R6, R16) (depends on T027).
  - In `crates/coris_ui/src/composer.rs`: a `SendAndFollow` action bound to `ctrl-enter` in
    `Composer > Input`. It turns following on, then sends through `send_from`. List it in
    `crates/coris_ui/src/keymap_view.rs` as "Send and follow".
  - In `crates/coris_workspace/src/menu.rs`: make "Follow the Agent" a Toggle.
  - In `crates/coris_ui/src/menus.rs`: add the `FollowAgent` handler and its check from the
    selected session.
- [X] T031 [US1] Window tests in `crates/coris_ui/src/follow_view.rs` tests with `Step::line`
  (depends on T028, T029, T030).
  - The US1 Independent Test.
  - US1.2: Ctrl Enter sends and follows, and Enter does not change it. On Linux, check that
    `ctrl-enter` still sends.
  - US1.3: an existing normal tab is selected; an edit without a line goes to its first changed
    line.
  - US1.5 and SC-002: type into the composer during a followed turn; the text lands in the
    composer and the place shows within 300 ms.
  - US1.6: a scroll pauses following, and a click on the bar resumes it.
  - US1.7: typing in the preview tab makes it a normal tab, and the next file opens a new preview.
  - US1.8: turn end.
  - US1.9: Stop, the crosshair and the menu.
  - US1.10: restore.
  - FR-005: the fake agent's recorded calls are the same for a turn with following on and off.
  - Edge cases: outside the directory or a missing file; a session switch; two sessions in a
    split; a group is created only once.

**Checkpoint**: a running turn can be watched from the composer.

## Phase 6: Polish and cross-cutting

- [X] T032 [P] Update `docs/ARCHITECTURE.md`.
  - Agents section:
    - following (from ACP locations, 250 ms, a preview tab in the group right of the chat, no
      focus);
    - the Review diff (`DiffKey::Review`), Undo, and changes staying undecided across turns;
    - line comments and the message format;
    - the owner of a diff.
  - `coris_agent` row of the crates table: add `follow` and `comments`.
- [X] T033 [P] In `specs/027-agent-sessions/spec.md`, note under User Story 3a scenario 7 that
  `030` replaces it. In its Deviations row "Review in a diff tab", note that `030` builds the tab.
- [X] T034 Do a visual check against `screens/AgentFlow.dc.html` cards 2 to 4 and `Main.dc.html`
  by running the app (quickstart.md "Manual walk-through").
  - Record each difference in the spec's Deviations table, or fix it.
  - Add "Adjustments found while building" to `plan.md`.
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T035 Run the quality gates: `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. Report any
  failure with its output.

## Dependencies

- Foundational (T001–T003) comes before every story. T002 depends on T001.
- **US3**:
  - T004, T005, T006 and T008 can run in parallel after T003.
  - T007 is independent.
  - Then T009 → T010 → T011 → T012, then T013 (needs T005 and T010).
- **US2**:
  - T014, then T015, T016 and T017 in parallel, then T018 → T019 → T020 → T021.
  - It needs the Review diff (T009) for its Independent Test.
  - Its core (T014–T017) can start right after Phase 2.
- **US1**:
  - T022 and T023 can run in parallel after T001.
  - T024 and T025 touch the same file (`editor.rs`), so do them one after the other.
  - Then T026 → T027, then T028, T029 and T030, then T031.
  - US1 is independent of US2 and US3 apart from the shared tool-call line (T001).
- **Polish** comes after the stories it describes.

## Parallel examples

- After Phase 2: T004, T005, T006, T008 (US3 core), T014 (US2 core), T022 and T023 (US1 core). These
  are all different files or independent functions.
- In US2: T015, T016 and T017 after T014.
- In US1: T029 (`chat.rs`) and T030 (`composer.rs`, `menus.rs`, `menu.rs`) after T027.

## Implementation strategy

1. **MVP**: Phase 2 plus User Story 3. The Review diff with decisions, Undo and keys answers the
   main supervision need and replaces 027's inline review.
2. Add User Story 2. Comments ride on the Review diff and then on the `021` diff.
3. Add User Story 1. Following is independent and can be shipped last or in parallel by another
   worker.
4. Polish: architecture document, the 027 note, the visual check, the gates.

Commit per story, with Conventional Commits ending in `(030)`, for example
`feat(agent): keep or reject each change in the review diff (030)`.
