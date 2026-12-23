//! What the Maps page shows for a status: one row per profile with its button, the maps of no known profile, and
//! what to say while there is no profile. Pure, so these rules are tested without a window.

use companion_service::{
    AdminStatus, Game, MapBuildState, ProfileListing, ProfileStatus, PublishedMap,
};
use gpui_kit::SharedString;

use super::text::{can_build, profile_blocked, profile_detail};
use crate::i18n::{Language, tr};

/// One game profile's block.
pub(super) struct ProfileRow {
    pub game: Game,
    pub id: String,
    pub name: SharedString,
    /// What is known of the profile, in one line.
    pub detail: SharedString,
    /// Why a map cannot be built for it.
    pub hint: Option<SharedString>,
    pub build: BuildButton,
}

/// A profile's Build button.
pub(super) struct BuildButton {
    pub shown: SharedString,
    /// What a screen reader says, which does not see which block the button is in.
    pub spoken: SharedString,
    /// This profile's map is being built.
    pub busy: bool,
    pub enabled: bool,
    /// The one button that stands out.
    pub primary: bool,
}

/// The rows, in the order the service gives the profiles. `started` is the profile whose build was last started on
/// this page.
pub(super) fn profile_rows(
    status: &AdminStatus,
    started: Option<(Game, &str)>,
    t: Language,
) -> Vec<ProfileRow> {
    let running = status.map_build.is_running();
    let only = status.map_profiles.len() == 1;
    // Both games may have a profile of one name: then a button says aloud which game's it builds.
    let both = status
        .map_profiles
        .windows(2)
        .any(|pair| pair[0].game != pair[1].game);
    status
        .map_profiles
        .iter()
        .map(|profile| {
            let started_here = started == Some((profile.game, profile.id.as_str()));
            let spoken_name = if both {
                format!("{} ({})", profile.name, profile.game.code().to_uppercase())
            } else {
                profile.name.clone()
            };
            let (shown, spoken) =
                build_label(&status.map_build, profile, &spoken_name, started_here, t);
            // At most one button stands out: the one for the profile being played, or for the only profile, while it
            // has no current map.
            let primary = can_build(profile)
                && !profile.map.as_ref().is_some_and(|map| map.up_to_date)
                && (profile.active || only);
            ProfileRow {
                game: profile.game,
                id: profile.id.clone(),
                name: profile.name.clone().into(),
                detail: profile_detail(profile, t),
                hint: profile_blocked(profile, t),
                build: BuildButton {
                    shown,
                    spoken,
                    busy: running && started_here,
                    enabled: !running && can_build(profile),
                    primary,
                },
            }
        })
        .collect()
}

/// Whether the map belongs to no profile on the page.
pub(super) fn is_other_map(status: &AdminStatus, map: &PublishedMap) -> bool {
    !status
        .map_profiles
        .iter()
        .any(|profile| is_map_of(map, profile.game, &profile.id))
}

/// Whether the map was built for `game`'s profile `id`.
pub(super) fn is_map_of(map: &PublishedMap, game: Game, id: &str) -> bool {
    map.game.as_deref() == Some(game.code()) && map.profile.id == id
}

/// What stands where the profiles would be: a headline and, maybe, what to do. `None` when there are profiles.
pub(super) fn no_profiles_note(
    status: &AdminStatus,
    t: Language,
) -> Option<(SharedString, Option<SharedString>)> {
    if !status.map_profiles.is_empty() {
        return None;
    }
    Some(match &status.profile_listing {
        ProfileListing::Loading => (tr!(t, "profiles_loading"), None),
        ProfileListing::Ready => (
            tr!(t, "profiles_none", game = &tr!(t, "either_game")),
            Some(tr!(t, "game_user_dir_help")),
        ),
        ProfileListing::Failed(problem) => {
            let problem = t.map_build_problem(problem);
            (problem.what, Some(problem.recovery))
        }
    })
}

/// What the button says on screen and aloud. Only this profile's own map makes it "again".
fn build_label(
    state: &MapBuildState,
    profile: &ProfileStatus,
    name: &str,
    started_here: bool,
    t: Language,
) -> (SharedString, SharedString) {
    let same = |text: SharedString| (text.clone(), text);
    // A build that just finished may not be in the profile list yet.
    let just_built = matches!(
        state,
        MapBuildState::Succeeded(done)
            if done.profile == profile.name && done.game == profile.game
    );
    match state {
        MapBuildState::Running(_) if started_here => same(tr!(t, "building")),
        MapBuildState::Failed(_) if started_here => same(tr!(t, "try_again")),
        _ if just_built || profile.map.is_some() => (
            tr!(t, "build_again"),
            tr!(t, "build_again_for", name = name),
        ),
        _ => (tr!(t, "build_map"), tr!(t, "build_map_for", name = name)),
    }
}

