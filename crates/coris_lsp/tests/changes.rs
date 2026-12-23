//! What servers change (`075`), against the scripted fake server: code
//! actions, rename, format, and the changes a server asks for itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use coris_lsp::actions::{Action, Group, merge};
use coris_lsp::change::{ChangeError, Refused, Seen};
use coris_lsp::completion::CompletionItem;
use coris_lsp::plan::plan;
use coris_lsp::testing::Script;
use coris_lsp::{Edit, Launcher, LspEvent, Registry, ServerKey};
use coris_settings::{LspFolderSettings, LspServerSettings, LspSettings};
use futures::channel::mpsc::UnboundedReceiver;
use futures::executor::block_on;
use serde_json::{Value, json};

/// A folder with servers `one` and `two` on, in this order, for `.txt`.
struct Fixture {
    registry: Registry,
    events: UnboundedReceiver<LspEvent>,
    _dir: tempfile::TempDir,
    folder: PathBuf,
    asked: Vec<LspEvent>,
}

fn caps() -> Value {
    let mut caps = Script::default_capabilities();
    let more = json!({
        "codeActionProvider": { "resolveProvider": true },
        "executeCommandProvider": { "commands": ["fake.fix"] },
        "renameProvider": { "prepareProvider": true },
        "documentFormattingProvider": true,
        "documentRangeFormattingProvider": true
    });
    caps.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    caps
}

fn able(script: Script) -> Script {
    Script {
        capabilities: Some(script.capabilities.clone().unwrap_or_else(caps)),
        ..script
    }
}

fn fixture(scripts: Vec<Script>) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let folder = std::fs::canonicalize(dir.path()).unwrap();
    let mut settings = LspSettings::default();
    settings.folders.insert(
        coris_settings::folder_key(&folder),
        LspFolderSettings {
            enabled: true,
            ..Default::default()
        },
    );
    let names = ["one", "two"];
    for name in &names[..scripts.len()] {
        settings.servers.insert(
            (*name).into(),
            LspServerSettings {
                command: Some((*name).into()),
                extensions: vec!["txt".into()],
                ..Default::default()
            },
        );
    }
    let count = scripts.len();
    let mut registry = Registry::new(
        Vec::new(),
        folder.join(".data"),
        Launcher::Fake(Arc::new(move |def| {
            scripts[usize::from(def.name == "two")].clone()
        })),
    )
    .with_timeout(Duration::from_millis(400));
    let events = registry.take_events().unwrap();
    registry.apply(plan(&folder, &settings, true));
    let mut f = Fixture {
        registry,
        events,
        _dir: dir,
        folder,
        asked: Vec::new(),
    };
    f.registry
        .open(&f.file("a.txt"), "héllo world\nsecond line\n");
    f.pump("running", |f| f.registry.running() == count);
    f
}

