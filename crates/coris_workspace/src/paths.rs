//! Where Coris keeps its files.

use std::ffi::OsString;
use std::path::PathBuf;

fn dir(
    env: impl Fn(&str) -> Option<OsString>,
    xdg: &str,
    home_relative: &[&str],
) -> Option<PathBuf> {
    if let Some(base) = env(xdg).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(base).join("coris"));
    }
    let mut path = PathBuf::from(env("HOME").filter(|v| !v.is_empty())?);
    path.extend(home_relative);
    Some(path)
}

fn config_dir_from(env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    dir(env, "XDG_CONFIG_HOME", &[".config", "coris"])
}

fn data_dir_from(env: impl Fn(&str) -> Option<OsString>, macos: bool) -> Option<PathBuf> {
    if macos {
        let home = env("HOME").filter(|v| !v.is_empty())?;
        Some(PathBuf::from(home).join("Library/Application Support/Coris"))
    } else {
        dir(env, "XDG_DATA_HOME", &[".local", "share", "coris"])
    }
}

/// `~/.config/coris` (or `$XDG_CONFIG_HOME/coris`), on macOS too: it holds
/// the user's `settings.toml`.
pub fn user_config_dir() -> PathBuf {
    config_dir_from(|k| std::env::var_os(k)).unwrap_or_else(|| PathBuf::from(".coris-config"))
}

/// Where Coris keeps its own state (the SQLite database):
/// `~/Library/Application Support/Coris` on macOS, `~/.local/share/coris`
/// (or `$XDG_DATA_HOME/coris`) on Linux.
pub fn user_data_dir() -> PathBuf {
    data_dir_from(|k| std::env::var_os(k), cfg!(target_os = "macos"))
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
            data_dir_from(env(&vars), false),
            Some(PathBuf::from("/x/coris"))
        );
        assert_eq!(
            data_dir_from(env(&[("HOME", "/h")]), false),
            Some(PathBuf::from("/h/.local/share/coris"))
        );
        assert_eq!(
            data_dir_from(env(&vars), true),
            Some(PathBuf::from("/h/Library/Application Support/Coris"))
        );
    }
}
