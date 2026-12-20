//! The player's game profiles, the mods each one plays with, and the map each
//! one makes.
//!
//! A profile's own `profile.sii` lists its active mods and its map module, so
//! any profile can be shown and built **without having been played here**. The
//! game's log (the last session, whichever profile it was) only supplies what
//! does not depend on the profile: the game folder, its base archives and the
//! game version.
//!
//! The folders under `profiles` are listed by name, and each profile's file is
//! read, never written. No game archive is opened here.

use std::fs;
use std::path::{Path, PathBuf};

use scs_vfs::active_map::{ActiveMap, active_map, active_map_for_profile, game_dir_in, read_log};
use scs_vfs::{FoundProfile, Profile, ProfileFile, find_profiles, read_profile_file};

use crate::map_build::{MapBuildProblem, PublishedMap};

/// Mods named per profile.
const MAX_MODS_SHOWN: usize = 64;

/// What a profile's own `profile.sii` says now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileMods {
    /// The map module the profile plays on.
    pub module: Option<String>,
    pub mod_count: usize,
    /// The active mods in the profile's order, by display name (the first few
    /// dozen when there are very many).
    pub mods: Vec<String>,
}

/// The newest package built for a profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileMap {
    pub id: String,
    pub built_ms: u64,
    /// The package was built from the files the profile's mods are now.
    pub up_to_date: bool,
}

/// One profile, for the desktop's Map card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileStatus {
    /// The profile's folder name: its name as hex.
    pub id: String,
    pub name: String,
    /// The game's current log shows this profile selected.
    pub active: bool,
    /// What the profile's own file says; `None` if it cannot be read.
    pub mods: Option<ProfileMods>,
    /// Why a map cannot be built for it now, and what to do; `None` if it can.
    pub blocked: Option<MapBuildProblem>,
    /// The identity of the map its mods make now, if it can be built.
    pub source_map_id: Option<String>,
    pub map: Option<ProfileMap>,
}

/// A map to build for one profile.
#[derive(Debug)]
pub struct ProfilePlan {
    pub profile: Profile,
    /// Its `profile.sii`.
    pub file: PathBuf,
    pub active: ActiveMap,
}

/// Where the profiles are.
#[derive(Clone, Debug)]
pub struct ProfileBook {
    game_log: PathBuf,
    extra_roots: Vec<PathBuf>,
}

fn problem(what: impl Into<String>, recovery: impl Into<String>) -> MapBuildProblem {
    MapBuildProblem {
        what: what.into(),
        recovery: recovery.into(),
    }
}

impl ProfileBook {
    /// `game_log` is the game's `game.log.txt`, whose folder is the user
    /// folder. `extra_roots` are further folders that hold one folder per
    /// profile, such as the Steam Cloud copy.
    pub fn new(game_log: PathBuf, extra_roots: Vec<PathBuf>) -> Self {
        Self {
            game_log,
            extra_roots,
        }
    }

    fn user_dir(&self) -> &Path {
        self.game_log.parent().unwrap_or(Path::new("."))
    }

