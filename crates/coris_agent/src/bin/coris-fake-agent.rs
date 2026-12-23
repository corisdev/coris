//! The scripted fake agent over stdio, for subprocess tests and by-hand
//! checks (research R3, quickstart §2).
//!
//! ```text
//! coris-fake-agent [--script <file|demo>] [--idle-secs <n>] [--no-load]
//!                  [--fail-start] [--spawn-child <pid file>]
//!                  [--replay <recording>]
//! ```

use std::path::PathBuf;

use coris_agent::testing::{Script, replay_stdio, serve_stdio};

fn main() {
    let mut args = std::env::args().skip(1);
    let mut script: Option<Script> = None;
    let mut idle_secs = None;
    let mut no_load = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--script" => {
                let value = args.next().unwrap_or_default();
                script = Some(if value == "demo" {
                    let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                    Script::demo(&dir)
                } else {
                    Script::from_file(value.as_ref()).unwrap_or_else(|e| {
                        eprintln!("Error: cannot read the script {value}: {e}");
                        std::process::exit(2);
                    })
                });
            }
            "--replay" => {
                let path = PathBuf::from(args.next().unwrap_or_default());
                if let Err(e) = replay_stdio(&path) {
                    eprintln!("Error: cannot play {}: {e}", path.display());
                    std::process::exit(2);
                }
                return;
            }
            "--idle-secs" => idle_secs = args.next().and_then(|v| v.parse().ok()),
            "--no-load" => no_load = true,
            "--fail-start" => {
                eprintln!("starting the fake agent");
                eprintln!("Error: login required");
                std::process::exit(3);
            }
            "--spawn-child" => {
                // A child in the agent's process group, for the stop sequence.
                let pid_file = args.next().unwrap_or_default();
                let child = std::process::Command::new("sleep")
                    .arg("60")
                    .spawn()
                    .expect("spawn sleep");
                std::fs::write(pid_file, child.id().to_string()).expect("write the pid file");
                // Waited for on a thread, so it is reaped if it ends first.
                std::thread::spawn(move || {
                    let mut child = child;
                    let _ = child.wait();
                });
            }
            other => {
                eprintln!("Error: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let mut script = script.unwrap_or_else(|| {
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Script::demo(&dir)
    });
    if script.prompts.is_empty() {
        script.prompts = Script::demo(&std::env::current_dir().unwrap_or_default()).prompts;
    }
    // The fake supports `session/load` unless told not to (quickstart §4).
    script.load = !no_load;
    if idle_secs.is_some() {
        script.idle_secs = idle_secs;
    }
    serve_stdio(script);
}
