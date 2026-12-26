//! How the pull requests of the sessions' branches stand on GitHub (`074`):
//! one reader for all windows. What is read, and when, is decided in
//! [`coris_git::github`]; the parts beside this file draw it.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use coris_agent::{CommandLookup, SessionId};
use coris_git::github::merge::{Change, Refused, UnderWay};
use coris_git::github::{
    self, Check, Found, Gh, Log, Place, PrState, PullRequest, Schedule, Trouble,
};
use coris_settings::Scope;
use gpui_kit::{App, Global, Task};

use crate::windows::Windows;

pub(crate) mod bars;
pub(crate) mod chip;
mod comments;
pub(crate) mod fixing;
pub(crate) mod merge_dialogs;
mod news;
pub(crate) mod popover;
mod switches;

/// How often Coris looks whether something is due.
const TICK: Duration = Duration::from_secs(5);
/// How often it looks where the branches are, from git alone.
const REFS: u64 = 15_000;
const REFS_QUIET: u64 = 5 * 60_000;
/// After so long a window that comes to the front looks for a pull request
/// that was not there.
const LOOK_AGAIN: u64 = 60_000;

/// A branch on GitHub: host, repository and name.
type Key = (String, String, String);

fn key(place: &Place) -> Key {
    let place = place.clone();
    (place.host, place.repo, place.branch)
}

#[derive(Default)]
struct Branch {
    /// The working copies it is checked out in.
    roots: BTreeSet<PathBuf>,
    find: Schedule,
    read: Schedule,
    found: Option<Found>,
    pr: Option<Rc<PullRequest>>,
    /// The commits its merge did not take, where that is known.
    left: Option<usize>,
    /// Why the last read brought nothing.
    trouble: Option<Trouble>,
    /// When it was looked for last.
    looked: u64,
    /// The step in which it moved last.
    moved: u64,
    /// The user waits for "Check now".
    asked: bool,
    /// It was read since Coris started.
    seen: bool,
    /// The step of the last read that brought something.
    read_step: u64,
    /// What the user asked GitHub for, until a read shows what came of it.
    change: Option<Asked>,
    /// What GitHub did not do, and why.
    refused: Option<(UnderWay, String)>,
}

/// A change that was sent, once (FR-019).
struct Asked {
    what: UnderWay,
    /// The step in which the request ended: a later read tells.
    ended: Option<u64>,
    /// No answer came.
    lost: Option<Trouble>,
}

impl Branch {
    /// The read of `step` brought `pr`: whether it shows what was asked for.
    fn settle(&mut self, step: u64, pr: Option<&PullRequest>) {
        let shows = |what| match (what, pr) {
            (_, None) => true,
            (UnderWay::TurningOn, Some(pr)) => pr.merge.on.is_some() || !pr.is_open(),
            (UnderWay::TurningOff, Some(pr)) => pr.merge.on.is_none(),
            (UnderWay::Merging, Some(pr)) => pr.merge.queued || !pr.is_open(),
        };
        let ended = |c: &Asked| c.ended.is_some_and(|at| step > at);
        if let Some(asked) = self.change.take_if(|c| ended(c)) {
            let lost = asked.lost.filter(|_| !shows(asked.what));
            self.refused = lost.map(|why| (asked.what, words(&why)));
        }
        let other = self.pr.as_ref().map(|p| &p.id) != pr.map(|p| &p.id);
        self.refused.take_if(|(what, _)| other || shows(*what));
        self.read_step = step;
    }

    fn move_at(&mut self, step: u64) {
        self.find.moved();
        self.read.moved();
        self.moved = step;
    }

    /// Something of it is expected to change soon.
    fn running(&self) -> bool {
        self.pr
            .as_ref()
            .is_some_and(|pr| pr.is_open() && (pr.running() || pr.merge.on.is_some()))
    }
}

pub(crate) struct GitHub {
    /// Where `gh` runs: a folder of Coris's own.
    dir: PathBuf,
    started: Instant,
    /// Where each session's branch is.
    places: BTreeMap<PathBuf, Option<Place>>,
    places_at: Option<u64>,
    placing: bool,
    branches: BTreeMap<Key, Branch>,
    /// Hosts that are being read: one request at a time.
    busy: BTreeSet<String>,
    /// Counts reads and moves, to tell which came first.
    step: u64,
    gh: Option<(PathBuf, Env, Arc<Gh>)>,
    /// The user closed the hint for good.
    hint_closed: bool,
    /// The step in which it was looked where the branches are.
    placed: u64,
    /// The session that fixes a pull request's checks, by its id.
    fixing: BTreeMap<String, SessionId>,
    /// The dialog that asks about a merge, by the pull request's id.
    asking: BTreeMap<String, merge_dialogs::Asking>,
}

