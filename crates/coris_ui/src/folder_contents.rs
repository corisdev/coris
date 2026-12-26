//! What a folder brings for agents (`091`): what Coris last read of each
//! folder, the user's answers to it, the questions and the page.

pub(crate) mod ask;
pub(crate) mod list;
pub(crate) mod page;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use coris_project::brings::{self, Answer, Answers, Contents};
use coris_workspace::FolderAnswer;
use gpui_kit::Context;

use crate::Shell;
use crate::general_view::GeneralScope;

/// How long the disk rests before a folder is read again.
pub(crate) const REST: Duration = Duration::from_millis(300);

/// Where agents' settings stand in a folder; watched, so that what is shown
/// follows them.
const PLACES: [&str; 6] = [
    ".claude",
    ".claude/skills",
    ".claude/agents",
    ".claude/commands",
    ".codex",
    ".coris",
];

/// What the window knows of its folders' contents.
#[derive(Default)]
pub(crate) struct FolderContents {
    /// Folders whose `.coris/settings.json` may let agents do more: the user
    /// allowed all of it.
    own: BTreeMap<PathBuf, bool>,
    /// The folders with skills below each open one (research R2).
    below: BTreeMap<PathBuf, Vec<PathBuf>>,
    /// What each open folder brought when it was last read.
    now: BTreeMap<PathBuf, Contents>,
    /// The same when all of it was allowed: a question then has the text from
    /// before a change, and what is gone.
    allowed: BTreeMap<PathBuf, Contents>,
    looking: BTreeMap<PathBuf, gpui_kit::Task<()>>,
    watched: BTreeSet<PathBuf>,
    /// The answers as of the last [`Shell::refresh_policies`], by folder.
    answers: BTreeMap<PathBuf, Answers>,
    /// Those on screen, the last on top.
    questions: Vec<Rc<ask::Question>>,
    pages: Vec<page::ContentsPage>,
    next_page: usize,
}

/// The rows of the database that allow or decline what runs in `contents`.
pub(crate) fn answers_to<'a>(
    entries: impl Iterator<Item = &'a brings::Entry>,
    allowed: bool,
) -> Vec<FolderAnswer> {
    let at = coris_agent::now_millis() as i64;
    let answer = |entry: &brings::Entry| FolderAnswer {
        mark: entry.mark.clone(),
        key: entry.key.clone(),
        allowed,
        at,
    };
    // That the user saw the list, also when nothing in it ran.
    let seen = FolderAnswer {
        mark: String::new(),
        key: String::new(),
        allowed: true,
        at,
    };
    std::iter::once(seen).chain(entries.map(answer)).collect()
}

impl Shell {
    /// What the user answered for what `folder` brings.
    pub(crate) fn answers_for(&self, folder: &Path) -> Answers {
        let rows = self.state.folder_answers(folder).unwrap_or_default();
        let answer = |r: FolderAnswer| {
            let answer = Answer {
                key: r.key,
                allowed: r.allowed,
            };
            (r.mark, answer)
        };
        rows.into_iter().map(answer).collect()
    }

    /// The answers of every open folder. Kept, to see a change made in
    /// another window.
    pub(crate) fn answers_now(&mut self) -> BTreeMap<PathBuf, Answers> {
        let answers = self.read_answers();
        self.contents.answers = answers.clone();
        for (folder, contents) in self.contents.now.clone() {
            self.remember(&folder, &contents);
        }
        answers
    }

    fn read_answers(&self) -> BTreeMap<PathBuf, Answers> {
        let projects = self.workspace.projects.iter().filter(|p| p.available);
        projects
            .map(|p| (p.root.clone(), self.answers_for(&p.root)))
            .collect()
    }

    /// Whether another window answered since.
    pub(crate) fn answered_elsewhere(&self) -> bool {
        self.read_answers() != self.contents.answers
    }

    /// Whether `.coris/settings.json` of `folder` may let agents do more
    /// (US2.8). As of the last [`Shell::refresh_policies`].
    pub(crate) fn own_rules_count(&self, folder: &Path) -> bool {
        *self.contents.own.get(folder).unwrap_or(&false)
    }

    /// The same for what the file holds now.
    fn own_rules(&self, folder: &Path) -> (Contents, bool) {
        let contents = brings::read_own(folder);
        let allowed = brings::coris_allowed(&contents, &self.answers_for(folder));
        (contents, allowed)
    }

    pub(crate) fn refresh_own_rules(&mut self) {
        let folders = self.workspace.projects.iter().filter(|p| p.available);
        let own = folders.map(|p| (p.root.clone(), self.own_rules(&p.root).1));
        self.contents.own = own.collect();
    }

    /// Runs `write`, which changes the permissions of `scope` as the user
    /// asked in Settings. What lets agents do more there is allowed with it,
    /// unless the file already held something that was not.
    pub(crate) fn write_as_allowed<T>(
        &mut self,
        scope: &GeneralScope,
        write: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let GeneralScope::Folder(root) = scope else {
            return write(self);
        };
        let allowed = self.own_rules(root).1;
        let result = write(self);
        if allowed {
            let now = self.own_rules(root).0;
            let answers = answers_to(now.runs(), true);
            // Only that the user saw this file, not all of the folder.
            if let Err(error) = self.state.answer_contents(root, &answers[1..]) {
                eprintln!(
                    "coris: the answer for {} was not saved: {error}",
                    root.display()
                );
            }
        }
        result
    }

