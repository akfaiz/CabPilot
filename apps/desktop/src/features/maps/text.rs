//! What the Maps page says for each state of the map build and each profile. Pure functions of the state and the
//! catalog, so the wording and its rules are tested without a window.

use companion_service::{MapBuildPhase, MapBuildState, ProfileStatus, PublishedMap};
use gpui_kit::SharedString;

use crate::i18n::Catalog;
use crate::time_text::ago;

/// One map on offer: "ETS2 europe for Ahmad, 13.8 MB, built 5 minutes ago".
/// Without `name_profile`, for a list under its profile, the name is left out.
pub fn package_line(
    package: &PublishedMap,
    now_ms: u64,
    name_profile: bool,
    t: &Catalog,
) -> SharedString {
    let game = package.game.as_deref().unwrap_or(t.map_word).to_uppercase();
    let region = package
        .module
        .as_deref()
        .map(|m| format!(" {m}"))
        .unwrap_or_default();
    let profile = if name_profile {
        (t.for_profile)(&package.profile.name)
    } else {
        String::new()
    };
    let built = ago(now_ms, package.built_ms, t)
        .map(|when| (t.built_ago)(&when))
        .unwrap_or_default();
    format!(
        "{game}{region}{profile}, {:.1} MB{built}",
        package.size_bytes as f64 / 1_000_000.0
    )
    .into()
}

/// What is known of a profile, in one line: whether it is in the game, what
/// it plays with and whether its map is current. "In the game now · 11 mods ·
/// europe · Map is up to date".
pub fn profile_detail(profile: &ProfileStatus, t: &Catalog) -> SharedString {
    let mut parts: Vec<String> = Vec::new();
    if profile.active {
        parts.push(t.profile_active.to_owned());
    }
    if let Some(mods) = &profile.mods {
        parts.push((t.profile_mods_count)(mods.mod_count));
        parts.extend(mods.module.as_ref().map(|module| {
            if mods.promods {
                (t.module_with_promods)(module)
            } else {
                module.clone()
            }
        }));
    }
    parts.push(
        match &profile.map {
            Some(map) if map.up_to_date => t.profile_map_current,
            Some(_) => t.profile_map_outdated,
            None => t.profile_map_none,
        }
        .to_owned(),
    );
    parts.join(" · ").into()
}

/// Whether a map can be built for the profile now.
pub fn can_build(profile: &ProfileStatus) -> bool {
    profile.blocked.is_none()
}

/// Why a map cannot be built for the profile, and what to do about it.
pub fn profile_blocked(profile: &ProfileStatus) -> Option<SharedString> {
    profile
        .blocked
        .as_ref()
        .map(|b| format!("{} {}", b.what, b.recovery).into())
}

/// The headline and the line under it for each state of the map build.
pub fn map_build_text(state: &MapBuildState, t: &Catalog) -> (SharedString, SharedString) {
    match state {
        MapBuildState::Idle => (t.map_none.into(), t.map_none_detail.into()),
        MapBuildState::Running(phase) => (
            match phase {
                MapBuildPhase::Starting => t.map_starting,
                MapBuildPhase::Reading => t.map_reading,
                MapBuildPhase::Tiling => t.map_tiling,
                MapBuildPhase::Publishing => t.map_publishing,
            }
            .into(),
            t.map_running_detail.into(),
        ),
        MapBuildState::Succeeded(done) => (
            (t.map_ready_for)(&done.profile).into(),
            (t.map_done_detail)(
                done.tiles,
                done.size_bytes as f64 / 1_000_000.0,
                done.mods as u32,
                done.replaced as u32,
                &done.warnings,
            )
            .into(),
        ),
        MapBuildState::Failed(problem) => (
            t.map_failed.into(),
            format!("{} {}", problem.what, problem.recovery).into(),
        ),
        MapBuildState::Canceled => (t.map_canceled.into(), t.map_canceled_detail.into()),
    }
}

#[cfg(test)]
mod tests {
    use companion_service::{MapBuildProblem, MapBuildSummary};

    use super::*;
    use crate::i18n::Language;

