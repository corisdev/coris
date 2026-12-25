//! The `appearance` section (`016`): the colour theme, how code is coloured,
//! fonts and layout. User only.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::AppearanceSize;

/// `appearance`. The theme and the three switches are those of the One Dark
/// Pro extension of VS Code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme: ColorTheme,
    /// Code in the brighter red, green, purple and cyan (`oneDarkPro.vivid`).
    pub vivid: bool,
    /// Functions and headings in bold (`oneDarkPro.bold`).
    pub bold: bool,
    /// Comments and parameters in italic (`oneDarkPro.italic`).
    pub italic: bool,
    /// Menus, lists and chat text: a family name or
    /// [`FontUse::system_name`]; `None` is the default font. Kept when it is
    /// not installed.
    pub interface_font: Option<String>,
    pub interface_font_size: AppearanceSize,
    /// The editor, terminal, diffs and paths, as `interface_font`.
    pub code_font: Option<String>,
    pub code_font_size: AppearanceSize,
    /// Code draws `->` and `!=` as single glyphs.
    pub ligatures: bool,
    pub density: Density,
    /// The widest the chat's messages and message box get.
    pub chat_width: ChatWidth,
    pub reduce_motion: ReduceMotion,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: ColorTheme::default(),
            vivid: true,
            bold: true,
            italic: true,
            interface_font: None,
            interface_font_size: AppearanceSize::new(13),
            code_font: None,
            code_font_size: AppearanceSize::new(13),
            ligatures: true,
            density: Density::default(),
            chat_width: ChatWidth::default(),
            reduce_motion: ReduceMotion::default(),
        }
    }
}

// The three choices below read any value: one that is not a choice is the
// default, so it does not cost the user the rest of the file.

/// How high rows and tabs are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Value", rename_all = "lowercase")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

impl From<Value> for Density {
    fn from(value: Value) -> Self {
        match value.as_str() {
            Some("compact") => Self::Compact,
            _ => Self::Comfortable,
        }
    }
}

/// The widest the chat column gets: a number of pixels, or `"full"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Value", into = "Value")]
pub enum ChatWidth {
    Narrow,
    Medium,
    #[default]
    Wide,
    Full,
}

impl ChatWidth {
    /// Every choice, in the order a menu lists them.
    pub const ALL: [Self; 4] = [Self::Narrow, Self::Medium, Self::Wide, Self::Full];

    /// Pixels; `None` for the full width.
    pub const fn px(self) -> Option<u16> {
        match self {
            Self::Narrow => Some(640),
            Self::Medium => Some(760),
            Self::Wide => Some(960),
            Self::Full => None,
        }
    }
}

impl From<Value> for ChatWidth {
    fn from(value: Value) -> Self {
        Self::ALL
            .into_iter()
            .find(|width| match width.px() {
                Some(px) => value.as_f64() == Some(f64::from(px)),
                None => value.as_str() == Some("full"),
            })
            .unwrap_or_default()
    }
}

impl From<ChatWidth> for Value {
    fn from(width: ChatWidth) -> Self {
        width.px().map_or_else(|| "full".into(), Value::from)
    }
}

/// Whether what moves on its own stands still.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Value", rename_all = "lowercase")]
pub enum ReduceMotion {
    /// As the operating system says.
    #[default]
    System,
    On,
    Off,
}

impl From<Value> for ReduceMotion {
    fn from(value: Value) -> Self {
        match value.as_str() {
            Some("on") => Self::On,
            Some("off") => Self::Off,
            _ => Self::System,
        }
    }
}

/// What a font is for. Coris ships none, so each use has a default, a few
/// suggested names, and the system's own font, which is always there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontUse {
    Interface,
    Code,
}

/// The font to draw with, and whether the one the settings name is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontInUse {
    /// A family name, or [`FontUse::system_name`].
    pub name: String,
    /// The settings name a font that is not installed.
    pub missing: bool,
}

/// What a font menu says beside a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontNote {
    Default,
    /// Kept in the settings; it cannot be picked.
    NotInstalled,
}

/// A row of a font menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontRow {
    pub name: String,
    pub note: Option<FontNote>,
    pub chosen: bool,
}

