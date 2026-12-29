//! UI integration tests for the Overview, Maps and Settings screens: real components in a headless
//! window, driven through native input events.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};

use cabpilot_desktop::features::maps::{Maps, MapsEvent};
use cabpilot_desktop::features::overview::{Overview, OverviewEvent};
use cabpilot_desktop::features::settings::SettingsPage;
use cabpilot_desktop::model::ServiceModel;
use companion_service::{
    AdminApi, AdminStatus, CommandError, FoundFolders, Game, GameConnection, MapBuildPhase,
    MapBuildProblem, MapBuildState, MapIdentityProblem, MapIdentityState, MapPart, PluginProblem,
    PluginState, Plugins, PublishedMap, UpdateProblem, UpdateState, UpdateStatus,
};
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{
    App, AppContext, Bounds, Context, Entity, Render, TestAppContext, Window, WindowBounds,
    WindowOptions, px, size,
};

/// The service behind a screen: a status the test changes, and the commands of `commands`.
struct Service {
    status: Arc<Mutex<AdminStatus>>,
    commands: Arc<dyn AdminApi>,
}

impl AdminApi for Service {
    fn status(&self) -> AdminStatus {
        self.status.lock().unwrap().clone()
    }

    fn begin_pairing(&self, address: Option<Ipv4Addr>) -> Result<(), CommandError> {
        self.commands.begin_pairing(address)
    }

    fn cancel_pairing(&self) {
        self.commands.cancel_pairing();
    }

    fn answer_approval(&self, id: u64, allow: bool) -> bool {
        self.commands.answer_approval(id, allow)
    }

    fn revoke_device(&self, id: &str) -> Result<(), CommandError> {
        self.commands.revoke_device(id)
    }

    fn start_map_build(
        &self,
        game: Game,
        profile: String,
        without: Vec<MapPart>,
    ) -> Result<(), CommandError> {
        self.commands.start_map_build(game, profile, without)
    }

    fn cancel_map_build(&self) {
        self.commands.cancel_map_build();
    }

    fn delete_map(&self, id: &str) -> Result<(), CommandError> {
        self.commands.delete_map(id)
    }

    fn install_plugin(&self, game: Game) -> Result<(), CommandError> {
        self.commands.install_plugin(game)
    }

    fn remove_plugin(&self, game: Game) -> Result<(), CommandError> {
        self.commands.remove_plugin(game)
    }

    fn set_button_box(&self, on: bool) -> Result<(), CommandError> {
        self.commands.set_button_box(on)
    }

    fn set_game_checkpoints(&self, on: bool) -> Result<(), CommandError> {
        self.commands.set_game_checkpoints(on)
    }

    fn check_for_update(&self) {
        self.commands.check_for_update();
    }

    fn set_update_check(&self, on: bool) -> Result<(), CommandError> {
        self.commands.set_update_check(on)
    }

    fn install_update(&self) -> Result<(), CommandError> {
        self.commands.install_update()
    }
}

/// A screen over a model, and the status its service reports.
struct Screen<V> {
    view: Entity<V>,
    model: Entity<ServiceModel>,
    status: Arc<Mutex<AdminStatus>>,
}

impl<V> Screen<V> {
    /// The service reports `status` and the next poll reads it.
    fn show(&self, cx: &mut App, status: AdminStatus) {
        *self.status.lock().unwrap() = status;
        self.model.update(cx, ServiceModel::refresh);
    }
}

async fn open_screen<V: Render>(
    cx: &mut TestAppContext,
    status: AdminStatus,
    commands: Arc<dyn AdminApi>,
    build: impl FnOnce(Entity<ServiceModel>, &mut Window, &mut Context<V>) -> V + 'static,
) -> (gpui_kit::AnyWindowHandle, Screen<V>) {
    cx.update(gpui_kit::init);
    let status = Arc::new(Mutex::new(status));
    let service = Arc::new(Service {
        status: Arc::clone(&status),
        commands,
    });
    let model = cx.update(|cx| cx.new(|_| ServiceModel::new(service)));
    let (handle, view) = cx
        .update(|cx| {
            let model = model.clone();
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        // Tall enough for every card: the page scrolls in a small window.
                        size(px(760.), px(2400.)),
                    ))),
                    ..Default::default()
                },
                cx,
                move |window, cx| cx.new(|cx| build(model, window, cx)),
            )
        })
        .await
        .expect("open test window");
    (
        handle,
        Screen {
            view,
            model,
            status,
        },
    )
}

async fn open_overview(
    cx: &mut TestAppContext,
    status: AdminStatus,
) -> (gpui_kit::AnyWindowHandle, Screen<Overview>) {
    open_overview_with(cx, status, None).await
}

async fn open_overview_with(
    cx: &mut TestAppContext,
    status: AdminStatus,
    api: Option<Arc<dyn AdminApi>>,
) -> (gpui_kit::AnyWindowHandle, Screen<Overview>) {
    let api = api.unwrap_or_else(|| Arc::new(MapApi::default()));
    open_screen(cx, status, api, |model, _, cx| Overview::new(model, cx)).await
}

async fn open_maps(
    cx: &mut TestAppContext,
    status: AdminStatus,
) -> (gpui_kit::AnyWindowHandle, Screen<Maps>) {
    open_maps_with(cx, status, None).await
}

async fn open_maps_with(
    cx: &mut TestAppContext,
    status: AdminStatus,
    api: Option<Arc<dyn AdminApi>>,
) -> (gpui_kit::AnyWindowHandle, Screen<Maps>) {
    let api = api.unwrap_or_else(|| Arc::new(MapApi::default()));
    open_screen(cx, status, api, |model, _, cx| Maps::new(model, cx)).await
}

