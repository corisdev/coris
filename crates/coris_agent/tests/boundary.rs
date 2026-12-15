//! ACP types stay inside `coris_agent::acp` (FR-016, Principle V): only the
//! wrapper (`acp.rs` and its submodules in `acp/`), the fake agent and its
//! binary may name the SDK.

use std::path::Path;

const ALLOWED: [&str; 3] = ["acp.rs", "testing.rs", "bin/coris-fake-agent.rs"];

#[test]
fn only_the_wrapper_names_the_acp_sdk() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut offenders = Vec::new();
    let mut stack = vec![src.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let relative = path.strip_prefix(&src).unwrap();
            let name = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if ALLOWED.contains(&name.as_str())
                || name.starts_with("acp/")
                || path.extension().is_none_or(|e| e != "rs")
            {
                continue;
            }
            if std::fs::read_to_string(&path)
                .unwrap()
                .contains("agent_client_protocol")
            {
                offenders.push(name);
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "the ACP SDK is named in {offenders:?}"
    );
}
