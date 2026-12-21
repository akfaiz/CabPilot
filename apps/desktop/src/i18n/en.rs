//! English. The reference catalog: other languages are translated from this file.

use companion_service::{
    CommandError, MapBuildProblem, MapIdentityProblem, PLUGIN_FILE, PackageCheck, PluginProblem,
    PluginStep, ServerProblem,
};

use super::{Catalog, Explanation};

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

    // What went wrong
    server_problem,
    map_build_problem,
    map_identity_problem,
    command_error,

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
    maps_subtitle: "Build a map for a game profile, then download it from Maps on your tablet. Build again after you change mods.",
    map_progress: |percent| format!("{percent}% done"),

    // Maps: the map package
    build_map: "Build map",
    build_again: "Build again",
    building: "Building…",
    other_maps_heading: "Other maps",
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

    profiles_loading: "Looking for your game profiles…",
    profiles_none: "No game profile found. Open Euro Truck Simulator 2 and load or create a profile.",
    game_user_dir_help: "If your profile already exists in a custom location, choose the ETS2 user folder in Settings.",
    profile_active: "In the game now",
    profile_map_current: "Map is up to date",
    profile_map_outdated: "Map is out of date: your mods or game files changed",
    profile_map_none: "No map built yet",
    profile_mods_count: |n| plural(n as u64, "mod", "mods"),
    module_with_promods: |module| format!("{module} with ProMods"),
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

fn explain(what: impl Into<String>, recovery: impl Into<String>) -> Explanation {
    Explanation {
        what: what.into(),
        recovery: recovery.into(),
    }
}

fn server_problem(problem: &ServerProblem) -> Explanation {
    let in_data_folder = |what: &str, recovery: &str, dir: &std::path::Path| {
        explain(what, format!("{recovery}\nData folder: {}", dir.display()))
    };
    match problem {
        ServerProblem::DataFolderMissing => explain(
            "CabPilot couldn’t find a folder for its data.",
            "Sign in with a normal Windows account, then restart CabPilot.",
        ),
        ServerProblem::IdentityDamaged { data_dir } => in_data_folder(
            "The saved server identity is damaged.",
            "Paired devices can’t be trusted with it. Remove the identity folder in CabPilot’s data folder to start over, then pair devices again.",
            data_dir,
        ),
        ServerProblem::DeviceListDamaged { data_dir } => in_data_folder(
            "The list of paired devices is damaged.",
            "Remove devices.json from CabPilot’s data folder to start with an empty list, then pair devices again.",
            data_dir,
        ),
        ServerProblem::DataFolderUnusable { data_dir } => in_data_folder(
            "CabPilot couldn’t open its data folder.",
            "Check that the data folder is accessible and writable, then restart CabPilot.",
            data_dir,
        ),
        ServerProblem::RuntimeFailed => explain(
            "CabPilot couldn’t start its companion service.",
            "Quit CabPilot and reopen it.",
        ),
        ServerProblem::NoNetwork => explain(
            "No home or office network was found.",
            "Connect this PC to Wi-Fi or Ethernet. CabPilot starts again by itself.",
        ),
        ServerProblem::PortInUse { port } => explain(
            format!("Port {port} is already in use by another program."),
            "Close the other program. CabPilot tries again by itself.",
        ),
        ServerProblem::PortDenied { port } => explain(
            format!("Windows didn’t allow CabPilot to listen on port {port}."),
            "Check your security software, then restart CabPilot.",
        ),
        ServerProblem::NetworkStartFailed { detail } => explain(
            format!("The network service couldn’t start: {detail}."),
            "CabPilot tries again by itself. If it keeps failing, restart CabPilot.",
        ),
    }
}

