//! How Coris was installed, from the running executable and the environment
//! alone (`045` FR-001, research R5): only a macOS app or an AppImage in a
//! folder Coris can write to replaces itself; everything else is told.

use std::path::{Component, Path, PathBuf};

/// Why an install only announces a new version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnounceReason {
    /// A `managed-by-package-manager` file beside the executable.
    PackageManaged,
    /// A Linux executable under `/usr` (a `.deb` or `.rpm`).
    SystemPackage,
    /// A tarball folder, a read-only or translocated location, a source build.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// `<bundle>` is the `.app` the process runs from; its folder is writable.
    MacApp {
        bundle: PathBuf,
    },
    /// `<path>` is the file named by `APPIMAGE`; its folder is writable.
    AppImage {
        path: PathBuf,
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
    /// The running executable.
    pub exe: PathBuf,
    /// `APPIMAGE`, when set to an existing file.
    pub appimage: Option<PathBuf>,
    pub os: Os,
    /// Built without optimisations (`cfg!(debug_assertions)`).
    pub debug_build: bool,
}

/// The name of the marker a package puts beside the executable.
pub const PACKAGE_MARKER: &str = "managed-by-package-manager";

/// The Coris repository sources a package adds (`054` contracts).
const APT_SOURCE: &str = "/etc/apt/sources.list.d/coris.sources";
const DNF_SOURCE: &str = "/etc/yum.repos.d/coris.repo";

/// How a system package install gets a new version: the package manager,
/// from the Coris repository (`054` research R9). Coris only names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateCommand {
    Apt,
    Dnf,
}

impl UpdateCommand {
    /// The command, as the Updates hint shows it.
    pub fn text(self) -> &'static str {
        match self {
            Self::Apt => "sudo apt upgrade",
            Self::Dnf => "sudo dnf upgrade",
        }
    }

    /// The command for `kind`: only a system package whose system has the
    /// Coris source; apt's first. `exists` answers for the source files.
    pub fn of(kind: &InstallKind, exists: impl Fn(&Path) -> bool) -> Option<Self> {
        if *kind != InstallKind::Announce(AnnounceReason::SystemPackage) {
            return None;
        }
        if exists(Path::new(APT_SOURCE)) {
            Some(Self::Apt)
        } else if exists(Path::new(DNF_SOURCE)) {
            Some(Self::Dnf)
        } else {
            None
        }
    }

    /// [`Self::of`] on this system.
    pub fn current(kind: &InstallKind) -> Option<Self> {
        Self::of(kind, Path::exists)
    }
}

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
        && let Some(path) = &probe.appimage
        && path.parent().is_some_and(&writable)
    {
        return InstallKind::AppImage { path: path.clone() };
    }
    if probe.os == Os::MacOs
        && let Some(bundle) = bundle_of(&probe.exe)
        && bundle.parent().is_some_and(&writable)
    {
        return InstallKind::MacApp { bundle };
    }
    if probe.os == Os::Linux && probe.exe.starts_with("/usr") {
        return InstallKind::Announce(AnnounceReason::SystemPackage);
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
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app";
    is_bundle.then(|| bundle.to_path_buf())
}

impl InstallKind {
    /// The probe of the running process: its executable, `APPIMAGE`, and a
    /// write test in the folder a swap would write to.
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
            Self::AppImage { path } => Some(path),
            Self::Announce(_) => None,
        }
    }

    /// `mac-app` or `appimage`, as `ready.json` and `pending.json` write it.
    pub fn name(&self) -> Option<&'static str> {
        match self {
            Self::MacApp { .. } => Some("mac-app"),
            Self::AppImage { .. } => Some("appimage"),
            Self::Announce(_) => None,
        }
    }

    /// The release asset this install updates from (contracts/release-assets.md).
    pub fn asset_name(&self, version: &str) -> Option<String> {
        let arch = std::env::consts::ARCH;
        match self {
            Self::MacApp { .. } => Some(format!("coris-{version}-macos-{arch}.zip")),
            Self::AppImage { .. } => Some(format!("coris-{version}-linux-{arch}.AppImage")),
            Self::Announce(_) => None,
        }
    }
}

