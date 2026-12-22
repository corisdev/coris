//! Which window opens what (research R6): from a request and the open
//! windows to the steps the window side takes. The table is data-model.md's.

use std::path::{Path, PathBuf};

use super::{FileTarget, OpenRequest, Target, WindowChoice};
use crate::WorkspaceKey;

/// One open window; they are given last active first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: u64,
    pub workspace: Option<WorkspaceKey>,
    pub roots: Vec<PathBuf>,
    /// It shows the welcome screen.
    pub welcome: bool,
}

/// A window a step acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Window(u64),
    /// The one a step before opened.
    Opened,
}

/// `paths` is one folder, one workspace file, or several folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Front(u64),
    /// In place of the window's workspace, after its questions.
    Replace(u64, Vec<PathBuf>),
    /// In a window on the welcome screen.
    OpenIn(u64, Vec<PathBuf>),
    /// In a new window; with no paths, the welcome screen.
    OpenNew(Vec<PathBuf>),
    Add(u64, PathBuf),
    File(Place, FileTarget),
    Diff(Place, PathBuf, PathBuf),
}

/// The steps for `request`, received by the Coris of process `process`.
pub fn route(request: &OpenRequest, windows: &[WindowInfo], process: u32) -> Vec<Step> {
    let mut paths = Vec::new();
    let mut files = Vec::new();
    for target in &request.targets {
        match target {
            Target::Folder(path) | Target::WorkspaceFile(path) => {
                if !paths.contains(path) {
                    paths.push(path.clone());
                }
            }
            Target::File(file) => files.push(file.clone()),
        }
    }
    let origin = request
        .origin
        .filter(|o| o.process == process)
        .and_then(|o| windows.iter().find(|w| w.id == o.window));
    // The window a terminal or an agent of Coris belongs to, else the last
    // active one.
    let own = origin.or(windows.first());
    let with_workspace = origin
        .filter(|w| !w.welcome)
        .or_else(|| windows.iter().find(|w| !w.welcome));

    if request.diff {
        let [a, b] = files.as_slice() else {
            return Vec::new();
        };
        let (mut steps, place) = match with_workspace {
            Some(w) => (Vec::new(), Place::Window(w.id)),
            None => open(&[folder_of(&a.path)], WindowChoice::Auto, own, windows),
        };
        steps.push(Step::Diff(place, a.path.clone(), b.path.clone()));
        return steps;
    }
    if request.window == WindowChoice::Add
        && let (Some(folder), Some(w)) = (paths.first(), with_workspace)
    {
        return vec![Step::Add(w.id, folder.clone())];
    }
    if paths.is_empty() && files.is_empty() {
        return vec![match windows.first() {
            Some(w) if request.window != WindowChoice::New => Step::Front(w.id),
            _ => Step::OpenNew(Vec::new()),
        }];
    }

    let mut steps = Vec::new();
    // Where every file goes, once a step opened or chose a window for them.
    let mut place = None;
    if !paths.is_empty() {
        let (opening, at) = open(&paths, request.window, own, windows);
        steps = opening;
        place = Some(at);
    }
    for file in files {
        let at = place.unwrap_or_else(|| {
            let shown = match request.window {
                WindowChoice::New => None,
                _ => origin
                    .filter(|w| !w.welcome)
                    .or_else(|| windows.iter().find(|w| contains(w, &file.path)))
                    .or(with_workspace),
            };
            if let Some(w) = shown {
                return Place::Window(w.id);
            }
            let (opening, at) = open(&[folder_of(&file.path)], request.window, own, windows);
            steps.extend(opening);
            place = Some(at);
            at
        });
        steps.push(Step::File(at, file));
    }
    steps
}

