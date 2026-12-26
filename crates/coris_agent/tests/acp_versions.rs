//! FR-002 of `073`: a built-in agent reads the same over both versions of
//! the protocol. The recordings in `fixtures/acp` are the same prompts sent
//! to the real adapters over each version; played back, they must become
//! the same conversation but for ids and the agent's own words.
//!
//! To record again (it uses the plan of whoever runs it):
//!
//! ```sh
//! CORIS_RECORD=claude-code CORIS_RECORD_ADAPTER=<path of claude-agent-acp> \
//!   cargo test -p coris_agent --features test-support --test acp_versions -- --ignored
//! ```
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use coris_agent::between::{By, How, SessionStep, StepState};
use coris_agent::mcp::{Launch, LaunchServer, McpLaunch};
use coris_agent::{
    AgentDefinition, AgentEvent, AgentProcess, Conversation, Entry, PermissionOptionKind,
    ResolvedCommand, SessionEvent, SessionId, SessionModes, SessionState, Spawn, ToolKind, Via,
    builtin_agents,
};
use futures::channel::mpsc::UnboundedReceiver;

const FAKE: &str = env!("CARGO_BIN_EXE_coris-fake-agent");

const PROMPTS: [&str; 5] = [
    "Read the file a.txt with your file reading tool, not with a shell command. Then answer with its first word only.",
    "In a.txt replace the word alpha with omega, with your file editing tool. Then answer: done",
    "Run exactly this shell command, once, in the foreground: echo hi; exit 3\nThen answer: done",
    "Start one sub-agent whose whole task is to answer with the word ok. Wait for it. Then answer: done",
    "Write a plan of two steps, named one and two, with your plan or to-do tool. Do not carry it out. Then answer: done",
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/acp")
}

fn recording(agent: &str, version: u8) -> PathBuf {
    fixtures().join(format!("{agent}-v{version}.jsonl"))
}

/// Version 2 is for agents Coris installs, version 1 for all others.
fn definition(agent: &str, version: u8) -> AgentDefinition {
    let mut definition = builtin_agents()
        .into_iter()
        .find(|a| a.id == agent)
        .expect("a built-in agent");
    if version == 1 {
        definition.install = None;
    }
    definition
}

struct Seen {
    entries: Vec<Entry>,
    modes: Option<SessionModes>,
}

