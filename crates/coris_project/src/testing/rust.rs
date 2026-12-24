//! Rust tests: the packages and targets of the manifests, the modules their
//! files declare, and the functions with a test attribute (`077` research R2).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use toml::{Table, Value};
use tree_sitter::{Node, Parser};

use super::{Found, Item, ItemKind, Package, Raw, RawKind, Source, Target, TargetKind, Tool};
use super::{plain, prune};

/// Modules in modules, at most.
const DEPTH: usize = 64;
/// Modules in files of their own that one target may have. Two files that
/// each declare the next one twice would never end.
const MODULES: usize = 20_000;

/// The tests and modules of one file.
pub(super) fn parse(_: &Path, text: &str) -> Vec<Raw> {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .is_err()
    {
        return Vec::new();
    }
    match parser.parse(text, None) {
        Some(tree) => items(tree.root_node(), text, 0),
        None => Vec::new(),
    }
}

#[derive(Default)]
struct Attributes {
    test: bool,
    ignored: bool,
    /// Its cases have names of their own, under the function's.
    cases: bool,
    path: Option<String>,
}

impl Attributes {
    fn read(&mut self, node: Node, text: &str) {
        let Some(attribute) = node.named_child(0) else {
            return;
        };
        let Some(path) = attribute.named_child(0) else {
            return;
        };
        let name = &text[path.byte_range()];
        let last = name.rsplit("::").next().unwrap_or(name).trim();
        self.test |= last.ends_with("test") || last == "test_case";
        self.ignored |= last == "ignore";
        self.cases |= last == "case" || last == "test_case";
        if last == "path"
            && let Some(value) = attribute.child_by_field_name("value")
        {
            let value = &text[value.byte_range()];
            self.path = Some(value.trim_matches('"').to_owned());
        }
    }
}

fn items(parent: Node, text: &str, depth: usize) -> Vec<Raw> {
    let mut out = Vec::new();
    if depth > DEPTH {
        return out;
    }
    let mut attributes = Attributes::default();
    let mut cursor = parent.walk();
    for node in parent.named_children(&mut cursor) {
        match node.kind() {
            "attribute_item" => {
                attributes.read(node, text);
                continue;
            }
            "line_comment" | "block_comment" => continue,
            _ => {}
        }
        let given = std::mem::take(&mut attributes);
        let Some(name) = node.child_by_field_name("name") else {
            continue;
        };
        let raw = |kind, children| Raw {
            name: text[name.byte_range()].trim_start_matches("r#").to_owned(),
            kind,
            line: name.start_position().row as u32 + 1,
            end_line: node.end_position().row as u32 + 1,
            skipped: given.ignored,
            pattern: given.cases.then(|| ".+".to_owned()),
            children,
        };
        match node.kind() {
            "function_item" if given.test => out.push(raw(RawKind::Test, Vec::new())),
            "mod_item" => out.push(match node.child_by_field_name("body") {
                Some(body) => raw(RawKind::Group, items(body, text, depth + 1)),
                None => raw(RawKind::File(given.path.clone()), Vec::new()),
            }),
            _ => {}
        }
    }
    out
}

/// A target as the manifest and the files say.
struct Declared {
    kind: TargetKind,
    program: String,
    file: PathBuf,
    features: Vec<String>,
    /// Built and run with the usual harness.
    runs: bool,
}

fn text<'a>(table: &'a Table, key: &str) -> Option<&'a str> {
    table.get(key).and_then(Value::as_str)
}

fn flag(table: &Table, key: &str) -> bool {
    table.get(key).and_then(Value::as_bool).unwrap_or(true)
}

fn words(table: &Table, key: &str) -> Vec<String> {
    let list = table.get(key).and_then(Value::as_array);
    (list.into_iter().flatten())
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

/// The names Cargo finds in `dir` without being told: `x.rs` and `x/main.rs`.
fn found_in(source: &Source, dir: &Path) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    for file in source.files.keys() {
        let Ok(inside) = file.strip_prefix(dir) else {
            continue;
        };
        let parts: Vec<_> = inside.iter().map(|p| p.to_string_lossy()).collect();
        let name = match parts.as_slice() {
            [file] => file.strip_suffix(".rs").map(str::to_owned),
            [dir, main] if main == "main.rs" => Some(dir.to_string()),
            _ => None,
        };
        if let Some(name) = name {
            found.insert(name, file.clone());
        }
    }
    found
}

