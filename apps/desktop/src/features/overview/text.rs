//! What the Overview's setup steps say and when each is finished. Pure functions of the status and the catalog, so
//! these rules are tested without a window.

use companion_service::{AdminStatus, Game, PluginState, ProfileStatus};
use gpui_kit::SharedString;

use crate::i18n::{Language, tr};

/// The games the Overview speaks of: those installed on this PC or given a folder in Settings, or both when there
/// is neither.
pub fn shown_games(status: &AdminStatus) -> Vec<Game> {
    let installed: Vec<_> = Game::ALL
        .into_iter()
        .filter(|game| {
            !matches!(
                status.plugins.get(*game),
                PluginState::Unknown | PluginState::GameNotFound
            )
        })
        .collect();
    if installed.is_empty() {
        Game::ALL.to_vec()
    } else {
        installed
    }
}

/// Whether the setup still waits for something about `game`'s plugin. A game that has none is left alone once the
/// other one has it: who owns both games may drive only one.
pub fn plugin_needed(status: &AdminStatus, game: Game) -> bool {
    match status.plugins.get(game) {
        PluginState::Current => false,
        PluginState::NotInstalled => games_with_plugin(status).is_empty(),
        PluginState::Unknown
        | PluginState::GameNotFound
        | PluginState::ChosenFolderInvalid
        | PluginState::BundleMissing
        | PluginState::Outdated => true,
    }
}

/// The games that have a CabPilot plugin, of whatever version.
pub fn games_with_plugin(status: &AdminStatus) -> Vec<Game> {
    Game::ALL
        .into_iter()
        .filter(|game| {
            matches!(
                status.plugins.get(*game),
                PluginState::Current | PluginState::Outdated
            )
        })
        .collect()
}

/// One of the three things to set up, in the order they are done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Plugin,
    Map,
    Device,
}

impl Step {
    pub const ALL: [Self; 3] = [Self::Plugin, Self::Map, Self::Device];

    pub fn done(self, status: &AdminStatus, t: Language) -> bool {
        match self {
            Self::Plugin => !shown_games(status)
                .into_iter()
                .any(|game| plugin_needed(status, game)),
            Self::Map => map_step_text(status, t).2,
            Self::Device => !status.devices.is_empty(),
        }
    }

    /// The step whose button stands out: the first unfinished one that has a button. A missing game folder has none.
    pub fn next(status: &AdminStatus, t: Language) -> Option<Self> {
        Self::ALL.into_iter().find(|step| {
            !step.done(status, t)
                && (*step != Self::Plugin
                    || Game::ALL.into_iter().any(|game| {
                        plugin_needed(status, game)
                            && matches!(
                                status.plugins.get(game),
                                PluginState::NotInstalled | PluginState::Outdated
                            )
                    }))
        })
    }
}

/// The one game by its name, or "ETS2 or ATS" spelled out when there are two.
pub fn games_name(games: &[Game], t: Language) -> SharedString {
    match games {
        [game] => game.name().into(),
        _ => tr!(t, "either_game"),
    }
}

/// The map step: a map is ready for the profile in the game log, or for the only known profile. A step that is done
/// needs no explanation.
pub fn map_step_text(
    status: &AdminStatus,
    t: Language,
) -> (SharedString, Option<SharedString>, bool) {
    let is_ready = |profile: &&ProfileStatus| {
        profile.map.as_ref().is_some_and(|map| {
            map.up_to_date
                && status
                    .map_packages
                    .iter()
                    .any(|package| package.id == map.id && package.profile.id == profile.id)
        })
    };
    // With several profiles and no game to say which one is driven, a current map still counts.
    let profile = status
        .map_profiles
        .iter()
        .find(|profile| profile.active)
        .or(match status.map_profiles.as_slice() {
            [profile] => Some(profile),
            profiles => profiles.iter().find(is_ready),
        });
    let Some(profile) = profile else {
        return if status.map_profiles.is_empty() && status.map_packages.is_empty() {
            (
                tr!(t, "setup_map_none"),
                Some(tr!(t, "setup_map_none_detail")),
                false,
            )
        } else {
            (
                tr!(t, "setup_map_choose"),
                Some(tr!(t, "setup_map_choose_detail")),
                false,
            )
        };
    };
    // Both games may have a profile of one name: say which, when both are listed.
    let both = status
        .map_profiles
        .iter()
        .any(|other| other.game != profile.game);
    let name = if both {
        format!("{} ({})", profile.name, profile.game.code().to_uppercase())
    } else {
        profile.name.clone()
    };
    let ready = is_ready(&profile);
    if ready {
        return (tr!(t, "map_ready_for", name = &name), None, true);
    }
    let headline = if profile.map.as_ref().is_some_and(|map| !map.up_to_date) {
        tr!(t, "setup_map_outdated_for", name = &name)
    } else {
        tr!(t, "setup_map_missing_for", name = &name)
    };
    (headline, Some(tr!(t, "setup_map_none_detail")), false)
}

