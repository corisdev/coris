//! Tests of Vitest and Jest: the files their usual naming picks, and the
//! calls of `describe`, `it` and `test` in them (`077` research R3).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use tree_sitter::{Node, Parser};

use super::{Found, Package, Raw, RawKind, Source, Target, TargetKind, Tool, prune};
use crate::tasks::npm::json_object;

const ENDINGS: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

/// Nodes in nodes that are looked at, at most.
const DEPTH: usize = 400;

/// Whether the usual naming picks the file: `Some(true)` for one that only
/// Jest takes.
fn test_file(file: &Path) -> Option<bool> {
    let name = file.file_name()?.to_str()?;
    let (stem, ending) = name.rsplit_once('.')?;
    if !ENDINGS.contains(&ending) {
        return None;
    }
    if stem.ends_with(".test") || stem.ends_with(".spec") {
        return Some(false);
    }
    let inside = file.parent()?.iter().any(|dir| dir == "__tests__");
    (inside && !stem.ends_with(".d")).then_some(true)
}

/// A `package.json`: its name, and the tools it depends on.
struct Manifest {
    name: Option<String>,
    vitest: bool,
    jest: bool,
}

fn manifest(text: &str) -> Option<Manifest> {
    let json = json_object(text).ok()?;
    let needs = |tool: &str| {
        ["dependencies", "devDependencies", "optionalDependencies"]
            .iter()
            .any(|key| json.get(*key).is_some_and(|d| d.get(tool).is_some()))
    };
    Some(Manifest {
        name: json.get("name").and_then(Value::as_str).map(str::to_owned),
        vitest: needs("vitest"),
        jest: needs("jest"),
    })
}

pub(super) fn packages(source: &mut Source) -> Vec<Found> {
    let mut manifests = BTreeMap::new();
    for file in source.named("package.json") {
        let read = source.text(&file).and_then(|text| manifest(&text));
        let dir = file.parent().unwrap_or(Path::new("")).to_path_buf();
        match read {
            Some(manifest) => drop(manifests.insert(dir, manifest)),
            None => drop(source.unread.insert(file)),
        }
    }
    // The tool of a directory and where it runs.
    let tool_of = |dir: &Path| {
        dir.ancestors().find_map(|at| {
            let manifest = manifests.get(at)?;
            let config = || {
                (source.files.keys()).any(|f| {
                    f.parent() == Some(at)
                        && (f.file_name().and_then(|n| n.to_str()))
                            .is_some_and(|n| n.starts_with("vitest.config."))
                })
            };
            match (manifest.vitest, manifest.jest) {
                (true, false) => Some((Tool::Vitest, at.to_path_buf())),
                (false, true) => Some((Tool::Jest, at.to_path_buf())),
                (true, true) if config() => Some((Tool::Vitest, at.to_path_buf())),
                (true, true) => Some((Tool::Jest, at.to_path_buf())),
                (false, false) => None,
            }
        })
    };
    let tools: BTreeMap<PathBuf, (Tool, PathBuf)> = (manifests.keys())
        .filter_map(|dir| Some((dir.clone(), tool_of(dir)?)))
        .collect();

    // Files of another naming that a run told of.
    let told: Vec<&PathBuf> = (source.before.iter())
        .flat_map(|before| before.packages.iter().flat_map(|p| &p.targets))
        .filter_map(|target| match &target.kind {
            TargetKind::File(file) => Some(file),
            _ => None,
        })
        .collect();
    let mut by_package: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for file in source.files.keys() {
        let only_jest = match test_file(file) {
            Some(only_jest) => only_jest,
            None if told.contains(&file) => false,
            None => continue,
        };
        let Some(dir) = (file.ancestors().skip(1)).find(|d| manifests.contains_key(*d)) else {
            continue;
        };
        match tools.get(dir) {
            Some((tool, _)) if !only_jest || *tool == Tool::Jest => {}
            _ => continue,
        }
        by_package
            .entry(dir.to_path_buf())
            .or_default()
            .push(file.clone());
    }
    let all: Vec<PathBuf> = by_package.values().flatten().cloned().collect();
    source.parse(&all, parse);

    let mut out = Vec::new();
    for (dir, mut files) in by_package {
        files.sort();
        let (tool, run_dir) = &tools[&dir];
        let mut mounts = Vec::new();
        let targets = (files.into_iter().enumerate())
            .map(|(at, file)| {
                mounts.push((file.clone(), at, Vec::new()));
                let shared: Arc<Path> = source.root.join(&file).into();
                let raw = source.parsed.get(&file).map(|(_, raw)| raw.clone());
                let raw = raw.unwrap_or_default();
                let mut items = raw.iter().map(|r| r.item(&shared)).collect();
                prune(&mut items);
                Target {
                    kind: TargetKind::File(file),
                    file: shared,
                    program: String::new(),
                    features: Vec::new(),
                    items,
                }
            })
            .collect();
        let full = super::plain(&source.root.join(&dir));
        let name = manifests[&dir].name.clone().unwrap_or_else(|| {
            let name = full.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        });
        let run_dir = super::plain(&source.root.join(run_dir));
        let package = Package {
            name,
            dir: full,
            tool: *tool,
            base: run_dir.clone(),
            run_dir,
            targets,
        };
        out.push((package, mounts));
    }
    out
}