/// Opens folders or a workspace file, and says in which window.
fn open(
    paths: &[PathBuf],
    choice: WindowChoice,
    own: Option<&WindowInfo>,
    windows: &[WindowInfo],
) -> (Vec<Step>, Place) {
    // A workspace is open in at most one window (`036` FR-004).
    for path in paths {
        let Some(w) = windows
            .iter()
            .find(|w| w.workspace.as_ref() == Some(&key(path)))
        else {
            continue;
        };
        let rest = paths
            .iter()
            .filter(|p| *p != path && !w.roots.contains(p))
            .map(|p| Step::Add(w.id, p.clone()));
        let steps = std::iter::once(Step::Front(w.id)).chain(rest).collect();
        return (steps, Place::Window(w.id));
    }
    // Several folders have no key of their own until they are saved.
    if paths.len() > 1
        && let Some(w) = windows
            .iter()
            .find(|w| w.workspace.is_none() && w.roots == paths)
    {
        return (vec![Step::Front(w.id)], Place::Window(w.id));
    }
    let paths = paths.to_vec();
    match (choice, own, windows.first()) {
        (WindowChoice::Reuse, Some(w), _) => {
            (vec![Step::Replace(w.id, paths)], Place::Window(w.id))
        }
        (WindowChoice::Auto | WindowChoice::Add, _, Some(w)) if w.welcome => {
            (vec![Step::OpenIn(w.id, paths)], Place::Window(w.id))
        }
        _ => (vec![Step::OpenNew(paths)], Place::Opened),
    }
}

fn key(path: &Path) -> WorkspaceKey {
    if path.is_dir() {
        WorkspaceKey::folder(path)
    } else {
        WorkspaceKey::file(path)
    }
}

fn contains(window: &WindowInfo, file: &Path) -> bool {
    window.roots.iter().any(|root| file.starts_with(root))
}

