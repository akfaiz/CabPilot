//! Finding the game and keeping the telemetry plugin in its `plugins` folder
//! current.
//!
//! The plugin ships beside the desktop app. Nothing is written to the game
//! folder unless the administrator asks: the state is only read. An install
//! copies to a temporary name, checks the copy, sets the old file aside as
//! `.bak`, renames the new one into place and checks again. Only when that
//! check passes is the `.bak` deleted, so a successful install leaves nothing
//! behind and a failed one puts the old plugin back. The game holds its loaded
//! plugin open, so replacing it while the game runs fails and nothing changes.
//! A removal deletes only files of the plugin's own name.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use scs_vfs::Game;
use sha2::{Digest, Sha256};

use crate::problem::{PluginProblem, PluginStep};

/// The plugin's file name in the game's `plugins` folder and beside the app.
pub const PLUGIN_FILE: &str = "cabpilot_telemetry.dll";

/// The most a plugin file may be, so a wrong file is never read whole.
const MAX_PLUGIN_BYTES: u64 = 16 * 1024 * 1024;

/// Whether the game has the plugin this app ships.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PluginState {
    /// Not looked at yet.
    #[default]
    Unknown,
    /// No folder was chosen, and the installation could not be found in Steam.
    GameNotFound,
    /// The folder chosen in Settings does not hold the game (it may have moved).
    /// Steam is not searched instead.
    ChosenFolderInvalid,
    /// The plugin file that ships beside the app is missing.
    BundleMissing,
    /// The game's `plugins` folder has no CabPilot plugin.
    NotInstalled,
    /// An older or different plugin is installed.
    Outdated,
    /// The installed plugin is the one that ships with this app.
    Current,
}

/// The plugin's state in each game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plugins {
    pub ets2: PluginState,
    pub ats: PluginState,
}

impl Plugins {
    pub fn get(self, game: Game) -> PluginState {
        match game {
            Game::Ets2 => self.ets2,
            Game::Ats => self.ats,
        }
    }
}

/// What the last look at the disk found.
#[derive(Clone, Debug, Default)]
struct Seen {
    state: PluginState,
    installation: Option<PathBuf>,
}

/// Looks at, installs and removes the plugin for one game's installation. The same
/// plugin file serves both games.
#[derive(Debug)]
pub struct PluginInstaller {
    game: Game,
    game_dir: Option<PathBuf>,
    bundled: PathBuf,
    steam_roots: Vec<PathBuf>,
    seen: Mutex<Seen>,
    /// Held across a look and its storing, so an older look never replaces a newer one.
    looking: Mutex<()>,
}

impl PluginInstaller {
    /// With no explicit installation, find it in the Steam libraries.
    pub fn new(game: Game, game_dir: Option<PathBuf>, bundled: PathBuf) -> Self {
        Self {
            game,
            game_dir,
            bundled,
            steam_roots: crate::paths::default_steam_roots(),
            seen: Mutex::default(),
            looking: Mutex::default(),
        }
    }

    pub fn game(&self) -> Game {
        self.game
    }

