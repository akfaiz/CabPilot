//! What the Overview says for each state of the plugin. Pure functions of the state and the catalog, so the wording
//! and its rules (which state has a button) are tested without a window.

use companion_service::{AdminStatus, PluginState, ProfileStatus};
use gpui_kit::SharedString;

use crate::i18n::{Language, tr};

/// The headline, the line under it and the button label (if any) for each plugin state.
pub fn plugin_text(
    state: PluginState,
    t: Language,
) -> (SharedString, SharedString, Option<SharedString>) {
    match state {
        PluginState::Unknown => (
            tr!(t, "plugin_unknown"),
            tr!(t, "plugin_unknown_detail"),
            None,
        ),
        PluginState::GameNotFound => (
            tr!(t, "plugin.game_not_found"),
            tr!(t, "plugin_game_not_found_detail"),
            None,
        ),
        PluginState::BundleMissing => (
            tr!(t, "plugin_bundle_missing"),
            tr!(t, "plugin_bundle_missing_detail"),
            None,
        ),
        PluginState::NotInstalled => (
            tr!(t, "plugin_not_installed"),
            tr!(t, "plugin_not_installed_detail"),
            Some(tr!(t, "plugin_install")),
        ),
        PluginState::Outdated => (
            tr!(t, "plugin_outdated"),
            tr!(t, "plugin_outdated_detail"),
            Some(tr!(t, "plugin_update")),
        ),
        PluginState::Current => (
            tr!(t, "plugin_current"),
            tr!(t, "plugin_current_detail"),
            None,
        ),
    }
}

/// A map is ready for the profile in the game log, or for the only known profile.
pub fn map_step_text(status: &AdminStatus, t: Language) -> (SharedString, SharedString, bool) {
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
                tr!(t, "setup_map_none_detail"),
                false,
            )
        } else {
            (
                tr!(t, "setup_map_choose"),
                tr!(t, "setup_map_choose_detail"),
                false,
            )
        };
    };
    let ready = is_ready(&profile);
    if ready {
        return (
            tr!(t, "map_ready_for", name = &profile.name),
            tr!(t, "setup_map_ready_detail"),
            true,
        );
    }
    let headline = if profile.map.as_ref().is_some_and(|map| !map.up_to_date) {
        tr!(t, "setup_map_outdated_for", name = &profile.name)
    } else {
        tr!(t, "setup_map_missing_for", name = &profile.name)
    };
    (headline, tr!(t, "setup_map_none_detail"), false)
}

/// The device step: how many devices are paired, and what to do about it.
pub fn device_step_text(count: usize, t: Language) -> (SharedString, SharedString) {
    if count == 0 {
        (
            tr!(t, "setup_device_none"),
            tr!(t, "setup_device_none_detail"),
        )
    } else {
        (
            t.count("setup_devices_paired", count as u64),
            tr!(t, "setup_device_ready_detail"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn english() -> Language {
        Language::English
    }

    #[test]
    fn with_several_profiles_and_no_game_a_current_map_still_counts() {
        let t = english();
        let profile = |id: &str, map: Option<&str>| ProfileStatus {
            id: id.into(),
            name: id.into(),
            active: false,
            mods: None,
            blocked: None,
            source_map_id: None,
            map: map.map(|map| companion_service::ProfileMap {
                id: map.into(),
                built_ms: 0,
                up_to_date: true,
                old_format: false,
            }),
        };
        let mut status = AdminStatus {
            map_profiles: vec![profile("A", None), profile("B", Some("m1"))],
            ..AdminStatus::default()
        };
        assert!(!map_step_text(&status, t).2, "the package is not published");
        status.map_packages = vec![companion_service::PublishedMap {
            old_format: false,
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
    fn each_plugin_state_reads_differently_and_only_a_missing_or_old_plugin_has_a_button() {
        let t = english();
        let states = [
            PluginState::Unknown,
            PluginState::GameNotFound,
            PluginState::BundleMissing,
            PluginState::NotInstalled,
            PluginState::Outdated,
            PluginState::Current,
        ];
        let headlines: std::collections::HashSet<_> =
            states.iter().map(|s| plugin_text(*s, t).0).collect();
        assert_eq!(headlines.len(), states.len());
        let with_button: Vec<_> = states
            .iter()
            .filter(|s| plugin_text(**s, t).2.is_some())
            .collect();
        assert_eq!(
            with_button,
            [&PluginState::NotInstalled, &PluginState::Outdated]
        );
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