#[gpui_kit::test]
async fn shows_disconnected_by_default(cx: &mut TestAppContext) {
    let (handle, _) = open_overview(cx, AdminStatus::default()).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("game-status").label(),
            Some("Game not connected")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn shows_connected_state(cx: &mut TestAppContext) {
    let status = AdminStatus {
        game: GameConnection::Connected,
        ..AdminStatus::default()
    };
    let (handle, overview) = open_overview(cx, status).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("game-status").label(), Some("Game connected"));
        overview.show(
            cx,
            AdminStatus {
                game: GameConnection::Connected,
                connected_game: Some(Game::Ats),
                ..AdminStatus::default()
            },
        );
        window.render_frame(cx);
        assert_eq!(
            window.find("game-status").label(),
            Some("American Truck Simulator connected")
        );
    })
    .unwrap();
}

/// Records the map build commands the Overview sends.
#[derive(Default)]
struct MapApi {
    calls: Mutex<Vec<&'static str>>,
    refuse_start: Mutex<Option<CommandError>>,
    deleted: Mutex<Vec<String>>,
    /// The profile the last build was asked for.
    profile: Mutex<Option<String>>,
    /// And what was left out of its map.
    without: Mutex<Vec<MapPart>>,
}

impl AdminApi for MapApi {
    fn status(&self) -> AdminStatus {
        AdminStatus::default()
    }

    fn begin_pairing(&self, _: Option<Ipv4Addr>) -> Result<(), CommandError> {
        Ok(())
    }

    fn cancel_pairing(&self) {}

    fn answer_approval(&self, _: u64, _: bool) -> bool {
        false
    }

    fn revoke_device(&self, _: &str) -> Result<(), CommandError> {
        Ok(())
    }

    fn start_map_build(
        &self,
        _: Game,
        profile: String,
        without: Vec<MapPart>,
    ) -> Result<(), CommandError> {
        self.calls.lock().unwrap().push("start");
        *self.without.lock().unwrap() = without;
        *self.profile.lock().unwrap() = Some(profile);
        self.refuse_start
            .lock()
            .unwrap()
            .clone()
            .map_or(Ok(()), Err)
    }

    fn cancel_map_build(&self) {
        self.calls.lock().unwrap().push("cancel");
    }

    fn delete_map(&self, id: &str) -> Result<(), CommandError> {
        self.deleted.lock().unwrap().push(id.to_owned());
        Ok(())
    }
}

/// Answers the dialog before a build with what is ticked in it.
fn build_what_is_ticked(window: &mut Window, cx: &mut App) {
    window.render_frame(cx);
    window.click("start-build", cx);
}

/// A status with the one profile a map can be built for.
fn one_profile() -> AdminStatus {
    AdminStatus {
        map_profiles: vec![profile("416C6578", "Alex", true, &["a"], None)],
        ..AdminStatus::default()
    }
}

fn map_status(state: MapBuildState) -> AdminStatus {
    AdminStatus {
        map_build: state,
        ..AdminStatus::default()
    }
}

