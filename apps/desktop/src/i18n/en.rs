//! English. The reference catalog: other languages are translated from this file.

use super::Catalog;

fn plural(count: u64, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

pub static TEXT: Catalog = Catalog {
    // The app, the sidebar and the tray
    app_name: "CabPilot Companion",
    nav_overview: "Overview",
    nav_maps: "Maps",
    nav_devices: "Devices",
    nav_settings: "Settings",
    nav_quit: "Quit",
    tray_open: "Open CabPilot",
    tray_game_status: "Game: not connected",
    tray_game_connected: "Game: connected",
    tray_game_stale: "Game: connection stale",
    tray_game_unavailable: "Game status unavailable",
    tray_quit: "Quit",
    data_folder_missing: "CabPilot couldn’t find a folder for its data.",
    data_folder_missing_recovery: "Sign in with a normal Windows account, then restart CabPilot.",
    data_folder_location: |path| format!("Data folder: {path}"),

    // Time
    just_now: "just now",
    not_seen_yet: "Not seen yet",
    minutes_ago: |n| format!("{} ago", plural(n, "minute", "minutes")),
    hours_ago: |n| format!("{} ago", plural(n, "hour", "hours")),
    days_ago: |n| format!("{} ago", plural(n, "day", "days")),
    months_ago: |n| format!("{} ago", plural(n, "month", "months")),
    paired_ago: |when| format!("Paired {when}"),
    last_seen_ago: |when| format!("Last seen {when}"),
    built_ago: |when| format!(", built {when}"),

    // Overview: the game
    game_not_connected: "Game not connected",
    game_not_connected_detail: "Start Euro Truck Simulator 2 and load your profile.",
    game_not_connected_install_detail: "Install or update the game plugin, then start Euro Truck Simulator 2.",
    game_stale: "Game connection is stale",
    game_stale_detail: "The game stopped sending data. Check that Euro Truck Simulator 2 is still running.",
    game_connected: "Game connected",
    game_connected_detail: "The game is sending your truck’s data to this PC.",
    devices_connected: |n| format!("Devices connected: {n}"),
    server_stopped: "Not ready for devices",
    server_starting: "Getting ready for devices…",
    server_running: "Ready for devices",
    map_identified: "Game map recognized",

    // Overview: the setup steps
    setup_heading: "Get ready to drive",
    setup_progress: |done, total| format!("{done} of {total} done"),
    setup_map_none: "No map ready yet",
    setup_map_none_detail: "Build a map from your game and mods so your tablet can show where you are.",
    setup_map_ready_detail: "On the tablet, open Maps and download it.",
    setup_map_action: "Go to Maps",
    setup_map_choose: "Check your profile’s map",
    setup_map_choose_detail: "CabPilot hasn’t identified your game profile. Choose the profile you drive with to check its map.",
    setup_map_missing_for: |name| format!("No map ready for {name}"),
    setup_map_outdated_for: |name| format!("Map for {name} needs rebuilding"),
    setup_device_none: "No device paired yet",
    setup_device_none_detail: "Pair your tablet or phone to see the map and your truck’s data on it.",
    setup_devices_paired: |n| plural(n as u64, "device", "devices") + " paired",
    setup_device_ready_detail: "Open CabPilot on it while the game is running.",

    // Overview: the plugin
    plugin_card_title: "Game plugin",
    plugin_unknown: "Can’t check the plugin yet",
    plugin_unknown_detail: "CabPilot hasn’t checked the Euro Truck Simulator 2 installation yet.",
    plugin_game_not_found: "Can’t find the game folder",
    plugin_game_not_found_detail: "Install Euro Truck Simulator 2 through Steam, or choose its installation folder in Settings.",
    plugin_bundle_missing: "The plugin file is missing",
    plugin_bundle_missing_detail: "cabpilot_telemetry.dll must be in the same folder as this app. Reinstall CabPilot.",
    plugin_not_installed: "Plugin not installed yet",
    plugin_not_installed_detail: "The game needs the CabPilot plugin to share your truck’s data. Close the game, then install it.",
    plugin_install: "Install plugin",
    plugin_outdated: "Plugin needs an update",
    plugin_outdated_detail: "The game has an older version of the plugin. Close the game, then update it.",
    plugin_update: "Update plugin",
    plugin_current: "Plugin installed",
    plugin_current_detail: "The game has the latest plugin.",
    plugin_installed_now_detail: "Done. Start Euro Truck Simulator 2 and the plugin loads by itself.",

    // Maps
    maps_subtitle: "Build a map of your game and mods for your tablet.",
    map_progress: |percent| format!("{percent}% done"),

    // Maps: the map package
    map_ready: "Map ready for your tablet",
    map_ready_detail: "On the tablet, open Maps and download it. Build again after you change mods.",
    maps_ready: |n| format!("{n} maps ready for your tablet"),
    build_map: "Build map",
    try_again: "Try again",
    cancel: "Cancel",
    delete_it: "Delete it",
    keep: "Keep",
    delete: "Delete",
    delete_question: "Delete this map?",
    map_word: "map",
    map_none: "No map built yet",
    map_none_detail: "Start the game and load your profile once, then close it. After that, build a map from your game and mods.",
    map_starting: "Starting the map build…",
    map_reading: "Reading the game and mod files…",
    map_tiling: "Drawing the roads…",
    map_publishing: "Checking and publishing the map…",
    map_running_detail: "This usually takes under a minute. You can keep playing while it runs.",
    map_done_detail: |tiles, megabytes, mods, replaced, warnings| {
        let mut detail = format!(
            "{tiles} tiles, {megabytes:.1} MB, {}.",
            plural(u64::from(mods), "mod", "mods")
        );
        if replaced > 0 {
            detail += &format!(
                " Replaced {} older {}.",
                replaced,
                if replaced == 1 { "map" } else { "maps" }
            );
        }
        if !warnings.is_empty() {
            detail += &format!(" Notes: {}.", warnings.join("; "));
        }
        detail
    },
    map_ready_for: |name| format!("Map for {name} ready for your tablet"),
    for_profile: |name| format!(" for {name}"),
    build_map_for: |name| format!("Build map for {name}"),
    build_again_for: |name| format!("Build again for {name}"),
    // Maps: the preview of a map on this PC
    preview: "Preview",
    preview_close: "Close preview",
    preview_zoom_in: "Zoom in",
    preview_zoom_out: "Zoom out",
    preview_fit: "Show the whole map",
    preview_loading: "Opening the map…",
    preview_label: "Map preview",
    preview_hint: "Drag to move. Scroll or press + and - to zoom.",
    preview_empty: "There is nothing to draw here. Move or zoom out.",
    map_gone: "That map is no longer on this PC.",
    preview_title: |profile| format!("Preview of the map for {profile}"),
    preview_failed: |why| format!("The map could not be opened: {why}"),

    profile_heading: "Game profile",
    profiles_none: "No game profile found. Open Euro Truck Simulator 2 and load or create a profile.",
    game_user_dir_help: "If your profile already exists in a custom location, choose the ETS2 user folder in Settings.",
    profile_active: "In the game now",
    profile_map_current: "Map is up to date",
    profile_map_outdated: "Map is out of date: your mods or game files changed",
    profile_map_none: "No map built yet",
    profile_mods_count: |n| plural(n as u64, "mod", "mods"),
    map_failed: "The map could not be built",
    map_canceled: "Map build canceled",
    map_canceled_detail: "Nothing was changed. Your earlier maps are still here.",

    // Devices
    devices_title: "Devices",
    add_device_button: "Add device",
    server_line_starting: "Getting ready…",
    server_line_stopped: "Not ready for devices",
    discovery_unavailable_label: "Automatic finding is unavailable",
    discovery_unavailable: |why| {
        format!(
            "Devices may not find this PC by themselves ({why}). Pairing with a code still works."
        )
    },
    no_devices: "No devices paired yet",
    no_devices_hint: "Pair a tablet or phone to see the map and your truck’s data on it.",
    revoke_button: "Remove",

    // Add and revoke
    add_device_title: "Add a device",
    revoke_title: |name| format!("Remove “{name}”?"),
    revoke_description: "It stops receiving your truck’s data. To use it again, you have to pair it again.",
    revoke_ok: "Remove",

    // Add a device
    step_approve: |name| format!("Allow “{name}”?"),
    step_scan: "Scan the code",
    step_paired: |name| format!("“{name}” is paired"),
    step_expired: "The code expired",
    step_not_completed: "The code wasn’t used",
    step_unavailable: "A code can’t be made",
    step_preparing: "Preparing the code",
    pairing_code_label: "Pairing code",
    pairing_qr_failed: "The code is too long to draw. Restart CabPilot and try again.",
    scan_heading: "Scan the code with your device",
    scan_instructions: "On your tablet or phone, open CabPilot and tap Scan the code. Both devices must be on the same Wi-Fi or network.",
    network_label: "Network for the code",
    network_hint: "This PC is on more than one network. Pick the one your device uses.",
    through_address: |address| format!("Through {address}"),
    firewall_hint: "Can’t connect? When Windows Firewall asks, allow CabPilot on private networks.",
    code_ends_in: |time| format!("Code ends in {time}"),
    approve_heading: |name| format!("Allow “{name}” to pair?"),
    approve_detail: |peer| {
        format!(
            "It used the code from {peer}. Allow it only if you just scanned the code on that device."
        )
    },
    approve_countdown: |time| format!("If you do nothing, it’s denied in {time}."),
    deny: "Deny",
    allow: "Allow",
    done: "Done",
    paired_detail: "Open CabPilot on it while the game is running to see your truck’s data.",
    expired_detail: "A code works for two minutes. Show a new one to try again.",
    not_completed_title: "The code wasn’t used to pair a device",
    not_completed_detail: "It was used up or withdrawn before a device was added. Show a new one to try again.",
    show_new_code: "Show a new code",
    close: "Close",
    preparing_code: "Preparing the code…",
    code_unavailable: "A code can’t be made.",

    // Settings
    settings_title: "Settings",
    settings_subtitle: "Manage CabPilot on this PC.",
    appearance_heading: "Appearance",
    theme_label: "Theme",
    theme_note: "System follows the Windows light or dark setting.",
    theme_system: "System",
    theme_light: "Light",
    theme_dark: "Dark",
    language_label: "Language",
    about_heading: "About",
    version_line: |version| format!("CabPilot Companion {version}"),
    settings_save_failed: "Your settings couldn’t be saved. They apply until you close the app.",
    game_dirs_heading: "Euro Truck Simulator 2 folders",
    game_install_heading: "Installation folder",
    game_user_dir_heading: "User folder (profiles and mods)",
    game_install_automatic: "Automatic: look in Steam libraries.",
    game_user_dir_automatic: "Automatic: look in the Windows Documents folder.",
    game_dir_restart: "After changing a folder, quit CabPilot and reopen it.",
    game_dir_choose: "Choose folder",
    game_dir_reset: "Use automatic location",
    game_install_invalid: "Choose the ETS2 installation folder that contains base.scs and bin/win_x64/eurotrucks2.exe.",
    game_user_dir_invalid: "Choose the Euro Truck Simulator 2 user folder.",
    game_dir_picker_failed: "The folder picker couldn’t open. Try again.",
    game_dir_save_failed: "CabPilot couldn’t save the folder location. The previous setting is still in use.",
};
