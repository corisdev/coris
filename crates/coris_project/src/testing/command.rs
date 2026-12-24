//! The commands that run exactly what was chosen (`077` research R4, R5).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use regex::{Regex, RegexBuilder};

use super::script::escape;
use super::{FolderTests, Item, Package, Pick, Target, TargetKind, TestId, Tool};
use crate::tasks::fill::Words;
use crate::tasks::npm::json_object;

/// Characters of test names in one command, at most.
const MAX_NAMES: usize = 30_000;

/// The reporters of Coris, as files of its data folder.
const REPORTERS: [(&str, &str); 2] = [
    ("vitest.mjs", include_str!("vitest.mjs")),
    ("jest.cjs", include_str!("jest.cjs")),
];
/// Tells a reporter that Coris listens, and names the command to it.
const RUN_VARIABLE: &str = "CORIS_TEST_RUN";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCommand {
    pub tool: Tool,
    /// For the user to read and copy: with what Coris adds for itself left
    /// out.
    pub shown: String,
    /// For a shell.
    pub script: String,
    pub env: Vec<(String, String)>,
    pub dir: PathBuf,
    /// The known tests it runs.
    pub tests: Vec<TestId>,
    /// The targets it runs, whole or not.
    pub(super) targets: Vec<TestId>,
    /// Names the command in what a reporter writes.
    pub(super) token: String,
}

/// Why something chosen is not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CannotRun {
    /// In this package.
    NotInstalled { tool: Tool, dir: PathBuf },
    /// The version found, and the one needed.
    TooOld {
        tool: Tool,
        version: String,
        needed: u32,
    },
    /// `it.skip`: only a change of the code makes it run.
    SkippedInCode,
}

/// Writes the reporters into `dir`, those that are not there as they should.
pub fn write_reporters(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, text) in REPORTERS {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).is_ok_and(|now| now == text) {
            continue;
        }
        // Another window may read it right now.
        let new = dir.join(format!("{name}.{}", std::process::id()));
        std::fs::write(&new, text)?;
        std::fs::rename(&new, &path)?;
    }
    Ok(())
}

/// The commands that run `picks`, all of one folder, one after another; and
/// why a part of them is not run. `reporters` is where [`write_reporters`]
/// wrote.
pub fn commands(
    folder: &FolderTests,
    picks: &[Pick],
    reporters: &Path,
) -> (Vec<TestCommand>, Option<CannotRun>) {
    let mut out = Vec::new();
    let mut cannot = None;
    cargo(folder, picks, &mut out);
    let mut run_dirs = BTreeSet::new();
    for package in folder.packages.iter().filter(|p| p.tool != Tool::Cargo) {
        if !run_dirs.insert(package.run_dir.clone()) {
            continue;
        }
        if let Err(why) = script(folder, picks, package, reporters, &mut out) {
            cannot.get_or_insert(why);
        }
    }
    (out, cannot)
}

/// What is chosen of one target.
enum Chosen<'a> {
    All,
    Some(Vec<(TestId, &'a Item)>),
}

impl FolderTests {
    /// What `picks` choose of a target; `None` when nothing.
    fn chosen<'a>(&'a self, picks: &[Pick], target: &TestId) -> Option<Chosen<'a>> {
        let mut some = Vec::new();
        for pick in picks {
            match pick {
                Pick::Item(id) if !id.path.is_empty() => {
                    if id.is_in(target)
                        && let Some(item) = self.find(id)
                        && !some.iter().any(|(known, _)| known == id)
                    {
                        some.push((id.clone(), item));
                    }
                }
                pick if pick.holds(target) => return Some(Chosen::All),
                _ => {}
            }
        }
        (!some.is_empty()).then_some(Chosen::Some(some))
    }

    /// Whether `picks` hold all of a package.
    fn whole(&self, picks: &[Pick], package: &Package) -> bool {
        let id = self.target_id(package, &TargetKind::Lib);
        picks.iter().any(|pick| match pick {
            Pick::Folder(root) => *root == id.root,
            Pick::Package(root, dir, tool) => {
                *root == id.root && *dir == id.package && *tool == package.tool
            }
            Pick::Item(_) => false,
        })
    }
}

