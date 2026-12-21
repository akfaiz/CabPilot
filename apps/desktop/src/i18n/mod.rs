//! Every word the desktop app shows, in one place per language.
//!
//! A language is one file (`en.rs`) that fills in a [`Catalog`]: plain texts are `&'static str`, and texts that
//! carry data (a name, a count, a time) are functions, so a language can order the words its own way. To add a
//! language: copy `en.rs`, translate it, add a [`Language`] variant and its `key`, `name` and `text` arms. The
//! compiler lists every field a new catalog is missing, and the tests below check that none is empty.
//!
//! The service reports what went wrong as data ([`companion_service::CommandError`] and the problem types); the words
//! for it are here too. A technical detail from the system, or from the code that read a file, is shown as it is.

use companion_service::{CommandError, MapBuildProblem, MapIdentityProblem, ServerProblem};
use gpui_kit::{App, Global};

mod en;

/// A language the app can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
}

impl Language {
    pub const ALL: [Self; 1] = [Self::English];

    /// The word kept in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Self::English => "en",
        }
    }

    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|language| language.key() == key)
            .unwrap_or_default()
    }

    /// The name in the language itself, so it is recognizable whatever the current setting.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
        }
    }

    pub const fn text(self) -> &'static Catalog {
        match self {
            Self::English => &en::TEXT,
        }
    }
}

impl Global for Language {}

/// A problem in words: what happened and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explanation {
    pub what: String,
    pub recovery: String,
}

impl std::fmt::Display for Explanation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.what, self.recovery)
    }
}

/// The catalog of the language in force. English if none was chosen (views in tests).
pub fn t(cx: &App) -> &'static Catalog {
    cx.try_global::<Language>()
        .copied()
        .unwrap_or_default()
        .text()
}

/// Make `language` the one every view reads from now on. Views redraw when asked to.
pub fn set_language(language: Language, cx: &mut App) {
    cx.set_global(language);
}

macro_rules! catalog {
    (plain: [$($plain:ident),* $(,)?], formatted: [$($formatted:ident : $kind:ty),* $(,)?]) => {
        /// All of the app's words in one language.
        pub struct Catalog {
            $(pub $plain: &'static str,)*
            $(pub $formatted: $kind,)*
        }

        impl Catalog {
            /// Every plain text with its field name, for tests.
            pub fn plain_texts(&self) -> Vec<(&'static str, &'static str)> {
                vec![$((stringify!($plain), self.$plain)),*]
            }
        }

        impl std::fmt::Debug for Catalog {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct("Catalog").finish_non_exhaustive()
            }
        }
    };
}

