//! What the Overview says for each state of the plugin. Pure functions of the state and the catalog, so the wording
//! and its rules (which state has a button) are tested without a window.

use companion_service::{AdminStatus, PluginState};
use gpui_kit::SharedString;

use crate::i18n::Catalog;

/// The headline, the line under it and the button label (if any) for each plugin state.
pub fn plugin_text(
    state: PluginState,
    t: &Catalog,
) -> (SharedString, SharedString, Option<&'static str>) {
    let (headline, detail, action) = match state {
        PluginState::Unknown => (t.plugin_unknown, t.plugin_unknown_detail, None),
        PluginState::GameNotFound => (
            t.plugin_game_not_found,
            t.plugin_game_not_found_detail,
            None,
        ),
        PluginState::BundleMissing => (
            t.plugin_bundle_missing,
            t.plugin_bundle_missing_detail,
            None,
        ),
        PluginState::NotInstalled => (
            t.plugin_not_installed,
            t.plugin_not_installed_detail,
            Some(t.plugin_install),
        ),
        PluginState::Outdated => (
            t.plugin_outdated,
            t.plugin_outdated_detail,
            Some(t.plugin_update),
        ),
        PluginState::Current => (t.plugin_current, t.plugin_current_detail, None),
    };
    (headline.into(), detail.into(), action)
}

/// A map is ready for the profile in the game log, or for the only known profile.
pub fn map_step_text(status: &AdminStatus, t: &Catalog) -> (SharedString, &'static str, bool) {
    let profile = status
        .map_profiles
        .iter()
        .find(|profile| profile.active)
        .or_else(|| {
            if let [profile] = status.map_profiles.as_slice() {
                Some(profile)
            } else {
                None
            }
        });
    let Some(profile) = profile else {
        return if status.map_profiles.is_empty() && status.map_packages.is_empty() {
            (t.setup_map_none.into(), t.setup_map_none_detail, false)
        } else {
            (t.setup_map_choose.into(), t.setup_map_choose_detail, false)
        };
    };
    let ready = profile.map.as_ref().is_some_and(|map| {
        map.up_to_date
            && status
                .map_packages
                .iter()
                .any(|package| package.id == map.id && package.profile.id == profile.id)
    });
    if ready {
        return (
            (t.map_ready_for)(&profile.name).into(),
            t.setup_map_ready_detail,
            true,
        );
    }
    let headline = if profile.map.as_ref().is_some_and(|map| !map.up_to_date) {
        (t.setup_map_outdated_for)(&profile.name)
    } else {
        (t.setup_map_missing_for)(&profile.name)
    };
    (headline.into(), t.setup_map_none_detail, false)
}

/// The device step: how many devices are paired, and what to do about it.
pub fn device_step_text(count: usize, t: &Catalog) -> (SharedString, SharedString) {
    if count == 0 {
        (
            t.setup_device_none.into(),
            t.setup_device_none_detail.into(),
        )
    } else {
        (
            (t.setup_devices_paired)(count).into(),
            t.setup_device_ready_detail.into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    fn english() -> &'static Catalog {
        Language::English.text()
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
