//! The variables of `tasks.json`, and the command a task runs (`076`
//! research R6). A value is never text that a shell reads: unless it is made
//! of plain characters it goes into a variable of the environment, whose
//! content no shell takes for a command.

use std::collections::BTreeMap;
use std::path::{MAIN_SEPARATOR_STR, Path, PathBuf};

use super::vscode::{Command, Quoting, Word};
use super::{TaskDef, dir_in_worktree};

/// The names of the variables that hold values.
const NAME: &str = "CORIS_TASK_";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Variable<'a> {
    WorkspaceFolder,
    WorkspaceFolderBasename,
    File,
    RelativeFile,
    FileBasename,
    FileBasenameNoExtension,
    FileExtname,
    FileDirname,
    Cwd,
    LineNumber,
    SelectedText,
    PathSeparator,
    Env(&'a str),
    Input(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part<'a> {
    Text(&'a str),
    /// With the text it stands in.
    Variable(Variable<'a>, &'a str),
}

/// Splits `text` at its variables. One of VS Code's that Coris does not have
/// is an error; `${HOME}` and `${PORT:-1}` are the shell's own and stay.
fn parts(text: &str) -> Result<Vec<Part<'_>>, String> {
    use Variable::*;
    let mut parts = Vec::new();
    let (mut from, mut at) = (0, 0);
    while let Some(open) = text[at..].find("${").map(|n| n + at) {
        let Some(close) = text[open..].find('}').map(|n| n + open) else {
            break;
        };
        at = close + 1;
        let (whole, name) = (&text[open..at], &text[open + 2..close]);
        let variable = match name.split_once(':') {
            Some(("env", name)) => Env(name),
            Some(("input", id)) => Input(id),
            _ => match name {
                "workspaceFolder" => WorkspaceFolder,
                "workspaceFolderBasename" => WorkspaceFolderBasename,
                "file" => File,
                "relativeFile" => RelativeFile,
                "fileBasename" => FileBasename,
                "fileBasenameNoExtension" => FileBasenameNoExtension,
                "fileExtname" => FileExtname,
                "fileDirname" => FileDirname,
                "cwd" => Cwd,
                "lineNumber" => LineNumber,
                "selectedText" => SelectedText,
                "pathSeparator" => PathSeparator,
                _ if is_shells(name) => {
                    at = open + 2;
                    continue;
                }
                _ => return Err(format!("Uses {whole}, which Coris does not have")),
            },
        };
        if from < open {
            parts.push(Part::Text(&text[from..open]));
        }
        parts.push(Part::Variable(variable, whole));
        from = at;
    }
    if from < text.len() {
        parts.push(Part::Text(&text[from..]));
    }
    Ok(parts)
}

/// Whether `${name}` is written for the shell: its variables are in capital
/// letters, those of VS Code start with a small one.
fn is_shells(name: &str) -> bool {
    !name.starts_with(|c: char| c.is_ascii_lowercase())
}

pub(super) fn variables(text: &str) -> Result<Vec<Variable<'_>>, String> {
    let parts = parts(text)?;
    Ok((parts.into_iter())
        .filter_map(|part| match part {
            Part::Variable(variable, _) => Some(variable),
            Part::Text(_) => None,
        })
        .collect())
}

/// The file in the editor.
#[derive(Clone, PartialEq, Eq)]
pub struct OpenFile {
    pub path: PathBuf,
    /// From 1.
    pub line: u32,
    pub selected: String,
}

/// The value of a variable of the user's environment.
pub type Environment = Box<dyn Fn(&str) -> Option<String>>;

/// What the variables stand for. Holds what the user typed, so it has no
/// `Debug`.
pub struct Values {
    /// The workspace folder of the tasks, and where they run: the same, or
    /// a session's worktree of it.
    folder: PathBuf,
    root: PathBuf,
    file: Option<OpenFile>,
    env: Environment,
    pub inputs: BTreeMap<String, String>,
}