fn targets(source: &Source, dir: &Path, manifest: &Table, name: &str) -> Vec<Declared> {
    let package = manifest.get("package").and_then(Value::as_table);
    let auto = |key: &str| package.is_none_or(|p| flag(p, key));
    let mut out = Vec::new();

    let lib = manifest.get("lib").and_then(Value::as_table);
    let file = lib.and_then(|l| text(l, "path")).unwrap_or("src/lib.rs");
    let file = plain(&dir.join(file));
    if source.has(&file) {
        let program = lib.and_then(|l| text(l, "name")).unwrap_or(name);
        out.push(Declared {
            kind: TargetKind::Lib,
            program: program.to_owned(),
            file,
            features: Vec::new(),
            runs: lib.is_none_or(|l| flag(l, "test") && flag(l, "harness")),
        });
    }

    let mut bins = found_in(source, &dir.join("src/bin"));
    let main = dir.join("src/main.rs");
    if source.has(&main) {
        bins.insert(name.to_owned(), main);
    }
    let tests = found_in(source, &dir.join("tests"));
    for (key, auto_key, mut found) in [("bin", "autobins", bins), ("test", "autotests", tests)] {
        let kind = match key {
            "bin" => TargetKind::Bin,
            _ => TargetKind::Test,
        };
        let declared = manifest.get(key).and_then(Value::as_array);
        let mut listed = Vec::new();
        for table in declared.into_iter().flatten().filter_map(Value::as_table) {
            let Some(name) = text(table, "name") else {
                continue;
            };
            let file = match text(table, "path") {
                Some(path) => Some(plain(&dir.join(path))),
                None => found.get(name).cloned(),
            };
            let Some(file) = file.filter(|f| source.has(f)) else {
                continue;
            };
            found.retain(|_, f| *f != file);
            listed.push(Declared {
                kind: kind(name.to_owned()),
                program: name.to_owned(),
                file,
                features: words(table, "required-features"),
                runs: flag(table, "test") && flag(table, "harness"),
            });
        }
        if auto(auto_key) {
            listed.extend(found.into_iter().map(|(name, file)| Declared {
                kind: kind(name.clone()),
                program: name,
                file,
                features: Vec::new(),
                runs: true,
            }));
        }
        listed.sort_by(|a, b| a.kind.cmp(&b.kind));
        out.extend(listed);
    }
    out.retain(|t| t.runs);
    out
}

/// The workspace a package is in: its own directory when there is none. Only
/// manifests above it are read.
fn workspace_of(dir: &Path, manifest: &Table) -> PathBuf {
    if manifest.contains_key("workspace") {
        return dir.to_path_buf();
    }
    let package = manifest.get("package").and_then(Value::as_table);
    if let Some(told) = package.and_then(|p| text(p, "workspace")) {
        return plain(&dir.join(told));
    }
    for above in dir.ancestors().skip(1) {
        let Ok(text) = std::fs::read_to_string(above.join("Cargo.toml")) else {
            continue;
        };
        let table: Option<Table> = text.parse().ok();
        let Some(workspace) = (table.as_ref())
            .and_then(|t| t.get("workspace"))
            .and_then(Value::as_table)
        else {
            continue;
        };
        let excluded = words(workspace, "exclude");
        if excluded.iter().any(|e| dir.starts_with(above.join(e))) {
            break;
        }
        return above.to_path_buf();
    }
    dir.to_path_buf()
}

pub(super) fn packages(source: &mut Source) -> Vec<Found> {
    let mut out = Vec::new();
    for manifest_file in source.named("Cargo.toml") {
        let Some(manifest) = source.text(&manifest_file) else {
            continue;
        };
        let Ok(manifest) = manifest.parse::<Table>() else {
            source.unread.insert(manifest_file);
            continue;
        };
        let package = manifest.get("package").and_then(Value::as_table);
        let Some(name) = package.and_then(|p| text(p, "name")).map(str::to_owned) else {
            continue;
        };
        let dir = manifest_file
            .parent()
            .unwrap_or(Path::new(""))
            .to_path_buf();
        let declared = targets(source, &dir, &manifest, &name);
        let mut mounts = Vec::new();
        let mut targets = Vec::new();
        for target in declared {
            let mut reached = Vec::new();
            let mut items = tree(source, &target.file, &mut reached);
            let at = targets.len();
            prune(&mut items);
            // One without tests stays: a macro may make some.
            mounts.extend(reached.into_iter().map(|(file, path)| (file, at, path)));
            targets.push(Target {
                kind: target.kind,
                file: source.root.join(&target.file).into(),
                program: target.program.replace('-', "_"),
                features: target.features,
                items,
            });
        }
        if targets.is_empty() {
            continue;
        }
        let dir = plain(&source.root.join(dir));
        let base = workspace_of(&dir, &manifest);
        let run_dir = match base.starts_with(source.root) {
            true => base.clone(),
            false => dir.clone(),
        };
        let package = Package {
            name,
            dir,
            tool: Tool::Cargo,
            run_dir,
            base,
            targets,
        };
        out.push((package, mounts));
    }
    out
}