impl InstallProbe {
    pub fn current() -> Self {
        Self {
            exe: std::env::current_exe().unwrap_or_default(),
            appimage: std::env::var_os("APPIMAGE")
                .map(PathBuf::from)
                .filter(|path| path.is_file()),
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

    fn probe(exe: &str, appimage: Option<&str>, os: Os) -> InstallProbe {
        InstallProbe {
            exe: PathBuf::from(exe),
            appimage: appimage.map(PathBuf::from),
            os,
            debug_build: false,
        }
    }

    fn kind(probe: &InstallProbe, marker: bool, writable: bool) -> InstallKind {
        classify(probe, |_| marker, |_| writable)
    }

    #[test]
    fn install_kind_by_path_and_environment() {
        let app = probe(
            "/Applications/Coris.app/Contents/MacOS/coris",
            None,
            Os::MacOs,
        );
        assert_eq!(
            kind(&app, false, true),
            InstallKind::MacApp {
                bundle: PathBuf::from("/Applications/Coris.app")
            }
        );
        // From the disk image, or translocated: not writable.
        let dmg = probe(
            "/Volumes/Coris/Coris.app/Contents/MacOS/coris",
            None,
            Os::MacOs,
        );
        assert_eq!(
            kind(&dmg, false, false),
            InstallKind::Announce(AnnounceReason::Other)
        );
        let image = probe(
            "/tmp/.mount_corisAb/usr/bin/coris",
            Some("/home/u/Applications/Coris.AppImage"),
            Os::Linux,
        );
        assert_eq!(
            kind(&image, false, true),
            InstallKind::AppImage {
                path: PathBuf::from("/home/u/Applications/Coris.AppImage")
            }
        );
        assert_eq!(
            kind(&image, false, false),
            InstallKind::Announce(AnnounceReason::Other)
        );
        let deb = probe("/usr/bin/coris", None, Os::Linux);
        assert_eq!(
            kind(&deb, false, true),
            InstallKind::Announce(AnnounceReason::SystemPackage)
        );
        let tarball = probe("/home/u/coris-0.1.0/coris", None, Os::Linux);
        assert_eq!(
            kind(&tarball, false, true),
            InstallKind::Announce(AnnounceReason::Other)
        );
        // The marker wins over everything but a source build.
        assert_eq!(
            kind(&app, true, true),
            InstallKind::Announce(AnnounceReason::PackageManaged)
        );
        assert_eq!(
            kind(&image, true, true),
            InstallKind::Announce(AnnounceReason::PackageManaged)
        );
        // A bundle-like path on Linux, or APPIMAGE on macOS, is not one.
        let odd = probe(
            "/opt/Coris.app/Contents/MacOS/coris",
            Some("/x.AppImage"),
            Os::Linux,
        );
        assert_eq!(
            kind(&odd, false, true),
            InstallKind::AppImage {
                path: PathBuf::from("/x.AppImage")
            }
        );
        let odd = probe("/opt/coris/coris", Some("/x.AppImage"), Os::MacOs);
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
                kind(&probe(exe, None, Os::MacOs), false, true),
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
        let image = InstallKind::AppImage {
            path: PathBuf::from("/a/Coris.AppImage"),
        };
        assert_eq!(
            image.asset_name("1.1.0").unwrap(),
            format!("coris-1.1.0-linux-{arch}.AppImage")
        );
        let told = InstallKind::Announce(AnnounceReason::Other);
        assert!(!told.self_updates());
        assert_eq!(
            (told.target(), told.name(), told.asset_name("1.1.0")),
            (None, None, None)
        );
    }

    #[test]
    fn a_system_package_names_the_command_of_its_source() {
        let package = InstallKind::Announce(AnnounceReason::SystemPackage);
        let with = |paths: &'static [&'static str]| {
            move |p: &Path| paths.iter().any(|q| p == Path::new(q))
        };
        let apt = with(&[APT_SOURCE]);
        let dnf = with(&[DNF_SOURCE]);
        let both = with(&[APT_SOURCE, DNF_SOURCE]);
        let none = with(&[]);
        assert_eq!(UpdateCommand::of(&package, none), None);
        assert_eq!(UpdateCommand::of(&package, apt), Some(UpdateCommand::Apt));
        assert_eq!(UpdateCommand::of(&package, dnf), Some(UpdateCommand::Dnf));
        assert_eq!(UpdateCommand::of(&package, both), Some(UpdateCommand::Apt));
        for other in [
            InstallKind::Announce(AnnounceReason::PackageManaged),
            InstallKind::Announce(AnnounceReason::Other),
            InstallKind::AppImage {
                path: PathBuf::from("/a/Coris.AppImage"),
            },
            InstallKind::MacApp {
                bundle: PathBuf::from("/Applications/Coris.app"),
            },
        ] {
            assert_eq!(UpdateCommand::of(&other, both), None, "{other:?}");
        }
        assert_eq!(UpdateCommand::Apt.text(), "sudo apt upgrade");
        assert_eq!(UpdateCommand::Dnf.text(), "sudo dnf upgrade");
    }

    #[test]
    fn the_write_probe_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(can_write(dir.path()));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(!can_write(&dir.path().join("missing")));
    }
}