impl Values {
    /// With a worktree as `root`, a file of the folder is the worktree's.
    pub fn new(folder: &Path, root: &Path, file: Option<OpenFile>, env: Environment) -> Self {
        let file = file.map(|mut file| {
            if let Ok(inside) = file.path.strip_prefix(folder) {
                file.path = root.join(inside);
            }
            file
        });
        Self {
            folder: folder.to_path_buf(),
            root: root.to_path_buf(),
            file,
            env,
            inputs: BTreeMap::new(),
        }
    }

    fn of(&self, variable: Variable<'_>, whole: &str, dir: &Path) -> Result<String, String> {
        let value = self.value_of(variable, whole, dir)?;
        // No program can be given one.
        if value.contains('\0') {
            return Err(format!("The value of {whole} holds a zero byte"));
        }
        Ok(value)
    }

    fn value_of(&self, variable: Variable<'_>, whole: &str, dir: &Path) -> Result<String, String> {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let part = |part: Option<&std::ffi::OsStr>| {
            part.map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let file = || {
            (self.file.as_ref()).ok_or_else(|| format!("Open a file first: the task uses {whole}"))
        };
        Ok(match variable {
            Variable::WorkspaceFolder => text(&self.root),
            Variable::WorkspaceFolderBasename => part(self.root.file_name()),
            Variable::File => text(&file()?.path),
            Variable::RelativeFile => {
                let path = &file()?.path;
                text(path.strip_prefix(&self.root).unwrap_or(path))
            }
            Variable::FileBasename => part(file()?.path.file_name()),
            Variable::FileBasenameNoExtension => part(file()?.path.file_stem()),
            Variable::FileExtname => match part(file()?.path.extension()) {
                none if none.is_empty() => none,
                extension => format!(".{extension}"),
            },
            Variable::FileDirname => file()?.path.parent().map(text).unwrap_or_default(),
            Variable::Cwd => text(dir),
            Variable::LineNumber => file()?.line.to_string(),
            Variable::SelectedText => {
                let selected = &file()?.selected;
                if selected.is_empty() {
                    return Err(format!("Select some text first: the task uses {whole}"));
                }
                selected.clone()
            }
            Variable::PathSeparator => MAIN_SEPARATOR_STR.to_owned(),
            Variable::Env(name) => (self.env)(name).unwrap_or_default(),
            Variable::Input(id) => self.inputs.get(id).cloned().unwrap_or_default(),
        })
    }

    /// `text` with its values, for what no shell reads.
    fn fill(&self, text: &str, dir: &Path) -> Result<String, String> {
        let mut out = String::new();
        for part in parts(text)? {
            match part {
                Part::Text(text) => out.push_str(text),
                Part::Variable(variable, whole) => out.push_str(&self.of(variable, whole, dir)?),
            }
        }
        Ok(out)
    }

    /// What `def`, a task of the source in `dir`, runs. Holds the values, so
    /// it is only for the terminal: what is shown is the command as the file
    /// has it.
    pub fn launch(&self, dir: &Path, def: &TaskDef) -> Result<Launch, String> {
        let Some(custom) = &def.custom else {
            let there = dir_in_worktree(&self.folder, dir, &self.root).ok_or_else(|| {
                let dir = dir.strip_prefix(&self.folder).unwrap_or(dir);
                format!("{} is not in the session\u{2019}s worktree", dir.display())
            })?;
            return Ok(Launch {
                script: Some(def.command.clone()),
                env: Vec::new(),
                dir: there,
            });
        };
        if let Some(why) = &custom.disabled {
            return Err(format!("\u{201c}{}\u{201d} cannot run: {why}", def.name));
        }
        let dir = match &custom.cwd {
            Some(cwd) => self.root.join(self.fill(cwd, &self.root)?),
            None => self.root.clone(),
        };
        let mut env = Vec::new();
        for (name, value) in &custom.env {
            env.push((name.clone(), self.fill(value, &dir)?));
        }
        let script = match &custom.command {
            Some(command) => {
                let mut script = Script::new(self, &dir, command);
                script.write(command)?;
                env.extend(script.held);
                Some(script.out)
            }
            None => None,
        };
        Ok(Launch { script, env, dir })
    }
}

