//! The walk over history for the graph: ids collected once, rows read page
//! by page and given their lanes in order (research R1, R2, R4).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use git2::{Oid, Sort};

use crate::lanes::LaneState;
use crate::status::git_error;
use crate::{
    AuthorKind, CommitId, CommitInfo, GitError, GraphOptions, GraphRow, RefLabel, RefLabelKind,
    StashMark,
};

/// Reads history page by page.
pub struct GraphWalker {
    root: PathBuf,
    ids: Vec<Oid>,
    next: usize,
    lanes: LaneState,
    labels: HashMap<Oid, Vec<RefLabel>>,
    /// Stash rows: their mark and their base.
    stashes: HashMap<Oid, (StashMark, Oid)>,
    head: Option<Oid>,
    email: Option<String>,
    first_parent: bool,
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
        repo: &mut git2::Repository,
        root: &Path,
        options: &GraphOptions,
    ) -> Result<Self, GitError> {
        let filter = &options.filter;
        let remotes = options.remotes;
        // Stashes, newest first: (oid, mark, base).
        let mut stashed: Vec<(usize, Oid)> = Vec::new();
        if options.stashes {
            repo.stash_foreach(|index, _, oid| {
                stashed.push((index, *oid));
                true
            })
            .map_err(git_error)?;
        }
        let stashed: Vec<(Oid, StashMark, Oid)> = stashed
            .into_iter()
            .filter_map(|(index, oid)| {
                let commit = repo.find_commit(oid).ok()?;
                let base = commit.parent_id(0).ok()?;
                let mark = StashMark {
                    name: format!("stash@{{{index}}}"),
                    untracked: commit.parent_count() >= 3,
                };
                Some((oid, mark, base))
            })
            .collect();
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
                if !options.tags {
                    // Still a tip, so the rows do not change with the switch.
                    if let Ok(commit) = reference.peel_to_commit() {
                        tips.push(commit.id());
                    }
                    continue;
                }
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
        if options.first_parent {
            walk.simplify_first_parent().map_err(git_error)?;
        }
        if filter.is_empty() {
            if let Some(head) = head {
                walk.push(head).map_err(git_error)?;
            }
            for tip in &tips {
                walk.push(*tip).map_err(git_error)?;
            }
            // A stash made on a commit no branch reaches still shows.
            for (_, _, base) in &stashed {
                walk.push(*base).map_err(git_error)?;
            }
            if options.reflog
                && let Ok(reflog) = repo.reflog("HEAD")
            {
                for entry in reflog.iter() {
                    let oid = entry.id_new();
                    if !oid.is_zero() && repo.find_commit(oid).is_ok() {
                        walk.push(oid).map_err(git_error)?;
                    }
                }
            }
        } else {
            for name in filter {
                let tip = match repo
                    .find_branch(name, git2::BranchType::Local)
                    .or_else(|_| repo.find_branch(name, git2::BranchType::Remote))
                {
                    Ok(found) => found.get().peel_to_commit().map_err(git_error)?.id(),
                    Err(e) if name == "HEAD" => head.ok_or_else(|| git_error(e))?,
                    Err(e) => return Err(git_error(e)),
                };
                walk.push(tip).map_err(git_error)?;
            }
        }
        let walked = walk.collect::<Result<Vec<_>, _>>().map_err(git_error)?;
        // Each stash goes directly above its base, in stash order; a stash
        // whose base is not walked is left out (research R2).
        let mut above: HashMap<Oid, Vec<Oid>> = HashMap::new();
        let mut stashes = HashMap::new();
        for (oid, mark, base) in stashed {
            above.entry(base).or_default().push(oid);
            stashes.insert(oid, (mark, base));
        }
        let mut ids = Vec::with_capacity(walked.len() + stashes.len());
        for oid in walked {
            if let Some(list) = above.remove(&oid) {
                ids.extend(list);
            }
            ids.push(oid);
        }
        for list in above.into_values() {
            for oid in list {
                stashes.remove(&oid);
            }
        }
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
            stashes,
            head,
            email,
            first_parent: options.first_parent,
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

    /// The row index `id` has, or will have, in this walk.
    pub fn position(&self, id: &CommitId) -> Option<usize> {
        let oid = Oid::from_str(&id.0).ok()?;
        self.ids.iter().position(|o| *o == oid)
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
            let stash = self.stashes.get(&oid).cloned();
            let parents: Vec<CommitId> = match &stash {
                Some((_, base)) => vec![CommitId(base.to_string())],
                None => commit
                    .parent_ids()
                    .take(if self.first_parent { 1 } else { usize::MAX })
                    .map(|p| CommitId(p.to_string()))
                    .collect(),
            };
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
            let lane = match &stash {
                Some((_, base)) => {
                    self.lanes
                        .push_stash(&id, &parents[0], Some(*base) == self.head)
                }
                None => self.lanes.push(&id, &parents, Some(oid) == self.head),
            };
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
                refs: match stash {
                    Some(_) => Vec::new(),
                    None => self.labels.get(&oid).cloned().unwrap_or_default(),
                },
                lane: lane.lane,
                color: lane.color,
                segments: lane.segments,
                stash: stash.map(|(mark, _)| mark),
            });
        }
        self.next = end;
        Ok(rows)
    }
}