/// The tests in `items`, each with its id.
fn tests<'a>(id: &TestId, items: &'a [Item], out: &mut Vec<(TestId, &'a Item)>) {
    for item in items {
        let mut path = id.path.clone();
        path.push(item.name.clone());
        let id = id.with(path);
        if item.is_test() && item.children.is_empty() {
            out.push((id.clone(), item));
        }
        tests(&id, &item.children, out);
    }
}

fn of_target(id: &TestId, target: &Target) -> Vec<TestId> {
    let mut out = Vec::new();
    tests(id, &target.items, &mut out);
    out.into_iter().map(|(id, _)| id).collect()
}

/// A part of a Cargo command that names targets.
fn cargo_flag(kind: &TargetKind, words: &mut Words) {
    match kind {
        TargetKind::Lib => words.text(" --lib"),
        TargetKind::Bin(name) => {
            words.text(" --bin ");
            words.value(name);
        }
        TargetKind::Test(name) => {
            words.text(" --test ");
            words.value(name);
        }
        TargetKind::File(_) => {}
    }
}

/// One `cargo test`.
struct CargoRun<'a> {
    dir: &'a Path,
    /// With the targets it asks for; none for all of them.
    packages: Vec<&'a Package>,
    targets: Vec<&'a Target>,
    whole_workspace: bool,
}

impl CargoRun<'_> {
    fn command(
        self,
        folder: &FolderTests,
        exact: bool,
        names: &[String],
        ignored_too: bool,
        tests: Vec<TestId>,
    ) -> TestCommand {
        let mut words = Words::default();
        words.text("cargo test");
        if self.whole_workspace {
            words.text(" --workspace");
        } else {
            for package in &self.packages {
                words.text(" -p ");
                words.value(&package.name);
            }
        }
        match self.targets.is_empty() {
            true => words.text(" --tests"),
            false => (self.targets.iter()).for_each(|t| cargo_flag(&t.kind, &mut words)),
        }
        // Without them Cargo leaves such a target out, or refuses it.
        let one = !self.whole_workspace && self.packages.len() == 1;
        let mut features = BTreeSet::new();
        let mut targets = Vec::new();
        for package in &self.packages {
            for target in &package.targets {
                if !self.targets.is_empty() && !self.targets.contains(&target) {
                    continue;
                }
                targets.push(folder.target_id(package, &target.kind));
                for feature in &target.features {
                    features.insert(match one || feature.contains('/') {
                        true => feature.clone(),
                        false => format!("{}/{feature}", package.name),
                    });
                }
            }
        }
        if !features.is_empty() {
            words.text(" --features ");
            words.value(&features.into_iter().collect::<Vec<_>>().join(","));
        }
        words.text(" --no-fail-fast");
        if !names.is_empty() {
            words.text(" --");
            if ignored_too {
                words.text(" --include-ignored");
            }
            if exact {
                words.text(" --exact");
            }
            for name in names {
                words.text(" ");
                words.value(name);
            }
        }
        TestCommand {
            tool: Tool::Cargo,
            shown: words.shown,
            script: words.script,
            env: words.env,
            dir: self.dir.to_path_buf(),
            tests,
            targets,
            token: String::new(),
        }
    }
}

fn cargo(folder: &FolderTests, picks: &[Pick], out: &mut Vec<TestCommand>) {
    let mut whole: BTreeMap<&Path, Vec<&Package>> = BTreeMap::new();
    for package in folder.packages.iter().filter(|p| p.tool == Tool::Cargo) {
        if picks.iter().any(|p| matches!(p, Pick::Folder(_))) {
            whole.entry(&package.run_dir).or_default().push(package);
        } else if folder.whole(picks, package) {
            let tests = all_tests(folder, &[package]);
            let run = CargoRun {
                dir: &package.run_dir,
                packages: vec![package],
                targets: Vec::new(),
                whole_workspace: false,
            };
            out.push(run.command(folder, false, &[], false, tests));
        } else {
            cargo_package(folder, picks, package, out);
        }
    }
    for (dir, packages) in whole {
        let run = CargoRun {
            dir,
            // Above the folder it would run what is not in it.
            whole_workspace: packages[0].base == dir && packages.len() > 1,
            targets: Vec::new(),
            packages: packages.clone(),
        };
        let tests = all_tests(folder, &packages);
        out.push(run.command(folder, false, &[], false, tests));
    }
}