type Env = Vec<(OsString, OsString)>;

impl Global for GitHub {}

/// What the views show of a session's branch.
#[derive(Clone)]
pub(crate) struct Shown {
    pub pr: Option<Rc<PullRequest>>,
    /// The commits a merge did not take, where that is known.
    pub left: Option<usize>,
    pub trouble: Option<Trouble>,
    /// "Check now" was pressed and has not ended.
    pub checking: bool,
    pub under_way: Option<UnderWay>,
    /// What GitHub did not do, and why.
    pub refused: Option<(UnderWay, String)>,
}

/// One branch of a request, and what the request brought for it.
struct Job {
    key: Key,
    place: Place,
    root: PathBuf,
    find: bool,
    found: Option<Found>,
    pr: Option<PullRequest>,
    left: Option<usize>,
}

/// Starts the reader. Nothing is read before it, so not in tests.
pub(crate) fn start(dir: PathBuf, hint_closed: bool, cx: &mut App) {
    cx.set_global(GitHub {
        dir,
        started: cx.background_executor().now(),
        places: BTreeMap::new(),
        places_at: None,
        placing: false,
        branches: BTreeMap::new(),
        busy: BTreeSet::new(),
        step: 0,
        gh: None,
        hint_closed,
        placed: 0,
        fixing: BTreeMap::new(),
        asking: BTreeMap::new(),
    });
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(TICK).await;
            cx.update(tick);
        }
    })
    .detach();
}

/// What was read for the branch checked out in `root`; none while its
/// branch is not on GitHub or the status is switched off.
pub(crate) fn shown(root: &Path, cx: &App) -> Option<Shown> {
    let (_, branch) = cx.try_global::<GitHub>()?.at(root)?;
    Some(Shown {
        pr: branch.pr.clone(),
        left: branch.left,
        trouble: branch.trouble.clone(),
        checking: branch.asked,
        under_way: branch.change.as_ref().map(|c| c.what),
        refused: branch.refused.clone(),
    })
}

/// "Check now".
pub(crate) fn check_now(root: &Path, cx: &mut App) {
    read_again(root, |branch| branch.asked = true, cx);
}

/// Reads the branch at `root` at once, after `change`. A read that began
/// later has a higher step than the one this gives.
fn read_again(root: &Path, change: impl FnOnce(&mut Branch), cx: &mut App) -> Option<u64> {
    let github = github(cx)?;
    github.step += 1;
    let step = github.step;
    let branch = github.at_mut(root)?;
    change(branch);
    branch.move_at(step);
    cx.refresh_windows();
    read_due(cx);
    Some(step)
}

/// What `trouble` was, in a few words.
fn words(trouble: &Trouble) -> String {
    match trouble {
        Trouble::Failed(line) => line.clone(),
        _ => popover::trouble_words(trouble, None).0,
    }
}

/// Sends the change the user pressed for, once. What it brought is for the
/// next read to say.
pub(crate) fn change(root: &Path, change: Change, cx: &mut App) {
    let what = change.under_way();
    let gh = gh(cx);
    let Some(branch) = github(cx).and_then(|g| g.at_mut(root)) else {
        return;
    };
    if branch.change.is_some() {
        return;
    }
    branch.refused = None;
    if gh.is_some() {
        branch.change = Some(Asked {
            what,
            ended: None,
            lost: None,
        });
    } else {
        branch.refused = Some((what, words(&Trouble::NoGh)));
    }
    cx.refresh_windows();
    let Some(gh) = gh else {
        return;
    };
    let request = cx
        .background_executor()
        .spawn(async move { gh.change(&change) });
    let root = root.to_path_buf();
    cx.spawn(async move |cx| {
        let answer = request.await;
        cx.update(|cx| {
            let ended = github(cx).map_or(0, |g| g.step + 1);
            let settle = |branch: &mut Branch| match answer {
                Err(Refused::No(why)) => {
                    branch.change = None;
                    branch.refused = Some((what, words(&why)));
                }
                Ok(()) | Err(Refused::Lost(_)) => {
                    if let Some(asked) = &mut branch.change {
                        asked.ended = Some(ended);
                        asked.lost = match answer {
                            Err(Refused::Lost(why)) => Some(why),
                            _ => None,
                        };
                    }
                }
            };
            read_again(&root, settle, cx);
        });
    })
    .detach();
}

