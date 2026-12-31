//! What the Maps page says for each state of the map build and each profile. Pure functions of the state and the
//! catalog, so the wording and its rules are tested without a window.

use companion_service::{MapBuildPhase, MapBuildState, MapPart, ProfileStatus, PublishedMap};
use gpui_kit::SharedString;

use crate::i18n::{Language, tr};
use crate::time_text::ago;

/// The part of the world a game's map module is, by name. A module of a mod's own goes by what the mod calls it.
fn region(module: &str, t: Language) -> SharedString {
    match module {
        "europe" => tr!(t, "region_europe"),
        "usa" => tr!(t, "region_usa"),
        other => other.to_owned().into(),
    }
}

/// A part of a map that can be left out of it, by name.
pub fn part_name(part: MapPart, t: Language) -> SharedString {
    match part {
        MapPart::Shading => tr!(t, "part_shading"),
        MapPart::Water => tr!(t, "part_water"),
        MapPart::Elevation => tr!(t, "part_elevation"),
        MapPart::Buildings => tr!(t, "part_buildings"),
    }
}

/// One map on offer: "ETS2 Europe for Alex, 13.8 MB, built 5 minutes ago", and what was left out of it if anything.
/// Without `name_profile`, for a list under its profile, the name is left out.
pub fn package_line(
    package: &PublishedMap,
    now_ms: u64,
    name_profile: bool,
    t: Language,
) -> SharedString {
    let game = package
        .game
        .as_deref()
        .map_or_else(|| tr!(t, "map_word").to_uppercase(), str::to_uppercase);
    let region = package
        .module
        .as_deref()
        .map(|module| format!(" {}", region(module, t)))
        .unwrap_or_default();
    let profile = if name_profile {
        tr!(t, "for_profile", name = &package.profile.name)
    } else {
        SharedString::default()
    };
    let built = ago(now_ms, package.built_ms, t)
        .map(|when| tr!(t, "built_ago", when = &when))
        .unwrap_or_default();
    let megabytes = t.one_decimal(package.size_bytes as f64 / 1_000_000.0);
    let left_out = if package.left_out.is_empty() {
        SharedString::default()
    } else {
        let parts: Vec<_> = (package.left_out.iter())
            .map(|part| part_name(*part, t))
            .collect();
        tr!(t, "map_left_out", parts = &parts.join(", "))
    };
    format!("{game}{region}{profile}, {megabytes} MB{built}{left_out}").into()
}

/// What is known of a profile, in one line: whether it is in the game, what
/// it plays with and whether its map is current. "In the game now · 11 mods ·
/// Europe · Map is up to date".
pub fn profile_detail(profile: &ProfileStatus, t: Language) -> SharedString {
    let mut parts: Vec<SharedString> = Vec::new();
    if profile.active {
        parts.push(tr!(t, "profile_active"));
    }
    if let Some(mods) = &profile.mods {
        parts.push(t.count("profile_mods_count", mods.mod_count as u64));
        parts.extend(mods.module.as_ref().map(|module| {
            let region = region(module, t);
            if mods.promods {
                tr!(t, "module_with_promods", module = &region)
            } else {
                region
            }
        }));
    }
    parts.push(match &profile.map {
        Some(map) if map.up_to_date => tr!(t, "profile_map_current"),
        Some(_) => tr!(t, "profile_map_outdated"),
        None => tr!(t, "profile_map_none"),
    });
    parts.join(" · ").into()
}

/// Whether a map can be built for the profile now.
pub fn can_build(profile: &ProfileStatus) -> bool {
    profile.blocked.is_none()
}

/// Why a map cannot be built for the profile, and what to do about it.
pub fn profile_blocked(profile: &ProfileStatus, t: Language) -> Option<SharedString> {
    profile
        .blocked
        .as_ref()
        .map(|problem| t.map_build_problem(problem).to_string().into())
}

/// Mods named in one sentence of a profile's block; more are only counted.
const MAX_MODS_NAMED: usize = 3;

/// Which active mods of the profile its map is built without, because they are not installed, have nothing for
/// this version of the game or cannot be read, and what that means.
pub fn profile_left_out_mods(profile: &ProfileStatus, t: Language) -> Option<SharedString> {
    let sentence = |key: &str, mods: &[String]| {
        let mut names = mods[..mods.len().min(MAX_MODS_NAMED)].join(", ");
        if mods.len() > MAX_MODS_NAMED {
            names.push_str(", …");
        }
        let form = if mods.len() == 1 { "one" } else { "other" };
        (!mods.is_empty()).then(|| tr!(t, format!("{key}.{form}"), n = mods.len(), names = &names))
    };
    let said: Vec<SharedString> = [
        sentence("profile_missing_mods", &profile.missing_mods),
        sentence("profile_outdated_mods", &profile.outdated_mods),
        sentence("profile_unreadable_mods", &profile.unreadable_mods),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!said.is_empty()).then(|| said.join(" ").into())
}

