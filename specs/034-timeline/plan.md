# Implementation Plan: Timeline view

**Branch**: `feat/034-timeline` | **Date**: 2026-12-21 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/034-timeline/spec.md`

**Design reference**: `corisdev/coris-design` @ `7c0beff` (`screens/Timeline.dc.html`, `screens/MenuBar.dc.html`). The Timeline panel is unchanged since `dae88b2`, the commit the spec records; the commits since touch only the composer and chat.

## Summary

The Timeline icon of the right sidebar, a placeholder today (`unbuilt_button` in `right_sidebar.rs`), becomes a view of one file's history: Git commits read with `git2` (renames followed, 50 at a time), the agent edits that the sessions' review stores already hold, and a new local history of the user's saves. A click compares an entry with the one before it in the diff view; the context menu compares with the buffer, restores into the buffer, copies the commit id or opens the session. Everything that is not drawing lives in core crates and is tested without a window:

- `coris_git`: `Repository::file_log` (resumable `FileLog` walker) and `Repository::file_at`.
- `coris_agent`: `ReviewStore::file_edits`, `Conversation::turn_ended_at`.
- `coris_workspace`: `local_history` (new module, its own SQLite file in the user data directory) and `timeline` (new module: entries, merge, order, filter, paging, labels, relative times); `Layout::timeline_filter`, `LayoutTab::Timeline`.
- `coris_ui`: `timeline_panel.rs` (the view) and `timelining.rs` (the shell's side), with small changes to the right sidebar, the editor's save events, the diff view's keys, the sessions' turn reveal and the menus.

Decisions and their reasons are in [research.md](./research.md) (R1–R13); types in [data-model.md](./data-model.md); the core functions in [contracts/core-api.md](./contracts/core-api.md); the walk-through in [quickstart.md](./quickstart.md).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: none new. `git2` (reads, `coris_git` only), `rusqlite` (`coris_workspace`), `gpui-kit` (`coris_ui`). The crate graph of `docs/ARCHITECTURE.md` is unchanged.

**Storage**: new SQLite file `local-history.sqlite3` in `user_data_dir()` (table `save`, R7); `Layout` JSON gains `timeline_filter` and `LayoutTab::Timeline`. `state.sqlite3`'s schema stays at 8. Nothing is written in a folder.

**Testing**: `cargo test`: `coris_git` integration tests on temporary repositories (paging, merge simplification, rename, shallow clone, `file_at` kinds, no process with failing hooks and filters); `coris_agent` unit tests of `file_edits` and `turn_ended_at`; `coris_workspace` tests of local history limits and reopen, and of the timeline's merge, order, filter, paging, labels and times; `#[gpui_kit::test]` window tests in `coris_ui` (SC-005).

**Target Platform**: macOS and Linux desktop; paths through `std::path`, canonicalised for matching agent edits and saves.

**Project Type**: Desktop application, Cargo workspace; touches `crates/coris_git`, `crates/coris_agent`, `crates/coris_workspace`, `crates/coris_ui` and `docs/ARCHITECTURE.md`.

**Performance Goals**: first entries within 1 s for a file with 1,000 commits in a 100,000-commit repository, every frame under 16 ms meanwhile (SC-002): the log, blob reads and local-history reads run on the background executor, listing compares blob ids only, a generation counter drops stale reads. Changes show within 2 s (R11).

**Constraints**: no GPUI, `git2` or ACP type in another crate's API; no process started to read history; file contents never logged (FR-009); local history holds only path, time and content (FR-004); `unsafe` forbidden.

**Scale/Scope**: one file per view; commits paged by 50; tens of agent edits; at most 50 saves per file, 256 MiB in total.

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass: log, blob text, agent edits, local history, merge, filter, paging, labels and times are in `coris_git`, `coris_agent` and `coris_workspace`; `coris_ui` draws rows, runs reads on the executor and forwards actions. |
| II. Core logic tested | Pass: every function of contracts/core-api.md has a test task (R13); interactive behaviour has window tests (SC-005). |
| III. Untrusted repositories | Pass: history is read with `git2` only, blobs raw, no hook, filter or `git` process; checked by a test with failing hooks and filters (SC-004). Restore Contents changes a buffer only. |
| IV. No credentials | Pass: nothing secret is read or stored; file contents are kept in the user data directory only and never logged or sent (FR-009). |
| V. Library types behind ours | Pass: `FileLog`, `FileCommit`, `FileText` are `coris_git` types; `FileEdit` is `coris_agent`'s; the timeline takes plain fields. |
| VI. Simplicity | Pass: no new crate, trait or dependency. One new diff key, one new editor event, two new core modules each with one job. |

Re-checked after design: unchanged. No violations.

## Project Structure

### Documentation (this feature)

```text
specs/034-timeline/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   └── core-api.md
└── tasks.md             # /speckit-tasks
```

### Source Code

