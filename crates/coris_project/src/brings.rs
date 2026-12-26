//! What a folder brings for agents (`specs/091-folder-contents`): the hooks,
//! servers and rules that Claude Code, Codex and Coris itself take from it.
//! The files are read as data; nothing is started. [`judge`] compares what
//! runs with what the user answered.

mod claude;
mod codex;
mod coris;
mod mark;
mod show;

use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use ignore::WalkBuilder;
use serde_json::{Map, Value};

use mark::Hash;

/// Limits of one reading (research R7).
const MAX_FILES: usize = 2_000;
const MAX_FILE: u64 = 1024 * 1024;
const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// How deep commands and subagents are looked for in their folder.
const MAX_DEPTH: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Agent {
    Claude,
    Codex,
    Coris,
}

impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Coris => "Coris",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Hook,
    Server,
    /// Any other program, and settings that may change what runs.
    Program,
    /// Lets the agent do more without asking.
    Allows,
    /// A file that cannot be read, a link out of the folder, or what is
    /// beyond a limit. It counts as something that runs.
    Unread,
    /// Read only: a skill, a command or a subagent.
    Skill,
    /// Read only.
    Instructions,
}

/// One thing a folder brings (`data-model.md`, "Entry"). Its texts are ready
/// to be shown: no value of a variable, nothing invisible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub agent: Agent,
    pub kind: Kind,
    pub name: String,
    pub text: String,
    /// The file as it is shown, relative to the checkout.
    pub place: String,
    pub path: PathBuf,
    /// From 1.
    pub line: u32,
    /// Files of the checkout its command names, relative to it.
    pub scripts: Vec<String>,
    /// Changes with whatever of the entry counts.
    pub mark: String,
    /// The same for an entry and its changed form.
    pub key: String,
}

impl Entry {
    pub fn runs(&self) -> bool {
        !matches!(self.kind, Kind::Skill | Kind::Instructions)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contents {
    pub entries: Vec<Entry>,
    /// The top of the checkout, which `Entry::scripts` are relative to.
    pub root: PathBuf,
    /// Where files that were read through a link of the checkout really are,
    /// relative to it.
    links: Vec<String>,
    /// False when a limit was reached.
    pub whole: bool,
}

impl Contents {
    /// What runs, whichever agent it is for.
    pub fn runs(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.runs())
    }

    /// The same, for one of them.
    pub fn for_agent(&self, agent: Agent) -> impl Iterator<Item = &Entry> {
        let of = move |e: &&Entry| e.agent == agent || e.agent == Agent::Coris;
        self.runs().filter(of)
    }

    /// Another one: an agent that is running has read something else than
    /// what is there now.
    pub fn digest(&self, agent: Agent) -> String {
        let of = |e: &&Entry| e.agent == agent && e.kind != Kind::Instructions;
        let mut marks: Vec<&str> = self.entries.iter().filter(of).map(|e| &*e.mark).collect();
        marks.sort_unstable();
        let mut hash = Hash::default();
        marks.iter().for_each(|mark| hash.add(mark));
        hash.end()
    }
}

/// What the user said to one mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub key: String,
    pub allowed: bool,
}

/// By mark.
pub type Answers = HashMap<String, Answer>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Something has no answer yet.
    Ask,
    /// Everything has one, and something was declined.
    Without,
    Allowed,
}

/// Whether `agent` may start with what the folder brings.
pub fn judge(contents: &Contents, answers: &Answers, agent: Agent) -> Verdict {
    judge_all(contents.for_agent(agent), answers)
}

/// Whether the folder's `.coris/settings.json` may let agents do more.
pub fn coris_allowed(contents: &Contents, answers: &Answers) -> bool {
    let own = contents.runs().filter(|e| e.agent == Agent::Coris);
    judge_all(own, answers) == Verdict::Allowed
}

fn judge_all<'a>(mut entries: impl Iterator<Item = &'a Entry>, answers: &Answers) -> Verdict {
    let mut verdict = Verdict::Allowed;
    let ask = entries.any(|entry| match answers.get(&entry.mark) {
        Some(answer) => {
            if !answer.allowed {
                verdict = Verdict::Without;
            }
            false
        }
        None => true,
    });
    if ask { Verdict::Ask } else { verdict }
}

/// For the question: what of the folder has no answer or was declined.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    pub new: Vec<Entry>,
    /// With the text from before, when it is still known.
    pub changed: Vec<(Entry, Option<String>)>,
    /// Allowed before, and no longer there. Only known with `last`.
    pub gone: Vec<Entry>,
}