catalog! {
    plain: [
        // The app, the sidebar and the tray
        app_name, nav_overview, nav_maps, nav_devices, nav_settings, nav_quit,
        tray_open, tray_game_status, tray_game_connected, tray_game_stale, tray_game_unavailable, tray_quit,
        // Time
        just_now, not_seen_yet,
        // Overview: the game
        game_not_connected, game_not_connected_detail, game_stale, game_stale_detail,
        game_connected, game_connected_detail, game_not_connected_install_detail,
        server_stopped, server_starting, server_running,
        // Overview: the setup steps
        setup_heading,
        setup_map_none, setup_map_none_detail, setup_map_ready_detail, setup_map_action,
        setup_map_choose, setup_map_choose_detail,
        setup_device_none, setup_device_none_detail, setup_device_ready_detail,
        map_identified,
        // Overview: the plugin
        plugin_card_title, plugin_unknown, plugin_unknown_detail, plugin_game_not_found,
        plugin_game_not_found_detail, plugin_bundle_missing, plugin_bundle_missing_detail,
        plugin_not_installed, plugin_not_installed_detail, plugin_install, plugin_outdated,
        plugin_outdated_detail, plugin_update, plugin_current, plugin_current_detail,
        plugin_installed_now_detail,
        // Maps
        maps_subtitle,
        // Maps: the map package
        build_map, build_again, building, other_maps_heading, try_again, cancel,
        delete_it, keep, delete, delete_question,
        map_none, map_none_detail, map_starting, map_reading, map_tiling, map_publishing,
        map_running_detail, map_failed, map_canceled, map_canceled_detail, map_word,
        // Maps: the preview of a map on this PC
        preview, preview_close, preview_zoom_in, preview_zoom_out, preview_fit, preview_loading,
        preview_label, preview_hint, preview_empty, map_gone,
        // Maps: the profile a map is built for
        profiles_none, profiles_loading, profile_active, game_user_dir_help,
        profile_map_current, profile_map_outdated, profile_map_none,
        // Devices
        devices_title, add_device_button, discovery_unavailable_label, no_devices,
        no_devices_hint, revoke_button,
        server_line_starting, server_line_stopped,
        // Revoking
        add_device_title, revoke_description, revoke_ok,
        // Add a device
        step_scan, step_expired, step_not_completed, step_unavailable, step_preparing,
        pairing_code_label, pairing_qr_failed, scan_heading, scan_instructions, network_label,
        network_hint, firewall_hint, deny, allow, done,
        paired_detail, expired_detail, not_completed_title, not_completed_detail, show_new_code,
        close, preparing_code, code_unavailable,
        // Settings
        settings_title, settings_subtitle, appearance_heading, theme_label, theme_note,
        theme_system, theme_light, theme_dark, language_label, about_heading,
        settings_save_failed, game_dirs_heading, game_install_heading, game_user_dir_heading,
        game_install_automatic, game_user_dir_automatic, game_dir_restart, game_dir_choose,
        game_dir_reset, game_install_invalid, game_user_dir_invalid, game_dir_picker_failed, game_dir_save_failed,
    ],
    formatted: [
        server_problem: fn(&ServerProblem) -> Explanation,
        map_build_problem: fn(&MapBuildProblem) -> Explanation,
        map_identity_problem: fn(&MapIdentityProblem) -> Explanation,
        command_error: fn(&CommandError) -> String,
        devices_connected: fn(u32) -> String,
        setup_progress: fn(usize, usize) -> String,
        setup_map_missing_for: fn(&str) -> String,
        setup_map_outdated_for: fn(&str) -> String,
        setup_devices_paired: fn(usize) -> String,
        map_progress: fn(u8) -> String,
        minutes_ago: fn(u64) -> String,
        hours_ago: fn(u64) -> String,
        days_ago: fn(u64) -> String,
        months_ago: fn(u64) -> String,
        paired_ago: fn(&str) -> String,
        last_seen_ago: fn(&str) -> String,
        built_ago: fn(&str) -> String,
        map_done_detail: fn(u64, f64, u32, u32, &[String]) -> String,
        map_ready_for: fn(&str) -> String,
        for_profile: fn(&str) -> String,
        preview_title: fn(&str) -> String,
        preview_failed: fn(&str) -> String,
        build_map_for: fn(&str) -> String,
        build_again_for: fn(&str) -> String,
        profile_mods_count: fn(usize) -> String,
        module_with_promods: fn(&str) -> String,
        discovery_unavailable: fn(&str) -> String,
        revoke_title: fn(&str) -> String,
        step_approve: fn(&str) -> String,
        step_paired: fn(&str) -> String,
        approve_heading: fn(&str) -> String,
        approve_detail: fn(&str) -> String,
        approve_countdown: fn(&str) -> String,
        code_ends_in: fn(&str) -> String,
        through_address: fn(&str) -> String,
        version_line: fn(&str) -> String,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_words_for_every_plain_text() {
        for language in Language::ALL {
            for (name, text) in language.text().plain_texts() {
                assert!(
                    !text.trim().is_empty(),
                    "{} has no text for {name}",
                    language.key()
                );
            }
        }
    }

    #[test]
    fn a_language_is_found_by_its_key_and_keys_are_unique() {
        for language in Language::ALL {
            assert_eq!(Language::from_key(language.key()), language);
        }
        assert_eq!(Language::from_key("nonsense"), Language::default());
        let mut keys: Vec<_> = Language::ALL.iter().map(|l| l.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Language::ALL.len());
    }
}
