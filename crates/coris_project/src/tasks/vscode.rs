//! `.vscode/tasks.json` (`specs/076-task-problems`, research R8): its tasks,
//! read only. What Coris cannot do disables a task, with the reason; how VS
//! Code shows terminals, and `runOn`, are not looked at.

use std::path::Path;

use serde_json::{Map, Value};

use super::fill::{self, Variable};
use super::npm::{PackageManager, json_object};
use super::{TaskDef, line_after};
use crate::problems::Matcher;

/// The file, under a folder's root.
pub const TASKS_JSON: [&str; 2] = [".vscode", "tasks.json"];

/// How a word of a command is quoted for the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Quoting {
    /// As written; as one word when it holds a space.
    Auto,
    /// One word, nothing in it read by the shell.
    Strong,
    /// One word, in which the shell fills in its variables.
    Weak,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Word {
    pub text: String,
    pub quoting: Quoting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Command {
    /// Text for the shell, not a program and its arguments.
    pub shell: bool,
    pub command: Word,
    pub args: Vec<Word>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputKind {
    Text {
        password: bool,
    },
    /// Labels, each with its value.
    Choice(Vec<(String, String)>),
}

/// What a task asks before it runs (`${input:id}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub id: String,
    pub description: String,
    pub default: String,
    pub kind: InputKind,
}

/// What `tasks.json` says of a task beyond a name and a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Custom {
    /// `None` for a task that only starts others.
    pub(super) command: Option<Command>,
    pub(super) cwd: Option<String>,
    pub(super) env: Vec<(String, String)>,
    /// Not listed; other tasks may need it.
    pub hidden: bool,
    /// Runs on; what waits for it starts once it is ready.
    pub background: bool,
    pub depends_on: Vec<String>,
    /// Those one after another, not side by side.
    pub sequence: bool,
    matcher: Option<Value>,
    pub inputs: Vec<Input>,
    /// Why it cannot run.
    pub disabled: Option<String>,
    /// Why its problems are not read.
    pub note: Option<String>,
}

impl TaskDef {
    pub fn is_hidden(&self) -> bool {
        self.custom.as_ref().is_some_and(|c| c.hidden)
    }

    pub fn disabled(&self) -> Option<&str> {
        self.custom.as_ref()?.disabled.as_deref()
    }

    /// Why its problems are not read.
    pub fn note(&self) -> Option<&str> {
        self.custom.as_ref()?.note.as_deref()
    }

    /// What it asks before it runs.
    pub fn inputs(&self) -> &[Input] {
        self.custom.as_ref().map_or(&[], |c| &c.inputs)
    }

    /// What reads the task's output for problems, in `folder` with the task
    /// in `dir`.
    pub fn matchers(&self, folder: &Path, dir: &Path) -> Vec<Matcher> {
        match self.custom.as_ref().and_then(|c| c.matcher.as_ref()) {
            Some(value) => Matcher::read(value, folder, dir).unwrap_or_default(),
            None => Matcher::unnamed(),
        }
    }
}

/// The tasks of a `tasks.json`, in its order; an error when it cannot be
/// read.
pub fn vscode_tasks(text: &str, root: &Path) -> Result<Vec<TaskDef>, String> {
    let file = json_object(text.trim_start_matches('\u{feff}'))?;
    if file.get("version").and_then(Value::as_str) == Some("0.1.0") {
        return Err("Written for an old version of VS Code".into());
    }
    let inputs = list(file.get("inputs"));
    let mut tasks: Vec<TaskDef> = Vec::new();
    for value in list(file.get("tasks")) {
        let Some(own) = value.as_object() else {
            continue;
        };
        let task = task(own, file.get("options"), inputs, root);
        let Some(mut task) = task.filter(|t| !tasks.iter().any(|o| o.name == t.name)) else {
            continue;
        };
        let quoted = Value::from(task.name.as_str()).to_string();
        task.line = line_after(
            text,
            |l| l.contains("\"tasks\""),
            |l| l.contains(&quoted) && (l.contains("\"label\"") || l.contains("\"taskName\"")),
        );
        tasks.push(task);
    }
    Ok(tasks)
}

fn list(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn text<'a>(of: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    of.get(key).and_then(Value::as_str)
}

fn flag(of: &Map<String, Value>, key: &str) -> bool {
    of.get(key).and_then(Value::as_bool) == Some(true)
}