/// What a terminal starts for a task.
pub struct Launch {
    /// For the user's shell; `None` for a task that only starts others.
    pub script: Option<String>,
    pub env: Vec<(String, String)>,
    pub dir: PathBuf,
}

impl Launch {
    /// Checked as the task starts: one before it may make its directory.
    pub fn check(&self) -> Result<(), String> {
        if self.dir.is_dir() {
            return Ok(());
        }
        Err(format!("{} does not exist", self.dir.display()))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quote {
    None,
    Single,
    Double,
}

struct Script<'a> {
    values: &'a Values,
    dir: &'a Path,
    out: String,
    /// The variables that hold values.
    held: Vec<(String, String)>,
    /// The command hands its text to a program that reads it as code.
    hands_on: bool,
}

/// Programs that read an argument as code when told to by a flag.
const WITH_FLAG: [&str; 17] = [
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "fish",
    "nu",
    "pwsh",
    "python",
    "python3",
    "node",
    "deno",
    "bun",
    "ruby",
    "perl",
    "php",
    "osascript",
];
/// Those that always do.
const ALWAYS: [&str; 14] = [
    "eval", "ssh", "su", "watch", "make", "gmake", "just", "awk", "gawk", "mawk", "sed", "gsed",
    "parallel", "tmux",
];

/// Whether `word` is a flag as `-c`, `-lc`, `-pe` or `--eval`.
fn takes_code(word: &str) -> bool {
    if let Some(long) = word.strip_prefix("--") {
        let names = ["eval", "print", "command", "run", "exec"];
        return names.iter().any(|name| long.starts_with(name));
    }
    let short = word.strip_prefix('-').unwrap_or_default();
    (short.to_ascii_lowercase()).contains(['c', 'e', 'p', 'r'])
}

fn hands_on(command: &Command) -> bool {
    let mut program = false;
    let mut flag = false;
    let words = std::iter::once(&command.command).chain(&command.args);
    for word in words.flat_map(|w| {
        w.text
            .split(|c: char| c.is_whitespace() || "'\"`();|&".contains(c))
    }) {
        let name = word.rsplit('/').next().unwrap_or(word);
        if ALWAYS.contains(&name) {
            return true;
        }
        program |= WITH_FLAG.contains(&name);
        flag |= takes_code(word);
    }
    program && flag
}

/// Characters that mean nothing to any shell, wherever they stand.
fn is_plain(value: &str) -> bool {
    value
        .chars()
        .all(|c| c.is_alphanumeric() || "_./@%+:,-".contains(c))
}

/// A command made of words, each given to the program as it is (`077`
/// research R5): one that is not plain goes in through a variable.
#[derive(Debug, Default)]
pub(crate) struct Words {
    pub script: String,
    /// The same for reading and copying, with quotes for variables.
    pub shown: String,
    pub env: Vec<(String, String)>,
}

impl Words {
    /// Text of Coris's own, for the shell to read.
    pub fn text(&mut self, text: &str) {
        self.script.push_str(text);
        self.shown.push_str(text);
    }

    /// A value, right after what stands there.
    pub fn value(&mut self, value: &str) {
        if is_plain(value) && !value.is_empty() {
            return self.text(value);
        }
        self.hidden(value);
        let value = value.replace('\'', "'\\''");
        self.shown.push_str(&format!("'{value}'"));
    }

    /// A value that is not shown.
    pub fn hidden(&mut self, value: &str) {
        let name = format!("{NAME}{}", self.env.len() + 1);
        self.script.push_str(&format!("\"${name}\""));
        self.env.push((name, value.to_owned()));
    }
}

/// Whether VS Code would take the word as one: it holds a space outside
/// quotes and is not quoted as a whole.
fn has_space(text: &str) -> bool {
    let mut quote = None;
    for c in text.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == ' ' => return true,
            None => {}
        }
    }
    false
}

