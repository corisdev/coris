//! The registry against the scripted fake server (T014, T015).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use coris_lsp::calls::{Call, Direction};
use coris_lsp::plan::plan;
use coris_lsp::testing::Script;
use coris_lsp::{Edit, Launcher, LspEvent, Offers, Registry, ServerKey, ServerState, Standing};
use coris_settings::{LspFolderSettings, LspServerSettings, LspSettings};
use futures::channel::mpsc::UnboundedReceiver;
use serde_json::json;

struct Fixture {
    registry: Registry,
    events: UnboundedReceiver<LspEvent>,
    folder: tempfile::TempDir,
    script: Script,
}

/// Settings with only the declared `fake` server, for `.txt` files, and
/// `folder` switched on or off.
fn settings(folder: &Path, enabled: bool) -> LspSettings {
    let mut settings = LspSettings::default();
    settings.folders.insert(
        coris_settings::folder_key(folder),
        LspFolderSettings {
            enabled,
            ..Default::default()
        },
    );
    for builtin in ["rust-analyzer", "taplo"] {
        settings.servers.insert(
            builtin.into(),
            LspServerSettings {
                enabled: false,
                ..Default::default()
            },
        );
    }
    settings.servers.insert(
        "fake".into(),
        LspServerSettings {
            command: Some("fake".into()),
            extensions: vec!["txt".into()],
            ..Default::default()
        },
    );
    settings
}

fn fixture(script: Script, enabled: bool, trusted: bool) -> Fixture {
    fixture_at(
        tempfile::tempdir().expect("temp dir"),
        script,
        enabled,
        trusted,
    )
}

fn fixture_at(folder: tempfile::TempDir, script: Script, enabled: bool, trusted: bool) -> Fixture {
    let given = script.clone();
    let mut registry = Registry::new(
        Vec::new(),
        folder.path().join(".data"),
        Launcher::Fake(Arc::new(move |_| given.clone())),
    )
    .with_timeout(Duration::from_millis(300));
    let events = registry.take_events().expect("events");
    registry.apply(plan(
        folder.path(),
        &settings(folder.path(), enabled),
        trusted,
    ));
    Fixture {
        registry,
        events,
        folder,
        script,
    }
}

