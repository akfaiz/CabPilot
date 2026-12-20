//! Where the service keeps its data and what it calls this PC.

use std::path::PathBuf;

/// `%LOCALAPPDATA%\akfaiz\CabPilot` on Windows, `$XDG_DATA_HOME/cabpilot` or
/// `~/.local/share/cabpilot` elsewhere. `None` if the platform gives no home.
pub fn default_data_dir() -> Option<PathBuf> {
    default_data_dir_from(|name| std::env::var_os(name).map(PathBuf::from))
}

fn default_data_dir_from(var: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    if cfg!(windows) {
        let base = var("LOCALAPPDATA").filter(|path| path.is_absolute())?;
        Some(base.join("akfaiz").join("CabPilot"))
    } else if let Some(base) = var("XDG_DATA_HOME").filter(|path| path.is_absolute()) {
        Some(base.join("cabpilot"))
    } else {
        let home = var("HOME").filter(|path| path.is_absolute())?;
        Some(home.join(".local").join("share").join("cabpilot"))
    }
}

/// Conventional ETS2 user folder. An explicit path can override this for
/// redirected Documents folders or the game's `-homedir` setting.
pub fn default_game_log() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
    Some(
        home.join("Documents")
            .join("Euro Truck Simulator 2")
            .join("game.log.txt"),
    )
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
            Some(PathBuf::from(r"C:\Users\x\AppData\Local\akfaiz\CabPilot"))
        );
    }
}