/// The popover was closed: what did not work was seen.
fn forget_refusal(root: &Path, cx: &mut App) {
    if let Some(branch) = github(cx).and_then(|g| g.at_mut(root)) {
        branch.refused = None;
    }
}

/// The pull request of `root` as GitHub has it now, for a press in a
/// dialog.
fn fresh(root: &Path, cx: &mut App) -> Option<Task<Result<Option<PullRequest>, Trouble>>> {
    let gh = gh(cx)?;
    let (key, branch) = github(cx)?.at(root)?;
    let (host, found) = (key.0, branch.found.clone()?);
    Some(cx.background_executor().spawn(async move {
        let mut read = gh.read(&host, std::slice::from_ref(&found))?;
        Ok(read.pop().flatten())
    }))
}

/// `gh` for a request the user makes, with its host.
pub(crate) fn gh(cx: &mut App) -> Option<Arc<Gh>> {
    let env = Windows::agents(cx).first()?.read(cx).login_env().to_vec();
    let program = CommandLookup::new(&env, PathBuf::new()).find("gh")?;
    let github = github(cx)?;
    if let Some((known, with, gh)) = &github.gh
        && (known, with) == (&program, &env)
    {
        return Some(gh.clone());
    }
    let gh = Arc::new(Gh::new(program.clone(), &env, github.dir.clone()));
    github.gh = Some((program, env, gh.clone()));
    Some(gh)
}

/// A window came to the front: the user may have signed in, or opened a
/// pull request in the browser.
pub(crate) fn activated(cx: &mut App) {
    let now = now(cx);
    let Some(github) = github(cx) else {
        return;
    };
    github.step += 1;
    github.places_at = None;
    for branch in github.branches.values_mut() {
        let signed_out = matches!(branch.trouble, Some(Trouble::NotSignedIn { .. }));
        let none = branch.trouble.is_none() && branch.pr.is_none();
        if signed_out || none && now >= branch.looked + LOOK_AGAIN {
            branch.move_at(github.step);
        }
    }
    tick(cx);
}

fn github(cx: &mut App) -> Option<&mut GitHub> {
    cx.has_global::<GitHub>().then(|| cx.global_mut::<GitHub>())
}

/// Milliseconds since the reader started, by the clock of the timers.
fn now(cx: &App) -> u64 {
    let started = cx.try_global::<GitHub>().map(|g| g.started);
    started.map_or(0, |started| {
        let since = cx.background_executor().now().duration_since(started);
        since.as_millis() as u64
    })
}

/// The working copies that are looked at (FR-004), and whether an agent
/// works in one of them.
fn wanted(cx: &App) -> (BTreeSet<PathBuf>, bool) {
    let (mut roots, mut works) = (BTreeSet::new(), false);
    for (_, shell) in Windows::shells(cx) {
        let shell = shell.read(cx);
        if !shell
            .settings
            .resolve_at(Scope::User)
            .git
            .pull_request
            .status
        {
            continue;
        }
        let trusted: Vec<&PathBuf> = shell
            .workspace
            .projects
            .iter()
            .map(|p| &p.root)
            .filter(|root| shell.is_trusted_folder(root))
            .collect();
        for view in shell.agents.read(cx).sessions() {
            let info = &view.info;
            if trusted.contains(&&info.folder) && !info.done && !info.closed && !info.read_only {
                roots.insert(info.workdir.dir().to_path_buf());
                works |= info.state.is_live_turn();
            }
        }
    }
    (roots, works)
}

