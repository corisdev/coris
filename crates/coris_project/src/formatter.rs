//! The formatter a project brings itself: Prettier, Biome or oxfmt
//! (`specs/086-project-formatters`). It is found by its configuration, by
//! names and data only. [`decide`] says from the folder's trust and the
//! user's answer whether one may run; only what it approved can be run.

mod edits;
mod program;
mod run;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use saphyr::{LoadableYamlNode as _, Yaml};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use edits::edits;
pub use program::version;
pub use run::{Job, Outcome, Stop, prepare};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Formatter {
    Prettier,
    Biome,
    Oxfmt,
}

/// The endings of a JavaScript or TypeScript file.
const SCRIPTS: [&str; 6] = ["js", "mjs", "cjs", "ts", "mts", "cts"];

impl Formatter {
    pub const ALL: [Self; 3] = [Self::Prettier, Self::Biome, Self::Oxfmt];

    pub fn name(self) -> &'static str {
        match self {
            Self::Prettier => "Prettier",
            Self::Biome => "Biome",
            Self::Oxfmt => "oxfmt",
        }
    }

    fn package(self) -> &'static str {
        match self {
            Self::Prettier => "prettier",
            Self::Biome => "@biomejs/biome",
            Self::Oxfmt => "oxfmt",
        }
    }

    /// The kinds of files it is known to format (research R6). Others may be
    /// added by a plugin or the configuration; only a run tells.
    pub fn handles(self, path: &Path) -> bool {
        const ALL: &[&str] = &[
            "js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx", "json", "jsonc", "css", "scss",
            "graphql", "gql", "vue", "md", "yaml", "yml",
        ];
        const NOT_BIOME: &[&str] = &["json5", "less", "html", "mdx", "hbs"];
        const NOT_PRETTIER: &[&str] = &["svelte", "astro"];
        let Some(kind) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        let kind = kind.to_ascii_lowercase();
        let kind = kind.as_str();
        ALL.contains(&kind)
            || (self != Self::Biome && NOT_BIOME.contains(&kind))
            || (self != Self::Prettier && NOT_PRETTIER.contains(&kind))
    }

    /// Whether a file of this name is its configuration (research R7).
    /// `package.json` and `package.yaml` need a look inside.
    fn configured_by(self, name: &str) -> bool {
        match self {
            Self::Prettier => match name.strip_prefix(".prettierrc") {
                Some("") => true,
                Some(ending) => ending.strip_prefix('.').is_some_and(|e| {
                    ["json", "json5", "yaml", "yml", "toml"].contains(&e) || SCRIPTS.contains(&e)
                }),
                None => name
                    .strip_prefix("prettier.config.")
                    .is_some_and(|e| SCRIPTS.contains(&e)),
            },
            Self::Biome => {
                ["biome.json", "biome.jsonc", ".biome.json", ".biome.jsonc"].contains(&name)
            }
            Self::Oxfmt => [
                ".oxfmtrc.json",
                ".oxfmtrc.jsonc",
                "oxfmt.config.ts",
                "oxfmt.config.mts",
            ]
            .contains(&name),
        }
    }
}

/// A configuration in the folder. One per formatter and directory.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Config {
    pub formatter: Formatter,
    /// Relative to the folder.
    pub path: PathBuf,
}

impl Config {
    /// The directory it is in, relative to the folder.
    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new(""))
    }

    pub fn file_name(&self) -> String {
        let name = self.path.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }
}

/// A file in its folder, both as they are once links are followed. A file
/// that is really somewhere else has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    base: PathBuf,
    file: PathBuf,
}

impl Target {
    pub fn new(base: &Path, file: &Path) -> Option<Self> {
        let base = std::fs::canonicalize(base).ok()?;
        let file = std::fs::canonicalize(file).ok()?;
        (file.starts_with(&base) && file != base).then_some(Self { base, file })
    }

    /// The directories from the file's own up to the folder.
    fn dirs(&self) -> impl Iterator<Item = &Path> {
        let up = self.file.ancestors().skip(1);
        up.take_while(|dir| dir.starts_with(&self.base))
    }

