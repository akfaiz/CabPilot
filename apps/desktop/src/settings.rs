//! What the administrator chose for this app on this PC: the theme, the language, the folders and what a map is built with.
//!
//! One `key=value` line per setting in `desktop-settings.txt` in the data folder. Lines this version does not
//! understand are ignored and a missing or unreadable file means the defaults, so a settings file can never keep
//! the app from starting.

use std::io;
use std::path::{Path, PathBuf};

use companion_service::{Game, MapPart};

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

/// What closing the main window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CloseAction {
    #[default]
    Ask,
    /// Close the window and keep the service running in the tray.
    Tray,
    Quit,
}

impl CloseAction {
    pub const ALL: [Self; 3] = [Self::Ask, Self::Tray, Self::Quit];

    /// The word kept in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Tray => "tray",
            Self::Quit => "quit",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.key() == key)
    }
}

/// How the preview draws the ground of a map: in one color, in the colors for height, or in those with the slopes
/// shaded too. The choice, its words and its default are those of the tablet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapType {
    Plain,
    Elevation,
    #[default]
    Terrain,
}

impl MapType {
    pub const ALL: [Self; 3] = [Self::Plain, Self::Elevation, Self::Terrain];

    /// The word kept in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Elevation => "elevation",
            Self::Terrain => "terrain",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.key() == key)
    }
}

/// The game folders the running service was started with, in [`GameFolder::ALL`] order. Set by the composition root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningFolders([Option<PathBuf>; 4]);

impl RunningFolders {
    #[must_use]
    pub fn of(settings: &Settings) -> Self {
        Self(GameFolder::ALL.map(|folder| folder.path(settings).clone()))
    }

    /// Whether `settings` has another folder for `game` than the running service, which reads them at start only.
    #[must_use]
    pub fn differ(&self, settings: &Settings, game: Game) -> bool {
        GameFolder::ALL
            .into_iter()
            .any(|folder| folder.game == game && self.folder_differs(settings, folder))
    }

    /// The same of one folder.
    #[must_use]
    pub fn folder_differs(&self, settings: &Settings, folder: GameFolder) -> bool {
        GameFolder::ALL
            .iter()
            .zip(&self.0)
            .any(|(of, running)| *of == folder && folder.path(settings) != running)
    }
}

impl gpui_kit::Global for RunningFolders {}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Settings {
    pub theme: ThemePreference,
    pub language: Language,
    /// ETS2's folders.
    pub game_dir: Option<PathBuf>,
    pub game_user_dir: Option<PathBuf>,
    pub ats_dir: Option<PathBuf>,
    pub ats_user_dir: Option<PathBuf>,
    pub close: CloseAction,
    /// What was left out of the map built last, offered for the next one.
    pub map_left_out: Vec<MapPart>,
    /// How the map preview draws the ground.
    pub map_type: MapType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderKind {
    Installation,
    UserData,
}

/// One folder of one game that the administrator may choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameFolder {
    pub game: Game,
    pub kind: FolderKind,
}

impl GameFolder {
    /// Each game's two folders, the games in [`Game::ALL`] order.
    pub const ALL: [Self; 4] = [
        Self::new(Game::Ets2, FolderKind::Installation),
        Self::new(Game::Ets2, FolderKind::UserData),
        Self::new(Game::Ats, FolderKind::Installation),
        Self::new(Game::Ats, FolderKind::UserData),
    ];

    #[must_use]
    pub const fn new(game: Game, kind: FolderKind) -> Self {
        Self { game, kind }
    }

    pub fn path(self, settings: &Settings) -> &Option<PathBuf> {
        match (self.game, self.kind) {
            (Game::Ets2, FolderKind::Installation) => &settings.game_dir,
            (Game::Ets2, FolderKind::UserData) => &settings.game_user_dir,
            (Game::Ats, FolderKind::Installation) => &settings.ats_dir,
            (Game::Ats, FolderKind::UserData) => &settings.ats_user_dir,
        }
    }

