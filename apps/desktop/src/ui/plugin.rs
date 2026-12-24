//! What the app says for each state of a game's plugin, on the Overview and in Settings. A pure function of the state
//! and the catalog, so the wording and its rule (which state has a button) are tested without a window.

use companion_service::PluginState;
use gpui_kit::SharedString;

use crate::i18n::{Language, tr};

/// The headline, the line under it and the button label (if any) for each plugin state. `game` names the game, or
/// both games.
pub fn plugin_text(
    game: &str,
    state: PluginState,
    t: Language,
) -> (SharedString, SharedString, Option<SharedString>) {
    match state {
        PluginState::Unknown => (
            tr!(t, "plugin_unknown"),
            tr!(t, "plugin_unknown_detail", game = game),
            None,
        ),
        PluginState::GameNotFound => (
            tr!(t, "plugin_game_not_found"),
            tr!(t, "plugin_game_not_found_detail", game = game),
            None,
        ),
        PluginState::ChosenFolderInvalid => (
            tr!(t, "plugin_folder_invalid"),
            tr!(t, "plugin_folder_invalid_detail", game = game),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_plugin_state_reads_differently_and_only_a_missing_or_old_plugin_has_a_button() {
        let t = Language::English;
        let states = [
            PluginState::Unknown,
            PluginState::GameNotFound,
            PluginState::ChosenFolderInvalid,
            PluginState::BundleMissing,
            PluginState::NotInstalled,
            PluginState::Outdated,
            PluginState::Current,
        ];
        let headlines: std::collections::HashSet<_> =
            states.iter().map(|s| plugin_text("ATS", *s, t).0).collect();
        assert_eq!(headlines.len(), states.len());
        let with_button: Vec<_> = states
            .iter()
            .filter(|s| plugin_text("ATS", **s, t).2.is_some())
            .collect();
        assert_eq!(
            with_button,
            [&PluginState::NotInstalled, &PluginState::Outdated]
        );
    }
}
