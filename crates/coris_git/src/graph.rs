//! The walk over history for the graph: ids collected once, rows read page
//! by page and given their lanes in order (research R1, R2, R4).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use git2::{Oid, Sort};

use crate::lanes::LaneState;
use crate::status::git_error;
use crate::{AuthorKind, CommitId, CommitInfo, GitError, GraphRow, RefLabel, RefLabelKind};

/// Reads history page by page.
pub struct GraphWalker {
    root: PathBuf,
    ids: Vec<Oid>,
    next: usize,
    lanes: LaneState,
    labels: HashMap<Oid, Vec<RefLabel>>,
    head: Option<Oid>,
    email: Option<String>,
}

impl std::fmt::Debug for GraphWalker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphWalker")
            .field("root", &self.root)
            .field("shown", &self.next)
            .field("total", &self.ids.len())
            .finish()
    }
}

impl GraphWalker {
    pub(crate) fn open(
        repo: &git2::Repository,
        root: &Path,
        filter: Option<&str>,
        remotes: bool,
    ) -> Result<Self, GitError> {
        let head = repo
            .head()
            .ok()
            .and_then(|h| h.peel_to_commit().ok())
            .map(|c| c.id());

        // Every branch, remote branch and tag, as a label on its commit.
        let mut labels: HashMap<Oid, Vec<RefLabel>> = HashMap::new();
        let mut tips: Vec<Oid> = Vec::new();
        if let Some(head) = head {
            labels.entry(head).or_default().push(RefLabel {
                name: "HEAD".into(),
                kind: RefLabelKind::Head,
            });
        }
        for reference in repo.references().map_err(git_error)?.flatten() {
            let Ok(name) = reference.name() else {
                continue;
            };
            let (short, kind) = if let Some(rest) = name.strip_prefix("refs/heads/") {
                (rest, RefLabelKind::Branch)
            } else if let Some(rest) = name.strip_prefix("refs/remotes/") {
                if !remotes || rest.ends_with("/HEAD") {
                    continue;
                }
                (rest, RefLabelKind::Remote)
            } else if let Some(rest) = name.strip_prefix("refs/tags/") {
                (rest, RefLabelKind::Tag)
            } else {
                continue;
            };
            let Ok(commit) = reference.peel_to_commit() else {
                continue;
            };
            tips.push(commit.id());
            labels.entry(commit.id()).or_default().push(RefLabel {
                name: short.to_owned(),
                kind,
            });
        }
        let rank = |k: RefLabelKind| match k {
            RefLabelKind::Head => 0,
            RefLabelKind::Branch => 1,
            RefLabelKind::Remote => 2,
            RefLabelKind::Tag => 3,
        };
        for list in labels.values_mut() {
            list.sort_by(|a, b| (rank(a.kind), &a.name).cmp(&(rank(b.kind), &b.name)));
        }

        let mut walk = repo.revwalk().map_err(git_error)?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)
            .map_err(git_error)?;
        match filter {
            Some(name) => {
                let found = repo
                    .find_branch(name, git2::BranchType::Local)
                    .or_else(|_| repo.find_branch(name, git2::BranchType::Remote))
                    .map_err(git_error)?;
                let tip = found.get().peel_to_commit().map_err(git_error)?;
                walk.push(tip.id()).map_err(git_error)?;
            }
            None => {
                if let Some(head) = head {
                    walk.push(head).map_err(git_error)?;
                }
                for tip in &tips {
                    walk.push(*tip).map_err(git_error)?;
                }
            }
        }
        let ids = walk.collect::<Result<Vec<_>, _>>().map_err(git_error)?;
        let email = repo
            .config()
            .ok()
            .and_then(|c| c.get_string("user.email").ok());
        Ok(Self {
            root: root.to_path_buf(),
            ids,
            next: 0,
            lanes: LaneState::new(),
            labels,
            head,
            email,
        })
    }

    /// Rows read so far.
    pub fn shown(&self) -> usize {
        self.next
    }

    /// Commits the walk reaches.
    pub fn total(&self) -> usize {
        self.ids.len()
    }

    pub fn done(&self) -> bool {
        self.next >= self.ids.len()
    }

    /// The next `limit` rows; empty once the walk is done.
    pub fn next_page(&mut self, limit: usize) -> Result<Vec<GraphRow>, GitError> {
        let end = (self.next + limit).min(self.ids.len());
        if self.next >= end {
            return Ok(Vec::new());
        }
        let repo = git2::Repository::open(&self.root).map_err(git_error)?;
        let mut rows = Vec::with_capacity(end - self.next);
        for &oid in &self.ids[self.next..end] {
            let commit = repo.find_commit(oid).map_err(git_error)?;
            let id = CommitId(oid.to_string());
            let parents: Vec<CommitId> = commit
                .parent_ids()
                .map(|p| CommitId(p.to_string()))
                .collect();
            let author = commit.author();
            let committer = commit.committer();
            let message = commit.message().unwrap_or_default();
            let body = message
                .split_once('\n')
                .map_or("", |(_, rest)| rest)
                .trim()
                .to_owned();
            let author_kind = match (author.email().ok(), self.email.as_deref()) {
                (Some(a), Some(me)) if a.eq_ignore_ascii_case(me) => AuthorKind::You,
                _ => AuthorKind::Other,
            };
            let lane = self.lanes.push(&id, &parents, Some(oid) == self.head);
            rows.push(GraphRow {
                commit: CommitInfo {
                    short_id: id.0.chars().take(7).collect(),
                    id,
                    parents,
                    summary: commit
                        .summary()
                        .ok()
                        .flatten()
                        .unwrap_or_default()
                        .to_owned(),
                    author: author.name().unwrap_or_default().to_owned(),
                    author_email: author.email().unwrap_or_default().to_owned(),
                    author_kind,
                    committer: committer.name().unwrap_or_default().to_owned(),
                    committer_email: committer.email().unwrap_or_default().to_owned(),
                    time: author.when().seconds(),
                    offset_minutes: author.when().offset_minutes(),
                    body,
                },
                refs: self.labels.get(&oid).cloned().unwrap_or_default(),
                lane: lane.lane,
                color: lane.color,
                segments: lane.segments,
            });
        }
        self.next = end;
        Ok(rows)
    }
}
