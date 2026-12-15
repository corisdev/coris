# Tasks: Diff toolbar and merge editor polish

**Input**: `specs/041-diff-toolbar/spec.md`

- [X] T001 `FileDiff::ignoring_whitespace` (`crates/coris_git/src/diff.rs`); test `ignoring_whitespace_keeps_only_real_changes`
- [X] T002 `head_commit`, `first_parent`, `next_change` (`crates/coris_git/src/lib.rs`, `repo.rs`, `blame.rs`); test `head_parent_and_next_change_walk_a_files_revisions`
- [X] T003 Toolbar and menu rows shared by the merge editor and the diff tab (`crates/coris_ui/src/title_menu.rs`, `merge_view.rs`)
- [X] T004 Diff tab state: current change, Collapse Unchanged Regions, whitespace, the menu (`crates/coris_ui/src/diff_view.rs`); test `the_toolbar_moves_between_changes_and_collapses`
- [X] T005 The diff toolbar, More Actions and their actions (`crates/coris_ui/src/diff_toolbar.rs`, `groups_view.rs`, `chat.rs`, `git_panel.rs`); tests `the_more_menu_acts_as_vs_codes`, `revisions_and_the_line_commit`, `the_sparkle_adds_the_file_to_the_chat`
- [X] T006 Merge editor: Collapse in More Actions, VS Code colors (`crates/coris_ui/src/merge_view.rs`, `theme.rs`); test `collapsing_folds_every_pane_and_a_hidden_row_unfolds`
- [X] T007 Commit button colors (`crates/coris_ui/src/git_panel.rs`, `theme.rs`)