fn task(
    own: &Map<String, Value>,
    all: Option<&Value>,
    inputs: &[Value],
    root: &Path,
) -> Option<TaskDef> {
    let mut own = own.clone();
    // The part for this system goes over the task's own.
    let system = if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    };
    let part = own.get(system).and_then(Value::as_object).cloned();
    let mut options = Options::default();
    options.add(all);
    options.add(own.get("options"));
    if let Some(part) = part {
        options.add(part.get("options"));
        own.extend(part.into_iter().filter(|(key, _)| key != "options"));
    }

    let kind = text(&own, "type").unwrap_or("process");
    let mut disabled = None;
    let command = match kind {
        "shell" | "process" => command(&own, kind == "shell"),
        "npm" => {
            let script = text(&own, "script").unwrap_or_default();
            let path = text(&own, "path").unwrap_or_default();
            options.cwd = Some(path.to_owned()).filter(|p| !p.is_empty());
            Some(npm(script, PackageManager::of(&root.join(path))))
        }
        other => {
            disabled = Some(format!(
                "Needs the task type \u{201c}{other}\u{201d} of a VS Code extension"
            ));
            None
        }
    };

    let shown = command.as_ref().map(shown);
    let name = (text(&own, "label")
        .or(text(&own, "taskName"))
        .map(str::to_owned))
    .or_else(|| {
        Some(format!(
            "npm: {}",
            text(&own, "script").filter(|_| kind == "npm")?
        ))
    })
    .or_else(|| shown.clone())
    .filter(|name| !name.is_empty())?;
    let depends_on: Vec<String> = match own.get("dependsOn") {
        Some(Value::Array(names)) => names.iter().filter_map(needed).collect(),
        Some(one) => needed(one).into_iter().collect(),
        None => Vec::new(),
    };
    if command.is_none() && depends_on.is_empty() && disabled.is_none() {
        disabled = Some("Has no command".into());
    }

    let mut asks = Vec::new();
    let texts = (command.iter())
        .flat_map(|c| std::iter::once(&c.command).chain(&c.args))
        .map(|word| &word.text)
        .chain(&options.cwd)
        .chain(options.env.iter().map(|(_, value)| value));
    for text in texts {
        match uses(text, inputs, &mut asks) {
            Ok(()) => {}
            Err(why) => disabled = disabled.or(Some(why)),
        }
    }
    let matcher = own.get("problemMatcher").filter(|m| !m.is_null()).cloned();
    let refused = (matcher.as_ref()).and_then(|m| Matcher::read(m, root, root).err());

    let command_text = shown.unwrap_or_default();
    let mut def = TaskDef::new(name, command_text.clone());
    if command_text.is_empty() && !depends_on.is_empty() {
        def.shown = format!("runs {}", depends_on.join(", "));
    }
    def.custom = Some(Box::new(Custom {
        command,
        cwd: options.cwd,
        env: options.env,
        hidden: flag(&own, "hide"),
        background: flag(&own, "isBackground"),
        depends_on,
        sequence: text(&own, "dependsOrder") == Some("sequence"),
        matcher,
        inputs: asks,
        disabled,
        note: refused.map(|why| format!("Problems are not read: {why}")),
    }));
    Some(def)
}

#[derive(Default)]
struct Options {
    cwd: Option<String>,
    env: Vec<(String, String)>,
}

impl Options {
    fn add(&mut self, value: Option<&Value>) {
        let Some(own) = value.and_then(Value::as_object) else {
            return;
        };
        if let Some(cwd) = text(own, "cwd") {
            self.cwd = Some(cwd.to_owned());
        }
        for (name, value) in own
            .get("env")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let value = match value {
                Value::String(text) => text.clone(),
                Value::Null => continue,
                other => other.to_string(),
            };
            self.env.retain(|(known, _)| known != name);
            self.env.push((name.clone(), value));
        }
    }
}

/// A string, a list of strings, or one with its quoting.
fn word(value: &Value) -> Option<Word> {
    let plain = |value: &Value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Array(parts) => {
            let parts: Vec<_> = parts.iter().filter_map(Value::as_str).collect();
            Some(parts.join(" "))
        }
        _ => None,
    };
    let Some(own) = value.as_object() else {
        let text = plain(value)?;
        return Some(Word {
            text,
            quoting: Quoting::Auto,
        });
    };
    Some(Word {
        text: plain(own.get("value")?)?,
        quoting: match text(own, "quoting") {
            Some("weak") => Quoting::Weak,
            _ => Quoting::Strong,
        },
    })
}

