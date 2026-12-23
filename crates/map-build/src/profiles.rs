//! `map-build profiles`: the game profiles on this PC, what each plays with and the map each would make.
//!
//! Planning a map opens the installation's `version.scs`, lists the mods' ZIP files and decrypts `profile.sii`. All of
//! that is untrusted input, so the service asks for it from this child process and never does it itself.
//!
//! The folders under each profile root are listed by name, and each profile's file is read, never written.

use std::path::{Path, PathBuf};

use cabpilot_protocol::builder::{
    BuildPlan, BuilderEvent, PlanProblem, ProfileMods, ProfileReport,
};
use scs_vfs::{FoundProfile, InstalledGame, ProfileFile, find_profiles, read_profile_file};

/// Mods named per profile.
const MAX_MODS_SHOWN: usize = 64;

/// What to look at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfilesRequest {
    /// The game's user folder, which holds the local mods.
    pub user_dir: PathBuf,
    /// The installation, if one was found.
    pub game_dir: Option<PathBuf>,
    /// Folders that hold one folder per profile.
    pub roots: Vec<PathBuf>,
    /// Look at this profile only (its id).
    pub only: Option<String>,
}

impl ProfilesRequest {
    /// The request in the arguments of the `profiles` command.
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut request = Self::default();
        let mut user_dir = None;
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            let mut value = || iter.next().cloned().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--user-dir" => user_dir = Some(PathBuf::from(value()?)),
                "--game-dir" => request.game_dir = Some(PathBuf::from(value()?)),
                "--root" => request.roots.push(PathBuf::from(value()?)),
                "--only" => request.only = Some(value()?),
                other => return Err(format!("unexpected argument {other}")),
            }
        }
        request.user_dir = user_dir.ok_or("--user-dir is needed")?;
        Ok(request)
    }
}

/// Every profile found under the request's roots, in the order they are found.
#[must_use]
pub fn read_profiles(request: &ProfilesRequest) -> Vec<ProfileReport> {
    let game = match &request.game_dir {
        Some(dir) => {
            InstalledGame::open(dir).map_err(|detail| PlanProblem::GameUnreadable { detail })
        }
        None => Err(PlanProblem::GameNotFound),
    };
    find_profiles(&request.roots)
        .into_iter()
        .filter(|found| {
            request
                .only
                .as_ref()
                .is_none_or(|only| found.profile.id.eq_ignore_ascii_case(only))
        })
        .map(|found| report(&found, &game, &request.user_dir))
        .collect()
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    for profile in read_profiles(&ProfilesRequest::parse(args)?) {
        // A profile whose paths are not Unicode cannot be said, and could not be built.
        if let Some(line) = BuilderEvent::Profile(Box::new(profile)).to_line() {
            println!("{line}");
        }
    }
    Ok(())
}

fn report(
    found: &FoundProfile,
    game: &Result<InstalledGame, PlanProblem>,
    user_dir: &Path,
) -> ProfileReport {
    let read = read_file(found);
    let plan = read
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|(path, file)| {
            let game = game.as_ref().map_err(Clone::clone)?;
            plan(game, found, path, file, user_dir)
        });
    ProfileReport {
        id: found.profile.id.clone(),
        name: found.profile.name.clone(),
        mods: read.ok().map(|(_, file)| profile_mods(&file)),
        plan,
    }
}

fn read_file(found: &FoundProfile) -> Result<(&Path, ProfileFile), PlanProblem> {
    let path = found
        .file
        .as_deref()
        .ok_or(PlanProblem::ProfileFileMissing)?;
    let file = read_profile_file(path).map_err(|error| PlanProblem::ProfileUnreadable {
        detail: error.to_string(),
    })?;
    Ok((path, file))
}

fn plan(
    game: &InstalledGame,
    found: &FoundProfile,
    path: &Path,
    file: &ProfileFile,
    user_dir: &Path,
) -> Result<BuildPlan, PlanProblem> {
    let active = game
        .plan(user_dir, &found.profile, file)
        .map_err(|detail| PlanProblem::Unmappable {
            mod_fault: detail.starts_with("the mod "),
            detail,
        })?;
    let source_map_id = active
        .source_id()
        .map_err(|detail| PlanProblem::FilesChanged { detail })?;
    Ok(BuildPlan {
        mods: active.mod_count(),
        game_dir: active.game_dir,
        module: active.module,
        source_map_id,
        profile_file: path.to_path_buf(),
    })
}

/// Whether the mod with this token is a ProMods package that carries map data, such as `promods-eu-map-v285` or
/// `promods-me-defmap-v285`. Judged by the file name ProMods ships; used for wording only, never for what gets mounted.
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

    #[test]
    fn the_arguments_say_what_to_look_at() {
        let args = |list: &[&str]| list.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
        let request = ProfilesRequest::parse(&args(&[
            "--user-dir",
            "u",
            "--root",
            "a",
            "--root",
            "b",
            "--only",
            "41",
        ]))
        .unwrap();
        assert_eq!(request.roots, [PathBuf::from("a"), PathBuf::from("b")]);
        assert_eq!(request.only.as_deref(), Some("41"));
        assert_eq!(request.game_dir, None);
        assert!(ProfilesRequest::parse(&args(&["--root", "a"])).is_err());
        assert!(ProfilesRequest::parse(&args(&["--user-dir"])).is_err());
    }
}