    /// Where the plugin that ships with the app is: beside the running program.
    pub fn bundled_beside_current_exe() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join(PLUGIN_FILE)))
            .unwrap_or_else(|| PathBuf::from(PLUGIN_FILE))
    }

    /// Replace the Steam folders searched, for tests.
    #[must_use]
    pub fn with_steam_roots(mut self, roots: Vec<PathBuf>) -> Self {
        self.steam_roots = roots;
        self
    }

    /// The state as of the last look, without touching the disk. [`PluginState::Unknown`] before the first.
    pub fn state(&self) -> PluginState {
        self.seen().state
    }

    /// Where the game is, as of the last look. `None` if it was not found.
    pub fn installation(&self) -> Option<PathBuf> {
        self.seen().installation.clone()
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Look at the disk now, on this thread.
    pub fn refresh(&self) {
        let _one_at_a_time = self
            .looking
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let seen = self.look();
        *self.seen() = seen;
    }

    fn game_dir(&self) -> Option<PathBuf> {
        crate::paths::find_game_dir(self.game, self.game_dir.as_deref(), &self.steam_roots)
    }

    fn look(&self) -> Seen {
        let installation = self.game_dir();
        Seen {
            state: self.look_in(installation.as_deref()),
            installation,
        }
    }

    fn look_in(&self, installation: Option<&Path>) -> PluginState {
        let Some(bundled) = digest(&self.bundled) else {
            return PluginState::BundleMissing;
        };
        let Some(game) = installation else {
            return if self.game_dir.is_some() {
                PluginState::ChosenFolderInvalid
            } else {
                PluginState::GameNotFound
            };
        };
        let installed = plugins_dir(game).join(PLUGIN_FILE);
        if !installed.exists() {
            return PluginState::NotInstalled;
        }
        match digest(&installed) {
            Some(found) if found == bundled => PluginState::Current,
            _ => PluginState::Outdated,
        }
    }

    /// Install or update. `game_running` refuses early; a locked file refuses
    /// too, whatever the caller knew.
    pub fn install(&self, game_running: bool) -> Result<(), PluginProblem> {
        let result = self.install_inner(game_running);
        self.refresh();
        result
    }

    fn install_inner(&self, game_running: bool) -> Result<(), PluginProblem> {
        let Some(bundled) = digest(&self.bundled) else {
            return Err(PluginProblem::BundleMissing);
        };
        let Some(game) = self.game_dir() else {
            return Err(PluginProblem::GameNotFound(self.game));
        };
        if game_running {
            return Err(PluginProblem::GameRunning(self.game));
        }
        let dir = plugins_dir(&game);
        let target = dir.join(PLUGIN_FILE);
        let [staged, backup] = leftovers(&dir);
        let denied = |error: io::Error, step: PluginStep| problem(&error, step, &dir);

        fs::create_dir_all(&dir).map_err(|e| denied(e, PluginStep::CreateFolder))?;
        fs::copy(&self.bundled, &staged).map_err(|e| denied(e, PluginStep::Write))?;
        if digest(&staged) != Some(bundled) {
            let _ = fs::remove_file(&staged);
            return Err(PluginProblem::CopyMismatch);
        }
        let had_old = target.exists();
        if had_old {
            let _ = fs::remove_file(&backup);
            if let Err(error) = fs::rename(&target, &backup) {
                let _ = fs::remove_file(&staged);
                return Err(denied(error, PluginStep::ReplaceOld));
            }
        }
        if let Err(error) = fs::rename(&staged, &target) {
            // Put the old plugin back; the new one was never in place.
            if had_old {
                let _ = fs::rename(&backup, &target);
            }
            let _ = fs::remove_file(&staged);
            return Err(denied(error, PluginStep::PutInPlace));
        }
        if digest(&target) != Some(bundled) {
            // Not what was meant to be installed: put the old plugin back.
            let _ = fs::remove_file(&target);
            if had_old {
                let _ = fs::rename(&backup, &target);
            }
            return Err(PluginProblem::InstalledMismatch);
        }
        // Success: nothing is left in the game's folder but the plugin.
        let _ = fs::remove_file(&backup);
        Ok(())
    }

    /// Take the plugin out of the game. Fine when it is not there. The copy that
    /// ships with the app is not needed, and the `plugins` folder stays, as it
    /// may hold plugins of others. Refuses like [`Self::install`].
    pub fn remove(&self, game_running: bool) -> Result<(), PluginProblem> {
        let result = self.remove_inner(game_running);
        self.refresh();
        result
    }

    fn remove_inner(&self, game_running: bool) -> Result<(), PluginProblem> {
        let Some(game) = self.game_dir() else {
            return Err(PluginProblem::GameNotFound(self.game));
        };
        if game_running {
            return Err(PluginProblem::GameRunning(self.game));
        }
        let dir = plugins_dir(&game);
        match fs::remove_file(dir.join(PLUGIN_FILE)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(problem(&error, PluginStep::Remove, &dir));
            }
            _ => {}
        }
        // What an interrupted install left; the game loads neither.
        for file in leftovers(&dir) {
            let _ = fs::remove_file(file);
        }
        Ok(())
    }
}

/// The staged copy and the backup an install works with.
fn leftovers(dir: &Path) -> [PathBuf; 2] {
    ["new", "bak"].map(|end| dir.join(format!("{PLUGIN_FILE}.{end}")))
}

fn problem(error: &io::Error, step: PluginStep, dir: &Path) -> PluginProblem {
    let dir = dir.to_path_buf();
    // 32 is a sharing violation: another program holds the file.
    if matches!(error.kind(), io::ErrorKind::PermissionDenied) || error.raw_os_error() == Some(32) {
        PluginProblem::Denied { step, dir }
    } else {
        PluginProblem::Failed {
            step,
            dir,
            detail: error.to_string(),
        }
    }
}

fn plugins_dir(game: &Path) -> PathBuf {
    game.join("bin").join("win_x64").join("plugins")
}