#[gpui_kit::test]
async fn map_card_starts_a_build_and_offers_cancel_while_it_runs(cx: &mut TestAppContext) {
    let api = Arc::new(MapApi::default());
    let (handle, overview) = open_maps_with(cx, one_profile(), Some(api.clone())).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .find("profile-detail-ets2-416C6578")
                .label()
                .unwrap()
                .contains("No map built yet")
        );
        assert!(window.find("build-map-ets2-416C6578").visible());
        window.click("build-map-ets2-416C6578", cx);
        build_what_is_ticked(window, cx);
    })
    .unwrap();
    assert_eq!(*api.calls.lock().unwrap(), ["start"]);

    // It says whose map that is.
    cx.update_window(handle, |_, window, cx| {
        overview.show(
            cx,
            AdminStatus {
                map_build: MapBuildState::Running(MapBuildPhase::Tiling),
                ..one_profile()
            },
        );
        window.render_frame(cx);
        assert_eq!(
            window.find("map-build-status").label(),
            Some("Building the map for Alex")
        );
    })
    .unwrap();

    // The shell shows what the service reports next.
    cx.update(|cx| {
        overview.show(
            cx,
            map_status(MapBuildState::Running(MapBuildPhase::Tiling)),
        );
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("map-build-status").label(),
            Some("Drawing the roads…")
        );
        assert!(window.find("cancel-map-build").visible());
        window.click("cancel-map-build", cx);
    })
    .unwrap();
    assert_eq!(*api.calls.lock().unwrap(), ["start", "cancel"]);

    cx.update(|cx| {
        overview.show(
            cx,
            AdminStatus {
                map_build: MapBuildState::Canceled,
                ..one_profile()
            },
        );
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("map-build-status").label(),
            Some("Map build canceled")
        );
        assert!(
            window.find("build-map-ets2-416C6578").visible(),
            "a canceled build can be started again"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn a_map_is_built_without_what_is_unticked_and_the_choice_is_kept(cx: &mut TestAppContext) {
    let api = Arc::new(MapApi::default());
    let (handle, _) = open_maps_with(cx, one_profile(), Some(api.clone())).await;
    let button = "build-map-ets2-416C6578";
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(button, cx);
        window.render_frame(cx);
        for part in MapPart::ALL {
            let id = format!("build-with-{}", part.code());
            assert_eq!(window.find(id).checked(), Some(true), "{part:?}");
        }
        window.click("build-with-buildings", cx);
        window.render_frame(cx);
        window.click("build-with-shading", cx);
        window.render_frame(cx);
        // Left without building, the choice is not kept.
        window.click("cancel-build-choice", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    })
    .unwrap();
    assert!(api.calls.lock().unwrap().is_empty());

    cx.update_window(handle, |_, window, cx| {
        for _ in 0..2 {
            window.click(button, cx);
            window.render_frame(cx);
            // The second time it is still unticked.
            if api.calls.lock().unwrap().is_empty() {
                window.click("build-with-shading", cx);
            }
            build_what_is_ticked(window, cx);
            window.render_frame(cx);
            assert_eq!(*api.without.lock().unwrap(), [MapPart::Shading]);
        }
    })
    .unwrap();
    assert_eq!(*api.calls.lock().unwrap(), ["start", "start"]);

    // Enter builds as well, once, and Escape does not.
    cx.update_window(handle, |_, window, cx| {
        for (key, builds) in [("escape", 2), ("enter", 3)] {
            window.click(button, cx);
            window.render_frame(cx);
            window.press(key, cx);
            window.render_frame(cx);
            assert!(!window.has_active_dialog(cx), "{key}");
            assert_eq!(api.calls.lock().unwrap().len(), builds, "{key}");
        }
        assert_eq!(*api.without.lock().unwrap(), [MapPart::Shading]);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn a_refused_build_says_why(cx: &mut TestAppContext) {
    let api = Arc::new(MapApi::default());
    *api.refuse_start.lock().unwrap() = Some(CommandError::BuildAlreadyRunning);
    let (handle, _) = open_maps_with(cx, one_profile(), Some(api.clone())).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("build-map-ets2-416C6578", cx);
        build_what_is_ticked(window, cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("map-build-error").label(),
            Some("A map build is already running.")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn the_overview_says_why_the_map_is_not_identified(cx: &mut TestAppContext) {
    let driving = |map_identity| AdminStatus {
        game: GameConnection::Connected,
        map_identity,
        ..AdminStatus::default()
    };
    // Nothing is said until the game is driving.
    let (handle, overview) = open_overview(cx, driving(MapIdentityState::Unknown)).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for label in [
            "Game map recognized",
            "The game log doesn’t show the CabPilot plugin.",
        ] {
            assert!(window.try_find_by_label(label).is_none());
        }
    })
    .unwrap();

    let problem = MapIdentityState::Problem(MapIdentityProblem::PluginMissing);
    cx.update_window(handle, |_, window, cx| {
        overview.show(cx, driving(problem));
        window.render_frame(cx);
        assert_eq!(
            window.find("map-identity").label(),
            Some("The game log doesn’t show the CabPilot plugin.")
        );
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        overview.show(cx, driving(MapIdentityState::Identified));
        window.render_frame(cx);
        assert_eq!(
            window.find("map-identity").label(),
            Some("Game map recognized")
        );
    })
    .unwrap();
}

const GAME_RUNNING: &str =
    "Close Euro Truck Simulator 2 first: the game keeps its plugin files open while it runs.";

/// Records the plugin installs the Overview asks for, and the removals of Settings.
#[derive(Default)]
struct PluginApi {
    installs: Mutex<u32>,
    removals: Mutex<u32>,
    button_box: Mutex<Vec<bool>>,
    checkpoints: Mutex<Vec<bool>>,
    refuse: Mutex<Option<CommandError>>,
}

impl AdminApi for PluginApi {
    fn status(&self) -> AdminStatus {
        AdminStatus::default()
    }

    fn set_button_box(&self, on: bool) -> Result<(), CommandError> {
        self.button_box.lock().unwrap().push(on);
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)
    }

    fn set_game_checkpoints(&self, on: bool) -> Result<(), CommandError> {
        self.checkpoints.lock().unwrap().push(on);
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)
    }

    fn begin_pairing(&self, _: Option<Ipv4Addr>) -> Result<(), CommandError> {
        Ok(())
    }

    fn cancel_pairing(&self) {}

    fn answer_approval(&self, _: u64, _: bool) -> bool {
        false
    }

    fn revoke_device(&self, _: &str) -> Result<(), CommandError> {
        Ok(())
    }

    fn install_plugin(&self, game: Game) -> Result<(), CommandError> {
        assert_eq!(game, Game::Ets2);
        *self.installs.lock().unwrap() += 1;
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)
    }

    fn remove_plugin(&self, game: Game) -> Result<(), CommandError> {
        assert_eq!(game, Game::Ets2);
        *self.removals.lock().unwrap() += 1;
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)
    }
}

#[gpui_kit::test]
async fn a_plugin_is_removed_in_settings_only_after_the_question(cx: &mut TestAppContext) {
    let api = Arc::new(PluginApi::default());
    let status = |ets2| AdminStatus {
        plugins: Plugins {
            ets2,
            ats: PluginState::NotInstalled,
        },
        ..AdminStatus::default()
    };
    let (handle, settings) = open_screen(
        cx,
        status(PluginState::Current),
        api.clone(),
        SettingsPage::new,
    )
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("remove-plugin-ats").is_none(),
            "nothing to remove"
        );
        window.click("remove-plugin-ets2", cx);
        window.render_frame(cx);
        assert_eq!(*api.removals.lock().unwrap(), 0, "asked once");
        window.click("cancel", cx);
        window.render_frame(cx);

        // Refused while the game runs: the page says why and the plugin can still be removed.
        *api.refuse.lock().unwrap() =
            Some(CommandError::Plugin(PluginProblem::GameRunning(Game::Ets2)));
        window.click("remove-plugin-ets2", cx);
        window.render_frame(cx);
    })
    .unwrap();
    // OK does nothing until the dialog has settled, which it does once this update is over.
    cx.update_window(handle, |_, window, cx| {
        window.click("ok", cx);
        window.render_frame(cx);
        assert_eq!(window.find("plugin-error-ets2").label(), Some(GAME_RUNNING));

        *api.refuse.lock().unwrap() = None;
        window.click("remove-plugin-ets2", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.click("ok", cx);
        settings.show(cx, status(PluginState::NotInstalled));
        window.render_frame(cx);
        assert_eq!(
            window.find("plugin-ets2").label(),
            Some("Euro Truck Simulator 2 no longer sends your truck’s data.")
        );
        assert!(window.try_find("remove-plugin-ets2").is_none());
    })
    .unwrap();
    assert_eq!(*api.removals.lock().unwrap(), 2);
}