fn all_tests(folder: &FolderTests, packages: &[&Package]) -> Vec<TestId> {
    let mut out = Vec::new();
    for package in packages {
        for target in &package.targets {
            out.extend(of_target(&folder.target_id(package, &target.kind), target));
        }
    }
    out
}

/// What is chosen of a target of a package, as names for libtest.
struct Names<'a> {
    target: &'a Target,
    /// Full names, for `--exact`.
    exact: Vec<(String, TestId)>,
    /// Beginnings, for the filter that looks for a text in a name.
    wide: Vec<(String, Vec<TestId>)>,
}

fn cargo_package<'a>(
    folder: &'a FolderTests,
    picks: &[Pick],
    package: &'a Package,
    out: &mut Vec<TestCommand>,
) {
    let run = |targets: Vec<&'a Target>| CargoRun {
        dir: &package.run_dir,
        packages: vec![package],
        targets,
        whole_workspace: false,
    };
    let mut all = Vec::new();
    let mut some = Vec::new();
    for target in &package.targets {
        let id = folder.target_id(package, &target.kind);
        match folder.chosen(picks, &id) {
            None => {}
            Some(Chosen::All) => all.push((target, id)),
            Some(Chosen::Some(chosen)) => some.push((target, id, chosen)),
        }
    }
    if !all.is_empty() {
        let tests = all.iter().flat_map(|(t, id)| of_target(id, t)).collect();
        let targets = all.iter().map(|(t, _)| *t).collect();
        out.push(run(targets).command(folder, false, &[], false, tests));
    }

    // One ignored test chosen by itself runs all the same.
    let ignored_too = matches!(picks, [Pick::Item(id)]
        if folder.find(id).is_some_and(|i| i.is_test() && i.skipped));
    let names: Vec<Names> = (some.iter())
        .map(|(target, id, chosen)| names_of(target, id, chosen))
        .collect();

    // Names that a target has too, without having been chosen there, need a
    // command of their own.
    let known: Vec<HashSet<String>> = (some.iter())
        .map(|(target, id, _)| of_target(id, target).iter().map(TestId::name).collect())
        .collect();
    let mixes = names.iter().enumerate().any(|(a, one)| {
        let own: HashSet<&String> = one.exact.iter().map(|(name, _)| name).collect();
        (names.iter().enumerate()).any(|(b, other)| {
            a != b && (other.exact.iter()).any(|(n, _)| known[a].contains(n) && !own.contains(n))
        })
    });
    let groups: Vec<Vec<&Names>> = match mixes {
        true => names.iter().map(|n| vec![n]).collect(),
        false => vec![names.iter().collect()],
    };
    for group in groups {
        let group: Vec<_> = group.into_iter().filter(|n| !n.exact.is_empty()).collect();
        let targets: Vec<_> = group.iter().map(|n| n.target).collect();
        let mut names: Vec<String> = Vec::new();
        let mut tests = Vec::new();
        let mut size = 0;
        for (name, id) in group.iter().flat_map(|n| &n.exact) {
            // One name may stand for a test in two targets.
            let new = !names.contains(name);
            if new && size + name.len() > MAX_NAMES {
                let (names, tests) = (std::mem::take(&mut names), std::mem::take(&mut tests));
                out.push(run(targets.clone()).command(folder, true, &names, ignored_too, tests));
                size = 0;
            }
            if new {
                size += name.len() + 1;
                names.push(name.clone());
            }
            tests.push(id.clone());
        }
        if !names.is_empty() {
            out.push(run(targets).command(folder, true, &names, ignored_too, tests));
        }
    }
    for one in names.iter().filter(|n| !n.wide.is_empty()) {
        let filters: Vec<_> = one.wide.iter().map(|(name, _)| name.clone()).collect();
        let tests = one.wide.iter().flat_map(|(_, ids)| ids.clone()).collect();
        out.push(run(vec![one.target]).command(folder, false, &filters, ignored_too, tests));
    }
}

