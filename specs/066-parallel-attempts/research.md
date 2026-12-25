# Research: One task, several agents, and Compare (066)

## R1. Branch names

- **Decision**: the typed branch for A, then `<branch>-b`, `-c`, `-d`; a taken name gets `-2`, `-3`
  (`attempts::attempt_branches`).
- **Rationale**: the spec's Assumptions and the design's `agent/refund-b`.
- **Alternatives**: a number per attempt (`-2`, `-3`): does not match the letters in the sidebar.

## R2. Starting several attempts

- **Decision**: `Shell::start_attempts` creates every worktree in one background task, reads each
  new worktree's HEAD as the base commit, then runs the usual `finish_start` per attempt. A failed
  one (worktree or agent) is listed under its group as "<letter> · <agent> Failed" with the reason
  until dismissed, and the others go on; when none starts, the draft stays with the reasons.
- **Rationale**: reuses the single-session path (setup, first message, focus) unchanged.
- **Alternatives**: a toast only: the reason is gone once it fades.

## R3. The group

- **Decision**: `SessionInfo.attempt: Option<AttemptOf { group, letter, base }>`, saved with the
  session; the group id is A's branch name, unique among the folder's branches when it starts.
- **Rationale**: the spec's "Coris's own data, saved with the sessions"; no table, no new file.
- **Alternatives**: a separate group record: one more thing to keep in step for no new behavior.

## R4. Sidebar

- **Decision**: `sessions::groups` puts a group's attempts together, A to D, where the newest of
  them falls; a "▾ <title>" row comes before them, with Compare once two have changes
  (`ChangeTally`). Rows read "<letter> · <agent>" and the branch with +/−.
- **Alternatives**: a foldable group with its own state: not asked for.

## R5. Compare's numbers

- **Decision**: Changes from `Repository::diff_to(base)` on each worktree (commits, uncommitted and
  untracked files, as `git diff <base>` with untracked files would). Tests: the newer of the
  agent's last tool call whose command runs tests (`attempts::is_test_command`) and the last test
  task run in the worktree; counts from the output when given (`attempts::test_counts`), else
  "Passed"/"Failed". Time: the turns' durations. Tokens: only what the agent reported.
- **Rationale**: FR-007 — never estimated.
- **Note**: a task run keeps its output only when it fails, so a passed task run shows "Passed"
  without counts.

## R6. The three-way view

Revised 2026-12-25 (T013); first built as three plain text panes.

- **Decision**: a read-only `CompareFile` view inside the Compare tab with three columns, Base, then
  the two attempts picked. It is made of the merge editor's (`032` R6) parts, not of `MergeView`:
  - **Rows**: `coris_git::merge::chunks(base, a, b)` with A as Current and B as Incoming, and a new
    `Layout::of_chunks` that makes one `Unit` per chunk, with `conflict: None` as there is no action
    row. `Layout::padding` then works unchanged.
  - **Panes**: `merge_view`'s `PaneView`, `Padding` and the scroll following (`pane_changed`) move to
    `coris_ui::synced_panes` and serve both views. Each pane is a read-only `EditorState` with the
    file's language, no folding and no soft wrap.
  - **Colors**: the lines an attempt changed get the merge editor's `MERGE_CHANGE` tint in its pane;
    places where both changed and differ also get its warning tick in the overview ruler. Base has
    no tint, as in `032`.
  - **Texts**: base with `file_at` at the base commit, the attempts with
    `coris_project::doc::read_text`; line endings are made LF on all three before the chunks. A file
    absent in a version is an empty pane whose header says "Not in this version". When any version
    is binary, not UTF-8 or too large, the view shows the reason instead of the panes.
- **Rationale**: the spec asks for `032`'s layout without merge actions. `MergeDoc::layout` pads only
  around conflicts, so a change made by one attempt alone would leave the panes out of step until
  the next conflict; in Compare most changes are of that kind, so every chunk is a unit.
- **Alternatives**: `MergeView` with a read-only flag: it is built on `MergeFile` and `MergeDoc`
  (Result, decisions, operation, staging, stale state), so nearly each method would need the flag.
  Two diff tabs, base to A and base to B: not side by side.

## R7. Keep

Revised 2026-12-25 (T011); it first opened the worktree's Changes, as `030` was not built.

- **Decision**: the kept session's `attempt` is cleared (its row becomes a plain session row); each
  other attempt's `attempt` is cleared and `065`'s `run_archive` runs with the branch kept, its
  runs stopped and its worktree removed only when it has no uncommitted changes; then the kept
  session is selected and `Shell::open_review` opens its Review diff. When its review holds no
  change (edits the agent did not make, or a session whose review is gone), the worktree's Changes
  open as before.
- **Rationale**: US2.4 and card 6. The review is saved with the session (`070`), so it is there after
  a restart, and it also shows changes the agent committed, which the unstaged diff does not.
- **Alternatives**: always Review diff: an empty tab in the fallback's cases.

## R8. When Compare reads again

- **Decision**: on every `StateChanged` of a member, a turn's start included (now only when it
  leaves a live turn), and on `FileChanged` of a path inside a member's worktree. While a read runs,
  another request only marks that one more is needed, so a burst of edits costs one more read.
  Results are matched to columns by session id, not by position. The pair is kept by session id
  too, and an open file view reads its texts again with the columns: unchanged texts leave it
  alone, changed ones keep the scroll offset. If one of the pair left the group, the view closes.
- **Rationale**: US2.5. Today `running` is stale after an attempt starts another turn, so Keep can
  archive an attempt in the middle of its work.
- **Alternatives**: a timer: reads when nothing changed. The git panel's `StatusChanged`: covers only
  repositories the panel lists.
- **Limit**: an edit made outside the agent shows at the next of these events or when Compare is
  opened again.
