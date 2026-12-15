//! Pure rules the git panel draws from: which group a change goes in, what
//! the Commit button does, the status letter, and the rows of a block.

use std::path::Path;

use crate::{
    ChangeKind, ChangeView, CommitAction, FileChange, Group, Head, RepoStatus, Row, TreeEntry,
};

/// Conflicted files go to Merge whatever their `staged` flag says; the rest
/// by their side.
pub fn group(change: &FileChange) -> Group {
    if change.kind == ChangeKind::Conflicted {
        Group::Merge
    } else if change.staged {
        Group::Staged
    } else {
        Group::Unstaged
    }
}

/// The Commit button's state, checked in order: a conflict, the staged
/// count, then any other change. A repository with no change on a branch
/// publishes it when it has no upstream, or syncs it when `counts` (behind,
/// ahead of the upstream) are not both zero (`039`). Not during a rebase.
pub fn commit_action(status: &RepoStatus, counts: Option<(usize, usize)>) -> CommitAction {
    let mut staged = 0;
    for change in &status.changes {
        match group(change) {
            Group::Merge => return CommitAction::ResolveConflictsFirst,
            Group::Staged => staged += 1,
            Group::Unstaged => {}
        }
    }
    if staged > 0 {
        return CommitAction::Commit { staged };
    }
    if !status.changes.is_empty() || status.rebase.is_some() {
        return CommitAction::NothingStaged;
    }
    match (&status.head, counts) {
        (Head::Branch { upstream: None, .. }, _) => CommitAction::Publish,
        (Head::Branch { .. }, Some((behind, ahead))) if behind + ahead > 0 => {
            CommitAction::Sync { behind, ahead }
        }
        _ => CommitAction::NothingStaged,
    }
}

pub fn status_letter(kind: ChangeKind) -> char {
    match kind {
        ChangeKind::Added => 'A',
        ChangeKind::Modified => 'M',
        ChangeKind::Deleted => 'D',
        ChangeKind::Renamed => 'R',
        ChangeKind::Untracked => 'U',
        ChangeKind::Conflicted => '!',
    }
}

/// The flat list of rows drawn for one block.
///
/// Groups come in the order Merge, Staged, Changes. As the design draws them,
/// Merge and Staged have a header only when they hold a file; Changes always
/// has one. In list view each file sits at depth 0 with its directory as a
/// hint, in path order. In tree view the rows are laid out as VS Code does
/// (`crate::tree`): folders before files, a chain of single folders as one
/// row "a / b", and a level of depth for each folder a row sits in.
pub fn rows(changes: &[FileChange], view: ChangeView) -> Vec<Row> {
    let mut out = Vec::new();
    for group_kind in [Group::Merge, Group::Staged, Group::Unstaged] {
        let members: Vec<&FileChange> = changes.iter().filter(|c| group(c) == group_kind).collect();
        if members.is_empty() && group_kind != Group::Unstaged {
            continue;
        }
        out.push(Row::GroupHeader {
            group: group_kind,
            count: members.len(),
        });
        match view {
            ChangeView::List => {
                let mut sorted = members;
                sorted.sort_by(|a, b| a.path.cmp(&b.path));
                for change in sorted {
                    out.push(Row::File {
                        change: change.clone(),
                        group: group_kind,
                        depth: 0,
                        hint: dir_label(&change.path),
                    });
                }
            }
            ChangeView::Tree => {
                let paths: Vec<&Path> = members.iter().map(|c| c.path.as_path()).collect();
                for entry in crate::tree::layout(&paths) {
                    out.push(match entry {
                        TreeEntry::Dir { label, path, depth } => Row::Dir { label, path, depth },
                        TreeEntry::File { index, depth } => {
                            file_row(members[index], group_kind, depth)
                        }
                    });
                }
            }
        }
    }
    out
}

fn file_row(change: &FileChange, group: Group, depth: u8) -> Row {
    Row::File {
        change: change.clone(),
        group,
        depth,
        hint: None,
    }
}