#[gpui_kit::test]
async fn the_button_box_is_switched_in_settings_and_a_refusal_is_said(cx: &mut TestAppContext) {
    let api = Arc::new(PluginApi::default());
    let status = |button_box| AdminStatus {
        button_box,
        ..AdminStatus::default()
    };
    let (handle, settings) = open_screen(cx, status(true), api.clone(), SettingsPage::new).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("button-box", cx);
        settings.show(cx, status(false));
        window.render_frame(cx);
        assert!(window.try_find("button-box-error").is_none());

        *api.refuse.lock().unwrap() = Some(CommandError::SwitchNotSaved);
        window.click("button-box", cx);
        window.render_frame(cx);
        assert!(window.try_find("button-box-error").is_some());
    })
    .unwrap();
    assert_eq!(*api.button_box.lock().unwrap(), [false, true]);
}

#[gpui_kit::test]
async fn the_checkpoints_of_the_game_are_switched_in_settings(cx: &mut TestAppContext) {
    let api = Arc::new(PluginApi::default());
    let status = |game_checkpoints| AdminStatus {
        game_checkpoints,
        ..AdminStatus::default()
    };
    let (handle, settings) = open_screen(cx, status(true), api.clone(), SettingsPage::new).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("game-checkpoints", cx);
        settings.show(cx, status(false));
        window.render_frame(cx);
        assert!(window.try_find("game-checkpoints-error").is_none());

        *api.refuse.lock().unwrap() = Some(CommandError::SwitchNotSaved);
        window.click("game-checkpoints", cx);
        window.render_frame(cx);
        assert!(window.try_find("game-checkpoints-error").is_some());
        assert!(window.try_find("button-box-error").is_none());
    })
    .unwrap();
    assert_eq!(*api.checkpoints.lock().unwrap(), [false, true]);
    assert!(api.button_box.lock().unwrap().is_empty());
}

#[gpui_kit::test]
async fn the_plugin_card_installs_and_says_why_a_refusal_happened(cx: &mut TestAppContext) {
    let api = Arc::new(PluginApi::default());
    let status = |ets2| AdminStatus {
        plugins: Plugins {
            ets2,
            ats: PluginState::GameNotFound,
        },
        ..AdminStatus::default()
    };
    let (handle, overview) =
        open_overview_with(cx, status(PluginState::Outdated), Some(api.clone())).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("plugin-status-ets2").label(),
            Some("Plugin needs an update")
        );
        *api.refuse.lock().unwrap() =
            Some(CommandError::Plugin(PluginProblem::GameRunning(Game::Ets2)));
        window.click("install-plugin-ets2", cx);
        window.render_frame(cx);
        assert_eq!(window.find("plugin-error-ets2").label(), Some(GAME_RUNNING));
        // The game is closed now: the next click goes through.
        *api.refuse.lock().unwrap() = None;
        window.click("install-plugin-ets2", cx);
    })
    .unwrap();
    assert_eq!(*api.installs.lock().unwrap(), 2);

    // The service then reports the plugin as current; the card says what to do next.
    cx.update_window(handle, |_, window, cx| {
        overview.show(cx, status(PluginState::Current));
        window.render_frame(cx);
        assert_eq!(
            window.find("plugin-status-ets2").label(),
            Some("Plugin installed")
        );
        assert!(window.try_find_by_label(GAME_RUNNING).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn a_map_is_deleted_only_after_the_question(cx: &mut TestAppContext) {
    let package = |id: &str, module: &str| PublishedMap {
        complete: true,
        left_out: vec![],
        id: id.into(),
        game: Some("ets2".into()),
        module: Some(module.into()),
        size_bytes: 13_800_000,
        built_ms: 0,
        profile: companion_service::ProfileRef {
            id: "416C6578".into(),
            name: "Alex".into(),
        },
        source_map_id: "blake3:source".into(),
    };
    let status = AdminStatus {
        map_packages: vec![
            package("blake3:new", "europe"),
            package("blake3:old", "usa"),
        ],
        ..AdminStatus::default()
    };
    let api = Arc::new(MapApi::default());
    let (handle, _) = open_maps_with(cx, status, Some(api.clone())).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("map-row-blake3:old").label(),
            Some("ETS2 USA for Alex, 13.8 MB")
        );
        window.click("delete-map-blake3:old", cx);
        window.render_frame(cx);
        // Asked once; nothing is deleted yet.
        assert!(api.deleted.lock().unwrap().is_empty());
        window.click("cancel", cx);
        window.render_frame(cx);
        assert!(
            window.find("delete-map-blake3:old").visible(),
            "keeping goes back"
        );
        window.click("delete-map-blake3:old", cx);
        window.render_frame(cx);
    })
    .unwrap();
    // OK does nothing until the dialog has settled, which it does once this update is over.
    cx.update_window(handle, |_, window, cx| {
        window.click("ok", cx);
    })
    .unwrap();
    assert_eq!(*api.deleted.lock().unwrap(), ["blake3:old"]);
}

