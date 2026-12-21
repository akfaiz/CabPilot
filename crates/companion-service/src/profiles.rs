//! The player's game profiles, the mods each one plays with, and the map each
//! one makes.
//!
//! A profile's own `profile.sii` lists its active mods and its map module, so
//! any profile can be shown and built **without having been played here**.
//!
//! The folders under `profiles` are listed by name, and each profile's file is
//! read, never written.

use std::fs;
use std::path::{Path, PathBuf};

use scs_vfs::active_map::ActiveMap;
use scs_vfs::{
    FoundProfile, InstalledGame, Profile, ProfileFile, find_profiles, read_profile_file,
};

use crate::map_build::{MapBuildProblem, PublishedMap};

/// Mods named per profile.
const MAX_MODS_SHOWN: usize = 64;

/// What a profile's own `profile.sii` says now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileMods {
    /// The map module the profile plays on.
    pub module: Option<String>,
    pub mod_count: usize,
    /// A ProMods map is among the mods. It keeps the base game's module name,
    /// so the module alone does not tell the two apart.
    pub promods: bool,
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
    /// The live map resolver shows this profile selected.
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
    user_dir: PathBuf,
    game_dir: Option<PathBuf>,
    extra_roots: Vec<PathBuf>,
}

fn problem(what: impl Into<String>, recovery: impl Into<String>) -> MapBuildProblem {
    MapBuildProblem {
        what: what.into(),
        recovery: recovery.into(),
    }
}

impl ProfileBook {
    /// `user_dir` holds profiles and local mods. With no explicit installation
    /// path, find the game through Steam.
    pub fn new(user_dir: PathBuf, game_dir: Option<PathBuf>, extra_roots: Vec<PathBuf>) -> Self {
        Self {
            user_dir,
            game_dir,
            extra_roots,
        }
    }

    fn game_dir(&self) -> Option<PathBuf> {
        crate::paths::find_game_dir(
            self.game_dir.as_deref(),
            &crate::paths::default_steam_roots(),
        )
    }

    fn roots(&self, game_dir: Option<&Path>) -> Vec<PathBuf> {
        let mut roots = vec![
            self.user_dir.join("profiles"),
            self.user_dir.join("steam_profiles"),
        ];
        roots.extend(self.extra_roots.iter().cloned());
        roots.extend(steam_cloud_roots(game_dir));
        roots
    }

    fn installation(game_dir: Option<&Path>) -> Result<InstalledGame, MapBuildProblem> {
        let dir = game_dir.ok_or_else(|| {
            problem(
                "The Euro Truck Simulator 2 installation was not found.",
                "Install the game through Steam or choose its installation folder in Settings.",
            )
        })?;
        InstalledGame::open(dir).map_err(|reason| {
            problem(
                format!("The Euro Truck Simulator 2 installation could not be read ({reason})."),
                "Verify the game files in Steam, or check the installation folder in Settings.",
            )
        })
    }

    /// The map to build for profile `id`, using the installed game files.
    pub fn plan(&self, id: &str) -> Result<ProfilePlan, MapBuildProblem> {
        let profile = Profile::from_id(id).ok_or_else(|| {
            problem(
                "That profile is not known.",
                "Choose a profile from the list, then build again.",
            )
        })?;
        let game_dir = self.game_dir();
        let found = find_profiles(&self.roots(game_dir.as_deref()))
            .into_iter()
            .find(|f| f.profile.id == profile.id)
            .ok_or_else(|| {
                problem(
                    format!("The profile {} was not found.", profile.name),
                    "Check the ETS2 user folder in Settings or make sure your Steam Cloud profile was downloaded.",
                )
            })?;
        let (file, read) = read_profile(&found)?;
        let game = Self::installation(game_dir.as_deref())?;
        let active = self.plan_map(&game, &found.profile, &read)?;
        Ok(ProfilePlan {
            file: file.to_path_buf(),
            profile: found.profile,
            active,
        })
    }

    fn plan_map(
        &self,
        game: &InstalledGame,
        profile: &Profile,
        read: &ProfileFile,
    ) -> Result<ActiveMap, MapBuildProblem> {
        game.plan(&self.user_dir, profile, read).map_err(|reason| {
            let recovery = if reason.starts_with("the mod ") {
                "Turn that mod off in the profile, or reinstall it, then try again."
            } else {
                "Open the profile in the game and save, then try again."
            };
            problem(
                format!(
                    "The profile {} cannot be mapped: {}.",
                    profile.name,
                    reason.trim_end_matches('.')
                ),
                recovery,
            )
        })
    }

