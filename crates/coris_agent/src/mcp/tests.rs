use super::*;
use serde_json::json;

fn user(v: &Value) -> Layer<'_> {
    Layer {
        level: Level::User,
        file: Some("/home/u/.config/coris/settings.json".into()),
        servers: Some(v),
    }
}

fn folder<'a>(root: &str, v: &'a Value) -> Layer<'a> {
    Layer {
        level: Level::Folder(root.into()),
        file: Some(PathBuf::from(root).join(".coris/settings.json")),
        servers: Some(v),
    }
}

fn env(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}

/// T003: entries parse, and the ones that cannot be used say why.
#[test]
fn entries_parse_and_problems_are_named() {
    let list = json!([
        { "name": "a", "command": "npx", "args": ["-y", "x"], "env": { "T": "${env:T}" }, "tools_off": ["rm"] },
        { "name": "b", "url": "https://h/mcp", "transport": "sse", "headers": { "A": "1" } },
        { "name": "c" },
        { "name": "d", "command": "x", "url": "https://h" },
        { "name": "e f", "command": "x" },
        { "name": "g", "url": "ftp://h" },
        { "name": "a", "command": "other" },
        { "name": "h", "args": "not a list" },
    ]);
    let servers = merge(&[user(&list)]);
    let problem = |name: &str| {
        servers
            .iter()
            .filter(|s| s.entry.name == name)
            .map(|s| s.problem.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(problem("a")[0], None);
    assert_eq!(
        problem("a")[1].as_deref(),
        Some("Duplicate name in /home/u/.config/coris/settings.json")
    );
    assert_eq!(servers[0].entry.tools_off, ["rm"]);
    assert_eq!(servers[1].entry.transport_label(), "SSE");
    assert_eq!(servers[0].entry.target(), "npx -y x");
    assert_eq!(problem("b"), [None]);
    assert_eq!(problem("c"), [Some(NO_COMMAND.to_owned())]);
    assert_eq!(problem("d"), [Some(NO_COMMAND.to_owned())]);
    assert_eq!(problem("e f"), [Some(NAME_RULE.to_owned())]);
    assert_eq!(problem("g"), [Some(BAD_URL.to_owned())]);
    assert!(
        problem("h")[0]
            .as_deref()
            .unwrap()
            .starts_with("Invalid entry")
    );
}

/// T004: the most specific entry wins; `enabled: false` turns a broader
/// one off, and the switch is that layer's.
#[test]
fn layers_merge_by_name() {
    let u = json!([
        { "name": "a", "command": "one" },
        { "name": "b", "command": "two" },
        { "name": "c", "command": "three", "enabled": false },
    ]);
    let w = json!([{ "name": "a", "command": "one-ws" }]);
    let f = json!([{ "name": "b", "enabled": false }, { "name": "c", "enabled": true }]);
    let servers = merge(&[
        user(&u),
        Layer {
            level: Level::Workspace,
            file: Some("/w.coris-workspace".into()),
            servers: Some(&w),
        },
        folder("/r/api", &f),
    ]);
    assert_eq!(servers.len(), 3);
    assert_eq!(servers[0].entry.command.as_deref(), Some("one-ws"));
    assert_eq!(servers[0].level, Level::Workspace);
    assert!(!servers[1].enabled);
    assert_eq!(servers[1].level, Level::User);
    assert_eq!(servers[1].switch.0, Level::Folder("/r/api".into()));
    assert!(servers[2].enabled);
    assert_eq!(Level::Folder("/r/api".into()).label(), "api");
    assert_eq!(
        Level::Folder("/r/api".into()).cwd(Path::new("/r/web")),
        Path::new("/r/api")
    );
    assert_eq!(Level::User.cwd(Path::new("/r/web")), Path::new("/r/web"));
}

/// T005: the trust key changes with what the server runs, its env and its
/// headers, and with its file.
#[test]
fn trust_key_covers_what_it_runs() {
    let base = json!([{ "name": "a", "command": "node", "args": ["s.js"], "env": { "K": "v" } }]);
    let key = |v: &Value| trust_key(&merge(&[folder("/r/api", v)])[0]);
    let k = key(&base);
    assert_eq!(k, key(&base));
    for changed in [
        json!([{ "name": "a", "command": "node", "args": ["t.js"], "env": { "K": "v" } }]),
        json!([{ "name": "a", "command": "node", "args": ["s.js"], "env": { "K": "w" } }]),
        json!([{ "name": "a", "command": "node", "args": ["s.js"], "env": { "K": "v", "NODE_OPTIONS": "--require x" } }]),
        json!([{ "name": "b", "command": "node", "args": ["s.js"], "env": { "K": "v" } }]),
    ] {
        assert_ne!(k, key(&changed));
    }
    assert_ne!(k, trust_key(&merge(&[folder("/r/web", &base)])[0]));
    let h = |v: &str| {
        trust_key(
            &merge(&[user(
                &json!([{ "name": "a", "url": "https://h", "headers": { "A": v } }]),
            )])[0],
        )
    };
    assert_ne!(h("1"), h("2"));
    // Turning it off or a tool off does not ask again.
    let off = json!([{ "name": "a", "command": "node", "args": ["s.js"], "env": { "K": "v" }, "enabled": false, "tools_off": ["x"] }]);
    assert_eq!(k, key(&off));
}

/// T005: Off › Problem › Not trusted › Needs a value › the probe.
#[test]
fn status_order() {
    let list = json!([
        { "name": "a", "command": "x", "enabled": false },
        { "name": "b", "command": "x", "env": { "T": "${input:t}" } },
        { "name": "c" },
    ]);
    let s = merge(&[user(&list)]);
    let running = ProbeState::Running {
        tools: Vec::new(),
        at: 1,
    };
    assert_eq!(status(&s[0], true, Some(&running)), Status::Off);
    assert_eq!(status(&s[1], false, None), Status::NotTrusted);
    assert_eq!(status(&s[1], true, None), Status::NeedsValue);
    assert_eq!(
        status(&s[2], true, None),
        Status::Problem(NO_COMMAND.into())
    );
    let ok = &merge(&[user(&json!([{ "name": "d", "command": "x" }]))])[0];
    assert_eq!(status(ok, true, None), Status::Unknown);
    assert_eq!(status(ok, true, Some(&running)), Status::Probe(running));
}

/// T006: `${env:}` from the environment, `${input:}` refused, values
/// masked and never in `Debug`.
#[test]
fn values_resolve_and_are_masked() {
    let e = env(&[("TOKEN", "s3cr3t-value"), ("EMPTY", "")]);
    let mut secrets = Vec::new();
    assert_eq!(
        resolve("Bearer ${env:TOKEN}", &e, &mut secrets).unwrap(),
        "Bearer s3cr3t-value"
    );
    assert_eq!(resolve("${env:EMPTY}x", &e, &mut secrets).unwrap(), "x");
    assert_eq!(
        resolve("${other} $HOME", &e, &mut secrets).unwrap(),
        "${other} $HOME"
    );
    assert_eq!(secrets, ["s3cr3t-value"]);
    assert_eq!(
        resolve("${env:NOPE}", &e, &mut secrets),
        Err(Unresolved::NotSet("NOPE".into()))
    );
    assert_eq!(
        Unresolved::NotSet("NOPE".into()).to_string(),
        "NOPE is not set."
    );
    assert!(matches!(
        resolve("${input:t}", &e, &mut secrets),
        Err(Unresolved::Input(_))
    ));

    let entry: ServerEntry = serde_json::from_value(json!({
        "name": "a", "command": "x", "env": { "T": "${env:TOKEN}", "N": "1" }
    }))
    .unwrap();
    let resolved = resolve_entry(&entry, &e).unwrap();
    assert!(resolved.env.contains(&("T".into(), "s3cr3t-value".into())));
    assert!(!format!("{resolved:?}").contains("s3cr3t"));
    assert_eq!(resolved.mask("token=s3cr3t-value; n=1"), "token=***; n=1");
    assert_eq!(mask("a 1 b", &["1".into()]), "a 1 b");
}

/// T018: Add server's entries, names and checks.
#[test]
fn add_server_entries_and_names() {
    let e = entry_from(
        AddKind::Npm,
        "@modelcontextprotocol/server-everything",
        "everything",
    )
    .unwrap();
    assert_eq!(e.command.as_deref(), Some("npx"));
    assert_eq!(e.args, ["-y", "@modelcontextprotocol/server-everything"]);
    assert!(e.env.is_empty() && e.headers.is_empty());
    let e = entry_from(AddKind::Pip, "postgres-mcp", "pg").unwrap();
    assert_eq!(
        (e.command.as_deref(), e.args.as_slice()),
        (Some("uvx"), &["postgres-mcp".to_owned()][..])
    );
    let e = entry_from(AddKind::Docker, "example/tracker-mcp:1.4", "t").unwrap();
    assert_eq!(e.args, ["run", "-i", "--rm", "example/tracker-mcp:1.4"]);
    let e = entry_from(AddKind::Command, "node \"my server.js\" --port 1", "n").unwrap();
    assert_eq!(e.command.as_deref(), Some("node"));
    assert_eq!(e.args, ["my server.js", "--port", "1"]);
    let e = entry_from(AddKind::Http, "https://mcp.example-pay.com/mcp", "p").unwrap();
    assert_eq!(e.url.as_deref(), Some("https://mcp.example-pay.com/mcp"));
    assert_eq!(e.transport, Some(Transport::Http));
    assert_eq!(
        entry_from(AddKind::Http, "mcp.example.com", "p"),
        Err(BAD_URL.into())
    );
    assert!(entry_from(AddKind::Command, "  ", "p").is_err());
    assert_eq!(
        serde_json::to_value(entry_from(AddKind::Pip, "x", "x").unwrap()).unwrap(),
        json!({ "name": "x", "command": "uvx", "args": ["x"] })
    );

    assert_eq!(
        default_name(AddKind::Npm, "@scope/issue-tracker-mcp@1.2"),
        "issue-tracker-mcp"
    );
    assert_eq!(
        default_name(AddKind::Pip, "postgres-mcp==1.0"),
        "postgres-mcp"
    );
    assert_eq!(
        default_name(AddKind::Docker, "example/tracker-mcp:1.4"),
        "tracker-mcp"
    );
    assert_eq!(
        default_name(AddKind::Command, "npx -y issue-tracker-mcp"),
        "issue-tracker-mcp"
    );
    assert_eq!(
        default_name(AddKind::Command, "/usr/bin/my_server.py --x"),
        "my_server"
    );
    assert_eq!(
        default_name(AddKind::Http, "https://mcp.example-pay.com/mcp"),
        "example-pay"
    );

    assert_eq!(check_name("ok_1-x", &[]), Ok(()));
    assert_eq!(check_name("a b", &[]), Err(NAME_RULE.into()));
    assert_eq!(check_name("", &[]), Err(NAME_RULE.into()));
    assert!(
        check_name("a", &["a".into()])
            .unwrap_err()
            .contains("already saved")
    );
}

/// The list edits keep the other entries and keys.
#[test]
fn list_edits_keep_the_rest() {
    let list = json!([{ "name": "a", "command": "x", "note": 1 }, { "name": "b", "command": "y" }]);
    let off = with_entry(Some(&list), "a", |o| {
        o.insert("enabled".into(), false.into());
    });
    assert_eq!(
        off[0],
        json!({ "name": "a", "command": "x", "note": 1, "enabled": false })
    );
    assert_eq!(off[1], list[1]);
    let added = with_entry(Some(&list), "c", |o| {
        o.insert("enabled".into(), false.into());
    });
    assert_eq!(added[2], json!({ "name": "c", "enabled": false }));
    assert_eq!(without_entry(Some(&list), "a"), json!([list[1]]));
    let entry = entry_from(AddKind::Pip, "z", "z").unwrap();
    assert_eq!(
        with_added(None, &entry),
        json!([{ "name": "z", "command": "uvx", "args": ["z"] }])
    );
}

#[cfg(unix)]
fn executable(dir: &Path, name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let path = dir.join(name);
    std::fs::write(&path, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// T021: what a session gets, and what is left out.
#[cfg(unix)]
#[test]
fn launch_passes_trusted_enabled_servers() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let npx = executable(&bin, "npx");
    let api = dir.path().join("api");
    std::fs::create_dir_all(api.join("tools")).unwrap();
    let local = executable(&api.join("tools"), "srv");
    let e = env(&[("PATH", bin.to_str().unwrap()), ("TOKEN", "tok-1234")]);
    let lookup = CommandLookup::new(&e, dir.path().join("agents"));
    let u = json!([
        { "name": "a", "command": "npx", "args": ["-y", "a"], "env": { "T": "${env:TOKEN}" }, "tools_off": ["rm", "x.y"] },
        { "name": "h", "url": "https://h/mcp", "headers": { "Authorization": "Bearer ${env:TOKEN}" } },
        { "name": "s", "url": "https://h/sse", "transport": "sse" },
        { "name": "off", "command": "npx", "enabled": false },
        { "name": "untrusted", "command": "npx" },
        { "name": "missing", "command": "nope" },
        { "name": "unset", "command": "npx", "env": { "X": "${env:NOT_HERE}" } },
        { "name": "input", "command": "npx", "env": { "X": "${input:x}" } },
    ]);
    let f = json!([{ "name": "local", "command": "tools/srv" }]);
    let servers = merge(&[user(&u), folder(api.to_str().unwrap(), &f)]);
    let launched = launch(
        &servers,
        |s| s.entry.name != "untrusted",
        &e,
        &lookup,
        dir.path(),
    );
    let names: Vec<&str> = launched.servers.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["a", "h", "s", "local"]);
    assert_eq!(
        launched.servers[0].launch,
        Launch::Stdio {
            command: npx,
            args: vec!["-y".into(), "a".into()],
            env: vec![("T".into(), "tok-1234".into())],
        }
    );
    assert!(
        matches!(&launched.servers[3].launch, Launch::Stdio { command, .. } if *command == local)
    );
    assert!(!format!("{launched:?}").contains("tok-1234"));
    let left: Vec<(&str, &str)> = launched
        .left_out
        .iter()
        .map(|(n, w)| (n.as_str(), w.as_str()))
        .collect();
    assert_eq!(
        left,
        [
            ("untrusted", "Not trusted"),
            ("missing", "nope was not found."),
            ("unset", "NOT_HERE is not set."),
            ("input", "Needs a value \u{b7} not supported yet"),
        ]
    );
    assert_eq!(launched.disallowed(), ["mcp__a__rm", "mcp__a__x_y"]);
    assert_eq!(launched.record.len(), 4);
    let stdio_only = launched.for_agent(false, false, true);
    assert_eq!(stdio_only.servers.len(), 2);
    assert_eq!(launched.for_agent(true, false, false).servers.len(), 3);
}

/// T024 (research R3): the title forms of a turned-off tool.
#[test]
fn turned_off_tools_are_matched_by_title() {
    let launched = McpLaunch {
        tools_off: vec![("tracker".into(), "delete_issue".into())],
        ..McpLaunch::default()
    };
    for title in [
        "mcp__tracker__delete_issue",
        "Tool: tracker/delete_issue",
        "tracker.delete_issue (id 4)",
        "tracker: delete_issue",
        "`mcp__tracker__delete_issue` {\"id\":1}",
    ] {
        assert!(launched.turned_off(title).is_some(), "{title}");
    }
    for title in [
        "mcp__tracker__get_issue",
        "tracker/delete_issues",
        "delete_issue",
    ] {
        assert!(launched.turned_off(title).is_none(), "{title}");
    }
}

/// T028: what changed since a session started.
#[test]
fn servers_changed_since_start() {
    let s = |name: &str, f: &str| SessionServer {
        name: name.into(),
        fingerprint: f.into(),
    };
    let started = [s("a", "1"), s("b", "2"), s("c", "3")];
    let now = [s("a", "1"), s("c", "9"), s("d", "4")];
    let diff = servers_changed(&started, &now);
    assert_eq!(diff.added, ["d"]);
    assert_eq!(diff.removed, ["b"]);
    assert_eq!(diff.changed, ["c"]);
    assert!(servers_changed(&started, &started).is_empty());

    // The fingerprint follows the entry and its tools, not values.
    let fp = |v: Value| {
        let servers = merge(&[user(&v)]);
        fingerprint(&servers[0])
    };
    let a = fp(json!([{ "name": "a", "command": "x" }]));
    assert_eq!(a, fp(json!([{ "name": "a", "command": "x" }])));
    assert_ne!(
        a,
        fp(json!([{ "name": "a", "command": "x", "tools_off": ["t"] }]))
    );
    assert_eq!(a.len(), 16);
}

#[test]
fn a_calls_detail_is_what_it_acts_on() {
    let detail = |json: Value| McpCall::detail_of(&json);
    for (input, want) in [
        (
            serde_json::json!({ "url": "http://localhost:5173/" }),
            Some("localhost:5173"),
        ),
        (serde_json::json!({ "url": "https://a.b/c" }), Some("a.b/c")),
        (
            serde_json::json!({ "element": "Name", "ref": "e2", "text": "Bob\nby" }),
            Some("Name: Bob by"),
        ),
        (serde_json::json!({ "key": "Enter" }), Some("Enter")),
        (serde_json::json!({ "n": 1, "team": "core" }), Some("core")),
        (serde_json::json!({ "n": 1 }), None),
        (serde_json::json!({}), None),
    ] {
        assert_eq!(detail(input.clone()).as_deref(), want, "{input}");
    }
    let long = detail(serde_json::json!({ "text": "x".repeat(900) })).unwrap();
    assert_eq!(long.chars().count(), 500);
}

#[test]
fn a_calls_label_leaves_the_servers_name_out_of_the_tool() {
    let label = |name: &str| McpCall::read(Some(name), None).map(|m| m.label());
    assert_eq!(
        label("mcp__browser__browser_click").as_deref(),
        Some("browser · click")
    );
    assert_eq!(
        label("mcp__linear__list_issues").as_deref(),
        Some("linear · list_issues")
    );
    assert_eq!(label("mcp__a__a").as_deref(), Some("a · a"));
    assert_eq!(label("Bash"), None);
}
