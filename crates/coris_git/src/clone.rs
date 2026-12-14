//! Cloning a repository from the welcome screen (`009` R6): through the
//! `git` CLI, so the credential helper and the SSH agent answer as in a
//! terminal, and Coris asks for and stores nothing.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::GitError;

/// The folder a clone of `url` gets: the last part of the URL or path,
/// without a trailing `/` or `.git`. `None` for text that cannot name one
/// (blank, an option, `.` or `..`).
pub fn repo_name_from_url(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') {
        return None;
    }
    let url = url.trim_end_matches(['/', '\\']);
    let url = url.strip_suffix(".git").unwrap_or(url);
    let url = url.trim_end_matches(['/', '\\']);
    let name = url.rsplit(['/', '\\', ':']).next().unwrap_or_default();
    (!name.is_empty() && name != "." && name != "..").then(|| name.to_owned())
}

/// `git clone -- <url> <dest>` with no shell and no prompt. A `dest` that
/// exists and is not an empty directory is refused before git runs.
pub fn clone_repository(git: &Path, url: &str, dest: &Path) -> Result<(), GitError> {
    if dest.exists() {
        let empty = std::fs::read_dir(dest).is_ok_and(|mut entries| entries.next().is_none());
        if !empty {
            return Err(GitError::DestinationExists(dest.to_path_buf()));
        }
    }
    let mut command = Command::new(git);
    command
        .arg("clone")
        .arg("--")
        .arg(url)
        .arg(dest)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(parent) = dest.parent().filter(|p| p.is_dir()) {
        command.current_dir(parent);
    }
    let output = command.output().map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => GitError::GitMissing,
        _ => GitError::Command(e.to_string()),
    })?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(GitError::Command(stderr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_last_part_of_the_url() {
        let cases = [
            ("https://github.com/a/shop.git", Some("shop")),
            ("https://github.com/a/shop", Some("shop")),
            ("https://github.com/a/shop/", Some("shop")),
            ("ssh://git@host:22/a/shop.git", Some("shop")),
            ("git@github.com:a/shop.git", Some("shop")),
            ("git@host:shop.git", Some("shop")),
            ("file:///srv/git/shop.git", Some("shop")),
            ("/srv/git/shop.git/", Some("shop")),
            ("  ../shop  ", Some("shop")),
            ("", None),
            ("   ", None),
            ("-uhack", None),
            ("..", None),
            ("https://host/a/..", None),
        ];
        for (url, name) in cases {
            assert_eq!(repo_name_from_url(url).as_deref(), name, "{url}");
        }
    }

    fn source() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        std::fs::write(dir.path().join("a.txt"), "a\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("t", "t@example.com").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "one", &tree, &[])
            .unwrap();
        dir
    }

    #[test]
    fn a_local_repository_clones_into_a_new_folder() {
        let src = source();
        let out = tempfile::tempdir().unwrap();
        let dest = out.path().join("copy");
        let url = src.path().to_str().unwrap();
        clone_repository(Path::new("git"), url, &dest).unwrap();
        assert_eq!(std::fs::read_to_string(dest.join("a.txt")).unwrap(), "a\n");
        assert!(crate::GitRepository::open(&dest).is_ok());
    }

    #[test]
    fn a_folder_with_files_is_refused_before_git_runs() {
        let out = tempfile::tempdir().unwrap();
        std::fs::write(out.path().join("x"), "").unwrap();
        assert_eq!(
            clone_repository(Path::new("/nonexistent/git"), "u", out.path()),
            Err(GitError::DestinationExists(out.path().to_path_buf()))
        );
        // An empty folder is fine: git runs (here, and is missing).
        let empty = out.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        assert_eq!(
            clone_repository(Path::new("/nonexistent/git"), "u", &empty),
            Err(GitError::GitMissing)
        );
    }

    #[test]
    fn a_failed_clone_carries_gits_message() {
        let out = tempfile::tempdir().unwrap();
        let missing = out.path().join("missing-source");
        let Err(GitError::Command(message)) = clone_repository(
            Path::new("git"),
            missing.to_str().unwrap(),
            &out.path().join("copy"),
        ) else {
            panic!("cloning a missing path fails");
        };
        assert!(message.contains("does not exist"), "{message}");
        assert!(!out.path().join("copy").exists());
    }
}
