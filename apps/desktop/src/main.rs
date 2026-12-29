#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Composition root of the CabPilot desktop manager.
//!
//! Owns the GPUI application, the single-instance guard, the tray icon and the
//! main window lifecycle. The exit dialog can quit the app or close the window
//! while keeping the service in the tray. Closing the window frees its GPU
//! resources while a game is running, and "Open CabPilot" creates it again.
//!
//! It also starts the companion service (the LAN server for paired devices).
//! The service keeps running while the window is closed to the tray. When a
//! device asks to pair, the window opens by itself, because the request can
//! only be answered there.

use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use cabpilot_desktop::i18n;
use cabpilot_desktop::platform::game_mode::{self, InGameMode};
use cabpilot_desktop::platform::single_instance::{self, Acquired};
use cabpilot_desktop::platform::tray::{Tray, TrayCommand};
use cabpilot_desktop::platform::{
    lower_priority, program_to_restart, restart_requested, take_quit_request, update_target,
};
use cabpilot_desktop::settings::{
    self, FolderKind, GameFolder, RunningFolders, Settings, SettingsDir,
};
use cabpilot_desktop::shell::Shell;
use cabpilot_desktop::ui::{theme, title_bar};
use companion_service::{
    AdminApi, CompanionService, ServerProblem, ServiceConfig, UnavailableService, paths,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Global, QuitMode, TaskExt as _, TitlebarOptions,
    WindowBounds, WindowOptions, px, size,
};

/// How often the shell drains tray and activation commands. Both are rare user
/// actions, so a coarse interval keeps idle overhead negligible.
const SHELL_POLL: Duration = Duration::from_millis(100);

fn main() -> std::process::ExitCode {
    // The service starts this program again as the map builder. It
    // must be the first thing: no window, no single-instance guard, no service.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some(companion_service::MAP_BUILD_FLAG) {
        lower_priority();
        return map_build::main_with_args(&args[1..]);
    }
    run_app();
    std::process::ExitCode::SUCCESS
}

fn run_app() {
    // First, because it may only run while there is one thread.
    let game_mode = game_mode::prepare();
    let instance = match single_instance::acquire() {
        Ok(Acquired::Primary(instance)) => Some(instance),
        Ok(Acquired::Secondary) => return, // the running instance was asked to show itself
        Err(error) => {
            eprintln!("cabpilot: single-instance guard unavailable ({error}); continuing");
            None
        }
    };

    let (data_dir, loopback) = data_location();
    let settings = data_dir
        .as_deref()
        .map_or_else(Settings::default, Settings::load);
    let api = start_service(&settings, data_dir.clone(), loopback);

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        // Keeping CabPilot in the tray must not quit GPUI with the last window.
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);

            // The choices of the last run: language, then colours (the window follows them once it opens).
            i18n::set_language(settings.language, cx);
            cx.set_global(settings.clone());
            cx.set_global(RunningFolders::of(&settings));
            cx.set_global(InGameMode(game_mode));
            if let Some(dir) = data_dir {
                cx.set_global(SettingsDir(dir));
            }
            theme::set(settings.theme, None, cx);

            let tray = match Tray::new(settings.language, api.game_connection()) {
                Ok(tray) => Some(tray),
                Err(error) => {
                    eprintln!("cabpilot: tray unavailable ({error})");
                    None
                }
            };
            let tray_available = tray.is_some();

            show_main_window(cx, &api, tray_available, game_mode);

            cx.on_window_closed(move |cx, _window_id| {
                if !tray_available && cx.windows().is_empty() {
                    cabpilot_desktop::platform::request_quit();
                }
            })
            .detach();

            cx.spawn(async move |cx| {
                let (mut instance, mut tray) = (instance, tray);
                let mut last_prompt: Option<u64> = None;
                loop {
                    cx.background_executor().timer(SHELL_POLL).await;

                    let mut open = instance
                        .as_ref()
                        .is_some_and(|instance| instance.take_activations() > 0);
                    let mut quit = take_quit_request();
                    if let Some(tray) = &mut tray {
                        let language = cx.read_global(|language: &i18n::Language, _| *language);
                        tray.update(language, api.game_connection());
                        for command in tray.take_commands() {
                            match command {
                                TrayCommand::Open => open = true,
                                TrayCommand::Quit => quit = true,
                            }
                        }
                    }

                    // A new pairing request needs the administrator, even with the window closed.
                    let prompt = api.pending_approval_id();
                    if prompt.is_some() && prompt != last_prompt {
                        open = true;
                    }
                    last_prompt = prompt;

                    // A newer version was downloaded at the administrator's wish and waits for this one to close.
                    let update = api.ready_update();
                    if quit || update.is_some() {
                        // Remove the icon and release the instance name before
                        // the process exits so no ghost icon is left behind.
                        drop(tray.take());
                        drop(instance.take());
                        // Withdraw the network announcement so devices see the PC leave at once.
                        api.shutdown();
                        // If the update does not start, this version comes back.
                        let restart = restart_requested() || update.is_some();
                        let updating = update.is_some_and(|update| {
                            Command::new(&update.program)
                                .args(&update.arguments)
                                .spawn()
                                .inspect_err(|error| {
                                    eprintln!("cabpilot: could not start the update ({error})");
                                })
                                .is_ok()
                        });
                        if restart
                            && !updating
                            && let Err(error) = program_to_restart()
                                .and_then(|program| Command::new(program).spawn())
                        {
                            eprintln!("cabpilot: could not start again ({error})");
                        }
                        cx.update(|cx| cx.quit());
                        break;
                    }
                    if open {
                        let api = Arc::clone(&api);
                        cx.update(move |cx| {
                            show_main_window(cx, &api, tray_available, game_mode);
                        });
                    }
                }
            })
            .detach();
        });
}

