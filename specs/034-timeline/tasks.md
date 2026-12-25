# Tasks: Timeline view

**Input**: `specs/034-timeline/` (plan.md, research.md R1–R13, data-model.md, contracts/core-api.md, quickstart.md)

**Tests**: required by the constitution (II) and SC-001, SC-004, SC-005; listed with each story (research R13). `coris_git` tests build temporary repositories with the `git` CLI as its existing tests do; window tests reach sessions through the fake agent of `crates/coris_agent/src/testing.rs`.

**Order**: the spec's priorities: US1, US2 (P1), US3, US4 (P2), US5 (P3). The open points of plan.md are built as plan.md decides until the spec says otherwise: the spec's proposals for US3.6 and US4.3 (T021, T022), an agent edit's click compares its own before and after (T019), the diff titles of research R4 (T010).

## Phase 1: Setup

- [X] T001 Create branch `feat/034-timeline` from `main` and move the uncommitted `specs/034-timeline/` files onto it; set `.specify/feature.json` to `{"feature_directory":"specs/034-timeline"}`. No dependency is added (plan.md Technical Context)

## Phase 2: Foundational (blocks every story)

- [X] T002 [P] Create `crates/coris_workspace/src/timeline.rs` (declared and re-exported in `crates/coris_workspace/src/lib.rs`) with the types of data-model.md: `EntryKind` (`EntryKind::Commit`, `::AgentEdit`, `::Save` and their fields), `TimelineEntry` (`TimelineEntry.kind`, `.at` in Unix ms), `CommitFields`, `EditFields`, the constructors of contracts/core-api.md, `title()`, `detail(folder)`, `commit_id()`, `session()`, `side_label(now)` (research R4), and `relative_time(at_ms, now_ms)` (research R10). Unit tests: each title and detail (You, a zero count left out, "rejected"), each relative-time unit with singular and plural, `commit_id`/`session` per kind
- [X] T003 In `crates/coris_workspace/src/timeline.rs` add `Filter` (data-model.md `Filter.git`, `.agent`, `.local`) and `Timeline` (data-model.md `Timeline.file`, `.pinned`, `.filter`, `.commits`, `.commits_done`, `.edits`, `.saves`, `.limit`) with `follow`, `set_pinned`, `set_filter`, `set_commits`, `set_edits`, `set_saves`, `load_more`, `shown`, `has_more`, `needs_commits`, `before` (research R9, R5). Unit tests: newest first across kinds; equal times order commit, agent edit, save; filter off hides a kind and `before` skips it; `limit` 50 then 100; `shown` never passes the oldest loaded commit while `!commits_done` and `needs_commits` is then true; `follow` ignored while pinned, a new file resets entries and `limit`
- [X] T004 [P] In `crates/coris_workspace/src/lib.rs` add `LayoutTab::Timeline` (serde `"timeline"`) and `Layout::timeline_filter: Filter` with `#[serde(default)]` (data-model.md "`coris_workspace::Layout`"); unit tests: a layout saved before this change loads with all three filters on, and the field round-trips
- [X] T005 In `crates/coris_ui/src/lib.rs` add `RightTab::Timeline`; map it in `tab_to_layout` / `tab_from_layout` of `crates/coris_ui/src/workspace_actions.rs`; accept `timeline` in `crates/coris_ui/src/visual.rs`. Create `crates/coris_ui/src/timeline_panel.rs` with `TimelineView` held by `Shell` (data-model.md "`coris_ui`") rendering only the title row "Timeline" through `sidebar::title_row`; in `crates/coris_ui/src/right_sidebar.rs` draw it for `RightTab::Timeline` and replace the Timeline `unbuilt_button` with `view_button(RightTab::Timeline, …, "Timeline", Codicon::History, …)` (remove `unbuilt_button` if it becomes unused); in `crates/coris_ui/src/menus.rs` handle `ShowTimeline` with `show_right(RightTab::Timeline)`. Update the icon-order test at `crates/coris_ui/src/lib.rs` (~1713) so Timeline is a live tab after Tasks
- [X] T006 [P] In `crates/coris_ui/src/diff_view.rs` add `DiffKey::Texts { path, title, old, new }` (data-model.md "`coris_ui`", research R4): `label()` returns `title`, `read_diffs` uses `coris_git::diff_texts(path, old, new)`, and `root()`, `side()`, `grouped()` handle it; in `crates/coris_ui/src/diff_toolbar.rs` the `Texts` tab shows no stage, revert or revision actions. Window test: opening a `Texts` key shows its title and the changed rows, and opening it again reuses the tab