    /// The configurations that count for the file, by directory, the nearest
    /// first. Nothing runs.
    pub fn places(&self) -> Vec<Vec<Config>> {
        let found = self.dirs().map(|dir| configs_in(&self.base, dir));
        found.filter(|place| !place.is_empty()).collect()
    }
}

/// The configurations in one directory.
fn configs_in(base: &Path, dir: &Path) -> Vec<Config> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort_unstable();
    let rel = dir.strip_prefix(base).unwrap_or(Path::new(""));
    let named = |formatter: Formatter| {
        let own = names.iter().find(|name| formatter.configured_by(name));
        let package = || {
            names.iter().find(|name| {
                formatter == Formatter::Prettier && package_names_prettier(&dir.join(name))
            })
        };
        let name = own.or_else(package)?;
        dir.join(name).is_file().then(|| Config {
            formatter,
            path: rel.join(name),
        })
    };
    Formatter::ALL.into_iter().filter_map(named).collect()
}

/// `package.json` or `package.yaml` with the key `prettier`.
fn package_names_prettier(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str());
    let read = || std::fs::read_to_string(path).unwrap_or_default();
    match name {
        Some("package.json") => serde_json::from_str::<Value>(&read())
            .is_ok_and(|json| json.get("prettier").is_some_and(|v| !v.is_null())),
        Some("package.yaml") => Yaml::load_from_str(&read()).is_ok_and(|docs| {
            let key = docs.first().and_then(|doc| doc.as_mapping_get("prettier"));
            key.is_some_and(|v| !v.is_null())
        }),
        _ => false,
    }
}

/// Every configuration in the folder, but not in `node_modules` nor in what
/// git ignores. Nothing runs.
pub fn find_all(base: &Path) -> Vec<Config> {
    let Ok(base) = std::fs::canonicalize(base) else {
        return Vec::new();
    };
    let walker = WalkBuilder::new(&base)
        .hidden(false)
        .follow_links(false)
        .parents(false)
        .ignore(false)
        .require_git(false)
        .filter_entry(|e| e.file_name() != ".git" && e.file_name() != "node_modules")
        .build();
    let mut found: Vec<Config> = walker
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_dir()))
        .flat_map(|entry| configs_in(&base, entry.path()))
        .collect();
    found.sort_by(|a, b| (a.dir(), a.formatter).cmp(&(b.dir(), b.formatter)));
    found
}

/// What the user answered for a folder. No answer is no value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// "Not in This Project", or Off in Settings.
    Off,
    On(Agreed),
}

/// Paths are relative to the folder, so they hold in its worktrees too.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agreed {
    agreed: BTreeSet<Formatter>,
    /// The configurations that were there at the first yes, and those agreed
    /// to since: a new one leaves its files to the formatter above it until
    /// the user answers (research R8).
    known: BTreeSet<PathBuf>,
    /// Configurations not to use.
    declined: BTreeSet<PathBuf>,
}

impl Agreed {
    fn uses(&self, config: &Config) -> bool {
        self.agreed.contains(&config.formatter) && !self.declined.contains(&config.path)
    }

    /// Neither agreed to nor declined.
    fn is_open(&self, config: &Config) -> bool {
        !self.agreed.contains(&config.formatter) && !self.declined.contains(&config.path)
    }
}

impl Answer {
    pub fn from_json(json: &str) -> Option<Self> {
        serde_json::from_str(json).ok()
    }