fn profile(
    id: &str,
    name: &str,
    active: bool,
    mods: &[&str],
    map: Option<bool>,
) -> companion_service::ProfileStatus {
    companion_service::ProfileStatus {
        game: Game::Ets2,
        id: id.into(),
        name: name.into(),
        active,
        mods: (!mods.is_empty()).then(|| companion_service::ProfileMods {
            module: Some("europe".into()),
            mod_count: mods.len(),
            promods: false,
            mods: mods.iter().map(|m| (*m).to_owned()).collect(),
        }),
        blocked: mods
            .is_empty()
            .then(|| MapBuildProblem::ProfileFileMissing { name: name.into() }),
        source_map_id: None,
        map: map.map(|up_to_date| companion_service::ProfileMap {
            id: "blake3:x".into(),
            built_ms: 0,
            up_to_date,
        }),
    }
}

#[gpui_kit::test]
async fn each_profile_builds_its_own_map(cx: &mut TestAppContext) {
    let status = AdminStatus {
        map_profiles: vec![
            profile(
                "416C6578",
                "Alex",
                true,
                &["PE-BASE1", "PE-BASE2"],
                Some(true),
            ),
            profile("5A6F", "Zo", false, &["ProMods"], None),
            profile("46696E6E", "Finn", false, &[], None),
        ],
        ..AdminStatus::default()
    };
    let api = Arc::new(MapApi::default());
    let (handle, _) = open_maps_with(cx, status, Some(api.clone())).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("profile-detail-ets2-416C6578").label(),
            Some("In the game now · 2 mods · Europe · Map is up to date")
        );
        assert_eq!(
            window.find("profile-detail-ets2-5A6F").label(),
            Some("1 mod · Europe · No map built yet")
        );
        window.click("build-map-ets2-5A6F", cx);
        build_what_is_ticked(window, cx);
    })
    .unwrap();
    assert_eq!(*api.calls.lock().unwrap(), ["start"]);
    assert_eq!(api.profile.lock().unwrap().as_deref(), Some("5A6F"));

    // A profile whose file cannot be read cannot be built, and says what to do.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("profile-detail-ets2-46696E6E").label(),
            Some("No map built yet")
        );
        window.click("build-map-ets2-46696E6E", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    })
    .unwrap();
    assert_eq!(
        *api.calls.lock().unwrap(),
        ["start"],
        "a profile that cannot be mapped starts no build"
    );
}