/// `last` is what the folder brought when it was last shown or judged here.
pub fn changes(contents: &Contents, answers: &Answers, last: Option<&Contents>) -> Changes {
    let here: HashSet<&str> = contents.runs().map(|e| &*e.mark).collect();
    let allowed = |mark: &str| answers.get(mark).is_some_and(|a| a.allowed);
    // Each entry that is gone explains one change with the same key.
    let mut before: HashMap<&str, usize> = HashMap::new();
    for (mark, answer) in answers {
        if answer.allowed && !here.contains(&**mark) {
            *before.entry(&answer.key).or_default() += 1;
        }
    }
    let mut gone: Vec<&Entry> = last
        .into_iter()
        .flat_map(Contents::runs)
        .filter(|e| !here.contains(&*e.mark) && allowed(&e.mark))
        .collect();
    let mut changes = Changes::default();
    for entry in contents.runs().filter(|e| !allowed(&e.mark)) {
        match before.get_mut(&*entry.key).filter(|left| **left > 0) {
            Some(left) => {
                *left -= 1;
                let old = gone.iter().position(|e| e.key == entry.key);
                let old = old.map(|at| gone.remove(at).text.clone());
                changes.changed.push((entry.clone(), old));
            }
            None => changes.new.push(entry.clone()),
        }
    }
    changes.gone = gone.into_iter().cloned().collect();
    changes
}

/// The files of the checkout that an edit must ask for, beside the settings
/// themselves: the scripts that what runs names, and settings that are links
/// (research R5).
pub fn guarded(contents: &Contents) -> Vec<String> {
    let scripts = contents.runs().flat_map(|e| e.scripts.iter().cloned());
    let mut scripts: Vec<String> = scripts.chain(contents.links.iter().cloned()).collect();
    scripts.sort();
    scripts.dedup();
    scripts
}

/// Folders below `dir` with skills of their own, which Claude Code loads once
/// it works there. Walks the folder: for a background thread. What git
/// ignores is left out.
pub fn find_below(dir: &Path) -> Vec<PathBuf> {
    let Ok(dir) = std::fs::canonicalize(dir) else {
        return Vec::new();
    };
    let walker = WalkBuilder::new(&dir)
        .hidden(false)
        .follow_links(false)
        .ignore(false)
        .require_git(false)
        .filter_entry(|e| e.file_name() != ".git" && e.file_name() != "node_modules")
        .build();
    let mut below: Vec<PathBuf> = walker
        .flatten()
        .filter(|e| e.file_name() == ".claude" && e.depth() > 1)
        .filter(|e| e.path().join("skills").is_dir())
        .filter_map(|e| e.path().parent().map(Path::to_path_buf))
        .collect();
    below.sort();
    below
}

/// Reads what an agent that works in `dir` is given: `folder` is the
/// workspace folder, whose `.coris/settings.json` counts also in its
/// worktrees, and `below` comes from [`find_below`]. Files are read as data;
/// nothing is started and nothing is connected to.
pub fn read(dir: &Path, folder: &Path, below: &[PathBuf]) -> Contents {
    read_in(dir, folder, below, std::env::home_dir().as_deref())
}

/// Only what `.coris/settings.json` of `folder` lets agents do more.
pub fn read_own(folder: &Path) -> Contents {
    let real = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut reader = Reader::new(Checkout::of(&real));
    coris::read(&mut reader, &real);
    reader.end()
}

fn read_in(dir: &Path, folder: &Path, below: &[PathBuf], home: Option<&Path>) -> Contents {
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut reader = Reader::new(Checkout::of(&real(dir)));
    claude::read(&mut reader, below, home);
    codex::read(&mut reader);
    coris::read(&mut reader, &real(folder));
    reader.end()
}

/// Where a session works (research R2).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Checkout {
    dir: PathBuf,
    /// The top of the checkout; `dir` itself outside of git.
    root: PathBuf,
    /// The top of the main checkout; `root` unless that is a worktree.
    main: PathBuf,
    git: bool,
}

impl Checkout {
    fn of(dir: &Path) -> Self {
        let root = dir.ancestors().find(|d| d.join(".git").exists());
        let git = root.is_some();
        let root = root.unwrap_or(dir).to_path_buf();
        let main = main_checkout(&root).unwrap_or_else(|| root.clone());
        Self {
            dir: dir.to_path_buf(),
            root,
            main,
            git,
        }
    }

    /// `dir` and the folders above it, up to the top of the checkout.
    fn up(&self) -> Vec<PathBuf> {
        let within = |d: &&Path| d.starts_with(&self.root);
        let up = self.dir.ancestors().take_while(within);
        up.map(Path::to_path_buf).collect()
    }
}