impl Fixture {
    fn key(&self) -> ServerKey {
        ServerKey {
            project_root: self.folder.path().to_path_buf(),
            server: "fake".into(),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn state(&self) -> ServerState {
        self.registry.state(&self.key())
    }

    /// Feeds events into the registry until `done` holds, for up to 3 s.
    fn pump_until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            match self.events.try_recv() {
                Ok(event) => {
                    self.registry.handle(event);
                }
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    fn running(&mut self) {
        self.pump_until("running", |f| f.state().is_running());
    }

    fn sent(&mut self, method: &str, count: usize) {
        let recorder = self.script.recorder.clone();
        self.pump_until(method, |_| recorder.with(method).len() >= count);
    }
}

#[test]
fn not_trusted_or_off_starts_nothing() {
    for (enabled, trusted) in [(true, false), (false, true)] {
        let mut f = fixture(Script::default(), enabled, trusted);
        let path = f.file("a.txt");
        f.registry.open(&path, "hello");
        std::thread::sleep(Duration::from_millis(100));
        while let Ok(event) = f.events.try_recv() {
            f.registry.handle(event);
        }
        assert_eq!(f.state(), ServerState::Off);
        assert!(f.script.recorder.messages().is_empty());
        assert_eq!(f.registry.running(), 0);
    }
}

#[test]
fn starts_on_first_matching_file_and_opens_it_at_the_gate() {
    let mut f = fixture(Script::default(), true, true);
    f.registry.open(&f.file("notes.md"), "# not served");
    assert_eq!(f.state(), ServerState::Off, "no file of its language yet");

    let path = f.file("a.txt");
    f.registry.open(&path, "one");
    // Edited while starting: didOpen at the gate carries the newer text.
    f.registry.edit(
        &path,
        &[Edit {
            range: 3..3,
            text: " two".into(),
        }],
    );
    f.running();
    f.sent("textDocument/didOpen", 1);
    let methods = f.script.recorder.methods();
    assert_eq!(
        &methods[..3],
        ["initialize", "initialized", "textDocument/didOpen"]
    );
    let open = &f.script.recorder.with("textDocument/didOpen")[0];
    assert_eq!(open["params"]["textDocument"]["text"], "one two");
    assert_eq!(open["params"]["textDocument"]["languageId"], "txt");
    assert!(f.script.recorder.with("textDocument/didChange").is_empty());
    let init = &f.script.recorder.with("initialize")[0];
    assert_eq!(
        init["params"]["capabilities"]["general"]["positionEncodings"],
        json!(["utf-16"])
    );
}

#[test]
fn edits_are_sent_incrementally_in_utf16() {
    let mut f = fixture(Script::default(), true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "héllo\nworld");
    f.running();
    f.sent("textDocument/didOpen", 1);
    // Replace "world" (bytes 7..12) on line 1.
    f.registry.edit(
        &path,
        &[Edit {
            range: 7..12,
            text: "there".into(),
        }],
    );
    f.sent("textDocument/didChange", 1);
    let change = &f.script.recorder.with("textDocument/didChange")[0];
    assert_eq!(change["params"]["textDocument"]["version"], 1);
    let event = &change["params"]["contentChanges"][0];
    assert_eq!(event["text"], "there");
    assert_eq!(
        event["range"]["start"],
        json!({ "line": 1, "character": 0 })
    );
    assert_eq!(event["range"]["end"], json!({ "line": 1, "character": 5 }));
}

#[test]
fn diagnostics_arrive_and_follow_edits() {
    let script = Script::default().publish(
        "a.txt",
        json!([{
            "range": { "start": { "line": 0, "character": 6 },
                       "end": { "line": 0, "character": 9 } },
            "severity": 1, "message": "bad word", "source": "fake"
        }]),
    );
    let mut f = fixture(script, true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "hello bad");
    f.pump_until("diagnostics", |f| {
        !f.registry.diagnostics(&f.file("a.txt")).is_empty()
    });
    let diagnostics = f.registry.diagnostics(&path);
    assert_eq!(diagnostics[0].range, 6..9);
    assert_eq!((diagnostics[0].line, diagnostics[0].column), (1, 7));
    assert_eq!(f.registry.counts(f.folder.path()), (1, 0));

    // Typing before the error moves it until the server answers again.
    f.registry.edit(
        &path,
        &[Edit {
            range: 0..0,
            text: "oh ".into(),
        }],
    );
    assert_eq!(f.registry.diagnostics(&path)[0].range, 9..12);
}

#[test]
fn progress_shows_while_indexing() {
    let script = Script {
        progress: Some("Indexing".into()),
        ..Default::default()
    };
    let mut f = fixture(script, true, true);
    f.registry.open(&f.file("a.txt"), "x");
    f.pump_until("progress to end", |f| {
        matches!(f.state(), ServerState::Running { progress: None, .. })
            && f.script.recorder.with("initialized").len() == 1
    });
}

#[test]
fn requests_answer_and_time_out() {
    let script = Script {
        hang: vec!["textDocument/definition".into()],
        ..Default::default()
    }
    .reply(
        "textDocument/hover",
        json!({ "contents": { "kind": "markdown", "value": "**fn** hello" } }),
    );
    let mut f = fixture(script, true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "hello");
    f.running();

    let hover = f.registry.hover(&path, 1).expect("hover request");
    let info = futures::executor::block_on(hover).expect("answer");
    assert!(info.is_some());

    let started = Instant::now();
    let definition = f.registry.definition(&path, 1).expect("definition request");
    let result = futures::executor::block_on(definition);
    assert!(result.is_err(), "a hung request fails at its timeout");
    assert!(started.elapsed() < Duration::from_secs(2));
    f.sent("$/cancelRequest", 1);
}

#[test]
fn an_empty_hover_is_none() {
    let script = Script::default().reply(
        "textDocument/hover",
        json!({ "contents": { "kind": "markdown", "value": "  " } }),
    );
    let mut f = fixture(script, true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "hello");
    f.running();
    let hover = f.registry.hover(&path, 1).expect("hover request");
    assert_eq!(futures::executor::block_on(hover), Ok(None));

    // An answer for an older version of the text is dropped.
    let mut f = fixture(
        Script::default().reply(
            "textDocument/hover",
            json!({ "contents": { "kind": "markdown", "value": "**fn** hello" } }),
        ),
        true,
        true,
    );
    let path = f.file("a.txt");
    f.registry.open(&path, "hello");
    f.running();
    let hover = f.registry.hover(&path, 1).expect("hover request");
    f.registry.sync(&path, "hello there");
    assert_eq!(futures::executor::block_on(hover), Ok(None));

    // So is a completion list.
    let mut f = fixture(
        Script::default().reply("textDocument/completion", json!([{ "label": "hello" }])),
        true,
        true,
    );
    let path = f.file("a.txt");
    f.registry.open(&path, "hel");
    f.running();
    let fresh = f
        .registry
        .completion(&path, 3, None)
        .expect("completion request");
    assert_eq!(futures::executor::block_on(fresh).unwrap().items.len(), 1);
    let stale = f
        .registry
        .completion(&path, 3, None)
        .expect("completion request");
    f.registry.sync(&path, "help");
    assert!(futures::executor::block_on(stale).unwrap().items.is_empty());

    // A null answer (the default) too.
    let mut f = fixture(Script::default(), true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "hello");
    f.running();
    let hover = f.registry.hover(&path, 1).expect("hover request");
    assert_eq!(futures::executor::block_on(hover), Ok(None));
}

#[test]
fn definitions_and_references_mark_files_outside_the_folders_read_only() {
    let outside = tempfile::tempdir().expect("temp dir");
    let lib = outside.path().join("lib.txt");
    std::fs::write(&lib, "one\nfn hello\n").unwrap();
    let uri = |p: &std::path::Path| format!("file://{}", p.display());
    let range = |line: u32, start: u32, end: u32| {
        json!({ "start": { "line": line, "character": start },
                "end": { "line": line, "character": end } })
    };
    let folder = tempfile::tempdir().expect("temp dir");
    let a = folder.path().join("a.txt");
    let script = Script::default()
        .reply(
            "textDocument/definition",
            json!([{ "uri": uri(&lib), "range": range(1, 3, 8) }]),
        )
        .reply(
            "textDocument/references",
            json!([{ "uri": uri(&a), "range": range(0, 0, 5) },
                   { "uri": uri(&a), "range": range(0, 0, 5) }]),
        );
    let mut f = fixture_at(folder, script, true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "hello");
    f.running();

    let found = futures::executor::block_on(f.registry.definition(&path, 1).unwrap()).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].line, found[0].column), (2, 4));
    assert_eq!(found[0].range, 7..12);
    assert_eq!(found[0].text, "fn hello");
    assert!(found[0].read_only, "outside every folder");

