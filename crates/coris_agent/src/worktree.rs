//! Branch and worktree names for sessions on their own worktree (research
//! R11). Pure: taken from the task text, with no model call (FR-018).

use std::path::{Path, PathBuf};

/// The most characters of a branch name after the prefix.
const MAX_NAME: usize = 40;

/// `<prefix><kebab-case of the task's first words>`, at most 40 characters
/// after the prefix, made unique with `-2`, `-3`…; `session-<n>` for an
/// empty task.
pub fn suggest_branch(prefix: &str, task: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let mut name = String::new();
    for word in task
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        let word = word.to_lowercase();
        let extra = if name.is_empty() {
            word.len()
        } else {
            word.len() + 1
        };
        if name.len() + extra > MAX_NAME {
            if name.is_empty() {
                name = word.chars().take(MAX_NAME).collect();
            }
            break;
        }
        if !name.is_empty() {
            name.push('-');
        }
        name.push_str(&word);
    }
    if name.is_empty() {
        return (1..)
            .map(|n| format!("{prefix}session-{n}"))
            .find(|b| !taken(b))
            .expect("some number is free");
    }
    let base = format!("{prefix}{name}");
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|b| !taken(b))
        .expect("some suffix is free")
}

/// `<location>/<folder>-<branch with / as ->`.
pub fn worktree_dir(location: &Path, folder_name: &str, branch: &str) -> PathBuf {
    location.join(format!("{folder_name}-{}", branch.replace('/', "-")))
}

/// `path` with a leading `~` replaced by `home`.
pub fn expand_home(path: &str, home: &Path) -> PathBuf {
    if path == "~" {
        return home.to_path_buf();
    }
    match path.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free(_: &str) -> bool {
        false
    }

    #[test]
    fn the_task_becomes_kebab_case() {
        assert_eq!(
            suggest_branch("agent/", "Fix the login bug!", &free),
            "agent/fix-the-login-bug"
        );
    }

    #[test]
    fn long_tasks_are_cut_at_40_characters_on_a_word() {
        let b = suggest_branch(
            "agent/",
            "Refactor the settings store so that layers merge in one place everywhere",
            &free,
        );
        let name = b.strip_prefix("agent/").unwrap();
        assert!(name.len() <= 40, "{name}");
        assert_eq!(name, "refactor-the-settings-store-so-that");
    }

    #[test]
    fn taken_names_get_a_number() {
        let taken = |b: &str| b == "agent/fix" || b == "agent/fix-2";
        assert_eq!(suggest_branch("agent/", "fix", &taken), "agent/fix-3");
    }

    #[test]
    fn an_empty_task_gives_session_n() {
        let taken = |b: &str| b == "agent/session-1";
        assert_eq!(suggest_branch("agent/", "  ", &taken), "agent/session-2");
    }

    #[test]
    fn the_directory_maps_slashes() {
        assert_eq!(
            worktree_dir(Path::new("/wt"), "coris", "agent/fix-bug"),
            PathBuf::from("/wt/coris-agent-fix-bug")
        );
    }

    #[test]
    fn home_is_expanded() {
        let home = Path::new("/home/me");
        assert_eq!(
            expand_home("~/.coris/worktrees", home),
            home.join(".coris/worktrees")
        );
        assert_eq!(expand_home("~", home), home);
        assert_eq!(expand_home("/abs", home), PathBuf::from("/abs"));
    }
}
