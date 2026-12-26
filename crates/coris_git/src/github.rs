//! The pull request of a branch on GitHub (`074`), read through `gh`,
//! GitHub's own command line tool, with the login the user gave it.
//!
//! `gh` runs in [`Gh`] and nowhere else. GitHub's JSON is read in `query`
//! and does not leave this module (constitution V). What a read means, when
//! the next one is due and where a log ends are plain functions.

mod gh;
mod log;
pub mod merge;
mod query;
mod schedule;

use std::path::Path;

pub use gh::{Gh, Trouble};
pub use log::Log;
pub use query::{Found, Reply, Thread, Threads};
pub use schedule::Schedule;

/// Where the branch of a working copy is on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Place {
    pub host: String,
    /// `owner/name` of the repository the branch is pushed to.
    pub repo: String,
    /// The branch's name there.
    pub branch: String,
    /// The local commit.
    pub tip: String,
    /// The commit the remote-tracking branch is at; `None` once it is gone.
    pub pushed: Option<String>,
}

impl Place {
    /// The same branch on GitHub, whatever its commits.
    pub fn same_branch(&self, other: &Place) -> bool {
        self.host == other.host && self.repo == other.repo && self.branch == other.branch
    }
}

/// Where the branch checked out in `root` is on GitHub, read from git
/// alone. `None` for a detached HEAD, a branch that was never pushed and a
/// remote that is not on GitHub.
pub fn place(root: &Path) -> Option<Place> {
    let repo = git2::Repository::discover(root).ok()?;
    let head = repo.head().ok().filter(git2::Reference::is_branch)?;
    let name = head.shorthand().ok()?.to_owned();
    let tip = head.target()?.to_string();
    let config = repo.config().and_then(|mut c| c.snapshot()).ok()?;
    let set = |key: &str| config.get_string(key).ok();
    let remotes: Vec<String> = [
        set(&format!("branch.{name}.pushRemote")),
        set("remote.pushDefault"),
        set(&format!("branch.{name}.remote")),
        Some("origin".to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let ref_at = |remote: &str, branch: &str| {
        repo.refname_to_id(&format!("refs/remotes/{remote}/{branch}"))
            .ok()
            .map(|id| id.to_string())
    };
    // Its own name on a remote first: a branch made from `origin/main` has
    // that as its upstream without being it.
    let own = remotes
        .iter()
        .find_map(|r| Some((r.clone(), name.clone(), Some(ref_at(r, &name)?))));
    let (remote, branch, pushed) = own.or_else(|| {
        let remote = set(&format!("branch.{name}.remote"))?;
        let merge = set(&format!("branch.{name}.merge"))?;
        let branch = merge.strip_prefix("refs/heads/")?.to_owned();
        let default = repo
            .find_reference(&format!("refs/remotes/{remote}/HEAD"))
            .ok()
            .and_then(|r| r.symbolic_target().ok().flatten().map(str::to_owned))
            .is_some_and(|t| t == format!("refs/remotes/{remote}/{branch}"));
        if branch != name && (default || ["main", "master"].contains(&branch.as_str())) {
            return None;
        }
        let pushed = ref_at(&remote, &branch);
        Some((remote, branch, pushed))
    })?;
    let remote = repo.find_remote(&remote).ok()?;
    let push = remote.pushurl().ok().flatten().map(str::to_owned);
    let url = push.or_else(|| remote.url().ok().map(str::to_owned))?;
    let (host, repo) = crate::remote::on_github(&url)?;
    Some(Place {
        host,
        repo,
        branch,
        tip,
        pushed,
    })
}

/// The remote of `root` that holds the base of `pr`, if there is one.
pub fn base_remote(root: &Path, pr: &PullRequest) -> Option<String> {
    let repo = git2::Repository::discover(root).ok()?;
    let remotes = crate::remote::remotes(&repo).ok()?;
    let of_base = |url: &str| {
        crate::remote::on_github(url)
            .is_some_and(|(host, repo)| host == pr.host && repo.eq_ignore_ascii_case(&pr.repo))
    };
    let mut remotes = remotes.into_iter();
    remotes.find(|r| of_base(&r.fetch_url)).map(|r| r.name)
}

/// Whether a pull request that is over is that of the branch at `tip`, and
/// not of an older branch of the same name. One whose last commit is not in
/// the repository gets the benefit of the doubt.
pub fn is_of_branch(root: &Path, tip: &str, pr: &PullRequest) -> bool {
    if matches!(pr.state, PrState::Open | PrState::Draft) {
        return true;
    }
    let Ok(repo) = git2::Repository::discover(root) else {
        return true;
    };
    let id = |text: &str| {
        let id = git2::Oid::from_str(text).ok()?;
        repo.find_commit(id).ok().map(|c| c.id())
    };
    let (Some(ours), Some(theirs)) = (id(tip), id(&pr.head.commit)) else {
        return true;
    };
    ours == theirs
        || repo.graph_descendant_of(ours, theirs).unwrap_or(true)
        || repo.graph_descendant_of(theirs, ours).unwrap_or(true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrState {
    Open,
    Draft,
    Merged,
    Closed,
}

/// Where the commits of a pull request come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub repo: String,
    pub branch: String,
    pub commit: String,
}

/// A pull request as it was read last. Times are Unix milliseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    /// GitHub's own, only for requests.
    pub id: String,
    pub host: String,
    /// The repository it goes to.
    pub repo: String,
    pub number: u64,
    pub url: String,
    pub title: String,
    pub state: PrState,
    pub head: Head,
    pub base: String,
    pub additions: u64,
    pub deletions: u64,
    pub files: u64,
    pub opened_at: u64,
    pub ended_at: Option<u64>,
    pub merged_by: Option<String>,
    /// Failed ones first, then running, waiting, passed and skipped ones.
    pub checks: Vec<Check>,
    pub review: Review,
    pub merge: Merging,
    pub read_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CheckState {
    Failed,
    Running,
    Waiting,
    Passed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub workflow: Option<String>,
    pub state: CheckState,
    /// Someone or something stopped it: it did not fail by itself.
    pub cancelled: bool,
    /// The base branch asks for it.
    pub required: bool,
    pub started_at: Option<u64>,
    pub ended_at: Option<u64>,
    pub url: Option<String>,
    /// Where its log is, for GitHub Actions only.
    pub log: Option<Job>,
    /// What the service says about it.
    pub summary: Option<String>,
}

/// A job of GitHub Actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub repo: String,
    pub id: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Decision {
    #[default]
    None,
    Required,
    ChangesRequested,
    Approved,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Review {
    pub decision: Decision,
    /// Who approved or requested changes, each once.
    pub reviewers: usize,
    pub approvals: usize,
    /// When changes were last requested.
    pub changes_at: Option<u64>,
    pub open_threads: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    Squash,
    Merge,
    Rebase,
}

impl Method {
    pub fn label(self) -> &'static str {
        match self {
            Method::Squash => "Squash",
            Method::Merge => "Merge commit",
            Method::Rebase => "Rebase",
        }
    }
}

/// GitHub's auto-merge while it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoMerge {
    pub by: Option<String>,
    pub by_you: bool,
    pub method: Method,
}

/// One thing GitHub waits for before it merges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wait {
    Check(String, CheckState),
    Approvals(u64),
    Changes,
    Conversations(usize),
    Conflict,
    Behind,
    /// None of the others explains it.
    Rules,
}

/// Why "Merge when ready" is not possible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Impossible {
    Draft,
    NoAccess,
    OffInRepository,
    Other,
}