impl Fixture {
    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        std::fs::write(self.file(name), text).unwrap();
        // The next request is later than this, also by a coarse clock.
        std::thread::sleep(Duration::from_millis(20));
        self.file(name)
    }

    fn key(&self, server: &str) -> ServerKey {
        ServerKey {
            project_root: self.folder.clone(),
            server: server.into(),
        }
    }

    fn pump(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            match self.events.try_recv() {
                Ok(event @ LspEvent::ApplyEdit { .. }) => self.asked.push(event),
                Ok(event) => {
                    self.registry.handle(event);
                }
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    fn actions(&self, range: std::ops::Range<usize>, only: bool) -> Vec<Vec<Action>> {
        let asked = self.registry.code_actions(&self.file("a.txt"), range, only);
        asked
            .into_iter()
            .map(|(_, answer)| block_on(answer).unwrap_or_default())
            .collect()
    }

    fn rename(&self) -> Result<coris_lsp::change::Change, ChangeError> {
        block_on(self.registry.rename(&self.file("a.txt"), 1, "new").unwrap())
    }
}

fn uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

fn edit(line: u32, from: u32, to: u32, text: &str) -> Value {
    json!({ "range": { "start": { "line": line, "character": from },
                       "end": { "line": line, "character": to } }, "newText": text })
}

fn of(range: std::ops::Range<usize>, text: &str) -> Edit {
    Edit {
        range,
        text: text.into(),
    }
}

/// `{uri: edits}` over `files`.
fn changes(files: &[(&Path, Value)]) -> Value {
    let map: serde_json::Map<_, _> = files
        .iter()
        .map(|(p, edits)| (uri(p), edits.clone()))
        .collect();
    json!({ "changes": map })
}

/// A script that answers renames in turn, once the folder is known: the
/// fixture is made first, its answers are read from the shared list.
fn renaming(make: impl Fn(&Path) -> Value) -> Result<coris_lsp::change::Change, ChangeError> {
    renaming_with(make, |_| {})
}

fn renaming_with(
    make: impl Fn(&Path) -> Value,
    prepare: impl Fn(&mut Fixture),
) -> Result<coris_lsp::change::Change, ChangeError> {
    let answer: Arc<std::sync::Mutex<Value>> = Arc::default();
    let script = able(Script {
        shared_reply: Some(("textDocument/rename".into(), answer.clone())),
        ..Default::default()
    });
    let mut f = fixture(vec![script]);
    f.write("b.txt", "one two\r\nthree\r\n");
    f.write("bom.txt", "\u{feff}one two\nthree\n");
    prepare(&mut f);
    *answer.lock().unwrap() = make(&f.folder);
    f.rename()
}

#[test]
fn both_forms_of_a_change_come_out_in_bytes() {
    let made = renaming(|dir| {
        changes(&[
            (
                &dir.join("a.txt"),
                json!([edit(1, 0, 6, "2nd"), edit(0, 1, 2, "e")]),
            ),
            (&dir.join("b.txt"), json!([edit(1, 0, 99, "3")])),
            (
                &dir.join("bom.txt"),
                json!([edit(0, 0, 0, "0"), edit(1, 0, 5, "3")]),
            ),
        ])
    })
    .unwrap();
    let by_name = |n: usize| (&made.files[n].path, &made.files[n].edits);
    assert_eq!(made.files.len(), 3);
    assert!(by_name(0).0.ends_with("a.txt"));
    assert_eq!(*by_name(0).1, [of(1..3, "e"), of(13..19, "2nd")]);
    assert_eq!(made.files[0].seen, Seen::Open { version: 0 });
    // The end of a line is before its `\r\n`.
    assert_eq!(*by_name(1).1, [of(9..14, "3")]);
    assert!(matches!(made.files[1].seen, Seen::Disk { len: 16, .. }));
    // Past the byte order mark.
    assert_eq!(*by_name(2).1, [of(3..3, "0"), of(11..16, "3")]);

    let made = renaming(|dir| {
        json!({ "documentChanges": [
            { "textDocument": { "uri": uri(&dir.join("a.txt")), "version": 0 },
              // Two insertions at one place keep their order.
              "edits": [edit(0, 0, 0, "x"), edit(0, 0, 0, "y"), edit(0, 0, 1, "H")] },
            { "textDocument": { "uri": uri(&dir.join("b.txt")), "version": null },
              "edits": [] },
        ] })
    })
    .unwrap();
    assert_eq!(made.files.len(), 1, "a file without edits is left out");
    assert_eq!(
        made.files[0].edits,
        [of(0..0, "x"), of(0..0, "y"), of(0..1, "H")]
    );
}

#[test]
fn a_change_that_cannot_be_made_is_refused_whole() {
    let refused = |made: Result<_, ChangeError>| match made {
        Err(ChangeError::Refused(why)) => why,
        other => panic!("{other:?}"),
    };
    let a = |dir: &Path| (dir.join("a.txt"), json!([edit(0, 0, 1, "x")]));
    let operation = |op: fn(&Path) -> Value| {
        refused(renaming(move |dir| {
            json!({ "documentChanges": [
                { "textDocument": { "uri": uri(&dir.join("a.txt")), "version": 0 },
                  "edits": [edit(0, 0, 1, "x")] },
                op(dir)
            ] })
        }))
    };
    for op in [
        (|d| json!({ "kind": "create", "uri": uri(&d.join("c.txt")) })) as fn(&Path) -> Value,
        |d| {
            json!({ "kind": "rename", "oldUri": uri(&d.join("b.txt")),
                        "newUri": uri(&d.join("c.txt")) })
        },
        |d| json!({ "kind": "delete", "uri": uri(&d.join("b.txt")) }),
    ] {
        assert_eq!(operation(op), Refused::FilesMoved);
    }
    // Overlapping edits, and an address that is no file.
    let made = renaming(|dir| {
        let edits = json!([edit(0, 0, 3, "x"), edit(0, 2, 4, "y")]);
        changes(&[(&dir.join("a.txt"), edits)])
    });
    assert_eq!(refused(made), Refused::Invalid);
    let made = renaming(|_| json!({ "changes": { "untitled:x": [edit(0, 0, 1, "x")] } }));
    assert_eq!(refused(made), Refused::Invalid);
    // A missing file.
    let made = renaming(|dir| {
        let (path, edits) = a(dir);
        changes(&[
            (&path, edits),
            (&dir.join("gone.txt"), json!([edit(0, 0, 1, "x")])),
        ])
    });
    assert!(matches!(refused(made), Refused::Unreadable(p) if p.ends_with("gone.txt")));
    // Servers differ in how they count the first line of such a file.
    let made = renaming(|dir| changes(&[(&dir.join("bom.txt"), json!([edit(0, 0, 3, "1")]))]));
    assert!(matches!(refused(made), Refused::Marked(p) if p.ends_with("bom.txt")));
    // Another version than the one asked about.
    let made = renaming(|dir| {
        json!({ "documentChanges": [{
            "textDocument": { "uri": uri(&dir.join("a.txt")), "version": 7 },
            "edits": [edit(0, 0, 1, "x")]
        }] })
    });
    assert!(matches!(refused(made), Refused::Stale(p) if p.ends_with("a.txt")));
}

#[test]
fn a_text_that_changed_since_the_question_refuses_the_change() {
    let answer = Arc::new(std::sync::Mutex::new(Value::Null));
    let script = able(Script {
        shared_reply: Some(("textDocument/rename".into(), answer.clone())),
        ..Default::default()
    });
    let mut f = fixture(vec![script]);
    let (a, b) = (f.file("a.txt"), f.write("b.txt", "one\n"));
    *answer.lock().unwrap() = changes(&[(&a, json!([edit(0, 0, 1, "x")]))]);
    let request = f.registry.rename(&a, 1, "new").unwrap();
    f.registry.sync(&a, "other");
    let stale = |path: &Path| Err(ChangeError::Refused(Refused::Stale(path.to_path_buf())));
    assert_eq!(block_on(request), stale(&a));
    // A closed file written after the question, by an agent.
    *answer.lock().unwrap() = changes(&[(&b, json!([edit(0, 0, 1, "x")]))]);
    let request = f.registry.rename(&a, 1, "new").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&b, "two\n").unwrap();
    assert_eq!(block_on(request), stale(&b));
    // Written before the next one, it is as the server knows it.
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(f.rename().unwrap().files.len(), 1);
}