    /// `None` for a path that is not UTF-8.
    pub fn to_json(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// Agreeing to `picked`; what is beside it in the same directory is
    /// declined. `all` is what [`find_all`] found.
    #[must_use]
    pub fn agree(before: Option<Self>, picked: &Config, all: &[Config]) -> Self {
        let mut on = match before {
            Some(Self::On(on)) => on,
            _ => Agreed {
                known: all.iter().map(|c| c.path.clone()).collect(),
                ..Agreed::default()
            },
        };
        on.agreed.insert(picked.formatter);
        on.known.insert(picked.path.clone());
        on.declined.remove(&picked.path);
        let beside = all
            .iter()
            .filter(|c| c.dir() == picked.dir() && c.formatter != picked.formatter);
        on.declined.extend(beside.map(|c| c.path.clone()));
        Self::On(on)
    }

    /// "Keep As It Is": not this configuration.
    #[must_use]
    pub fn keep(self, declined: &Config) -> Self {
        match self {
            Self::On(mut on) => {
                on.declined.insert(declined.path.clone());
                Self::On(on)
            }
            Self::Off => Self::Off,
        }
    }

    /// The row in Settings: `formatter` on or off, everywhere in the folder.
    #[must_use]
    pub fn set(before: Option<Self>, formatter: Formatter, on: bool, all: &[Config]) -> Self {
        let own = all.iter().filter(|c| c.formatter == formatter);
        if on {
            let answer = own.fold(before, |before, c| Some(Self::agree(before, c, all)));
            return answer.unwrap_or(Self::Off);
        }
        let Some(Self::On(mut agreed)) = before else {
            return Self::Off;
        };
        agreed.agreed.remove(&formatter);
        agreed.declined.extend(own.map(|c| c.path.clone()));
        let answer = Self::On(agreed);
        match answer.in_use(all).is_empty() {
            true => Self::Off,
            false => answer,
        }
    }

    /// The formatters that format something in the folder.
    pub fn in_use(&self, all: &[Config]) -> Vec<Formatter> {
        let Self::On(on) = self else {
            return Vec::new();
        };
        let used = |f: &Formatter| all.iter().any(|c| c.formatter == *f && on.uses(c));
        Formatter::ALL.into_iter().filter(used).collect()
    }

    /// Whether some formatter was agreed to that is known for this kind of
    /// file; its configuration is not looked at.
    pub fn may_handle(&self, path: &Path) -> bool {
        matches!(self, Self::On(on) if on.agreed.iter().any(|f| f.handles(path)))
    }
}

/// What to ask the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// "Format with Prettier on save?"
    One(Config),
    /// Several in one directory, and none of them is the one to use.
    Pick(Vec<Config>),
    /// One that the user has not agreed to, beside a formatter that is on.
    New(Config),
}

impl Question {
    pub fn configs(&self) -> &[Config] {
        match self {
            Self::One(config) | Self::New(config) => std::slice::from_ref(config),
            Self::Pick(configs) => configs,
        }
    }
}

/// A configuration whose formatter may run. Only [`decide`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approved(Config);

impl Approved {
    pub fn config(&self) -> &Config {
        &self.0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decision {
    pub run: Option<Approved>,
    pub ask: Option<Question>,
}

/// Whether a formatter may run for `file` and what to ask, from the places
/// of [`Target::places`] (data-model, "Decision").
pub fn decide(
    trusted: bool,
    answer: Option<&Answer>,
    places: &[Vec<Config>],
    file: &Path,
) -> Decision {
    let mut decision = Decision::default();
    if !trusted {
        return decision;
    }
    let on = match answer {
        Some(Answer::Off) => return decision,
        Some(Answer::On(on)) => on,
        None => {
            // Nothing may run to find out whether the file is one of its own.
            let nearest = places.first();
            let place = nearest.filter(|p| p.iter().any(|c| c.formatter.handles(file)));
            decision.ask = place.map(|place| match place.as_slice() {
                [one] => Question::One(one.clone()),
                several => Question::Pick(several.to_vec()),
            });
            return decision;
        }
    };
    for place in places {
        if decision.ask.is_none() {
            let open = place.iter().find(|c| on.is_open(c));
            decision.ask = open
                .filter(|c| c.formatter.handles(file))
                .map(|c| Question::New(c.clone()));
        }
        let usable: Vec<&Config> = place.iter().filter(|c| on.uses(c)).collect();
        match usable.as_slice() {
            [] if place.iter().any(|c| on.known.contains(&c.path)) => break,
            [] => {}
            [one] => {
                decision.run = Some(Approved((*one).clone()));
                break;
            }
            several => {
                let known: Vec<_> = several
                    .iter()
                    .filter(|c| on.known.contains(&c.path))
                    .collect();
                if let [one] = known.as_slice() {
                    decision.run = Some(Approved((**one).clone()));
                }
                decision.ask = Some(Question::Pick(
                    several.iter().map(|c| (*c).clone()).collect(),
                ));
                break;
            }
        }
    }
    decision
}

#[cfg(test)]
mod tests;