impl FontUse {
    pub const fn default_name(self) -> &'static str {
        match self {
            Self::Interface => "Inter",
            Self::Code => "JetBrains Mono",
        }
    }

    /// The name that stands for the system's own font.
    pub const fn system_name(self) -> &'static str {
        match self {
            Self::Interface => "System UI",
            Self::Code => "System monospace",
        }
    }

    const fn suggested(self) -> &'static [&'static str] {
        match self {
            Self::Interface => &[],
            Self::Code => &["Fira Code", "Cascadia Code"],
        }
    }

    fn there(self, name: &str, installed: &[String]) -> bool {
        name == self.system_name() || installed.iter().any(|i| i == name)
    }

    /// `chosen` when it is there, else the default font, else the system's.
    pub fn in_use(self, chosen: Option<&str>, installed: &[String]) -> FontInUse {
        let name = chosen
            .into_iter()
            .chain([self.default_name()])
            .find(|name| self.there(name, installed))
            .unwrap_or(self.system_name());
        FontInUse {
            name: name.to_owned(),
            missing: chosen.is_some_and(|c| !self.there(c, installed)),
        }
    }

    /// The short menu: the default, the suggested names and the system's,
    /// those that are installed, then the chosen font when it is none of them.
    pub fn menu(self, chosen: Option<&str>, installed: &[String]) -> Vec<FontRow> {
        let ticked = chosen.map_or_else(|| self.in_use(None, installed).name, str::to_owned);
        let mut names: Vec<&str> = [self.default_name()]
            .iter()
            .chain(self.suggested())
            .chain(&[self.system_name()])
            .copied()
            .filter(|name| self.there(name, installed))
            .collect();
        if !names.contains(&ticked.as_str()) {
            names.push(&ticked);
        }
        names
            .into_iter()
            .map(|name| self.row(name, &ticked, installed))
            .collect()
    }

    /// The rows of the full list: the families whose name has `query`.
    pub fn search(self, chosen: Option<&str>, families: &[String], query: &str) -> Vec<FontRow> {
        let ticked = chosen.map_or_else(|| self.in_use(None, families).name, str::to_owned);
        let query = query.trim().to_lowercase();
        families
            .iter()
            .filter(|name| name.to_lowercase().contains(&query))
            .map(|name| self.row(name, &ticked, families))
            .collect()
    }

    fn row(self, name: &str, ticked: &str, installed: &[String]) -> FontRow {
        FontRow {
            name: name.to_owned(),
            note: if !self.there(name, installed) {
                Some(FontNote::NotInstalled)
            } else if name == self.default_name() {
                Some(FontNote::Default)
            } else {
                None
            },
            chosen: name == ticked,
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

    fn read(text: &str) -> crate::Settings {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(&file, text).unwrap();
        SettingsStore::new(file).resolve(None)
    }

    #[test]
    fn fonts_and_layout_are_read_and_a_size_is_clamped() {
        let a = read(
            r#"{ "appearance": {
                "interface_font": "Noto Sans", "interface_font_size": 40,
                "code_font": "Berkeley Mono", "code_font_size": 2.6,
                "ligatures": false, "density": "compact",
                "chat_width": 640, "reduce_motion": "on"
            } }"#,
        )
        .appearance;
        assert_eq!(a.interface_font.as_deref(), Some("Noto Sans"));
        assert_eq!(a.code_font.as_deref(), Some("Berkeley Mono"));
        assert_eq!(
            (a.interface_font_size.px(), a.code_font_size.px()),
            (18, 11)
        );
        assert!(!a.ligatures);
        assert_eq!(a.density, Density::Compact);
        assert_eq!(a.chat_width, ChatWidth::Narrow);
        assert_eq!(a.reduce_motion, ReduceMotion::On);
    }

    #[test]
    fn a_choice_that_does_not_exist_is_the_default_and_keeps_the_other_settings() {
        for bad in [
            r#""density": "dense""#,
            r#""density": 3"#,
            r#""chat_width": 880"#,
            r#""chat_width": "wide""#,
            r#""reduce_motion": true"#,
        ] {
            let s = read(&format!(
                r#"{{ "appearance": {{ {bad}, "theme": "Nord" }}, "editor": {{ "font_size": 20 }} }}"#
            ));
            let nord = AppearanceSettings {
                theme: ColorTheme::Nord,
                ..Default::default()
            };
            assert_eq!(s.appearance, nord, "{bad}");
            assert_eq!(s.editor.font_size.px(), 20, "{bad}");
        }
    }

    #[test]
    fn every_choice_is_written_as_it_is_read() {
        for width in ChatWidth::ALL {
            let written = serde_json::to_value(width).unwrap();
            assert_eq!(ChatWidth::from(written), width);
        }
        for density in [Density::Comfortable, Density::Compact] {
            assert_eq!(
                Density::from(serde_json::to_value(density).unwrap()),
                density
            );
        }
        for motion in [ReduceMotion::System, ReduceMotion::On, ReduceMotion::Off] {
            assert_eq!(
                ReduceMotion::from(serde_json::to_value(motion).unwrap()),
                motion
            );
        }
        assert_eq!(serde_json::to_value(ChatWidth::Full).unwrap(), "full");
        assert_eq!(serde_json::to_value(ChatWidth::Medium).unwrap(), 760);
    }

    #[test]
    fn a_folder_and_a_workspace_cannot_set_fonts_or_layout() {
        let dir = tempfile::tempdir().unwrap();
        let api = dir.path().join("api");
        std::fs::create_dir_all(api.join(".coris")).unwrap();
        let set = r#"{ "appearance": { "density": "compact", "code_font_size": 18 } }"#;
        std::fs::write(api.join(".coris/settings.json"), set).unwrap();
        let mut store = SettingsStore::new(dir.path().join("settings.json"));
        store.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            serde_json::from_str(set).unwrap(),
        );
        store.add_project(&api);
        let s = store.resolve(Some(&api));
        assert_eq!(s.appearance, AppearanceSettings::default());
        assert_eq!(s.editor.font_size.px(), 13);
    }

    fn installed(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    /// Rows as `name|note`, the ticked one starred.
    fn shown(rows: &[FontRow]) -> Vec<String> {
        rows.iter()
            .map(|r| {
                let note = match r.note {
                    Some(FontNote::Default) => "|default",
                    Some(FontNote::NotInstalled) => "|missing",
                    None => "",
                };
                format!("{}{}{note}", if r.chosen { "*" } else { "" }, r.name)
            })
            .collect()
    }

    #[test]
    fn the_short_menu_lists_what_is_installed_and_keeps_the_chosen_font() {
        let all = installed(&["Cascadia Code", "Fira Code", "JetBrains Mono", "Menlo"]);
        let code = FontUse::Code;
        assert_eq!(
            shown(&code.menu(None, &all)),
            [
                "*JetBrains Mono|default",
                "Fira Code",
                "Cascadia Code",
                "System monospace"
            ]
        );
        assert_eq!(
            shown(&code.menu(Some("Menlo"), &installed(&["JetBrains Mono", "Menlo"]))),
            ["JetBrains Mono|default", "System monospace", "*Menlo"]
        );
        assert_eq!(
            shown(&code.menu(Some("Berkeley Mono"), &all[1..2])),
            ["Fira Code", "System monospace", "*Berkeley Mono|missing"]
        );
        // The default itself, named in the file and not installed.
        assert_eq!(
            shown(&FontUse::Interface.menu(Some("Inter"), &all)),
            ["System UI", "*Inter|missing"]
        );
    }

    #[test]
    fn with_no_font_chosen_a_missing_default_is_the_systems_and_no_warning() {
        let none = installed(&["Menlo"]);
        for font in [FontUse::Interface, FontUse::Code] {
            let used = font.in_use(None, &none);
            assert_eq!(used.name, font.system_name());
            assert!(!used.missing);
            assert_eq!(
                shown(&font.menu(None, &none)),
                [format!("*{}", font.system_name())]
            );
        }
    }

    #[test]
    fn a_missing_font_falls_back_to_the_default_then_to_the_system() {
        let code = FontUse::Code;
        let used = code.in_use(Some("Berkeley Mono"), &installed(&["JetBrains Mono"]));
        assert_eq!((used.name.as_str(), used.missing), ("JetBrains Mono", true));
        let used = code.in_use(Some("Berkeley Mono"), &[]);
        assert_eq!(
            (used.name.as_str(), used.missing),
            ("System monospace", true)
        );
        let used = code.in_use(Some("System monospace"), &installed(&["JetBrains Mono"]));
        assert_eq!(
            (used.name.as_str(), used.missing),
            ("System monospace", false)
        );
    }

    #[test]
    fn the_list_is_searched_by_any_part_of_a_name() {
        let all = installed(&["Fira Code", "JetBrains Mono", "PT Mono"]);
        let code = FontUse::Code;
        assert_eq!(
            shown(&code.search(None, &all, " MONO ")),
            ["*JetBrains Mono|default", "PT Mono"]
        );
        assert_eq!(code.search(Some("PT Mono"), &all, "").len(), 3);
        assert!(code.search(None, &all, "comic").is_empty());
    }
}