fn tick(cx: &mut App) {
    let now = now(cx);
    let (roots, works) = wanted(cx);
    let watched = works || cx.active_window().is_some();
    fixing::look(cx);
    // "Updated 20 s ago" of an open popover goes on.
    let open =
        |shell: &gpui_kit::Entity<crate::Shell>| shell.read(cx).agents.read(cx).pull.is_some();
    if Windows::shells(cx).iter().any(|(_, shell)| open(shell)) {
        cx.refresh_windows();
    }
    let Some(github) = github(cx) else {
        return;
    };
    let before = github.places.len();
    github.places.retain(|root, _| roots.contains(root));
    if github.places.len() != before {
        github.sort_branches();
        cx.refresh_windows();
    }
    let Some(github) = self::github(cx).filter(|_| !roots.is_empty()) else {
        return;
    };
    let every = if watched { REFS } else { REFS_QUIET };
    let due = github.places_at.is_none_or(|at| now >= at + every)
        || roots.iter().any(|r| !github.places.contains_key(r));
    if !due || github.placing {
        return read_due(cx);
    }
    github.placing = true;
    github.places_at = Some(now);
    let look = cx.background_executor().spawn(async move {
        let place = |root: PathBuf| {
            let place = github::place(&root);
            (root, place)
        };
        roots.into_iter().map(place).collect::<Vec<_>>()
    });
    cx.spawn(async move |cx| {
        let places = look.await;
        cx.update(|cx| {
            if let Some(github) = self::github(cx) {
                github.placed(places);
                cx.refresh_windows();
                read_due(cx);
            }
        });
    })
    .detach();
}

impl GitHub {
    fn at(&self, root: &Path) -> Option<(Key, &Branch)> {
        let key = key(self.places.get(root)?.as_ref()?);
        let branch = self.branches.get(&key)?;
        Some((key, branch))
    }

    fn at_mut(&mut self, root: &Path) -> Option<&mut Branch> {
        let key = key(self.places.get(root)?.as_ref()?);
        self.branches.get_mut(&key)
    }

    /// Where the branches are now. One that was pushed is read at once.
    fn placed(&mut self, places: Vec<(PathBuf, Option<Place>)>) {
        self.placing = false;
        self.step += 1;
        self.placed = self.step;
        for (root, place) in places {
            let before = self.places.insert(root, place.clone()).flatten();
            if let (Some(before), Some(now)) = (before, place)
                && before.same_branch(&now)
                && let Some(branch) = self.branches.get_mut(&key(&now))
                // After a merge a commit that is only here counts too.
                && (before.pushed != now.pushed || before.tip != now.tip && branch.left.is_some())
            {
                branch.move_at(self.step);
            }
        }
        self.sort_branches();
    }

    /// The branches of the places, each with its working copies.
    fn sort_branches(&mut self) {
        for branch in self.branches.values_mut() {
            branch.roots.clear();
        }
        for (root, place) in &self.places {
            if let Some(place) = place {
                let branch = self.branches.entry(key(place)).or_default();
                branch.roots.insert(root.clone());
            }
        }
        self.branches.retain(|_, b| !b.roots.is_empty());
    }

    /// What is due at `now`, by host.
    fn due(&self, now: u64, in_use: bool) -> BTreeMap<String, Vec<Job>> {
        let mut hosts: BTreeMap<String, Vec<Job>> = BTreeMap::new();
        for (key, branch) in &self.branches {
            let find = branch.find.due(in_use, false) <= now;
            let read = branch.found.is_some() && branch.read.due(in_use, branch.running()) <= now;
            let root = branch.roots.first();
            if let Some(root) = root.filter(|_| (find || read) && !self.busy.contains(&key.0))
                && let Some(Some(place)) = self.places.get(root)
            {
                hosts.entry(key.0.clone()).or_default().push(Job {
                    key: key.clone(),
                    place: place.clone(),
                    root: root.clone(),
                    find,
                    found: branch.found.clone(),
                    pr: None,
                    left: None,
                });
            }
        }
        hosts
    }
}

/// Starts a request for each host with something due.
fn read_due(cx: &mut App) {
    let (now, in_use) = (now(cx), cx.active_window().is_some());
    let hosts = github(cx).map(|g| g.due(now, in_use)).unwrap_or_default();
    if hosts.is_empty() {
        return;
    }
    let gh = gh(cx);
    let Some(github) = self::github(cx) else {
        return;
    };
    let Some(gh) = gh else {
        // Nothing runs without it, and nothing waits: it may be there soon.
        let mut changed = false;
        for branch in github.branches.values_mut() {
            changed |= branch.trouble != Some(Trouble::NoGh) || branch.asked;
            branch.trouble = Some(Trouble::NoGh);
            branch.asked = false;
        }
        if changed {
            cx.refresh_windows();
        }
        return;
    };
    for (host, jobs) in hosts {
        let Some(github) = self::github(cx) else {
            return;
        };
        github.busy.insert(host.clone());
        github.step += 1;
        let step = github.step;
        let (gh, of) = (gh.clone(), host.clone());
        let keys: Vec<Key> = jobs.iter().map(|j| j.key.clone()).collect();
        let request = cx
            .background_executor()
            .spawn(async move { request(&gh, &of, jobs) });
        cx.spawn(async move |cx| {
            let answer = request.await;
            cx.update(|cx| answered(&host, step, &keys, answer, cx));
        })
        .detach();
    }
}

