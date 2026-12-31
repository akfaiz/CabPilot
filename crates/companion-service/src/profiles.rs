//! The player's game profiles, the mods each one plays with, and the map each one makes.
//!
//! A profile's own `profile.sii` lists its active mods and its map module, so any profile can be shown and built
//! **without having been played here**. Reading it, and the mods it names, parses untrusted files, so the `map-build`
//! tool does that in its own process (`map-build profiles`). This module says where to look, asks the tool and puts its
//! answer next to the maps already built.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use cabpilot_protocol::builder::{
    BuildPlan, BuilderEvent, PlanProblem, ProfileMods, ProfileReport,
};
use scs_vfs::Game;

use crate::map_build::{BuildProcess, ProcessEnd, PublishedMap};
use crate::problem::MapBuildProblem;

/// The newest package built for a profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileMap {
    pub id: String,
    pub built_ms: u64,
    /// The package was built from the files the profile's mods are now and is [complete](PublishedMap::complete).
    pub up_to_date: bool,
}

/// One profile, for the desktop's Maps page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileStatus {
    pub game: Game,
    /// The profile's folder name: its name as hex. Unique within a game only.
    pub id: String,
    pub name: String,
    /// The live map resolver shows this profile selected.
    pub active: bool,
    /// What the profile's own file says; `None` if it cannot be read.
    pub mods: Option<ProfileMods>,
    /// Why a map cannot be built for it now; `None` if it can.
    pub blocked: Option<MapBuildProblem>,
    /// The active mods that are not installed, by display name. A map is built without them.
    pub missing_mods: Vec<String>,
    /// The active Workshop mods with no package for this version of the game, by display name. A map is built without
    /// them too, and may lack something the game shows.
    pub outdated_mods: Vec<String>,
    /// The active mods whose archive cannot be read, by display name. A map is built without them too, and may lack
    /// something the game shows.
    pub unreadable_mods: Vec<String>,
    /// The identity of the map its mods make now, if it can be built.
    pub source_map_id: Option<String>,
    pub map: Option<ProfileMap>,
}

/// Whether the profiles on this PC have been read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProfileListing {
    /// The first reading is still running.
    Loading,
    #[default]
    Ready,
    /// The last reading failed for these games; their profiles shown, if any, are from an earlier one.
    Failed(Vec<(Game, MapBuildProblem)>),
}

/// Where one game's profiles are.
#[derive(Clone, Debug)]
pub struct GameSource {
    pub game: Game,
    /// Holds the profiles and the local mods.
    pub user_dir: PathBuf,
    /// An explicit installation. With none, the game is found through Steam.
    pub game_dir: Option<PathBuf>,
    /// More folders that hold one folder per profile (the Steam Cloud copy of
    /// an installation is found by itself).
    pub profile_roots: Vec<PathBuf>,
}

impl GameSource {
    fn installation(&self) -> Option<PathBuf> {
        crate::paths::find_game_dir(
            self.game,
            self.game_dir.as_deref(),
            &crate::paths::default_steam_roots(),
        )
    }

    /// Whether there is anything of this game to ask the tool about.
    pub(crate) fn present(&self) -> bool {
        self.user_dir.is_dir() || !self.profile_roots.is_empty() || self.installation().is_some()
    }

    /// The folders that hold one folder per profile, as arguments of the tool.
    fn roots(&self, game_dir: Option<&Path>) -> Vec<OsString> {
        [
            self.user_dir.join("profiles"),
            self.user_dir.join("steam_profiles"),
        ]
        .into_iter()
        .chain(self.profile_roots.iter().cloned())
        .chain(steam_cloud_roots(self.game, game_dir))
        .flat_map(|root| ["--root".into(), root.into()])
        .collect()
    }

    fn arguments(&self, only: Option<&str>) -> Vec<OsString> {
        let game_dir = self.installation();
        let mut args: Vec<OsString> = vec![
            "profiles".into(),
            "--user-dir".into(),
            self.user_dir.clone().into(),
        ];
        args.extend(self.roots(game_dir.as_deref()));
        if let Some(game_dir) = game_dir {
            args.push("--game-dir".into());
            args.push(game_dir.into());
        }
        if let Some(only) = only {
            args.push("--only".into());
            args.push(only.into());
        }
        args
    }