/// A module's file that is still to be read into the tree.
struct Open {
    file: PathBuf,
    /// Where the files of its own modules are.
    dir: PathBuf,
    path: Vec<String>,
}

/// The items of a target, through the files its modules are in. `reached`
/// gets each file with its module path.
fn tree(source: &mut Source, root: &Path, reached: &mut Vec<(PathBuf, Vec<String>)>) -> Vec<Item> {
    // Read level by level, so that each level is parsed on several threads.
    let mut levels = vec![Open {
        file: root.to_path_buf(),
        dir: root.parent().unwrap_or(Path::new("")).to_path_buf(),
        path: Vec::new(),
    }];
    let mut files: BTreeMap<Vec<String>, (PathBuf, PathBuf)> = BTreeMap::new();
    for _ in 0..DEPTH {
        if levels.is_empty() {
            break;
        }
        let names: Vec<PathBuf> = levels.iter().map(|o| o.file.clone()).collect();
        source.parse(&names, parse);
        let mut next = Vec::new();
        for open in levels {
            if files.len() >= MODULES {
                break;
            }
            // A file that declares itself would never end.
            let above = |file: &Path| {
                (0..open.path.len())
                    .filter_map(|n| files.get(&open.path[..n]))
                    .any(|(f, _)| f == file)
            };
            if above(&open.file) {
                continue;
            }
            if let Some((_, raw)) = source.parsed.get(&open.file).cloned() {
                declared(
                    source,
                    &open,
                    &raw,
                    &open.dir,
                    &mut open.path.clone(),
                    &mut next,
                );
            }
            reached.push((open.file.clone(), open.path.clone()));
            files.insert(open.path, (open.file, open.dir));
        }
        levels = next;
    }
    build(source, &files, &[])
}

/// The files that `items` declare as modules.
fn declared(
    source: &Source,
    open: &Open,
    items: &[Raw],
    dir: &Path,
    path: &mut Vec<String>,
    next: &mut Vec<Open>,
) {
    let inline = path.len() > open.path.len();
    for item in items {
        path.push(item.name.clone());
        match &item.kind {
            RawKind::Test => {}
            RawKind::Group => declared(
                source,
                open,
                &item.children,
                &dir.join(&item.name),
                path,
                next,
            ),
            RawKind::File(told) => {
                let found = match told {
                    // From the file's own directory, not its modules'.
                    Some(told) => {
                        let from = match inline {
                            true => dir,
                            false => open.file.parent().unwrap_or(Path::new("")),
                        };
                        let file = plain(&from.join(told));
                        let dir = file.parent().unwrap_or(Path::new("")).to_path_buf();
                        Some((file, dir))
                    }
                    None => {
                        let own = dir.join(&item.name);
                        let mut beside = own.clone().into_os_string();
                        beside.push(".rs");
                        [PathBuf::from(beside), own.join("mod.rs")]
                            .into_iter()
                            .find(|f| source.has(f))
                            .map(|file| (file, own))
                    }
                };
                if let Some((file, dir)) = found.filter(|(f, _)| source.has(f)) {
                    next.push(Open {
                        file,
                        dir,
                        path: path.clone(),
                    });
                }
            }
        }
        path.pop();
    }
}

fn build(
    source: &Source,
    files: &BTreeMap<Vec<String>, (PathBuf, PathBuf)>,
    at: &[String],
) -> Vec<Item> {
    fn fill(
        source: &Source,
        files: &BTreeMap<Vec<String>, (PathBuf, PathBuf)>,
        path: &mut Vec<String>,
        items: &mut [Item],
    ) {
        for item in items {
            path.push(item.name.clone());
            if item.kind == ItemKind::Module {
                if let Some((file, _)) = files.get(path.as_slice()) {
                    item.file = source.root.join(file).into();
                    item.line = 1;
                    item.end_line = 1;
                    item.children = build(source, files, path);
                }
            } else {
                fill(source, files, path, &mut item.children);
            }
            path.pop();
        }
    }
    let Some((file, _)) = files.get(at) else {
        return Vec::new();
    };
    let Some((_, raw)) = source.parsed.get(file) else {
        return Vec::new();
    };
    let shared: Arc<Path> = source.root.join(file).into();
    let mut items: Vec<Item> = raw.iter().map(|r| r.item(&shared)).collect();
    fill(source, files, &mut at.to_vec(), &mut items);
    items
}
