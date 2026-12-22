//! The link that puts `coris` on `PATH` (contracts/command-link.md): whose
//! it is, from the files alone each time, and making and removing it.

use std::path::{Component, Path, PathBuf};
use std::process::Command;

use crate::updates::{Os, PACKAGE_MARKER, bundle_of, is_source_build, linux_app_of};

/// What [`LinkProbe::state`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    /// Coris's link starts this copy.
    Installed,
    /// The install script's link, or a package: not Coris's to remove.
    ByInstaller,
    NotInstalled,
    /// It starts another copy, which exists.
    OtherCopy(PathBuf),
    /// It started a copy that is gone.
    TargetGone(PathBuf),
    /// Not a link to a Coris.
    SomethingElse,
}

/// Why this copy cannot be installed as a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    SourceBuild,
    DiskImage,
    Translocated,
}

impl Refusal {
    pub fn text(self) -> &'static str {
        match self {
            Self::SourceBuild => "This build of Coris cannot be installed as a command.",
            Self::DiskImage | Self::Translocated => {
                "Move Coris to Applications first, then install the command."
            }
        }
    }
}

/// How a change ended, when nothing went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Done,
    /// The user closed the system's password dialog.
    Cancelled,
}

/// Where the links are, and the copy of Coris that asks.
#[derive(Debug, Clone)]
pub struct LinkProbe {
    pub os: Os,
    /// This program, links resolved.
    pub exe: PathBuf,
    pub source_build: bool,
    /// Where Coris makes its link.
    pub place: PathBuf,
    /// The install script's link and its app (`056`).
    pub script_link: PathBuf,
    pub script_app: PathBuf,
    /// The folders of the login shell's `PATH`.
    pub path: Vec<PathBuf>,
}

/// What is at one place.
enum Found {
    Nothing,
    Coris { target: PathBuf, exists: bool },
    Else,
}

impl LinkProbe {
    /// The probe of the running process; `path` is the login shell's.
    pub fn current(home: &Path, path: Vec<PathBuf>) -> Self {
        let exe = super::current_exe();
        let os = Os::current();
        let script_link = home.join(".local/bin/coris");
        Self {
            os,
            source_build: is_source_build(&exe, cfg!(debug_assertions)),
            exe,
            place: if os == Os::MacOs {
                PathBuf::from("/usr/local/bin/coris")
            } else {
                script_link.clone()
            },
            script_link,
            script_app: home.join(".local/coris.app"),
            path,
        }
    }

    /// The state and the path it is about (data-model.md, `LinkState`).
    pub fn state(&self) -> (LinkState, PathBuf) {
        if self
            .exe
            .parent()
            .is_some_and(|dir| dir.join(PACKAGE_MARKER).exists())
        {
            return (LinkState::ByInstaller, self.exe.clone());
        }
        let own = self.look(&self.place);
        // On macOS the script has a place of its own. With both links there,
        // the row is about the one a terminal finds first.
        if self.script_link != self.place
            && matches!(self.look(&self.script_link),
                Found::Coris { target, .. } if target == self.exe)
            && (matches!(own, Found::Nothing) || self.comes_first(&self.script_link, &self.place))
        {
            return (LinkState::ByInstaller, self.script_link.clone());
        }
        let state = match own {
            Found::Nothing => LinkState::NotInstalled,
            Found::Else => LinkState::SomethingElse,
            Found::Coris {
                target,
                exists: false,
            } => LinkState::TargetGone(target),
            Found::Coris { target, .. } if target != self.exe => LinkState::OtherCopy(target),
            Found::Coris { target, .. }
                if self.script_link == self.place
                    && target.starts_with(crate::canonical(&self.script_app)) =>
            {
                LinkState::ByInstaller
            }
            Found::Coris { .. } => LinkState::Installed,
        };
        (state, self.place.clone())
    }

    fn comes_first(&self, a: &Path, b: &Path) -> bool {
        let at = |link: &Path| {
            let dir = link.parent()?;
            self.path.iter().position(|d| d == dir)
        };
        match (at(a), at(b)) {
            (Some(a), Some(b)) => a < b,
            (found, None) => found.is_some(),
            (None, Some(_)) => false,
        }
    }

