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

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::api::CommandError;

/// The plugin's file name in the game's `plugins` folder and beside the app.
pub const PLUGIN_FILE: &str = "cabpilot_telemetry.dll";

/// The most a plugin file may be, so a wrong file is never read whole.
const MAX_PLUGIN_BYTES: u64 = 16 * 1024 * 1024;
const GAME_FOLDER: &str = "Euro Truck Simulator 2";
/// How long a look at the disk is reused.
const TTL: Duration = Duration::from_secs(3);

/// Whether the game has the plugin this app ships.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PluginState {
    /// Not looked at yet, or the game log location is unknown.
    #[default]
    Unknown,
    /// The game folder could not be found: the game has not been started yet,
    /// or it is not in a Steam library.
    GameNotFound,
    /// The plugin file that ships beside the app is missing.
    BundleMissing,
    /// The game's `plugins` folder has no CabPilot plugin.
    NotInstalled,
    /// An older or different plugin is installed.
    Outdated,
    /// The installed plugin is the one that ships with this app.
    Current,
}

/// Looks at, and installs, the plugin for one game log location.
#[derive(Debug)]
pub struct PluginInstaller {
    game_log: Option<PathBuf>,
    bundled: PathBuf,
    steam_roots: Vec<PathBuf>,
    cache: Mutex<Option<(Instant, PluginState)>>,
}

