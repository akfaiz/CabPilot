//! What the Maps page shows for a status: which game each thing belongs to, one row per profile with its button, the
//! maps of no known profile, and what to say while there is no profile. Pure, so these rules are tested without a
//! window.

use companion_service::{
    AdminStatus, Game, MapBuildState, ProfileListing, ProfileStatus, PublishedMap,
};
use gpui_kit::SharedString;

use super::text::{can_build, profile_blocked, profile_detail, profile_left_out_mods};
use crate::i18n::{Language, tr};

/// One game profile's block.
pub(super) struct ProfileRow {
    pub game: Game,
    pub id: String,
    pub name: SharedString,
    /// What is known of the profile, in one line.
    pub detail: SharedString,
    /// Why a map cannot be built for it, or which mods it is built without.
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
    status
        .map_profiles
        .iter()
        .map(|profile| {
            let started_here = started == Some((profile.game, profile.id.as_str()));
            let spoken_name = name_among(status, profile);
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
                hint: profile_blocked(profile, t).or_else(|| profile_left_out_mods(profile, t)),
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

/// The games in the order of their sections: the one that runs first.
pub(super) fn games_in_order(status: &AdminStatus) -> [Game; 2] {
    let mut games = Game::ALL;
    games.sort_by_key(|game| status.connected_game != Some(*game));
    games
}

/// The profile's name, with its game when both have profiles: they may have one of the same name.
fn name_among(status: &AdminStatus, profile: &ProfileStatus) -> String {
    if status
        .map_profiles
        .iter()
        .any(|other| other.game != profile.game)
    {
        format!("{} ({})", profile.name, profile.game.code().to_uppercase())
    } else {
        profile.name.clone()
    }
}

/// The name of the profile whose map is being built, if `started`, the one last asked for here, is on the page.
pub(super) fn building_name(status: &AdminStatus, started: Option<(Game, &str)>) -> Option<String> {
    let (game, id) = started.filter(|_| status.map_build.is_running())?;
    status
        .map_profiles
        .iter()
        .find(|profile| profile.game == game && profile.id == id)
        .map(|profile| name_among(status, profile))
}

/// Whether the map belongs to no profile on the page.
pub(super) fn is_other_map(status: &AdminStatus, map: &PublishedMap) -> bool {
    !status
        .map_profiles
        .iter()
        .any(|profile| is_map_of(map, profile.game, &profile.id))
}

/// The game the map was built for, or none if its manifest names no game known here.
pub(super) fn game_of(map: &PublishedMap) -> Option<Game> {
    Game::ALL
        .into_iter()
        .find(|game| map.game.as_deref() == Some(game.code()))
}

/// Whether the map was built for `game`'s profile `id`.
pub(super) fn is_map_of(map: &PublishedMap, game: Game, id: &str) -> bool {
    game_of(map) == Some(game) && map.profile.id == id
}

/// Something the page says in place of profiles it cannot list.
pub(super) struct ProfilesNote {
    pub id: &'static str,
    /// The game it is about, whose section it belongs in; none when it is about both.
    pub game: Option<Game>,
    pub headline: SharedString,
    pub detail: Option<SharedString>,
    /// The game whose folders in Settings can put it right.
    pub folders: Option<Game>,
}

/// Why profiles are not listed: a note for each game whose profiles could not be read and has none to show from an
/// earlier reading, whatever the other game has; else one note while there are no profiles at all.
pub(super) fn profiles_notes(status: &AdminStatus, t: Language) -> Vec<ProfilesNote> {
    let empty = status.map_profiles.is_empty();
    match &status.profile_listing {
        ProfileListing::Failed(failed) => failed
            .iter()
            .filter(|(game, _)| !status.map_profiles.iter().any(|p| p.game == *game))
            .map(|(game, problem)| {
                let in_settings = Language::is_fixed_in_settings(problem);
                let problem = t.map_build_problem(problem);
                ProfilesNote {
                    folders: in_settings.then_some(*game),
                    game: Some(*game),
                    id: match game {
                        Game::Ets2 => "no-profiles-ets2",
                        Game::Ats => "no-profiles-ats",
                    },
                    headline: problem.what,
                    detail: Some(problem.recovery),
                }
            })
            .collect(),
        ProfileListing::Loading if empty => vec![ProfilesNote {
            id: "no-profiles",
            game: None,
            headline: tr!(t, "profiles_loading"),
            detail: None,
            folders: None,
        }],
        ProfileListing::Ready if empty => vec![ProfilesNote {
            id: "no-profiles",
            game: None,
            headline: tr!(t, "profiles_none", game = &tr!(t, "either_game")),
            detail: Some(tr!(t, "game_user_dir_help")),
            folders: Some(Game::Ets2),
        }],
        ProfileListing::Loading | ProfileListing::Ready => Vec::new(),
    }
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
            missing_mods: Vec::new(),
            outdated_mods: Vec::new(),
            unreadable_mods: Vec::new(),
            source_map_id: None,
            map: up_to_date.map(|up_to_date| ProfileMap {
                id: "blake3:x".into(),
                built_ms: 0,
                up_to_date,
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
    fn the_game_that_runs_comes_first() {
        let mut status = status(Vec::new());
        assert_eq!(games_in_order(&status), [Game::Ets2, Game::Ats]);
        status.connected_game = Some(Game::Ats);
        assert_eq!(games_in_order(&status), [Game::Ats, Game::Ets2]);
        status.connected_game = Some(Game::Ets2);
        assert_eq!(games_in_order(&status), [Game::Ets2, Game::Ats]);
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
    fn a_map_belongs_to_the_game_its_manifest_names() {
        let map = |game: Option<&str>| PublishedMap {
            complete: true,
            left_out: vec![],
            id: "blake3:x".into(),
            game: game.map(Into::into),
            module: None,
            size_bytes: 1,
            built_ms: 0,
            profile: companion_service::ProfileRef {
                id: "a".into(),
                name: "a".into(),
            },
            source_map_id: "blake3:source".into(),
        };
        assert_eq!(game_of(&map(Some("ets2"))), Some(Game::Ets2));
        assert_eq!(game_of(&map(Some("ats"))), Some(Game::Ats));
        assert_eq!(game_of(&map(Some("other"))), None);
        assert_eq!(game_of(&map(None)), None);
        // A profile of the same id in the other game is another profile.
        let ets2 = status(vec![profile("a", false, None)]);
        assert!(!is_other_map(&ets2, &map(Some("ets2"))));
        assert!(is_other_map(&ets2, &map(Some("ats"))));
    }

    #[test]
    fn without_profiles_the_page_says_whether_it_is_still_looking() {
        let t = Language::English;
        let notes = |listing, profiles| {
            profiles_notes(
                &AdminStatus {
                    profile_listing: listing,
                    ..status(profiles)
                },
                t,
            )
            .into_iter()
            .map(|note| (note.game, note.headline.to_string()))
            .collect::<Vec<_>>()
        };
        assert_eq!(
            notes(ProfileListing::Loading, vec![]),
            [(None, tr!(t, "profiles_loading").to_string())]
        );
        assert_eq!(
            notes(ProfileListing::Ready, vec![]),
            [(
                None,
                "No game profile found. Open Euro Truck Simulator 2 or American Truck Simulator and load or create a profile."
                    .to_owned()
            )]
        );
        let unreadable = |game| {
            let detail = "stopped".to_owned();
            (game, MapBuildProblem::ProfilesUnreadable { detail })
        };
        // Each game that failed is named, beside the profiles of one that did not.
        let both = notes(
            ProfileListing::Failed(vec![unreadable(Game::Ets2), unreadable(Game::Ats)]),
            vec![],
        );
        assert_eq!(both.len(), 2);
        let ets2 = || vec![profile("a", false, None)];
        let ats = notes(ProfileListing::Failed(vec![unreadable(Game::Ats)]), ets2());
        assert_eq!(ats, both[1..]);
        assert_eq!(ats[0].0, Some(Game::Ats));
        // The profiles of an earlier reading are still listed: nothing to say.
        assert!(notes(ProfileListing::Failed(vec![unreadable(Game::Ets2)]), ets2()).is_empty());
        assert!(notes(ProfileListing::Ready, ets2()).is_empty());
    }
}