#[test]
fn servers_are_told_what_coris_can_do() {
    let script = able(Script::default());
    let recorder = script.recorder.clone();
    let f = fixture(vec![script, Script::default()]);
    let init = &recorder.with("initialize")[0]["params"]["capabilities"];
    let edits = &init["workspace"]["workspaceEdit"];
    assert_eq!(edits["documentChanges"], true);
    assert_eq!(edits["resourceOperations"], json!([]));
    assert_eq!(init["workspace"]["applyEdit"], true);
    let text = &init["textDocument"];
    assert_eq!(text["codeAction"]["disabledSupport"], true);
    assert_eq!(
        text["codeAction"]["resolveSupport"]["properties"],
        json!(["edit"])
    );
    assert_eq!(text["rename"]["prepareSupport"], true);
    let item = &text["completion"]["completionItem"];
    assert_eq!(item["snippetSupport"], true);
    let later = item["resolveSupport"]["properties"].as_array().unwrap();
    assert!(later.contains(&json!("additionalTextEdits")));
    let call = &text["signatureHelp"]["signatureInformation"];
    assert_eq!(call["parameterInformation"]["labelOffsetSupport"], true);

    let offers = f.registry.offers(&f.file("a.txt"));
    assert!(offers.code_action && offers.rename);
    assert!(offers.format && offers.format_selection);
    let none = fixture(vec![Script::default()]);
    let offers = none.registry.offers(&none.file("a.txt"));
    assert!(!offers.code_action && !offers.rename);
    assert!(!offers.format && !offers.format_selection);
    assert!(none.registry.rename(&none.file("a.txt"), 0, "x").is_none());
}

