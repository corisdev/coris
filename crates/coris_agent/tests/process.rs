//! The driver against `coris-fake-agent` as a real subprocess (research R3):
//! spawn errors, stderr, crash and reconnect, two agents isolated, the stop
//! sequence and the idle exit.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use coris_agent::testing::{Script, Step};
use coris_agent::{
    AgentDefinition, AgentEvent, AgentProcess, Command, Entry, Notice, ProcessEvent,
    ResolvedCommand, SessionEvent, SessionId, SessionState, Spawn, Via,
};
use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedReceiver;

const FAKE: &str = env!("CARGO_BIN_EXE_coris-fake-agent");

fn spawn(id: &str, program: &str, args: &[String], cwd: &Path) -> Spawn {
    Spawn {
        agent: AgentDefinition {
            id: id.into(),
            name: id.into(),
            acp: Some(Command::new(program, &[])),
            cli: None,
            env: Default::default(),
            install: None,
        },
        command: ResolvedCommand {
            program: PathBuf::from(program),
            args: args.to_vec(),
            via: Via::Path,
        },
        env: std::env::vars_os().collect(),
        cwd: cwd.to_path_buf(),
        suggestions: true,
        restricted: Default::default(),
    }
}

fn script_args(dir: &Path, script: &Script, extra: &[&str]) -> Vec<String> {
    let path = dir.join(format!("script-{}.json", SessionId::new()));
    script.to_file(&path).unwrap();
    let mut args = vec!["--script".to_owned(), path.display().to_string()];
    args.extend(extra.iter().map(|s| s.to_string()));
    args
}

/// Reads events until one matches, within 10 s.
fn until(
    events: &mut UnboundedReceiver<AgentEvent>,
    pred: impl Fn(&AgentEvent) -> bool,
) -> Vec<AgentEvent> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = Vec::new();
    loop {
        match events.try_recv() {
            Ok(event) => {
                let done = pred(&event);
                seen.push(event);
                if done {
                    return seen;
                }
            }
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => panic!("timed out; saw {seen:#?}"),
        }
    }
}

fn state_is(id: &SessionId, state: SessionState) -> impl Fn(&AgentEvent) -> bool {
    move |e| matches!(e, AgentEvent::Session { session, event: SessionEvent::State(s) } if session == id && *s == state)
}

fn texts(events: &[AgentEvent], id: &SessionId) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                session,
                event: SessionEvent::Conversation(c),
            } if session == id => Some(c),
            _ => None,
        })
        .flatten()
        .filter_map(|(_, e)| match e {
            Entry::Agent { text, .. } => Some(text.clone()),
            _ => None,
        })
        .next_back()
        .unwrap_or_default()
}

fn open(
    process: &AgentProcess,
    events: &mut UnboundedReceiver<AgentEvent>,
    dir: &Path,
    resume: Option<String>,
) -> (SessionId, String) {
    let id = SessionId::new();
    process.open(id.clone(), dir.to_path_buf(), resume);
    let seen = until(events, state_is(&id, SessionState::Idle));
    let agent_id = seen
        .iter()
        .find_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::AgentSessionId(a),
                ..
            } => Some(a.clone()),
            _ => None,
        })
        .expect("an agent session id");
    (id, agent_id)
}

#[test]
fn a_missing_program_is_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let (_process, mut events) = AgentProcess::start(spawn(
        "missing",
        "/nonexistent/coris-no-such-agent",
        &[],
        tmp.path(),
    ));
    let seen = until(&mut events, |e| {
        matches!(e, AgentEvent::Process(ProcessEvent::Crashed { .. }))
    });
    let Some(AgentEvent::Process(ProcessEvent::Crashed { reason, .. })) = seen.last() else {
        unreachable!()
    };
    assert!(reason.contains("failed to start"), "{reason}");
}

#[test]
fn an_exit_during_initialize_reports_the_status_and_stderr() {
    let tmp = tempfile::tempdir().unwrap();
    let (_process, mut events) =
        AgentProcess::start(spawn("failing", FAKE, &["--fail-start".into()], tmp.path()));
    let seen = until(&mut events, |e| {
        matches!(e, AgentEvent::Process(ProcessEvent::Crashed { .. }))
    });
    let Some(AgentEvent::Process(ProcessEvent::Crashed {
        reason,
        stderr_hint,
    })) = seen.last()
    else {
        unreachable!()
    };
    assert!(reason.contains("exited"), "{reason}");
    assert_eq!(stderr_hint.as_deref(), Some("Error: login required"));
}

#[test]
fn a_reply_streams_from_the_subprocess() {
    let tmp = tempfile::tempdir().unwrap();
    let script =
        Script::new().on_prompt("*", vec![Step::say("m", &["Hello ", "from ", "the fake"])]);
    let args = script_args(tmp.path(), &script, &[]);
    let (process, mut events) = AgentProcess::start(spawn("fake", FAKE, &args, tmp.path()));
    let (id, _) = open(&process, &mut events, tmp.path(), None);
    process.prompt(&id, "hi".into());
    until(&mut events, state_is(&id, SessionState::Running));
    let seen = until(&mut events, state_is(&id, SessionState::Idle));
    assert_eq!(texts(&seen, &id), "Hello from the fake");
    assert!(
        process
            .traffic()
            .iter()
            .any(|l| l.contains("session/prompt"))
    );
    process.shutdown();
}