/// Sends the prompts, allowing once whatever is asked, then changes the mode.
fn play(agent: &str, version: u8, program: &str, args: Vec<String>, dir: &Path) -> Seen {
    let (process, mut events) = AgentProcess::start(Spawn {
        agent: definition(agent, version),
        command: ResolvedCommand {
            program: program.into(),
            args,
            via: Via::Path,
        },
        env: std::env::vars_os().collect(),
        cwd: dir.to_path_buf(),
        suggestions: false,
        restricted: Default::default(),
    });
    let id = SessionId::new();
    process.open(id.clone(), dir.to_path_buf(), None);
    let mut seen = Seen {
        entries: Vec::new(),
        modes: None,
    };
    let mut mirror = Conversation::default();
    let mut turn = |events: &mut UnboundedReceiver<AgentEvent>,
                    until: &dyn Fn(&SessionEvent) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(240);
        loop {
            let Ok(event) = events.try_recv() else {
                assert!(Instant::now() < deadline, "no end; {:#?}", mirror.entries());
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            let AgentEvent::Session { event, .. } = event else {
                assert!(!format!("{event:?}").contains("Crashed"), "{event:?}");
                continue;
            };
            match &event {
                SessionEvent::Conversation(changes) => {
                    for (change, entry) in changes {
                        mirror.mirror(*change, entry.clone());
                        if let Some(p) = entry.pending_request()
                            && let Some(allow) = p
                                .options
                                .iter()
                                .find(|o| o.kind == PermissionOptionKind::AllowOnce)
                        {
                            process.decide(&id, p.id, Some(allow.id.clone()));
                        }
                    }
                }
                SessionEvent::Modes(modes) => seen.modes = Some(modes.clone()),
                _ => {}
            }
            if until(&event) {
                break;
            }
        }
    };
    let idle = |e: &SessionEvent| *e == SessionEvent::State(SessionState::Idle);
    turn(&mut events, &idle);
    for prompt in PROMPTS {
        process.prompt(&id, prompt.into());
        turn(&mut events, &|e| matches!(e, SessionEvent::TurnEnded(_)));
    }
    process.set_mode(&id, "plan".into());
    let done = Instant::now() + Duration::from_secs(5);
    while Instant::now() < done {
        match events.try_recv() {
            Ok(AgentEvent::Session {
                event: SessionEvent::Modes(modes),
                ..
            }) => {
                let changed = modes.current.as_deref() == Some("plan");
                seen.modes = Some(modes);
                if changed {
                    break;
                }
            }
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    process.shutdown();
    seen.entries = mirror.entries().to_vec();
    seen
}

fn unfenced(text: &str) -> String {
    let inner = text
        .strip_prefix("```\n")
        .and_then(|t| t.strip_suffix("\n```"));
    inner.unwrap_or(text).to_owned()
}

/// An entry without ids, times and the agent's own words; `None` for one
/// that is nothing else.
fn shape(entry: &Entry) -> Option<String> {
    Some(match entry {
        Entry::User { message, .. } => format!("user: {message:?}"),
        Entry::Agent { .. } => "agent".into(),
        Entry::Thought { .. } => return None,
        Entry::Plan { items } => {
            let states: Vec<_> = items.iter().map(|i| i.status).collect();
            format!("plan: {states:?}")
        }
        Entry::Tool(t) => {
            // The name of a call is the agent's own, but for files.
            let file = matches!(t.kind, ToolKind::Read | ToolKind::Edit);
            // A plan is the agent's own text; a command's output has the
            // code fence of the adapter around it over version 1 only.
            let own = matches!(t.kind, ToolKind::Other | ToolKind::Create);
            let output: Vec<String> = match own {
                true => t.output.iter().map(|_| String::new()).collect(),
                false => t.output.iter().map(|o| unfenced(o)).collect(),
            };
            let diffs: Vec<_> = t
                .diffs
                .iter()
                .map(|d| (file.then_some(&d.path), d.old_text.is_some()))
                .collect();
            format!(
                "tool: {:?} {:?} title {:?} at {:?}:{:?} command {:?} output {:?} diffs {diffs:?} \
                 +{} -{} sub-agent {:?} of a call {}",
                t.kind,
                t.status,
                file.then_some(&t.title),
                (!own).then_some(&t.locations),
                t.line,
                t.command,
                t.subagent.is_none().then_some(&output),
                if own { 0 } else { t.added },
                if own { 0 } else { t.removed },
                t.subagent
                    .as_ref()
                    .map(|s| (&s.kind, s.cancel, s.state.is_some())),
                t.parent.is_some(),
            )
        }
        Entry::Permission(p) => {
            let options: Vec<_> = p.options.iter().map(|o| (o.kind, &o.label)).collect();
            format!(
                "permission: {:?} {:?} {options:?} +{} files",
                p.kind,
                p.command,
                p.diffs.len()
            )
        }
        Entry::PlanReview(plan) => {
            let options = plan.request.as_ref().map(|p| {
                let options = p.options.iter().map(|o| (o.kind, &o.label));
                options.collect::<Vec<_>>()
            });
            format!("plan review: {:?} {options:?}", plan.state())
        }
        Entry::Question(q) => format!("question: {:?}", q.message),
        Entry::Notice(n) => format!("notice: {n:?}"),
        Entry::TurnEnd { .. } => "end".into(),
        other => format!("{other:?}"),
    })
}

fn compare(agent: &str) {
    let [one, two] = [1, 2].map(|version| {
        let dir = tempfile::tempdir().unwrap();
        let file = recording(agent, version);
        let args = vec!["--replay".to_owned(), file.display().to_string()];
        play(agent, version, FAKE, args, dir.path())
    });
    let shapes = |seen: &Seen| {
        let mut shapes: Vec<String> = seen.entries.iter().filter_map(shape).collect();
        // How the agent cuts its answer into messages is its own.
        shapes.dedup_by(|a, b| a == b && a == "agent");
        shapes
    };
    assert_eq!(shapes(&one), shapes(&two));
    assert_eq!(one.modes, two.modes);
}

#[test]
fn claude_code_reads_the_same_over_both_versions() {
    compare("claude-code");
}

#[test]
#[ignore = "not recorded yet (`073` T011)"]
fn codex_reads_the_same_over_both_versions() {
    compare("codex");
}

/// Sends the prompts to a real adapter, over both versions, and keeps what
/// was said.
#[test]
#[ignore = "uses the plan of whoever runs it"]
fn record() {
    let agent = std::env::var("CORIS_RECORD").expect("CORIS_RECORD: claude-code or codex");
    let adapter = std::env::var("CORIS_RECORD_ADAPTER").expect("CORIS_RECORD_ADAPTER: its program");
    for version in [1, 2] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "alpha beta\ngamma\n").unwrap();
        let script = fixtures().join("record.py");
        let raw = tempfile::NamedTempFile::new().unwrap();
        let text = |p: &Path| p.display().to_string();
        let args = vec![
            text(&script),
            "record".into(),
            text(raw.path()),
            adapter.clone(),
        ];
        play(&agent, version, "python3", args, dir.path());
        let cleaned = std::process::Command::new("python3")
            .arg(&script)
            .arg("clean")
            .args([raw.path(), &recording(&agent, version), dir.path()])
            .status()
            .unwrap();
        assert!(cleaned.success());
    }
}

