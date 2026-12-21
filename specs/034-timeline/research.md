# Research: Timeline view

Decisions taken while planning `034-timeline`, against the code at `2b261cc` and the design at `7c0beff` (the Timeline panel of `screens/Timeline.dc.html` is unchanged since `dae88b2`; later commits there touch only the composer and chat).

## R1. Where the core logic lives

- **Decision**:
  - `coris_git`: the file log (commits that changed one path, following renames, resumable in pages) and the text of a path at a commit.
  - `coris_agent`: the edits of one file in a `ReviewStore`, one per turn, with before and after text, line counts and the rejected flag; the end time of a turn from the conversation.
  - `coris_workspace::local_history` (new module): the store of saves.
  - `coris_workspace::timeline` (new module): the entry type built from plain fields, merging and ordering, the filter, paging, "the entry before", labels and relative times.
  - `coris_ui`: `timeline_panel.rs` (the view) and `timelining.rs` (the shell's side: reading on the background executor, opening diffs, Restore, Open Session, refresh triggers), following the `tasks_panel.rs` / `tasking.rs` split.
- **Rationale**: each source stays in the crate that already owns its data (constitution V keeps `git2` in `coris_git`; the review store's texts are private to `coris_agent`). The merge only needs plain values, so it sits in `coris_workspace`, which depends on neither `coris_git` nor `coris_agent`; `coris_ui` maps each source's public type to a `TimelineEntry` field by field. No new crate (VI).
- **Alternatives**: a `coris_timeline` crate (one user, breaks VI); merging in `coris_agent`, which sees `coris_git` but not `coris_workspace` (it would need a new crate edge for local history); merging in `coris_ui` (breaks I and II).

## R2. Reading a file's Git history

- **Decision**: `Repository::file_log(path) -> FileLog`, a walker like `GraphWalker`: it collects the commit ids from HEAD once (`Sort::TOPOLOGICAL | Sort::TIME`) and `next_page(50)` resumes where it stopped. A commit is listed when the path's tree entry differs from **every** parent's (git's default history simplification: a merge that kept one side's file is not listed); a root commit is listed when the path exists in it. Entries are compared by blob oid, so no content is read while listing.
- **Renames**: when the path is absent from all parents of a listed commit, the commit's diff against its first parent is run with `find_similar` (as `commit_diffs` already does); if it shows a rename to the path, the walk continues with the old path, and each `FileCommit` carries the path it had at that commit (US1.7). Like `git log --follow`, one path is followed at a time.
- **Shallow repositories**: libgit2 reports the boundary commits without parents, so they are treated as roots and the walk ends there without error; tested with `git clone --depth 2 file://…` in a temporary directory.
- **Which repository**: `GitRepository::open(file's directory)` (`git2::Repository::discover`), so nested repositories, submodules and worktree session directories answer from the repository that holds the file. Nothing runs: no `git` process, no hook, no filter (constitution III, SC-004). Blobs are read raw (no smudge filter), which is what Git stores.
- **Author "You"**: the commit's author email compared, case-insensitively, with `identity().email.value`, as `GraphWalker` already does for `AuthorKind::You`; the walker reads it once.
- **Rationale**: one pass over the ids, stopping after 50 matches, meets SC-002 for files changed recently; a file whose last change is deep in a 100,000-commit history walks further but on the background executor, so frames are not affected. A generation counter drops stale results when the file changes, as `diff_view.rs` does.
- **Alternatives**: a loop of `last_change` / `first_parent` (first-parent only, no renames, one call per step); `git log --follow` (starts a process, constitution III); git2's pathspec revwalk filtering (does not follow renames and is not faster).

## R3. A file's text at an entry

- **Decision**: `Repository::file_at(id, path) -> Result<FileText>` with `FileText { Text(String), Binary, TooLarge, Missing }`; the 5 MiB limit and the binary test are those of `coris_project::doc::read_text` (`MAX_FILE_BYTES`, NUL byte / not UTF-8), so a file the editor refuses is refused here too (Edge Case: "cannot be compared"). Agent edits give their own `before`/`after`; saves give their stored text; Compare with File takes the buffer (`Editors::text`) or, with no open tab, `coris_project::doc::read_text`.
- **Alternatives**: making `diff.rs`'s private `tree_text` public (it hides binary and size, which the view must tell apart).

## R4. Showing two versions in the diff view

- **Decision**: a new `DiffKey::Texts { path, title, old: Option<String>, new: Option<String> }`, read by `read_diffs` through `coris_git::diff_texts`, titled by its `title`, read-only (no stage or revert actions in the toolbar). One timeline diff tab is reused per file and title, as other keys are. Titles: a commit is its short id; a save is "Saved <relative time>"; an agent edit's sides are "Before" and "<agent>"; the buffer is "Current"; so a commit click reads "orders.rs (a1b2c3d) ↔ (e4f5a6b)" (US1.6) and the oldest entry has an empty left side.
- **Rationale**: `DiffKey::Compare` already carries two texts but is tied to the merge editor's sides and label; a separate key keeps both readable. The texts are read before the tab opens, on the background executor.
- **Alternatives**: `DiffKey::CommitFile` for commits (compares with the first parent, not with the entry before in the shown list, and does not follow renames).

## R5. What a click compares

- **Decision**: a commit or a save compares the entry before it in the shown list with the entry (FR-005, Assumptions). An agent edit compares its own before and after (US3.3: "exactly that edit"), because the entry before it in the list may be a commit or save that does not match the agent's starting text.
- **Spec**: FR-005 and US3.3 disagree; proposed to add "except an agent edit, which compares its own before and after" to FR-005 (Open points in plan.md).

## R6. Agent edits

- **Decision**: `ReviewStore::file_edits(path) -> Vec<FileEdit>`: for every turn that changed `path` (already one record per turn and path, first `before` and last `after`, so US3.2 holds without extra merging), the texts, the added and removed counts from the diff's lines (as `tally` counts them), and `rejected` when every hunk is `Rejected`. Paths in the store are canonical, so the view canonicalises the file before asking. The time is the `Entry::TurnEnd { at }` that follows `Entry::TurnSummary { turn }` (`Conversation::turn_ended_at(turn)`); a turn still running uses the time of its last recorded change, i.e. now.
- **Sessions**: all sessions in `AgentSessions::sessions()`, open or closed. With "restore sessions" off, saved sessions are not loaded and their edits are not listed; the timeline does not read the database for them.
- **Deleted sessions** (US3.6, NEEDS CLARIFICATION in the spec): resolved with the spec's proposal: the edits disappear with the session, since the before texts live only in the session's review store.
- **Agent dot**: there is no per-agent colour; the sessions sidebar draws every agent with `theme::AGENT`, so the timeline does too (spec Assumptions).
- **Partly rejected**: an edit with some hunks rejected shows its counts without "rejected"; only a fully rejected edit is marked.
- **Alternatives**: copying agent edits into local history so they outlive the session (more storage, a second copy of the same text; the spec proposes not to).

## R7. Local history storage

- **Decision**: a separate SQLite file `local-history.sqlite3` in `user_data_dir()`, opened by `coris_workspace::local_history::LocalHistory` with its own connection, used only from the background executor. One table `save(id INTEGER PRIMARY KEY, path TEXT NOT NULL, at INTEGER NOT NULL, content TEXT NOT NULL)` with an index on `(path, at)`; `PRAGMA auto_vacuum = INCREMENTAL` so pruned space is returned. Nothing but path, time and content is stored (FR-004).
- **Retention** (US4.3, NEEDS CLARIFICATION in the spec): resolved with the spec's proposal: at most 50 saves per file and 30 days; a text over 1 MiB is not recorded; when the total content exceeds 256 MiB the oldest saves of any file are dropped first. Applied on each insert (per file and age) and when the store opens (age and total).
- **Unchanged saves** (US4.2): an insert whose content equals the file's newest recorded content is skipped.
- **Rationale**: the state database is one shared connection used on the UI thread; blobs of up to 1 MiB there would make every layout save wait on them and grow `state.sqlite3`, which does not shrink. `rusqlite` is already a dependency of `coris_workspace`, so no new crate is added. Files of one SQLite database are simpler to prune and test than a directory of copies.
- **Alternatives**: a table in `state.sqlite3` (shares the UI's connection, file growth); one file per save plus an index file like VS Code (two things to keep consistent, more code); compressing contents with `flate2` (already in `coris_workspace`; not needed at these limits, can be added later without a schema change of meaning).

## R8. Which saves are recorded

- **Decision**: `Editors::save` keeps writing for every caller; the user's save (`save_reporting`) and auto save (`auto_save_now`) emit a new `EditorsEvent::UserSaved { path, text }` after a successful write, `write_through` (an agent's write through an open buffer) does not. The shell hands the text to `LocalHistory::record` on the background executor when it is at most 1 MiB. Raster images are never recorded (`save` writes nothing for them).
- **Rationale**: US4.4 excludes agent writes; the agent's edit is already in its review store.
- **Alternatives**: recording in `Shell`'s `EditorsEvent::Saved` handler (cannot tell an agent's write apart).

## R9. Paging the merged list

- **Decision**: agent edits and saves of the file are all loaded (at most tens of turns, 50 saves); commits are loaded 50 at a time. `Timeline::shown(limit)` returns the first `limit` merged entries, but never an entry older than the oldest loaded commit while the log has more, so the order cannot change when more commits arrive; "Load more" raises `limit` by 50 and asks the log for its next page when needed. "Load more" is shown while entries are cut or the log has more.
- **Ordering**: newest first by time in milliseconds (commit seconds × 1000); equal times order commits, then agent edits, then saves (Edge Cases).

## R10. Relative times

- **Decision**: `timeline::relative_time(at_ms, now_ms)`: "now" under a minute, then "<n> min(s)", "<n> hr(s)", "<n> day(s)", "<n> wk(s)", "<n> mo(s)", "<n> yr(s)", singular for 1 (US1.4). Weeks under 30 days, months under 365 days.
- **Alternatives**: `coris_git::compact_age` ("9 min", "3 h"), whose words differ from the design's.

## R11. Following, refreshing

- **Decision**: the followed file changes when the active center tab changes to another file tab, unless pinned; with no file tab it keeps the last file only while pinned. Triggers that re-read within 2 s (US5.2): `EditorsEvent::UserSaved` for the file (adds the save at once); `cx.observe(&agents)` comparing the sum of the sessions' `review.revision()` (agent edits); `git_panel::StatusChanged` of the repository holding the file and `FsEvent::DirChanged` of the file's directory (commits, debounced 300 ms). Refresh re-reads all three. A commit made in a worktree session's repository that `git_panel` does not watch shows on Refresh or the next file event.
- **Pin and filter**: pin is per window and not saved; the filter is `Layout::timeline_filter` (FR-008), all three on by default, saved like `collapsed_tasks`.

## R12. Restore Contents and Open Session

- **Decision**: Restore opens the file if needed (`open_file`) and calls `state.replace_all(text, window, cx)` on its buffer, the call `write_through` makes, without saving (FR-006), so Undo takes it back and the tab shows modified. Open Session calls `AgentSessions::select(id)` and a new `reveal_turn(id, turn)` that scrolls the chat to the `TurnSummary` of the turn, like `reveal_subagent`.

## R13. Tests

- **Decision**: `coris_git` integration tests on temporary repositories made with the `git` CLI (as existing tests do): 60 commits paged 50 + 10, a merge kept from one side not listed, a rename followed with the old path, a shallow clone, `file_at` text, binary, missing; a repository whose hooks and filters would fail, read with no process started (SC-004). `coris_agent`: `file_edits` for two turns, a fully and a partly rejected edit, a created file. `coris_workspace`: record, skip unchanged, 1 MiB skip, 50-per-file, 30-day and 256 MiB pruning (with small limits passed in tests), reopen; merging, tie order, filter, paging, "the entry before", relative times. `coris_ui`: `#[gpui_kit::test]` window tests of the list with all three kinds, Load more, click to compare, the context menu's enabled and disabled items, Restore and Undo, Pin and Filter (SC-005).