/// The headline and the line under it for each state of the map build.
pub fn map_build_text(state: &MapBuildState, t: Language) -> (SharedString, SharedString) {
    match state {
        MapBuildState::Idle => (tr!(t, "map_none"), tr!(t, "map_none_detail")),
        MapBuildState::Running(phase) => (
            match phase {
                MapBuildPhase::Starting => tr!(t, "map_starting"),
                MapBuildPhase::Reading => tr!(t, "map_reading"),
                MapBuildPhase::Tiling => tr!(t, "map_tiling"),
                MapBuildPhase::Publishing => tr!(t, "map_publishing"),
            },
            tr!(t, "map_running_detail"),
        ),
        MapBuildState::Succeeded(done) => {
            let mut detail = tr!(
                t,
                "map_done_detail",
                tiles = done.tiles,
                megabytes = t.one_decimal(done.size_bytes as f64 / 1_000_000.0),
                mods = t.count("profile_mods_count", done.mods as u64),
            )
            .to_string();
            if done.replaced > 0 {
                detail.push_str(&t.count("map_done_replaced", done.replaced as u64));
            }
            if !done.warnings.is_empty() {
                detail.push_str(&tr!(t, "map_done_notes", notes = done.warnings.join("; ")));
            }
            (tr!(t, "map_ready_for", name = &done.profile), detail.into())
        }
        MapBuildState::Failed(problem) => (
            tr!(t, "map_failed"),
            t.map_build_problem(problem).to_string().into(),
        ),
        MapBuildState::Canceled => (tr!(t, "map_canceled"), tr!(t, "map_canceled_detail")),
    }
}

#[cfg(test)]
mod tests {
    use companion_service::{Game, MapBuildProblem, MapBuildSummary};

    use super::*;

    fn english() -> Language {
        Language::English
    }

    #[test]
    fn every_state_has_a_headline_and_the_failure_says_what_to_do() {
        let t = english();
        let states = [
            MapBuildState::Idle,
            MapBuildState::Running(MapBuildPhase::Starting),
            MapBuildState::Running(MapBuildPhase::Reading),
            MapBuildState::Running(MapBuildPhase::Tiling),
            MapBuildState::Running(MapBuildPhase::Publishing),
            MapBuildState::Canceled,
        ];
        let headlines: std::collections::HashSet<_> =
            states.iter().map(|s| map_build_text(s, t).0).collect();
        assert_eq!(
            headlines.len(),
            states.len(),
            "each state reads differently"
        );

        let (headline, detail) = map_build_text(
            &MapBuildState::Failed(MapBuildProblem::GameNotFound(Game::Ets2)),
            t,
        );
        assert_eq!(headline, "The map couldn’t be built");
        assert_eq!(
            detail,
            "The Euro Truck Simulator 2 installation was not found. Install the game through Steam or choose its installation folder in Settings."
        );
    }

    #[test]
    fn each_map_on_offer_is_described() {
        let t = english();
        let map = |module: &str, size_bytes, built_ms| PublishedMap {
            complete: true,
            left_out: vec![],
            id: format!("blake3:{module}{size_bytes}"),
            game: Some("ets2".into()),
            module: Some(module.into()),
            size_bytes,
            built_ms,
            profile: companion_service::ProfileRef {
                id: "416C6578".into(),
                name: "Alex".into(),
            },
            source_map_id: "blake3:source".into(),
        };
        let now = 10_000_000;
        let one = [map("europe", 13_758_464, now - 300_000)];
        assert_eq!(
            package_line(&one[0], now, true, t),
            "ETS2 Europe for Alex, 13.8 MB, built 5 minutes ago"
        );
        assert_eq!(
            package_line(&one[0], now, false, t),
            "ETS2 Europe, 13.8 MB, built 5 minutes ago"
        );
        let unbuilt = map("usa", 3_000_000, 0);
        assert_eq!(
            package_line(&unbuilt, now, true, t),
            "ETS2 USA for Alex, 3.0 MB"
        );
    }

    fn profile(active: bool, mods: &[&str], map: Option<bool>) -> ProfileStatus {
        ProfileStatus {
            game: Game::Ets2,
            id: "416C6578".into(),
            name: "Alex".into(),
            active,
            mods: (!mods.is_empty()).then(|| companion_service::ProfileMods {
                module: Some("europe".into()),
                mod_count: mods.len(),
                promods: mods.contains(&"promods"),
                mods: mods.iter().map(|m| (*m).to_owned()).collect(),
            }),
            blocked: None,
            missing_mods: Vec::new(),
            outdated_mods: Vec::new(),
            unreadable_mods: Vec::new(),
            source_map_id: None,
            map: map.map(|up_to_date| companion_service::ProfileMap {
                id: "blake3:x".into(),
                built_ms: 0,
                up_to_date,
            }),
        }
    }