    // Opened read only, the file goes to the server that answered.
    f.registry.adopt(&lib, f.folder.path());
    f.registry.open(&lib, "one\nfn hello\n");
    f.sent("textDocument/didOpen", 2);

    let found = futures::executor::block_on(f.registry.references(&path, 1).unwrap()).unwrap();
    assert_eq!(found.len(), 1, "duplicates merged");
    assert_eq!(found[0].path, path);
    assert!(!found[0].read_only);
}

#[test]
fn document_symbols_come_back_nested() {
    let range = |l0: u32, c0: u32, l1: u32, c1: u32| json!({ "start": { "line": l0, "character": c0 }, "end": { "line": l1, "character": c1 } });
    let script = Script::default().reply(
        "textDocument/documentSymbol",
        json!([
            { "name": "Order", "kind": 23, "range": range(0, 0, 2, 1),
              "selectionRange": range(0, 7, 0, 12),
              "children": [{ "name": "total", "kind": 6, "range": range(1, 2, 1, 20),
                             "selectionRange": range(1, 5, 1, 10) }] }
        ]),
    );
    let mut f = fixture(script, true, true);
    let path = f.file("a.txt");
    f.registry
        .open(&path, "struct Order {\n  fn total() {}    \n}\n");
    f.running();
    let found = futures::executor::block_on(f.registry.document_symbols(&path).unwrap()).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Order");
    assert_eq!(found[0].children[0].name, "total");
    let chain: Vec<_> = coris_lsp::symbols::symbol_chain(&found, 20)
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(chain, ["Order", "total"]);
}

#[test]
fn workspace_symbols_are_merged_without_duplicates() {
    let folder = tempfile::tempdir().expect("temp dir");
    let a = folder.path().join("a.txt");
    let symbol = json!({ "name": "hello", "kind": 12,
        "location": { "uri": format!("file://{}", a.display()),
                      "range": { "start": { "line": 0, "character": 0 },
                                 "end": { "line": 0, "character": 5 } } } });
    let script = Script::default().reply("workspace/symbol", json!([symbol.clone(), symbol]));
    let mut f = fixture_at(folder, script, true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "hello");
    f.running();
    let found = futures::executor::block_on(f.registry.workspace_symbols("hel"));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "hello");
    assert_eq!(found[0].location.path, path);
    let asked = f.script.recorder.with("workspace/symbol");
    assert_eq!(asked[0]["params"]["query"], "hel");
}

#[test]
fn a_crash_restarts_once_then_fails() {
    let script = Script {
        crash_on: Some("textDocument/didSave".into()),
        stderr: vec!["thread 'main' panicked at boom".into()],
        ..Default::default()
    };
    let mut f = fixture(script, true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "x");
    f.running();

    f.registry.save(&path);
    // Restarted automatically and the document is sent again.
    f.sent("initialize", 2);
    f.running();
    f.sent("textDocument/didOpen", 2);

    f.registry.save(&path);
    f.pump_until("failed", |f| {
        matches!(f.state(), ServerState::Failed { .. })
    });
    let ServerState::Failed { reason } = f.state() else {
        unreachable!()
    };
    assert!(reason.contains("boom"), "reason from stderr: {reason}");
    std::thread::sleep(Duration::from_millis(100));
    while let Ok(event) = f.events.try_recv() {
        f.registry.handle(event);
    }
    assert_eq!(
        f.script.recorder.with("initialize").len(),
        2,
        "no third start"
    );

    // Retry from the menu.
    f.registry.start(&f.key());
    f.running();
}