/// The tests and groups of one file.
pub(super) fn parse(file: &Path, text: &str) -> Vec<Raw> {
    let ending = file.extension().and_then(|e| e.to_str());
    let language = match ending {
        Some("ts" | "mts" | "cts") => tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
        _ => tree_sitter_typescript::LANGUAGE_TSX,
    };
    let mut parser = Parser::new();
    if parser.set_language(&language.into()).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let mut reading = Reading {
        text,
        not_ours: Vec::new(),
    };
    if !reading.look_at_names(root) {
        return Vec::new();
    }
    let mut out = Vec::new();
    reading.calls(root, false, 0, &mut out);
    out
}

struct Reading<'a> {
    text: &'a str,
    /// Functions the file itself has under the name of a tool's.
    not_ours: Vec<&'a str>,
}

/// What a call as `it.skip.each(…)` is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Callee {
    group: bool,
    skipped: bool,
    /// `.each` and `.for`: a test for each row.
    each: bool,
}

/// Libraries whose `test` is not that of Vitest or Jest.
const OTHERS: [&str; 4] = ["@playwright/test", "node:test", "bun:test", "tape"];

/// What may follow the `%` of a value in the name of an `.each`.
const FORMATS: &str = "sdifjoOpc#$%";

impl<'a> Reading<'a> {
    fn of(&self, node: Node) -> &'a str {
        &self.text[node.byte_range()]
    }

    /// Looks at the top of the file; false when its tests are another tool's.
    fn look_at_names(&mut self, root: Node) -> bool {
        let mut cursor = root.walk();
        for node in root.named_children(&mut cursor) {
            if node.kind() == "import_statement"
                && let Some(from) = node.child_by_field_name("source")
                && OTHERS.contains(&self.of(from).trim_matches(['"', '\'']))
            {
                return false;
            }
            if node.kind() == "function_declaration"
                && let Some(name) = node.child_by_field_name("name")
            {
                self.not_ours.push(self.of(name));
            }
        }
        true
    }

    fn calls(&self, node: Node, skipped: bool, depth: usize, out: &mut Vec<Raw>) {
        if depth > DEPTH {
            return;
        }
        if node.kind() == "call_expression"
            && let Some(function) = node.child_by_field_name("function")
            && let Some(arguments) = node.child_by_field_name("arguments")
            && !self.makes_another(function)
            && let Some(callee) = self.callee(function, 0)
            && let Some(first) = arguments.named_child(0)
            && arguments.kind() == "arguments"
        {
            let (name, pattern) = self.name(first, callee.each);
            let skipped = skipped || callee.skipped;
            let mut children = Vec::new();
            if callee.group {
                self.children(arguments, skipped, depth, &mut children);
            }
            out.push(Raw {
                name,
                kind: match callee.group {
                    true => RawKind::Group,
                    false => RawKind::Test,
                },
                line: node.start_position().row as u32 + 1,
                end_line: node.end_position().row as u32 + 1,
                skipped,
                pattern,
                children,
            });
            return;
        }
        self.children(node, skipped, depth, out);
    }

    fn children(&self, node: Node, skipped: bool, depth: usize, out: &mut Vec<Raw>) {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.calls(child, skipped, depth + 1, out);
        }
    }

    /// Whether calling `function` gives a function, as `it.each([…])` does.
    fn makes_another(&self, function: Node) -> bool {
        function.kind() == "member_expression"
            && (function.child_by_field_name("property"))
                .is_some_and(|p| ["each", "for", "skipIf", "runIf"].contains(&self.of(p)))
    }

    fn callee(&self, node: Node, depth: usize) -> Option<Callee> {
        if depth > 8 {
            return None;
        }
        match node.kind() {
            "identifier" => {
                let name = self.of(node);
                if self.not_ours.contains(&name) {
                    return None;
                }
                let (group, skipped) = match name {
                    "describe" | "suite" | "fdescribe" => (true, false),
                    "it" | "test" | "fit" => (false, false),
                    "xdescribe" => (true, true),
                    "xit" | "xtest" => (false, true),
                    _ => return None,
                };
                Some(Callee {
                    group,
                    skipped,
                    each: false,
                })
            }
            "member_expression" => {
                let mut callee = self.callee(node.child_by_field_name("object")?, depth + 1)?;
                match self.of(node.child_by_field_name("property")?) {
                    "skip" | "todo" => callee.skipped = true,
                    "each" | "for" => callee.each = true,
                    "only" | "concurrent" | "sequential" | "shuffle" | "fails" | "failing"
                    | "skipIf" | "runIf" => {}
                    _ => return None,
                }
                Some(callee)
            }
            // `it.each([…])` and `it.each`…``.
            "call_expression" => {
                let function = node.child_by_field_name("function")?;
                match self.makes_another(function) {
                    true => self.callee(function, depth + 1),
                    false => None,
                }
            }
            _ => None,
        }
    }

    /// The name as the source has it, and what its real names match when
    /// they are made while running.
    fn name(&self, node: Node, each: bool) -> (String, Option<String>) {
        let mut name = String::new();
        let mut pattern = String::new();
        let mut open = false;
        if !matches!(node.kind(), "string" | "template_string") {
            return (self.of(node).to_owned(), Some(".*".to_owned()));
        }
        let mut cursor = node.walk();
        for part in node.named_children(&mut cursor) {
            match part.kind() {
                "template_substitution" => {
                    name.push_str(self.of(part));
                    pattern.push_str(".*");
                    open = true;
                }
                kind => {
                    let text = match kind {
                        "escape_sequence" => unescape(self.of(part)),
                        _ => self.of(part).to_owned(),
                    };
                    name.push_str(&text);
                    pattern.push_str(&match each {
                        true => formats(&text),
                        false => escape(&text),
                    });
                }
            }
        }
        (name, (open || each).then_some(pattern))
    }
}