    #[test]
    fn a_profile_says_where_it_is_what_it_plays_with_and_whether_its_map_is_current() {
        let t = english();
        let detail = |p: &ProfileStatus| profile_detail(p, t).to_string();
        assert_eq!(
            detail(&profile(true, &["a", "b"], Some(true))),
            "In the game now · 2 mods · Europe · Map is up to date"
        );
        assert_eq!(
            detail(&profile(false, &["a"], Some(false))),
            "1 mod · Europe · Map is out of date: your mods, the game or CabPilot changed"
        );
        assert_eq!(
            detail(&profile(false, &["a"], None)),
            "1 mod · Europe · No map built yet"
        );
        assert_eq!(
            detail(&profile(false, &["promods"], None)),
            "1 mod · Europe with ProMods · No map built yet"
        );
        // A profile whose file cannot be read says only what is known.
        assert_eq!(detail(&profile(false, &[], None)), "No map built yet");
    }

    #[test]
    fn a_profile_that_cannot_be_built_says_why_and_what_to_do() {
        let mut p = profile(false, &["a"], None);
        let t = english();
        assert!(can_build(&p) && profile_blocked(&p, t).is_none());
        p.blocked = Some(MapBuildProblem::ProfileUnmappable {
            name: "Alex".into(),
            detail: "the mod x cannot be used.".into(),
            mod_fault: true,
        });
        assert!(!can_build(&p));
        assert_eq!(
            profile_blocked(&p, t).unwrap(),
            "The profile Alex can’t be mapped: the mod x cannot be used. Turn that mod off in the profile, or reinstall it, then try again."
        );
    }

    #[test]
    fn a_profile_names_the_mods_its_map_is_built_without() {
        let t = english();
        let mut p = profile(false, &["a"], None);
        assert_eq!(profile_left_out_mods(&p, t), None);
        p.missing_mods = vec!["Air Freshener".into()];
        assert!(can_build(&p));
        assert_eq!(
            profile_left_out_mods(&p, t).unwrap(),
            "Air Freshener is turned on in this profile but not installed, so the map is built without it. Install it again, or turn it off in the game’s Mod Manager."
        );
        p.missing_mods = ["a", "b", "c", "d"].map(String::from).to_vec();
        assert_eq!(
            profile_left_out_mods(&p, t).unwrap(),
            "4 mods are turned on in this profile but not installed, so the map is built without them: a, b, c, …. Install them again, or turn them off in the game’s Mod Manager."
        );
        p.missing_mods.truncate(1);
        p.unreadable_mods = vec!["Locked".into()];
        assert!(can_build(&p));
        assert_eq!(
            profile_left_out_mods(&p, t).unwrap(),
            "a is turned on in this profile but not installed, so the map is built without it. Install it again, or turn it off in the game’s Mod Manager. Locked can’t be read, so the map is built without it. If it is a map mod, roads can be missing or wrong."
        );
    }

    #[test]
    fn a_profile_names_the_workshop_mods_that_do_not_fit_the_game() {
        let mut p = profile(false, &["a"], None);
        p.outdated_mods = vec!["Old skin".into()];
        assert!(can_build(&p));
        assert_eq!(
            profile_left_out_mods(&p, english()).unwrap(),
            "Old skin has no files for this version of the game, so the map is built without it. If it is a map mod, roads can be missing or wrong."
        );
    }

    #[test]
    fn a_build_that_fails_on_a_mod_names_it_and_says_what_to_do() {
        let failed = MapBuildState::Failed(MapBuildProblem::ModUnreadable {
            name: "Locked".into(),
            detail: "x is encrypted".into(),
        });
        assert_eq!(
            map_build_text(&failed, english()).1,
            "The map needs a file of the mod Locked that can’t be read (x is encrypted). The mod may be encrypted or damaged. Install it again, or turn it off in the game’s Mod Manager, then build again."
        );
    }

    #[test]
    fn a_finished_build_names_the_profile_it_is_for() {
        let t = english();
        let state = |profile: &str| {
            MapBuildState::Succeeded(MapBuildSummary {
                game: Game::Ets2,
                tiles: 1,
                size_bytes: 1,
                mods: 0,
                warnings: vec![],
                replaced: 0,
                profile: profile.to_owned(),
            })
        };
        assert_eq!(
            map_build_text(&state("Alex"), t).0,
            "Map for Alex ready to download"
        );
    }

    #[test]
    fn a_finished_build_reports_size_mods_replacements_and_notes() {
        let t = english();
        let done = |mods, replaced, warnings: &[&str]| {
            map_build_text(
                &MapBuildState::Succeeded(MapBuildSummary {
                    game: Game::Ets2,
                    tiles: 4342,
                    size_bytes: 18_509_824,
                    mods,
                    warnings: warnings.iter().map(|w| (*w).to_owned()).collect(),
                    replaced,
                    profile: "Alex".into(),
                }),
                t,
            )
            .1
        };
        assert_eq!(done(24, 0, &[]), "4342 tiles, 18.5 MB, 24 mods.");
        assert_eq!(
            done(1, 1, &[]),
            "4342 tiles, 18.5 MB, 1 mod. Replaced 1 older map."
        );
        assert_eq!(
            done(0, 2, &["a", "b"]),
            "4342 tiles, 18.5 MB, 0 mods. Replaced 2 older maps. Notes: a; b."
        );
    }
}