#[test]
fn stop_and_untrust_stop_the_server_quickly() {
    let mut f = fixture(Script::default(), true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "x");
    f.running();

    let started = Instant::now();
    f.registry.stop(&f.key());
    assert_eq!(f.state(), ServerState::Stopped);
    f.sent("exit", 1);
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(f.script.recorder.methods().contains(&"shutdown".to_owned()));

    f.registry.start(&f.key());
    f.running();
    let started = Instant::now();
    let folder = f.folder.path().to_path_buf();
    f.registry
        .apply(plan(&folder, &settings(&folder, true), false));
    assert_eq!(f.state(), ServerState::Off);
    f.sent("exit", 2);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn split_views_share_one_document() {
    let mut f = fixture(Script::default(), true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "x");
    f.registry.open(&path, "x");
    f.running();
    f.sent("textDocument/didOpen", 1);
    f.registry.close(&path);
    assert_eq!(f.registry.version(&path), Some(0));
    f.registry.close(&path);
    f.sent("textDocument/didClose", 1);
    assert_eq!(f.registry.version(&path), None);
    assert_eq!(f.script.recorder.with("textDocument/didOpen").len(), 1);
}

#[test]
fn nested_folders_use_the_innermost() {
    let f = fixture(Script::default(), true, true);
    let inner: &Path = &f.folder.path().join("inner");
    let mut registry = f.registry;
    registry.apply(plan(inner, &settings(inner, false), true));
    assert_eq!(
        registry.folder_of(&inner.join("a.txt")),
        Some(inner),
        "innermost folder"
    );
    assert_eq!(
        registry.folder_of(&f.folder.path().join("b.txt")),
        Some(f.folder.path())
    );
}

#[test]
fn two_servers_on_one_file_both_get_it_and_their_diagnostics_merge() {
    let folder = tempfile::tempdir().expect("temp dir");
    let mut settings = settings(folder.path(), true);
    settings.servers.insert(
        "lint".into(),
        LspServerSettings {
            command: Some("lint".into()),
            extensions: vec!["txt".into()],
            ..Default::default()
        },
    );
    let problem = |message: &str| {
        json!([{
            "range": { "start": { "line": 0, "character": 0 },
                       "end": { "line": 0, "character": 1 } },
            "severity": 2, "message": message
        }])
    };
    let fake = Script::default().publish("a.txt", problem("from fake"));
    let lint = Script::default().publish("a.txt", problem("from lint"));
    let (given_fake, given_lint) = (fake.clone(), lint.clone());
    let mut registry = Registry::new(
        Vec::new(),
        folder.path().join(".data"),
        Launcher::Fake(Arc::new(move |def| {
            if def.name == "lint" {
                given_lint.clone()
            } else {
                given_fake.clone()
            }
        })),
    );
    let mut events = registry.take_events().expect("events");
    registry.apply(plan(folder.path(), &settings, true));
    let path = folder.path().join("a.txt");
    registry.open(&path, "x");
    let deadline = Instant::now() + Duration::from_secs(3);
    while registry.diagnostics(&path).len() < 2 {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for diagnostics"
        );
        match events.try_recv() {
            Ok(event) => {
                registry.handle(event);
            }
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    let mut messages: Vec<String> = registry
        .diagnostics(&path)
        .into_iter()
        .map(|d| d.message)
        .collect();
    messages.sort();
    assert_eq!(messages, ["from fake", "from lint"]);
    assert_eq!(fake.recorder.with("textDocument/didOpen").len(), 1);
    assert_eq!(lint.recorder.with("textDocument/didOpen").len(), 1);
    let names: Vec<String> = registry
        .servers(folder.path())
        .into_iter()
        .filter(|(_, s)| s.is_running())
        .map(|(d, _)| d.name)
        .collect();
    assert_eq!(names.len(), 2);
}

/// Edge Cases: a file under two workspace folders is served once, by the
/// innermost folder's server.
#[test]
fn nested_folders_serve_a_file_once() {
    let f = fixture(Script::default(), true, true);
    let outer = f.folder.path().to_path_buf();
    let inner = outer.join("inner");
    std::fs::create_dir_all(&inner).unwrap();
    let script = f.script.clone();
    let mut registry = f.registry;
    let mut events = f.events;
    registry.apply(plan(&inner, &settings(&inner, true), true));
    registry.open(&inner.join("a.txt"), "x");
    let inner_key = ServerKey {
        project_root: inner.clone(),
        server: "fake".into(),
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    while !registry.state(&inner_key).is_running() {
        assert!(Instant::now() < deadline, "timed out waiting for inner");
        if let Ok(event) = events.try_recv() {
            registry.handle(event);
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let outer_key = ServerKey {
        project_root: outer,
        server: "fake".into(),
    };
    while script.recorder.with("textDocument/didOpen").is_empty() {
        assert!(Instant::now() < deadline, "timed out waiting for didOpen");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Long enough for a second server to have shown up.
    std::thread::sleep(Duration::from_millis(100));
    while let Ok(event) = events.try_recv() {
        registry.handle(event);
    }
    assert_eq!(registry.state(&outer_key), ServerState::Off);
    assert_eq!(script.recorder.with("initialize").len(), 1);
    assert_eq!(script.recorder.with("textDocument/didOpen").len(), 1);
}

/// Edge Cases: two folders that turn servers on get one process each.
#[test]
fn two_folders_get_two_servers() {
    let mut f = fixture(Script::default(), true, true);
    let other = tempfile::tempdir().unwrap();
    let other_root = other.path().to_path_buf();
    f.registry
        .apply(plan(&other_root, &settings(&other_root, true), true));
    f.registry.open(&f.file("a.txt"), "x");
    f.registry.open(&other_root.join("b.txt"), "y");
    let other_key = ServerKey {
        project_root: other_root,
        server: "fake".into(),
    };
    f.pump_until("both running", |f| {
        f.state().is_running() && f.registry.state(&other_key).is_running()
    });
    assert_eq!(f.script.recorder.with("initialize").len(), 2);
}

/// FR-017: removing a folder, or dropping the registry with its window,
/// stops the servers.
#[test]
fn removing_a_folder_or_closing_stops_its_servers() {
    let mut f = fixture(Script::default(), true, true);
    f.registry.open(&f.file("a.txt"), "x");
    f.running();
    let started = Instant::now();
    let folder = f.folder.path().to_path_buf();
    f.registry.remove_folder(&folder);
    f.sent("exit", 1);
    assert!(started.elapsed() < Duration::from_secs(2));

    let mut f = fixture(Script::default(), true, true);
    f.registry.open(&f.file("a.txt"), "x");
    f.running();
    let recorder = f.script.recorder.clone();
    drop(f.registry);
    let deadline = Instant::now() + Duration::from_secs(2);
    while recorder.with("exit").is_empty() {
        assert!(Instant::now() < deadline, "closing stops the server");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Edge Cases: messages about files outside the folder are ignored.
#[test]
fn diagnostics_for_files_outside_the_folder_are_ignored() {
    let outside = tempfile::tempdir().unwrap();
    let elsewhere = outside.path().join("x.txt");
    std::fs::write(&elsewhere, "x\n").unwrap();
    let folder = tempfile::tempdir().unwrap();
    let inside = folder.path().join("b.txt");
    std::fs::write(&inside, "b\n").unwrap();
    let problem = json!([{ "range": { "start": { "line": 0, "character": 0 },
                                     "end": { "line": 0, "character": 1 } },
                          "severity": 1, "message": "bad" }]);
    let script = Script {
        publish: vec![
            (format!("file://{}", elsewhere.display()), problem.clone()),
            (format!("file://{}", inside.display()), problem),
        ],
        ..Default::default()
    };
    let mut f = fixture_at(folder, script, true, true);
    f.registry.open(&f.file("a.txt"), "x");
    f.running();
    f.pump_until("inside diagnostics", |f| {
        !f.registry.diagnostics(&inside).is_empty()
    });
    assert!(f.registry.diagnostics(&elsewhere).is_empty());
}

/// A registry whose fake servers run only once their package is installed
/// in `<folder>/.data` (`053` T005).
fn needing_install(folder: &tempfile::TempDir) -> (Registry, UnboundedReceiver<LspEvent>) {
    let script = Script::default();
    let mut registry = Registry::new(
        Vec::new(),
        folder.path().join(".data"),
        Launcher::FakeInstalled(Arc::new(move |_| script.clone())),
    );
    let events = registry.take_events().expect("events");
    let mut settings = LspSettings::default();
    settings.folders.insert(
        coris_settings::folder_key(folder.path()),
        LspFolderSettings {
            enabled: true,
            ..Default::default()
        },
    );
    registry.apply(plan(folder.path(), &settings, true));
    (registry, events)
}

fn pump(
    registry: &mut Registry,
    events: &mut UnboundedReceiver<LspEvent>,
    key: &ServerKey,
    what: &str,
    done: impl Fn(&ServerState) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !done(&registry.state(key)) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        match events.try_recv() {
            Ok(event) => {
                registry.handle(event);
            }
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

fn install_fake(data: &Path, package: coris_lsp::defs::Package) {
    let staging = coris_lsp::install::staging_dir(data, package, "1.0.0");
    std::fs::create_dir_all(&staging).unwrap();
    coris_lsp::install::finish(
        &staging,
        &coris_lsp::install::Record {
            package: package.name().into(),
            version: "1.0.0".into(),
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn a_missing_server_waits_for_its_install_then_starts_and_stops_when_removed() {
    use coris_lsp::defs::Package;
    let folder = tempfile::tempdir().unwrap();
    let (mut registry, mut events) = needing_install(&folder);
    let key = ServerKey {
        project_root: folder.path().to_path_buf(),
        server: "taplo".into(),
    };
    registry.open(&folder.path().join("Cargo.toml"), "[package]\n");
    pump(&mut registry, &mut events, &key, "not installed", |s| {
        *s == ServerState::NotInstalled
    });
    // It stays waiting: nothing retries on its own, nothing downloads.
    std::thread::sleep(Duration::from_millis(100));
    while let Ok(event) = events.try_recv() {
        registry.handle(event);
    }
    assert_eq!(registry.state(&key), ServerState::NotInstalled);
    assert!(!folder.path().join(".data/lsp").exists());

    // Another package's install changes nothing.
    install_fake(&folder.path().join(".data"), Package::Yaml);
    registry.installed(Package::Yaml);
    assert_eq!(registry.state(&key), ServerState::NotInstalled);

    install_fake(&folder.path().join(".data"), Package::Taplo);
    registry.installed(Package::Taplo);
    pump(
        &mut registry,
        &mut events,
        &key,
        "running",
        ServerState::is_running,
    );

    coris_lsp::install::uninstall(&folder.path().join(".data"), Package::Taplo).unwrap();
    registry.removed(Package::Taplo);
    pump(
        &mut registry,
        &mut events,
        &key,
        "not installed again",
        |s| *s == ServerState::NotInstalled,
    );
}

#[test]
fn a_folder_that_is_off_never_waits_for_an_install() {
    use coris_lsp::defs::Package;
    let folder = tempfile::tempdir().unwrap();
    let (mut registry, mut events) = needing_install(&folder);
    let mut settings = LspSettings::default();
    settings.folders.insert(
        coris_settings::folder_key(folder.path()),
        LspFolderSettings::default(),
    );
    registry.apply(plan(folder.path(), &settings, true));
    let key = ServerKey {
        project_root: folder.path().to_path_buf(),
        server: "taplo".into(),
    };
    registry.open(&folder.path().join("Cargo.toml"), "[package]\n");
    install_fake(&folder.path().join(".data"), Package::Taplo);
    registry.installed(Package::Taplo);
    std::thread::sleep(Duration::from_millis(100));
    while let Ok(event) = events.try_recv() {
        registry.handle(event);
    }
    assert_eq!(registry.state(&key), ServerState::Off);
}

#[test]
fn a_folder_that_is_on_starts_the_servers_of_its_languages_without_a_file() {
    let mut f = fixture(Script::default(), false, true);
    let folder = f.folder.path().to_path_buf();
    let known: std::collections::BTreeSet<String> = ["fake".to_owned()].into();
    f.registry.set_languages(&folder, known.clone());
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(f.state(), ServerState::Off, "the folder is off");

    // Turned on: it starts with no file open, and opens no document.
    f.registry
        .apply(plan(&folder, &settings(&folder, true), true));
    f.running();
    assert!(f.script.recorder.with("textDocument/didOpen").is_empty());

    // Stopped for this run, it stays stopped when the plan comes again.
    f.registry.stop(&f.key());
    f.registry
        .apply(plan(&folder, &settings(&folder, true), true));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(f.state(), ServerState::Stopped);

    // A folder with no file of its language starts nothing.
    let mut g = fixture(Script::default(), true, true);
    let other = g.folder.path().to_path_buf();
    g.registry
        .set_languages(&other, std::collections::BTreeSet::new());
    std::thread::sleep(Duration::from_millis(50));
    while let Ok(event) = g.events.try_recv() {
        g.registry.handle(event);
    }
    assert_eq!(g.state(), ServerState::Off);
}

/// `084` R4: the same three forms of answer as for a definition.
#[test]
fn type_definitions_and_implementations_answer_like_definitions() {
    let folder = tempfile::tempdir().expect("temp dir");
    let a = format!("file://{}", folder.path().join("a.txt").display());
    let range = |line: u32| {
        json!({ "start": { "line": line, "character": 0 },
                "end": { "line": line, "character": 3 } })
    };
    let script = Script::default()
        .reply(
            "textDocument/typeDefinition",
            json!([{ "targetUri": a, "targetRange": range(1),
                     "targetSelectionRange": range(1) }]),
        )
        .reply(
            "textDocument/implementation",
            json!([{ "uri": a, "range": range(1) }, { "uri": a, "range": range(2) }]),
        );
    let mut f = fixture_at(folder, script, true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, "one\ntwo\ntre\n");
    assert_eq!(f.registry.offers(&path), Offers::default(), "not ready yet");
    f.running();

    let types = f.registry.type_definition(&path, 1).unwrap();
    let types = futures::executor::block_on(types).unwrap();
    assert_eq!(types.iter().map(|l| l.line).collect::<Vec<_>>(), [2]);
    let found = f.registry.implementation(&path, 1).unwrap();
    let found = futures::executor::block_on(found).unwrap();
    assert_eq!(found.iter().map(|l| l.line).collect::<Vec<_>>(), [2, 3]);

    // The text changed while the server was asked: the answer is dropped.
    let late = f.registry.implementation(&path, 1).unwrap();
    f.registry.sync(&path, "one\ntwo\ntree\n");
    assert_eq!(futures::executor::block_on(late).unwrap(), []);
}

#[test]
fn offers_reads_what_the_server_announced() {
    let offers = |capabilities| {
        let mut f = fixture(
            Script {
                capabilities,
                ..Script::default()
            },
            true,
            true,
        );
        let path = f.file("a.txt");
        f.registry.open(&path, "one");
        f.running();
        let offers = f.registry.offers(&path);
        assert_eq!(f.registry.offers(&f.file("a.rs")), Offers::default());
        assert_eq!(
            f.registry.implementation(&path, 0).is_some(),
            offers.implementation
        );
        offers
    };
    let all = Offers {
        definition: true,
        type_definition: true,
        implementation: true,
        references: true,
        ..Default::default()
    };
    assert_eq!(offers(None), all);
    let part = json!({ "definitionProvider": true, "typeDefinitionProvider": false,
                       "implementationProvider": {}, "referencesProvider": false });
    assert_eq!(
        offers(Some(part)),
        Offers {
            type_definition: false,
            references: false,
            ..all
        }
    );
    assert_eq!(offers(Some(json!({}))), Offers::default());
}

// --- Callers (`078`) ----------------------------------------------------

fn at(line: u32, start: u32, end: u32) -> serde_json::Value {
    json!({ "start": { "line": line, "character": start },
            "end": { "line": line, "character": end } })
}

/// A function as a server names it.
fn item(path: &Path, name: &str, line: u32) -> serde_json::Value {
    let selection = at(line, 3, 3 + name.len() as u32);
    json!({ "name": name, "kind": 12, "uri": format!("file://{}", path.display()),
            "range": at(line, 0, 40), "selectionRange": selection, "data": 7 })
}

const PREPARE: &str = "textDocument/prepareCallHierarchy";

fn with_calls(mut capabilities: serde_json::Value) -> Script {
    capabilities["callHierarchyProvider"] = json!(true);
    Script {
        capabilities: Some(capabilities),
        ..Script::default()
    }
}

fn ask(f: &Fixture, path: &Path, offset: usize) -> Result<Option<Call>, String> {
    futures::executor::block_on(f.registry.call_hierarchy(path, offset).unwrap())
}

const TEXT: &str = "fn refund() {\n    pay();\n}\nfn main() { refund(); refund(); }\n";

#[test]
fn callers_and_called_functions_come_with_their_places() {
    let outside = tempfile::tempdir().expect("temp dir");
    let lib = outside.path().join("lib.txt");
    std::fs::write(&lib, "fn far() { refund() }\n").unwrap();
    let folder = tempfile::tempdir().expect("temp dir");
    let a = folder.path().join("a.txt");
    let gone = folder.path().join("gone.txt");
    let script = with_calls(Script::default_capabilities())
        .reply(PREPARE, json!([item(&a, "refund", 0), item(&a, "main", 3)]))
        .reply(
            "callHierarchy/incomingCalls",
            json!([{ "from": item(&a, "main", 3), "fromRanges": [at(3, 12, 18), at(3, 22, 28)] },
                   { "from": item(&lib, "far", 0), "fromRanges": [at(0, 11, 17)] },
                   { "from": item(&gone, "gone", 0), "fromRanges": [at(0, 0, 1)] }]),
        )
        .reply(
            "callHierarchy/outgoingCalls",
            json!([{ "to": item(&lib, "far", 0), "fromRanges": [at(1, 4, 7)] }]),
        );
    let mut f = fixture_at(folder, script, true, true);
    f.registry.open(&a, TEXT);
    f.running();
    assert!(f.registry.offers(&a).calls);

    let refund = ask(&f, &a, 4).unwrap().expect("a function");
    assert_eq!((&*refund.name, refund.at.line), ("refund", 1));
    assert_eq!(refund.at.range, 3..9);
    assert!(refund.places.is_empty() && !refund.at.read_only);

    let callers = f.registry.calls(&refund, Direction::Callers).unwrap();
    let callers = futures::executor::block_on(callers).unwrap();
    assert!(!callers.more);
    let names: Vec<_> = callers.calls.iter().map(|c| &*c.name).collect();
    assert_eq!(names, ["main", "far"], "a file that is gone is left out");
    let main = &callers.calls[0];
    let columns: Vec<_> = main.places.iter().map(|l| (l.line, l.column)).collect();
    assert_eq!(columns, [(4, 13), (4, 23)]);
    assert!(!main.places[0].read_only);
    let far = &callers.calls[1];
    assert!(far.at.read_only && far.places[0].read_only);
    // The server gets its own item back.
    let sent = f.script.recorder.with("callHierarchy/incomingCalls");
    assert_eq!(sent[0]["params"]["item"], item(&a, "refund", 0));

    // What it calls is called in its own file.
    let called = f.registry.calls(&refund, Direction::Called).unwrap();
    let called = futures::executor::block_on(called).unwrap().calls;
    assert_eq!((&called[0].name, &called[0].at.path), (&"far".into(), &lib));
    assert_eq!(
        (&called[0].places[0].path, called[0].places[0].line),
        (&a, 2)
    );
    assert!(called[0].at.read_only && !called[0].places[0].read_only);
}

#[test]
fn inside_a_function_it_is_asked_for_by_its_name() {
    let folder = tempfile::tempdir().expect("temp dir");
    let a = folder.path().join("a.txt");
    let mut symbols = json!([{ "name": "Api", "kind": 5, "range": at(0, 0, 99),
        "selectionRange": at(0, 0, 1), "children": [
            { "name": "refund", "kind": 6, "range": { "start": { "line": 0, "character": 0 },
              "end": { "line": 2, "character": 1 } }, "selectionRange": at(0, 3, 9) }] }]);
    symbols[0]["range"]["end"] = json!({ "line": 3, "character": 33 });
    let mut script =
        with_calls(Script::default_capabilities()).reply("textDocument/documentSymbol", symbols);
    script.calls.insert(
        PREPARE.into(),
        vec![json!(null), json!([item(&a, "refund", 0)]), json!([])],
    );
    let mut f = fixture_at(folder, script, true, true);
    f.registry.open(&a, TEXT);
    f.running();
    // In the body: nothing, then by the name.
    assert_eq!(ask(&f, &a, 20).unwrap().unwrap().name, "refund");
    let asked = f.script.recorder.with(PREPARE);
    assert_eq!(asked.len(), 2);
    assert_eq!(
        asked[1]["params"]["position"],
        json!({ "line": 0, "character": 3 })
    );
    // Outside any function, though inside a class: not asked again.
    assert_eq!(ask(&f, &a, TEXT.len() - 4), Ok(None));
    assert_eq!(f.script.recorder.with(PREPARE).len(), 3);
}

#[test]
fn callers_stop_at_the_limit_and_a_dropped_question_is_cancelled() {
    let folder = tempfile::tempdir().expect("temp dir");
    let a = folder.path().join("a.txt");
    let many: Vec<_> = (0..1_001)
        .map(|_| json!({ "from": item(&a, "main", 3), "fromRanges": [at(3, 12, 18)] }))
        .collect();
    let mut script = with_calls(Script::default_capabilities())
        .reply(PREPARE, json!([item(&a, "refund", 0)]))
        .reply("callHierarchy/incomingCalls", json!(many));
    script.hang = vec!["callHierarchy/outgoingCalls".into()];
    let mut f = fixture_at(folder, script, true, true);
    f.registry.open(&a, TEXT);
    f.running();
    let refund = ask(&f, &a, 4).unwrap().unwrap();
    let callers = f.registry.calls(&refund, Direction::Callers).unwrap();
    let callers = futures::executor::block_on(callers).unwrap();
    assert_eq!((callers.calls.len(), callers.more), (1_000, true));

    let called = f.registry.calls(&refund, Direction::Called).unwrap();
    f.sent("callHierarchy/outgoingCalls", 1);
    drop(called);
    f.sent("$/cancelRequest", 1);

    // The text changed while the server was asked.
    let late = f.registry.call_hierarchy(&a, 4).unwrap();
    f.registry.sync(&a, "fn refunds() {}");
    assert_eq!(futures::executor::block_on(late), Ok(None));
    // Its server is gone.
    f.registry.stop(&f.key());
    assert!(f.registry.calls(&refund, Direction::Callers).is_none());
}

#[test]
fn a_server_that_lists_no_calls_is_not_asked() {
    let mut f = fixture(Script::default(), true, true);
    let path = f.file("a.txt");
    f.registry.open(&path, TEXT);
    f.running();
    assert!(!f.registry.offers(&path).calls);
    assert!(f.registry.call_hierarchy(&path, 4).is_none());
}

#[test]
fn standing_says_why_no_server_answers() {
    let reason = |f: &Fixture, path: &Path| f.registry.standing(path).reason("api");
    let off = Some("Language servers are off for api".to_owned());
    for (enabled, trusted) in [(false, true), (true, false)] {
        let f = fixture(Script::default(), enabled, trusted);
        assert_eq!(reason(&f, &f.file("a.txt")), off);
    }
    let mut f = fixture(Script::default(), true, true);
    let path = f.file("a.txt");
    assert_eq!(reason(&f, Path::new("/elsewhere/a.txt")), off);
    assert_eq!(
        reason(&f, &f.file("a.md")).as_deref(),
        Some("No language server for this file")
    );
    let not_ready = Some("fake is not ready".to_owned());
    assert_eq!(reason(&f, &path), not_ready);
    f.registry.open(&path, "one");
    assert_eq!(reason(&f, &path), not_ready, "it starts");
    f.running();
    assert_eq!(
        f.registry.standing(&path),
        Standing::Ready(vec!["fake".into()])
    );
    assert_eq!(reason(&f, &path), None);
    f.registry.stop(&f.key());
    assert_eq!(reason(&f, &path), not_ready);

    // Turned off by itself, in a folder that is on.
    let mut settings = settings(f.folder.path(), true);
    settings.servers.get_mut("fake").unwrap().enabled = false;
    f.registry.apply(plan(f.folder.path(), &settings, true));
    assert_eq!(f.state(), ServerState::Off);
    assert_eq!(reason(&f, &path), not_ready);
}

// --- Lent files (`078` R3) ----------------------------------------------

#[test]
fn a_lent_file_is_answered_for_until_it_is_given_back() {
    let script = Script::default().reply(
        "textDocument/hover",
        json!({ "contents": { "kind": "markdown", "value": "**fn** hello" } }),
    );
    let mut f = fixture(script, true, true);
    let (a, b) = (f.file("a.txt"), f.file("b.txt"));
    f.registry.open(&a, "one");
    f.running();
    f.registry.lend(&b, "hello");
    f.registry.lend(&b, "hello there");
    f.sent("textDocument/didOpen", 2);
    let hover = f.registry.hover(&b, 1).expect("hover request");
    assert!(futures::executor::block_on(hover).unwrap().is_some());
    f.registry.give_back(&b);
    assert!(f.registry.version(&b).is_some(), "it was lent twice");

    // A tab opens it with another text, which the server gets.
    f.registry.open(&b, "hello you");
    f.sent("textDocument/didChange", 2);
    f.registry.lend(&b, "from the disk");
    f.registry.give_back(&b);
    f.registry.give_back(&b);
    assert!(f.registry.version(&b).is_some(), "the tab has it");
    assert_eq!(f.script.recorder.with("textDocument/didChange").len(), 2);
    f.registry.close(&b);
    assert_eq!(f.registry.version(&b), None);
    f.sent("textDocument/didClose", 1);

    // Its tab closes while it is lent.
    f.registry.open(&b, "one");
    f.registry.lend(&b, "one");
    f.registry.close(&b);
    assert!(f.registry.version(&b).is_some());
    f.registry.give_back(&b);
    assert_eq!(f.registry.version(&b), None);
    f.registry.give_back(&b);
}

#[test]
fn a_lent_file_starts_no_server() {
    let mut f = fixture(Script::default(), true, true);
    let folder = f.folder.path().to_path_buf();
    let path = f.file("a.txt");
    f.registry.lend(&path, "one");
    // Neither when another file opens or the settings come again.
    f.registry.open(&f.file("b.md"), "two");
    f.registry
        .apply(plan(&folder, &settings(&folder, true), true));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(f.state(), ServerState::Off);
    // A tab on it does.
    f.registry.open(&path, "one");
    f.running();
}
