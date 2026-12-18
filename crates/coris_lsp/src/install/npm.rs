//! npm language servers (`053` research R2, R9): installed with npm into a
//! staging folder, no install script run, and started as
//! `node <bin script> --stdio`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::install::node::NodeRuntime;

/// The last lines of a failed command's output, as its reason.
fn reason(output: &std::process::Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(3)..].join(" ");
    if tail.is_empty() {
        format!("npm exited with {}", output.status)
    } else {
        tail
    }
}

/// The newest published version of `package` (`npm view`), run in `cwd`.
pub fn latest(
    runtime: &NodeRuntime,
    env: &[(OsString, OsString)],
    cwd: &Path,
    package: &str,
) -> Result<String, String> {
    let output = runtime
        .npm(env)
        .args(["view", package, "version"])
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("could not run npm: {e}"))?;
    if !output.status.success() {
        return Err(reason(&output));
    }
    let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if version.is_empty() || version.contains(char::is_whitespace) {
        return Err(format!("npm gave no version for {package}"));
    }
    Ok(version)
}

/// Installs `packages` (`name@version` or `name`) into `staging`, with the
/// command line of `contracts/install.md`; the versions installed.
pub fn install(
    runtime: &NodeRuntime,
    env: &[(OsString, OsString)],
    staging: &Path,
    packages: &[String],
) -> Result<BTreeMap<String, String>, String> {
    let output = runtime
        .npm(env)
        .arg("install")
        .arg("--prefix")
        .arg(staging)
        .args([
            "--ignore-scripts",
            "--no-audit",
            "--no-fund",
            "--no-package-lock",
            "--omit=dev",
        ])
        .args(packages)
        .current_dir(staging)
        .output()
        .map_err(|e| format!("could not run npm: {e}"))?;
    if !output.status.success() {
        return Err(reason(&output));
    }
    let mut versions = BTreeMap::new();
    for spec in packages {
        let name = name_of(spec);
        let version = manifest(staging, name)
            .and_then(|m| m["version"].as_str().map(str::to_owned))
            .ok_or_else(|| format!("npm did not install {name}"))?;
        versions.insert(name.to_owned(), version);
    }
    Ok(versions)
}

/// `typescript` of `typescript@5.9.3`, `@scope/x` of `@scope/x@1`.
fn name_of(spec: &str) -> &str {
    match spec[1..].find('@') {
        Some(at) => &spec[..at + 1],
        None => spec,
    }
}

fn manifest(prefix: &Path, package: &str) -> Option<serde_json::Value> {
    let file = prefix
        .join("node_modules")
        .join(package)
        .join("package.json");
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// The script of `package`'s `bin` entry `bin`, from its `package.json`.
pub fn bin_script(prefix: &Path, package: &str, bin: &str) -> Option<PathBuf> {
    let manifest = manifest(prefix, package)?;
    let relative = match &manifest["bin"] {
        serde_json::Value::String(path) if bin == package => path.clone(),
        serde_json::Value::Object(bins) => bins.get(bin)?.as_str()?.to_owned(),
        _ => return None,
    };
    let script = prefix.join("node_modules").join(package).join(relative);
    script.is_file().then_some(script)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_drop_their_version() {
        assert_eq!(name_of("typescript@5.9.3"), "typescript");
        assert_eq!(name_of("pyright"), "pyright");
        assert_eq!(name_of("@scope/x@1.0.0"), "@scope/x");
    }
}

#[cfg(all(test, unix))]
mod unix_tests {
    use super::*;
    use crate::install::node::Npm;
    use std::os::unix::fs::PermissionsExt as _;

    /// A fake npm that logs its working directory and arguments and lays
    /// out each package as installed.
    fn fake_npm(dir: &Path, fail: bool) -> NodeRuntime {
        let npm = dir.join("npm");
        let log = dir.join("npm.log");
        let body = if fail {
            "echo 'npm ERR! network offline' >&2; exit 1".to_owned()
        } else {
            format!(
                r#"echo "$PWD|$*" >> {log}
if [ "$1" = view ]; then echo 4.3.4; exit 0; fi
for spec in "$@"; do
  case "$spec" in -*|install) continue;; esac
  [ -d "$spec" ] && continue
  name="${{spec%@*}}"
  mkdir -p "node_modules/$name/lib"
  echo '{{"version":"4.3.4","bin":{{"'$name'":"lib/cli.js"}}}}' > "node_modules/$name/package.json"
  echo '//' > "node_modules/$name/lib/cli.js"
done"#,
                log = log.display()
            )
        };
        std::fs::write(&npm, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&npm, std::fs::Permissions::from_mode(0o755)).unwrap();
        NodeRuntime {
            node: PathBuf::from("/usr/bin/false"),
            npm: Npm::Program(npm),
            owned: None,
        }
    }

    #[test]
    fn install_runs_npm_in_the_staging_folder_without_scripts() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("typescript/4.3.4.part");
        std::fs::create_dir_all(&staging).unwrap();
        let npm = fake_npm(dir.path(), false);
        let packages = [
            "typescript-language-server@4.3.4".to_owned(),
            "typescript".to_owned(),
        ];
        let versions = install(&npm, &[], &staging, &packages).unwrap();
        assert_eq!(versions["typescript-language-server"], "4.3.4");
        assert_eq!(versions["typescript"], "4.3.4");
        let log = std::fs::read_to_string(dir.path().join("npm.log")).unwrap();
        let (cwd, args) = log.trim().split_once('|').unwrap();
        assert_eq!(
            std::fs::canonicalize(cwd).unwrap(),
            std::fs::canonicalize(&staging).unwrap()
        );
        for flag in ["--ignore-scripts", "--no-audit", "--no-fund", "--omit=dev"] {
            assert!(args.contains(flag), "{flag} in {args}");
        }
        assert!(args.starts_with("install --prefix "));
        assert_eq!(
            bin_script(
                &staging,
                "typescript-language-server",
                "typescript-language-server"
            ),
            Some(staging.join("node_modules/typescript-language-server/lib/cli.js"))
        );
        assert_eq!(bin_script(&staging, "typescript", "other"), None);
    }

    #[test]
    fn latest_asks_npm_view() {
        let dir = tempfile::tempdir().unwrap();
        let npm = fake_npm(dir.path(), false);
        assert_eq!(latest(&npm, &[], dir.path(), "pyright").unwrap(), "4.3.4");
    }

    #[test]
    fn a_failing_npm_gives_its_error() {
        let dir = tempfile::tempdir().unwrap();
        let npm = fake_npm(dir.path(), true);
        let error = install(&npm, &[], dir.path(), &["pyright".to_owned()]).unwrap_err();
        assert_eq!(error, "npm ERR! network offline");
    }
}