#[test]
fn stopped_servers_offer_nothing() {
    let mut f = fixture(vec![able(Script::default())]);
    let key = f.key("one");
    f.registry.stop(&key);
    assert_eq!(f.registry.offers(&f.file("a.txt")), Default::default());
    assert!(f.actions(0..0, false).is_empty());
}

fn problem(line: u32, from: u32, to: u32, name: &str) -> Value {
    json!({ "range": { "start": { "line": line, "character": from },
                       "end": { "line": line, "character": to } },
            "severity": 1, "message": name, "data": { "keep": name } })
}

fn with_problems(script: Script, problems: Value) -> Fixture {
    let mut f = fixture(vec![able(script.publish("a.txt", problems))]);
    f.pump("problems", |f| {
        !f.registry.diagnostics(&f.file("a.txt")).is_empty()
    });
    f
}

#[test]
fn a_cursor_beside_a_problem_asks_for_its_fixes_too() {
    let script = Script::default().reply(
        "textDocument/codeAction",
        json!([{ "title": "Fix it", "kind": "quickfix" }]),
    );
    let recorder = script.recorder.clone();
    let f = with_problems(
        script,
        json!([
            problem(0, 0, 2, "far"),
            problem(0, 6, 8, "near"),
            problem(1, 0, 1, "below")
        ]),
    );
    // At the end of the line; "near" is at bytes 7..9.
    let found = merge(f.actions(12..12, false));
    assert_eq!(found.len(), 1, "asked twice, listed once");
    let asked = recorder.with("textDocument/codeAction");
    assert_eq!(asked.len(), 2);
    let context = |n: usize| &asked[n]["params"]["context"];
    assert_eq!(context(0)["diagnostics"], json!([]));
    assert!(context(0).get("only").is_none());
    assert_eq!(context(1)["only"], json!(["quickfix"]));
    // As the server sent it, its `data` too.
    assert_eq!(context(1)["diagnostics"][0]["data"]["keep"], "near");
    assert_eq!(asked[1]["params"]["range"]["start"]["character"], 6);

    // In the problem there is one question; for the bulb only fixes.
    f.actions(8..8, true);
    let asked = recorder.with("textDocument/codeAction");
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[2]["params"]["context"]["only"], json!(["quickfix"]));
    assert_eq!(
        asked[2]["params"]["context"]["diagnostics"][0]["message"],
        "near"
    );
}

#[test]
fn the_bulb_asks_nobody_on_a_line_without_a_problem() {
    let f = with_problems(Script::default(), json!([problem(1, 0, 1, "below")]));
    assert!(f.actions(0..0, true).is_empty());
    assert_eq!(f.actions(24..24, true).len(), 1);
}

#[test]
fn each_server_answers_on_its_own() {
    let one = able(Script {
        hang: vec!["textDocument/codeAction".into()],
        ..Default::default()
    });
    let two = able(Script::default().reply(
        "textDocument/codeAction",
        json!([
            { "title": "Extract", "kind": "refactor.extract",
              "disabled": { "reason": "Nothing is selected" } },
            { "title": "Import", "kind": "quickfix", "isPreferred": true }
        ]),
    ));
    let f = fixture(vec![one, two]);
    let mut asked = f
        .registry
        .code_actions(&f.file("a.txt"), 0..0, false)
        .into_iter();
    let (slow, waits) = asked.next().unwrap();
    let (quick, answers) = asked.next().unwrap();
    assert_eq!((slow, quick), (f.key("one"), f.key("two")));
    let started = Instant::now();
    let found = block_on(answers).unwrap();
    assert!(started.elapsed() < Duration::from_millis(300));
    assert_eq!(found[0].disabled.as_deref(), Some("Nothing is selected"));
    assert_eq!(found[1].group, Group::QuickFix);
    assert!(found[1].preferred);
    assert!(block_on(waits).unwrap_err().contains("did not answer"));
}

