//! The Linux launcher entry of an app updated in place: the swap replaces
//! only `coris.app`, so the entry `install.sh` wrote up to 0.1.0-alpha.23
//! still has the old app id and the path of an icon that is gone.

use std::path::Path;
use std::process::{Command, Stdio};

const OLD_ID: &str = "dev.coris.Coris";
const NEW_ID: &str = "dev.shoal.Coris";

/// Moves the entry with the old app id in `home` to the new one. Only an
/// entry whose icon is a full path that exists under the new id is touched.
pub fn rename_launcher(home: &Path) -> std::io::Result<()> {
    let apps = home.join(".local/share/applications");
    let old = apps.join(format!("{OLD_ID}.desktop"));
    let Ok(text) = std::fs::read_to_string(&old) else {
        return Ok(());
    };
    let text = text.replace(OLD_ID, NEW_ID);
    let icon = text.lines().find_map(|line| line.strip_prefix("Icon="));
    if !icon.is_some_and(|icon| Path::new(icon).is_absolute() && Path::new(icon).is_file()) {
        return Ok(());
    }
    let new = apps.join(format!("{NEW_ID}.desktop"));
    if !new.exists() {
        let part = apps.join(format!("{NEW_ID}.desktop.tmp"));
        std::fs::write(&part, text)?;
        std::fs::rename(&part, &new)?;
    }
    std::fs::remove_file(&old)?;
    // As install.sh does; not every desktop has it.
    let _ = Command::new("update-desktop-database")
        .arg("-q")
        .arg(&apps)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A home with the old entry, and the icon of the app under `icon_id`.
    fn home(icon_id: &str) -> (tempfile::TempDir, PathBuf, String) {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join(".local/share/applications");
        std::fs::create_dir_all(&apps).unwrap();
        let app = dir.path().join(".local/coris.app");
        let icons = app.join("share/icons/hicolor/scalable/apps");
        std::fs::create_dir_all(&icons).unwrap();
        std::fs::write(icons.join(format!("{icon_id}.svg")), "<svg/>").unwrap();
        let entry = format!(
            "[Desktop Entry]\nExec=\"{}/bin/coris\" %F\nIcon={}/{OLD_ID}.svg\nStartupWMClass={OLD_ID}\n",
            app.display(),
            icons.display(),
        );
        std::fs::write(apps.join("dev.coris.Coris.desktop"), &entry).unwrap();
        (dir, apps, entry)
    }

    #[test]
    fn the_old_entry_moves_to_the_new_id() {
        let (dir, apps, entry) = home(NEW_ID);
        rename_launcher(dir.path()).unwrap();
        let new = std::fs::read_to_string(apps.join("dev.shoal.Coris.desktop")).unwrap();
        assert_eq!(new, entry.replace(OLD_ID, NEW_ID));
        assert!(!apps.join("dev.coris.Coris.desktop").exists());
        // Nothing left to do.
        rename_launcher(dir.path()).unwrap();
    }

    #[test]
    fn an_entry_already_there_is_kept() {
        let (dir, apps, _) = home(NEW_ID);
        std::fs::write(apps.join("dev.shoal.Coris.desktop"), "mine").unwrap();
        rename_launcher(dir.path()).unwrap();
        let new = std::fs::read_to_string(apps.join("dev.shoal.Coris.desktop")).unwrap();
        assert_eq!(new, "mine");
        assert!(!apps.join("dev.coris.Coris.desktop").exists());
    }

    #[test]
    fn an_entry_without_a_new_icon_is_left_alone() {
        let (dir, apps, entry) = home(OLD_ID);
        rename_launcher(dir.path()).unwrap();
        let old = std::fs::read_to_string(apps.join("dev.coris.Coris.desktop")).unwrap();
        assert_eq!(old, entry);
        assert!(!apps.join("dev.shoal.Coris.desktop").exists());
    }
}