fn names_of<'a>(target: &'a Target, id: &TestId, chosen: &[(TestId, &'a Item)]) -> Names<'a> {
    let known: Vec<String> = of_target(id, target).iter().map(TestId::name).collect();
    let mut out = Names {
        target,
        exact: Vec::new(),
        wide: Vec::new(),
    };
    for (id, item) in chosen {
        // What begins with it, whose names nobody may know yet: tests made
        // by a macro in a module, and the cases of a test.
        let start = format!("{}::", id.name());
        let only = |known: &[String]| {
            (known.iter()).all(|name| name.starts_with(&start) || !name.contains(&start))
        };
        let mut inside = Vec::new();
        tests(id, &item.children, &mut inside);
        if !item.is_test() && only(&known) {
            let ids = inside.into_iter().map(|(id, _)| id).collect();
            out.wide.push((start, ids));
            continue;
        }
        if item.is_test() && item.children.is_empty() {
            inside.push((id.clone(), item));
        }
        for (id, item) in inside {
            if item.pattern.is_some() {
                out.wide.push((format!("{}::", id.name()), vec![id]));
            } else {
                out.exact.push((id.name(), id));
            }
        }
    }
    out
}

/// The way from `from` to `to`, both in one folder.
fn relative(from: &Path, to: &Path) -> PathBuf {
    let same = (from.components().zip(to.components()))
        .take_while(|(a, b)| a == b)
        .count();
    (from.components().skip(same).map(|_| Component::ParentDir))
        .chain(to.components().skip(same))
        .collect()
}

/// What a tool sees of a path: always with `/`, never like a flag.
fn as_argument(path: &Path) -> String {
    let parts: Vec<_> = path.iter().map(OsStr::to_string_lossy).collect();
    let text = parts.join("/");
    match text.starts_with('-') {
        true => format!("./{text}"),
        false => text,
    }
}

struct Program {
    dir: PathBuf,
    /// As the script names it from there.
    name: String,
}

/// The tool a package has installed: from its own directory up to the
/// folder. Never downloaded.
fn installed(folder: &FolderTests, package: &Package) -> Result<Program, CannotRun> {
    let tool = package.tool;
    let (name, needed) = match tool {
        Tool::Jest => ("jest", 27),
        _ => ("vitest", 3),
    };
    let found = (package.dir.ancestors())
        .take_while(|dir| dir.starts_with(&folder.root))
        .map(|dir| dir.join("node_modules"))
        .find(|modules| modules.join(".bin").join(name).is_file());
    let Some(modules) = found else {
        return Err(CannotRun::NotInstalled {
            tool,
            dir: package.dir.clone(),
        });
    };
    let version = std::fs::read_to_string(modules.join(name).join("package.json")).ok();
    let version = version.and_then(|text| json_object(&text).ok());
    let version = version.as_ref().and_then(|v| v.get("version")?.as_str());
    if let Some(version) = version
        && let Some(major) = version
            .split('.')
            .next()
            .and_then(|v| v.parse::<u32>().ok())
        && major < needed
    {
        return Err(CannotRun::TooOld {
            tool,
            version: version.to_owned(),
            needed,
        });
    }
    let program = relative(&package.run_dir, &modules.join(".bin").join(name));
    Ok(Program {
        dir: package.run_dir.clone(),
        name: as_argument(&program),
    })
}

/// How a tool joins the names of groups and test.
fn separator(tool: Tool) -> &'static str {
    match tool {
        // A space in Vitest 3, ` > ` since 4.
        Tool::Vitest => "( > | )",
        _ => " ",
    }
}

/// The pattern of a test's or group's full name.
fn pattern(tool: Tool, target: &Target, id: &TestId) -> String {
    let mut parts = Vec::new();
    let mut items = &target.items;
    let mut whole = None;
    let mut test = false;
    for name in &id.path {
        let Some(item) = items.iter().find(|i| i.name == *name) else {
            break;
        };
        if test {
            // Made while running: it has its real names, the parts before
            // the first that is made being those of the source.
            let real: Vec<_> = name.split(super::BETWEEN).map(escape).collect();
            let made = made_from(&target.items, &id.path);
            parts.truncate(made);
            whole = Some(real.join(separator(tool)));
            break;
        }
        parts.push(item.pattern.clone().unwrap_or_else(|| escape(name)));
        test = item.is_test();
        items = &item.children;
    }
    parts.extend(whole);
    let end = if test { "$" } else { separator(tool) };
    format!("^{}{end}", parts.join(separator(tool)))
}

/// The first part of `path` that is made while running.
fn made_from(items: &[Item], path: &[String]) -> usize {
    let mut items = items;
    for (at, name) in path.iter().enumerate() {
        match items.iter().find(|i| i.name == *name) {
            Some(item) if item.pattern.is_none() => items = &item.children,
            _ => return at,
        }
    }
    path.len()
}

/// The names a test may have in the tool, to see what a pattern takes.
fn takes(tool: Tool, pattern: &str) -> Option<Regex> {
    // Jest does not look at the case of letters.
    let mut builder = RegexBuilder::new(pattern);
    builder.case_insensitive(tool == Tool::Jest).build().ok()
}

fn script(
    folder: &FolderTests,
    picks: &[Pick],
    first: &Package,
    reporters: &Path,
    out: &mut Vec<TestCommand>,
) -> Result<(), CannotRun> {
    let tool = first.tool;
    let packages: Vec<&Package> = (folder.packages.iter())
        .filter(|p| p.tool == tool && p.run_dir == first.run_dir)
        .collect();
    let mut known: Vec<(TestId, &Target)> = Vec::new();
    for package in &packages {
        for target in &package.targets {
            known.push((folder.target_id(package, &target.kind), target));
        }
    }
    let mut files = Vec::new();
    let mut some = Vec::new();
    let mut skipped = false;
    for (id, target) in &known {
        match folder.chosen(picks, id) {
            None => {}
            Some(Chosen::All) => files.push((id, *target)),
            Some(Chosen::Some(mut chosen)) => {
                chosen.retain(|(_, item)| !item.skipped);
                skipped |= chosen.is_empty();
                if !chosen.is_empty() {
                    some.push((id, *target, chosen));
                }
            }
        }
    }
    if files.is_empty() && some.is_empty() {
        return match skipped {
            true => Err(CannotRun::SkippedInCode),
            false => Ok(()),
        };
    }
    let maker = Maker {
        folder,
        tool,
        program: installed(folder, first)?,
        reporters,
        known: (folder.packages.iter())
            .filter(|p| p.tool != Tool::Cargo)
            .flat_map(|p| p.targets.iter().map(move |t| (p, t)))
            .filter(|(_, target)| target.file.starts_with(&first.run_dir))
            .map(|(package, target)| folder.target_id(package, &target.kind))
            .collect(),
    };
    if !files.is_empty() {
        // Files that nobody found run only when no file is named.
        let nested = folder.packages.iter().any(|p| {
            p.tool != Tool::Cargo
                && p.run_dir != first.run_dir
                && p.run_dir.starts_with(&first.run_dir)
        });
        let whole = !nested && packages.iter().all(|p| folder.whole(picks, p));
        let tests = files.iter().flat_map(|(id, t)| of_target(id, t)).collect();
        let ids: Vec<&TestId> = files.iter().map(|(id, _)| *id).collect();
        out.push(maker.command(&ids, whole, None, tests));
    }

    struct Part<'a> {
        id: &'a TestId,
        target: &'a Target,
        patterns: Vec<String>,
        tests: Vec<TestId>,
    }
    let parts: Vec<Part> = (some.into_iter())
        .map(|(id, target, chosen)| {
            let mut tests_in = Vec::new();
            for (id, item) in &chosen {
                match item.is_test() && item.children.is_empty() {
                    true => tests_in.push(id.clone()),
                    false => {
                        let mut inside = Vec::new();
                        tests(id, &item.children, &mut inside);
                        tests_in.extend(inside.into_iter().map(|(id, _)| id));
                    }
                }
            }
            let patterns = chosen.iter().map(|(id, _)| pattern(tool, target, id));
            Part {
                id,
                target,
                patterns: patterns.collect(),
                tests: tests_in,
            }
        })
        .collect();
    // Together, when the patterns of one file take nothing else in another.
    let apart = parts.iter().any(|one| {
        let own: HashSet<&TestId> = one.tests.iter().collect();
        let left: Vec<String> = (of_target(one.id, one.target).iter())
            .filter(|id| !own.contains(id))
            .map(joined)
            .collect();
        (parts.iter().filter(|other| other.id != one.id))
            .flat_map(|other| &other.patterns)
            .filter_map(|p| takes(tool, p))
            .any(|p| left.iter().any(|name| p.is_match(name)))
    });
    let groups: Vec<Vec<Part>> = match apart {
        true => parts.into_iter().map(|p| vec![p]).collect(),
        false => vec![parts],
    };
    for group in groups.into_iter().filter(|g| !g.is_empty()) {
        let ids: Vec<&TestId> = group.iter().map(|p| p.id).collect();
        let mut patterns: Vec<String> = Vec::new();
        for pattern in group.iter().flat_map(|p| &p.patterns) {
            if !patterns.contains(pattern) {
                patterns.push(pattern.clone());
            }
        }
        let tests: Vec<TestId> = group.iter().flat_map(|p| p.tests.clone()).collect();
        // A long selection is cut as Cargo's is.
        let mut rest = patterns.as_slice();
        while !rest.is_empty() {
            let mut size = 0;
            let fit = (rest.iter())
                .take_while(|p| {
                    size += p.len() + 1;
                    size <= MAX_NAMES
                })
                .count()
                .max(1);
            let (now, later) = rest.split_at(fit);
            let tests = match later.is_empty() && now.len() == patterns.len() {
                true => tests.clone(),
                false => {
                    let taken: Vec<_> = now.iter().filter_map(|p| takes(tool, p)).collect();
                    (tests.iter())
                        .filter(|id| taken.iter().any(|p| p.is_match(&joined(id))))
                        .cloned()
                        .collect()
                }
            };
            out.push(maker.command(&ids, false, Some(&now.join("|")), tests));
            rest = later;
        }
    }
    Ok(())
}