fn unescape(text: &str) -> String {
    let rest = &text[1..];
    let code = |hex: &str| u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    let made = match rest.chars().next() {
        Some('n') => Some('\n'),
        Some('t') => Some('\t'),
        Some('r') => Some('\r'),
        Some('b') => Some('\u{8}'),
        Some('f') => Some('\u{c}'),
        Some('v') => Some('\u{b}'),
        Some('0') => Some('\0'),
        // A line that goes on.
        Some('\n' | '\r') | None => return String::new(),
        Some('x' | 'u') => code(rest[1..].trim_matches(['{', '}'])),
        Some(other) => Some(other),
    };
    made.map(String::from).unwrap_or_default()
}

/// `text` as a pattern of JavaScript and of `regex` that matches only it.
pub(super) fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if "\\^$.*+?()[]{}|".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The pattern of a name with `%d` and `$field` in it.
fn formats(text: &str) -> String {
    let mut out = String::new();
    let mut plain = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        let made = match (c, next) {
            ('%', Some('%')) => {
                chars.next();
                plain.push('%');
                continue;
            }
            ('%', Some(f)) if FORMATS.contains(f) => {
                chars.next();
                match f {
                    'd' | 'i' => r"(?:-?\d+|NaN)",
                    'f' => r"(?:-?[\d.]+(?:e[+-]?\d+)?|-?Infinity|NaN)",
                    '#' | '$' => r"\d+",
                    _ => ".*",
                }
            }
            ('$', Some(f)) if f.is_alphanumeric() || f == '_' || f == '#' => {
                while chars
                    .next_if(|c| c.is_alphanumeric() || "_.#".contains(*c))
                    .is_some()
                {}
                ".*"
            }
            _ => {
                plain.push(c);
                continue;
            }
        };
        out.push_str(&escape(&std::mem::take(&mut plain)));
        out.push_str(made);
    }
    out.push_str(&escape(&plain));
    out
}