impl PluginInstaller {
    pub fn new(game_log: Option<PathBuf>, bundled: PathBuf) -> Self {
        Self {
            game_log,
            bundled,
            steam_roots: default_steam_roots(),
            cache: Mutex::new(None),
        }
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

    /// The state, reusing a look at the disk for a few seconds.
    pub fn state(&self) -> PluginState {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((at, state)) = *cache
            && at.elapsed() < TTL
        {
            return state;
        }
        let state = self.look();
        *cache = Some((Instant::now(), state));
        state
    }

    fn forget(&self) {
        *self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    fn game_dir(&self) -> Option<PathBuf> {
        let log = self.game_log.as_deref()?;
        find_game_dir(log, &self.steam_roots)
    }

    fn look(&self) -> PluginState {
        if self.game_log.is_none() {
            return PluginState::Unknown;
        }
        let Some(bundled) = digest(&self.bundled) else {
            return PluginState::BundleMissing;
        };
        let Some(game) = self.game_dir() else {
            return PluginState::GameNotFound;
        };
        let installed = plugins_dir(&game).join(PLUGIN_FILE);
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
    pub fn install(&self, game_running: bool) -> Result<(), CommandError> {
        let result = self.install_inner(game_running);
        self.forget();
        result
    }

    fn install_inner(&self, game_running: bool) -> Result<(), CommandError> {
        let Some(bundled) = digest(&self.bundled) else {
            return Err(CommandError::new(
                "The plugin file that comes with CabPilot is missing. Reinstall CabPilot.",
            ));
        };
        let Some(game) = self.game_dir() else {
            return Err(CommandError::new(
                "The game folder was not found. Start Euro Truck Simulator 2 once, then try again.",
            ));
        };
        if game_running {
            return Err(CommandError::new(
                "Close Euro Truck Simulator 2 first: the game keeps its plugin files open while it runs.",
            ));
        }
        let dir = plugins_dir(&game);
        let target = dir.join(PLUGIN_FILE);
        let staged = dir.join(format!("{PLUGIN_FILE}.new"));
        let backup = dir.join(format!("{PLUGIN_FILE}.bak"));
        let denied = |error: io::Error, doing: &str| {
            if matches!(error.kind(), io::ErrorKind::PermissionDenied)
                || error.raw_os_error() == Some(32)
            {
                CommandError::new(format!(
                    "Windows would not let CabPilot {doing} in {}. Close the game if it is running, \
                     or copy {PLUGIN_FILE} there yourself.",
                    dir.display()
                ))
            } else {
                CommandError::new(format!("Could not {doing} in {} ({error}).", dir.display()))
            }
        };

        fs::create_dir_all(&dir).map_err(|e| denied(e, "create the plugins folder"))?;
        fs::copy(&self.bundled, &staged).map_err(|e| denied(e, "write the plugin"))?;
        if digest(&staged) != Some(bundled) {
            let _ = fs::remove_file(&staged);
            return Err(CommandError::new(
                "The plugin copy did not match the original and was removed. Nothing was changed.",
            ));
        }
        let had_old = target.exists();
        if had_old {
            let _ = fs::remove_file(&backup);
            if let Err(error) = fs::rename(&target, &backup) {
                let _ = fs::remove_file(&staged);
                return Err(denied(error, "replace the old plugin"));
            }
        }
        if let Err(error) = fs::rename(&staged, &target) {
            // Put the old plugin back; the new one was never in place.
            if had_old {
                let _ = fs::rename(&backup, &target);
            }
            let _ = fs::remove_file(&staged);
            return Err(denied(error, "put the new plugin in place"));
        }
        if digest(&target) != Some(bundled) {
            // Not what was meant to be installed: put the old plugin back.
            let _ = fs::remove_file(&target);
            if had_old {
                let _ = fs::rename(&backup, &target);
            }
            return Err(CommandError::new(
                "The installed plugin did not match the original, so the old one was put back. \
                 Try again, or copy the file by hand.",
            ));
        }
        // Success: nothing is left in the game's folder but the plugin.
        let _ = fs::remove_file(&backup);
        Ok(())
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

fn is_game_dir(dir: &Path) -> bool {
    dir.join("bin").join("win_x64").is_dir() && dir.join("base.scs").is_file()
}

/// The Steam folders a library can be in without asking the registry.
fn default_steam_roots() -> Vec<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(|name| std::env::var_os(name).map(PathBuf::from))
        .map(|dir| dir.join("Steam"))
        .collect()
}

/// The game folder: the one the last run of the game started from (the log's
/// command line), else the plugin path the log shows, else a Steam library.
fn find_game_dir(log: &Path, steam_roots: &[PathBuf]) -> Option<PathBuf> {
    if let Ok(text) = scs_vfs::active_map::read_log(log) {
        for dir in dirs_from_log(&text) {
            if is_game_dir(&dir) {
                return Some(dir);
            }
        }
    }
    for root in steam_roots {
        for library in steam_libraries(root) {
            let dir = library.join("steamapps").join("common").join(GAME_FOLDER);
            if is_game_dir(&dir) {
                return Some(dir);
            }
        }
    }
    None
}

/// Candidate game folders named by the log, last run first.
fn dirs_from_log(text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for line in text.lines().rev() {
        let message = line.split_once(" : ").map_or(line, |(_, rest)| rest);
        if let Some(command) = message.strip_prefix("[sys] Command line:") {
            // The path is not quoted and can hold spaces: it ends at ".exe".
            let command = command.trim().trim_start_matches('"');
            let end = command.to_ascii_lowercase().find(".exe").map(|i| i + 4);
            if let Some(exe) = end.map(|end| Path::new(&command[..end]))
                && let Some(game) = exe.parent().and_then(Path::parent).and_then(Path::parent)
            {
                found.push(game.to_path_buf());
            }
        } else if let Some(rest) = message.strip_prefix("loading 'cabpilot_telemetry' '") {
            // <game>/bin/win_x64/plugins/cabpilot_telemetry.dll
            if let Some(path) = rest.strip_suffix('\'')
                && let Some(game) = Path::new(path).ancestors().nth(4)
            {
                found.push(game.to_path_buf());
            }
        }
    }
    found
}

/// The Steam folder itself and every library it lists.
fn steam_libraries(root: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![root.to_path_buf()];
    let list = root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = fs::read_to_string(list) {
        for line in text.lines() {
            let quoted: Vec<&str> = line.split('"').collect();
            if quoted.len() >= 4 && quoted[1] == "path" {
                libraries.push(PathBuf::from(quoted[3].replace("\\\\", "\\")));
            }
        }
    }
    libraries
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        root: PathBuf,
        game: PathBuf,
        log: PathBuf,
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
            let game = root.join("steamapps/common").join(GAME_FOLDER);
            fs::create_dir_all(game.join("bin/win_x64")).unwrap();
            fs::write(game.join("base.scs"), b"x").unwrap();
            let log = root.join("game.log.txt");
            fs::write(
                &log,
                format!(
                    "************ : log created on : t\n00:00:00.000 : [sys] Command line:  {}\n",
                    game.join("bin/win_x64/eurotrucks2.exe").display()
                ),
            )
            .unwrap();
            let bundled = root.join("app").join(PLUGIN_FILE);
            fs::create_dir_all(bundled.parent().unwrap()).unwrap();
            fs::write(&bundled, b"new plugin").unwrap();
            Self {
                root,
                game,
                log,
                bundled,
            }
        }

        fn installer(&self) -> PluginInstaller {
            PluginInstaller::new(Some(self.log.clone()), self.bundled.clone())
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
    fn the_state_follows_what_is_in_the_plugins_folder() {
        let f = Fixture::new("states");
        assert_eq!(f.installer().look(), PluginState::NotInstalled);
        fs::create_dir_all(plugins_dir(&f.game)).unwrap();
        fs::write(f.installed(), b"old plugin").unwrap();
        assert_eq!(f.installer().look(), PluginState::Outdated);
        fs::write(f.installed(), b"new plugin").unwrap();
        assert_eq!(f.installer().look(), PluginState::Current);
        fs::remove_file(&f.bundled).unwrap();
        assert_eq!(f.installer().look(), PluginState::BundleMissing);
        assert_eq!(
            PluginInstaller::new(None, f.bundled.clone()).look(),
            PluginState::Unknown
        );
    }

    #[test]
    fn an_install_is_checked_and_leaves_no_backup_behind() {
        let f = Fixture::new("install");
        let installer = f.installer();
        // A backup left by an older version of the app is cleaned up too.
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
            "the cache is dropped"
        );

        fs::write(&f.bundled, b"newer plugin").unwrap();
        assert_eq!(f.installer().look(), PluginState::Outdated);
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
        assert!(error.message().contains("Close Euro Truck Simulator 2"));
        assert_eq!(fs::read(f.installed()).unwrap(), b"old plugin");

        fs::remove_file(&f.bundled).unwrap();
        let error = f.installer().install(false).unwrap_err();
        assert!(error.message().contains("Reinstall CabPilot"));
        assert_eq!(fs::read(f.installed()).unwrap(), b"old plugin");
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
    fn the_game_is_found_from_the_log_then_from_steam_libraries() {
        let f = Fixture::new("find");
        assert_eq!(find_game_dir(&f.log, &[]), Some(f.game.clone()));

        // A log without a command line, and a Steam library listed in libraryfolders.vdf.
        fs::write(&f.log, "************ : log created on : t\n").unwrap();
        assert_eq!(find_game_dir(&f.log, &[]), None);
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
        assert_eq!(find_game_dir(&f.log, &[steam]), Some(f.game.clone()));

        // The plugin path the log shows also names the game.
        let line = format!(
            "00:00:41.836 : loading 'cabpilot_telemetry' '{}'\n",
            f.installed().display().to_string().replace('\\', "/")
        );
        assert_eq!(dirs_from_log(&line), vec![f.game.clone()]);
        // Not a game folder: no base.scs.
        fs::remove_file(f.game.join("base.scs")).unwrap();
        assert_eq!(find_game_dir(&f.log, &[]), None);
    }

    #[test]
    fn a_command_line_with_spaces_or_quotes_still_names_the_game() {
        let text = "00:00:00.000 : [sys] Command line:  \"D:\\My Games\\Euro Truck Simulator 2\\bin\\win_x64\\eurotrucks2.exe\" -nointro\n";
        assert_eq!(
            dirs_from_log(text),
            vec![PathBuf::from("D:\\My Games\\Euro Truck Simulator 2")]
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
        assert!(error.message().contains("Close the game"), "{error}");
        drop(_held);
        assert_eq!(fs::read(f.installed()).unwrap(), b"old plugin");
        let staged = plugins_dir(&f.game).join(format!("{PLUGIN_FILE}.new"));
        assert!(!staged.exists(), "the staged copy is removed");
    }
}