fn command(own: &Map<String, Value>, shell: bool) -> Option<Command> {
    let command = own.get("command").and_then(word)?;
    (!command.text.trim().is_empty()).then(|| Command {
        shell,
        command,
        args: list(own.get("args")).iter().filter_map(word).collect(),
    })
}

fn npm(script: &str, manager: PackageManager) -> Command {
    let word = |text: &str, quoting| Word {
        text: text.to_owned(),
        quoting,
    };
    Command {
        shell: true,
        command: word(manager.program(), Quoting::Auto),
        args: vec![word("run", Quoting::Auto), word(script, Quoting::Strong)],
    }
}

/// The command as the file writes it, variables and all.
fn shown(command: &Command) -> String {
    let words = std::iter::once(&command.command).chain(&command.args);
    let words: Vec<_> = words.map(|w| w.text.as_str()).collect();
    words.join(" ")
}

/// The name of a task another needs.
fn needed(value: &Value) -> Option<String> {
    match value {
        Value::String(name) => Some(name.clone()),
        Value::Object(own) => match (text(own, "type"), text(own, "script")) {
            (Some("npm"), Some(script)) => Some(format!("npm: {script}")),
            _ => Some(text(own, "type")?.to_owned()),
        },
        _ => None,
    }
}

/// Checks the variables of `text` and collects the inputs it asks for.
fn uses(text: &str, inputs: &[Value], asks: &mut Vec<Input>) -> Result<(), String> {
    for variable in fill::variables(text)? {
        let Variable::Input(id) = variable else {
            continue;
        };
        if asks.iter().any(|known| known.id == id) {
            continue;
        }
        let own = (inputs.iter().filter_map(Value::as_object))
            .find(|own| self::text(own, "id") == Some(id))
            .ok_or_else(|| format!("The file has no input \u{201c}{id}\u{201d}"))?;
        asks.push(input(id, own)?);
    }
    Ok(())
}