/// The main checkout of the worktree at `root`, from the two files git keeps
/// for it.
fn main_checkout(root: &Path) -> Option<PathBuf> {
    let link = std::fs::read_to_string(root.join(".git")).ok()?;
    let git_dir = root.join(link.strip_prefix("gitdir:")?.trim());
    let common = std::fs::read_to_string(git_dir.join("commondir")).ok()?;
    let common = std::fs::canonicalize(git_dir.join(common.trim())).ok()?;
    let is_checkout = common.file_name()? == ".git";
    is_checkout.then(|| common.parent().map(Path::to_path_buf))?
}

/// A file that was read.
struct Source {
    agent: Agent,
    path: PathBuf,
    /// As it is shown, and the same in every worktree.
    place: String,
    text: String,
}

/// What [`Reader::add`] makes an entry of.
struct Found<'a> {
    kind: Kind,
    name: &'a str,
    text: &'a str,
    /// What tells it from the others of its file.
    ident: &'a str,
    value: &'a Value,
    /// Words of the file on the way to it, for its line.
    at: &'a [&'a str],
}

struct Reader {
    checkout: Checkout,
    entries: Vec<Entry>,
    files: usize,
    bytes: u64,
    /// The hashes of scripts already read.
    scripts: HashMap<PathBuf, String>,
    lookups: usize,
    links: Vec<String>,
    /// What was not read because of a limit.
    rest: Option<(usize, Hash)>,
}

impl Reader {
    fn new(checkout: Checkout) -> Self {
        Self {
            checkout,
            entries: Vec::new(),
            files: 0,
            bytes: 0,
            scripts: HashMap::new(),
            lookups: 0,
            links: Vec::new(),
            rest: None,
        }
    }

    fn end(mut self) -> Contents {
        let whole = self.rest.is_none();
        if let Some((count, hash)) = self.rest.take() {
            let root = self.checkout.root.clone();
            let text =
                format!("{count} more files were not read. Coris cannot tell what they bring");
            // Every agent may read them.
            for agent in [Agent::Claude, Agent::Codex] {
                self.unread_as(agent, &root, "More files", &text, hash.clone().end());
            }
        }
        Contents {
            entries: self.entries,
            links: self.links,
            root: self.checkout.root,
            whole,
        }
    }

    /// The path without the checkout it is in. One above the checkout stays
    /// whole.
    fn place(&self, path: &Path) -> String {
        let Checkout { root, main, .. } = &self.checkout;
        let rel = path.strip_prefix(root).or_else(|_| path.strip_prefix(main));
        rel.unwrap_or(path).to_string_lossy().into_owned()
    }

    fn inside(&self, real: &Path) -> bool {
        real.starts_with(&self.checkout.root) || real.starts_with(&self.checkout.main)
    }

    /// Reads a file that agents read by itself. `None` when it is not there,
    /// or an entry says why it was not read.
    fn file(&mut self, agent: Agent, path: &Path) -> Option<Source> {
        let real = match std::fs::canonicalize(path) {
            Ok(real) => real,
            Err(_) if std::fs::symlink_metadata(path).is_err() => return None,
            Err(e) => {
                self.unread(agent, path, &e.to_string(), &e.to_string());
                return None;
            }
        };
        let meta = std::fs::metadata(&real).ok()?;
        // A file above the checkout may lead anywhere beside itself.
        let above = !self.inside(path) && path.parent().is_some_and(|p| real.starts_with(p));
        if !self.inside(&real) && !above {
            let text = format!("A link to {}. Coris does not read it", real.display());
            self.unread(agent, path, &text, &stamp(&real, &meta));
            return None;
        }
        if !meta.is_file() {
            self.unread(agent, path, "Not a file", "not a file");
            return None;
        }
        if meta.len() > MAX_FILE {
            let text = "Larger than 1 MB. Coris cannot tell what it brings";
            self.unread(agent, path, text, &stamp(&real, &meta));
            return None;
        }
        if !self.take(&real, &meta) {
            return None;
        }
        let text = match std::fs::read(&real).map(String::from_utf8) {
            Ok(Ok(text)) => text,
            Ok(Err(e)) => {
                let mark = Hash::of(e.as_bytes());
                self.unread(agent, path, "It cannot be read", &mark);
                return None;
            }
            Err(e) => {
                self.unread(agent, path, &e.to_string(), &stamp(&real, &meta));
                return None;
            }
        };
        let place = self.place(path);
        let real = self.place(&real);
        if real != place {
            self.links.push(real);
        }
        Some(Source {
            agent,
            place,
            path: path.to_path_buf(),
            text: text
                .strip_prefix('\u{feff}')
                .map(str::to_owned)
                .unwrap_or(text),
        })
    }

