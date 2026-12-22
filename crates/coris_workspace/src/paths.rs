//! Where Coris keeps its files.

use std::ffi::OsString;
use std::path::PathBuf;

fn dir(
    env: impl Fn(&str) -> Option<OsString>,
    xdg: &str,
    home_relative: &[&str],
    name: &str,
) -> Option<PathBuf> {
    if let Some(base) = env(xdg).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(base).join(name));
    }
    let mut path = PathBuf::from(env("HOME").filter(|v| !v.is_empty())?);
    path.extend(home_relative);
    Some(path.join(name))
}

fn config_dir_from(env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    dir(env, "XDG_CONFIG_HOME", &[".config"], "coris")
}

fn data_dir_from(
    env: impl Fn(&str) -> Option<OsString>,
    macos: bool,
    debug_build: bool,
) -> Option<PathBuf> {
    if macos {
        let home = env("HOME").filter(|v| !v.is_empty())?;
        let name = if debug_build { "Coris Dev" } else { "Coris" };
        let support = PathBuf::from(home).join("Library/Application Support");
        Some(support.join(name))
    } else {
        let name = if debug_build { "coris-dev" } else { "coris" };
        dir(env, "XDG_DATA_HOME", &[".local", "share"], name)
    }
}

/// `~/.config/coris` (or `$XDG_CONFIG_HOME/coris`), on macOS too: it holds
/// the user's `settings.json`.
pub fn user_config_dir() -> PathBuf {
    config_dir_from(|k| std::env::var_os(k)).unwrap_or_else(|| PathBuf::from(".coris-config"))
}

/// Where Coris keeps its own state (the SQLite database):
/// `~/Library/Application Support/Coris` on macOS, `~/.local/share/coris`
/// (or `$XDG_DATA_HOME/coris`) on Linux. A debug build has a folder of its
/// own (`Coris Dev`, `coris-dev`): one Coris runs per folder, and a build
/// under test runs beside the installed one (`058` research R3).
pub fn user_data_dir() -> PathBuf {
    data_dir_from(
        |k| std::env::var_os(k),
        cfg!(target_os = "macos"),
        cfg!(debug_assertions),
    )
    .unwrap_or_else(|| PathBuf::from(".coris-data"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn config_follows_xdg_then_home() {
        assert_eq!(
            config_dir_from(env(&[("XDG_CONFIG_HOME", "/x"), ("HOME", "/h")])),
            Some(PathBuf::from("/x/coris"))
        );
        assert_eq!(
            config_dir_from(env(&[("HOME", "/h")])),
            Some(PathBuf::from("/h/.config/coris"))
        );
        assert_eq!(
            config_dir_from(env(&[("XDG_CONFIG_HOME", ""), ("HOME", "/h")])).unwrap(),
            PathBuf::from("/h/.config/coris")
        );
        assert_eq!(config_dir_from(env(&[])), None);
    }

    #[test]
    fn data_dir_differs_by_platform() {
        let vars = [("XDG_DATA_HOME", "/x"), ("HOME", "/h")];
        assert_eq!(
            data_dir_from(env(&vars), false, false),
            Some(PathBuf::from("/x/coris"))
        );
        assert_eq!(
            data_dir_from(env(&[("HOME", "/h")]), false, false),
            Some(PathBuf::from("/h/.local/share/coris"))
        );
        assert_eq!(
            data_dir_from(env(&vars), true, false),
            Some(PathBuf::from("/h/Library/Application Support/Coris"))
        );
    }

    #[test]
    fn a_debug_build_keeps_its_data_apart() {
        let vars = [("HOME", "/h")];
        assert_eq!(
            data_dir_from(env(&vars), false, true),
            Some(PathBuf::from("/h/.local/share/coris-dev"))
        );
        assert_eq!(
            data_dir_from(env(&vars), true, true),
            Some(PathBuf::from("/h/Library/Application Support/Coris Dev"))
        );
    }
}