#[test]
fn an_entry_is_resolved_when_it_is_picked() {
    let script = able(
        Script::default()
            .reply(
                "textDocument/codeAction",
                json!([{ "title": "Fix", "kind": "quickfix", "data": 7 }]),
            )
            .reply(
                "codeAction/resolve",
                json!({ "title": "Fix",
                        "command": { "title": "", "command": "fake.fix", "arguments": [1] } }),
            ),
    );
    let recorder = script.recorder.clone();
    let f = fixture(vec![script]);
    let action = f.actions(0..0, false).remove(0).remove(0);
    assert!(recorder.with("codeAction/resolve").is_empty());
    let picked = block_on(f.registry.pick_action(&action).unwrap()).unwrap();
    assert_eq!(recorder.with("codeAction/resolve")[0]["params"]["data"], 7);
    assert!(picked.change.is_none());
    let command = picked.command.unwrap();
    block_on(f.registry.run_command(&action.server, &command).unwrap()).unwrap();
    let ran = &recorder.with("workspace/executeCommand")[0]["params"];
    assert_eq!(*ran, json!({ "command": "fake.fix", "arguments": [1] }));
}

#[test]
fn another_editors_command_is_not_sent() {
    let script = able(Script::default().reply(
        "textDocument/codeAction",
        json!([
            { "title": "Show", "command": "editor.show" },
            { "title": "Both", "kind": "refactor", "edit": { "changes": {} },
              "command": { "title": "", "command": "editor.rename" } }
        ]),
    ));
    let recorder = script.recorder.clone();
    let f = fixture(vec![script]);
    let actions = f.actions(0..0, false).remove(0);
    let picked = block_on(f.registry.pick_action(&actions[0]).unwrap());
    assert_eq!(picked, Err(ChangeError::Refused(Refused::Foreign)));
    // With an edit of its own the entry still works.
    let picked = block_on(f.registry.pick_action(&actions[1]).unwrap()).unwrap();
    assert!(picked.change.is_some() && picked.command.is_none());
    assert!(recorder.with("workspace/executeCommand").is_empty());
}

#[test]
fn only_a_running_command_may_ask_for_changes() {
    let nothing = json!({ "changes": {} });
    let running = able(Script {
        edit_at_start: Some(nothing.clone()),
        edit_during: vec![nothing.clone(), nothing.clone()],
        edit_after: Some(nothing.clone()),
        ..Default::default()
    })
    .reply(
        "textDocument/codeAction",
        json!([{ "title": "Run", "command": "fake.fix" }]),
    );
    // This one asks at the same time, but runs no command.
    let other = able(Script {
        edit_at_start: Some(nothing),
        ..Default::default()
    });
    let (recorder, others) = (running.recorder.clone(), other.recorder.clone());
    let mut f = fixture(vec![running, other]);
    let no = json!({ "applied": false });
    let at_start = recorder.clone();
    f.pump("the refusals", |_| {
        at_start.answer("edit-start").is_some() && others.answer("edit-start").is_some()
    });
    assert_eq!(recorder.answer("edit-start").unwrap()["result"], no);
    assert_eq!(others.answer("edit-start").unwrap()["result"], no);
    assert!(f.asked.is_empty());

    let action = f.actions(0..0, false).remove(0).remove(0);
    let command = block_on(f.registry.pick_action(&action).unwrap())
        .unwrap()
        .command
        .unwrap();
    block_on(f.registry.run_command(&action.server, &command).unwrap()).unwrap();
    f.pump("the edit after the command", |_| {
        recorder.answer("edit-after").is_some()
    });
    f.pump("both edits", |f| f.asked.len() == 2);
    assert_eq!(recorder.answer("edit-after").unwrap()["result"], no);
    // One is made, the other dropped.
    let made = f.asked.remove(0);
    let LspEvent::ApplyEdit { server, reply, .. } = made else {
        panic!()
    };
    assert_eq!(server, f.key("one"));
    reply.applied();
    f.asked.clear();
    f.pump("the answers", |_| recorder.answer("edit-1").is_some());
    let yes = json!({ "applied": true });
    assert_eq!(recorder.answer("edit-0").unwrap()["result"], yes);
    assert_eq!(recorder.answer("edit-1").unwrap()["result"], no);
}