    fn look(&self, place: &Path) -> Found {
        match std::fs::symlink_metadata(place) {
            Err(_) => return Found::Nothing,
            Ok(meta) if !meta.is_symlink() => return Found::Else,
            Ok(_) => {}
        }
        let (target, exists) = match std::fs::canonicalize(place) {
            Ok(target) => (target, true),
            Err(_) => (last_target(place), false),
        };
        // By the shape of its path: a target is never run to find out, and
        // one that is gone has a shape too (research R8).
        if target == self.exe || is_coris(&target) {
            Found::Coris { target, exists }
        } else {
            Found::Else
        }
    }

    pub fn refusal(&self) -> Option<Refusal> {
        let translocated = Component::Normal("AppTranslocation".as_ref());
        if self.source_build {
            Some(Refusal::SourceBuild)
        } else if self.os != Os::MacOs {
            None
        } else if self.exe.components().any(|c| c == translocated) {
            Some(Refusal::Translocated)
        } else if self.exe.starts_with("/Volumes") {
            Some(Refusal::DiskImage)
        } else {
            None
        }
    }

    /// The folder of Coris's link is on the login `PATH`.
    pub fn on_path(&self) -> bool {
        self.place
            .parent()
            .is_some_and(|dir| self.path.iter().any(|d| d == dir))
    }

    /// Makes the link, as the files are now. `replace`: the user agreed to
    /// take it from the copy at that target.
    pub fn install(&self, replace: Option<&Path>) -> Result<Change, String> {
        if let Some(refusal) = self.refusal() {
            return Err(refusal.text().into());
        }
        let (state, path) = self.state();
        match state {
            LinkState::Installed | LinkState::ByInstaller => return Ok(Change::Done),
            LinkState::NotInstalled | LinkState::TargetGone(_) => {}
            LinkState::OtherCopy(target) if replace == Some(target.as_path()) => {}
            LinkState::OtherCopy(target) => {
                return Err(format!(
                    "{} points to another copy now: {}",
                    path.display(),
                    target.display()
                ));
            }
            LinkState::SomethingElse => {
                return Err(format!(
                    "{} is not a Coris command. Move it away and install again.",
                    path.display()
                ));
            }
        }
        self.changed(make_link(&self.exe, &self.place), INSTALL_SCRIPT)
    }

    /// Removes the link, if it is Coris's and starts this copy.
    pub fn uninstall(&self) -> Result<Change, String> {
        match self.state() {
            (LinkState::Installed, _) => {}
            (LinkState::NotInstalled, _) => return Ok(Change::Done),
            (_, path) => {
                return Err(format!(
                    "{} was not installed by this copy of Coris",
                    path.display()
                ));
            }
        }
        self.changed(std::fs::remove_file(&self.place), UNINSTALL_SCRIPT)
    }

    /// The result of a change, made again with the user's password where
    /// macOS asks for it.
    fn changed(&self, tried: std::io::Result<()>, script: &str) -> Result<Change, String> {
        match tried {
            Ok(()) => Ok(Change::Done),
            Err(e) if self.os == Os::MacOs && e.kind() == std::io::ErrorKind::PermissionDenied => {
                let out = with_password(script, &self.exe)
                    .output()
                    .map_err(|e| e.to_string())?;
                password_result(out.status.success(), &String::from_utf8_lossy(&out.stderr))
            }
            Err(e) => Err(format!("{}: {e}", self.place.display())),
        }
    }
}

/// Follows a broken link to the first path that is not there.
fn last_target(link: &Path) -> PathBuf {
    let mut path = link.to_path_buf();
    // As many links as the system follows.
    for _ in 0..40 {
        let Ok(target) = std::fs::read_link(&path) else {
            break;
        };
        path = match path.parent() {
            Some(dir) => dir.join(target),
            None => target,
        };
    }
    path
}

/// The app `exe` is the program of, as a user knows it; `exe` itself when it
/// is in none.
pub fn copy_of(exe: &Path) -> PathBuf {
    bundle_of(exe)
        .or_else(|| linux_app_of(exe))
        .unwrap_or_else(|| exe.into())
}