    fn read_log(&self) -> Result<String, MapBuildProblem> {
        read_log(&self.game_log).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => problem(
                "The game log was not found.",
                "Start Euro Truck Simulator 2 once so that it writes its log, then try again.",
            ),
            std::io::ErrorKind::WouldBlock => {
                problem("The game was writing its log.", "Try again in a moment.")
            }
            _ => problem(
                format!("The game log could not be read ({e})."),
                "Check that the log file can be opened, then try again.",
            ),
        })
    }

    /// The folders that hold one folder per profile: Documents, the Steam Cloud
    /// copies, and any given by hand.
    fn roots(&self, log: Option<&str>) -> Vec<PathBuf> {
        let mut roots = vec![
            self.user_dir().join("profiles"),
            self.user_dir().join("steam_profiles"),
        ];
        roots.extend(self.extra_roots.iter().cloned());
        let game_dir = log.and_then(game_dir_in);
        roots.extend(steam_cloud_roots(game_dir.as_deref()));
        roots
    }

    /// The map to build for profile `id`: its mods from its own file, the game
    /// from the log.
    pub fn plan(&self, id: &str) -> Result<ProfilePlan, MapBuildProblem> {
        let profile = Profile::from_id(id).ok_or_else(|| {
            problem(
                "That profile is not known.",
                "Choose a profile from the list, then build again.",
            )
        })?;
        let text = self.read_log()?;
        let found = find_profiles(&self.roots(Some(&text)))
            .into_iter()
            .find(|f| f.profile.id == profile.id)
            .ok_or_else(|| {
                problem(
                    format!("The profile {} was not found.", profile.name),
                    "Check that the game stores its profiles in the Documents folder or in Steam Cloud, then try again.",
                )
            })?;
        self.plan_in(&text, found).map(|(plan, _)| plan)
    }

    fn plan_in(
        &self,
        text: &str,
        found: FoundProfile,
    ) -> Result<(ProfilePlan, ProfileFile), MapBuildProblem> {
        let name = found.profile.name.clone();
        let file = found.file.ok_or_else(|| {
            problem(
                format!("CabPilot cannot find the file of the profile {name}."),
                "Open the profile once in the game so that it saves its files, then try again.",
            )
        })?;
        let read = read_profile_file(&file).map_err(|e| {
            problem(
                format!("The file of the profile {name} could not be read ({e})."),
                "Open the profile in the game and save, then try again.",
            )
        })?;
        let active =
            active_map_for_profile(text, &self.game_log, None, &found.profile, &read).map_err(
                |reason| {
                    if reason.starts_with("the mod ") {
                        problem(
                            format!(
                                "The profile {name} cannot be mapped: {}.",
                                reason.trim_end_matches('.')
                            ),
                            "Turn that mod off in the profile, or reinstall it, then try again.",
                        )
                    } else {
                        problem(
                            format!("The game log does not show the game's files yet ({reason})."),
                            "Start Euro Truck Simulator 2 once and wait for the main menu, then try again.",
                        )
                    }
                },
            )?;
        Ok((
            ProfilePlan {
                profile: found.profile,
                file,
                active,
            },
            read,
        ))
    }

    /// Every profile found on this PC, with its mods and the map built for it.
    /// Reads folders and small files; call it from a worker, not a UI thread.
    pub fn list(&self, published: &[PublishedMap]) -> Vec<ProfileStatus> {
        let log = self.read_log();
        let text = log.as_ref().ok();
        let live_id = text
            .and_then(|t| active_map(t, &self.game_log, None).ok())
            .and_then(|a| a.profile)
            .map(|p| p.id);
        let mut found = find_profiles(&self.roots(text.map(String::as_str)));
        // The profile the game has selected is listed even if its folder is not
        // found (a Steam library in another place).
        if let Some(id) = &live_id
            && !found.iter().any(|f| &f.profile.id == id)
            && let Some(profile) = Profile::from_id(id)
        {
            found.push(FoundProfile {
                profile,
                file: None,
            });
        }

        let mut statuses: Vec<ProfileStatus> = found
            .into_iter()
            .map(|found| {
                let profile = found.profile.clone();
                let planned = match &log {
                    Ok(text) => self.plan_in(text, found),
                    Err(problem) => Err(problem.clone()),
                };
                let (mods, blocked, source_map_id) = match planned {
                    Ok((plan, read)) => (
                        Some(profile_mods(&read)),
                        None,
                        plan.active.source_id().ok(),
                    ),
                    Err(blocked) => (None, Some(blocked), None),
                };
                // A profile whose plan failed on its mods still shows them.
                let mods = mods.or_else(|| {
                    self.file_of(&profile.id)
                        .and_then(|file| read_profile_file(&file).ok())
                        .map(|read| profile_mods(&read))
                });
                let blocked = blocked.or_else(|| {
                    source_map_id
                        .is_none()
                        .then(|| problem("The game's files changed.", "Try again in a moment."))
                });
                let map = published
                    .iter()
                    .filter(|m| m.profile.id == profile.id)
                    .max_by_key(|m| m.built_ms)
                    .map(|m| ProfileMap {
                        id: m.id.clone(),
                        built_ms: m.built_ms,
                        up_to_date: source_map_id.as_deref() == Some(m.source_map_id.as_str()),
                    });
                ProfileStatus {
                    active: live_id.as_deref() == Some(profile.id.as_str()),
                    id: profile.id,
                    name: profile.name,
                    mods,
                    blocked,
                    source_map_id,
                    map,
                }
            })
            .collect();
        // The profile in the game now first, then those a map can be built for.
        statuses.sort_by_key(|p| (!p.active, p.blocked.is_some(), p.name.to_lowercase()));
        statuses
    }

    fn file_of(&self, id: &str) -> Option<PathBuf> {
        find_profiles(&self.roots(None))
            .into_iter()
            .find(|f| f.profile.id == id)
            .and_then(|f| f.file)
    }
}