/// A test's name as the tools join it.
fn joined(id: &TestId) -> String {
    id.path.join(" ").replace(super::BETWEEN, " ")
}

struct Maker<'a> {
    folder: &'a FolderTests,
    tool: Tool,
    program: Program,
    reporters: &'a Path,
    /// Every file the tool may find there, also those of other packages.
    known: Vec<TestId>,
}

impl Maker<'_> {
    fn argument(&self, id: &TestId) -> String {
        let TargetKind::File(file) = &id.target else {
            return String::new();
        };
        as_argument(&relative(&self.program.dir, &self.folder.root.join(file)))
    }

    /// `whole`: every file the tool finds, else `files`.
    fn command(
        &self,
        files: &[&TestId],
        whole: bool,
        pattern: Option<&str>,
        tests: Vec<TestId>,
    ) -> TestCommand {
        let mut words = Words::default();
        words.value(&self.program.name);
        let arguments: Vec<String> = files.iter().map(|id| self.argument(id)).collect();
        match self.tool {
            Tool::Jest if !whole => words.text(" --runTestsByPath"),
            Tool::Jest => {}
            _ => words.text(" run"),
        }
        if !whole {
            for file in &arguments {
                words.text(" ");
                words.value(file);
            }
        }
        if self.tool == Tool::Vitest && !whole {
            // A name takes every file whose path has it in it.
            for id in &self.known {
                let other = self.argument(id);
                let taken = arguments.iter().any(|a| {
                    let a = a.strip_prefix("./").unwrap_or(a);
                    other.contains(a)
                });
                if taken && !arguments.contains(&other) {
                    words.text(" --exclude=");
                    words.value(&glob(&other));
                }
            }
        }
        if let Some(pattern) = pattern {
            words.text(" -t ");
            words.value(pattern);
        }
        let (reporter, flag) = match self.tool {
            Tool::Jest => ("jest.cjs", " --reporters="),
            _ => ("vitest.mjs", " --reporter="),
        };
        words.script.push_str(&format!("{flag}default{flag}"));
        words.hidden(&self.reporters.join(reporter).to_string_lossy());
        if self.tool == Tool::Jest {
            words.script.push_str(" --testLocationInResults");
        }
        let token = random();
        words.env.push((RUN_VARIABLE.to_owned(), token.clone()));
        TestCommand {
            tool: self.tool,
            shown: words.shown,
            script: words.script,
            env: words.env,
            dir: self.program.dir.clone(),
            tests,
            targets: files.iter().map(|id| (*id).clone()).collect(),
            token,
        }
    }
}

/// `path` as a pattern for files that matches only it.
fn glob(path: &str) -> String {
    let mut out = String::new();
    for c in path.chars() {
        if "\\*?[]{}()!+@|".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A name no other command has.
fn random() -> String {
    use std::hash::{BuildHasher as _, Hasher as _, RandomState};
    format!("{:016x}", RandomState::new().build_hasher().finish())
}

#[cfg(test)]
mod tests;
