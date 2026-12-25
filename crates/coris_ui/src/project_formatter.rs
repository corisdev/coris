//! The project's own formatter (`specs/086-project-formatters`): the
//! question after a save, what this window remembers of it, the runs that
//! `formatting` waits for and the row in Settings. What may run is decided
//! in `coris_project::formatter`, from the folder's trust and the user's
//! answer, both read from the database when a run begins.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use coris_project::doc::SavedMark;
use coris_project::formatter::{
    self, Answer, Config, Formatter, Outcome, Question, Stop, Target, decide, find_all,
};
use futures::channel::oneshot;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
};

use crate::Shell;
use crate::appearance_view::Select;
use crate::editor::DocId;
use crate::general_view::{GeneralScope, RowSpec};
use crate::icons::Codicon;
use crate::select_menu::Row;
use crate::theme::{self, color};
use crate::toast::{self, Handler, Toast};
use crate::widgets::chip;

/// What the program may take beyond its time, to end by itself with a reason
/// that names it.
const GRACE: Duration = Duration::from_millis(300);
const LATE: &str = "The formatter did not answer in time";

/// Where the files of a workspace folder are: in it, or at its place in a
/// linked worktree of its repository.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Base {
    dir: PathBuf,
    folder: PathBuf,
}

/// The configuration a file was not handled with, and its file on disk.
type Stamp = (Config, Option<(SystemTime, u64)>);

/// What a window remembers of the formatters of its folders.
#[derive(Default)]
pub(crate) struct ProjectFormatters {
    bases: Vec<Base>,
    /// The answers of trusted folders that have a formatter on, for what is
    /// drawn. A run reads the database.
    on: HashMap<PathBuf, Answer>,
    /// The configurations asked about since the folder was opened.
    asked: BTreeSet<(PathBuf, Vec<PathBuf>)>,
    /// The questions that show, by folder.
    open: HashMap<PathBuf, Asking>,
    /// The failure told last, by file.
    told: HashMap<PathBuf, String>,
    /// Files a formatter took once, whatever their ending.
    handled: HashSet<PathBuf>,
    not_handled: HashMap<PathBuf, Stamp>,
    row: Option<Found>,
}

/// What the formatters of a folder are, for its row in Settings.
struct Found {
    folder: PathBuf,
    configs: Vec<Config>,
    /// Of those installed.
    versions: BTreeMap<Formatter, String>,
}

impl Found {
    fn formatters(&self) -> Vec<Formatter> {
        let has = |f: &Formatter| self.configs.iter().any(|c| c.formatter == *f);
        Formatter::ALL.into_iter().filter(has).collect()
    }

    /// The configuration of `formatter`, and how many more there are.
    fn place(&self, formatter: Formatter) -> String {
        let mut own = self.configs.iter().filter(|c| c.formatter == formatter);
        let first = own.next().map(|c| c.path.display().to_string());
        let first = first.unwrap_or_default();
        match own.count() {
            0 => first,
            more => format!("{first} +{more}"),
        }
    }
}

fn names(formatters: &[Formatter]) -> String {
    let names: Vec<&str> = formatters.iter().map(|f| f.name()).collect();
    names.join(", ")
}

struct Asking {
    question: Question,
    /// The folder of the file it came for.
    base: PathBuf,
    /// The answer the database held: a press counts only while it does.
    before: Option<String>,
    files: Vec<SavedFile>,
    /// They were saved by Save All.
    all: bool,
}

/// A file of a save, as it was written.
struct SavedFile {
    id: DocId,
    file: PathBuf,
    text: SavedMark,
    asks_for: Vec<Formatter>,
}

/// The files of a save in one folder, each with its base, and the answer the
/// database holds for the folder.
type SavedIn = (Option<String>, Vec<(PathBuf, SavedFile)>);

#[derive(Clone)]
enum Reply {
    /// "Not in This Project".
    Off,
    Use(Config),
    /// "Keep As It Is".
    Keep(Config),
}

/// One run for one file, with all it needs off the interface's thread.
pub(crate) struct Run {
    base: PathBuf,
    pub(crate) file: PathBuf,
    pub(crate) text: String,
    answer: Answer,
    not_handled: Option<Stamp>,
    env: Environment,
}

type Environment = Box<dyn FnOnce() -> Vec<(OsString, OsString)> + Send>;

pub(crate) enum Ran {
    /// None when the file is formatted already, or ignored.
    Edits(Vec<(Range<usize>, String)>),
    Failed(String),
    /// With the configuration that counts, if there is one.
    NotHandled(Option<Stamp>),
    Stopped,
}

/// Ends its run when it is dropped.
#[derive(Default)]
pub(crate) struct StopOnDrop(pub(crate) Stop);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.stop();
    }
}

impl Run {
    /// Runs in a thread, for `limit` at the most whatever holds it up.
    pub(crate) fn start(self, limit: Duration, stop: Stop) -> oneshot::Receiver<Ran> {
        let (done, ran) = oneshot::channel();
        std::thread::spawn(move || {
            let until = Instant::now() + limit;
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || tx.send(self.go(until, &stop)));
            let ran = rx.recv_timeout(limit + GRACE);
            done.send(ran.unwrap_or_else(|_| Ran::Failed(LATE.into())))
                .ok();
        });
        ran
    }

    fn go(self, until: Instant, stop: &Stop) -> Ran {
        let Some(target) = Target::new(&self.base, &self.file) else {
            return Ran::NotHandled(None);
        };
        let decision = decide(true, Some(&self.answer), &target.places(), &self.file);
        let Some(approved) = decision.run else {
            return Ran::NotHandled(None);
        };
        let stamp = stamp(&self.base, approved.config());
        if self.not_handled.as_ref() == Some(&stamp) {
            return Ran::NotHandled(Some(stamp));
        }
        let job = match formatter::prepare(&target, &approved) {
            Ok(job) => job,
            Err(why) => return Ran::Failed(why),
        };
        let env = (self.env)();
        let left = until.saturating_duration_since(Instant::now());
        match job.run(&self.text, &env, left, stop) {
            Outcome::Formatted(new) => Ran::Edits(formatter::edits(&self.text, &new)),
            Outcome::Unchanged => Ran::Edits(Vec::new()),
            Outcome::NotHandled => Ran::NotHandled(Some(stamp)),
            Outcome::Failed(why) => Ran::Failed(why),
            Outcome::Stopped => Ran::Stopped,
        }
    }
}

fn stamp(base: &Path, config: &Config) -> Stamp {
    let meta = std::fs::metadata(base.join(&config.path)).ok();
    let at = meta.and_then(|m| Some((m.modified().ok()?, m.len())));
    (config.clone(), at)
}

/// The environment language servers get. The login shell may still be asked
/// for it just after the start, so it is read in the run's thread.
#[cfg(not(test))]
fn environment(_: &mut App) -> Environment {
    Box::new(|| coris_terminal::login_environment().to_vec())
}

#[cfg(test)]
fn environment(cx: &mut App) -> Environment {
    let env = crate::lsp_offer::installs(cx).installer.env();
    Box::new(move || env)
}

/// Runs `work` in a thread.
fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> oneshot::Receiver<T> {
    let (done, answer) = oneshot::channel();
    std::thread::spawn(move || done.send(work()));
    answer
}