fn is_coris(target: &Path) -> bool {
    target.file_name().is_some_and(|name| name == "coris")
        && (bundle_of(target).is_some()
            || linux_app_of(target).is_some()
            || target.parent().is_some_and(|dir| {
                dir.parent().and_then(Path::file_name) == Some("target".as_ref())
                    && (dir.ends_with("debug") || dir.ends_with("release"))
            }))
}

/// Under a temporary name, then renamed: there is no moment without a link.
fn make_link(exe: &Path, place: &Path) -> std::io::Result<()> {
    let dir = place.parent().unwrap_or(Path::new("/"));
    std::fs::create_dir_all(dir)?;
    let new = dir.join(format!(".coris-link-{}", std::process::id()));
    let _ = std::fs::remove_file(&new);
    symlink(exe, &new)?;
    std::fs::rename(&new, place).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn symlink(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// The program's path comes as an argument, quoted by AppleScript, and the
/// place is looked at again with the rights that could overwrite it.
const INSTALL_SCRIPT: &str = r#"on run argv
  do shell script "/bin/mkdir -p /usr/local/bin && { [ ! -e /usr/local/bin/coris ] || [ -L /usr/local/bin/coris ]; } && /bin/ln -sfn " & quoted form of (item 1 of argv) & " /usr/local/bin/coris" with prompt "Coris wants to install the 'coris' command." with administrator privileges
end run"#;
const UNINSTALL_SCRIPT: &str = r#"on run argv
  do shell script "[ -L /usr/local/bin/coris ] && /bin/rm /usr/local/bin/coris" with prompt "Coris wants to remove the 'coris' command." with administrator privileges
end run"#;

fn with_password(script: &str, exe: &Path) -> Command {
    let mut command = Command::new("/usr/bin/osascript");
    command.arg("-e").arg(script).arg(exe);
    command
}

fn password_result(success: bool, stderr: &str) -> Result<Change, String> {
    if success {
        Ok(Change::Done)
    } else if stderr.contains("(-128)") {
        Ok(Change::Cancelled)
    } else {
        Err(stderr.trim().to_owned())
    }
}

/// The line that puts `~/.local/bin` on the `PATH` of `shell`.
pub fn path_line(shell: &Path) -> &'static str {
    if shell.file_name().is_some_and(|name| name == "fish") {
        "fish_add_path -U ~/.local/bin"
    } else {
        "export PATH=\"$HOME/.local/bin:$PATH\""
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A home, a `/usr/local/bin` and some copies of Coris.
    struct World {
        dir: tempfile::TempDir,
        probe: LinkProbe,
    }

    impl World {
        fn new(os: Os) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let home = root.join("home");
            std::fs::create_dir_all(home.join(".local/bin")).unwrap();
            let script_link = home.join(".local/bin/coris");
            let place = match os {
                Os::MacOs => root.join("usr/local/bin/coris"),
                _ => script_link.clone(),
            };
            let app = match os {
                Os::MacOs => "Applications/Coris.app/Contents/MacOS/coris",
                _ => "opt/coris.app/bin/coris",
            };
            let probe = LinkProbe {
                os,
                exe: root.join(app),
                source_build: false,
                script_link,
                script_app: home.join(".local/coris.app"),
                path: vec![place.parent().unwrap().to_path_buf()],
                place,
            };
            let world = Self { dir, probe };
            world.program(app);
            world
        }

        fn root(&self) -> PathBuf {
            self.dir.path().canonicalize().unwrap()
        }

        fn program(&self, at: &str) -> PathBuf {
            let path = self.root().join(at);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
            path
        }

        fn link(&self, at: &Path, target: impl AsRef<Path>) {
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            let _ = std::fs::remove_file(at);
            std::os::unix::fs::symlink(target, at).unwrap();
        }

        fn state(&self) -> LinkState {
            self.probe.state().0
        }

        /// Every path under the world, with what each link points to.
        fn files(&self) -> Vec<(PathBuf, Option<PathBuf>)> {
            fn walk(dir: &Path, into: &mut Vec<(PathBuf, Option<PathBuf>)>) {
                for entry in std::fs::read_dir(dir).unwrap() {
                    let entry = entry.unwrap();
                    let path = entry.path();
                    if entry.file_type().unwrap().is_dir() {
                        walk(&path, into);
                    } else {
                        let target = std::fs::read_link(&path).ok();
                        into.push((path, target));
                    }
                }
            }
            let mut files = Vec::new();
            walk(&self.root(), &mut files);
            files.retain(|(path, _)| *path != self.probe.place);
            files.sort();
            files
        }
    }

    const SYSTEMS: [Os; 2] = [Os::Linux, Os::MacOs];

    #[test]
    fn the_state_by_what_is_there() {
        for os in SYSTEMS {
            let w = World::new(os);
            let place = w.probe.place.clone();
            assert_eq!(w.state(), LinkState::NotInstalled, "{os:?}");

            w.link(&place, &w.probe.exe);
            assert_eq!(w.state(), LinkState::Installed);
            // Through a relative link, and through another link.
            let relative = Path::new("../../..").join(w.probe.exe.strip_prefix(w.root()).unwrap());
            w.link(&place, &relative);
            assert_eq!(w.state(), LinkState::Installed);
            let between = w.root().join("between");
            w.link(&between, &w.probe.exe);
            w.link(&place, &between);
            assert_eq!(w.state(), LinkState::Installed);

            // Apart: `Coris.app` and `coris.app` are one folder on macOS.
            for other in [
                "macos/Coris.app/Contents/MacOS/coris",
                "linux/coris.app/bin/coris",
                "src/target/release/coris",
            ] {
                let path = w.program(other);
                w.link(&place, &path);
                assert_eq!(w.state(), LinkState::OtherCopy(path.clone()));
                std::fs::remove_file(&path).unwrap();
                assert_eq!(w.state(), LinkState::TargetGone(path));
            }

            // Something else: a link to no Coris, there or not, or a file.
            w.link(&place, w.program("usr/bin/coris-tool"));
            assert_eq!(w.state(), LinkState::SomethingElse);
            w.link(&place, "/nowhere/coris");
            assert_eq!(w.state(), LinkState::SomethingElse);
            std::fs::remove_file(&place).unwrap();
            std::fs::write(&place, "").unwrap();
            assert_eq!(w.state(), LinkState::SomethingElse);
            std::fs::remove_file(&place).unwrap();
            std::fs::create_dir(&place).unwrap();
            assert_eq!(w.state(), LinkState::SomethingElse);
        }
    }

    #[test]
    fn the_scripts_link_on_linux_is_known_by_its_app() {
        let mut w = World::new(Os::Linux);
        w.probe.exe = w.program("home/.local/coris.app/bin/coris");
        w.link(&w.probe.place, &w.probe.exe);
        assert_eq!(
            w.probe.state(),
            (LinkState::ByInstaller, w.probe.place.clone())
        );
    }

    #[test]
    fn the_scripts_link_on_macos_has_its_own_place() {
        let mut w = World::new(Os::MacOs);
        let (own, script) = (w.probe.place.clone(), w.probe.script_link.clone());
        w.link(&script, &w.probe.exe);
        assert_eq!(w.probe.state(), (LinkState::ByInstaller, script.clone()));
        // Both: the one a terminal finds first.
        w.link(&own, &w.probe.exe);
        let dirs = [&own, &script].map(|p| p.parent().unwrap().to_path_buf());
        w.probe.path = dirs.to_vec();
        assert_eq!(w.probe.state(), (LinkState::Installed, own.clone()));
        w.probe.path.reverse();
        assert_eq!(w.probe.state(), (LinkState::ByInstaller, script.clone()));
        w.probe.path.clear();
        assert_eq!(w.probe.state(), (LinkState::Installed, own.clone()));
        // The script's link to another copy says nothing about this one.
        std::fs::remove_file(&own).unwrap();
        w.link(&script, w.program("other/Coris.app/Contents/MacOS/coris"));
        assert_eq!(w.state(), LinkState::NotInstalled);
    }

    #[test]
    fn a_package_is_an_installer() {
        for os in SYSTEMS {
            let w = World::new(os);
            std::fs::write(w.probe.exe.with_file_name(PACKAGE_MARKER), "").unwrap();
            assert_eq!(
                w.probe.state(),
                (LinkState::ByInstaller, w.probe.exe.clone())
            );
            assert!(w.probe.uninstall().is_err());
        }
    }

    #[test]
    fn copies_that_cannot_be_installed() {
        let mut w = World::new(Os::MacOs);
        assert_eq!(w.probe.refusal(), None);
        for (exe, refusal) in [
            (
                "/Volumes/Coris/Coris.app/Contents/MacOS/coris",
                Refusal::DiskImage,
            ),
            (
                "/private/var/folders/x/AppTranslocation/1/d/Coris.app/Contents/MacOS/coris",
                Refusal::Translocated,
            ),
        ] {
            w.probe.exe = exe.into();
            assert_eq!(w.probe.refusal(), Some(refusal));
            assert_eq!(w.probe.install(None), Err(refusal.text().into()));
            w.probe.os = Os::Linux;
            assert_eq!(w.probe.refusal(), None);
            w.probe.os = Os::MacOs;
        }
        w.probe.source_build = true;
        assert_eq!(w.probe.refusal(), Some(Refusal::SourceBuild));
        assert!(!w.probe.place.exists());
    }

    /// SC-005: in every state, only the link changes.
    #[test]
    fn install_and_uninstall_touch_the_link_alone() {
        for os in SYSTEMS {
            let w = World::new(os);
            let place = w.probe.place.clone();
            let other = w.program("other/coris.app/bin/coris");
            let tool = w.program("usr/bin/tool");
            let before = w.files();
            let points = || std::fs::read_link(&place).ok();

            // Nothing there, not even its folder.
            std::fs::remove_dir(place.parent().unwrap()).ok();
            assert_eq!(w.probe.install(None), Ok(Change::Done));
            assert_eq!(points().as_ref(), Some(&w.probe.exe));
            assert_eq!(w.probe.install(None), Ok(Change::Done));
            assert_eq!(w.probe.uninstall(), Ok(Change::Done));
            assert_eq!(points(), None);
            assert_eq!(w.probe.uninstall(), Ok(Change::Done));

            // Another copy: only once agreed, and only that one.
            w.link(&place, &other);
            assert!(w.probe.install(None).is_err());
            assert!(w.probe.install(Some(&tool)).is_err());
            assert!(w.probe.uninstall().is_err());
            assert_eq!(points().as_ref(), Some(&other));
            assert_eq!(w.probe.install(Some(&other)), Ok(Change::Done));
            assert_eq!(points().as_ref(), Some(&w.probe.exe));

            // A copy that is gone.
            let gone = w.root().join("gone/coris.app/bin/coris");
            w.link(&place, &gone);
            assert_eq!(w.probe.install(None), Ok(Change::Done));
            assert_eq!(points().as_ref(), Some(&w.probe.exe));

            // Not a Coris command.
            w.link(&place, &tool);
            let error = w.probe.install(Some(&tool)).unwrap_err();
            assert!(error.contains(&place.display().to_string()), "{error}");
            assert!(w.probe.uninstall().is_err());
            assert_eq!(points().as_ref(), Some(&tool));
            std::fs::remove_file(&place).unwrap();
            std::fs::write(&place, "mine").unwrap();
            assert!(w.probe.install(None).is_err());
            assert_eq!(std::fs::read_to_string(&place).unwrap(), "mine");

            assert_eq!(w.files(), before, "{os:?}");
        }
    }

    #[test]
    fn the_password_dialog_gets_the_path_as_an_argument() {
        let exe = Path::new("/Users/o'neil/My Apps/Coris.app/Contents/MacOS/coris");
        let command = with_password(INSTALL_SCRIPT, exe);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(command.get_program(), "/usr/bin/osascript");
        assert_eq!(args[0], "-e");
        assert_eq!(args[2], exe.as_os_str());
        assert!(!args[1].to_string_lossy().contains("neil"));
        assert_eq!(password_result(true, ""), Ok(Change::Done));
        assert_eq!(
            password_result(false, "0:1: execution error: User canceled. (-128)\n"),
            Ok(Change::Cancelled)
        );
        assert_eq!(password_result(false, "ln: no\n"), Err("ln: no".to_owned()));
    }

    #[test]
    fn the_line_for_each_shell() {
        assert!(path_line(Path::new("/usr/bin/fish")).starts_with("fish_add_path"));
        for shell in ["/bin/zsh", "/bin/bash", "/bin/sh"] {
            assert!(path_line(Path::new(shell)).starts_with("export PATH="));
        }
    }
}