/// Where the app keeps its data, and whether the service may stay off the network. Development runs with the UI
/// driver keep their data in a folder of their own and never open the network. Ordinary builds ignore both
/// variables.
fn data_location() -> (Option<std::path::PathBuf>, bool) {
    #[cfg(feature = "driver")]
    return (
        std::env::var_os("CABPILOT_DATA_DIR")
            .map(std::path::PathBuf::from)
            .or_else(paths::default_data_dir),
        std::env::var_os("CABPILOT_LOOPBACK_ONLY").is_some(),
    );
    #[cfg(not(feature = "driver"))]
    (paths::default_data_dir(), false)
}

/// Start the companion service. If it cannot start, the window still opens and says why.
fn start_service(
    settings: &Settings,
    data_dir: Option<std::path::PathBuf>,
    loopback: bool,
) -> Arc<dyn AdminApi> {
    let Some(data_dir) = data_dir else {
        return Arc::new(UnavailableService::new(ServerProblem::DataFolderMissing));
    };
    let mut config = ServiceConfig::new(data_dir.clone());
    for folder in GameFolder::ALL {
        let chosen = folder.path(settings).clone();
        config = match folder.kind {
            FolderKind::Installation => match chosen {
                Some(path) => config.game_dir(folder.game, path),
                None => config,
            },
            FolderKind::UserData => match chosen
                .or_else(|| cabpilot_desktop::platform::default_game_user_dir(folder.game))
            {
                Some(path) => config.game_user_dir(folder.game, path),
                None => config,
            },
        };
    }
    if let Some(target) = update_target() {
        config = config.update_target(target);
    }
    if loopback {
        config = config.loopback_only();
    }
    match CompanionService::start(config) {
        Ok(service) => Arc::new(service),
        Err(error) => {
            eprintln!("cabpilot: the companion service did not start: {error}");
            Arc::new(UnavailableService::new(error.problem(&data_dir)))
        }
    }
}

/// The main window that was opened last, which may be closed.
#[derive(Clone, Copy)]
struct MainWindow(AnyWindowHandle);

impl Global for MainWindow {}

/// Focus the main window if it exists, otherwise create it.
fn show_main_window(cx: &mut App, api: &Arc<dyn AdminApi>, tray_available: bool, game_mode: bool) {
    // Not just any window: a map preview has one too.
    if let Some(MainWindow(handle)) = cx.try_global::<MainWindow>().copied()
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }

    let bounds = if game_mode {
        // gamescope stretches a smaller window over the screen, which blurs it.
        Bounds::maximized(None, cx)
    } else {
        Bounds::centered(None, size(px(780.), px(560.)), cx)
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(640.), px(480.))),
        titlebar: Some(TitlebarOptions {
            title: Some(i18n::current(cx).app_name()),
            ..Default::default()
        }),
        // Ties the window to cabpilot.desktop, which has its icon.
        app_id: cfg!(target_os = "linux").then(|| "cabpilot".to_owned()),
        ..Default::default()
    };

    let api = Arc::clone(api);
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.set_global(MainWindow(window.window_handle()));
        // Follow the system's light or dark setting when that is the choice, also while the window is open, and
        // tell the system's title bar.
        window
            .observe_window_appearance(theme::system_changed)
            .detach();
        let preference = settings::current(cx).theme;
        theme::set(preference, Some(window), cx);
        title_bar::follow(window, theme::is_dark(cx));
        cx.new(|cx| Shell::new(api, tray_available, window, cx))
    })
    .detach_and_log_err(cx);
}
