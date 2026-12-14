//! Rename, Delete and Reveal of the Explorer's context menu.
//!
//! An entry is named by its path relative to its workspace folder; a rename
//! stays inside that folder and never replaces another entry. Delete moves
//! the entry to the system Trash, so it can be restored. Reveal asks the
//! system's file manager to show the entry; it runs only on the user's
//! request and never runs anything from the folder.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use crate::create::{CreateError, valid_name};

/// `rel` names an entry inside its folder, not the folder itself.
fn check_entry(rel: &Path) -> Result<(), CreateError> {
    let inside = rel.components().next().is_some()
        && rel.components().all(|c| matches!(c, Component::Normal(_)));
    if inside {
        Ok(())
    } else {
        Err(CreateError::Invalid(rel.display().to_string()))
    }
}

/// Renames `rel` (relative to `root`) to `name` in the same parent and
/// returns the new path relative to `root`. A name with `/` moves the entry
/// into folders below that parent, made on the way.
pub fn rename_entry(root: &Path, rel: &Path, name: &str) -> Result<PathBuf, CreateError> {
    check_entry(rel)?;
    let name = name.trim();
    let parent = rel.parent().unwrap_or(Path::new(""));
    let to = parent.join(valid_name(name)?);
    if to == rel {
        return Ok(to);
    }
    // A folder cannot go inside itself.
    if to.starts_with(rel) {
        return Err(CreateError::Invalid(name.to_owned()));
    }
    let (from_abs, to_abs) = (root.join(rel), root.join(&to));
    let io = |e: std::io::Error| CreateError::Io(e.to_string());
    from_abs.symlink_metadata().map_err(io)?;
    // A name that differs only in case on a case-insensitive disk is the
    // entry itself; anything else in the way is refused.
    if to_abs.symlink_metadata().is_ok() && !same_entry(&from_abs, &to_abs) {
        return Err(CreateError::Exists(name.to_owned()));
    }
    if let Some(dir) = to_abs.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    std::fs::rename(&from_abs, &to_abs).map_err(io)?;
    Ok(to)
}

#[cfg(unix)]
fn same_entry(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    match (a.symlink_metadata(), b.symlink_metadata()) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_entry(_: &Path, _: &Path) -> bool {
    false
}

/// Moves `rel` (relative to `root`) to the system Trash. A symlink goes to
/// the Trash itself, not what it points to.
pub fn trash_entry(root: &Path, rel: &Path) -> Result<(), CreateError> {
    check_entry(rel)?;
    let path = root.join(rel);
    path.symlink_metadata()
        .map_err(|e| CreateError::Io(e.to_string()))?;
    #[allow(unused_mut)]
    let mut trash = trash::TrashContext::default();
    // The file manager's own call: no AppleScript, so no Automation prompt.
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos as _};
        trash.set_delete_method(DeleteMethod::NsFileManager);
    }
    trash
        .delete(&path)
        .map_err(|e| CreateError::Io(e.to_string()))
}

/// The program and arguments that show `path` in the file manager: Finder
/// with the entry selected on macOS, its containing folder elsewhere.
pub fn reveal_command(path: &Path, macos: bool) -> (&'static str, Vec<OsString>) {
    if macos {
        ("open", vec!["-R".into(), path.into()])
    } else {
        let folder = path.parent().unwrap_or(path);
        ("xdg-open", vec![folder.into()])
    }
}

/// Shows `path` in the system's file manager and waits for the opener to
/// return.
pub fn reveal(path: &Path) -> std::io::Result<()> {
    let (program, args) = reveal_command(path, cfg!(target_os = "macos"));
    let status = Command::new(program).args(args).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("{program} failed: {status}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn renames_a_file_in_its_folder() {
        let dir = tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/a.rs"), "keep").unwrap();
        let to = rename_entry(dir.path(), Path::new("src/a.rs"), " b.rs ").unwrap();
        assert_eq!(to, PathBuf::from("src/b.rs"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("src/b.rs")).unwrap(),
            "keep"
        );
        assert!(!dir.path().join("src/a.rs").exists());
        // The same name is nothing to do.
        assert_eq!(
            rename_entry(dir.path(), Path::new("src/b.rs"), "b.rs"),
            Ok(PathBuf::from("src/b.rs"))
        );
    }

    #[test]
    fn renames_a_folder_with_its_contents_and_into_new_folders() {
        let dir = tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("old/sub")).unwrap();
        let to = rename_entry(dir.path(), Path::new("old"), "new").unwrap();
        assert_eq!(to, PathBuf::from("new"));
        assert!(dir.path().join("new/sub").is_dir());
        let to = rename_entry(dir.path(), Path::new("new"), "a/b").unwrap();
        assert!(dir.path().join(&to).join("sub").is_dir());
        assert_eq!(to, PathBuf::from("a/b"));
    }

    #[test]
    fn a_rename_refuses_an_existing_name_and_leaving_the_folder() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("a.txt"), "a").unwrap();
        std::fs::write(root.join("b.txt"), "b").unwrap();
        std::fs::create_dir(root.join("d")).unwrap();
        assert_eq!(
            rename_entry(root, Path::new("a.txt"), "b.txt"),
            Err(CreateError::Exists("b.txt".into()))
        );
        assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "b");
        for bad in ["../x", "/tmp/x", "a/../../x", ""] {
            assert!(
                rename_entry(root, Path::new("a.txt"), bad).is_err(),
                "{bad}"
            );
        }
        assert!(matches!(
            rename_entry(root, Path::new("d"), "d/inner"),
            Err(CreateError::Invalid(_))
        ));
        // The folder itself, or a path climbing out, is not an entry.
        for rel in ["", "..", "../a.txt"] {
            assert!(matches!(
                rename_entry(root, Path::new(rel), "x"),
                Err(CreateError::Invalid(_))
            ));
        }
        assert!(matches!(
            rename_entry(root, Path::new("missing"), "x"),
            Err(CreateError::Io(_))
        ));
        assert!(root.join("a.txt").is_file());
    }

    #[test]
    fn a_case_only_rename_works_on_any_disk() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("readme.md"), "").unwrap();
        let to = rename_entry(dir.path(), Path::new("readme.md"), "README.md").unwrap();
        assert_eq!(to, PathBuf::from("README.md"));
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["README.md"]);
    }

    #[test]
    fn delete_refuses_the_folder_itself_and_what_is_outside_or_missing() {
        let dir = tempdir().unwrap();
        for rel in ["", "..", "../x", "/etc"] {
            assert!(matches!(
                trash_entry(dir.path(), Path::new(rel)),
                Err(CreateError::Invalid(_))
            ));
        }
        assert!(matches!(
            trash_entry(dir.path(), Path::new("missing")),
            Err(CreateError::Io(_))
        ));
        assert!(dir.path().is_dir());
    }

    #[test]
    fn delete_moves_the_entry_out_of_the_folder() {
        let dir = tempdir().unwrap();
        let name = format!("coris-trash-test-{}.txt", std::process::id());
        std::fs::write(dir.path().join(&name), "").unwrap();
        trash_entry(dir.path(), Path::new(&name)).unwrap();
        assert!(!dir.path().join(&name).exists());
    }

    #[test]
    fn reveal_selects_in_finder_and_opens_the_containing_folder_elsewhere() {
        let path = Path::new("/w/src/main.rs");
        let (program, args) = reveal_command(path, true);
        assert_eq!(program, "open");
        assert_eq!(args, [OsString::from("-R"), OsString::from(path)]);
        let (program, args) = reveal_command(path, false);
        assert_eq!(program, "xdg-open");
        assert_eq!(args, [OsString::from("/w/src")]);
    }
}