impl<'a> Script<'a> {
    fn new(values: &'a Values, dir: &'a Path, command: &Command) -> Self {
        Self {
            values,
            dir,
            out: String::new(),
            held: Vec::new(),
            hands_on: hands_on(command),
        }
    }

    fn write(&mut self, command: &Command) -> Result<(), String> {
        if !command.shell {
            // No text of the file or of a value is the shell's to read; it
            // only finds the program on the user's `PATH`.
            self.out.push_str("exec");
            for word in std::iter::once(&command.command).chain(&command.args) {
                let mut text = String::new();
                for part in parts(&word.text)? {
                    match part {
                        Part::Text(part) => text.push_str(part),
                        Part::Variable(variable, whole) => {
                            text.push_str(&self.checked(variable, whole)?)
                        }
                    }
                }
                self.out.push(' ');
                self.hold(text, Quote::None);
            }
            return Ok(());
        }
        // A command without arguments is a line for the shell.
        if command.args.is_empty() && command.command.quoting == Quoting::Auto {
            return self.text(&command.command.text, Quote::None);
        }
        self.word(&command.command)?;
        for word in &command.args {
            self.out.push(' ');
            self.word(word)?;
        }
        Ok(())
    }

    fn word(&mut self, word: &Word) -> Result<(), String> {
        match word.quoting {
            Quoting::Weak => {
                self.out.push('"');
                self.text(&word.text.replace('"', "\\\""), Quote::Double)?;
                self.out.push('"');
                Ok(())
            }
            Quoting::Auto if !has_space(&word.text) => self.text(&word.text, Quote::None),
            _ => {
                for part in parts(&word.text)? {
                    match part {
                        Part::Text(text) if is_plain(text) => self.out.push_str(text),
                        Part::Text(text) => {
                            let text = text.replace('\'', "'\\''");
                            self.out.push_str(&format!("'{text}'"));
                        }
                        Part::Variable(variable, whole) => {
                            self.value(variable, whole, Quote::None)?
                        }
                    }
                }
                Ok(())
            }
        }
    }

    /// Text the shell reads, in which `quote` is open.
    fn text(&mut self, text: &str, mut quote: Quote) -> Result<(), String> {
        for part in parts(text)? {
            match part {
                Part::Text(text) => {
                    self.out.push_str(text);
                    let mut chars = text.chars();
                    while let Some(c) = chars.next() {
                        quote = match (quote, c) {
                            (Quote::None | Quote::Double, '\\') => {
                                chars.next();
                                quote
                            }
                            (Quote::None, '\'') => Quote::Single,
                            (Quote::None, '"') => Quote::Double,
                            (Quote::Single, '\'') | (Quote::Double, '"') => Quote::None,
                            _ => quote,
                        };
                    }
                }
                Part::Variable(variable, whole) => self.value(variable, whole, quote)?,
            }
        }
        Ok(())
    }

    /// A value the command may be given: one that is not plain could run where
    /// the command hands it on as code.
    fn checked(&self, variable: Variable<'_>, whole: &str) -> Result<String, String> {
        let value = self.values.of(variable, whole, self.dir)?;
        if self.hands_on && !is_plain(&value) {
            return Err(format!(
                "The value of {whole} has characters that this command could run. Nothing was started."
            ));
        }
        Ok(value)
    }

    fn value(&mut self, variable: Variable<'_>, whole: &str, quote: Quote) -> Result<(), String> {
        let value = self.checked(variable, whole)?;
        if is_plain(&value) && (self.hands_on || !value.is_empty()) {
            self.out.push_str(&value);
            return Ok(());
        }
        self.hold(value, quote);
        Ok(())
    }