    /// Every profile found on this PC, with its mods and the map built for it.
    /// Reads folders and small files; call it from a worker, not a UI thread.
    pub fn list(&self, published: &[PublishedMap]) -> Vec<ProfileStatus> {
        let game_dir = self.game_dir();
        let game = Self::installation(game_dir.as_deref());
        let mut statuses: Vec<_> = find_profiles(&self.roots(game_dir.as_deref()))
            .into_iter()
            .map(|found| {
                let read = read_profile(&found);
                let planned = read.as_ref().map_err(Clone::clone).and_then(|(_, file)| {
                    self.plan_map(game.as_ref().map_err(Clone::clone)?, &found.profile, file)
                });
                let source = planned.and_then(|active| {
                    active.source_id().map_err(|why| {
                        problem(
                            format!("The game's files changed ({why})."),
                            "Try again in a moment.",
                        )
                    })
                });
                let mods = read.ok().map(|(_, file)| profile_mods(&file));
                let source_map_id = source.as_ref().ok().cloned();
                let map = latest_map(published, &found.profile.id, source_map_id.as_deref());
                ProfileStatus {
                    active: false,
                    id: found.profile.id,
                    name: found.profile.name,
                    mods,
                    blocked: source.err(),
                    source_map_id,
                    map,
                }
            })
            .collect();
        statuses.sort_by_key(|p| (p.blocked.is_some(), p.name.to_lowercase()));
        statuses
    }
}

pub(crate) fn latest_map(
    published: &[PublishedMap],
    profile_id: &str,
    source: Option<&str>,
) -> Option<ProfileMap> {
    published
        .iter()
        .filter(|m| m.profile.id == profile_id)
        .max_by_key(|m| m.built_ms)
        .map(|m| ProfileMap {
            id: m.id.clone(),
            built_ms: m.built_ms,
            up_to_date: source == Some(m.source_map_id.as_str()),
        })
}

pub(crate) fn missing_file(name: &str) -> MapBuildProblem {
    problem(
        format!("CabPilot cannot find the file of the profile {name}."),
        "Open the profile once in the game so that it saves its files, then try again.",
    )
}

fn read_profile(found: &FoundProfile) -> Result<(&Path, ProfileFile), MapBuildProblem> {
    let name = &found.profile.name;
    let file = found.file.as_deref().ok_or_else(|| missing_file(name))?;
    let read = read_profile_file(file).map_err(|e| {
        problem(
            format!("The file of the profile {name} could not be read ({e})."),
            "Open the profile in the game and save, then try again.",
        )
    })?;
    Ok((file, read))
}

/// Whether the mod with this token is a ProMods package that carries map data,
/// such as `promods-eu-map-v285` or `promods-me-defmap-v285`. Judged by the file
/// name ProMods ships; used for wording only, never for what gets mounted.
fn is_promods_map(token: &str) -> bool {
    let token = token.to_ascii_lowercase();
    token.starts_with("promods-") && (token.contains("-map-") || token.contains("-defmap-"))
}

fn profile_mods(file: &ProfileFile) -> ProfileMods {
    ProfileMods {
        module: file.map_module.clone(),
        mod_count: file.active_mods.len(),
        promods: file.active_mods.iter().any(|m| is_promods_map(&m.name)),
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

/// Steam Cloud profile folders in the default Steam locations.
pub fn default_cloud_roots() -> Vec<PathBuf> {
    crate::paths::default_steam_roots()
        .iter()
        .flat_map(|steam| cloud_roots_in(steam))
        .collect()
}

/// The Steam Cloud profile folders for the game installed in `game_dir`
/// (`<library>/steamapps/common/<game>`): the Steam folder is the library
/// itself, or, if the game is in another library, one that
/// `libraryfolders.vdf` lists and that holds `userdata`.
fn steam_cloud_roots(game_dir: Option<&Path>) -> Vec<PathBuf> {
    game_dir
        .and_then(Path::parent)
        .and_then(Path::parent)
        .filter(|dir| dir.file_name().is_some_and(|name| name == "steamapps"))
        .and_then(Path::parent)
        .into_iter()
        .flat_map(crate::paths::steam_libraries)
        .flat_map(|steam| cloud_roots_in(&steam))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_promods_packages_with_map_data_mean_a_promods_map() {
        for token in ["promods-eu-map-v285", "promods-me-defmap-v285"] {
            assert!(is_promods_map(token), "{token}");
        }
        for token in ["promods-eu-media-v285", "cnx-pm-eu-v285-v105", "rus-map-v2"] {
            assert!(!is_promods_map(token), "{token}");
        }
    }
}
