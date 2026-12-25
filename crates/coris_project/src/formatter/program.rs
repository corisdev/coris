//! The formatter installed in the project (research R4). Its own script runs
//! on Node.js, not the launcher in `.bin`, which is a shell script.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{Config, Formatter, Target};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Program {
    pub script: PathBuf,
    pub version: String,
}

impl Program {
    pub fn major(&self) -> u32 {
        let major = self.version.split('.').next();
        major.and_then(|m| m.parse().ok()).unwrap_or(u32::MAX)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Missing {
    NotInstalled,
    /// It is a link out of the folder.
    Outside,
}

/// The nearest one, from the file's directory up to the folder.
pub(super) fn find(target: &Target, formatter: Formatter) -> Result<Program, Missing> {
    nearest(target.dirs(), &target.base, formatter)
}

fn nearest<'a>(
    mut dirs: impl Iterator<Item = &'a Path>,
    base: &Path,
    formatter: Formatter,
) -> Result<Program, Missing> {
    let package = dirs
        .find_map(|dir| {
            let package = dir.join("node_modules").join(formatter.package());
            package.join("package.json").is_file().then_some(package)
        })
        .ok_or(Missing::NotInstalled)?;
    let inside = |path: &Path| {
        let real = std::fs::canonicalize(path).map_err(|_| Missing::NotInstalled)?;
        match real.starts_with(base) {
            true => Ok(real),
            false => Err(Missing::Outside),
        }
    };
    let package = inside(&package)?;
    let manifest = inside(&package.join("package.json"))?;
    let text = std::fs::read_to_string(manifest).map_err(|_| Missing::NotInstalled)?;
    let json: Value = serde_json::from_str(&text).map_err(|_| Missing::NotInstalled)?;
    let bin = match &json["bin"] {
        Value::Object(named) => named
            .get(formatter.package().rsplit('/').next().unwrap_or_default())
            .and_then(Value::as_str),
        bin => bin.as_str(),
    };
    Ok(Program {
        script: inside(&package.join(bin.ok_or(Missing::NotInstalled)?))?,
        version: json["version"].as_str().unwrap_or_default().to_owned(),
    })
}

/// The version installed for `config`, for the row in Settings.
pub fn version(base: &Path, config: &Config) -> Option<String> {
    let base = std::fs::canonicalize(base).ok()?;
    let dir = base.join(config.dir());
    let up = dir.ancestors().take_while(|dir| dir.starts_with(&base));
    let program = nearest(up, &base, config.formatter).ok()?;
    (!program.version.is_empty()).then_some(program.version)
}
