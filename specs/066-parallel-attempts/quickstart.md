# Quickstart: One task, several agents, and Compare (066)

Run `cargo test -p coris_agent attempts`, `cargo test -p coris_git merge` and
`cargo test -p coris_ui compare` (`merge_view` too, as it shares the panes).

| Scenario | Test |
|---|---|
| US1.1–1.3: "+ agent", × to remove, "Start all", none in the folder itself | `the_folder_itself_takes_one_agent_only` |
| US1 independent test, US1.2, US1.4, US1.5: two worktrees on `<branch>` and `<branch>-b` from one base commit, both prompted, one group row, no Compare without changes | `two_attempts_start_on_branches_of_their_own_under_one_row` |
| US2.1–2.4: Changes per attempt as git counts them, "—" for tests and tokens, the files table, the three-way view, Keep A archives B (clean worktree removed, branch kept) | `compare_shows_each_attempt_and_keep_archives_the_others` |
| US1.6: B's worktree cannot be made; A starts, B is listed with the reason, × dismisses it | `an_attempt_that_fails_shows_why_and_the_other_starts` |
| R1, R5: branch names, test counts of cargo / pytest / Jest, the agent's last test run, tokens, file rows | `coris_agent::attempts::tests` |

What is left (plan, 2026-12-25); these tests are written with it:

| Scenario | Expected |
|---|---|
| T011: Keep A after the agent of A edited a file, and again after it committed | The Review diff tab of A is active and lists its change |
| T011: Keep an attempt whose review holds no change | The worktree's Changes open |
| T013, core: one attempt adds lines, the other changes a later line | `Layout::of_chunks` puts each unchanged line on the same row in all three versions |
| T013: click a file, scroll one pane | Three read-only panes, the changed lines tinted, the others at the same offset |
| T013: a file new in A; a binary file | "Not in this version" on Base and B; the reason instead of the panes |
| R8: Compare open, attempt A starts another turn | Keep A is disabled until the turn ends |
| R8: A edits the open file during the turn | Its size and the open view show the edit before the turn ends |
| `032`'s window tests | Pass unchanged after `synced_panes` is taken out |

By hand: open a trusted git folder, New session → New worktree, pick two agents with "+ agent",
type a task, Start both. Let both change files; press Compare on the group row; click a file;
scroll a pane and check that the rows stay level; Keep one and check that its Review diff opens.