/// What the test answers to `list_sessions`.
const SESSIONS: &str = r#"{ "sessions": [{ "id": "s-1", "name": "Walnut 41", "state": "idle" }] }"#;

/// One prompt to a real Claude Code, allowing once whatever is asked.
fn ask(version: u8, env: &[(&str, &str)], mcp: McpLaunch, dir: &Path, prompt: &str) -> Vec<Entry> {
    let mut agent = definition("claude-code", version);
    let env = env.iter().map(|(k, v)| (k.to_string(), v.to_string()));
    agent.env.extend(env);
    let program = std::env::var("CORIS_RECORD_ADAPTER").expect("CORIS_RECORD_ADAPTER: its program");
    let (process, mut events) = AgentProcess::start(Spawn {
        agent,
        command: ResolvedCommand {
            program: program.into(),
            args: Vec::new(),
            via: Via::Path,
        },
        env: std::env::vars_os().collect(),
        cwd: dir.to_path_buf(),
        suggestions: false,
        restricted: Default::default(),
    });
    let id = SessionId::new();
    process.set_mcp(&id, mcp);
    process.open(id.clone(), dir.to_path_buf(), None);
    let mut mirror = Conversation::default();
    let mut sent = false;
    let deadline = Instant::now() + Duration::from_secs(400);
    loop {
        let Ok(event) = events.try_recv() else {
            assert!(Instant::now() < deadline, "no end; {:#?}", mirror.entries());
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        let AgentEvent::Session { event, .. } = event else {
            assert!(!format!("{event:?}").contains("Crashed"), "{event:?}");
            continue;
        };
        match event {
            SessionEvent::State(SessionState::Idle) if !sent => {
                sent = true;
                process.prompt(&id, prompt.into());
            }
            SessionEvent::Conversation(changes) => {
                for (change, entry) in changes {
                    if let Some(p) = entry.pending_request()
                        && let Some(allow) = p
                            .options
                            .iter()
                            .find(|o| o.kind == PermissionOptionKind::AllowOnce)
                    {
                        process.decide(&id, p.id, Some(allow.id.clone()));
                    }
                    mirror.mirror(change, entry);
                }
            }
            // The answer of the test for Coris's own tools (`089`).
            SessionEvent::SessionCall {
                request,
                tool_call,
                asked,
            } => {
                let step = SessionStep {
                    id: request,
                    at: 1,
                    tool_call,
                    call: asked.call,
                    with: None,
                    state: StepState::Done {
                        by: By::Once,
                        how: How::Listed(1),
                    },
                };
                process.end_call(&id, step, SESSIONS.into(), false);
            }
            SessionEvent::TurnEnded(_) => break,
            _ => {}
        }
    }
    process.shutdown();
    mirror.entries().to_vec()
}

/// `087` R1: Claude Code hands the findings of a review over as data, and
/// the entry's `env` turns that off. Run it when the adapter's version
/// changes, with `CORIS_RECORD_ADAPTER` as above.
#[test]
#[ignore = "uses the plan of whoever runs it"]
fn code_review_hands_its_findings_over() {
    let off = [("CLAUDE_CODE_REPORT_FINDINGS", "0")];
    let review = |version: u8, env: &[(&str, &str)], want: usize| {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(dir.path())
                .status();
            assert!(status.unwrap().success());
        };
        let file = dir.path().join("orders.py");
        git(&["init", "-q"]);
        let good = "def total(prices):\n    result = 0\n    for p in prices:\n        \
                    result += p\n    return result\n";
        std::fs::write(&file, good).unwrap();
        git(&["add", "."]);
        git(&["commit", "-qm", "total"]);
        std::fs::write(&file, good.replace("+= p", "= p")).unwrap();
        let entries = ask(
            version,
            env,
            McpLaunch::default(),
            dir.path(),
            "/code-review low",
        );
        let reviews: Vec<_> = entries
            .iter()
            .filter_map(|e| match e {
                Entry::CodeReview(r) => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(reviews.len(), want, "version {version}: {entries:#?}");
        for review in reviews {
            println!("version {version}: {review:#?}");
            let finding = &review.findings[0];
            assert!(finding.path.is_some() && finding.anchor.is_some());
        }
    };
    std::thread::scope(|s| {
        s.spawn(|| review(1, &[], 1));
        s.spawn(|| review(2, &[], 1));
        s.spawn(|| review(2, &off, 0));
    });
}

/// `088` R1: the picture a browser server takes comes with its call, over
/// both versions. Needs `npx` and a browser on this computer; the page is
/// one of this test.
#[test]
#[ignore = "uses the plan of whoever runs it"]
fn a_tools_picture_comes_over() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            use std::io::{Read as _, Write as _};
            let mut stream = stream;
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 14\r\n\
                  Connection: close\r\n\r\n<h1>Orders</h1>",
            );
        }
    });
    // Version 2 takes absolute paths only, as Coris sends them.
    let npx = std::process::Command::new("sh")
        .args(["-c", "command -v npx"])
        .output()
        .unwrap();
    let npx = PathBuf::from(String::from_utf8(npx.stdout).unwrap().trim());
    let look = |version: u8| {
        let dir = tempfile::tempdir().unwrap();
        let args = ["-y", "@playwright/mcp@latest", "--isolated", "--headless"];
        let mcp = McpLaunch {
            servers: vec![LaunchServer {
                name: "browser".into(),
                launch: Launch::Stdio {
                    command: npx.clone(),
                    args: args.map(str::to_owned).to_vec(),
                    env: Vec::new(),
                },
            }],
            ..McpLaunch::default()
        };
        let prompt = format!(
            "With the tools of the browser MCP server open http://localhost:{port}/ and take one \
             screenshot, without a file name. Then answer: done"
        );
        let entries = ask(version, &[], mcp, dir.path(), &prompt);
        let calls: Vec<_> = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Tool(call) => Some(call),
                _ => None,
            })
            .filter(|c| c.mcp.is_some())
            .collect();
        println!("version {version}: {calls:#?}");
        let details: Vec<_> = calls
            .iter()
            .map(|c| c.mcp.as_ref().unwrap().detail.clone())
            .collect();
        assert!(
            details.contains(&format!("localhost:{port}")),
            "{details:?}"
        );
        assert!(
            calls
                .iter()
                .flat_map(|c| &c.pictures)
                .any(|p| p.size.is_some())
        );
    };
    std::thread::scope(|s| {
        s.spawn(|| look(1));
        s.spawn(|| look(2));
    });
}

