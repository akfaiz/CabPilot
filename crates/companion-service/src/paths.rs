//! Where the service keeps its data and what it calls this PC.

use std::path::{Path, PathBuf};

use scs_vfs::Game;

/// `%LOCALAPPDATA%\CabPilot` on Windows, `$XDG_DATA_HOME/cabpilot` or
/// `~/.local/share/cabpilot` elsewhere. `None` if the platform gives no home.
pub fn default_data_dir() -> Option<PathBuf> {
    default_data_dir_from(|name| std::env::var_os(name).map(PathBuf::from))
}

fn default_data_dir_from(var: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    if cfg!(windows) {
        let base = var("LOCALAPPDATA").filter(|path| path.is_absolute())?;
        Some(base.join("CabPilot"))
    } else if let Some(base) = var("XDG_DATA_HOME").filter(|path| path.is_absolute()) {
        Some(base.join("cabpilot"))
    } else {
        let home = var("HOME").filter(|path| path.is_absolute())?;
        Some(home.join(".local").join("share").join("cabpilot"))
    }
}

/// A game's conventional user folder: in Documents on Windows, in Proton's
/// Documents elsewhere. The desktop can override it for a redirected Documents
/// folder or the game's `-homedir` setting.
pub fn default_game_user_dir(game: Game) -> Option<PathBuf> {
    if cfg!(windows) {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
        Some(home.join("Documents").join(game.name()))
    } else {
        proton_user_dir(game, &default_steam_roots())
    }
}

/// The user folder in the prefix Proton keeps for the game, which is in the same
/// Steam library as the game. Before the game's first start there is none yet;
/// then it is where that start will make it.
fn proton_user_dir(game: Game, steam_roots: &[PathBuf]) -> Option<PathBuf> {
    let in_library = |library: &Path| {
        library
            .join("steamapps/compatdata")
            .join(game.steam_app_id())
            .join("pfx/drive_c/users/steamuser/Documents")
            .join(game.name())
    };
    let libraries = || steam_roots.iter().flat_map(|root| steam_libraries(root));
    libraries()
        .map(|library| in_library(&library))
        .find(|dir| dir.is_dir())
        .or_else(|| {
            libraries()
                .find(|library| is_game_dir(game, &game_in_library(game, library)))
                .map(|library| in_library(&library))
        })
}

fn game_in_library(game: Game, library: &Path) -> PathBuf {
    library.join("steamapps").join("common").join(game.name())
}

/// Whether `dir` is an installation of `game`.
pub fn is_game_dir(game: Game, dir: &Path) -> bool {
    dir.is_absolute()
        && dir.join("bin/win_x64").join(game.executable()).is_file()
        && dir.join("base.scs").is_file()
}

/// The Steam folder and any other libraries it lists. A custom installation
/// replaces automatic discovery; a stale override must not install into a
/// different copy of the game.
pub(crate) fn find_game_dir(
    game: Game,
    override_dir: Option<&Path>,
    steam_roots: &[PathBuf],
) -> Option<PathBuf> {
    if let Some(dir) = override_dir {
        return is_game_dir(game, dir).then(|| dir.to_path_buf());
    }
    steam_roots
        .iter()
        .flat_map(|root| steam_libraries(root))
        .map(|library| game_in_library(game, &library))
        .find(|dir| is_game_dir(game, dir))
}

pub(crate) fn default_steam_roots() -> Vec<PathBuf> {
    if !cfg!(windows) {
        return std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute())
            .map(|home| steam_roots_in_home(&home))
            .unwrap_or_default();
    }
    ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(|name| std::env::var_os(name).map(PathBuf::from))
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("Steam"))
        .collect()
}

/// Steam's folder on Linux: the usual one, the links Steam keeps to it, and the
/// Flatpak's. Each real folder once.
fn steam_roots_in_home(home: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for dir in [
        ".local/share/Steam",
        ".steam/steam",
        ".steam/root",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ] {
        if let Ok(root) = std::fs::canonicalize(home.join(dir))
            && !roots.contains(&root)
        {
            roots.push(root);
        }
    }
    roots
}