    /// Whether there is room for one more file.
    fn take(&mut self, path: &Path, meta: &Metadata) -> bool {
        if self.files < MAX_FILES && self.bytes + meta.len() <= MAX_BYTES {
            self.files += 1;
            self.bytes += meta.len();
            return true;
        }
        self.beyond(path, meta);
        false
    }

    fn beyond(&mut self, path: &Path, meta: &Metadata) {
        let place = self.place(path);
        let (count, hash) = self.rest.get_or_insert_default();
        *count += 1;
        hash.add(&place);
        hash.add(&stamp(Path::new(""), meta));
    }

    /// The names in a folder, sorted. A folder that is a link out of the
    /// checkout is an entry of its own.
    fn names(&mut self, agent: Agent, dir: &Path) -> Vec<String> {
        let Ok(real) = std::fs::canonicalize(dir) else {
            return Vec::new();
        };
        // Above the checkout there is nothing to stay in.
        if self.inside(dir) && !self.inside(&real) {
            let text = format!("A link to {}. Coris does not read it", real.display());
            self.unread(agent, dir, &text, &real.to_string_lossy());
            return Vec::new();
        }
        let entries = std::fs::read_dir(real).into_iter().flatten().flatten();
        let names = entries.map(|e| e.file_name().to_string_lossy().into_owned());
        let mut names: Vec<String> = names.collect();
        names.sort();
        names
    }

    /// The files that end with `ending` in `dir` and below, sorted.
    fn files_in(&mut self, agent: Agent, dir: &Path, ending: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        self.collect(agent, dir, ending, 0, &mut found);
        found
    }

    fn collect(
        &mut self,
        agent: Agent,
        dir: &Path,
        ending: &str,
        depth: usize,
        found: &mut Vec<PathBuf>,
    ) {
        for name in self.names(agent, dir) {
            let path = dir.join(&name);
            if path.is_dir() {
                match depth < MAX_DEPTH {
                    true => self.collect(agent, &path, ending, depth + 1, found),
                    false => {
                        if let Ok(meta) = std::fs::metadata(&path) {
                            self.beyond(&path, &meta);
                        }
                    }
                }
            } else if name.ends_with(ending) {
                found.push(path);
            }
        }
    }

    fn add(&mut self, source: &Source, found: Found) {
        let Found {
            kind,
            name,
            text,
            ident,
            value,
            at,
        } = found;
        let mut hash = Hash::default();
        hash.add(source.agent.name());
        hash.add(&format!("{kind:?}"));
        hash.add(&source.place);
        hash.add(ident);
        let key = hash.clone().end();
        hash.value(value);
        let mut scripts = Vec::new();
        if !matches!(kind, Kind::Allows | Kind::Skill | Kind::Instructions) {
            for (place, script) in self.scripts_of(source, value) {
                hash.add(&place);
                hash.add(&script);
                scripts.push(place);
            }
        }
        self.entries.push(Entry {
            agent: source.agent,
            kind,
            name: show::plain(name),
            text: show::plain(text),
            place: show::plain(&source.place),
            path: source.path.clone(),
            line: show::line(&source.text, at),
            scripts,
            mark: hash.end(),
            key,
        });
    }

    fn unread(&mut self, agent: Agent, path: &Path, text: &str, mark: &str) {
        let name = self.place(path);
        self.unread_as(agent, path, &name, text, mark.to_owned());
    }

    fn unread_as(&mut self, agent: Agent, path: &Path, name: &str, text: &str, mark: String) {
        let source = Source {
            agent,
            place: self.place(path),
            path: path.to_path_buf(),
            text: String::new(),
        };
        let found = Found {
            kind: Kind::Unread,
            name,
            text,
            ident: "",
            value: &Value::String(mark),
            at: &[],
        };
        // Its text names no script of the folder.
        self.add(&source, found);
    }

    /// A file with a format of its own that does not read as such.
    fn broken(&mut self, source: &Source) {
        let text = "It cannot be read. Coris cannot tell what it brings";
        let mark = Hash::of(source.text.as_bytes());
        self.unread(source.agent, &source.path, text, &mark);
    }

    /// The object of a JSON file; an entry says so when it is not one.
    fn json(&mut self, agent: Agent, path: &Path) -> Option<(Source, Map<String, Value>)> {
        let source = self.file(agent, path)?;
        if source.text.trim().is_empty() {
            return None;
        }
        match serde_json::from_str(&source.text) {
            Ok(Value::Object(map)) => Some((source, map)),
            _ => {
                self.broken(&source);
                None
            }
        }
    }