fn input(id: &str, own: &Map<String, Value>) -> Result<Input, String> {
    let kind = match text(own, "type") {
        Some("promptString") => InputKind::Text {
            password: flag(own, "password"),
        },
        Some("pickString") => {
            let options = list(own.get("options")).iter().filter_map(|option| {
                if let Some(value) = option.as_str() {
                    return Some((value.to_owned(), value.to_owned()));
                }
                let option = option.as_object()?;
                let value = text(option, "value")?;
                let label = text(option, "label").unwrap_or(value);
                Some((label.to_owned(), value.to_owned()))
            });
            InputKind::Choice(options.collect())
        }
        _ => {
            return Err(format!(
                "The input \u{201c}{id}\u{201d} needs a command of VS Code"
            ));
        }
    };
    Ok(Input {
        id: id.to_owned(),
        description: text(own, "description").unwrap_or(id).to_owned(),
        default: text(own, "default").unwrap_or_default().to_owned(),
        kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tasks(text: &str) -> Vec<TaskDef> {
        vscode_tasks(text, Path::new("/w")).unwrap()
    }

    fn custom(task: &TaskDef) -> &Custom {
        task.custom.as_ref().unwrap()
    }

    #[test]
    fn a_file_with_comments_lists_its_tasks_in_order() {
        let all = tasks(
            r#"{
  // For the team.
  "version": "2.0.0",
  "tasks": [
    { "label": "build", "type": "shell", "command": "cc", "args": ["-c", "${file}"], },
    { "label": "secret", "command": "x", "hide": true },
    { "type": "npm", "script": "dev", "path": "web/" },
    { "type": "shell", "command": "make all" },
    { "label": "all", "dependsOn": ["build", { "type": "npm", "script": "dev" }], "dependsOrder": "sequence" },
    { "label": "build", "command": "again" },
  ],
}"#,
        );
        let rows: Vec<_> = (all.iter())
            .map(|t| (t.name.as_str(), t.shown.as_str(), t.line, t.is_hidden()))
            .collect();
        assert_eq!(
            rows,
            [
                ("build", "cc -c ${file}", 5, false),
                ("secret", "x", 6, true),
                ("npm: dev", "npm run dev", 1, false),
                ("make all", "make all", 1, false),
                ("all", "runs build, npm: dev", 9, false),
            ]
        );
        assert!(all.iter().all(|t| t.disabled().is_none()));
        assert_eq!(custom(&all[2]).cwd.as_deref(), Some("web/"));
        assert_eq!(custom(&all[4]).depends_on, ["build", "npm: dev"]);
        assert!(custom(&all[4]).sequence);
        // Without a type it is a program, not text for the shell.
        assert!(!custom(&all[1]).command.as_ref().unwrap().shell);
    }

    #[test]
    fn options_and_the_part_for_the_system_go_over_the_general_ones() {
        let all = tasks(
            r#"{ "options": { "cwd": "/all", "env": { "A": "all", "B": "all" } }, "tasks": [
            { "label": "a", "type": "shell", "command": "x", "args": ["1"],
              "options": { "env": { "B": "task", "N": 3 } },
              "osx": { "command": "sys", "args": ["2"], "options": { "env": { "C": "sys" } } },
              "linux": { "command": "sys", "args": ["2"], "options": { "env": { "C": "sys" } } },
              "windows": { "command": "win" } } ] }"#,
        );
        assert_eq!(all[0].command, "sys 2");
        let custom = custom(&all[0]);
        assert_eq!(custom.cwd.as_deref(), Some("/all"));
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            custom.env,
            [
                pair("A", "all"),
                pair("B", "task"),
                pair("N", "3"),
                pair("C", "sys")
            ]
        );
    }

    #[test]
    fn what_coris_cannot_do_disables_a_task_with_the_reason() {
        let all = tasks(
            r#"{ "tasks": [
            { "label": "gulp", "type": "gulp", "task": "x" },
            { "label": "setting", "type": "shell", "command": "x ${config:a.b}" },
            { "label": "typo", "type": "shell", "command": "x", "options": { "cwd": "${workspaceFoldr}" } },
            { "label": "shell", "type": "shell", "command": "echo ${HOME} ${PORT:-3000}" },
            { "label": "empty", "type": "shell" },
            { "label": "lost", "type": "shell", "command": "x ${input:nope}" },
            { "label": "asks", "type": "shell", "command": "x ${input:run}" },
            { "label": "matcher", "type": "shell", "command": "x", "problemMatcher": ["$gcc", "$msCompile"] }
            ], "inputs": [{ "id": "run", "type": "command", "command": "ext.pick" }] }"#,
        );
        let reasons: Vec<_> = all.iter().map(|t| t.disabled().unwrap_or("-")).collect();
        assert_eq!(
            reasons,
            [
                "Needs the task type \u{201c}gulp\u{201d} of a VS Code extension",
                "Uses ${config:a.b}, which Coris does not have",
                "Uses ${workspaceFoldr}, which Coris does not have",
                "-",
                "Has no command",
                "The file has no input \u{201c}nope\u{201d}",
                "The input \u{201c}run\u{201d} needs a command of VS Code",
                "-",
            ]
        );
        assert_eq!(
            custom(&all[7]).note.as_deref(),
            Some(
                "Problems are not read: Coris does not have the matcher \u{201c}$msCompile\u{201d}"
            )
        );
        assert!(all[7].matchers(Path::new("/w"), Path::new("/w")).is_empty());
        assert!(!all[3].matchers(Path::new("/w"), Path::new("/w")).is_empty());
    }

    #[test]
    fn inputs_are_read_once_each_with_their_kind() {
        let all = tasks(
            r#"{ "tasks": [{ "label": "a", "type": "shell", "command": "x ${input:who} ${input:who} ${input:env} ${input:key}" }],
            "inputs": [
              { "id": "who", "type": "promptString", "description": "Your name", "default": "me" },
              { "id": "key", "type": "promptString", "password": true },
              { "id": "env", "type": "pickString", "options": ["dev", { "label": "Live", "value": "prod" }], "default": "dev" }
            ] }"#,
        );
        let inputs = &custom(&all[0]).inputs;
        let ids: Vec<_> = inputs.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["who", "env", "key"]);
        assert_eq!(
            (inputs[0].description.as_str(), inputs[0].default.as_str()),
            ("Your name", "me")
        );
        assert_eq!(inputs[2].kind, InputKind::Text { password: true });
        let InputKind::Choice(options) = &inputs[1].kind else {
            panic!("a choice");
        };
        assert_eq!(options[1], ("Live".to_owned(), "prod".to_owned()));
    }

    #[test]
    fn a_file_that_cannot_be_read_says_why() {
        assert!(vscode_tasks("{ \"tasks\": [", Path::new("/w")).is_err());
        assert_eq!(
            vscode_tasks(
                r#"{ "version": "0.1.0", "command": "make" }"#,
                Path::new("/w")
            ),
            Err("Written for an old version of VS Code".into())
        );
        assert!(tasks("{}").is_empty());
    }
}
