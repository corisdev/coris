# Quickstart: validating 065

```sh
cargo test -p coris_project worktree
cargo test -p coris_workspace approved_commands
cargo test -p coris_git --test worktree
cargo test -p coris_ui --lib worktree_run
```

| Scenario | Test |
|---|---|
| Parse, line of an error, no file | `worktree_config::tests::*` |
| Copy refuses `..`, absolute paths and links out (US1.7) | `copy_takes_files_and_folders_and_refuses_paths_outside` |
| Steps, Retry, Skip; commands left out without permission (US1.3, 1.5) | `worktree_setup::tests::*` |
| A command runs in the worktree with the environment; Stop ends it | `a_command_runs_in_the_worktree_with_the_environment`, `stop_ends_a_command_that_waits` |
| Ports stay per working copy and command, never clash (SC-002) | `ports_stay_per_working_copy_and_command_and_never_clash` |
| Approval kept until the list changes (US1.6) | `approved_commands_are_kept_per_folder_until_they_change` |
| US1 independent test: asked once, `.env` and marker before the first message | `a_new_worktree_is_set_up_before_the_first_message` |
| US1.3 Retry / Skip, the message waits | `a_failed_step_waits_for_retry_or_skip` |
| US2: Run, `PORT`, chip, "Run" tab, Stop | `run_gives_each_working_copy_its_port_and_stop_ends_it`, `without_run_commands_there_is_no_run_button` |
| US3: Archive merged, branch kept on untick, done, Reopen | `archive_removes_the_worktree_and_branch_and_reopen_brings_it_back` |
| US3.3, 3.4: unmerged, dirty worktree kept | `archive_of_an_unmerged_branch_keeps_it_and_dirty_files_unless_ticked` |