/// How "Merge when ready" went off last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnedOff {
    pub at: u64,
    /// The person, when a person did it.
    pub by: Option<String>,
    pub by_you: bool,
    /// GitHub's own reason, when no person did.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Merging {
    /// Nothing is left to wait for.
    pub ready: bool,
    /// GitHub is still working it out.
    pub unknown: bool,
    pub conflict: bool,
    pub on: Option<AutoMerge>,
    pub waits: Vec<Wait>,
    /// The methods the repository and the base allow.
    pub methods: Vec<Method>,
    /// The one to choose first.
    pub method: Option<Method>,
    /// The base has a merge queue.
    pub queue: bool,
    /// It is in it.
    pub queued: bool,
    pub blocked: Option<Impossible>,
    pub turned_off: Option<TurnedOff>,
}

/// The one thing about an open pull request that matters most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Failed,
    Conflict,
    Changes,
    Running,
    Passed,
}

impl PullRequest {
    pub fn is_open(&self) -> bool {
        matches!(self.state, PrState::Open | PrState::Draft)
    }

    pub fn count(&self, state: CheckState) -> usize {
        self.checks.iter().filter(|c| c.state == state).count()
    }

    pub fn failed(&self) -> impl Iterator<Item = &Check> {
        self.checks.iter().filter(|c| c.state == CheckState::Failed)
    }

    /// Checks run, or have yet to.
    pub fn running(&self) -> bool {
        self.count(CheckState::Running) + self.count(CheckState::Waiting) > 0
    }

    /// The checks ran, and none runs any more.
    pub fn checks_ended(&self) -> bool {
        !self.checks.is_empty() && !self.running()
    }

    /// The first that applies (US1.1); none for one that is over, and for
    /// one without checks and reviews.
    pub fn mark(&self) -> Option<Mark> {
        if !self.is_open() {
            return None;
        }
        let review = &self.review;
        Some(if self.count(CheckState::Failed) > 0 {
            Mark::Failed
        } else if self.merge.conflict {
            Mark::Conflict
        } else if review.decision == Decision::ChangesRequested || review.open_threads > 0 {
            Mark::Changes
        } else if self.running() {
            Mark::Running
        } else if self.count(CheckState::Passed) > 0 || review.decision == Decision::Approved {
            Mark::Passed
        } else {
            return None;
        })
    }
}
