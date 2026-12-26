//! The folders a session works in beside its own (`085` User Story 4):
//! which can be added, and how the paths in them are named.

use std::fmt;
use std::path::{Path, PathBuf};

/// Why a folder cannot be added to a session (research R12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderRefused {
    NotAFolder,
    /// The session's own folder, or one inside it.
    Own,
    /// An added folder, or one inside it.
    Included,
}

impl fmt::Display for FolderRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FolderRefused::NotAFolder => "This is not a folder",
            FolderRefused::Own => "This is already the session\u{2019}s own folder",
            FolderRefused::Included => "The session already works in this folder",
        })
    }
}

/// How a change of the folders of an open session is made (research R10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderChange {
    /// After the turn, and once nothing runs in the background.
    WhenQuiet,
    /// After the turn; what runs in the background ends.
    Now,
    /// A folder is no longer trusted: its files are refused at once, and the
    /// agent is told after the turn, whatever runs in the background.
    Untrusted,
}

/// The real path of the folder `path`, when it can be added to a session of
/// folder `own` that already works in `added`.
pub fn check(own: &Path, added: &[PathBuf], path: &Path) -> Result<PathBuf, FolderRefused> {
    let real = path
        .canonicalize()
        .ok()
        .filter(|p| p.is_dir())
        .ok_or(FolderRefused::NotAFolder)?;
    let own = own.canonicalize().unwrap_or_else(|_| own.to_path_buf());
    if real.starts_with(&own) {
        return Err(FolderRefused::Own);
    }
    if added.iter().any(|a| real.starts_with(a)) {
        return Err(FolderRefused::Included);
    }
    Ok(real)
}

/// `added` with the checked folder `real`, which takes the place of those
/// inside it.
pub fn with(added: &[PathBuf], real: PathBuf) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = added
        .iter()
        .filter(|a| !a.starts_with(&real))
        .cloned()
        .collect();
    all.push(real);
    all
}

/// A folder's own name.
pub fn name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// The names of `folders` in a sentence: "web", "web and docs".
pub fn names(folders: &[PathBuf]) -> String {
    let names: Vec<String> = folders.iter().map(|f| name(f)).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

/// The added folder that holds `path`, the most specific one, unless the
/// session's own folder holds it.
pub fn holding<'a>(path: &Path, own: &Path, added: &'a [PathBuf]) -> Option<&'a Path> {
    if path.starts_with(own) {
        return None;
    }
    added
        .iter()
        .filter(|a| path.starts_with(a))
        .max_by_key(|a| a.components().count())
        .map(PathBuf::as_path)
}

/// `path` as a session shows it: relative to its own folder, with the
/// folder's name in front in an added one, else whole.
pub fn shown(path: &Path, own: &Path, added: &[PathBuf]) -> PathBuf {
    if let Ok(relative) = path.strip_prefix(own) {
        return relative.to_path_buf();
    }
    match holding(path, own, added) {
        Some(folder) => {
            let relative = path.strip_prefix(folder).unwrap_or(path);
            Path::new(&name(folder)).join(relative)
        }
        None => path.to_path_buf(),
    }
}

/// What a change from `old` to `new` does, its two halves joined by `join`:
/// "web is added", "web and docs are removed", "the folders are changed".
fn change(old: &[PathBuf], new: &[PathBuf], join: impl Fn(&str, &str) -> String) -> String {
    let of = |a: &[PathBuf], b: &[PathBuf]| -> Vec<PathBuf> {
        a.iter().filter(|f| !b.contains(f)).cloned().collect()
    };
    let (added, removed) = (of(new, old), of(old, new));
    let (folders, done) = match (added.is_empty(), removed.is_empty()) {
        (false, true) => (added, "added"),
        (true, false) => (removed, "removed"),
        _ => return join("The folders are", "changed"),
    };
    let verb = if folders.len() == 1 { "is" } else { "are" };
    join(&format!("{} {verb}", names(&folders)), done)
}

/// "web is added after this turn", while the change waits; without a turn,
/// for what runs in the background.
pub fn waiting(old: &[PathBuf], new: &[PathBuf], in_turn: bool) -> String {
    let when = if in_turn {
        "after this turn"
    } else {
        "when the background tasks have ended"
    };
    change(old, new, |who, done| format!("{who} {done} {when}"))
}