    pub fn set(self, settings: &mut Settings, path: Option<PathBuf>) {
        match (self.game, self.kind) {
            (Game::Ets2, FolderKind::Installation) => settings.game_dir = path,
            (Game::Ets2, FolderKind::UserData) => settings.game_user_dir = path,
            (Game::Ats, FolderKind::Installation) => settings.ats_dir = path,
            (Game::Ats, FolderKind::UserData) => settings.ats_user_dir = path,
        }
    }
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
                "close" => {
                    if let Some(close) = CloseAction::from_key(value.trim()) {
                        settings.close = close;
                    }
                }
                "map_left_out" => {
                    let named: Vec<&str> = value.split(',').map(str::trim).collect();
                    settings.map_left_out = (MapPart::ALL.into_iter())
                        .filter(|part| named.contains(&part.code()))
                        .collect();
                }
                "map_type" => {
                    if let Some(map_type) = MapType::from_key(value.trim()) {
                        settings.map_type = map_type;
                    }
                }
                "language" => settings.language = Language::from_key(value.trim()),
                "game_dir" => settings.game_dir = absolute_path(value),
                "game_user_dir" => settings.game_user_dir = absolute_path(value),
                "ats_dir" => settings.ats_dir = absolute_path(value),
                "ats_user_dir" => settings.ats_user_dir = absolute_path(value),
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
        if self.close != CloseAction::Ask {
            text.push_str(&format!("close={}\n", self.close.key()));
        }
        if !self.map_left_out.is_empty() {
            let parts = MapPart::join(&self.map_left_out);
            text.push_str(&format!("map_left_out={parts}\n"));
        }
        if self.map_type != MapType::default() {
            text.push_str(&format!("map_type={}\n", self.map_type.key()));
        }
        for (key, path) in [
            ("game_dir", &self.game_dir),
            ("game_user_dir", &self.game_user_dir),
            ("ats_dir", &self.ats_dir),
            ("ats_user_dir", &self.ats_user_dir),
        ] {
            if let Some(path) = path {
                text.push_str(&format!("{key}={}\n", path.display()));
            }
        }
        text
    }

    /// Write the settings to `dir`. The file is replaced in one step, so a crash never leaves half a file.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        if GameFolder::ALL
            .into_iter()
            .filter_map(|folder| folder.path(self).as_ref())
            .any(|path| {
                !path.is_absolute() || path.to_str().is_none_or(|path| path.contains(['\r', '\n']))
            })
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unsupported game folder path",
            ));
        }
        std::fs::create_dir_all(dir)?;
        let target = dir.join(FILE_NAME);
        let temporary = dir.join(format!("{FILE_NAME}.tmp"));
        std::fs::write(&temporary, self.render())?;
        std::fs::rename(&temporary, &target)
    }
}

fn absolute_path(value: &str) -> Option<PathBuf> {
    let path = PathBuf::from(value.trim());
    path.is_absolute().then_some(path)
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
    fn a_changed_folder_waits_for_a_restart_in_its_own_game_only() {
        let mut settings = Settings::default();
        let running = RunningFolders::of(&settings);
        assert!(
            !Game::ALL
                .iter()
                .any(|&game| running.differ(&settings, game))
        );
        GameFolder::new(Game::Ets2, FolderKind::UserData)
            .set(&mut settings, Some(PathBuf::from("C:/elsewhere")));
        assert!(running.differ(&settings, Game::Ets2));
        assert!(!running.differ(&settings, Game::Ats));
    }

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
        let parsed = Settings::parse("map_left_out=buildings, roads,shading");
        assert_eq!(parsed.map_left_out, [MapPart::Shading, MapPart::Buildings]);
        let parsed = Settings::parse("map_type=plain\nmap_type=satellite");
        assert_eq!(parsed.map_type, MapType::Plain);
        let parsed = Settings::parse("future=1\ntheme = dark\ntheme=purple\n");
        assert_eq!(parsed.theme, ThemePreference::Dark);
    }

    #[test]
    fn settings_are_saved_to_the_folder_and_read_back() {
        let dir = std::env::temp_dir().join(format!("cabpilot-settings-{}", std::process::id()));
        let mut settings = Settings {
            theme: ThemePreference::Light,
            language: Language::English,
            game_dir: Some(dir.join("Custom ETS2")),
            game_user_dir: Some(dir.join("Game data")),
            ats_dir: Some(dir.join("Custom ATS")),
            ats_user_dir: Some(dir.join("ATS data")),
            close: CloseAction::Tray,
            map_left_out: vec![MapPart::Shading, MapPart::Buildings],
            map_type: MapType::Elevation,
        };
        settings.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir), settings);
        settings.language = Language::Indonesian;
        settings.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir), settings);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