**Checkpoint**: the Timeline icon selects an empty view titled "Timeline"; View › Timeline shows it; the tab is restored after a restart.

## Phase 3: User Story 1 - See a file's Git history and compare a version (P1) 🎯 MVP

**Goal**: the commits that changed the active file, 50 at a time, and a click that compares one with the entry before it. **Independent test**: a repository where `src/orders.rs` has 60 commits: 50 listed with message, folder · author and relative time; Load more adds the rest; a click opens the diff between the entry before it and the commit.

- [X] T007 [P] [US1] Create `crates/coris_git/src/history.rs` (re-exported from `crates/coris_git/src/lib.rs`) with `FileCommit` (data-model.md `FileCommit.id`, `.short_id`, `.summary`, `.author`, `.you`, `.time`, `.path`), `FileText`, `FileLog` and `FileLog::next_page`/`done` (research R2: ids collected once from HEAD in topological and time order; a commit listed when the path's blob differs from every parent's; a root listed when the path exists; on a commit that adds the path, `find_similar` on the first-parent diff switches to the old path; shallow boundary ends the walk; `user.email` read once, compared case-insensitively). Add `file_log(path)` and `file_at(id, path, max_bytes)` to the `Repository` trait in `crates/coris_git/src/lib.rs`, implemented for `GitRepository` (research R3: `Binary` for a NUL byte or invalid UTF-8, `TooLarge` above `max_bytes`, `Missing`), and for the test fake if the trait has one. `FileLog` must be `Send`
- [X] T008 [US1] `crates/coris_git/tests/history.rs`: 60 commits paged 50 + 10 then `done()`; a merge that kept one side's file is not listed, a merge that changed it is; a rename followed, the older `FileCommit.path` the old path; `you` true for the configured email in another case; a `git clone --depth 2 file://…` lists 2 commits without error; `file_at` returns `Text`, `Binary`, `TooLarge` (small `max_bytes`), `Missing`; SC-004: with a `post-checkout` hook and a smudge filter that fail and `PATH` pointing to an empty directory, `file_log` and `file_at` succeed (no process started)
- [X] T009 [US1] Create `crates/coris_ui/src/timelining.rs` (`impl Shell`): the followed file is the active file tab's path (`active_doc`), canonicalised, fed to `Timeline::follow`; on change, open the repository with `GitRepository::open(file's directory)` and read the first page with `file_log` + `next_page(50)` on the background executor, map each `FileCommit` to `TimelineEntry::commit` (time × 1000), guard with a generation counter (research R2, R11); keep the `FileLog` for Load more; a folder that is not a repository or an untracked file gives no commits
- [X] T010 [US1] Click to compare in `crates/coris_ui/src/timelining.rs` (research R4, R5): for a commit or a save, read the entry's text and `Timeline::before(index)`'s text on the background executor (`file_at` with `FileCommit.path` and `coris_project::doc::MAX_FILE_BYTES`, or the save's content), then open `DiffKey::Texts` titled "<file> (<left label>) ↔ (<right label>)" from `side_label`, the left side empty for the oldest entry; `Binary`/`TooLarge` shows the message that the file cannot be compared (spec Edge Cases) as the editor's notice does
- [X] T011 [US1] `crates/coris_ui/src/timeline_panel.rs` per `screens/Timeline.dc.html`: under the title the file line (13 px file icon, name, muted 12 px "<folder> · <directory>", 26 px row, 12 px left padding); rows of `Timeline::shown()` (24 px, 12 px left padding, 6 px gap, the 14 px commit icon `#9da5b4`, title `#d7dae0` ellipsised, muted 12 px detail, muted relative time on the right), hover `#2c313a`, selected `#323842`; "Load more" (26 px, `#61afef`) while `has_more()`, which calls `Timeline::load_more` and, when `needs_commits()`, the next page in `crates/coris_ui/src/timelining.rs`; empty states "Open a file to see its history" and "No history for this file"; a click selects the row and compares (T010). The folder is the workspace folder holding the file
- [X] T012 [US1] Window tests in `crates/coris_ui/src/timeline_panel.rs` on a temporary repository: the icon follows Tasks and selects the view; no editor → "Open a file to see its history"; a file with 60 commits → 50 rows with "api · You" and relative times, Load more → 60 rows and no Load more; a click on a commit opens a `Texts` diff with the right title; the oldest entry's diff has an empty left side; a file outside a repository → "No history for this file"

