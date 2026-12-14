//! Creating files and folders from the Explorer's New File and New Folder.
//!
//! A name may hold `/` to create the folders on the way (`src/api/mod.rs`),
//! as VS Code allows. Nothing that already exists is overwritten.

use std::fs::OpenOptions;
use std::path::{Component, Path, PathBuf};

/// What New File or New Folder makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewEntry {
    File,
    Folder,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CreateError {
    #[error("A file or folder name must be provided.")]
    Empty,
    #[error("The name {0} is not valid as a file or folder name.")]
    Invalid(String),
    #[error("A file or folder {0} already exists at this location.")]
    Exists(String),
    #[error("{0}")]
    Io(String),
}

/// Creates `name` inside `parent` (relative to `root`) and returns the new
/// entry's path relative to `root`.
pub fn create_entry(
    root: &Path,
    parent: &Path,
    name: &str,
    kind: NewEntry,
) -> Result<PathBuf, CreateError> {
    let name = name.trim();
    let rel = parent.join(valid_name(name)?);
    let abs = root.join(&rel);
    if abs.symlink_metadata().is_ok() {
        return Err(CreateError::Exists(name.to_owned()));
    }
    let io = |e: std::io::Error| CreateError::Io(e.to_string());
    match kind {
        NewEntry::Folder => std::fs::create_dir_all(&abs).map_err(io)?,
        NewEntry::File => {
            if let Some(dir) = abs.parent() {
                std::fs::create_dir_all(dir).map_err(io)?;
            }
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&abs)
                .map_err(io)?;
        }
    }
    Ok(rel)
}

/// `name` as a path below a folder: not empty, and only plain parts, so it
/// cannot climb out of the folder it is joined to.
pub(crate) fn valid_name(name: &str) -> Result<&Path, CreateError> {
    if name.is_empty() {
        return Err(CreateError::Empty);
    }
    let rel_name = Path::new(name.trim_end_matches(['/', '\\']));
    let valid = !rel_name.as_os_str().is_empty()
        && !name.contains('\0')
        && rel_name
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
    if valid {
        Ok(rel_name)
    } else {
        Err(CreateError::Invalid(name.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn creates_a_file_and_a_folder() {
        let dir = tempdir().unwrap();
        let rel = create_entry(dir.path(), Path::new(""), "notes.md", NewEntry::File).unwrap();
        assert_eq!(rel, PathBuf::from("notes.md"));
        assert!(dir.path().join("notes.md").is_file());
        let rel = create_entry(dir.path(), Path::new(""), "docs", NewEntry::Folder).unwrap();
        assert!(dir.path().join(rel).is_dir());
    }

    #[test]
    fn a_name_with_slashes_creates_the_folders_on_the_way() {
        let dir = tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        let rel = create_entry(dir.path(), Path::new("src"), "api/mod.rs", NewEntry::File).unwrap();
        assert_eq!(rel, PathBuf::from("src/api/mod.rs"));
        assert!(dir.path().join("src/api/mod.rs").is_file());
    }

    #[test]
    fn refuses_empty_invalid_and_existing_names() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "keep").unwrap();
        let root = dir.path();
        let here = Path::new("");
        assert_eq!(
            create_entry(root, here, "  ", NewEntry::File),
            Err(CreateError::Empty)
        );
        for bad in ["../x", "/etc/x", "a/../b", "./x"] {
            assert!(
                matches!(
                    create_entry(root, here, bad, NewEntry::File),
                    Err(CreateError::Invalid(_))
                ),
                "{bad}"
            );
        }
        assert_eq!(
            create_entry(root, here, "a.txt", NewEntry::File),
            Err(CreateError::Exists("a.txt".into()))
        );
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "keep");
    }
}