/// `089` R1, R5: Claude Code finds Coris's tools over the connection it has,
/// calls one and reads its answer, over both versions; its own way to other
/// sessions is gone.
#[test]
#[ignore = "uses the plan of whoever runs it"]
fn a_session_lists_the_others() {
    let list = |version: u8| {
        let dir = tempfile::tempdir().unwrap();
        let mcp = McpLaunch {
            own: true,
            ..McpLaunch::default()
        };
        let prompt = "List the other sessions with the tool list_sessions of the MCP server \
                      coris. Then answer in two lines: the name of the session you found, and \
                      yes or no: do you have a tool named exactly ListAgents, deferred or not?";
        let entries = ask(version, &[], mcp, dir.path(), prompt);
        let steps = entries.iter().filter(|e| matches!(e, Entry::Session(_)));
        assert_eq!(steps.count(), 1, "version {version}: {entries:#?}");
        let said: String = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Agent { text, .. } => Some(format!("{text}\n")),
                _ => None,
            })
            .collect();
        println!("version {version}: {said}");
        assert!(said.contains("Walnut 41"), "version {version}: {said}");
        let last = said
            .trim()
            .lines()
            .last()
            .unwrap_or_default()
            .to_lowercase();
        assert!(last.contains("no"), "version {version}: {said}");
    };
    std::thread::scope(|s| {
        s.spawn(|| list(1));
        s.spawn(|| list(2));
    });
}