**Checkpoint**: US1 complete: a file's Git history is listed and each version can be compared.

## Phase 4: User Story 2 - Entry actions (P1)

**Goal**: compare with the current file, restore, copy the id. **Independent test**: right-click a commit two versions back: Compare with File diffs it against the buffer; Restore Contents puts it in the buffer, unsaved, Undo takes it back; Copy Commit ID copies the full id; Open Session is disabled.

- [X] T013 [US2] Context menu in `crates/coris_ui/src/timeline_panel.rs`, mounted like the Tasks menu (backdrop, `deferred(anchored())`, `graph_view::menu_item`): Compare with File, Restore Contents, Copy Commit ID (enabled only when `commit_id()` is `Some`), Open Session (enabled only when `session()` is `Some`); disabled items drawn, not hidden (FR-007). The footer `timeline-footer` with the text of US2.5 (12 px, line height 1.45, `8px 12px` padding, top border `#181a1f`)
- [X] T014 [US2] Actions in `crates/coris_ui/src/timelining.rs` (research R3, R12): Compare with File opens `DiffKey::Texts` with the entry's text on the left and `Editors::text` of the file's tab, or `coris_project::doc::read_text` when it is not open, on the right ("Current"); Restore Contents opens the file if needed and calls `replace_all` on its buffer without saving (FR-006); Copy Commit ID writes the full id with `cx.write_to_clipboard(ClipboardItem::new_string(…))`
- [X] T015 [US2] Window tests in `crates/coris_ui/src/timeline_panel.rs`: the menu of a commit has Open Session disabled and the other three enabled; Compare with File shows the buffer's unsaved text on the right; Restore Contents changes the buffer, marks the tab modified, leaves the file on disk unchanged, and Undo restores the previous text; Copy Commit ID puts the 40-character id on the clipboard; the footer text

**Checkpoint**: US1 and US2 complete: the MVP of the view.

## Phase 5: User Story 3 - Agent edits in the file's history (P2)

**Goal**: an agent's edits of the file listed beside commits, each opening its session. **Independent test**: an agent edits `orders.rs` in two turns: two "Edited by <agent>" entries with the session title and line counts; a click shows exactly that edit; Open Session selects the session at that turn.