    /// The profiles (or the one with id `only`) as the tool reads them now. `Ok(None)` if `cancel` was set.
    pub(crate) fn ask(
        &self,
        process: &dyn BuildProcess,
        only: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<Option<Vec<ProfileReport>>, MapBuildProblem> {
        let mut reports = Vec::new();
        let end = process.run(
            &self.arguments(only),
            &mut |line| {
                if let Some(BuilderEvent::Profile(report)) = BuilderEvent::from_line(line) {
                    reports.push(*report);
                }
            },
            cancel,
        );
        match end {
            ProcessEnd::Finished => Ok(Some(reports)),
            ProcessEnd::Canceled => Ok(None),
            ProcessEnd::NotStarted(detail) => Err(MapBuildProblem::BuilderNotStarted { detail }),
            ProcessEnd::Failed(detail) => Err(MapBuildProblem::ProfilesUnreadable { detail }),
        }
    }
}

/// Why the map of `game`'s profile `name` cannot be planned.
pub(crate) fn problem_of(game: Game, name: &str, problem: PlanProblem) -> MapBuildProblem {
    let name = name.to_owned();
    match problem {
        PlanProblem::GameNotFound => MapBuildProblem::GameNotFound(game),
        PlanProblem::GameUnreadable { detail } => MapBuildProblem::GameUnreadable { game, detail },
        PlanProblem::ProfileFileMissing => MapBuildProblem::ProfileFileMissing { name },
        PlanProblem::ProfileUnreadable { detail } => {
            MapBuildProblem::ProfileUnreadable { name, detail }
        }
        PlanProblem::Unmappable { detail, mod_fault } => MapBuildProblem::ProfileUnmappable {
            name,
            detail,
            mod_fault,
        },
        PlanProblem::FilesChanged { detail } => MapBuildProblem::GameFilesChanged { detail },
    }
}

/// Mods the plan names; none if there is no plan.
fn named(report: &ProfileReport, of: fn(&BuildPlan) -> &Vec<String>) -> Vec<String> {
    (report.plan.as_ref())
        .map(|plan| of(plan).clone())
        .unwrap_or_default()
}

/// The reports beside the maps already built: those that can be built first, then by name.
pub(crate) fn statuses(
    reports: &[(Game, ProfileReport)],
    published: &[PublishedMap],
) -> Vec<ProfileStatus> {
    let mut statuses: Vec<_> = reports
        .iter()
        .map(|(game, report)| {
            let game = *game;
            let source_map_id = report
                .plan
                .as_ref()
                .ok()
                .map(|plan| plan.source_map_id.clone());
            ProfileStatus {
                game,
                id: report.id.clone(),
                name: report.name.clone(),
                active: false,
                mods: report.mods.clone(),
                blocked: report
                    .plan
                    .clone()
                    .err()
                    .map(|problem| problem_of(game, &report.name, problem)),
                missing_mods: named(report, |plan| &plan.missing_mods),
                outdated_mods: named(report, |plan| &plan.outdated_mods),
                unreadable_mods: named(report, |plan| &plan.unreadable_mods),
                map: latest_map(published, game, &report.id, source_map_id.as_deref()),
                source_map_id,
            }
        })
        .collect();
    statuses.sort_by_key(|p| (p.blocked.is_some(), p.name.to_lowercase(), p.game));
    statuses
}

pub(crate) fn latest_map(
    published: &[PublishedMap],
    game: Game,
    profile_id: &str,
    source: Option<&str>,
) -> Option<ProfileMap> {
    published
        .iter()
        .filter(|m| m.game.as_deref() == Some(game.code()) && m.profile.id == profile_id)
        .max_by_key(|m| m.built_ms)
        .map(|m| ProfileMap {
            id: m.id.clone(),
            built_ms: m.built_ms,
            up_to_date: m.complete && source == Some(m.source_map_id.as_str()),
        })
}

/// The Steam Cloud copies of the profiles under one Steam folder:
/// `userdata/<account>/<app id>/remote/{profiles,steam_profiles}`.
fn cloud_roots_in(game: Game, steam: &Path) -> Vec<PathBuf> {
    let Ok(accounts) = fs::read_dir(steam.join("userdata")) else {
        return Vec::new();
    };
    accounts
        .flatten()
        .flat_map(|account| {
            ["profiles", "steam_profiles"].map(|folder| {
                account
                    .path()
                    .join(game.steam_app_id())
                    .join("remote")
                    .join(folder)
            })
        })
        .filter(|root| root.is_dir())
        .collect()
}

/// Steam Cloud profile folders in the default Steam locations.
pub fn default_cloud_roots(game: Game) -> Vec<PathBuf> {
    crate::paths::default_steam_roots()
        .iter()
        .flat_map(|steam| cloud_roots_in(game, steam))
        .collect()
}

/// The Steam Cloud profile folders for the game installed in `game_dir`
/// (`<library>/steamapps/common/<game>`): the Steam folder is the library
/// itself, or, if the game is in another library, one that
/// `libraryfolders.vdf` lists and that holds `userdata`.
fn steam_cloud_roots(game: Game, game_dir: Option<&Path>) -> Vec<PathBuf> {
    game_dir
        .and_then(Path::parent)
        .and_then(Path::parent)
        .filter(|dir| dir.file_name().is_some_and(|name| name == "steamapps"))
        .and_then(Path::parent)
        .into_iter()
        .flat_map(crate::paths::steam_libraries)
        .flat_map(|steam| cloud_roots_in(game, &steam))
        .collect()
}