fn map_build_problem(problem: &MapBuildProblem) -> Explanation {
    const SAVE_PROFILE: &str = "Open the profile in the game and save, then try again.";
    const DATA_FOLDER: &str = "Check that there is free disk space and that the CabPilot data folder is writable, then build again.";
    match problem {
        MapBuildProblem::UnknownProfile => explain(
            "That profile is not known.",
            "Choose a profile from the list, then build again.",
        ),
        MapBuildProblem::ProfileNotFound { name } => explain(
            format!("The profile {name} was not found."),
            "Check the ETS2 user folder in Settings or make sure your Steam Cloud profile was downloaded.",
        ),
        MapBuildProblem::ProfileFileMissing { name } => explain(
            format!("CabPilot cannot find the file of the profile {name}."),
            "Open the profile once in the game so that it saves its files, then try again.",
        ),
        MapBuildProblem::ProfileUnreadable { name, detail } => explain(
            format!("The file of the profile {name} could not be read ({detail})."),
            SAVE_PROFILE,
        ),
        MapBuildProblem::ProfileUnmappable {
            name,
            detail,
            mod_fault,
        } => explain(
            format!(
                "The profile {name} cannot be mapped: {}.",
                detail.trim_end_matches('.')
            ),
            if *mod_fault {
                "Turn that mod off in the profile, or reinstall it, then try again."
            } else {
                SAVE_PROFILE
            },
        ),
        MapBuildProblem::GameNotFound => explain(
            "The Euro Truck Simulator 2 installation was not found.",
            "Install the game through Steam or choose its installation folder in Settings.",
        ),
        MapBuildProblem::GameUnreadable { detail } => explain(
            format!("The Euro Truck Simulator 2 installation could not be read ({detail})."),
            "Verify the game files in Steam, or check the installation folder in Settings.",
        ),
        MapBuildProblem::GameFilesChanged { detail } => explain(
            format!("The game files changed ({detail})."),
            "Build again; if it repeats, verify the game files in Steam.",
        ),
        MapBuildProblem::ProfilesUnreadable { detail } => explain(
            format!("The game profiles could not be read ({detail})."),
            "Check the ETS2 user folder in Settings. CabPilot tries again by itself.",
        ),
        MapBuildProblem::BuilderNotStarted { detail } => explain(
            format!("The map builder could not be started ({detail})."),
            "Reinstall CabPilot Companion: its program file could not be started.",
        ),
        MapBuildProblem::BuildFailed { detail } => explain(
            format!("The map build failed: {detail}"),
            "Check the ETS2 installation and user folders in Settings and make sure the profile's mods are installed.",
        ),
        MapBuildProblem::StagingNotCleared { detail } => explain(
            format!("The staging folder could not be cleared ({detail})."),
            DATA_FOLDER,
        ),
        MapBuildProblem::StagingNotCreated { detail } => explain(
            format!("The staging folder could not be created ({detail})."),
            DATA_FOLDER,
        ),
        MapBuildProblem::PackageRejected(check) => explain(
            format!(
                "The finished package did not pass the checks ({}).",
                match check {
                    PackageCheck::NoPackage => "the builder wrote no valid package",
                    PackageCheck::OtherSource => {
                        "it was built from different files than the profile and installation plan"
                    }
                    PackageCheck::OtherProfile => {
                        "it is labelled with another profile than the one asked for"
                    }
                    PackageCheck::WrongGameOrModule => "wrong game or module",
                    PackageCheck::MapId => "unexpected map id",
                    PackageCheck::Manifest => "unreadable manifest",
                }
            ),
            "Build again; if it repeats, the game files may have changed during the build.",
        ),
        MapBuildProblem::PackageNotMoved { detail } => explain(
            format!("The package could not be moved into place ({detail})."),
            "Check that the CabPilot data folder is writable, then build again.",
        ),
    }
}

fn map_identity_problem(problem: &MapIdentityProblem) -> Explanation {
    match problem {
        MapIdentityProblem::LogNotFound { path } => explain(
            format!("The game log was not found at {}.", path.display()),
            "Start Euro Truck Simulator 2 once; it writes this file when it starts. If your Documents folder was moved, the log is somewhere else.",
        ),
        MapIdentityProblem::LogBusy => {
            explain("The game was writing its log.", "Wait a few seconds.")
        }
        MapIdentityProblem::LogUnreadable { detail } => explain(
            format!("The game log could not be read ({detail})."),
            "Check that the file can be opened.",
        ),
        MapIdentityProblem::PluginOutdated => explain(
            "The game loaded an old CabPilot plugin that cannot say which map is loaded.",
            "Close the game, install the current plugin in the game's plugins folder, then start the game again.",
        ),
        MapIdentityProblem::PluginMissing => explain(
            "The game log does not show the CabPilot plugin.",
            "Check that cabpilot_telemetry.dll is in the game's plugins folder, then restart the game.",
        ),
        MapIdentityProblem::OtherSession => explain(
            "The game log is from another run of the game.",
            "Wait a few seconds. If this stays, restart the game.",
        ),
        MapIdentityProblem::NoMapLoaded => explain(
            "The game log does not show a finished map load.",
            "Wait until the game has loaded your profile. If this stays, restart the game.",
        ),
        MapIdentityProblem::UnsupportedMod { name, reason } => explain(
            format!("The mod \"{name}\" cannot be identified ({reason})."),
            "Turn it off in the game's mod manager, or reinstall it, then restart the game.",
        ),
        MapIdentityProblem::ModHasMapData { name } => explain(
            format!(
                "The mod \"{name}\" is an unpacked folder that changes the map, which is not supported yet."
            ),
            "Use the packed (.scs) version of the mod, or turn it off, then restart the game.",
        ),
        MapIdentityProblem::FilesChanged => explain(
            "A game or mod file changed after the game started.",
            "Restart the game.",
        ),
        MapIdentityProblem::Unidentified { detail } => explain(
            format!("The loaded map could not be identified ({detail})."),
            "Restart the game. If this repeats, report it.",
        ),
    }
}

