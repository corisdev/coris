//! gopls (`053` research R2): built with the machine's Go by
//! `go install` into a staging folder, checked by Go's checksum database.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::install::find_on_path;

/// The module gopls is built from.
pub const GOPLS: &str = "golang.org/x/tools/gopls";

/// The machine's `go`, if `go version` answers.
pub fn find_go(env: &[(OsString, OsString)]) -> Option<PathBuf> {
    let go = find_on_path("go", env)?;
    let ok = command(&go, env)
        .arg("version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    ok.then_some(go)
}

fn command(go: &Path, env: &[(OsString, OsString)]) -> Command {
    let mut command = Command::new(go);
    command
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null());
    command
}

fn reason(output: &std::process::Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(3)..].join(" ");
    if tail.is_empty() {
        format!("go exited with {}", output.status)
    } else {
        tail
    }
}

/// gopls's newest version (`go list -m -json …@latest`), run in `cwd`.
pub fn latest(go: &Path, env: &[(OsString, OsString)], cwd: &Path) -> Result<String, String> {
    let output = command(go, env)
        .args(["list", "-m", "-json", &format!("{GOPLS}@latest")])
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("could not run go: {e}"))?;
    if !output.status.success() {
        return Err(reason(&output));
    }
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("go answered: {e}"))?;
    json["Version"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "go gave no version for gopls".into())
}

/// Builds gopls `version` into `staging` (`GOBIN`), run there; the
/// program.
pub fn install(
    go: &Path,
    env: &[(OsString, OsString)],
    staging: &Path,
    version: &str,
) -> Result<PathBuf, String> {
    let output = command(go, env)
        .args(["install", &format!("{GOPLS}@{version}")])
        .env("GOBIN", staging)
        .current_dir(staging)
        .output()
        .map_err(|e| format!("could not run go: {e}"))?;
    if !output.status.success() {
        return Err(reason(&output));
    }
    let program = staging.join(crate::install::program_file("gopls"));
    if program.is_file() {
        Ok(program)
    } else {
        Err("go did not build gopls".into())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    /// A fake `go` that logs its directory, `GOBIN` and arguments.
    fn fake_go(dir: &Path) -> PathBuf {
        let go = dir.join("go");
        let log = dir.join("go.log");
        let body = format!(
            r#"echo "$PWD|$GOBIN|$*" >> {log}
case "$1" in
  version) echo go1.25 ;;
  list) echo '{{"Path":"golang.org/x/tools/gopls","Version":"v0.20.0"}}' ;;
  install) echo bin > "$GOBIN/gopls" ;;
esac"#,
            log = log.display()
        );
        std::fs::write(&go, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&go, std::fs::Permissions::from_mode(0o755)).unwrap();
        go
    }

    #[test]
    fn gopls_is_built_into_the_staging_folder() {
        let dir = tempfile::tempdir().unwrap();
        let go = fake_go(dir.path());
        let env = vec![("PATH".into(), dir.path().as_os_str().to_owned())];
        assert_eq!(find_go(&env), Some(go.clone()));
        assert_eq!(find_go(&[]), None);
        assert_eq!(latest(&go, &env, dir.path()).unwrap(), "v0.20.0");
        let staging = dir.path().join("gopls/v0.20.0.part");
        std::fs::create_dir_all(&staging).unwrap();
        let program = install(&go, &env, &staging, "v0.20.0").unwrap();
        assert_eq!(program, staging.join("gopls"));
        let log = std::fs::read_to_string(dir.path().join("go.log")).unwrap();
        let last = log.lines().last().unwrap();
        let mut parts = last.split('|');
        let (cwd, gobin, args) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let real = std::fs::canonicalize(&staging).unwrap();
        assert_eq!(std::fs::canonicalize(cwd).unwrap(), real);
        assert_eq!(std::fs::canonicalize(gobin).unwrap(), real);
        assert_eq!(args, "install golang.org/x/tools/gopls@v0.20.0");
    }
}
