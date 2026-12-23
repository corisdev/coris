# Tasks: Graph branch menu and Drop Commit

**Input**: `specs/038-graph-branch-menu/spec.md`

**Tests**: required by the constitution (II); listed with each task.

## Phase 1: Core (FR-001, FR-002)

- [X] T001 `Repository::rename_branch`, `delete_branch`, `push_branch`, `merge_branch`, `drop_commit` and `GitError::NotFullyMerged` (`crates/coris_git/src/lib.rs`, `repo.rs`); integration tests in `crates/coris_git/tests/branch_menu.rs`

## Phase 2: Drop Commit (US1)

- [X] T002 [US1] Drop Commit… in the commit menu with its confirmation; `Op::DropCommit` in the git panel with its error text (`crates/coris_ui/src/graph_view.rs`, `git_panel.rs`); window test `drop_commit_removes_the_commit_from_the_branch`

## Phase 3: The branch menu (US2)

- [X] T003 [US2] A right-click on a branch chip opens the branch menu; remote chips show only Checkout, Merge, Rebase and Copy (`crates/coris_ui/src/graph_view.rs`); window test `a_branch_chip_opens_the_branch_menu`
- [X] T004 [US2] Checkout, Rename (dialog), Delete (with Force Delete), Merge, Rebase, Push and Copy run through the git panel (`crates/coris_ui/src/graph_view.rs`, `git_panel.rs`, `dialog.rs`); window tests `the_branch_menu_renames_and_deletes`, `the_branch_menu_checks_out_merges_and_pushes`

## Phase 4: Remote branches, archive and selection (US2, 2026-12-23)

- [X] T005 [US2] `Repository::delete_remote_branch`, `pull_branch` and `archive` (`crates/coris_git/src/lib.rs`, `repo.rs`); integration tests in `crates/coris_git/tests/branch_menu.rs`
- [X] T006 [US2] Delete Remote Branch, Pull into current branch, Create Archive and Select / Unselect in Branches Dropdown (`crates/coris_ui/src/graph_view.rs`, `git_panel.rs`); window tests `the_remote_branch_menu_pulls_and_deletes`, `the_branch_menu_archives_and_selects`