/// The line for a change the agent did not take.
pub(crate) fn failed(old: &[PathBuf], new: &[PathBuf], reason: &str) -> String {
    change(old, new, |who, done| format!("{who} not {done}: {reason}"))
}

/// The line for folders a saved session had and no longer gets.
pub fn left_out(gone: &[PathBuf], untrusted: &[PathBuf], declined: &[PathBuf]) -> Option<String> {
    let part = |folders: &[PathBuf], why: &str| {
        let verb = if folders.len() == 1 { "is" } else { "are" };
        (!folders.is_empty()).then(|| format!("{} {verb} {why}", names(folders)))
    };
    let parts: Vec<String> = [
        part(gone, "no longer there"),
        part(untrusted, "not trusted any more"),
        part(declined, "not allowed with what it brings"),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| {
        format!(
            "{}: the session goes on without {}.",
            parts.join(", "),
            if gone.len() + untrusted.len() + declined.len() == 1 {
                "it"
            } else {
                "them"
            }
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_added_once_and_by_its_real_path() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for dir in ["shop/api/src", "shop/web/ui"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let (own, web) = (root.join("shop/api"), root.join("shop/web"));
        std::fs::write(root.join("file"), "").unwrap();
        let check = |added: &[PathBuf], path: &str| check(&own, added, &root.join(path));
        assert_eq!(check(&[], "shop/web"), Ok(web.clone()));
        assert_eq!(check(&[], "shop/api/../web"), Ok(web.clone()));
        // Around the session's own folder is allowed.
        assert_eq!(check(&[], "shop"), Ok(root.join("shop")));
        assert_eq!(check(&[], "shop/api"), Err(FolderRefused::Own));
        assert_eq!(check(&[], "shop/api/src"), Err(FolderRefused::Own));
        assert_eq!(check(&[], "file"), Err(FolderRefused::NotAFolder));
        assert_eq!(check(&[], "gone"), Err(FolderRefused::NotAFolder));
        let added = std::slice::from_ref(&web);
        assert_eq!(check(added, "shop/web"), Err(FolderRefused::Included));
        assert_eq!(check(added, "shop/web/ui"), Err(FolderRefused::Included));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&web, root.join("link")).unwrap();
            std::os::unix::fs::symlink(&own, root.join("self")).unwrap();
            assert_eq!(check(&[], "link"), Ok(web.clone()));
            assert_eq!(check(added, "link"), Err(FolderRefused::Included));
            assert_eq!(check(&[], "self"), Err(FolderRefused::Own));
        }
        // One around an added one takes its place.
        assert_eq!(with(added, root.join("shop")), [root.join("shop")]);
        assert_eq!(with(added, "/docs".into()), [web, "/docs".into()]);
    }

    #[test]
    fn paths_say_which_folder_they_are_in() {
        let own = Path::new("/shop/api");
        let added: Vec<PathBuf> = ["/shop", "/shop/web"].map(PathBuf::from).into();
        let shown = |path: &str| shown(Path::new(path), own, &added);
        assert_eq!(shown("/shop/api/src/a.rs"), Path::new("src/a.rs"));
        assert_eq!(shown("/shop/web/ui/b.ts"), Path::new("web/ui/b.ts"));
        assert_eq!(shown("/shop/readme"), Path::new("shop/readme"));
        assert_eq!(shown("/etc/hosts"), Path::new("/etc/hosts"));
    }

    #[test]
    fn a_change_is_told_in_words() {
        let list = |names: &[&str]| -> Vec<PathBuf> {
            names.iter().map(|n| Path::new("/w").join(n)).collect()
        };
        assert_eq!(
            waiting(&[], &list(&["web"]), true),
            "web is added after this turn"
        );
        assert_eq!(
            waiting(&list(&["a", "b", "c"]), &[], false),
            "a, b and c are removed when the background tasks have ended"
        );
        assert_eq!(
            waiting(&list(&["a"]), &list(&["b"]), true),
            "The folders are changed after this turn"
        );
        assert_eq!(
            failed(&[], &list(&["web"]), "no such folder"),
            "web is not added: no such folder"
        );
        assert_eq!(left_out(&[], &[], &[]), None);
        assert_eq!(
            left_out(&list(&["web"]), &[], &[]).unwrap(),
            "web is no longer there: the session goes on without it."
        );
        assert_eq!(
            left_out(&list(&["web"]), &list(&["docs"]), &[]).unwrap(),
            "web is no longer there, docs is not trusted any more: \
             the session goes on without them."
        );
    }
}
