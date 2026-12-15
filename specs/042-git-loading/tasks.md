# Tasks: Loading for git calls

**Input**: `specs/042-git-loading/spec.md`

- [X] T001 `Running` on the repository block, its remote label (`crates/coris_ui/src/git_panel.rs`)
- [X] T002 `spinning` and `progress_bar` (`crates/coris_ui/src/widgets.rs`)
- [X] T003 Changes: progress bar, primary button label and spinner, disabled while busy (`git_panel.rs`); test `a_clean_branch_publishes_then_syncs`
- [X] T004 Status bar entry for remote calls; turning loaders in the Git Graph and Settings › Git (`status_bar.rs`, `lib.rs`, `graph_view.rs`, `git_settings_view.rs`); test `fetch_brings_remote_commits_and_a_failure_opens_the_dialog`