    /// Puts `value` in a variable and its name in the text. The quotes
    /// around it are closed and opened again: a variable is safe in any of
    /// them, and whole in double ones only.
    fn hold(&mut self, value: String, quote: Quote) {
        let name = format!("{NAME}{}", self.held.len() + 1);
        let around = match quote {
            Quote::None => "",
            Quote::Single => "'",
            Quote::Double => "\"",
        };
        self.out.push_str(&format!("{around}\"${name}\"{around}"));
        self.held.push((name, value));
    }
}

#[cfg(test)]
mod tests {
    use super::super::vscode::vscode_tasks;
    use super::*;

    fn no_env() -> Environment {
        Box::new(|_| None)
    }

    fn open(path: PathBuf, selected: &str) -> Option<OpenFile> {
        Some(OpenFile {
            path,
            line: 7,
            selected: selected.into(),
        })
    }

    fn launch(root: &Path, values: &Values, task: &str) -> Result<Launch, String> {
        let text = format!(
            r#"{{ "tasks": [{task}], "inputs": [{{ "id": "x", "type": "promptString" }}] }}"#
        );
        let def = vscode_tasks(&text, root).unwrap().remove(0);
        values.launch(root, &def)
    }

    fn failure(root: &Path, values: &Values, task: &str) -> String {
        launch(root, values, task).err().expect("an error")
    }

    /// What a real shell prints for the task.
    #[cfg(unix)]
    fn run(shell: &str, launch: &Launch) -> String {
        let output = std::process::Command::new(shell)
            .args(["-c", launch.script.as_deref().unwrap()])
            .envs(launch.env.iter().cloned())
            .current_dir(&launch.dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    #[cfg(unix)]
    #[test]
    fn words_reach_the_program_unchanged_and_run_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let values = [
            "it's",
            "$(touch ran)",
            "`touch ran`; touch ran",
            "two\nlines",
            "-x",
            "a\\b \"c\"",
            "",
            "plain::name",
            "* ~ !x",
        ];
        let mut words = Words::default();
        words.text("printf '<%s>'");
        for value in values {
            words.text(" ");
            words.value(value);
        }
        let expected: String = values.iter().map(|v| format!("<{v}>")).collect();
        for shell in ["/bin/sh", "/bin/bash", "/bin/zsh"] {
            if !Path::new(shell).exists() {
                continue;
            }
            // What is shown can be pasted.
            for (script, env) in [
                (&words.script, words.env.clone()),
                (&words.shown, Vec::new()),
            ] {
                let launch = Launch {
                    script: Some(script.clone()),
                    env,
                    dir: dir.path().to_path_buf(),
                };
                assert_eq!(run(shell, &launch), expected, "{shell}: {script}");
            }
            assert!(!dir.path().join("ran").exists(), "{shell}");
        }
    }

    #[test]
    fn each_variable_has_its_value() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("api");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let env = Box::new(|name: &str| (name == "WHO").then(|| "me".to_owned()));
        let mut values = Values::new(&root, &root, open(root.join("src/a.test.rs"), "sel"), env);
        values.inputs.insert("x".into(), "typed".into());
        let all = "${workspaceFolderBasename} ${relativeFile} ${fileBasename} ${fileBasenameNoExtension} ${fileExtname} ${lineNumber} ${selectedText} ${env:WHO} ${env:NONE} ${input:x} ${HOME}";
        assert_eq!(
            values.fill(all, &root).unwrap(),
            "api src/a.test.rs a.test.rs a.test .rs 7 sel me  typed ${HOME}"
        );
        let paths = "${workspaceFolder}|${file}|${fileDirname}|${cwd}|${pathSeparator}";
        let root_text = root.display();
        assert_eq!(
            values.fill(paths, &root.join("sub")).unwrap(),
            format!("{root_text}|{root_text}/src/a.test.rs|{root_text}/src|{root_text}/sub|/")
        );
        let started = launch(
            &root,
            &values,
            r#"{ "label": "a", "type": "shell", "command": "x", "options": { "cwd": "sub", "env": { "AT": "${cwd}", "F": "${fileBasename}" } } }"#,
        )
        .unwrap();
        assert_eq!(started.dir, root.join("sub"));
        assert_eq!(started.env[0].1, root.join("sub").to_string_lossy());
        assert_eq!(started.env[1], ("F".to_owned(), "a.test.rs".to_owned()));
    }