pub(crate) fn steam_libraries(root: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![root.to_path_buf()];
    if let Ok(text) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
        libraries.extend(libraries_in_vdf(&text));
    }
    libraries
}

fn libraries_in_vdf(text: &str) -> impl Iterator<Item = PathBuf> + '_ {
    text.lines().filter_map(|line| {
        let rest = line.trim().strip_prefix("\"path\"")?;
        let value = rest.trim().strip_prefix('"')?.strip_suffix('"')?;
        let path = PathBuf::from(value.replace("\\\\", "\\"));
        path.is_absolute().then_some(path)
    })
}

/// "CabPilot on <computer name>", or just "CabPilot" when the name is unknown.
pub fn default_display_name() -> String {
    display_name_for(
        std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok()
            .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok())
            .as_deref(),
    )
}

fn display_name_for(computer: Option<&str>) -> String {
    match computer.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => format!("CabPilot on {name}"),
        None => "CabPilot".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names() {
        assert_eq!(
            display_name_for(Some("WORKSTATION")),
            "CabPilot on WORKSTATION"
        );
        assert_eq!(display_name_for(Some("  ")), "CabPilot");
        assert_eq!(display_name_for(None), "CabPilot");
    }

    #[test]
    fn a_proton_game_is_found_in_its_steam_library() {
        let home = std::env::temp_dir().join(format!("cabpilot-steam-{}", std::process::id()));
        let steam = home.join(".local/share/Steam");
        let card = home.join("card");
        std::fs::create_dir_all(steam.join("steamapps")).unwrap();
        let steam = std::fs::canonicalize(steam).unwrap();
        assert_eq!(steam_roots_in_home(&home), std::slice::from_ref(&steam));
        let roots = [steam.clone()];
        assert_eq!(proton_user_dir(Game::Ets2, &roots), None);

        // The game is in another library, such as an SD card.
        let game = game_in_library(Game::Ets2, &card);
        std::fs::create_dir_all(game.join("bin/win_x64")).unwrap();
        std::fs::write(game.join("bin/win_x64/eurotrucks2.exe"), b"x").unwrap();
        std::fs::write(game.join("base.scs"), b"x").unwrap();
        let listed = card.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!("\"1\"\n{{\n\t\"path\"\t\t\"{listed}\"\n}}\n"),
        )
        .unwrap();
        assert_eq!(find_game_dir(Game::Ets2, None, &roots), Some(game));
        let expected = card.join(
            "steamapps/compatdata/227300/pfx/drive_c/users/steamuser/Documents/Euro Truck Simulator 2",
        );
        assert_eq!(
            proton_user_dir(Game::Ets2, &roots),
            Some(expected),
            "where the first start will make it"
        );
        assert_eq!(proton_user_dir(Game::Ats, &roots), None);

        // A prefix that is there wins over one that is only expected.
        let made = steam.join(
            "steamapps/compatdata/227300/pfx/drive_c/users/steamuser/Documents/Euro Truck Simulator 2",
        );
        std::fs::create_dir_all(&made).unwrap();
        assert_eq!(proton_user_dir(Game::Ets2, &roots), Some(made));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn data_dir_needs_an_absolute_base() {
        assert_eq!(default_data_dir_from(|_| None), None);
        assert_eq!(
            default_data_dir_from(|_| Some(PathBuf::from("relative"))),
            None
        );
        #[cfg(windows)]
        assert_eq!(
            default_data_dir_from(
                |name| (name == "LOCALAPPDATA").then(|| PathBuf::from(r"C:\Users\x\AppData\Local"))
            ),
            Some(PathBuf::from(r"C:\Users\x\AppData\Local\CabPilot"))
        );
    }
}