fn profile_mods(file: &ProfileFile) -> ProfileMods {
    ProfileMods {
        module: file.map_module.clone(),
        mod_count: file.active_mods.len(),
        mods: file
            .active_mods
            .iter()
            .take(MAX_MODS_SHOWN)
            .map(|m| {
                let shown = if m.display.is_empty() {
                    &m.name
                } else {
                    &m.display
                };
                shown.chars().take(80).collect()
            })
            .collect(),
    }
}

/// The Steam Cloud copies of the profiles under one Steam folder:
/// `userdata/<account>/227300/remote/{profiles,steam_profiles}`.
fn cloud_roots_in(steam: &Path) -> Vec<PathBuf> {
    let Ok(accounts) = fs::read_dir(steam.join("userdata")) else {
        return Vec::new();
    };
    accounts
        .flatten()
        .flat_map(|account| {
            ["profiles", "steam_profiles"]
                .map(|folder| account.path().join("227300").join("remote").join(folder))
        })
        .filter(|root| root.is_dir())
        .collect()
}

/// The Steam Cloud profile folders of the default Steam install
/// (`%ProgramFiles(x86)%\Steam`), for [`ProfileBook::new`]'s `extra_roots`.
/// The Steam folder that holds the game's own library is found without this.
pub fn default_cloud_roots() -> Vec<PathBuf> {
    std::env::var_os("ProgramFiles(x86)")
        .map(|dir| cloud_roots_in(&PathBuf::from(dir).join("Steam")))
        .unwrap_or_default()
}

/// The library folders a `libraryfolders.vdf` lists: its `"path"` values, with
/// the file's `\\` escapes undone. The Steam folder itself is one of them, and
/// the only one that holds `userdata`.
fn libraries_in_vdf(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("\"path\"")?;
            let value = rest.trim().strip_prefix('"')?.strip_suffix('"')?;
            let path = PathBuf::from(value.replace("\\\\", "\\"));
            path.is_absolute().then_some(path)
        })
        .collect()
}

/// The Steam Cloud profile folders for the game installed in `game_dir`
/// (`<library>/steamapps/common/<game>`): the Steam folder is the library
/// itself, or, if the game is in another library, one that
/// `libraryfolders.vdf` lists and that holds `userdata`.
fn steam_cloud_roots(game_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut steam: Vec<PathBuf> = Vec::new();
    for dir in game_dir.into_iter().flat_map(Path::ancestors) {
        if dir.join("userdata").is_dir() {
            steam.push(dir.to_path_buf());
        }
        if let Ok(text) = fs::read_to_string(dir.join("steamapps").join("libraryfolders.vdf")) {
            steam.extend(libraries_in_vdf(&text));
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    for dir in steam {
        for root in cloud_roots_in(&dir) {
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steam_folder_is_found_from_the_library_list() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"E:\\\\SteamLibrary\"\n\t}\n}\n";
        if cfg!(windows) {
            assert_eq!(
                libraries_in_vdf(vdf),
                [
                    PathBuf::from(r"C:\Program Files (x86)\Steam"),
                    PathBuf::from(r"E:\SteamLibrary")
                ]
            );
        }
        assert!(libraries_in_vdf("\"path\" \"relative\"").is_empty());
    }
}
