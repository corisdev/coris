# Tasks: Sync and Publish on the Commit button

**Input**: `specs/039-sync-publish-button/spec.md`

- [X] T001 `CommitAction::Publish` and `Sync`, `commit_action(status, counts)` (`crates/coris_git/src/lib.rs`, `rules.rs`); tests `a_clean_branch_publishes_or_syncs`, `commit_action_labels`
- [X] T002 The button runs Push Branch or Sync, with the `cloud-upload` and `sync` icons (`crates/coris_ui/src/git_panel.rs`, `icons/mod.rs`, `assets/icons/codicons/cloud-upload.svg`); test `a_clean_branch_publishes_then_syncs`
