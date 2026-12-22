# Quickstart: One task, several agents, and Compare (066)

Run `cargo test -p coris_agent attempts` and `cargo test -p coris_ui compare_view`.

| Scenario | Test |
|---|---|
| US1.1–1.3: "+ agent", × to remove, "Start all", none in the folder itself | `the_folder_itself_takes_one_agent_only` |
| US1 independent test, US1.2, US1.4, US1.5: two worktrees on `<branch>` and `<branch>-b` from one base commit, both prompted, one group row, no Compare without changes | `two_attempts_start_on_branches_of_their_own_under_one_row` |
| US2.1–2.4: Changes per attempt as git counts them, "—" for tests and tokens, the files table, the three-way view, Keep A archives B (clean worktree removed, branch kept) | `compare_shows_each_attempt_and_keep_archives_the_others` |
| US1.6: B's worktree cannot be made; A starts, B is listed with the reason, × dismisses it | `an_attempt_that_fails_shows_why_and_the_other_starts` |
| R1, R5: branch names, test counts of cargo / pytest / Jest, the agent's last test run, tokens, file rows | `coris_agent::attempts::tests` |

By hand: open a trusted git folder, New session → New worktree, pick two agents with "+ agent",
type a task, Start both. Let both change files; press Compare on the group row; click a file; Keep
one.
