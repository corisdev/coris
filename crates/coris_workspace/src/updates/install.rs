//! How Coris was installed, from the running executable alone (`045` FR-001,
//! research R5; `056` research R7): only a macOS app or a Linux `coris.app`
//! folder (the tarball's layout) in a folder Coris can write to replaces
//! itself; everything else is told.

use std::path::{Component, Path, PathBuf};

/// Why an install only announces a new version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnounceReason {
    /// A `managed-by-package-manager` file beside the executable.
    PackageManaged,
    /// A read-only or translocated location, a binary under `/usr`, a
    /// source build.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// `<bundle>` is the `.app` the process runs from; its folder is writable.
    MacApp {
        bundle: PathBuf,
    },
    /// `<folder>` is the `coris.app` folder whose `bin/coris` runs; its
    /// parent is writable.
    LinuxApp {
        folder: PathBuf,
    },
    Announce(AnnounceReason),
}

/// The operating system, as far as installs differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    MacOs,
    Linux,
    Other,
}

impl Os {
    pub fn current() -> Self {
        match std::env::consts::OS {
            "macos" => Self::MacOs,
            "linux" => Self::Linux,
            _ => Self::Other,
        }
    }
}

/// What [`classify`] looks at.
#[derive(Debug, Clone)]
pub struct InstallProbe {
    /// The running executable, links resolved.
    pub exe: PathBuf,
    pub os: Os,
    /// Built without optimisations (`cfg!(debug_assertions)`).
    pub debug_build: bool,
}

/// The name of the marker a package puts beside the executable.
pub const PACKAGE_MARKER: &str = "managed-by-package-manager";

/// Classifies `probe`. `exists` answers for the marker file and `writable`
/// for the folder a swap would write to; both are parameters so tests need
/// no real files or permissions.
pub fn classify(
    probe: &InstallProbe,
    exists: impl Fn(&Path) -> bool,
    writable: impl Fn(&Path) -> bool,
) -> InstallKind {
    if is_source_build(&probe.exe, probe.debug_build) {
        return InstallKind::Announce(AnnounceReason::Other);
    }
    if let Some(dir) = probe.exe.parent()
        && exists(&dir.join(PACKAGE_MARKER))
    {
        return InstallKind::Announce(AnnounceReason::PackageManaged);
    }
    if probe.os == Os::Linux
        && let Some(folder) = linux_app_of(&probe.exe)
        && folder.parent().is_some_and(&writable)
    {
        return InstallKind::LinuxApp { folder };
    }
    if probe.os == Os::MacOs
        && let Some(bundle) = bundle_of(&probe.exe)
        && bundle.parent().is_some_and(&writable)
    {
        return InstallKind::MacApp { bundle };
    }
    InstallKind::Announce(AnnounceReason::Other)
}

/// A debug build, or an executable in a Cargo `target/debug` or
/// `target/release` folder: it never checks on its own.
pub fn is_source_build(exe: &Path, debug_build: bool) -> bool {
    if debug_build {
        return true;
    }
    let names: Vec<_> = exe
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect();
    names
        .windows(2)
        .any(|pair| pair[0] == "target" && (pair[1] == "debug" || pair[1] == "release"))
}

/// `<X>.app` for an executable at `<X>.app/Contents/MacOS/<name>`.
pub(crate) fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app";
    is_bundle.then(|| bundle.to_path_buf())
}

/// `<X>/coris.app` for an executable at `<X>/coris.app/bin/coris`.
pub(crate) fn linux_app_of(exe: &Path) -> Option<PathBuf> {
    let bin = exe.parent()?;
    let folder = bin.parent()?;
    let is_app = exe.file_name()? == "coris"
        && bin.file_name()? == "bin"
        && folder.file_name()? == "coris.app";
    is_app.then(|| folder.to_path_buf())
}

impl InstallKind {
    /// The probe of the running process: its executable and a write test in the folder a swap would write to.
    pub fn current() -> Self {
        classify(&InstallProbe::current(), Path::exists, can_write)
    }

    pub fn self_updates(&self) -> bool {
        !matches!(self, Self::Announce(_))
    }

    /// The path a swap replaces; it names the install that owns a ready
    /// update.
    pub fn target(&self) -> Option<&Path> {
        match self {
            Self::MacApp { bundle } => Some(bundle),
            Self::LinuxApp { folder } => Some(folder),
            Self::Announce(_) => None,
        }
    }

    /// `mac-app` or `linux-app`, as `ready.json` and `pending.json` write it.
    pub fn name(&self) -> Option<&'static str> {
        match self {
            Self::MacApp { .. } => Some("mac-app"),
            Self::LinuxApp { .. } => Some("linux-app"),
            Self::Announce(_) => None,
        }
    }

    /// The release asset this install updates from (contracts/release-assets.md).
    pub fn asset_name(&self, version: &str) -> Option<String> {
        let arch = std::env::consts::ARCH;
        match self {
            Self::MacApp { .. } => Some(format!("coris-{version}-macos-{arch}.zip")),
            Self::LinuxApp { .. } => Some(format!("coris-{version}-linux-{arch}.tar.gz")),
            Self::Announce(_) => None,
        }
    }
}

