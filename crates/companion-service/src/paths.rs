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

/// A game's conventional user folder. The desktop can override it for a
/// redirected Documents folder or the game's `-homedir` setting.
pub fn default_game_user_dir(game: Game) -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
    Some(home.join("Documents").join(game.name()))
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
        .map(|library| library.join("steamapps").join("common").join(game.name()))
        .find(|dir| is_game_dir(game, dir))
}

pub(crate) fn default_steam_roots() -> Vec<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(|name| std::env::var_os(name).map(PathBuf::from))
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("Steam"))
        .collect()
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