/// The device step: how many devices are paired, and what to do about it.
pub fn device_step_text(count: usize, t: Language) -> (SharedString, Option<SharedString>) {
    if count == 0 {
        (
            tr!(t, "setup_device_none"),
            Some(tr!(t, "setup_device_none_detail")),
        )
    } else {
        (t.count("setup_devices_paired", count as u64), None)
    }
}

#[cfg(test)]
mod tests {
    use companion_service::Plugins;

    use super::*;

    fn english() -> Language {
        Language::English
    }

    fn with_plugins(ets2: PluginState, ats: PluginState) -> AdminStatus {
        AdminStatus {
            plugins: Plugins { ets2, ats },
            ..AdminStatus::default()
        }
    }

    #[test]
    fn one_game_with_the_plugin_is_enough_unless_the_other_needs_mending() {
        let t = english();
        let done = |ets2, ats| Step::Plugin.done(&with_plugins(ets2, ats), t);
        assert!(done(PluginState::Current, PluginState::NotInstalled));
        assert!(done(PluginState::GameNotFound, PluginState::Current));
        assert!(!done(PluginState::NotInstalled, PluginState::NotInstalled));
        assert!(!done(PluginState::Current, PluginState::Outdated));
        assert!(!done(
            PluginState::Current,
            PluginState::ChosenFolderInvalid
        ));
        assert!(!done(PluginState::Unknown, PluginState::Unknown));
    }

    #[test]
    fn the_step_that_stands_out_is_the_first_with_something_to_press() {
        let t = english();
        let next = |ets2, ats| Step::next(&with_plugins(ets2, ats), t);
        assert_eq!(
            next(PluginState::NotInstalled, PluginState::NotInstalled),
            Some(Step::Plugin)
        );
        assert_eq!(
            next(PluginState::Current, PluginState::NotInstalled),
            Some(Step::Map)
        );
        // Nothing to press for the plugin here: the folder is chosen in Settings.
        assert_eq!(
            next(PluginState::ChosenFolderInvalid, PluginState::GameNotFound),
            Some(Step::Map)
        );
    }

    #[test]
    fn with_several_profiles_and_no_game_a_current_map_still_counts() {
        let t = english();
        let profile = |id: &str, map: Option<&str>| ProfileStatus {
            game: Game::Ets2,
            id: id.into(),
            name: id.into(),
            active: false,
            mods: None,
            blocked: None,
            missing_mods: Vec::new(),
            outdated_mods: Vec::new(),
            unreadable_mods: Vec::new(),
            source_map_id: None,
            map: map.map(|map| companion_service::ProfileMap {
                id: map.into(),
                built_ms: 0,
                up_to_date: true,
            }),
        };
        let mut status = AdminStatus {
            map_profiles: vec![profile("A", None), profile("B", Some("m1"))],
            ..AdminStatus::default()
        };
        assert!(!map_step_text(&status, t).2, "the package is not published");
        status.map_packages = vec![companion_service::PublishedMap {
            complete: true,
            left_out: vec![],
            id: "m1".into(),
            game: None,
            module: None,
            size_bytes: 1,
            built_ms: 0,
            profile: companion_service::ProfileRef {
                id: "B".into(),
                name: "B".into(),
            },
            source_map_id: "s".into(),
        }];
        assert!(map_step_text(&status, t).2);
    }

    #[test]
    fn only_installed_games_are_spoken_of_and_both_when_neither_is_known() {
        let t = english();
        let status = |ets2, ats| AdminStatus {
            plugins: companion_service::Plugins { ets2, ats },
            ..AdminStatus::default()
        };
        let none = status(PluginState::Unknown, PluginState::GameNotFound);
        assert_eq!(shown_games(&none), Game::ALL);
        assert_eq!(
            games_name(&shown_games(&none), t),
            "Euro Truck Simulator 2 or American Truck Simulator"
        );
        let ats = status(PluginState::GameNotFound, PluginState::NotInstalled);
        assert_eq!(shown_games(&ats), [Game::Ats]);
        assert_eq!(
            games_name(&shown_games(&ats), t),
            "American Truck Simulator"
        );
        let both = status(PluginState::Current, PluginState::Outdated);
        assert_eq!(shown_games(&both), Game::ALL);
        // A chosen folder that no longer holds the game is a thing to fix, whatever the other game's state.
        let moved = status(PluginState::ChosenFolderInvalid, PluginState::Current);
        assert_eq!(shown_games(&moved), Game::ALL);
    }

    #[test]
    fn the_map_and_device_steps_say_what_is_left_to_do() {
        let t = english();
        assert_eq!(
            map_step_text(&AdminStatus::default(), t).0,
            "No map ready yet"
        );
        assert_eq!(device_step_text(0, t).0, "No device paired yet");
        assert_eq!(device_step_text(1, t).0, "1 device paired");
        assert_eq!(device_step_text(2, t).0, "2 devices paired");
    }
}