    /// The hooks of a settings file or front matter, one entry for each.
    /// `of` stands before the event, for those of a skill.
    fn hooks(&mut self, source: &Source, of: &str, hooks: &Value) {
        let Value::Object(events) = hooks else {
            return self.setting(source, Kind::Hook, &format!("{of}hooks"), hooks);
        };
        for (event, groups) in events {
            let name = format!("{of}{event}");
            let Some(groups) = groups.as_array() else {
                self.setting(source, Kind::Hook, &name, groups);
                continue;
            };
            for group in groups {
                let Some(handlers) = group["hooks"].as_array() else {
                    self.setting(source, Kind::Hook, &name, group);
                    continue;
                };
                let matcher = group["matcher"].as_str().filter(|m| !m.is_empty());
                let name = match matcher {
                    Some(matcher) => format!("{name} ({matcher})"),
                    None => name.clone(),
                };
                let mut around = group.clone();
                around["hooks"] = Value::Null;
                for handler in handlers {
                    let text = show::command(handler);
                    self.add(
                        source,
                        Found {
                            kind: Kind::Hook,
                            name: &name,
                            text: &text,
                            ident: &name,
                            value: &serde_json::json!([around, handler]),
                            at: &["hooks", event, &text],
                        },
                    );
                }
            }
        }
    }

    /// The servers of a map from name to server.
    fn servers(&mut self, source: &Source, of: &str, servers: &Value) {
        let Value::Object(servers) = servers else {
            return self.setting(source, Kind::Server, &format!("{of}servers"), servers);
        };
        for (name, server) in servers {
            // Turned off, it does not start; turned on, it is a change.
            if server["enabled"] == false {
                continue;
            }
            self.server(source, &format!("{of}{name}"), name, server);
        }
    }

    fn server(&mut self, source: &Source, name: &str, at: &str, server: &Value) {
        self.add(
            source,
            Found {
                kind: Kind::Server,
                name,
                text: &show::server(server),
                ident: name,
                value: server,
                at: &[at],
            },
        );
    }

    /// A setting under its own name, with its value.
    fn setting(&mut self, source: &Source, kind: Kind, name: &str, value: &Value) {
        let last = name.rsplit(['.', ' ']).next().unwrap_or(name);
        self.add(
            source,
            Found {
                kind,
                name,
                text: &show::value(last, value),
                ident: name,
                value,
                at: &[last],
            },
        );
    }

    /// One entry for each child of a setting that is a table.
    fn settings(&mut self, source: &Source, kind: Kind, name: &str, value: &Value) {
        match value {
            Value::Object(children) => {
                for (child, value) in children {
                    // The parent decides whether the value may be shown.
                    let text = match show::is_secret(name) {
                        true => "***".to_owned(),
                        false => show::value(child, value),
                    };
                    self.add(
                        source,
                        Found {
                            kind,
                            name: &format!("{name} {child}"),
                            text: &text,
                            ident: &format!("{name} {child}"),
                            value,
                            at: &[name, child],
                        },
                    );
                }
            }
            _ => self.setting(source, kind, name, value),
        }
    }

    /// One entry for each rule of a list.
    fn rules(&mut self, source: &Source, name: &str, rules: &Value) {
        let Value::Array(rules) = rules else {
            return self.setting(source, Kind::Allows, name, rules);
        };
        for rule in rules {
            let text = show::value("", rule);
            self.add(
                source,
                Found {
                    kind: Kind::Allows,
                    name,
                    text: &text,
                    // Another rule is a new one, not a changed one.
                    ident: &format!("{name} {rule}"),
                    value: rule,
                    at: &[name.rsplit('.').next().unwrap_or(name), &text],
                },
            );
        }
    }

    /// Text for the agent.
    fn instructions(&mut self, agent: Agent, path: &Path) {
        if !path.is_file() {
            return;
        }
        // Only its place counts, so a link or a large one is no matter.
        self.entries.push(Entry {
            agent,
            kind: Kind::Instructions,
            name: show::plain(&self.place(path)),
            text: String::new(),
            place: show::plain(&self.place(path)),
            path: path.to_path_buf(),
            line: 1,
            scripts: Vec::new(),
            mark: String::new(),
            key: String::new(),
        });
    }
}

/// What a file is known by when it is not read.
fn stamp(path: &Path, meta: &Metadata) -> String {
    let time = meta.modified().ok();
    let time = time.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    let time = time.unwrap_or_default().as_nanos();
    format!("{} {} {time}", path.display(), meta.len())
}

#[cfg(test)]
mod tests;