fn key(folder: &Path) -> String {
    format!("formatter-{}", folder.display())
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

impl Shell {
    /// The folders, their trust or an answer may have changed: what is
    /// remembered follows, and a question that no longer holds closes.
    pub(crate) fn formatters_follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let projects = self.workspace.projects.iter().filter(|p| p.available);
        let folders: Vec<PathBuf> = projects.map(|p| p.root.clone()).collect();
        let mut bases = Vec::new();
        let git = self.git.read(cx);
        for folder in &folders {
            let dir = canonical(folder);
            // A repository is listed once, under the first of its folders.
            let home = git.repos.iter().filter(|r| !r.worktree);
            let home = home.filter(|r| dir.starts_with(&r.root));
            if let Some(home) = home.max_by_key(|r| r.root.components().count())
                && let Ok(place) = dir.strip_prefix(&home.root)
            {
                let trees = (git.repos.iter()).filter(|r| r.worktree && r.folder == home.folder);
                bases.extend(trees.map(|tree| Base {
                    // Without the slash an empty place would leave behind.
                    dir: tree.root.join(place).components().collect(),
                    folder: folder.clone(),
                }));
            }
            bases.push(Base {
                dir,
                folder: folder.clone(),
            });
        }
        let trusted: Vec<PathBuf> = (folders.into_iter())
            .filter(|folder| self.state.is_trusted(folder).unwrap_or(false))
            .collect();
        let answers = trusted.iter().filter_map(|folder| {
            let answer = Answer::from_json(&self.state.project_formatter(folder)?)?;
            matches!(answer, Answer::On(_)).then(|| (folder.clone(), answer))
        });
        let on = answers.collect();
        let gone: Vec<PathBuf> = (self.formatters.open.iter())
            .filter(|(folder, asking)| {
                !trusted.contains(folder) || self.state.project_formatter(folder) != asking.before
            })
            .map(|(folder, _)| folder.clone())
            .collect();
        let formatters = &mut self.formatters;
        formatters.bases = bases;
        formatters.on = on;
        // Opened or trusted again, a folder is asked about again.
        formatters
            .asked
            .retain(|(folder, _)| trusted.contains(folder));
        for folder in gone {
            self.formatters.open.remove(&folder);
            toast::close(&key(&folder), window, cx);
        }
        cx.notify();
    }

    /// The folder whose answer counts for `file`, a real path.
    fn formatter_base(&self, file: &Path) -> Option<&Base> {
        let holds = |b: &&Base| file.starts_with(&b.dir);
        let bases = self.formatters.bases.iter().filter(holds);
        bases.max_by_key(|b| b.dir.components().count())
    }

    /// The answer the database holds for `folder`, if it is trusted.
    fn formatter_answer(&self, folder: &Path) -> Option<Answer> {
        let trusted = self.state.is_trusted(folder).unwrap_or(false);
        let json = (trusted.then(|| self.state.project_formatter(folder))).flatten()?;
        Answer::from_json(&json)
    }

    /// Whether a save of `id` goes through a formatter of its folder: one is
    /// on there. Whether it is for this file, the run finds out.
    pub(crate) fn formatter_on(&self, id: DocId, cx: &App) -> bool {
        let doc = self.editors.read(cx).doc(id).filter(|d| !d.read_only);
        let base = doc.and_then(|doc| self.formatter_base(&doc.key));
        base.is_some_and(|b| matches!(self.formatter_answer(&b.folder), Some(Answer::On(_))))
    }

    /// Whether a formatter that is on is for the file in front, as far as is
    /// known without a run.
    pub(crate) fn formatter_offers(&self, id: DocId, cx: &App) -> bool {
        let Some(doc) = self.editors.read(cx).doc(id) else {
            return false;
        };
        let answer =
            (self.formatter_base(&doc.key)).and_then(|b| self.formatters.on.get(&b.folder));
        answer.is_some_and(|answer| {
            !self.formatters.not_handled.contains_key(&doc.key)
                && (answer.may_handle(&doc.key) || self.formatters.handled.contains(&doc.key))
        })
    }

    /// The run for `id` as things are now: none in a folder that is not
    /// trusted or has no formatter on.
    pub(crate) fn formatter_run(&self, id: DocId, cx: &mut Context<Self>) -> Option<Run> {
        let env = environment(cx);
        let doc = self.editors.read(cx).doc(id).filter(|d| !d.read_only)?;
        let base = self.formatter_base(&doc.key)?;
        let answer = self.formatter_answer(&base.folder)?;
        matches!(answer, Answer::On(_)).then(|| Run {
            base: base.dir.clone(),
            file: doc.key.clone(),
            text: doc.state.read(cx).value().to_string(),
            answer,
            not_handled: self.formatters.not_handled.get(&doc.key).cloned(),
            env,
        })
    }

    /// Remembers what a run says about the kind of `file`.
    pub(crate) fn formatter_ran(&mut self, file: &Path, ran: &Ran) {
        let formatters = &mut self.formatters;
        match ran {
            Ran::Edits(_) => {
                formatters.not_handled.remove(file);
                formatters.handled.insert(file.to_owned());
            }
            Ran::NotHandled(Some(stamp)) => {
                formatters.handled.remove(file);
                (formatters.not_handled).insert(file.to_owned(), stamp.clone());
            }
            Ran::NotHandled(None) | Ran::Failed(_) | Ran::Stopped => {}
        }
    }

    /// Whether to tell that `file` was saved without formatting, because of
    /// `why`: once for the same reason, until it was formatted again.
    pub(crate) fn formatter_failed(&mut self, file: &Path, why: &str) -> bool {
        let before = (self.formatters.told).insert(file.to_owned(), why.to_owned());
        before.as_deref() != Some(why)
    }

    pub(crate) fn formatter_worked(&mut self, file: &Path) {
        self.formatters.told.remove(file);
    }

    /// Looks, after a save by the user wrote `ids`, whether there is a
    /// formatter to ask about.
    pub(crate) fn ask_about_formatter(
        &mut self,
        ids: Vec<DocId>,
        all: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut folders: BTreeMap<PathBuf, SavedIn> = BTreeMap::new();
        for id in ids {
            let editors = self.editors.read(cx);
            let doc = editors
                .doc(id)
                .filter(|d| !d.read_only && !editors.is_modified(id));
            let Some((doc, base)) = doc.and_then(|d| Some((d, self.formatter_base(&d.key)?)))
            else {
                continue;
            };
            let Base { dir, folder } = base.clone();
            if !self.state.is_trusted(&folder).unwrap_or(false) {
                continue;
            }
            let file = SavedFile {
                id,
                file: doc.key.clone(),
                text: SavedMark::new(&doc.state.read(cx).value()),
                asks_for: Vec::new(),
            };
            let answer = self.state.project_formatter(&folder);
            let entry = folders.entry(folder).or_insert((answer, Vec::new()));
            entry.1.push((dir, file));
        }
        if folders.is_empty() {
            return;
        }
        let found = off_thread(move || {
            let mut found = Vec::new();
            for (folder, (before, files)) in folders {
                let answer = before.as_deref().and_then(Answer::from_json);
                let mut asked: Vec<(PathBuf, Question)> = Vec::new();
                let mut saved = Vec::new();
                for (base, mut file) in files {
                    let target = Target::new(&base, &file.file);
                    let places = target.map(|t| t.places()).unwrap_or_default();
                    let Some(question) = decide(true, answer.as_ref(), &places, &file.file).ask
                    else {
                        continue;
                    };
                    file.asks_for = question.configs().iter().map(|c| c.formatter).collect();
                    saved.push(file);
                    if !asked.iter().any(|(_, q)| *q == question) {
                        asked.push((base, question));
                    }
                }
                if !asked.is_empty() {
                    found.push((folder, before, asked, saved));
                }
            }
            found
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(found) = found.await else { return };
            this.update_in(cx, |this, window, cx| {
                // The next save asks.
                if window.has_active_dialog(cx) {
                    return;
                }
                for (folder, before, asked, files) in found {
                    let (new, open) = (&this.formatters.asked, &this.formatters.open);
                    let mut asked = asked
                        .into_iter()
                        .filter(|(_, q)| !new.contains(&(folder.clone(), paths(q))));
                    let Some((base, question)) = asked.next().filter(|_| {
                        !open.contains_key(&folder) && this.formatter_still(&folder, &before)
                    }) else {
                        continue;
                    };
                    let asking = Asking {
                        question,
                        base,
                        before,
                        files,
                        all,
                    };
                    this.show_formatter_question(folder, asking, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether `folder` is trusted and its answer is still `before`: another
    /// window may have answered.
    fn formatter_still(&self, folder: &Path, before: &Option<String>) -> bool {
        self.state.is_trusted(folder).unwrap_or(false)
            && self.state.project_formatter(folder) == *before
    }

    fn show_formatter_question(
        &mut self,
        folder: PathBuf,
        asking: Asking,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.folder_name(&folder);
        let runs = |what: &str| {
            format!(
                "Runs the {what} installed in this project. Its configuration and plugins are \
                 code from the repository."
            )
        };
        let shell = cx.entity().downgrade();
        let reply = |reply: Reply| -> Handler {
            let (shell, folder) = (shell.clone(), folder.clone());
            Rc::new(move |window, cx| {
                let (folder, reply) = (folder.clone(), reply.clone());
                shell
                    .update(cx, |this, cx| {
                        this.answer_formatter(folder, reply, window, cx)
                    })
                    .ok();
            })
        };
        const NOT_HERE: &str = "Not in This Project";
        let toast = match &asking.question {
            Question::One(config) => {
                let formatter = config.formatter.name();
                Toast::note(format!("Format with {formatter} on save?"))
                    .detail(format!("{name} \u{b7} {}", runs(formatter)))
                    .choice("Format on Save", true, reply(Reply::Use(config.clone())))
                    .choice(NOT_HERE, false, reply(Reply::Off))
            }
            Question::Pick(configs) => {
                let toast = Toast::note("Format on save?")
                    .detail(format!("{name} \u{b7} {}", runs("formatter")));
                let toast = configs.iter().fold(toast, |toast, config| {
                    let formatter = config.formatter.name();
                    toast.choice(formatter, false, reply(Reply::Use(config.clone())))
                });
                toast.choice(NOT_HERE, false, reply(Reply::Off))
            }
            Question::New(config) => {
                let formatter = config.formatter.name();
                let place = Path::new(&name).join(config.dir());
                let place = place.components().collect::<PathBuf>();
                Toast::note(format!("Format with {formatter} on save?"))
                    .detail(format!(
                        "{} \u{b7} New here: {}. {}",
                        place.display(),
                        config.file_name(),
                        runs(formatter)
                    ))
                    .choice(
                        format!("Use {formatter}"),
                        true,
                        reply(Reply::Use(config.clone())),
                    )
                    .choice("Keep As It Is", false, reply(Reply::Keep(config.clone())))
            }
        };
        let close: Handler = Rc::new({
            let (shell, folder) = (shell.clone(), folder.clone());
            move |_, cx| {
                let forget = |this: &mut Self, _: &mut Context<Self>| {
                    this.formatters.open.remove(&folder);
                };
                shell.update(cx, forget).ok();
            }
        });
        let toast = toast
            .icon(Codicon::Wand)
            .wrap()
            .key(key(&folder))
            .stay()
            .on_dismiss(close);
        let configs = (folder.clone(), paths(&asking.question));
        self.formatters.asked.insert(configs);
        self.formatters.open.insert(folder, asking);
        toast::show(toast, window, cx);
    }

    /// A button of the question. It does nothing when the answer or the
    /// trust changed since it was asked.
    fn answer_formatter(
        &mut self,
        folder: PathBuf,
        reply: Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(asking) = self.formatters.open.remove(&folder) else {
            return;
        };
        if !self.formatter_still(&folder, &asking.before) {
            return;
        }
        let before = asking.before.as_deref().and_then(Answer::from_json);
        let picked = match reply {
            Reply::Off => return self.save_formatter(&folder, &Answer::Off, window, cx),
            Reply::Keep(config) => {
                if let Some(before) = before {
                    self.save_formatter(&folder, &before.keep(&config), window, cx);
                }
                return;
            }
            Reply::Use(config) => config,
        };
        let (own, base) = (folder.clone(), asking.base.clone());
        let all = off_thread(move || {
            let mut all = find_all(&own);
            // A worktree may hold others than the folder.
            for config in find_all(&base) {
                if !all.contains(&config) {
                    all.push(config);
                }
            }
            all
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(all) = all.await else { return };
            this.update_in(cx, |this, window, cx| {
                if !this.formatter_still(&folder, &asking.before) {
                    return;
                }
                let answer = Answer::agree(before, &picked, &all);
                this.save_formatter(&folder, &answer, window, cx);
                let editors = this.editors.read(cx);
                let same = |file: &&SavedFile| {
                    let text = editors.text(file.id, cx);
                    file.asks_for.contains(&picked.formatter)
                        && !editors.is_modified(file.id)
                        && editors.doc(file.id).is_some_and(|d| d.key == file.file)
                        && text.is_some_and(|text| !file.text.is_modified(&text))
                };
                let ids = asking.files.iter().filter(same).map(|f| f.id).collect();
                this.format_first(ids, asking.all, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn save_formatter(
        &mut self,
        folder: &Path,
        answer: &Answer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saved = match answer.to_json() {
            Some(json) => (self.state.save_project_formatter(folder, &json))
                .map_err(|e| format!("Could not save the answer: {e}")),
            None => Err("Could not save the answer: a file name is not UTF-8".into()),
        };
        if let Err(why) = saved {
            toast::show(Toast::error(why), window, cx);
        }
        self.formatters_follow(window, cx);
    }

    /// Looks for the formatters of the folder that General shows.
    pub(crate) fn read_formatters(&mut self, cx: &mut Context<Self>) {
        let GeneralScope::Folder(folder) = self.general.scope.clone() else {
            return;
        };
        let found = off_thread(move || {
            let configs = find_all(&folder);
            let version = |c: &Config| Some((c.formatter, formatter::version(&folder, c)?));
            Found {
                versions: configs.iter().rev().filter_map(version).collect(),
                configs,
                folder,
            }
        });
        cx.spawn(async move |this, cx| {
            let Ok(found) = found.await else { return };
            this.update(cx, |this, cx| {
                this.formatters.row = Some(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What was found in the folder that General shows, and which of it is
    /// in use.
    fn formatters_shown(&self) -> Option<(&Found, Vec<Formatter>)> {
        let GeneralScope::Folder(folder) = &self.general.scope else {
            return None;
        };
        let found = self.formatters.row.as_ref();
        let found = found.filter(|found| found.folder == *folder)?;
        let answer = self.formatters.on.get(folder);
        let used = answer.map(|answer| answer.in_use(&found.configs));
        Some((found, used.unwrap_or_default()))
    }

    /// "Project formatter", for a folder only. It is no setting: it has no
    /// dot and no Reset (`086` US3).
    pub(crate) fn formatter_row(&self, cx: &mut Context<Self>) -> Option<RowSpec> {
        const NONE: &str = "Prettier, Biome or oxfmt, by their configuration";
        if !matches!(self.general.scope, GeneralScope::Folder(_)) {
            return None;
        }
        let shown = self.formatters_shown();
        let (hint, value) = match &shown {
            None => (NONE.into(), None),
            Some((found, _)) if found.configs.is_empty() => (NONE.into(), None),
            Some((found, used)) => match used.as_slice() {
                [] => (
                    format!("Found: {}", names(&found.formatters())),
                    Some("Off".into()),
                ),
                [one] => {
                    let installed = match found.versions.get(one) {
                        Some(version) => format!("{} {version}", one.name()),
                        None => "Not installed in this project".into(),
                    };
                    let hint = format!("{} \u{b7} {installed}", found.place(*one));
                    (hint, Some(one.name().into()))
                }
                several => (
                    "Each where its configuration is nearest".into(),
                    Some(names(several)),
                ),
            },
        };
        let disabled = value.is_none();
        let control = match value {
            Some(value) => self.select_chip(Select::ProjectFormatter, value, None, cx),
            None => {
                let text = shown.map_or("\u{2026}", |_| "None found");
                chip()
                    .id("general-project-formatter")
                    .h(theme::room(theme::FIELD_HEIGHT, theme::TEXT_SM))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .aria_label(text)
                    .child(text)
                    .test_support()
                    .into_any_element()
            }
        };
        let mut row = RowSpec::new("formatter", "Project formatter", hint, None, control);
        row.disabled = disabled;
        Some(row)
    }

    /// The menu of the row: Off, then what was found.
    pub(crate) fn formatter_choices(&self) -> Vec<Row> {
        let Some((found, used)) = self.formatters_shown() else {
            return Vec::new();
        };
        let mut rows = vec![Row::new("Off", None::<SharedString>, used.is_empty())];
        rows.extend((found.formatters().into_iter()).map(|formatter| {
            let chosen = used.contains(&formatter);
            Row::new(formatter.name(), Some(found.place(formatter)), chosen)
        }));
        rows
    }

    /// A pick in that menu is the user's answer. With several on, each in
    /// its own package, picking one of them turns it off.
    pub(crate) fn choose_formatter(
        &mut self,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((found, _)) = self.formatters_shown() else {
            return;
        };
        let folder = found.folder.clone();
        let picked = at
            .checked_sub(1)
            .and_then(|at| found.formatters().get(at).copied());
        let Some(picked) = picked else {
            return self.save_formatter(&folder, &Answer::Off, window, cx);
        };
        if self.state.is_trusted(&folder).unwrap_or(false) {
            return self.use_formatter(&folder, picked, window, cx);
        }
        let name = self.folder_name(&folder);
        // After the menu closed and gave the focus back.
        cx.defer_in(window, move |_, window, cx| {
            let shell = cx.entity().downgrade();
            let trust = Rc::new(move |window: &mut Window, cx: &mut App| {
                let folder = folder.clone();
                shell
                    .update(cx, |this, cx| {
                        this.set_folder_trust(folder.clone(), true, window, cx);
                        this.use_formatter(&folder, picked, window, cx);
                    })
                    .ok();
            });
            crate::dialog::trust_formatter(&name, picked.name(), trust, window, cx);
        });
    }

    fn use_formatter(
        &mut self,
        folder: &Path,
        picked: Formatter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((found, used)) = self.formatters_shown() else {
            return;
        };
        if found.folder != folder || !self.state.is_trusted(folder).unwrap_or(false) {
            return;
        }
        let on = !(used.len() > 1 && used.contains(&picked));
        let before = self.formatter_answer(folder);
        let answer = Answer::set(before, picked, on, &found.configs);
        self.save_formatter(folder, &answer, window, cx);
    }
}

fn paths(question: &Question) -> Vec<PathBuf> {
    question.configs().iter().map(|c| c.path.clone()).collect()
}

#[cfg(all(test, unix))]
mod tests {
    use coris_lsp::testing::Script;
    use gpui_kit::TestAppContext;
    use gpui_kit::component::input::Undo;
    use serde_json::{Value, json};

    use super::*;
    use crate::changing::tests::{able, text_edit, unsaved};
    use crate::edit_commands::tests::{act, can, git, open, press, run, select, shown, type_in};
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::{fake_only, open_lsp, received, relaunch, user_text, wait};
    use crate::menus::{FormatDocument, SaveAll, SaveWithoutFormatting};
    use crate::replacing::tests::{disk, message};

    const SAVE: &str = if cfg!(target_os = "macos") {
        "cmd-s"
    } else {
        "ctrl-s"
    };
    const FORMAT: &str = "textDocument/formatting";
    /// Takes spaces that are too many off its input.
    const TIDY: &str = "sed 's/   */ /g'";
    const HANG: &str = "sleep 30";
    const YES: &str = "Format on Save";
    const NO: &str = "Not in This Project";

    /// Puts `package` in `dir` as a shell script that notes each run, for a
    /// `node` that is the shell.
    fn install(o: &Opened, dir: &Path, package: &str, script: &str) {
        let at = format!("node_modules/{package}");
        let manifest = r#"{ "version": "3.1.0", "bin": "cli.js" }"#;
        write(dir, &format!("{at}/package.json"), manifest);
        let log = o.dir.path().join("runs");
        let script = format!("echo {package} >> '{}'\n{script}\n", log.display());
        write(dir, &format!("{at}/cli.js"), &script);
    }

    /// The packages run so far.
    fn runs(o: &Opened) -> Vec<String> {
        let log = std::fs::read_to_string(o.dir.path().join("runs"));
        log.unwrap_or_default().lines().map(str::to_owned).collect()
    }

    fn put(o: &Opened, files: &[(&str, &str)]) {
        for (rel, text) in files {
            write(&o.proj(), rel, text);
        }
    }

    /// A trusted folder with a server for `.txt` and `.ts` files, a stub as
    /// `node`, and `a.ts`; no formatter yet.
    fn bare(cx: &mut TestAppContext, settings: Value) -> Opened {
        let o = open_lsp(cx, settings, true, &Script::default());
        let bin = o.dir.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        std::os::unix::fs::symlink("/bin/sh", bin.join("node")).unwrap();
        let path = format!("{}:/usr/bin:/bin", bin.display());
        cx.update(|cx| {
            crate::lsp_offer::installs(cx)
                .installer
                .set_env(vec![("PATH".into(), path.into())])
        });
        put(&o, &[("a.ts", "a  b\n")]);
        o
    }

    fn settings() -> Value {
        let mut settings = fake_only();
        settings["lsp"]["servers"]["fake"]["extensions"] = json!(["txt", "ts"]);
        settings
    }

    fn on_save() -> Value {
        let mut settings = settings();
        settings["editor"] = json!({ "format_on_save": true });
        settings
    }

    /// [`bare`] with Prettier, which does `script`, and `a.ts` in front.
    fn prettier(cx: &mut TestAppContext, settings: Value, script: &str) -> Opened {
        let o = bare(cx, settings);
        put(&o, &[(".prettierrc", "{}")]);
        install(&o, &o.proj(), "prettier", script);
        open(cx, &o, "a.ts");
        o
    }

    /// [`prettier`] with the answer given already.
    fn agreed(cx: &mut TestAppContext, settings: Value, script: &str) -> Opened {
        let o = prettier(cx, settings, script);
        agree(cx, &o, &[Formatter::Prettier]);
        o
    }

    fn agree(cx: &mut TestAppContext, o: &Opened, formatters: &[Formatter]) {
        let root = o.proj();
        let all = find_all(&root);
        let on = |answer, f: &Formatter| Some(Answer::set(answer, *f, true, &all));
        let answer = formatters.iter().fold(None, on).unwrap();
        act(cx, o, |s, w, cx| s.save_formatter(&root, &answer, w, cx));
    }

    fn answer(cx: &mut TestAppContext, o: &Opened) -> Option<Answer> {
        let json = cx.update(|cx| o.shell.read(cx).state.project_formatter(&o.proj()));
        Answer::from_json(&json?)
    }

    /// Types at the end of the first line of the file in front.
    fn edit(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let end = shown(cx, o).0.find('\n').unwrap();
        select(cx, o, &[(end..end, false)]);
        type_in(cx, o, text);
    }

    fn save(cx: &mut TestAppContext, o: &Opened) {
        press(cx, o, SAVE);
    }

    fn saves(cx: &mut TestAppContext, o: &Opened) -> usize {
        cx.update(|cx| o.shell.read(cx).saves.len())
    }

    fn toasts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, cx| toast::texts(w, cx))
    }

    fn choices(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, cx| toast::choices(w, cx))
    }

    /// Lets the threads that look for formatters end.
    fn settle(cx: &mut TestAppContext) {
        for _ in 0..15 {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn asked(cx: &mut TestAppContext, o: &Opened) {
        wait(cx, "the question", |cx| !choices(cx, o).is_empty());
    }

    fn not_asked(cx: &mut TestAppContext, o: &Opened) {
        settle(cx);
        assert_eq!(choices(cx, o), [""; 0]);
    }

    fn choose(cx: &mut TestAppContext, o: &Opened, folder: &Path, label: &str) {
        let at = choices(cx, o).iter().position(|c| c == label).unwrap();
        let id = format!("{}-choice-{at}", key(folder));
        click(cx, o.window, &id);
    }

    /// US1.1, 1.2, 1.4: the independent test of the story.
    #[gpui_kit::test]
    fn the_first_save_asks_and_after_the_yes_every_save_formats(cx: &mut TestAppContext) {
        let o = prettier(cx, settings(), TIDY);
        assert!(toasts(cx, &o).is_empty(), "opening asks nothing");
        edit(cx, &o, "  c");
        let focus = with(cx, o.window, |w, cx| w.focused(cx));
        save(cx, &o);
        assert_eq!(disk(&o, "a.ts"), "a  b  c\n", "written at once");
        asked(cx, &o);
        assert_eq!(with(cx, o.window, |w, cx| w.focused(cx)), focus);
        assert_eq!(
            message(cx, &o),
            (
                "Format with Prettier on save?".into(),
                "proj \u{b7} Runs the Prettier installed in this project. Its configuration and \
                 plugins are code from the repository."
                    .into()
            )
        );
        assert_eq!(choices(cx, &o), [YES, NO]);
        assert!(runs(&o).is_empty(), "nothing ran before the answer");
        choose(cx, &o, &o.proj(), YES);
        wait(cx, "the format", |_| disk(&o, "a.ts") == "a b c\n");
        assert_eq!(unsaved(cx, &o), 0);
        assert!(toasts(cx, &o).is_empty());
        run(cx, &o, Undo);
        assert_eq!(shown(cx, &o).0, "a  b  c\n", "one step");

        // The cursor stays on its code.
        select(cx, &o, &[(6..6, false)]);
        save(cx, &o);
        wait(cx, "the next save", |cx| saves(cx, &o) == 0);
        assert_eq!(disk(&o, "a.ts"), "a b c\n");
        assert_eq!(shown(cx, &o).1[0].range, 4..4);
        not_asked(cx, &o);
        assert_eq!(runs(&o).len(), 2);
    }

    /// US1.3, US1.5, FR-007.
    #[gpui_kit::test]
    fn a_no_is_kept_and_a_closed_question_comes_with_the_next_opening(cx: &mut TestAppContext) {
        let o = prettier(cx, settings(), TIDY);
        save(cx, &o);
        asked(cx, &o);
        click(cx, o.window, &format!("{}-dismiss", key(&o.proj())));
        assert_eq!(answer(cx, &o), None);
        save(cx, &o);
        not_asked(cx, &o);
        // As opened again.
        act(cx, &o, |s, _, _| s.formatters.asked.clear());
        save(cx, &o);
        asked(cx, &o);
        choose(cx, &o, &o.proj(), NO);
        assert_eq!(answer(cx, &o), Some(Answer::Off));
        act(cx, &o, |s, _, _| s.formatters.asked.clear());
        save(cx, &o);
        not_asked(cx, &o);
        assert!(runs(&o).is_empty());
        assert_eq!(disk(&o, "a.ts"), "a  b\n");

        // Trust taken away and given again: as if never answered.
        for trusted in [false, true] {
            let root = o.proj();
            act(cx, &o, |s, w, cx| s.set_folder_trust(root, trusted, w, cx));
        }
        assert_eq!(answer(cx, &o), None);
        save(cx, &o);
        asked(cx, &o);
    }

    /// US1.6: none is suggested; the one not picked is not used.
    #[gpui_kit::test]
    fn of_two_in_one_place_the_picked_one_runs(cx: &mut TestAppContext) {
        let o = prettier(cx, settings(), TIDY);
        put(&o, &[("biome.json", "{}")]);
        install(&o, &o.proj(), "@biomejs/biome", TIDY);
        save(cx, &o);
        asked(cx, &o);
        let (said, detail) = message(cx, &o);
        assert_eq!(said, "Format on save?");
        assert!(detail.starts_with("proj \u{b7} Runs the formatter installed in this project."));
        assert_eq!(choices(cx, &o), ["Prettier", "Biome", NO]);
        choose(cx, &o, &o.proj(), "Biome");
        wait(cx, "the format", |_| disk(&o, "a.ts") == "a b\n");
        assert_eq!(runs(&o), ["@biomejs/biome"]);
        save(cx, &o);
        not_asked(cx, &o);
    }

    /// US1.7, FR-018: a yes counts for the formatter it names.
    #[gpui_kit::test]
    fn a_configuration_that_appears_later_is_asked_about(cx: &mut TestAppContext) {
        let o = agreed(cx, settings(), TIDY);
        put(&o, &[("admin/b.ts", "c  d\n"), ("admin/biome.json", "{}")]);
        install(&o, &o.proj(), "@biomejs/biome", "tr 'c' 'x'");
        open(cx, &o, "admin/b.ts");
        save(cx, &o);
        asked(cx, &o);
        assert_eq!(disk(&o, "admin/b.ts"), "c d\n", "Prettier goes on");
        let (said, detail) = message(cx, &o);
        assert_eq!(said, "Format with Biome on save?");
        assert!(
            detail.starts_with(
                "proj/admin \u{b7} New here: biome.json. Runs the Biome installed in this project."
            ),
            "{detail}"
        );
        assert_eq!(choices(cx, &o), ["Use Biome", "Keep As It Is"]);
        choose(cx, &o, &o.proj(), "Keep As It Is");
        act(cx, &o, |s, _, _| s.formatters.asked.clear());
        save(cx, &o);
        not_asked(cx, &o);
        assert_eq!(runs(&o), ["prettier", "prettier"]);

        put(&o, &[("web/c.ts", "c  d\n"), ("web/biome.json", "{}")]);
        open(cx, &o, "web/c.ts");
        save(cx, &o);
        asked(cx, &o);
        choose(cx, &o, &o.proj(), "Use Biome");
        wait(cx, "Biome", |_| disk(&o, "web/c.ts") == "x d\n");
    }

    /// FR-004, FR-006, FR-018: who does not ask, and runs nothing.
    #[gpui_kit::test]
    fn other_ways_to_save_neither_ask_nor_format(cx: &mut TestAppContext) {
        let mut auto = settings();
        auto["editor"] = json!({ "auto_save": "after_delay" });
        let o = prettier(cx, auto, TIDY);
        let others = |cx: &mut TestAppContext| {
            edit(cx, &o, "  x");
            cx.executor().advance_clock(Duration::from_secs(2));
            cx.run_until_parked();
            assert_eq!(unsaved(cx, &o), 0, "auto save");
            edit(cx, &o, "  y");
            run(cx, &o, SaveWithoutFormatting);
            assert_eq!(unsaved(cx, &o), 0);
            edit(cx, &o, "  z");
            let id = act(cx, &o, |s, _, _| s.active_doc().unwrap());
            act(cx, &o, |s, w, cx| s.request_close(id, w, cx));
            click(cx, o.window, "dialog-confirm");
            open(cx, &o, "a.ts");
            let id = act(cx, &o, |s, _, _| s.active_doc().unwrap());
            let to = o.proj().join("other.ts");
            act(cx, &o, |s, _, cx| {
                s.editors
                    .update(cx, |e, cx| e.save_as(id, &to, cx))
                    .unwrap()
            });
            not_asked(cx, &o);
            assert!(runs(&o).is_empty());
            open(cx, &o, "a.ts");
        };
        others(cx);
        agree(cx, &o, &[Formatter::Prettier]);
        others(cx);
        assert!(disk(&o, "a.ts").contains("  x  y  z"));
    }

    #[gpui_kit::test]
    fn nothing_is_asked_without_trust_or_configuration_or_under_a_dialog(cx: &mut TestAppContext) {
        let o = bare(cx, settings());
        install(&o, &o.proj(), "prettier", TIDY);
        open(cx, &o, "a.ts");
        save(cx, &o);
        not_asked(cx, &o);
        put(&o, &[(".prettierrc", "{}")]);
        let root = o.proj();
        act(cx, &o, |s, w, cx| {
            s.set_folder_trust(root.clone(), false, w, cx)
        });
        save(cx, &o);
        not_asked(cx, &o);
        let root = o.proj();
        act(cx, &o, |s, w, cx| s.set_folder_trust(root, true, w, cx));
        act(cx, &o, |s, w, cx| {
            s.save(w, cx);
            crate::dialog::about(w, cx);
        });
        not_asked(cx, &o);
        click(cx, o.window, "dialog-confirm");
        not_asked(cx, &o);
        save(cx, &o);
        asked(cx, &o);
        assert!(runs(&o).is_empty());
    }

    /// Save All asks once for each folder; the yes formats the files whose
    /// text is still the saved one.
    #[gpui_kit::test]
    fn save_all_asks_for_each_folder(cx: &mut TestAppContext) {
        let o = prettier(cx, settings(), TIDY);
        let far = tempfile::tempdir().unwrap();
        let far = canonical(far.path()).join("far");
        write(&far, ".prettierrc", "{}");
        write(&far, "f.ts", "f  g\n");
        install(&o, &far, "prettier", TIDY);
        act(cx, &o, |s, w, cx| s.add_folder(far.clone(), w, cx));
        act(cx, &o, |s, w, cx| {
            s.set_folder_trust(far.clone(), true, w, cx)
        });
        put(&o, &[("b.ts", "b  b\n"), ("c.rs", "c  c\n")]);
        for name in ["a.ts", "b.ts", "c.rs", far.join("f.ts").to_str().unwrap()] {
            open(cx, &o, name);
            edit(cx, &o, "  !");
        }
        run(cx, &o, SaveAll);
        assert_eq!(unsaved(cx, &o), 0);
        wait(cx, "both questions", |cx| toasts(cx, &o).len() == 2);
        open(cx, &o, "b.ts");
        edit(cx, &o, "  ?");
        let yes = format!("{}-choice-0", key(&o.proj()));
        click(cx, o.window, &yes);
        wait(cx, "the format", |_| disk(&o, "a.ts") == "a b !\n");
        settle(cx);
        assert_eq!(disk(&o, "b.ts"), "b  b  !\n", "edited since");
        assert_eq!(unsaved(cx, &o), 1);
        assert_eq!(disk(&o, "c.rs"), "c  c  !\n");
        let read = || std::fs::read_to_string(far.join("f.ts")).unwrap();
        assert_eq!(read(), "f  g  !\n", "its own folder, its own answer");
        assert_eq!(runs(&o).len(), 1);
        click(cx, o.window, &format!("{}-choice-0", key(&far)));
        wait(cx, "the other folder", |_| read() == "f g !\n");
    }

    /// Edge cases: a question left open while things change.
    #[gpui_kit::test]
    fn a_question_closes_when_the_trust_or_the_answer_changes(cx: &mut TestAppContext) {
        let o = prettier(cx, settings(), TIDY);
        save(cx, &o);
        asked(cx, &o);
        let root = o.proj();
        act(cx, &o, |s, w, cx| {
            s.set_folder_trust(root.clone(), false, w, cx)
        });
        assert!(toasts(cx, &o).is_empty());
        let root = o.proj();
        act(cx, &o, |s, w, cx| {
            s.set_folder_trust(root.clone(), true, w, cx)
        });
        save(cx, &o);
        asked(cx, &o);
        // Another window answers: a press here only closes.
        let root = o.proj();
        cx.update(|cx| {
            let json = Answer::Off.to_json().unwrap();
            let state = &o.shell.read(cx).state;
            state.save_project_formatter(&root, &json).unwrap();
        });
        choose(cx, &o, &root, YES);
        settle(cx);
        assert!(toasts(cx, &o).is_empty());
        assert_eq!(answer(cx, &o), Some(Answer::Off));
        assert!(runs(&o).is_empty());

        // Trust taken away in the database alone still counts.
        agree(cx, &o, &[Formatter::Prettier]);
        cx.update(|cx| {
            let state = &o.shell.read(cx).state;
            state.set_trusted(&root, false).unwrap();
        });
        save(cx, &o);
        settle(cx);
        assert!(runs(&o).is_empty());
        assert_eq!(disk(&o, "a.ts"), "a  b\n");
    }

    /// R13: the folder's answer, the worktree's program.
    #[gpui_kit::test]
    fn a_worktree_uses_the_answer_of_its_folder(cx: &mut TestAppContext) {
        let o = agreed(cx, settings(), TIDY);
        let tree = canonical(o.dir.path()).join("tree");
        put(&o, &[(".gitignore", "node_modules\n")]);
        git(&o.proj(), &["init", "-q"]);
        git(&o.proj(), &["add", "-A"]);
        git(&o.proj(), &["commit", "-q", "-m", "one"]);
        let add = ["worktree", "add", "-q", tree.to_str().unwrap()];
        git(&o.proj(), &add);
        act(cx, &o, |s, w, cx| s.sync_git(w, cx));
        let read = || std::fs::read_to_string(tree.join("a.ts")).unwrap();
        open(cx, &o, tree.join("a.ts").to_str().unwrap());
        save(cx, &o);
        wait(cx, "the message", |cx| !toasts(cx, &o).is_empty());
        assert_eq!(
            message(cx, &o).1,
            "Prettier is not installed in this project"
        );
        assert_eq!(read(), "a  b\n");
        install(&o, &tree, "prettier", TIDY);
        save(cx, &o);
        wait(cx, "the format", |_| read() == "a b\n");

        // A file outside every folder has none.
        let bases = |cx: &mut TestAppContext, file: PathBuf| {
            cx.update(|cx| o.shell.read(cx).formatter_base(&file).cloned())
        };
        assert_eq!(bases(cx, tree.join("a.ts")).unwrap().folder, o.proj());
        assert_eq!(bases(cx, canonical(o.dir.path()).join("x.ts")), None);
    }

    /// US2: whatever it does, the text is on disk and the reason is told.
    #[gpui_kit::test]
    fn a_failure_saves_the_file_and_is_told_once(cx: &mut TestAppContext) {
        let o = agreed(cx, on_save(), "");
        let script = able(Script::default().reply(FORMAT, json!([text_edit(0, 0, 1, "Z")])));
        relaunch(cx, &o, &script);
        received(cx, &script, "textDocument/didOpen", 1);
        let bad = "for file; do :; done; cat > /dev/null; \
                   echo \"[error] $file: SyntaxError: Bad (1:2)\" >&2; exit 2";
        let mut text = String::from("a  b");
        for (stub, why) in [
            (bad, "Prettier: Bad (1:2)"),
            ("cat > /dev/null; exit 3", "Prettier failed"),
            ("cat > /dev/null; printf '\\377'", "Prettier failed"),
            (HANG, "Prettier did not answer in time"),
        ] {
            install(&o, &o.proj(), "prettier", stub);
            let before = runs(&o).len();
            edit(cx, &o, "  x");
            text.push_str("  x");
            let began = Instant::now();
            save(cx, &o);
            wait(cx, why, |_| disk(&o, "a.ts") == format!("{text}\n"));
            assert!(began.elapsed() < Duration::from_millis(2500));
            assert_eq!(runs(&o).len(), before + 1);
            assert_eq!(unsaved(cx, &o), 0);
            let (said, told) = message(cx, &o);
            // The same reason again is not told.
            if !stub.contains("377") {
                assert_eq!(
                    (said.as_str(), told.as_str()),
                    ("Saved without formatting", why)
                );
            }
            cx.executor().advance_clock(Duration::from_secs(6));
            cx.run_until_parked();
        }
        std::fs::remove_dir_all(o.proj().join("node_modules")).unwrap();
        save(cx, &o);
        wait(cx, "the message", |cx| !toasts(cx, &o).is_empty());
        let gone = "Prettier is not installed in this project";
        assert_eq!(message(cx, &o).1, gone);
        let quiet = |cx: &mut TestAppContext| {
            for _ in 0..60 {
                cx.executor().advance_clock(Duration::from_millis(100));
                cx.run_until_parked();
            }
            assert!(toasts(cx, &o).is_empty());
        };
        quiet(cx);
        save(cx, &o);
        wait(cx, "the save", |cx| saves(cx, &o) == 0);
        assert!(toasts(cx, &o).is_empty(), "told once");
        // Formatted, and failed again: told again.
        install(&o, &o.proj(), "prettier", "cat");
        save(cx, &o);
        wait(cx, "the save", |cx| saves(cx, &o) == 0);
        assert!(toasts(cx, &o).is_empty(), "unchanged is no failure");
        std::fs::remove_dir_all(o.proj().join("node_modules")).unwrap();
        save(cx, &o);
        wait(cx, "the message", |cx| !toasts(cx, &o).is_empty());
        assert_eq!(message(cx, &o).1, gone);
        assert!(script.recorder.with(FORMAT).is_empty(), "never the server");
    }

    /// US2.6: only for a file it does not handle, and found out once.
    #[gpui_kit::test]
    fn the_server_formats_what_the_formatter_does_not_handle(cx: &mut TestAppContext) {
        // No output: a kind Prettier does not know.
        let o = agreed(cx, on_save(), "cat > /dev/null");
        let script = able(Script::default().reply(FORMAT, json!([text_edit(0, 0, 1, "Z")])));
        relaunch(cx, &o, &script);
        received(cx, &script, "textDocument/didOpen", 1);
        for asked in 1..=2 {
            save(cx, &o);
            wait(cx, "the save", |cx| saves(cx, &o) == 0);
            assert_eq!(script.recorder.with(FORMAT).len(), asked);
            assert_eq!(runs(&o).len(), 1, "the second save starts no program");
        }
        assert_eq!(disk(&o, "a.ts"), "Z  b\n");
        // The configuration changed: it is tried again.
        put(&o, &[(".prettierrc", "{ \"plugins\": [] }")]);
        install(&o, &o.proj(), "prettier", TIDY);
        save(cx, &o);
        wait(cx, "the format", |_| disk(&o, "a.ts") == "Z b\n");
        assert_eq!(script.recorder.with(FORMAT).len(), 2);
    }

    /// FR-009, SC-004: more files than run at a time, and all are written.
    #[gpui_kit::test]
    fn save_all_formats_many_files(cx: &mut TestAppContext) {
        let o = agreed(cx, settings(), TIDY);
        // Each run notes how many there are beside it.
        let at_once = o.dir.path().join("at-once");
        std::fs::create_dir(&at_once).unwrap();
        let count = format!(
            "cd '{}'; touch $$; ls | grep -v most | wc -l >> most; sleep 0.05; rm $$; {TIDY}",
            at_once.display()
        );
        install(&o, &o.proj(), "prettier", &count);
        let names: Vec<String> = (0..9).map(|n| format!("f{n}.ts")).collect();
        for name in &names {
            put(&o, &[(name, "a  b\n")]);
            open(cx, &o, name);
            edit(cx, &o, "  c");
        }
        run(cx, &o, SaveAll);
        assert_eq!(saves(cx, &o), 1);
        wait(cx, "the saves", |cx| unsaved(cx, &o) == 0);
        for name in &names {
            assert_eq!(disk(&o, name), "a b c\n");
        }
        assert_eq!(runs(&o).len(), names.len());
        let most = std::fs::read_to_string(at_once.join("most")).unwrap();
        let most = most.lines().map(|n| n.trim().parse::<usize>().unwrap());
        assert!(most.max().unwrap() <= crate::formatting::FORMATTERS);
        assert!(toasts(cx, &o).is_empty());
    }

    /// Every way to end the wait writes the file once and stops the program.
    #[gpui_kit::test]
    fn ending_the_wait_writes_the_file_and_stops_the_program(cx: &mut TestAppContext) {
        let o = agreed(cx, settings(), "");
        let pid = o.dir.path().join("pid");
        let hang = format!("echo $$ > '{}'\nsleep 30", pid.display());
        install(&o, &o.proj(), "prettier", &hang);
        let mut text = String::from("a  b");
        let mut begin = |cx: &mut TestAppContext| {
            std::fs::remove_file(&pid).ok();
            edit(cx, &o, "  x");
            text.push_str("  x");
            save(cx, &o);
            wait(cx, "the program", |_| {
                std::fs::read_to_string(&pid).is_ok_and(|p| p.ends_with('\n'))
            });
            assert_eq!(saves(cx, &o), 1);
            format!("{text}\n")
        };
        let ended = |cx: &mut TestAppContext, text: &str| {
            assert_eq!(disk(&o, "a.ts"), text);
            assert_eq!(saves(cx, &o), 0);
            let id = std::fs::read_to_string(&pid).unwrap();
            wait(cx, "the end of the program", |_| {
                let alive = std::process::Command::new("kill")
                    .args(["-0", id.trim()])
                    .stderr(std::process::Stdio::null())
                    .status();
                !alive.unwrap().success()
            });
        };
        let text = begin(cx);
        // A second save waits with the first.
        save(cx, &o);
        assert_eq!(saves(cx, &o), 1);
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        assert_eq!(label(cx, o.window, "status-waiting"), "Formatting\u{2026}");
        click(cx, o.window, "status-waiting-cancel");
        ended(cx, &text);

        let text = begin(cx);
        run(cx, &o, SaveWithoutFormatting);
        ended(cx, &text);

        let text = begin(cx);
        let id = act(cx, &o, |s, _, _| s.active_doc().unwrap());
        act(cx, &o, |s, w, cx| s.request_close(id, w, cx));
        ended(cx, &text);

        open(cx, &o, "a.ts");
        let text = begin(cx);
        assert!(act(cx, &o, |s, w, cx| s.close_requested(w, cx)));
        ended(cx, &text);
        assert!(toasts(cx, &o).is_empty());
    }

    /// US2.2: the text as it now is gets saved.
    #[gpui_kit::test]
    fn a_file_edited_meanwhile_is_saved_as_it_is(cx: &mut TestAppContext) {
        let o = agreed(cx, settings(), "");
        let go = o.dir.path().join("go");
        let slow = format!(
            "while [ ! -e '{}' ]; do sleep 0.01; done; {TIDY}",
            go.display()
        );
        install(&o, &o.proj(), "prettier", &slow);
        save(cx, &o);
        edit(cx, &o, "  c");
        std::fs::write(&go, "").unwrap();
        wait(cx, "the save", |_| disk(&o, "a.ts") == "a  b  c\n");
        assert_eq!(unsaved(cx, &o), 0);
        assert_eq!(
            message(cx, &o),
            (
                "Saved without formatting".into(),
                "The file changed meanwhile".into()
            )
        );
    }

    /// US4, with no server.
    #[gpui_kit::test]
    fn format_document_gives_what_a_save_gives(cx: &mut TestAppContext) {
        let o = prettier(cx, settings(), TIDY);
        assert!(!can(cx, &o, &FormatDocument), "not answered");
        agree(cx, &o, &[Formatter::Prettier]);
        run(cx, &o, FormatDocument);
        wait(cx, "the format", |cx| shown(cx, &o).0 == "a b\n");
        assert_eq!(disk(&o, "a.ts"), "a  b\n");
        assert_eq!(unsaved(cx, &o), 1);
        run(cx, &o, Undo);
        assert_eq!(shown(cx, &o).0, "a  b\n");

        install(
            &o,
            &o.proj(),
            "prettier",
            "cat > /dev/null; echo Bad >&2; exit 2",
        );
        for _ in 0..2 {
            run(cx, &o, FormatDocument);
            wait(cx, "the message", |cx| !toasts(cx, &o).is_empty());
            let told = ("Not formatted".to_owned(), "Prettier: Bad".to_owned());
            assert_eq!(message(cx, &o), told, "each time it is asked for");
            for _ in 0..60 {
                cx.executor().advance_clock(Duration::from_millis(100));
                cx.run_until_parked();
            }
        }
        assert_eq!(shown(cx, &o).0, "a  b\n");

        install(&o, &o.proj(), "prettier", HANG);
        let before = runs(&o).len();
        run(cx, &o, FormatDocument);
        wait(cx, "the program", |_| runs(&o).len() > before);
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        click(cx, o.window, "status-waiting-cancel");
        settle(cx);
        assert!(!present(cx, o.window, "status-waiting"));
        assert_eq!(shown(cx, &o).0, "a  b\n");
        assert!(toasts(cx, &o).is_empty());
        open(cx, &o, "a.txt");
        assert!(!can(cx, &o, &FormatDocument), "not a kind of its files");
    }

    #[gpui_kit::test]
    fn format_document_asks_the_server_only_when_no_formatter_is_for_it(cx: &mut TestAppContext) {
        let o = agreed(cx, settings(), "cat > /dev/null; exit 2");
        let script = able(Script::default().reply(FORMAT, json!([text_edit(0, 0, 1, "Z")])));
        relaunch(cx, &o, &script);
        wait(cx, "the server", |cx| can(cx, &o, &FormatDocument));
        received(cx, &script, "textDocument/didOpen", 1);
        run(cx, &o, FormatDocument);
        wait(cx, "the message", |cx| !toasts(cx, &o).is_empty());
        assert!(script.recorder.with(FORMAT).is_empty(), "it failed");
        let root = o.proj();
        act(cx, &o, |s, w, cx| {
            s.save_formatter(&root, &Answer::Off, w, cx)
        });
        run(cx, &o, FormatDocument);
        wait(cx, "the server's format", |cx| shown(cx, &o).0 == "Z  b\n");
    }

    /// General for the test's folder, once its formatters were found.
    fn general(cx: &mut TestAppContext, o: &Opened) {
        act(cx, o, |s, _, _| s.formatters.row = None);
        click(cx, o.window, "title-settings");
        click(cx, o.window, "general-scope-folder-0");
        wait(cx, "the row", |cx| {
            cx.update(|cx| o.shell.read(cx).formatters.row.is_some())
        });
        with(cx, o.window, |_, _| {});
    }

    fn row(cx: &mut TestAppContext, o: &Opened) -> (String, String) {
        (
            label(cx, o.window, "general-row-formatter"),
            label(cx, o.window, "general-project-formatter"),
        )
    }

    fn pick(cx: &mut TestAppContext, o: &Opened, at: usize) {
        click(cx, o.window, "general-project-formatter");
        click(cx, o.window, &format!("select-row-{at}"));
    }

    /// US3.1, US3.2, US3.3.
    #[gpui_kit::test]
    fn settings_shows_and_changes_the_answer(cx: &mut TestAppContext) {
        let o = prettier(cx, settings(), TIDY);
        put(&o, &[("biome.json", "{}")]);
        save(cx, &o);
        asked(cx, &o);
        let user = user_text(&o);
        click(cx, o.window, "title-settings");
        for scope in ["general-scope-user", "general-scope-workspace"] {
            if present(cx, o.window, scope) {
                click(cx, o.window, scope);
                assert!(!present(cx, o.window, "general-row-formatter"), "{scope}");
            }
        }
        general(cx, &o);
        let both = "Found: Prettier, Biome".to_owned();
        assert_eq!(row(cx, &o), (both.clone(), "Off".into()));
        assert!(!present(cx, o.window, "general-dot-formatter"));
        assert!(!present(cx, o.window, "general-reset-formatter"));
        pick(cx, &o, 1);
        assert!(choices(cx, &o).is_empty(), "the open question closed");
        let on = ".prettierrc \u{b7} Prettier 3.1.0".to_owned();
        assert_eq!(row(cx, &o), (on, "Prettier".into()));

        // Of two in one place, one can be on. By keyboard.
        with(cx, o.window, |w, cx| {
            let chips = o.shell.read(cx);
            chips
                .selects
                .chip(Select::ProjectFormatter)
                .focus
                .clone()
                .focus(w, cx)
        });
        for key in ["down", "down", "enter"] {
            press(cx, &o, key);
        }
        let none = "biome.json \u{b7} Not installed in this project".to_owned();
        assert_eq!(row(cx, &o), (none, "Biome".into()));
        pick(cx, &o, 0);
        assert_eq!(row(cx, &o), (both, "Off".into()));
        assert_eq!(answer(cx, &o), Some(Answer::Off));
        pick(cx, &o, 1);
        assert_eq!(user_text(&o), user);
        assert!(!o.proj().join(".coris").exists());

        open(cx, &o, "a.ts");
        save(cx, &o);
        wait(cx, "the format", |_| disk(&o, "a.ts") == "a b\n");
        not_asked(cx, &o);
    }

    #[gpui_kit::test]
    fn settings_shows_several_packages_and_none(cx: &mut TestAppContext) {
        let o = bare(cx, settings());
        general(cx, &o);
        let hint = "Prettier, Biome or oxfmt, by their configuration".to_owned();
        assert_eq!(row(cx, &o), (hint, "None found".into()));
        click(cx, o.window, "general-project-formatter");
        assert!(!present(cx, o.window, "select-menu"));

        put(&o, &[("a/.prettierrc", "{}"), ("b/biome.json", "{}")]);
        general(cx, &o);
        pick(cx, &o, 1);
        pick(cx, &o, 2);
        let each = "Each where its configuration is nearest".to_owned();
        assert_eq!(row(cx, &o), (each, "Prettier, Biome".into()));
        pick(cx, &o, 1);
        assert_eq!(row(cx, &o).1, "Biome", "picked again, it is off");
    }

    /// US3.4: trust first; refused, it stays off.
    #[gpui_kit::test]
    fn settings_asks_for_trust_first(cx: &mut TestAppContext) {
        let o = prettier(cx, settings(), TIDY);
        let root = o.proj();
        act(cx, &o, |s, w, cx| s.set_folder_trust(root, false, w, cx));
        general(cx, &o);
        pick(cx, &o, 1);
        click(cx, o.window, "dialog-cancel");
        assert_eq!(row(cx, &o).1, "Off");
        assert_eq!(answer(cx, &o), None);
        pick(cx, &o, 1);
        click(cx, o.window, "dialog-confirm");
        assert_eq!(row(cx, &o).1, "Prettier");
        let trusted = cx.update(|cx| o.shell.read(cx).state.is_trusted(&o.proj()));
        assert!(trusted.unwrap());
    }

    /// A folder that is opened again is asked about again.
    #[gpui_kit::test]
    fn a_folder_that_left_the_workspace_is_forgotten(cx: &mut TestAppContext) {
        let o = prettier(cx, settings(), TIDY);
        save(cx, &o);
        asked(cx, &o);
        let root = o.proj();
        act(cx, &o, |s, w, cx| {
            s.workspace.projects.retain(|p| p.root != root);
            s.sync_git(w, cx);
        });
        assert!(toasts(cx, &o).is_empty());
        assert!(cx.update(|cx| o.shell.read(cx).formatters.asked.is_empty()));
    }
}