#[test]
fn a_place_is_checked_before_a_rename() {
    let word = Some((0..6, "héllo".to_owned()));
    let range = json!({ "start": { "line": 0, "character": 0 },
                        "end": { "line": 0, "character": 5 } });
    let script = Script {
        calls: BTreeMap::from([(
            "textDocument/prepareRename".to_owned(),
            vec![
                range.clone(),
                json!({ "range": range, "placeholder": "name" }),
                json!({ "defaultBehavior": true }),
                Value::Null,
                json!({ "error": { "code": -32602, "message": "No references found" } }),
            ],
        )]),
        ..Default::default()
    };
    let f = fixture(vec![able(script)]);
    let ask = |f: &Fixture, at| {
        block_on(f.registry.prepare_rename(&f.file("a.txt"), at).unwrap()).unwrap()
    };
    assert_eq!(ask(&f, 1), word);
    assert_eq!(ask(&f, 1), Some((0..6, "name".to_owned())));
    assert_eq!(ask(&f, 1), word);
    assert_eq!(ask(&f, 1), None);
    assert_eq!(ask(&f, 1), None);

    // Without the check, the word at the cursor.
    let mut plain = caps();
    plain["renameProvider"] = json!(true);
    let f = fixture(vec![Script {
        capabilities: Some(plain),
        ..Default::default()
    }]);
    assert_eq!(ask(&f, 1), word);
    assert_eq!(ask(&f, 6), word);
    assert_eq!(f.rename(), Ok(Default::default()), "nothing to change");
}

#[test]
fn a_refused_name_says_why_and_the_first_server_that_can_is_asked() {
    let without = Script {
        capabilities: Some(Script::default_capabilities()),
        ..Default::default()
    };
    let two = able(Script::default().reply(
        "textDocument/rename",
        json!({ "error": { "code": -32602, "message": "Invalid name `1x`" } }),
    ));
    let f = fixture(vec![without, two]);
    assert_eq!(
        f.rename(),
        Err(ChangeError::Server("Invalid name `1x`".into()))
    );
}

/// rust-analyzer drops a rename asked right after it heard of changed files.
#[test]
fn a_request_dropped_over_changed_files_is_sent_again() {
    let dropped = json!({ "error": { "code": -32801, "message": "content modified" } });
    let script = able(Script {
        calls: [(
            "textDocument/rename".to_owned(),
            vec![dropped.clone(), dropped.clone(), Value::Null],
        )]
        .into(),
        ..Default::default()
    });
    let recorder = script.recorder.clone();
    let f = fixture(vec![script]);
    assert_eq!(f.rename(), Ok(Default::default()));
    assert_eq!(recorder.with("textDocument/rename").len(), 3);

    // One that never stops is given up.
    let script = able(Script::default().reply("textDocument/rename", dropped));
    let f = fixture(vec![script]);
    assert_eq!(
        f.rename(),
        Err(ChangeError::Server("The files changed meanwhile".into()))
    );
}

#[test]
fn formatting_sends_the_indentation_and_keeps_what_is_the_same() {
    let script = able(
        Script {
            hang: vec!["textDocument/rangeFormatting".into()],
            ..Default::default()
        }
        .reply(
            "textDocument/formatting",
            json!([{ "range": { "start": { "line": 0, "character": 0 },
                                "end": { "line": 9, "character": 0 } },
                     "newText": "héllo  world\n\tsecond line\n" }]),
        ),
    );
    let recorder = script.recorder.clone();
    let mut f = fixture(vec![script]);
    let path = f.file("a.txt");
    let edits = block_on(f.registry.format(&path, None, (4, true), None).unwrap()).unwrap();
    assert_eq!(edits, [of(7..7, " "), of(13..13, "\t")]);
    assert_eq!(
        recorder.with("textDocument/formatting")[0]["params"]["options"],
        json!({ "tabSize": 4, "insertSpaces": false })
    );
    let short = Some(Duration::from_millis(100));
    let request = f.registry.format(&path, Some(0..3), (2, false), short);
    let started = Instant::now();
    let silent = block_on(request.unwrap());
    assert_eq!(
        silent,
        Err(ChangeError::Server("one did not answer".into()))
    );
    assert!(started.elapsed() < Duration::from_millis(390));
    let request = f.registry.format(&path, None, (4, true), None).unwrap();
    f.registry.sync(&path, "other");
    assert_eq!(
        block_on(request),
        Err(ChangeError::Refused(Refused::Stale(path)))
    );
}