- [X] T016 [P] [US3] In `crates/coris_agent/src/review.rs` add `FileEdit` (data-model.md `FileEdit.turn`, `.before`, `.after`, `.added`, `.removed`, `.rejected`) and `ReviewStore::file_edits(path)` (research R6), re-exported from `crates/coris_agent/src/lib.rs`. Tests: two turns give two edits oldest first with their counts; several writes in one turn give one edit with the first before and last after; a created file has `before: None`; every hunk rejected → `rejected`; some rejected → not
- [X] T017 [P] [US3] In `crates/coris_agent/src/conversation.rs` add `Conversation::turn_ended_at(turn)` (contracts/core-api.md): the `TurnEnd { at }` following `TurnSummary { turn }`; `None` for a running or unknown turn. Tests for both
- [X] T018 [US3] In `crates/coris_ui/src/timelining.rs` build agent-edit entries from every session in `AgentSessions::sessions()` (open or closed): `file_edits` of the canonical path, `TimelineEntry::agent_edit` with the session id and title, `info.agent_name`, the turn, counts and `rejected`, at `turn_ended_at` or now for a running turn (research R6); feed `Timeline::set_edits`. Observe `agents` and re-read when the sum of the sessions' `review.revision()` changes (research R11)
- [X] T019 [US3] In `crates/coris_ui/src/timeline_panel.rs` draw an agent edit with the 8 px `theme::AGENT` dot in a 14 px slot, "Edited by <agent>" and its detail; a click compares the edit's own before and after (research R5) through `DiffKey::Texts` with "Before" / "<agent>" labels
- [X] T020 [US3] In `crates/coris_ui/src/agent_sessions.rs` add `reveal_turn(id, turn, cx)` like `reveal_subagent`: scroll the chat list to the `Entry::TurnSummary { turn }` entry. Open Session in `crates/coris_ui/src/timelining.rs` calls `AgentSessions::select(id)` then `reveal_turn` (research R12)
- [X] T021 [US3] Window tests in `crates/coris_ui/src/timeline_panel.rs` with the fake agent: two turns editing the file → two entries with the session title and "+n −m"; a click opens a diff of exactly that edit; Open Session is enabled, Copy Commit ID disabled; Open Session selects the session; rejecting the whole edit in review adds "rejected"; a new edit appears within 2 s without Refresh; deleting the session removes its entries (spec US3.6 as planned)

**Checkpoint**: US3 complete: agent edits sit in the file's history.

## Phase 6: User Story 4 - Local history of saves (P2)

**Goal**: every save the user makes is kept and listed. **Independent test**: save a file three times with different text: three "File Saved" entries; the middle one compares the first and second save; after a restart they are still there.

- [X] T022 [P] [US4] Create `crates/coris_workspace/src/local_history.rs` (declared and re-exported in `crates/coris_workspace/src/lib.rs`): `LocalHistory::open(dir, limits)` and `in_memory(limits)` on `<dir>/local-history.sqlite3` with the `save` table, its index, `user_version = 1` and `auto_vacuum = INCREMENTAL` (data-model.md `save.id`, `.path`, `.at`, `.content`); `record`, `versions`, `content` (contracts/core-api.md); `Limits` (data-model.md `Limits.per_file`, `.max_age`, `.max_file_bytes`, `.max_total_bytes`) with the defaults and pruning of research R7. Tests with small limits: record and read back; same text as the newest skipped; a text over `max_file_bytes` skipped; 51st save drops the oldest of that file; saves older than `max_age` dropped on insert and on open; over `max_total_bytes` the oldest of any file dropped first; data survives reopen; `versions` returns no content
- [X] T023 [US4] In `crates/coris_ui/src/editor.rs` add `EditorsEvent::UserSaved { path, text }`, emitted after a successful write by `save_reporting` and `auto_save_now` and not by `write_through` (research R8). In `crates/coris_ui/src/windows.rs` open one `LocalHistory` at `user_data_dir()` (in memory when it cannot open, as `StateStore` falls back), shared by the windows behind `Arc<Mutex<_>>`
- [X] T024 [US4] In `crates/coris_ui/src/lib.rs` handle `UserSaved` in `crates/coris_ui/src/timelining.rs`: `LocalHistory::record` on the background executor with the canonical path and now; when the path is the followed file, re-read `versions` into `Timeline::set_saves` as `TimelineEntry::save`. On follow, read the file's versions with the commits. Compare reads a save's text with `content(id)`
- [X] T025 [US4] In `crates/coris_ui/src/timeline_panel.rs` draw a save with the 10 px hollow dot `#636b78`, "File Saved" and muted "local history"
- [X] T026 [US4] Window tests in `crates/coris_ui/src/timeline_panel.rs` with an in-memory `LocalHistory`: three saves with different text → three entries; a save with no change adds none; clicking the middle one compares the first and second texts; an agent write through an open buffer (`write_through`) adds no save; Restore Contents on a save puts its text in the buffer

**Checkpoint**: US4 complete: commits, agent edits and saves in one list.

## Phase 7: User Story 5 - Pin, refresh, filter (P3)

**Goal**: keep a file's timeline, re-read on demand, choose the sources. **Independent test**: pin on `orders.rs`, open another file: the view stays on `orders.rs`; turn off Git History: only agent edits and saves remain, and still after a restart.