```text
crates/coris_git/src/history.rs              # FileLog, FileCommit, FileText; file_log, file_at (new)
crates/coris_git/src/lib.rs                  # Repository::file_log / file_at, re-exports
crates/coris_git/tests/history.rs            # paging, merges, rename, shallow, file_at, no process
crates/coris_agent/src/review.rs             # FileEdit, ReviewStore::file_edits
crates/coris_agent/src/conversation.rs       # Conversation::turn_ended_at
crates/coris_workspace/src/local_history.rs  # LocalHistory, Limits, SavedVersion (new)
crates/coris_workspace/src/timeline.rs       # TimelineEntry, EntryKind, Filter, Timeline, relative_time (new)
crates/coris_workspace/src/lib.rs            # modules; Layout::timeline_filter; LayoutTab::Timeline
crates/coris_ui/src/timeline_panel.rs        # TimelineView: title row, file line, rows, Load more, footer, menus, empty states (new)
crates/coris_ui/src/timelining.rs            # impl Shell: follow, reads, compare, restore, copy, open session, refresh triggers (new)
crates/coris_ui/src/right_sidebar.rs         # view_button for Timeline in place of unbuilt_button
crates/coris_ui/src/lib.rs                   # RightTab::Timeline, the panel, event wiring (UserSaved, StatusChanged, FsEvent, agents observe)
crates/coris_ui/src/workspace_actions.rs     # layout <-> RightTab::Timeline, timeline_filter
crates/coris_ui/src/editor.rs                # EditorsEvent::UserSaved from save_reporting and auto_save_now
crates/coris_ui/src/diff_view.rs             # DiffKey::Texts: label, read_diffs, root/side/grouped
crates/coris_ui/src/diff_toolbar.rs          # Texts: read-only toolbar
crates/coris_ui/src/agent_sessions.rs        # reveal_turn
crates/coris_ui/src/menus.rs                 # ShowTimeline handler
crates/coris_ui/src/windows.rs               # LocalHistory opened once, shared by windows
crates/coris_ui/src/visual.rs                # `timeline` for the shot example
docs/ARCHITECTURE.md                         # crates table, a "Timeline" design section, local-history file
```

**Structure Decision**: no new crate. The view follows the `tasks_panel.rs` / `tasking.rs` split: a panel that renders and a shell side that reads, opens and forwards.

## Phases

Each phase ends with the scoped tests and clippy of the crates it touched.

1. **Git history core (US1)**: `history.rs` with `file_log`, `FileLog::next_page`, rename following, merge simplification, shallow boundary, `file_at`; the test fake's methods; integration tests including SC-004.
2. **Timeline core (US1, US2)**: `timeline.rs`: entries, labels, `relative_time`, merge and tie order, filter, paging, `before`; `Layout::timeline_filter`, `LayoutTab::Timeline`; tests.
3. **View, commits (US1, US2)**: `RightTab::Timeline`, the icon, View › Timeline; `TimelineView` with the title row, file line, rows, Load more, footer, empty states; `DiffKey::Texts`; click to compare, Compare with File, Restore Contents, Copy Commit ID, the disabled Open Session; window tests.
4. **Agent edits (US3)**: `file_edits`, `turn_ended_at`, their tests; entries from every session; "rejected"; Open Session with `reveal_turn`; refresh on review revision; window tests with the fake agent.
5. **Local history (US4)**: `local_history.rs` with limits and tests; `EditorsEvent::UserSaved`; recording off the UI thread; entries; window test that a save appears and an agent write does not.
6. **Pin, Refresh, Filter (US5)**: pin, Refresh, filter popup with checkable items saved in the layout; refresh triggers within 2 s (R11); window tests.
7. **Polish**: `docs/ARCHITECTURE.md`; the `timeline` shot against the design; spec Status and Deviations; the quickstart walk; the three quality gates.

## Open points for the spec

Found while planning; all six were written into `spec.md` when the feature was built (T031).

1. **US3.6 and US4.3 NEEDS CLARIFICATION**: planned with the spec's own proposals (edits disappear with the session; 50 saves per file, 30 days, 1 MiB, 256 MiB). Proposed to write them into the spec as decided.
2. **FR-005 vs US3.3**: a click on an agent edit compares that edit's before and after, not the entry before it in the list (R5). Proposed to add that exception to FR-005.
3. **Diff titles for saves and agent edits**: the spec gives only the commit form; planned "Saved <time>", "Before" / "<agent>", "Current" (R4). Proposed as an acceptance scenario.
4. **Design reference**: the header says `dae88b2`, FR-011 says `b0b3d17`; proposed to make FR-011 cite the same commit, now `7c0beff`.
5. **Restore sessions off**: saved sessions are not loaded, so their agent edits are not listed (R6). Proposed as an Edge Case.
6. **Partly rejected edit**: shows its counts without "rejected" (R6). Proposed in US3.5.

## Complexity Tracking

No violations.