fn command_error(error: &CommandError) -> String {
    match error {
        CommandError::BuildingUnavailable => "Building maps is not available.".into(),
        CommandError::DeletingUnavailable => "Deleting maps is not available.".into(),
        CommandError::PluginInstallUnavailable => "Installing the plugin is not available.".into(),
        CommandError::ServiceUnavailable(problem) => server_problem(problem).to_string(),
        CommandError::NoPairedDevices => "There are no paired devices to change.".into(),
        CommandError::NoMaps => "There are no maps to delete.".into(),
        CommandError::NoUserFolder => {
            "The ETS2 user folder is unknown. Choose it in Settings before building a map.".into()
        }
        CommandError::NetworkNotRunning => {
            "The network service isn’t running, so a device can’t pair yet. Check the server status."
                .into()
        }
        CommandError::TooManyDevices { max } => {
            format!("{max} devices are already paired. Revoke one to add another.")
        }
        CommandError::NoPairingAddress => "No PC address is available to pair with.".into(),
        CommandError::PairingCodeFailed => {
            "CabPilot couldn’t create a pairing code. Restart CabPilot and try again.".into()
        }
        CommandError::DeviceAlreadyRemoved => "That device was already removed.".into(),
        CommandError::DeviceListNotSaved => {
            "CabPilot couldn’t save the change to the device list. Check that the data folder is writable, then try again."
                .into()
        }
        CommandError::BuildAlreadyRunning => "A map build is already running.".into(),
        CommandError::BuildNotStarted { detail } => {
            format!("The map build could not be started: {detail}")
        }
        CommandError::BuildRunning => {
            "A map build is running. Wait until it finishes, then delete the map.".into()
        }
        CommandError::MapGone => "That map is no longer on this PC.".into(),
        CommandError::MapNotDeleted { detail } => format!(
            "The map could not be deleted ({detail}). A tablet may be downloading it; try again in a moment."
        ),
        CommandError::Plugin(problem) => plugin_problem(problem),
    }
}

fn plugin_problem(problem: &PluginProblem) -> String {
    let doing = |step: &PluginStep| match step {
        PluginStep::CreateFolder => "create the plugins folder",
        PluginStep::Write => "write the plugin",
        PluginStep::ReplaceOld => "replace the old plugin",
        PluginStep::PutInPlace => "put the new plugin in place",
    };
    match problem {
        PluginProblem::BundleMissing => {
            "The plugin file that comes with CabPilot is missing. Reinstall CabPilot.".into()
        }
        PluginProblem::GameNotFound => {
            "The game folder was not found. Install Euro Truck Simulator 2 through Steam or choose its installation folder in Settings."
                .into()
        }
        PluginProblem::GameRunning => {
            "Close Euro Truck Simulator 2 first: the game keeps its plugin files open while it runs."
                .into()
        }
        PluginProblem::Denied { step, dir } => format!(
            "Windows would not let CabPilot {} in {}. Close the game if it is running, or copy {PLUGIN_FILE} there yourself.",
            doing(step),
            dir.display()
        ),
        PluginProblem::Failed { step, dir, detail } => format!(
            "Could not {} in {} ({detail}).",
            doing(step),
            dir.display()
        ),
        PluginProblem::CopyMismatch => {
            "The plugin copy did not match the original and was removed. Nothing was changed.".into()
        }
        PluginProblem::InstalledMismatch => {
            "The installed plugin did not match the original, so the old one was put back. Try again, or copy the file by hand."
                .into()
        }
    }
}