impl InstallProbe {
    pub fn current() -> Self {
        let exe = std::env::current_exe().unwrap_or_default();
        Self {
            // Started through `~/.local/bin/coris`, a link (`056` R7).
            exe: std::fs::canonicalize(&exe).unwrap_or(exe),
            os: Os::current(),
            debug_build: cfg!(debug_assertions),
        }
    }
}

/// Creates and removes a small file in `dir`.
fn can_write(dir: &Path) -> bool {
    let probe = dir.join(format!(".coris-write-test-{}", std::process::id()));
    let made = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(exe: &str, os: Os) -> InstallProbe {
        InstallProbe {
            exe: PathBuf::from(exe),
            os,
            debug_build: false,
        }
    }

    fn kind(probe: &InstallProbe, marker: bool, writable: bool) -> InstallKind {
        classify(probe, |_| marker, |_| writable)
    }

    #[test]
    fn install_kind_by_path_and_environment() {
        let app = probe("/Applications/Coris.app/Contents/MacOS/coris", Os::MacOs);
        assert_eq!(
            kind(&app, false, true),
            InstallKind::MacApp {
                bundle: PathBuf::from("/Applications/Coris.app")
            }
        );
        // From the disk image, or translocated: not writable.
        let dmg = probe("/Volumes/Coris/Coris.app/Contents/MacOS/coris", Os::MacOs);
        assert_eq!(
            kind(&dmg, false, false),
            InstallKind::Announce(AnnounceReason::Other)
        );
        let linux = probe("/home/u/.local/coris.app/bin/coris", Os::Linux);
        assert_eq!(
            kind(&linux, false, true),
            InstallKind::LinuxApp {
                folder: PathBuf::from("/home/u/.local/coris.app")
            }
        );
        assert_eq!(
            kind(&linux, false, false),
            InstallKind::Announce(AnnounceReason::Other)
        );
        for other in [
            "/usr/bin/coris",
            "/home/u/coris-0.1.0/coris",
            "/home/u/coris/bin/coris",
            "/home/u/coris.app/coris",
        ] {
            assert_eq!(
                kind(&probe(other, Os::Linux), false, true),
                InstallKind::Announce(AnnounceReason::Other),
                "{other}"
            );
        }
        // The marker wins over everything but a source build.
        assert_eq!(
            kind(&app, true, true),
            InstallKind::Announce(AnnounceReason::PackageManaged)
        );
        assert_eq!(
            kind(&linux, true, true),
            InstallKind::Announce(AnnounceReason::PackageManaged)
        );
        // A bundle path on Linux, or a coris.app folder on macOS, is not one.
        let odd = probe("/opt/Coris.app/Contents/MacOS/coris", Os::Linux);
        assert_eq!(
            kind(&odd, false, true),
            InstallKind::Announce(AnnounceReason::Other)
        );
        let odd = probe("/Users/u/.local/coris.app/bin/coris", Os::MacOs);
        assert_eq!(
            kind(&odd, false, true),
            InstallKind::Announce(AnnounceReason::Other)
        );
    }

    #[test]
    fn a_source_build_never_checks_on_its_own() {
        for exe in [
            "/src/coris/target/debug/coris",
            "/src/coris/target/release/coris",
            "/src/coris/target/release/bundle/osx/Coris.app/Contents/MacOS/coris",
        ] {
            assert!(is_source_build(Path::new(exe), false), "{exe}");
            assert_eq!(
                kind(&probe(exe, Os::MacOs), false, true),
                InstallKind::Announce(AnnounceReason::Other)
            );
        }
        for exe in [
            "/opt/target-tools/coris",
            "/opt/target/coris",
            "/usr/bin/coris",
        ] {
            assert!(!is_source_build(Path::new(exe), false), "{exe}");
        }
        assert!(is_source_build(Path::new("/usr/bin/coris"), true));
    }

    #[test]
    fn kinds_name_their_target_and_asset() {
        let app = InstallKind::MacApp {
            bundle: PathBuf::from("/Applications/Coris.app"),
        };
        assert!(app.self_updates());
        assert_eq!(app.target(), Some(Path::new("/Applications/Coris.app")));
        assert_eq!(app.name(), Some("mac-app"));
        let arch = std::env::consts::ARCH;
        assert_eq!(
            app.asset_name("1.1.0").unwrap(),
            format!("coris-1.1.0-macos-{arch}.zip")
        );
        let linux = InstallKind::LinuxApp {
            folder: PathBuf::from("/home/u/.local/coris.app"),
        };
        assert!(linux.self_updates());
        assert_eq!(linux.target(), Some(Path::new("/home/u/.local/coris.app")));
        assert_eq!(linux.name(), Some("linux-app"));
        assert_eq!(
            linux.asset_name("1.1.0").unwrap(),
            format!("coris-1.1.0-linux-{arch}.tar.gz")
        );
        let told = InstallKind::Announce(AnnounceReason::Other);
        assert!(!told.self_updates());
        assert_eq!(
            (told.target(), told.name(), told.asset_name("1.1.0")),
            (None, None, None)
        );
    }

    #[test]
    fn the_write_probe_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(can_write(dir.path()));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(!can_write(&dir.path().join("missing")));
    }
}
