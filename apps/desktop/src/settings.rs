//! What the administrator chose for this app on this PC: the theme and the language.
//!
//! One `key=value` line per setting in `desktop-settings.txt` in the data folder. Lines this version does not
//! understand are ignored and a missing or unreadable file means the defaults, so a settings file can never keep
//! the app from starting.

use std::io;
use std::path::{Path, PathBuf};

use crate::i18n::Language;

const FILE_NAME: &str = "desktop-settings.txt";

/// Light, dark, or whichever the system is set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreference {
    /// Follow the system, and change with it.
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// The word kept in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.key() == key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Settings {
    pub theme: ThemePreference,
    pub language: Language,
    pub game_log: Option<PathBuf>,
}

impl Settings {
    /// The settings in `dir`, or the defaults.
    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join(FILE_NAME))
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "theme" => {
                    if let Some(theme) = ThemePreference::from_key(value.trim()) {
                        settings.theme = theme;
                    }
                }
                "language" => settings.language = Language::from_key(value.trim()),
                "game_log" => {
                    let path = PathBuf::from(value.trim());
                    settings.game_log = path.is_absolute().then_some(path);
                }
                _ => {}
            }
        }
        settings
    }

    pub fn render(&self) -> String {
        let mut text = format!(
            "theme={}\nlanguage={}\n",
            self.theme.key(),
            self.language.key()
        );
        if let Some(path) = &self.game_log {
            text.push_str(&format!("game_log={}\n", path.display()));
        }
        text
    }

    /// Write the settings to `dir`. The file is replaced in one step, so a crash never leaves half a file.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        if self.game_log.as_ref().is_some_and(|path| {
            !path.is_absolute() || path.to_str().is_none_or(|path| path.contains(['\r', '\n']))
        }) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unsupported game log path",
            ));
        }
        std::fs::create_dir_all(dir)?;
        let target = dir.join(FILE_NAME);
        let temporary = dir.join(format!("{FILE_NAME}.tmp"));
        std::fs::write(&temporary, self.render())?;
        std::fs::rename(&temporary, &target)
    }
}

impl gpui_kit::Global for Settings {}

/// Where changed settings are saved. Set by the composition root; views in tests have none and save nothing.
#[derive(Debug, Clone)]
pub struct SettingsDir(pub PathBuf);

impl gpui_kit::Global for SettingsDir {}

/// The settings in force, from the composition root or the defaults.
pub fn current(cx: &gpui_kit::App) -> Settings {
    cx.try_global::<Settings>().cloned().unwrap_or_default()
}

/// Make `settings` the ones in force and write them to disk if there is a folder for them.
pub fn change(settings: Settings, cx: &mut gpui_kit::App) -> io::Result<()> {
    let saved = store(&settings, cx);
    cx.set_global(settings);
    saved
}

/// Save a change without publishing it to the window until the write succeeds.
pub fn store(settings: &Settings, cx: &gpui_kit::App) -> io::Result<()> {
    match cx.try_global::<SettingsDir>() {
        Some(dir) => settings.save(&dir.0),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_or_unreadable_file_means_the_defaults() {
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("garbage\n=\n"), Settings::default());
        assert_eq!(
            Settings::load(Path::new("Z:\\no\\such\\folder")),
            Settings::default()
        );
    }

    #[test]
    fn settings_survive_a_round_trip_and_unknown_lines_are_ignored() {
        for theme in ThemePreference::ALL {
            let settings = Settings {
                theme,
                language: Language::English,
                ..Settings::default()
            };
            assert_eq!(Settings::parse(&settings.render()), settings);
        }
        let parsed = Settings::parse("future=1\ntheme = dark\ntheme=purple\n");
        assert_eq!(parsed.theme, ThemePreference::Dark);
    }

    #[test]
    fn settings_are_saved_to_the_folder_and_read_back() {
        let dir = std::env::temp_dir().join(format!("cabpilot-settings-{}", std::process::id()));
        let settings = Settings {
            theme: ThemePreference::Light,
            language: Language::English,
            game_log: Some(dir.join("Custom ETS2").join("game.log.txt")),
        };
        settings.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir), settings);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