#[gpui_kit::test]
async fn another_profiles_map_does_not_offer_to_build_again(cx: &mut TestAppContext) {
    let status = AdminStatus {
        map_profiles: vec![
            profile("416C6578", "Alex", false, &["a"], Some(true)),
            profile("46696E6E", "Finn", false, &["b"], None),
        ],
        map_packages: vec![PublishedMap {
            complete: true,
            left_out: vec![],
            id: "blake3:x".into(),
            game: Some("ets2".into()),
            module: Some("europe".into()),
            size_bytes: 13_800_000,
            built_ms: 0,
            profile: companion_service::ProfileRef {
                id: "416C6578".into(),
                name: "Alex".into(),
            },
            source_map_id: "blake3:source".into(),
        }],
        ..AdminStatus::default()
    };
    let (handle, _) = open_maps(cx, status).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("build-map-ets2-416C6578").label(),
            Some("Build again for Alex")
        );
        assert_eq!(
            window.find("build-map-ets2-46696E6E").label(),
            Some("Build map for Finn")
        );
        // Alex's map is listed with Alex, not apart as another map.
        assert!(window.find("map-row-blake3:x").visible());
        assert!(window.try_find_by_label("Other maps").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn each_game_has_its_own_section(cx: &mut TestAppContext) {
    let package = |id: &str, game: Option<&str>, profile: &str| PublishedMap {
        complete: true,
        left_out: vec![],
        id: id.into(),
        game: game.map(Into::into),
        module: None,
        size_bytes: 13_800_000,
        built_ms: 0,
        profile: companion_service::ProfileRef {
            id: profile.into(),
            name: profile.into(),
        },
        source_map_id: "blake3:source".into(),
    };
    let ats = companion_service::ProfileStatus {
        game: Game::Ats,
        ..profile("416C6578", "Alex", false, &["a"], Some(true))
    };
    // The service sorts by name, so the games come mixed.
    let status = AdminStatus {
        map_profiles: vec![ats, profile("5A6F", "Zo", false, &["b"], None)],
        map_packages: vec![
            package("blake3:ats", Some("ats"), "416C6578"),
            package("blake3:gone", Some("ets2"), "gone"),
            package("blake3:unknown", None, "gone"),
        ],
        ..AdminStatus::default()
    };
    let (handle, maps) = open_maps(cx, status).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let top = |id: &'static str| window.find(id).bounds().origin.y;
        let order = [
            "maps-game-ets2",
            "profile-detail-ets2-5A6F",
            "map-row-blake3:gone",
            "maps-game-ats",
            "profile-detail-ats-416C6578",
            "map-row-blake3:ats",
            "map-row-blake3:unknown",
        ];
        assert!(
            order.windows(2).all(|pair| top(pair[0]) < top(pair[1])),
            "each game's profiles and maps are under its own heading"
        );
        assert_eq!(
            window.find("maps-game-ats").label(),
            Some("American Truck Simulator")
        );

        // A game with nothing to show has no heading.
        maps.show(
            cx,
            AdminStatus {
                map_profiles: vec![profile("5A6F", "Zo", false, &["b"], None)],
                ..AdminStatus::default()
            },
        );
        window.render_frame(cx);
        assert!(window.find("maps-game-ets2").visible());
        assert!(window.try_find("maps-game-ats").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn without_profiles_there_is_nothing_to_build_and_it_says_so(cx: &mut TestAppContext) {
    let api = Arc::new(MapApi::default());
    let (handle, maps) = open_maps_with(cx, AdminStatus::default(), Some(api.clone())).await;
    let asked = Arc::new(Mutex::new(Vec::new()));
    let _events = cx.update(|cx| {
        let asked = Arc::clone(&asked);
        cx.subscribe(&maps.view, move |_, event: &MapsEvent, _| {
            asked.lock().unwrap().push(*event);
        })
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("no-profiles-settings", cx);
        assert!(
            window
                .find("no-profiles")
                .label()
                .is_some_and(|l| l.contains("No game profile found"))
        );
        assert!(window.try_find_by_label("Build map").is_none());
    })
    .unwrap();
    assert!(api.calls.lock().unwrap().is_empty());
    assert_eq!(*api.profile.lock().unwrap(), None);
    assert_eq!(*asked.lock().unwrap(), [MapsEvent::OpenFolders(Game::Ets2)]);
}

#[gpui_kit::test]
async fn the_progress_bar_shows_while_a_map_builds_and_only_then(cx: &mut TestAppContext) {
    let (handle, maps) = open_maps(cx, one_profile()).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("42% done").is_none());
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        maps.show(
            cx,
            AdminStatus {
                map_build: MapBuildState::Running(MapBuildPhase::Tiling),
                map_build_percent: 42,
                ..one_profile()
            },
        );
        window.render_frame(cx);
        assert_eq!(
            window.find("map-build-progress").label(),
            Some("Drawing the roads…: 42% done")
        );
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        maps.show(cx, map_status(MapBuildState::Canceled));
        window.render_frame(cx);
        assert!(
            window
                .try_find_by_label("Drawing the roads…: 42% done")
                .is_none()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn the_overview_no_longer_holds_the_map_card(cx: &mut TestAppContext) {
    let (handle, _) = open_overview(cx, one_profile()).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("No map built yet").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn the_setup_steps_show_what_is_done_and_their_buttons_go_where_they_say(
    cx: &mut TestAppContext,
) {
    let (handle, overview) = open_overview(cx, AdminStatus::default()).await;
    let asked = Arc::new(Mutex::new(Vec::new()));
    let _events = cx.update(|cx| {
        let asked = Arc::clone(&asked);
        cx.subscribe(&overview.view, move |_, event: &OverviewEvent, _| {
            asked.lock().unwrap().push(*event);
        })
    });

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("setup-progress").label(), Some("0 of 3 done"));
        assert_eq!(window.find("map-step").label(), Some("No map ready yet"));
        assert_eq!(
            window.find("device-step").label(),
            Some("No device paired yet")
        );
        window.click("open-maps", cx);
        window.click("setup-add-device", cx);
    })
    .unwrap();
    assert_eq!(
        *asked.lock().unwrap(),
        [OverviewEvent::OpenMaps, OverviewEvent::AddDevice]
    );

    // A published map only counts once it is current for the profile in the game.
    let mut done = AdminStatus {
        plugins: Plugins {
            ets2: PluginState::Current,
            ats: PluginState::GameNotFound,
        },
        map_profiles: vec![profile("416C6578", "Alex", true, &["a"], Some(false))],
        map_packages: vec![PublishedMap {
            complete: true,
            left_out: vec![],
            id: "blake3:x".into(),
            game: Some("ets2".into()),
            module: Some("europe".into()),
            size_bytes: 13_800_000,
            built_ms: 0,
            profile: companion_service::ProfileRef {
                id: "416C6578".into(),
                name: "Alex".into(),
            },
            source_map_id: "blake3:source".into(),
        }],
        devices: vec![companion_service::DeviceEntry {
            id: "d1".into(),
            name: "Tablet".into(),
            paired_at_ms: 0,
            last_seen_ms: 0,
            connected: false,
        }],
        ..AdminStatus::default()
    };
    let package_owner = done.map_packages[0].profile.id.clone();
    done.map_packages[0].profile.id = "other-profile".into();
    done.map_profiles[0].map.as_mut().unwrap().up_to_date = true;
    cx.update_window(handle, |_, window, cx| {
        overview.show(cx, done.clone());
        window.render_frame(cx);
        assert_eq!(window.find("setup-progress").label(), Some("2 of 3 done"));
        assert_eq!(
            window.find("map-step").label(),
            Some("No map ready for Alex")
        );
    })
    .unwrap();
    done.map_packages[0].profile.id = package_owner;
    done.map_profiles[0].map.as_mut().unwrap().up_to_date = false;
    cx.update_window(handle, |_, window, cx| {
        overview.show(cx, done.clone());
        window.render_frame(cx);
        assert_eq!(window.find("setup-progress").label(), Some("2 of 3 done"));
        assert_eq!(
            window.find("map-step").label(),
            Some("Map for Alex needs rebuilding")
        );
        assert!(window.find("open-maps").visible());
    })
    .unwrap();
    done.map_profiles[0].map.as_mut().unwrap().up_to_date = true;
    cx.update_window(handle, |_, window, cx| {
        overview.show(cx, done);
        window.render_frame(cx);
        assert_eq!(
            window.find("setup-done").label(),
            Some("Everything is set up")
        );
        for gone in [
            "setup-progress",
            "plugin-status-ets2",
            "map-step",
            "device-step",
            "open-maps",
            "setup-add-device",
        ] {
            assert!(window.try_find(gone).is_none(), "{gone}");
        }
    })
    .unwrap();
}

#[gpui_kit::test]
async fn after_the_setup_the_other_games_plugin_can_still_be_installed(cx: &mut TestAppContext) {
    let api = Arc::new(PluginApi::default());
    let status = |ets2| AdminStatus {
        plugins: Plugins {
            ets2,
            ats: PluginState::Current,
        },
        map_profiles: vec![profile("416C6578", "Alex", true, &["a"], Some(true))],
        map_packages: vec![PublishedMap {
            complete: true,
            left_out: vec![],
            id: "blake3:x".into(),
            game: Some("ets2".into()),
            module: Some("europe".into()),
            size_bytes: 1,
            built_ms: 0,
            profile: companion_service::ProfileRef {
                id: "416C6578".into(),
                name: "Alex".into(),
            },
            source_map_id: "blake3:source".into(),
        }],
        devices: vec![companion_service::DeviceEntry {
            id: "d1".into(),
            name: "Tablet".into(),
            paired_at_ms: 0,
            last_seen_ms: 0,
            connected: false,
        }],
        ..AdminStatus::default()
    };
    let (handle, overview) =
        open_overview_with(cx, status(PluginState::NotInstalled), Some(api.clone())).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("setup-done").visible());
        assert!(
            window.try_find("plugin-status-ats").is_none(),
            "nothing to do"
        );
        window.click("install-plugin-ets2", cx);
        overview.show(cx, status(PluginState::Current));
        window.render_frame(cx);
        assert!(window.find("setup-done").visible());
        assert_eq!(
            window.find("plugin-status-ets2").label(),
            Some("Euro Truck Simulator 2: Plugin installed")
        );
        assert!(window.try_find("install-plugin-ets2").is_none());

        // An outdated plugin brings the steps back.
        overview.show(cx, status(PluginState::Outdated));
        window.render_frame(cx);
        assert_eq!(window.find("setup-progress").label(), Some("2 of 3 done"));
        assert!(window.find("install-plugin-ets2").visible());
    })
    .unwrap();
    assert_eq!(*api.installs.lock().unwrap(), 1);
}