- [X] T027 [US5] Title-row buttons in `crates/coris_ui/src/timeline_panel.rs` (`icon_button`, 22 px, tooltips of the design): Pin the Current Timeline toggles `Timeline::set_pinned` and shows its on state; Refresh re-reads commits (keeping `limit`), edits and saves; Filter Timeline opens a popup with Git History, Agent Edits and Local History as checkable items (`IconName::Check` as the graph's checkbox), each toggle calling `Timeline::set_filter` and saving `Layout::timeline_filter` through `save_layout` in `crates/coris_ui/src/workspace_actions.rs` (`save_timeline`/`restore_timeline` like `save_tasks`/`restore_tasks` in `crates/coris_ui/src/tasking.rs`)
- [X] T028 [US5] Refresh triggers in `crates/coris_ui/src/timelining.rs` (research R11): `git_panel::StatusChanged` of the repository holding the followed file and `FsEvent::DirChanged` of its directory (from `Shell::on_fs_event`, as `tasks_dir_changed`) re-read the commits after a 300 ms debounce; unpinning follows the active tab again
- [X] T029 [US5] Window tests in `crates/coris_ui/src/timeline_panel.rs`: pinned on file A, activating file B keeps A, unpinning shows B; Filter unchecks Git History → no commit rows, and the layout saved and restored keeps it unchecked; a commit made with the `git` CLI in the test repository appears within 2 s without Refresh; Refresh after an external commit lists it

**Checkpoint**: every story complete.

## Phase 8: Polish

- [X] T030 [P] `docs/ARCHITECTURE.md`: the `coris_git`, `coris_agent` and `coris_workspace` rows of the crates table (file log, file edits, `local_history`, `timeline`); a "Timeline" section under Design (three sources, `git2` only, the local-history file and its limits, what a click compares); the user data directory's `local-history.sqlite3` beside `state.sqlite3`
- [X] T031 [P] `specs/034-timeline/spec.md`: Status; resolve the two NEEDS CLARIFICATION as planned and the other open points of plan.md as decided; Design reference updated to `7c0beff`; Deviations for anything that ended different
- [X] T032 Visual check: `cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> timeline` against `../shoal-design/coris/screens/Timeline.dc.html` @ `7c0beff`; fix sizes, colours and labels that differ (FR-011)
- [X] T033 Walk `specs/034-timeline/quickstart.md`, including SC-002 (a file with 1,000 commits in a 100,000-commit repository, first entries within 1 s) and SC-003
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T034 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`

## Dependencies

- Phase 1 → Phase 2 → US1 → US2. US3, US4 and US5 each need US2's menu (T013) and can follow in any order; the plan's order is US3, US4, US5.
- Phase 2: T002 → T003; T004 and T006 in parallel with them; T005 after T004.
- US1: T007 → T008; T009 after T003, T005 and T007; T010 after T006 and T009; T011 after T009; T012 last.
- US2: T013 → T014 → T015.
- US3: T016 and T017 in parallel; T018 after both; T019, T020 after T018; T021 last.
- US4: T022 first; T023 → T024 → T025 → T026.
- US5: T027 → T028 → T029.

## Parallel examples

- Foundational: T002 (`timeline.rs`), T004 (`coris_workspace/src/lib.rs`), T006 (`diff_view.rs`).
- US1: T007 (`coris_git`) while T003 is done in `coris_workspace`.
- US3: T016 (`review.rs`) with T017 (`conversation.rs`).
- US4: T022 (`local_history.rs`) can start right after Phase 2, alongside US1.
- Polish: T030 with T031.

## Implementation strategy

MVP is Phases 1–4 (US1 and US2): a file's Git history with compare, Compare with File, Restore and Copy Commit ID. US3 (agent edits) and US4 (local history) are the next increments, each testable alone; US5 adds pin, refresh triggers and the filter. Each phase ends with the scoped tests and clippy of the crates it touched (`cargo test -p coris_git`, `-p coris_workspace`, `-p coris_agent`, `-p coris_ui`); the full gates run in T034.