    /// Reads each open folder that was not read yet, and forgets those that
    /// left.
    pub(crate) fn look_at_folders(&mut self, cx: &mut Context<Self>) {
        let projects = self.workspace.projects.iter().filter(|p| p.available);
        let roots: Vec<PathBuf> = projects.map(|p| p.root.clone()).collect();
        let here = |root: &PathBuf| roots.contains(root);
        self.contents.below.retain(|root, _| here(root));
        self.contents.now.retain(|root, _| here(root));
        self.contents.allowed.retain(|root, _| here(root));
        self.contents.looking.retain(|root, _| here(root));
        for root in roots {
            let contents = &self.contents;
            if !contents.now.contains_key(&root) && !contents.looking.contains_key(&root) {
                self.look_again(root, Duration::ZERO, cx);
            }
        }
    }

    /// The same for all of them: files may have changed without a word.
    pub(crate) fn look_at_folders_again(&mut self, cx: &mut Context<Self>) {
        let roots: Vec<PathBuf> = self.contents.now.keys().cloned().collect();
        for root in roots {
            self.look_again(root, REST, cx);
        }
    }

    /// `dir` changed on disk: agents' settings there may have, skills may
    /// have come, or another branch.
    pub(crate) fn contents_dir_changed(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let named = |name: &str| dir.file_name().is_some_and(|n| n == name);
        let known = self.contents.now.keys();
        let root = known.filter(|root| dir.starts_with(root)).max().cloned();
        let below = named(".git") || dir.join(".claude").is_dir();
        if let Some(root) = root
            && (below || dir == root || self.contents.watched.contains(dir))
        {
            self.look_again(root, REST, cx);
        } else if self.contents.watched.contains(dir) {
            // A worktree beside the folders, shown on a page.
            self.pages_read_again(cx);
        }
    }

    /// Reads `root` on another thread; its sessions, the questions and the
    /// pages learn of what is found.
    pub(crate) fn look_again(&mut self, root: PathBuf, rest: Duration, cx: &mut Context<Self>) {
        let folder = root.clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(rest).await;
            let dir = folder.clone();
            let read = cx.background_executor().spawn(async move {
                let below = brings::find_below(&dir);
                let contents = brings::read(&dir, &dir, &below);
                (below, contents)
            });
            let (below, contents) = read.await;
            this.update(cx, |this, cx| {
                this.contents.looking.remove(&folder);
                this.contents.below.insert(folder.clone(), below);
                this.remember(&folder, &contents);
                this.contents.now.insert(folder, contents);
                this.watch_contents();
                let below = this.contents.below.clone();
                this.agents.update(cx, |a, cx| a.set_below(below, cx));
                this.questions_read_again(cx);
                this.pages_read_again(cx);
                cx.notify();
            })
            .ok();
        });
        // One that is still at it is dropped: it would report old news.
        self.contents.looking.insert(root, task);
    }

    /// Keeps `contents` when all of it is allowed.
    fn remember(&mut self, folder: &Path, contents: &Contents) {
        let answers = self.answers_for(folder);
        let allowed = |e: &brings::Entry| answers.get(&e.mark).is_some_and(|a| a.allowed);
        if contents.runs().all(allowed) {
            let folder = folder.to_path_buf();
            self.contents.allowed.insert(folder, contents.clone());
        }
    }

    /// Watches the folders that hold agents' settings, and nothing else of
    /// what is listed: there may be hundreds of skills.
    fn watch_contents(&mut self) {
        let pages = self.contents.pages.iter();
        let folders = self.contents.now.keys();
        let folders = folders.chain(pages.map(|p| &p.place.dir));
        let places = folders.flat_map(|f| {
            let below = PLACES.iter().map(|place| f.join(place));
            std::iter::once(f.clone()).chain(below)
        });
        let wanted: BTreeSet<PathBuf> = places.filter(|dir| dir.is_dir()).collect();
        let before = std::mem::replace(&mut self.contents.watched, wanted);
        let Some(watcher) = &self.watcher else {
            return;
        };
        let mut watcher = watcher.borrow_mut();
        for dir in before.difference(&self.contents.watched) {
            watcher.unwatch_dir(dir);
        }
        for dir in self.contents.watched.difference(&before) {
            // Without it, what is shown is read again with the next message.
            let _ = watcher.watch_dir(dir);
        }
    }

    /// One line for Settings: what `folder` brings, and whether the user has
    /// to look at it.
    pub(crate) fn contents_line(&self, folder: &Path) -> Option<String> {
        let contents = self.contents.now.get(folder)?;
        let counts = list::counts(contents.runs());
        if counts.is_empty() {
            return Some("Nothing for agents".into());
        }
        if !self.is_trusted_folder(folder) {
            return Some(counts);
        }
        let answers = self.answers_for(folder);
        let changes = brings::changes(contents, &answers, None);
        Some(match changes.new.is_empty() && changes.changed.is_empty() {
            true => counts,
            false if answers.is_empty() => "Not reviewed".into(),
            false => "Changed".into(),
        })
    }
}

#[cfg(test)]
mod ask_tests;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
pub(crate) mod tests;