/// SHA-256 of a regular file of a sane size; `None` if it cannot be read.
fn digest(path: &Path) -> Option<[u8; 32]> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_PLUGIN_BYTES {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buffer).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Some(hasher.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        root: PathBuf,
        game: PathBuf,
        bundled: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "cabpilot-plugin-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&root);
            let game = root.join("steamapps/common/Euro Truck Simulator 2");
            fs::create_dir_all(game.join("bin/win_x64")).unwrap();
            fs::write(game.join("base.scs"), b"x").unwrap();
            fs::write(game.join("bin/win_x64/eurotrucks2.exe"), b"x").unwrap();
            let bundled = root.join("app").join(PLUGIN_FILE);
            fs::create_dir_all(bundled.parent().unwrap()).unwrap();
            fs::write(&bundled, b"new plugin").unwrap();
            Self {
                root,
                game,
                bundled,
            }
        }

        fn installer(&self) -> PluginInstaller {
            PluginInstaller::new(Game::Ets2, Some(self.game.clone()), self.bundled.clone())
                .with_steam_roots(Vec::new())
        }

        fn installed(&self) -> PathBuf {
            plugins_dir(&self.game).join(PLUGIN_FILE)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn a_look_says_which_installation_folder_is_in_use() {
        let f = Fixture::new("folder");
        let installer = f.installer();
        assert_eq!(installer.installation(), None, "not looked yet");
        installer.refresh();
        assert_eq!(installer.installation(), Some(f.game.clone()));
        fs::remove_dir_all(&f.game).unwrap();
        installer.refresh();
        assert_eq!(installer.installation(), None);
    }

    #[test]
    fn the_state_follows_what_is_in_the_plugins_folder() {
        let f = Fixture::new("states");
        assert_eq!(f.installer().look().state, PluginState::NotInstalled);
        fs::create_dir_all(plugins_dir(&f.game)).unwrap();
        fs::write(f.installed(), b"old plugin").unwrap();
        assert_eq!(f.installer().look().state, PluginState::Outdated);
        fs::write(f.installed(), b"new plugin").unwrap();
        assert_eq!(f.installer().look().state, PluginState::Current);
        fs::remove_file(&f.bundled).unwrap();
        assert_eq!(f.installer().look().state, PluginState::BundleMissing);
    }

    #[test]
    fn the_state_changes_only_when_the_disk_is_looked_at() {
        let f = Fixture::new("seen");
        let installer = f.installer();
        assert_eq!(installer.state(), PluginState::Unknown);
        installer.refresh();
        fs::create_dir_all(plugins_dir(&f.game)).unwrap();
        fs::write(f.installed(), b"new plugin").unwrap();
        assert_eq!(installer.state(), PluginState::NotInstalled);
        installer.refresh();
        assert_eq!(installer.state(), PluginState::Current);
    }

    #[test]
    fn an_install_is_checked_and_leaves_no_backup_behind() {
        let f = Fixture::new("install");
        let installer = f.installer();
        // A backup left by an install that was cut off is cleaned up too.
        fs::create_dir_all(plugins_dir(&f.game)).unwrap();
        fs::write(
            plugins_dir(&f.game).join(format!("{PLUGIN_FILE}.bak")),
            b"stale",
        )
        .unwrap();
        installer.install(false).unwrap();
        assert_eq!(fs::read(f.installed()).unwrap(), b"new plugin");
        assert_eq!(
            installer.state(),
            PluginState::Current,
            "an install looks again"
        );

        fs::write(&f.bundled, b"newer plugin").unwrap();
        assert_eq!(f.installer().look().state, PluginState::Outdated);
        installer.install(false).unwrap();
        assert_eq!(fs::read(f.installed()).unwrap(), b"newer plugin");
        let leftovers: Vec<_> = fs::read_dir(plugins_dir(&f.game))
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, [PLUGIN_FILE], "only the plugin is left");
    }

    #[test]
    fn nothing_is_touched_while_the_game_runs_or_the_bundle_is_missing() {
        let f = Fixture::new("refuse");
        fs::create_dir_all(plugins_dir(&f.game)).unwrap();
        fs::write(f.installed(), b"old plugin").unwrap();
        let error = f.installer().install(true).unwrap_err();
        assert_eq!(error, PluginProblem::GameRunning(Game::Ets2));
        assert_eq!(fs::read(f.installed()).unwrap(), b"old plugin");

        fs::remove_file(&f.bundled).unwrap();
        let error = f.installer().install(false).unwrap_err();
        assert_eq!(error, PluginProblem::BundleMissing);
        assert_eq!(fs::read(f.installed()).unwrap(), b"old plugin");
    }

    #[test]
    fn a_removal_takes_only_the_plugins_own_files() {
        let f = Fixture::new("remove");
        let installer = f.installer();
        installer.install(false).unwrap();
        let dir = plugins_dir(&f.game);
        fs::write(dir.join("other_vendor.dll"), b"theirs").unwrap();
        for file in leftovers(&dir) {
            fs::write(file, b"left by an interrupted install").unwrap();
        }

        let error = installer.remove(true).unwrap_err();
        assert_eq!(error, PluginProblem::GameRunning(Game::Ets2));
        assert_eq!(installer.state(), PluginState::Current);

        // An app without its own copy of the plugin can still take it out.
        fs::remove_file(&f.bundled).unwrap();
        installer.remove(false).unwrap();
        let left: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["other_vendor.dll"]);

        fs::write(&f.bundled, b"new plugin").unwrap();
        installer.remove(false).unwrap();
        assert_eq!(
            installer.state(),
            PluginState::NotInstalled,
            "a second removal is fine and looks again"
        );
    }

    #[test]
    fn a_removal_without_the_game_or_its_plugins_folder() {
        let f = Fixture::new("remove-none");
        f.installer().remove(false).unwrap();
        assert!(!plugins_dir(&f.game).exists(), "no folder is made");
        let elsewhere = PluginInstaller::new(Game::Ats, Some(f.game.clone()), f.bundled.clone())
            .with_steam_roots(Vec::new());
        assert_eq!(
            elsewhere.remove(false).unwrap_err(),
            PluginProblem::GameNotFound(Game::Ats)
        );
    }

    #[test]
    fn a_failed_swap_puts_the_old_plugin_back() {
        let f = Fixture::new("rollback");
        fs::create_dir_all(plugins_dir(&f.game)).unwrap();
        fs::write(f.installed(), b"old plugin").unwrap();
        // A directory where the staged file goes cannot be written over.
        fs::create_dir_all(plugins_dir(&f.game).join(format!("{PLUGIN_FILE}.new"))).unwrap();
        assert!(f.installer().install(false).is_err());
        assert_eq!(fs::read(f.installed()).unwrap(), b"old plugin");
    }

    #[test]
    fn the_game_is_found_in_an_extra_steam_library_without_a_log() {
        let f = Fixture::new("find");
        let steam = f.root.join("Steam");
        fs::create_dir_all(steam.join("steamapps")).unwrap();
        let library = f.root.to_string_lossy().replace('\\', "\\\\");
        fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{library}\"\n\t}}\n}}\n"
            ),
        )
        .unwrap();
        let installer = PluginInstaller::new(Game::Ets2, None, f.bundled.clone())
            .with_steam_roots(vec![steam.clone()]);
        assert_eq!(installer.game_dir(), Some(f.game.clone()));
        installer.install(false).unwrap();
        assert_eq!(fs::read(f.installed()).unwrap(), b"new plugin");
        let invalid =
            PluginInstaller::new(Game::Ets2, Some(f.root.join("missing")), f.bundled.clone())
                .with_steam_roots(vec![steam.clone()]);
        assert_eq!(
            invalid.look().state,
            PluginState::ChosenFolderInvalid,
            "an invalid override must not install into a different copy"
        );

        // The other game in the same library is found by its own name and
        // program, and its plugin is its own.
        let ats = f.root.join("steamapps/common/American Truck Simulator");
        let installer =
            PluginInstaller::new(Game::Ats, None, f.bundled.clone()).with_steam_roots(vec![steam]);
        assert_eq!(installer.look().state, PluginState::GameNotFound);
        fs::create_dir_all(ats.join("bin/win_x64")).unwrap();
        fs::write(ats.join("base.scs"), b"x").unwrap();
        fs::write(ats.join("bin/win_x64/amtrucks.exe"), b"x").unwrap();
        assert_eq!(installer.look().state, PluginState::NotInstalled);
        installer.install(false).unwrap();
        assert_eq!(
            fs::read(plugins_dir(&ats).join(PLUGIN_FILE)).unwrap(),
            b"new plugin"
        );
    }

    /// The game keeps a loaded plugin open, so it cannot be renamed.
    #[cfg(windows)]
    #[test]
    fn a_plugin_the_game_holds_open_is_left_alone() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = Fixture::new("locked");
        fs::create_dir_all(plugins_dir(&f.game)).unwrap();
        fs::write(f.installed(), b"old plugin").unwrap();
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(f.installed())
            .unwrap();
        let error = f.installer().install(false).unwrap_err();
        assert!(matches!(error, PluginProblem::Denied { .. }), "{error:?}");
        let error = f.installer().remove(false).unwrap_err();
        assert!(
            matches!(
                error,
                PluginProblem::Denied {
                    step: PluginStep::Remove,
                    ..
                }
            ),
            "{error:?}"
        );
        drop(_held);
        assert_eq!(fs::read(f.installed()).unwrap(), b"old plugin");
        let staged = plugins_dir(&f.game).join(format!("{PLUGIN_FILE}.new"));
        assert!(!staged.exists(), "the staged copy is removed");
    }
}
