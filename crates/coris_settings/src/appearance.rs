//! The `appearance` section (`016`): the colour theme and how code is
//! coloured. User only.

use serde::{Deserialize, Serialize};

/// `appearance`, as the One Dark Pro extension of VS Code has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme: ColorTheme,
    /// Code in the brighter red, green, purple and cyan (`oneDarkPro.vivid`).
    pub vivid: bool,
    /// Functions and headings in bold (`oneDarkPro.bold`).
    pub bold: bool,
    /// Comments and parameters in italic (`oneDarkPro.italic`).
    pub italic: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: ColorTheme::default(),
            vivid: true,
            bold: true,
            italic: true,
        }
    }
}

/// A palette of the One Dark Pro extension, written by the name VS Code
/// shows. A name that is not one of them is the default theme, so it does
/// not cost the user the rest of the file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "&'static str")]
pub enum ColorTheme {
    OneDarkPro,
    OneDarkProFlat,
    OneDarkProDarker,
    #[default]
    OneDarkProMix,
    OneDarkProNightFlat,
    Ayu,
    DarkModern,
    Gnome,
    JustBlack,
    Nord,
    Ocean,
    Panda,
    Retro,
    Shadow,
    Solarized,
    SolarizedFlat,
    Tokyo,
    VsCode,
}

impl ColorTheme {
    /// Every theme, in the order a list shows them.
    pub const ALL: [Self; 18] = [
        Self::OneDarkPro,
        Self::OneDarkProFlat,
        Self::OneDarkProDarker,
        Self::OneDarkProMix,
        Self::OneDarkProNightFlat,
        Self::Ayu,
        Self::DarkModern,
        Self::Gnome,
        Self::JustBlack,
        Self::Nord,
        Self::Ocean,
        Self::Panda,
        Self::Retro,
        Self::Shadow,
        Self::Solarized,
        Self::SolarizedFlat,
        Self::Tokyo,
        Self::VsCode,
    ];

    /// The name shown to the user and written in the settings file.
    pub const fn name(self) -> &'static str {
        match self {
            Self::OneDarkPro => "One Dark Pro",
            Self::OneDarkProFlat => "One Dark Pro Flat",
            Self::OneDarkProDarker => "One Dark Pro Darker",
            Self::OneDarkProMix => "One Dark Pro Mix",
            Self::OneDarkProNightFlat => "One Dark Pro Night Flat",
            Self::Ayu => "Ayu",
            Self::DarkModern => "Dark Modern",
            Self::Gnome => "Gnome",
            Self::JustBlack => "Just Black",
            Self::Nord => "Nord",
            Self::Ocean => "Ocean",
            Self::Panda => "Panda",
            Self::Retro => "Retro",
            Self::Shadow => "Shadow",
            Self::Solarized => "Solarized",
            Self::SolarizedFlat => "Solarized Flat",
            Self::Tokyo => "Tokyo",
            Self::VsCode => "VS Code",
        }
    }
}

impl From<String> for ColorTheme {
    fn from(name: String) -> Self {
        Self::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(name.trim()))
            .unwrap_or_default()
    }
}

impl From<ColorTheme> for &'static str {
    fn from(theme: ColorTheme) -> Self {
        theme.name()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scope, SettingsError, SettingsStore};

    #[test]
    fn every_theme_is_written_and_read_by_its_name() {
        for theme in ColorTheme::ALL {
            let written = serde_json::to_value(theme).unwrap();
            assert_eq!(written, theme.name());
            assert_eq!(
                serde_json::from_value::<ColorTheme>(written).unwrap(),
                theme
            );
        }
        let typed: ColorTheme = serde_json::from_str("\"one dark pro flat\"").unwrap();
        assert_eq!(typed, ColorTheme::OneDarkProFlat);
    }

    #[test]
    fn an_unknown_name_is_the_default_and_keeps_the_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(
            &file,
            r#"{ "appearance": { "theme": "Monokai", "bold": false }, "editor": { "font_size": 20 } }"#,
        )
        .unwrap();
        let settings = SettingsStore::new(file).resolve(None);
        assert_eq!(settings.appearance.theme, ColorTheme::OneDarkProMix);
        assert!(!settings.appearance.bold);
        assert!(settings.appearance.vivid && settings.appearance.italic);
        assert_eq!(settings.editor.font_size.px(), 20);
    }

    #[test]
    fn a_folder_cannot_choose_the_theme() {
        let dir = tempfile::tempdir().unwrap();
        let api = dir.path().join("api");
        std::fs::create_dir_all(api.join(".coris")).unwrap();
        std::fs::write(
            api.join(".coris/settings.json"),
            r#"{ "appearance": { "theme": "Nord" } }"#,
        )
        .unwrap();
        let mut store = SettingsStore::new(dir.path().join("settings.json"));
        store.add_project(&api);
        assert_eq!(
            store.resolve(Some(&api)).appearance,
            AppearanceSettings::default()
        );
        assert!(matches!(
            store.write(Scope::Project(&api), "appearance.theme", "Nord".into()),
            Err(SettingsError::UserOnly { .. })
        ));
        store
            .write(
                Scope::User,
                "appearance.theme",
                ColorTheme::Nord.name().into(),
            )
            .unwrap();
        assert_eq!(store.resolve(Some(&api)).appearance.theme, ColorTheme::Nord);
    }
}
