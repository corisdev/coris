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

- **Decision**: three read-only text panes in the Compare tab (base, then the two attempts
  picked; a Left/Right picker with more than two attempts). Base text with `file_at` at the base
  commit, the attempts' texts from their worktrees.
- **Rationale**: `MergeView` is bound to a conflicted file of a repository (status, staging,
  Complete Merge); a read-only mode there would touch many paths. The panes show the same three
  texts.
- **Alternatives**: `MergeView` with a read-only flag: kept as task T013.

## R7. Keep

- **Decision**: the kept session's `attempt` is cleared (its row becomes a plain session row); each
  other attempt's `attempt` is cleared and `065`'s `run_archive` runs with the branch kept, its
  runs stopped and its worktree removed only when it has no uncommitted changes; then the kept
  session is selected and its worktree's Changes open in a diff tab.
- **Rationale**: Review diff (`030`) is not built yet; the Changes group diff of the worktree is
  what exists.