#[gpui_kit::test]
async fn with_both_games_installed_each_has_its_own_plugin_line(cx: &mut TestAppContext) {
    let status = AdminStatus {
        plugins: Plugins {
            ets2: PluginState::Current,
            ats: PluginState::NotInstalled,
        },
        ..AdminStatus::default()
    };
    let (handle, _) = open_overview(cx, status).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("plugin-status-ets2").label(),
            Some("Euro Truck Simulator 2: Plugin installed")
        );
        assert_eq!(
            window.find("plugin-status-ats").label(),
            Some("American Truck Simulator: Plugin not installed yet")
        );
        assert!(window.find("install-plugin-ats").visible());
        // One game is enough: the other may never be played.
        assert_eq!(window.find("setup-progress").label(), Some("1 of 3 done"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn a_chosen_folder_without_the_game_is_told_beside_the_other_game(cx: &mut TestAppContext) {
    let status = AdminStatus {
        plugins: Plugins {
            ets2: PluginState::ChosenFolderInvalid,
            ats: PluginState::Current,
        },
        ..AdminStatus::default()
    };
    let (handle, overview) = open_overview(cx, status).await;
    let asked = Arc::new(Mutex::new(Vec::new()));
    let _events = cx.update(|cx| {
        let asked = Arc::clone(&asked);
        cx.subscribe(&overview.view, move |_, event: &OverviewEvent, _| {
            asked.lock().unwrap().push(*event);
        })
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("open-settings-ats").is_none());
        window.click("open-settings-ets2", cx);
        assert_eq!(
            window.find("plugin-status-ets2").label(),
            Some("Euro Truck Simulator 2: The chosen folder doesn’t have the game")
        );
        assert_eq!(window.find("setup-progress").label(), Some("0 of 3 done"));
    })
    .unwrap();
    assert_eq!(
        *asked.lock().unwrap(),
        [OverviewEvent::OpenFolders(Game::Ets2)]
    );
}

/// Records what is asked of the updater.
#[derive(Default)]
struct UpdateApi(Mutex<Vec<&'static str>>);

impl AdminApi for UpdateApi {
    fn status(&self) -> AdminStatus {
        AdminStatus::default()
    }

    fn begin_pairing(&self, _: Option<Ipv4Addr>) -> Result<(), CommandError> {
        Ok(())
    }

    fn cancel_pairing(&self) {}

    fn answer_approval(&self, _: u64, _: bool) -> bool {
        false
    }

    fn revoke_device(&self, _: &str) -> Result<(), CommandError> {
        Ok(())
    }

    fn check_for_update(&self) {
        self.0.lock().unwrap().push("check");
    }

    fn set_update_check(&self, on: bool) -> Result<(), CommandError> {
        self.0.lock().unwrap().push(if on { "on" } else { "off" });
        Err(CommandError::SwitchNotSaved)
    }

    fn install_update(&self) -> Result<(), CommandError> {
        self.0.lock().unwrap().push("install");
        Ok(())
    }
}

fn with_update(state: UpdateState) -> AdminStatus {
    AdminStatus {
        update: UpdateStatus {
            state,
            automatic: true,
        },
        ..AdminStatus::default()
    }
}

#[gpui_kit::test]
async fn the_overview_offers_a_newer_version_and_is_silent_without_one(cx: &mut TestAppContext) {
    let api = Arc::new(UpdateApi::default());
    let version = || "0.2.0".to_owned();
    let (handle, overview) = open_overview_with(
        cx,
        with_update(UpdateState::Current),
        Some(api.clone() as Arc<dyn AdminApi>),
    )
    .await;

    cx.update_window(handle, |_, window, cx| {
        // Neither the newest version nor a look that failed is news for the Overview.
        for quiet in [
            UpdateState::Current,
            UpdateState::Checking,
            UpdateState::Unsupported,
            UpdateState::Failed {
                version: None,
                problem: UpdateProblem::Unreadable,
            },
        ] {
            overview.show(cx, with_update(quiet));
            window.render_frame(cx);
            assert!(window.try_find("update-status").is_none());
        }

        overview.show(
            cx,
            with_update(UpdateState::Available { version: version() }),
        );
        window.render_frame(cx);
        assert_eq!(
            window.find("update-status").label(),
            Some("CabPilot 0.2.0 is available")
        );
        window.click("install-update", cx);

        let downloading = UpdateState::Downloading {
            version: version(),
            percent: 40,
        };
        overview.show(cx, with_update(downloading));
        window.render_frame(cx);
        assert_eq!(
            window.find("update-status").label(),
            Some("Downloading CabPilot 0.2.0: 40%")
        );
        assert!(window.try_find("install-update").is_none());

        let failed = UpdateState::Failed {
            version: Some(version()),
            problem: UpdateProblem::Damaged,
        };
        overview.show(cx, with_update(failed));
        window.render_frame(cx);
        window.click("install-update", cx);
    })
    .unwrap();
    assert_eq!(*api.0.lock().unwrap(), ["install", "install"]);
}

#[gpui_kit::test]
async fn updates_are_looked_for_and_switched_off_in_settings(cx: &mut TestAppContext) {
    let api = Arc::new(UpdateApi::default());
    let (handle, settings) = open_screen(
        cx,
        with_update(UpdateState::Current),
        api.clone(),
        SettingsPage::new,
    )
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("update-status").label(),
            Some("You have the latest version.")
        );
        window.click("check-update", cx);
        window.click("update-check", cx);
        window.render_frame(cx);
        assert!(window.try_find("update-check-error").is_some());

        // A copy that was built by hand has nothing to switch.
        settings.show(cx, with_update(UpdateState::Unsupported));
        window.render_frame(cx);
        assert!(window.try_find("update-check").is_none());
        assert!(window.try_find("update-downloads").is_some());
    })
    .unwrap();
    assert_eq!(*api.0.lock().unwrap(), ["check", "off"]);
}