#[test]
fn a_crash_mid_turn_disconnects_and_the_next_process_continues() {
    let tmp = tempfile::tempdir().unwrap();
    let script = Script::new()
        .on_prompt(
            "crash",
            vec![
                Step::say("", &["going"]),
                Step::Stderr("Error: boom".into()),
                Step::Exit(1),
            ],
        )
        .on_prompt("*", vec![Step::say("", &["back"])]);
    let args = script_args(tmp.path(), &script, &[]);
    let (process, mut events) = AgentProcess::start(spawn("fake", FAKE, &args, tmp.path()));
    let (id, agent_id) = open(&process, &mut events, tmp.path(), None);
    process.prompt(&id, "crash".into());
    let seen = until(&mut events, |e| {
        matches!(e, AgentEvent::Process(ProcessEvent::Crashed { .. }))
    });
    assert!(seen.iter().any(|e| matches!(e,
        AgentEvent::Session { event: SessionEvent::Conversation(c), .. }
            if c.iter().any(|(_, e)| matches!(e, Entry::Notice(Notice::Disconnected { .. }))))));
    assert!(seen.contains(&AgentEvent::Session {
        session: id.clone(),
        event: SessionEvent::Connected(false)
    }));
    assert!(!process.is_running());

    // Reconnect: a new process loads the agent's session and continues.
    let (process, mut events) = AgentProcess::start(spawn("fake", FAKE, &args, tmp.path()));
    process.open_after(
        id.clone(),
        tmp.path().to_path_buf(),
        Some(agent_id),
        1,
        false,
        Vec::new(),
    );
    until(&mut events, state_is(&id, SessionState::Idle));
    process.prompt(&id, "again".into());
    let seen = until(&mut events, state_is(&id, SessionState::Idle));
    assert_eq!(texts(&seen, &id), "back");
    process.shutdown();
}

#[test]
fn killing_one_agent_leaves_the_other_streaming() {
    let tmp = tempfile::tempdir().unwrap();
    let doomed = Script::new().on_prompt("*", vec![Step::Exit(9)]);
    let steady = Script::new().on_prompt(
        "*",
        vec![
            Step::say("", &["one "]),
            Step::Sleep(300),
            Step::say("", &["two"]),
        ],
    );
    let (a, mut a_events) = AgentProcess::start(spawn(
        "a",
        FAKE,
        &script_args(tmp.path(), &doomed, &[]),
        tmp.path(),
    ));
    let (b, mut b_events) = AgentProcess::start(spawn(
        "b",
        FAKE,
        &script_args(tmp.path(), &steady, &[]),
        tmp.path(),
    ));
    let (a_id, _) = open(&a, &mut a_events, tmp.path(), None);
    let (b_id, _) = open(&b, &mut b_events, tmp.path(), None);
    b.prompt(&b_id, "go".into());
    a.prompt(&a_id, "die".into());
    until(&mut a_events, |e| {
        matches!(e, AgentEvent::Process(ProcessEvent::Crashed { .. }))
    });
    let seen = until(&mut b_events, state_is(&b_id, SessionState::Idle));
    assert_eq!(texts(&seen, &b_id), "one two");
    assert!(b.is_running());
    b.shutdown();
}

#[test]
fn an_idle_agent_exits_and_the_session_reconnects() {
    let tmp = tempfile::tempdir().unwrap();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["awake"])]);
    let args = script_args(tmp.path(), &script, &["--idle-secs", "1"]);
    let (process, mut events) = AgentProcess::start(spawn("fake", FAKE, &args, tmp.path()));
    let (id, agent_id) = open(&process, &mut events, tmp.path(), None);
    let seen = until(&mut events, |e| {
        matches!(e, AgentEvent::Process(ProcessEvent::Crashed { .. }))
    });
    // Idle: no notice, only the hollow dot.
    assert!(seen.contains(&AgentEvent::Session {
        session: id.clone(),
        event: SessionEvent::Connected(false)
    }));
    assert!(!seen.iter().any(|e| matches!(
        e,
        AgentEvent::Session {
            event: SessionEvent::Conversation(_),
            ..
        }
    )));

    let (process, mut events) = AgentProcess::start(spawn("fake", FAKE, &args, tmp.path()));
    process.open(id.clone(), tmp.path().to_path_buf(), Some(agent_id));
    until(&mut events, state_is(&id, SessionState::Idle));
    process.prompt(&id, "hi".into());
    let seen = until(&mut events, state_is(&id, SessionState::Idle));
    assert_eq!(texts(&seen, &id), "awake");
    process.shutdown();
}

#[test]
fn shutdown_kills_the_process_group() {
    let tmp = tempfile::tempdir().unwrap();
    let pid_file = tmp.path().join("child.pid");
    let args = vec!["--spawn-child".to_owned(), pid_file.display().to_string()];
    let (process, mut events) = AgentProcess::start(spawn("fake", FAKE, &args, tmp.path()));
    until(&mut events, |e| {
        *e == AgentEvent::Process(ProcessEvent::Ready)
    });
    let pid: i32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let alive = |pid: i32| {
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok() && !zombie(pid)
    };
    assert!(alive(pid));
    process.shutdown();
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!alive(pid), "the agent's child survived the stop sequence");
    let rest: Vec<AgentEvent> = futures::executor::block_on(events.by_ref().collect());
    assert!(rest.contains(&AgentEvent::Process(ProcessEvent::Stopped { idle: false })));
}

/// A killed child whose parent is gone may linger as a zombie until init
/// reaps it; it no longer runs.
fn zombie(pid: i32) -> bool {
    std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().starts_with('Z'))
        .unwrap_or(false)
}