/// A list of one item, `item`, by a server that resolves items or not.
fn completing(resolves: bool, item: Value, script: Script) -> (Fixture, CompletionItem) {
    let mut caps = caps();
    caps["completionProvider"] = json!({ "resolveProvider": resolves });
    let script = Script {
        capabilities: Some(caps),
        ..script.reply("textDocument/completion", json!([item]))
    };
    let f = fixture(vec![script]);
    let asked = f.registry.completion(&f.file("a.txt"), 6, None).unwrap();
    let item = block_on(asked).unwrap().items.remove(0);
    (f, item)
}

#[test]
fn an_import_comes_with_the_list_or_once_the_item_is_asked_for() {
    let import = json!([edit(1, 0, 0, "b\r\n"), edit(0, 0, 2, "use é;\n")]);
    let extra = [of(0..3, "use é;\n"), of(13..13, "b\n")];
    let whole = json!({ "label": "x", "data": 7, "additionalTextEdits": import,
                        "documentation": "Docs", "detail": "fn()" });

    let script = Script::default();
    let recorder = script.recorder.clone();
    let (f, item) = completing(false, whole.clone(), script);
    let path = f.file("a.txt");
    let got = block_on(f.registry.resolve_completion(&path, &item).unwrap()).unwrap();
    assert_eq!(got.extra, extra);
    assert!(recorder.with("completionItem/resolve").is_empty());

    let script = Script::default().reply("completionItem/resolve", whole);
    let recorder = script.recorder.clone();
    let (f, item) = completing(true, json!({ "label": "x", "data": 7 }), script);
    let elsewhere = f.registry.resolve_completion(&path, &item);
    assert!(elsewhere.is_none(), "a file of another folder");
    let path = f.file("a.txt");
    let got = block_on(f.registry.resolve_completion(&path, &item).unwrap()).unwrap();
    assert_eq!(got.extra, extra);
    assert_eq!(got.docs.as_deref(), Some("Docs"));
    assert_eq!(got.detail.as_deref(), Some("fn()"));
    let asked = &recorder.with("completionItem/resolve")[0]["params"];
    assert_eq!(asked["data"], 7, "as the server sent it");
}

#[test]
fn a_call_is_asked_for_its_parameters() {
    let mut caps = caps();
    caps["signatureHelpProvider"] = json!({ "triggerCharacters": ["(", ","] });
    let help = json!({ "signatures": [{ "label": "f(a)" }] });
    let answers = vec![help, Value::Null];
    let script = Script {
        capabilities: Some(caps),
        calls: BTreeMap::from([("textDocument/signatureHelp".into(), answers)]),
        ..Script::default()
    };
    let recorder = script.recorder.clone();
    let f = fixture(vec![script]);
    let path = f.file("a.txt");
    assert!(f.registry.offers(&path).signature);
    assert_eq!(f.registry.signature_triggers(&path), ["(", ","]);
    let ask = || block_on(f.registry.signatures(&path, 3).unwrap()).unwrap();
    assert_eq!(ask().unwrap().items[0].label, "f(a)");
    assert_eq!(ask(), None);
    let place = &recorder.with("textDocument/signatureHelp")[0]["params"]["position"];
    assert_eq!(*place, json!({ "line": 0, "character": 2 }));
    let none = fixture(vec![Script::default()]);
    assert!(none.registry.signatures(&none.file("a.txt"), 0).is_none());
    assert!(!none.registry.offers(&none.file("a.txt")).signature);
}