#[gpui_kit::test]
async fn a_missing_plugin_is_installed_in_settings_too(cx: &mut TestAppContext) {
    let api = Arc::new(PluginApi::default());
    let status = |ets2| AdminStatus {
        plugins: Plugins {
            ets2,
            ats: PluginState::GameNotFound,
        },
        ..AdminStatus::default()
    };
    let (handle, settings) = open_screen(
        cx,
        status(PluginState::NotInstalled),
        api.clone(),
        SettingsPage::new,
    )
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("install-plugin-ats").is_none());
        *api.refuse.lock().unwrap() =
            Some(CommandError::Plugin(PluginProblem::GameRunning(Game::Ets2)));
        window.click("install-plugin-ets2", cx);
        window.render_frame(cx);
        assert_eq!(window.find("plugin-error-ets2").label(), Some(GAME_RUNNING));

        *api.refuse.lock().unwrap() = None;
        window.click("install-plugin-ets2", cx);
        // An old one can be brought up to date or taken out.
        settings.show(cx, status(PluginState::Outdated));
        window.render_frame(cx);
        assert!(window.try_find("plugin-error-ets2").is_none());
        assert!(window.find("install-plugin-ets2").visible());
        assert!(window.find("remove-plugin-ets2").visible());

        settings.show(cx, status(PluginState::Current));
        window.render_frame(cx);
        assert!(window.try_find("install-plugin-ets2").is_none());
    })
    .unwrap();
    assert_eq!(*api.installs.lock().unwrap(), 2);
}

#[gpui_kit::test]
async fn settings_say_which_folder_of_a_game_is_in_use(cx: &mut TestAppContext) {
    let status = |ets2, installation: Option<&str>| AdminStatus {
        folders: [
            FoundFolders {
                installation: installation.map(Into::into),
                user_data: None,
            },
            FoundFolders::default(),
        ],
        plugins: Plugins {
            ets2,
            ats: PluginState::Unknown,
        },
        ..AdminStatus::default()
    };
    let (handle, settings) = open_screen(
        cx,
        status(PluginState::Current, Some("D:/Steam/ETS2")),
        Arc::new(PluginApi::default()),
        SettingsPage::new,
    )
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("folder-ets2-install").label(),
            Some("Automatic: D:/Steam/ETS2")
        );
        assert!(window.try_find("reset-ets2-install").is_none());
        // Not looked at yet is not the same as not there.
        assert_eq!(
            window.find("folder-ats-install").label(),
            Some("Automatic: looking in the Steam libraries…")
        );
        settings.show(cx, status(PluginState::GameNotFound, None));
        window.render_frame(cx);
        assert_eq!(
            window.find("folder-ets2-install").label(),
            Some("Automatic: not found in the Steam libraries")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn settings_open_the_source_code_in_the_browser(cx: &mut TestAppContext) {
    let (handle, _) = open_screen(
        cx,
        AdminStatus::default(),
        Arc::new(PluginApi::default()),
        SettingsPage::new,
    )
    .await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("open-source-code", cx);
    })
    .unwrap();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/akfaiz/CabPilot")
    );
}