#[cfg(test)]
mod tests {
    use companion_service::{MapBuildPhase, MapBuildProblem, ProfileMap};

    use super::*;

    fn profile(id: &str, active: bool, up_to_date: Option<bool>) -> ProfileStatus {
        ProfileStatus {
            game: Game::Ets2,
            id: id.into(),
            name: id.into(),
            active,
            mods: None,
            blocked: None,
            source_map_id: None,
            map: up_to_date.map(|up_to_date| ProfileMap {
                id: "blake3:x".into(),
                built_ms: 0,
                up_to_date,
                old_format: false,
            }),
        }
    }

    fn status(profiles: Vec<ProfileStatus>) -> AdminStatus {
        AdminStatus {
            map_profiles: profiles,
            ..AdminStatus::default()
        }
    }

    fn primary(status: &AdminStatus) -> Vec<bool> {
        profile_rows(status, None, Language::English)
            .iter()
            .map(|row| row.build.primary)
            .collect()
    }

    #[test]
    fn only_the_profile_being_played_or_the_only_one_stands_out_and_only_while_its_map_is_old() {
        assert_eq!(primary(&status(vec![profile("a", false, None)])), [true]);
        assert_eq!(
            primary(&status(vec![profile("a", false, Some(true))])),
            [false]
        );
        assert_eq!(
            primary(&status(vec![
                profile("a", true, Some(false)),
                profile("b", false, None)
            ])),
            [true, false]
        );
        assert_eq!(
            primary(&status(vec![
                profile("a", false, None),
                profile("b", false, None)
            ])),
            [false, false]
        );
    }

    #[test]
    fn a_running_build_stops_every_button_and_marks_the_one_that_started_it() {
        let mut running = status(vec![profile("a", false, None), profile("b", false, None)]);
        running.map_build = MapBuildState::Running(MapBuildPhase::Reading);
        let rows = profile_rows(&running, Some((Game::Ets2, "b")), Language::English);
        assert!(rows.iter().all(|row| !row.build.enabled));
        assert_eq!(
            rows.iter().map(|row| row.build.busy).collect::<Vec<_>>(),
            [false, true]
        );
        assert_eq!(rows[1].build.shown, "Building…");
    }

    #[test]
    fn profiles_of_one_name_in_the_two_games_are_told_apart() {
        let ats = ProfileStatus {
            game: Game::Ats,
            ..profile("a", false, None)
        };
        let mut both = status(vec![profile("a", false, None), ats]);
        both.map_build = MapBuildState::Running(MapBuildPhase::Reading);
        let rows = profile_rows(&both, Some((Game::Ats, "a")), Language::English);
        assert_eq!(
            rows.iter().map(|row| row.build.busy).collect::<Vec<_>>(),
            [false, true],
            "only the game whose build was started"
        );
        both.map_build = MapBuildState::Idle;
        let rows = profile_rows(&both, None, Language::English);
        assert_eq!(
            rows.iter()
                .map(|row| row.build.spoken.to_string())
                .collect::<Vec<_>>(),
            ["Build map for a (ETS2)", "Build map for a (ATS)"]
        );
    }

    #[test]
    fn without_profiles_the_page_says_whether_it_is_still_looking() {
        let t = Language::English;
        let note = |listing| {
            no_profiles_note(
                &AdminStatus {
                    profile_listing: listing,
                    ..AdminStatus::default()
                },
                t,
            )
            .unwrap()
            .0
        };
        assert_eq!(note(ProfileListing::Loading), tr!(t, "profiles_loading"));
        assert_eq!(
            note(ProfileListing::Ready),
            "No game profile found. Open Euro Truck Simulator 2 or American Truck Simulator and load or create a profile."
        );
        assert_eq!(
            note(ProfileListing::Failed(MapBuildProblem::GameNotFound(
                Game::Ats
            ))),
            "The American Truck Simulator installation was not found."
        );
        assert!(no_profiles_note(&status(vec![profile("a", false, None)]), t).is_none());
    }
}