    #[test]
    fn what_is_missing_stops_the_run_with_a_message() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let none = Values::new(root, root, None, no_env());
        let shell = |command: &str| {
            format!(r#"{{ "label": "a", "type": "shell", "command": "{command}" }}"#)
        };
        assert_eq!(
            failure(root, &none, &shell("cc ${file}")),
            "Open a file first: the task uses ${file}"
        );
        let file = Values::new(root, root, open(root.join("a"), ""), no_env());
        assert_eq!(
            failure(root, &file, &shell("grep ${selectedText}")),
            "Select some text first: the task uses ${selectedText}"
        );
        // The directory may still be made by a task before.
        let gone = r#"{ "label": "a", "command": "x", "options": { "cwd": "gone" } }"#;
        let why = launch(root, &none, gone).unwrap().check().unwrap_err();
        assert!(why.ends_with("gone does not exist"), "{why}");
        assert!(failure(root, &none, r#"{ "label": "a", "type": "gulp" }"#).contains("cannot run"));
    }

    #[test]
    fn a_worktree_run_uses_the_worktrees_paths() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, tree) = (dir.path().join("api"), dir.path().join("tree"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        let values = Values::new(&folder, &tree, open(folder.join("a.rs"), ""), no_env());
        let started = launch(
            &tree,
            &values,
            r#"{ "label": "a", "type": "shell", "command": "x ${relativeFile}" }"#,
        );
        assert_eq!(started.unwrap().dir, tree);
        assert_eq!(
            values.fill("${file}", &tree).unwrap(),
            tree.join("a.rs").to_string_lossy()
        );
    }

    /// SC-005: whatever a name or a selection holds, only the task's own
    /// command runs, and it gets the value whole.
    #[test]
    #[cfg(unix)]
    fn a_value_never_runs_as_a_command() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let evil = [
            "a; touch ran",
            "$(touch ran)",
            "`touch ran`",
            "a' ; touch ran ; '",
            "a\" ; touch ran ; \"",
            "\\'; touch ran; #",
            "a\ntouch ran\n",
            "&& touch ran ||",
            "> ran",
            "${x:-$(touch ran)}",
            "* ? [a] ~ !! {a,b}",
            "",
        ];
        let forms = [
            (
                r#""type": "shell", "command": "printf '[%s]' ${input:x}""#,
                "[@]",
            ),
            (
                r#""type": "shell", "command": "printf '[%s]' \"-${input:x}-\"""#,
                "[-@-]",
            ),
            (
                r#""type": "shell", "command": "printf '[%s]' '-${input:x}-'""#,
                "[-@-]",
            ),
            (
                r#""type": "shell", "command": "printf '[%s]' \"$(printf %s \"${input:x}\")\"""#,
                "?",
            ),
            (
                r#""type": "shell", "command": "printf '[%s]' `printf %s '${input:x}'`""#,
                "?",
            ),
            (
                r#""type": "shell", "command": "printf", "args": [":%s:", "${input:x}"]"#,
                ":@:",
            ),
            (
                r#""type": "shell", "command": "printf", "args": [":%s:", "one ${input:x}"]"#,
                ":one @:",
            ),
            (
                r#""type": "shell", "command": "printf", "args": [":%s:", { "value": "it's ${input:x}", "quoting": "strong" }]"#,
                ":it's @:",
            ),
            (
                r#""type": "shell", "command": "printf", "args": [":%s:", { "value": "-${input:x}-", "quoting": "weak" }]"#,
                ":-@-:",
            ),
            (
                r#""type": "process", "command": "printf", "args": [":%s:", "$(touch ran) ${input:x}"]"#,
                ":$(touch ran) @:",
            ),
        ];
        let shells = ["/bin/sh", "/bin/bash", "/bin/zsh"];
        for shell in shells.into_iter().filter(|s| Path::new(s).exists()) {
            for value in evil {
                let mut values = Values::new(root, root, None, no_env());
                values.inputs.insert("x".into(), value.into());
                for (form, expected) in forms {
                    let task = format!(r#"{{ "label": "a", {form} }}"#);
                    let printed = run(shell, &launch(root, &values, &task).unwrap());
                    if expected != "?" {
                        assert_eq!(printed, expected.replace('@', value), "{shell}: {form}");
                    }
                    let ran = std::fs::read_dir(root).unwrap().count();
                    assert_eq!(ran, 0, "{shell}: {form} ran {value:?}");
                }
            }
        }
    }

    #[test]
    fn a_command_read_as_code_takes_plain_values_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let with = |value: &str, command: &str| {
            let mut values = Values::new(root, root, None, no_env());
            values.inputs.insert("x".into(), value.into());
            let task = serde_json::json!({ "label": "a", "type": "shell", "command": command });
            launch(root, &values, &task.to_string())
        };
        for command in [
            "bash -c \"echo ${input:x}\"",
            "/bin/sh -lc 'echo ${input:x}'",
            "eval echo ${input:x}",
            "ssh host ls ${input:x}",
            "python3 -c \"print('${input:x}')\"",
            "make FILE=${input:x}",
            "find . -exec sh -c 'cat ${input:x}' ;",
            "sed -n '/${input:x}/p' a",
            "perl -ne 'print if /${input:x}/' a",
        ] {
            let why = with("a b; secret", command).err().expect(command);
            assert!(
                why.contains("${input:x}") && !why.contains("secret"),
                "{why}"
            );
            let plain = with("src/a-b.rs", command).unwrap();
            assert!(plain.script.unwrap().contains("src/a-b.rs"));
            assert!(plain.env.is_empty());
        }
        // A program without a shell between is no safer.
        let mut values = Values::new(root, root, None, no_env());
        values.inputs.insert("x".into(), "a; touch ran".into());
        for args in [r#"["-c", "echo ${input:x}"]"#, r#"["-lc", "${input:x}"]"#] {
            let task = format!(
                r#"{{ "label": "a", "type": "process", "command": "bash", "args": {args} }}"#
            );
            assert!(failure(root, &values, &task).contains("${input:x}"));
        }
        // Flags that only look like it.
        assert!(with("My Files/a.js", "node --inspect-brk ${input:x}").is_ok());
        assert!(with("My Files/a.py", "python3 -u ${input:x}").is_ok());
        // A compiler's `-c` is no such thing.
        assert!(with("a b.c", "gcc -c ${input:x}").is_ok());
    }

    #[test]
    fn a_script_of_npm_runs_in_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("web")).unwrap();
        std::fs::write(root.join("web/yarn.lock"), "").unwrap();
        let values = Values::new(root, root, None, no_env());
        let task = |script: &str| {
            let task = serde_json::json!({ "type": "npm", "script": script, "path": "web" });
            launch(root, &values, &task.to_string()).unwrap()
        };
        assert_eq!(task("dev").script.unwrap(), "yarn run dev");
        assert_eq!(task("a b;").script.unwrap(), "yarn run 'a b;'");
        assert_eq!(task("dev").dir, root.join("web"));
    }

    #[test]
    fn the_shells_own_variables_stay() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let values = Values::new(root, root, None, no_env());
        let task = r#"{ "label": "a", "type": "shell", "command": "echo ${HOME} ${PORT:-${workspaceFolderBasename}} \"$X\"" }"#;
        let name = root.file_name().unwrap().to_string_lossy();
        assert_eq!(
            launch(root, &values, task).unwrap().script.unwrap(),
            format!("echo ${{HOME}} ${{PORT:-{name}}} \"$X\"")
        );
    }
}