/// The parent directory as "a / b", or `None` at the root.
fn dir_label(path: &Path) -> Option<String> {
    let parent = path.parent()?;
    let parts: Vec<String> = parent
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" / "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, kind: ChangeKind, staged: bool) -> FileChange {
        FileChange::new(path, kind, staged)
    }

    fn status(changes: Vec<FileChange>) -> RepoStatus {
        RepoStatus {
            head: Head::Branch {
                name: "main".into(),
                upstream: None,
            },
            changes,
            rebase: None,
        }
    }

    #[test]
    fn dirty_follows_any_change() {
        assert!(!status(vec![]).dirty());
        assert!(status(vec![change("a.rs", ChangeKind::Modified, true)]).dirty());
    }

    #[test]
    fn conflicted_files_go_to_merge_whatever_staged_says() {
        assert_eq!(
            group(&change("a", ChangeKind::Conflicted, true)),
            Group::Merge
        );
        assert_eq!(
            group(&change("a", ChangeKind::Conflicted, false)),
            Group::Merge
        );
        assert_eq!(group(&change("a", ChangeKind::Added, true)), Group::Staged);
        assert_eq!(
            group(&change("a", ChangeKind::Untracked, false)),
            Group::Unstaged
        );
    }

    #[test]
    fn commit_action_checks_conflicts_then_staged() {
        let conflict = status(vec![
            change("a", ChangeKind::Conflicted, false),
            change("b", ChangeKind::Modified, true),
        ]);
        assert_eq!(
            commit_action(&conflict, None),
            CommitAction::ResolveConflictsFirst
        );
        let unstaged = status(vec![change("b", ChangeKind::Modified, false)]);
        assert_eq!(commit_action(&unstaged, None), CommitAction::NothingStaged);
        let staged = status(vec![
            change("b", ChangeKind::Modified, true),
            change("c", ChangeKind::Added, true),
            change("d", ChangeKind::Modified, false),
        ]);
        assert_eq!(
            commit_action(&staged, Some((1, 1))),
            CommitAction::Commit { staged: 2 }
        );
    }

    #[test]
    fn a_clean_branch_publishes_or_syncs() {
        let tracked = |counts| {
            let mut clean = status(vec![]);
            clean.head = Head::Branch {
                name: "main".into(),
                upstream: Some("origin/main".into()),
            };
            commit_action(&clean, counts)
        };
        assert_eq!(commit_action(&status(vec![]), None), CommitAction::Publish);
        assert_eq!(
            tracked(Some((2, 1))),
            CommitAction::Sync {
                behind: 2,
                ahead: 1
            }
        );
        assert_eq!(tracked(Some((0, 0))), CommitAction::NothingStaged);
        assert_eq!(tracked(None), CommitAction::NothingStaged);
        // A change, even unstaged, keeps the Commit button.
        let unstaged = status(vec![change("b", ChangeKind::Modified, false)]);
        assert_eq!(
            commit_action(&unstaged, Some((0, 1))),
            CommitAction::NothingStaged
        );
        let mut detached = status(vec![]);
        detached.head = Head::Detached {
            short_id: "abc1234".into(),
        };
        assert_eq!(commit_action(&detached, None), CommitAction::NothingStaged);
    }

    #[test]
    fn status_letters() {
        let letters: String = [
            ChangeKind::Added,
            ChangeKind::Modified,
            ChangeKind::Deleted,
            ChangeKind::Renamed,
            ChangeKind::Untracked,
            ChangeKind::Conflicted,
        ]
        .into_iter()
        .map(status_letter)
        .collect();
        assert_eq!(letters, "AMDRU!");
    }

    fn headers(rows: &[Row]) -> Vec<(Group, usize)> {
        rows.iter()
            .filter_map(|r| match r {
                Row::GroupHeader { group, count } => Some((*group, *count)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn merge_and_staged_headers_only_when_they_hold_files() {
        let rows = rows(
            &[change("a.rs", ChangeKind::Modified, false)],
            ChangeView::List,
        );
        assert_eq!(headers(&rows), vec![(Group::Unstaged, 1)]);
        let empty = super::rows(&[], ChangeView::Tree);
        assert_eq!(headers(&empty), vec![(Group::Unstaged, 0)]);
        let all = super::rows(
            &[
                change("m.rs", ChangeKind::Conflicted, false),
                change("s.rs", ChangeKind::Added, true),
            ],
            ChangeView::List,
        );
        assert_eq!(
            headers(&all),
            vec![(Group::Merge, 1), (Group::Staged, 1), (Group::Unstaged, 0)]
        );
    }

    #[test]
    fn list_view_is_flat_in_path_order_with_directory_hints() {
        let rows = rows(
            &[
                change("src/routes/orders.rs", ChangeKind::Modified, false),
                change("Cargo.lock", ChangeKind::Modified, false),
                change("src/models.rs", ChangeKind::Modified, false),
            ],
            ChangeView::List,
        );
        let files: Vec<(String, u8, Option<String>)> = rows
            .iter()
            .filter_map(|r| match r {
                Row::File {
                    change,
                    depth,
                    hint,
                    ..
                } => Some((
                    change.path.to_string_lossy().into_owned(),
                    *depth,
                    hint.clone(),
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            files,
            vec![
                ("Cargo.lock".into(), 0, None),
                ("src/models.rs".into(), 0, Some("src".into())),
                (
                    "src/routes/orders.rs".into(),
                    0,
                    Some("src / routes".into())
                ),
            ]
        );
        assert!(!rows.iter().any(|r| matches!(r, Row::Dir { .. })));
    }

    #[test]
    fn tree_view_nests_folders_before_files_and_joins_chains() {
        let rows = rows(
            &[
                change("src/routes/mod.rs", ChangeKind::Modified, false),
                change("tests/refund.rs", ChangeKind::Untracked, false),
                change("src/routes/payments.rs", ChangeKind::Added, false),
                change("Cargo.lock", ChangeKind::Modified, false),
            ],
            ChangeView::Tree,
        );
        let shape: Vec<String> = rows
            .iter()
            .map(|r| match r {
                Row::GroupHeader { group, count } => format!("{}:{count}", group.title()),
                Row::Dir { label, depth, .. } => format!("dir {label} @{depth}"),
                Row::File { change, depth, .. } => {
                    format!("{} @{depth}", change.path.to_string_lossy())
                }
            })
            .collect();
        assert_eq!(
            shape,
            vec![
                "Changes:4",
                "dir src / routes @0",
                "src/routes/mod.rs @1",
                "src/routes/payments.rs @1",
                "dir tests @0",
                "tests/refund.rs @1",
                "Cargo.lock @0",
            ]
        );
    }

    #[test]
    fn a_file_in_two_groups_gets_a_row_in_each() {
        let rows = rows(
            &[
                change("a.rs", ChangeKind::Modified, true),
                change("a.rs", ChangeKind::Modified, false),
            ],
            ChangeView::List,
        );
        assert_eq!(
            headers(&rows),
            vec![(Group::Staged, 1), (Group::Unstaged, 1)]
        );
    }
}