    fn english() -> &'static Catalog {
        Language::English.text()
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
            &MapBuildState::Failed(MapBuildProblem {
                what: "The game log was not found.".into(),
                recovery: "Start the game once.".into(),
            }),
            t,
        );
        assert_eq!(headline, "The map could not be built");
        assert_eq!(detail, "The game log was not found. Start the game once.");
    }

    #[test]
    fn each_map_on_offer_is_described() {
        let t = english();
        let map = |module: &str, size_bytes, built_ms| PublishedMap {
            id: format!("blake3:{module}{size_bytes}"),
            game: Some("ets2".into()),
            module: Some(module.into()),
            size_bytes,
            built_ms,
            profile: companion_service::ProfileRef {
                id: "41686D6164".into(),
                name: "Ahmad".into(),
            },
            source_map_id: "blake3:source".into(),
        };
        let now = 10_000_000;
        let one = [map("europe", 13_758_464, now - 300_000)];
        assert_eq!(
            package_line(&one[0], now, true, t),
            "ETS2 europe for Ahmad, 13.8 MB, built 5 minutes ago"
        );
        assert_eq!(
            package_line(&one[0], now, false, t),
            "ETS2 europe, 13.8 MB, built 5 minutes ago"
        );
        let unbuilt = map("usa", 3_000_000, 0);
        assert_eq!(
            package_line(&unbuilt, now, true, t),
            "ETS2 usa for Ahmad, 3.0 MB"
        );
    }

    fn profile(active: bool, mods: &[&str], map: Option<bool>) -> ProfileStatus {
        ProfileStatus {
            id: "41686D6164".into(),
            name: "Ahmad".into(),
            active,
            mods: (!mods.is_empty()).then(|| companion_service::ProfileMods {
                module: Some("europe".into()),
                mod_count: mods.len(),
                promods: mods.contains(&"promods"),
                mods: mods.iter().map(|m| (*m).to_owned()).collect(),
            }),
            blocked: None,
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
            "In the game now · 2 mods · europe · Map is up to date"
        );
        assert_eq!(
            detail(&profile(false, &["a"], Some(false))),
            "1 mod · europe · Map is out of date: your mods or game files changed"
        );
        assert_eq!(
            detail(&profile(false, &["a"], None)),
            "1 mod · europe · No map built yet"
        );
        assert_eq!(
            detail(&profile(false, &["promods"], None)),
            "1 mod · europe with ProMods · No map built yet"
        );
        // A profile whose file cannot be read says only what is known.
        assert_eq!(detail(&profile(false, &[], None)), "No map built yet");
    }

    #[test]
    fn a_profile_that_cannot_be_built_says_why_and_what_to_do() {
        let mut p = profile(false, &["a"], None);
        assert!(can_build(&p) && profile_blocked(&p).is_none());
        p.blocked = Some(companion_service::MapBuildProblem {
            what: "The profile Ahmad cannot be mapped: the mod x cannot be used.".into(),
            recovery: "Turn that mod off in the profile, then try again.".into(),
        });
        assert!(!can_build(&p));
        assert_eq!(
            profile_blocked(&p).unwrap(),
            "The profile Ahmad cannot be mapped: the mod x cannot be used. Turn that mod off in the profile, then try again."
        );
    }

    #[test]
    fn a_finished_build_names_the_profile_it_is_for() {
        let t = english();
        let state = |profile: &str| {
            MapBuildState::Succeeded(MapBuildSummary {
                tiles: 1,
                size_bytes: 1,
                mods: 0,
                warnings: vec![],
                replaced: 0,
                profile: profile.to_owned(),
            })
        };
        assert_eq!(
            map_build_text(&state("Ahmad"), t).0,
            "Map for Ahmad ready for your tablet"
        );
    }

    #[test]
    fn a_finished_build_reports_size_mods_replacements_and_notes() {
        let t = english();
        let done = |mods, replaced, warnings: &[&str]| {
            map_build_text(
                &MapBuildState::Succeeded(MapBuildSummary {
                    tiles: 4342,
                    size_bytes: 18_509_824,
                    mods,
                    warnings: warnings.iter().map(|w| (*w).to_owned()).collect(),
                    replaced,
                    profile: "Ahmad".into(),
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