fn folder_of(file: &Path) -> PathBuf {
    file.parent().unwrap_or(file).to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::super::Origin;
    use super::*;

    const ME: u32 = 100;

    struct World(tempfile::TempDir);

    impl World {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            for folder in ["a", "a/inner", "b", "c"] {
                std::fs::create_dir(dir.path().join(folder)).unwrap();
            }
            std::fs::write(dir.path().join("w.coris-workspace"), "{}").unwrap();
            Self(dir)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.path().canonicalize().unwrap().join(name)
        }

        /// A window over one folder.
        fn window(&self, id: u64, folder: &str) -> WindowInfo {
            WindowInfo {
                id,
                workspace: Some(WorkspaceKey::folder(&self.path(folder))),
                roots: vec![self.path(folder)],
                welcome: false,
            }
        }

        fn file(&self, name: &str) -> FileTarget {
            FileTarget {
                path: self.path(name),
                line: Some(3),
                column: None,
            }
        }

        fn request(&self, targets: &[&str]) -> OpenRequest {
            OpenRequest {
                targets: targets
                    .iter()
                    .map(|name| {
                        if name.ends_with(".coris-workspace") {
                            Target::WorkspaceFile(self.path(name))
                        } else if name.contains('.') {
                            Target::File(self.file(name))
                        } else {
                            Target::Folder(self.path(name))
                        }
                    })
                    .collect(),
                ..OpenRequest::default()
            }
        }
    }

    fn welcome(id: u64) -> WindowInfo {
        WindowInfo {
            id,
            workspace: None,
            roots: Vec::new(),
            welcome: true,
        }
    }

    fn with(mut request: OpenRequest, window: WindowChoice) -> OpenRequest {
        request.window = window;
        request
    }

    fn from(mut request: OpenRequest, process: u32, window: u64) -> OpenRequest {
        request.origin = Some(Origin {
            process,
            window,
            agent: false,
        });
        request
    }

    #[test]
    fn nothing_brings_coris_forward() {
        let w = World::new();
        let r = w.request(&[]);
        assert_eq!(
            route(&r, &[w.window(1, "a"), w.window(2, "b")], ME),
            [Step::Front(1)]
        );
        assert_eq!(route(&r, &[], ME), [Step::OpenNew(vec![])]);
        assert_eq!(
            route(&with(r, WindowChoice::New), &[w.window(1, "a")], ME),
            [Step::OpenNew(vec![])]
        );
    }

    #[test]
    fn one_folder() {
        let w = World::new();
        let r = w.request(&["a"]);
        let a = vec![w.path("a")];
        // Shown: its window, whatever the option.
        for choice in [WindowChoice::Auto, WindowChoice::New, WindowChoice::Reuse] {
            assert_eq!(
                route(
                    &with(r.clone(), choice),
                    &[w.window(1, "b"), w.window(2, "a")],
                    ME
                ),
                [Step::Front(2)]
            );
        }
        let other = [w.window(1, "b"), welcome(2)];
        assert_eq!(route(&r, &other, ME), [Step::OpenNew(a.clone())]);
        assert_eq!(
            route(&r, &[welcome(2), w.window(1, "b")], ME),
            [Step::OpenIn(2, a.clone())]
        );
        assert_eq!(route(&r, &[], ME), [Step::OpenNew(a.clone())]);
        assert_eq!(
            route(&with(r.clone(), WindowChoice::New), &[welcome(2)], ME),
            [Step::OpenNew(a.clone())]
        );
        let reuse = with(r, WindowChoice::Reuse);
        assert_eq!(route(&reuse, &other, ME), [Step::Replace(1, a.clone())]);
        assert_eq!(route(&reuse, &[], ME), [Step::OpenNew(a)]);
    }

    #[test]
    fn a_workspace_file_and_its_folders_are_different_workspaces() {
        let w = World::new();
        let saved = WindowInfo {
            id: 1,
            workspace: Some(WorkspaceKey::file(&w.path("w.coris-workspace"))),
            roots: vec![w.path("a")],
            welcome: false,
        };
        assert_eq!(
            route(
                &w.request(&["w.coris-workspace"]),
                std::slice::from_ref(&saved),
                ME
            ),
            [Step::Front(1)]
        );
        // A folder inside an open workspace opens on its own.
        for folder in ["a", "a/inner"] {
            assert_eq!(
                route(&w.request(&[folder]), std::slice::from_ref(&saved), ME),
                [Step::OpenNew(vec![w.path(folder)])]
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_the_folder_it_leads_to() {
        let w = World::new();
        std::os::unix::fs::symlink(w.path("a"), w.path("link")).unwrap();
        assert_eq!(
            route(&w.request(&["link"]), &[w.window(1, "a")], ME),
            [Step::Front(1)]
        );
    }

    #[test]
    fn several_folders() {
        let w = World::new();
        let r = w.request(&["a", "b", "c"]);
        let all = vec![w.path("a"), w.path("b"), w.path("c")];
        assert_eq!(route(&r, &[], ME), [Step::OpenNew(all.clone())]);
        assert_eq!(route(&r, &[welcome(4)], ME), [Step::OpenIn(4, all.clone())]);
        assert_eq!(
            route(&r, &[w.window(2, "b")], ME),
            [
                Step::Front(2),
                Step::Add(2, w.path("a")),
                Step::Add(2, w.path("c"))
            ]
        );
        // Asked for twice: the window that shows them all.
        let unsaved = WindowInfo {
            id: 3,
            workspace: None,
            roots: all,
            welcome: false,
        };
        assert_eq!(route(&r, &[unsaved], ME), [Step::Front(3)]);
        assert_eq!(
            route(&w.request(&["a", "a"]), &[], ME),
            [Step::OpenNew(vec![w.path("a")])]
        );
    }

    #[test]
    fn add_goes_to_the_last_window_with_a_workspace() {
        let w = World::new();
        let r = with(w.request(&["c"]), WindowChoice::Add);
        let windows = [welcome(3), w.window(1, "a"), w.window(2, "b")];
        assert_eq!(route(&r, &windows, ME), [Step::Add(1, w.path("c"))]);
        assert_eq!(
            route(&from(r.clone(), ME, 2), &windows, ME),
            [Step::Add(2, w.path("c"))]
        );
        assert_eq!(
            route(&r, &[welcome(3)], ME),
            [Step::OpenIn(3, vec![w.path("c")])]
        );
        assert_eq!(route(&r, &[], ME), [Step::OpenNew(vec![w.path("c")])]);
    }

    #[test]
    fn a_file_goes_to_the_window_that_holds_it() {
        let w = World::new();
        let r = w.request(&["a/x.rs"]);
        let file = |place| Step::File(place, w.file("a/x.rs"));
        let windows = [w.window(1, "b"), w.window(2, "a"), w.window(3, "a")];
        assert_eq!(route(&r, &windows, ME), [file(Place::Window(2))]);
        // Nobody holds it: the last active one with a workspace.
        assert_eq!(
            route(&r, &[welcome(9), w.window(1, "b")], ME),
            [file(Place::Window(1))]
        );
        assert_eq!(
            route(&r, &[welcome(9)], ME),
            [Step::OpenIn(9, vec![w.path("a")]), file(Place::Window(9))]
        );
        assert_eq!(
            route(&r, &[], ME),
            [Step::OpenNew(vec![w.path("a")]), file(Place::Opened)]
        );
        assert_eq!(
            route(&with(r, WindowChoice::New), &[w.window(1, "b")], ME),
            [Step::OpenNew(vec![w.path("a")]), file(Place::Opened)]
        );
    }

    #[test]
    fn several_files_open_one_window_at_most() {
        let w = World::new();
        assert_eq!(
            route(&w.request(&["a/x.rs", "b/y.rs"]), &[], ME),
            [
                Step::OpenNew(vec![w.path("a")]),
                Step::File(Place::Opened, w.file("a/x.rs")),
                Step::File(Place::Opened, w.file("b/y.rs")),
            ]
        );
        assert_eq!(
            route(
                &w.request(&["a/x.rs", "b/y.rs"]),
                &[w.window(1, "a"), w.window(2, "b")],
                ME
            ),
            [
                Step::File(Place::Window(1), w.file("a/x.rs")),
                Step::File(Place::Window(2), w.file("b/y.rs")),
            ]
        );
    }

    #[test]
    fn files_given_with_folders_go_with_them() {
        let w = World::new();
        let r = w.request(&["a/x.rs", "b"]);
        assert_eq!(
            route(&r, &[w.window(1, "a")], ME),
            [
                Step::OpenNew(vec![w.path("b")]),
                Step::File(Place::Opened, w.file("a/x.rs"))
            ]
        );
        assert_eq!(
            route(&r, &[w.window(1, "a"), w.window(2, "b")], ME),
            [
                Step::Front(2),
                Step::File(Place::Window(2), w.file("a/x.rs"))
            ]
        );
    }

    #[test]
    fn a_comparison() {
        let w = World::new();
        let mut r = w.request(&["a/x.rs", "b/y.rs"]);
        r.diff = true;
        let diff = |place| Step::Diff(place, w.path("a/x.rs"), w.path("b/y.rs"));
        let windows = [welcome(9), w.window(1, "c"), w.window(2, "a")];
        assert_eq!(route(&r, &windows, ME), [diff(Place::Window(1))]);
        assert_eq!(
            route(&from(r.clone(), ME, 2), &windows, ME),
            [diff(Place::Window(2))]
        );
        assert_eq!(
            route(&r, &[], ME),
            [Step::OpenNew(vec![w.path("a")]), diff(Place::Opened)]
        );
    }

    #[test]
    fn a_command_inside_coris_acts_on_its_window() {
        let w = World::new();
        let windows = [w.window(1, "a"), w.window(2, "b")];
        let file = w.request(&["a/x.rs"]);
        assert_eq!(
            route(&from(file.clone(), ME, 2), &windows, ME),
            [Step::File(Place::Window(2), w.file("a/x.rs"))]
        );
        // Of another Coris, or of a window that is gone.
        for (process, window) in [(ME + 1, 2), (ME, 7)] {
            assert_eq!(
                route(&from(file.clone(), process, window), &windows, ME),
                [Step::File(Place::Window(1), w.file("a/x.rs"))]
            );
        }
        let folder = w.request(&["c"]);
        assert_eq!(
            route(
                &from(with(folder.clone(), WindowChoice::Reuse), ME, 2),
                &windows,
                ME
            ),
            [Step::Replace(2, vec![w.path("c")])]
        );
        // A folder with no option follows the usual rules.
        assert_eq!(
            route(&from(folder, ME, 2), &windows, ME),
            [Step::OpenNew(vec![w.path("c")])]
        );
    }
}