fn request(gh: &Gh, host: &str, mut jobs: Vec<Job>) -> Result<Vec<Job>, Trouble> {
    let mut of: Vec<&mut Job> = jobs.iter_mut().filter(|j| j.find).collect();
    if !of.is_empty() {
        let places: Vec<Place> = of.iter().map(|j| j.place.clone()).collect();
        for (job, found) in of.iter_mut().zip(gh.find(host, &places)?) {
            job.found = found;
        }
    }
    let mut of: Vec<&mut Job> = jobs.iter_mut().filter(|j| j.found.is_some()).collect();
    if !of.is_empty() {
        let found: Vec<Found> = of.iter().filter_map(|j| j.found.clone()).collect();
        for (job, pr) in of.iter_mut().zip(gh.read(host, &found)?) {
            job.pr = pr.filter(|pr| github::is_of_branch(&job.root, &job.place.tip, pr));
            let merged = job.pr.as_ref().filter(|pr| pr.state == PrState::Merged);
            job.left = merged.and_then(|pr| left_over(&job.root, &job.place.tip, pr));
        }
    }
    Ok(jobs)
}

/// The request of `step` ended.
fn answered(host: &str, step: u64, asked: &[Key], answer: Result<Vec<Job>, Trouble>, cx: &mut App) {
    let now = now(cx);
    let Some(github) = github(cx) else {
        return;
    };
    github.busy.remove(host);
    let mut read = Vec::new();
    match answer {
        Ok(jobs) => {
            for job in jobs {
                let Some(branch) = github.branches.get_mut(&job.key) else {
                    continue;
                };
                let unknown = job.pr.as_ref().is_some_and(|pr| pr.merge.unknown);
                if job.find {
                    branch.find.read(now, Ok(false));
                    branch.looked = now;
                }
                branch.read.read(now, Ok(unknown));
                branch.settle(step, job.pr.as_ref());
                branch.found = job.found;
                branch.pr = job.pr.map(Rc::new);
                branch.left = job.left;
                branch.trouble = None;
                if let Some(pr) = &branch.pr {
                    read.push(news::Read {
                        roots: branch.roots.clone(),
                        pr: pr.clone(),
                        seen: branch.seen,
                    });
                }
                branch.seen = true;
            }
        }
        Err(trouble) => {
            // What holds one branch of a host holds all of them.
            for (_, branch) in github.branches.iter_mut().filter(|(k, _)| k.0 == host) {
                branch.find.read(now, Err(&trouble));
                branch.read.read(now, Err(&trouble));
                branch.trouble = Some(trouble.clone());
            }
        }
    }
    for key in asked {
        if let Some(branch) = github.branches.get_mut(key) {
            // Pushed, or asked for again, while the request was under way.
            if branch.moved > step {
                branch.move_at(branch.moved);
            } else {
                branch.asked = false;
            }
        }
    }
    news::tell(&read, cx);
    fixing::look(cx);
    cx.refresh_windows();
    read_due(cx);
}

/// The ends of the logs of `checks`, in their order.
fn fresh_logs(
    pr: &Rc<PullRequest>,
    checks: Vec<Check>,
    cx: &mut App,
) -> Option<Task<Vec<Option<Log>>>> {
    let gh = gh(cx)?;
    let pr = PullRequest::clone(pr);
    Some(cx.background_executor().spawn(async move {
        let log = |check: &Check| check.log.as_ref().and_then(|_| gh.log(&pr, check).ok());
        checks.iter().map(log).collect()
    }))
}

/// How many commits of the branch at `tip` the merged `pr` did not have.
pub(crate) fn left_over(root: &Path, tip: &str, pr: &PullRequest) -> Option<usize> {
    use coris_git::Repository as _;
    let repo = coris_git::GitRepository::open(root).ok()?;
    let merged = coris_git::CommitId(pr.head.commit.clone());
    repo.left_over(tip, &merged).ok().flatten()
}

#[cfg(test)]
mod fixing_tests;
#[cfg(test)]
mod merge_tests;
#[cfg(feature = "visual-test")]
pub(crate) mod sample;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod view_tests;
