//! UI integration tests for the Overview and Maps screens: real components in a headless
//! window, driven through native input events.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};

use cabpilot_desktop::features::maps::Maps;
use cabpilot_desktop::features::overview::Overview;
use companion_service::{
    AdminApi, AdminStatus, CommandError, GameConnection, MapBuildPhase, MapBuildState,
    MapIdentityProblem, MapIdentityState, PluginState, PublishedMap,
};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions, px, size};

async fn open_overview(
    cx: &mut TestAppContext,
    status: AdminStatus,
) -> (gpui_kit::AnyWindowHandle, Entity<Overview>) {
    open_overview_with(cx, status, None).await
}

async fn open_overview_with(
    cx: &mut TestAppContext,
    status: AdminStatus,
    api: Option<Arc<dyn AdminApi>>,
) -> (gpui_kit::AnyWindowHandle, Entity<Overview>) {
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    // Tall enough for every card: the page scrolls in a small window.
                    size(px(760.), px(900.)),
                ))),
                ..Default::default()
            },
            cx,
            move |_, cx| {
                cx.new(|_| match api {
                    Some(api) => Overview::new(status).with_api(api),
                    None => Overview::new(status),
                })
            },
        )
    })
    .await
    .expect("open test window")
}

async fn open_maps(
    cx: &mut TestAppContext,
    status: AdminStatus,
) -> (gpui_kit::AnyWindowHandle, Entity<Maps>) {
    open_maps_with(cx, status, None).await
}

async fn open_maps_with(
    cx: &mut TestAppContext,
    status: AdminStatus,
    api: Option<Arc<dyn AdminApi>>,
) -> (gpui_kit::AnyWindowHandle, Entity<Maps>) {
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(760.), px(900.)),
                ))),
                ..Default::default()
            },
            cx,
            move |_, cx| {
                cx.new(|_| match api {
                    Some(api) => Maps::new(status).with_api(api),
                    None => Maps::new(status),
                })
            },
        )
    })
    .await
    .expect("open test window")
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
    let (handle, _) = open_overview(cx, status).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("game-status").label(), Some("Game connected"));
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

    fn start_map_build(&self, profile: String) -> Result<(), CommandError> {
        self.calls.lock().unwrap().push("start");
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

/// A status with the one profile a map can be built for.
fn one_profile() -> AdminStatus {
    AdminStatus {
        map_profiles: vec![profile("41686D6164", "Ahmad", true, &["a"], None)],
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
                .find("profile-detail-0")
                .label()
                .unwrap()
                .contains("No map built yet")
        );
        assert!(window.find("build-map-0").visible());
        window.click("build-map-0", cx);
    })
    .unwrap();
    assert_eq!(*api.calls.lock().unwrap(), ["start"]);

    // The shell shows what the service reports next.
    cx.update(|cx| {
        overview.update(cx, |view, cx| {
            view.set_status(
                map_status(MapBuildState::Running(MapBuildPhase::Tiling)),
                cx,
            );
        });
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
        overview.update(cx, |view, cx| {
            view.set_status(
                AdminStatus {
                    map_build: MapBuildState::Canceled,
                    ..one_profile()
                },
                cx,
            )
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("map-build-status").label(),
            Some("Map build canceled")
        );
        assert!(
            window.find("build-map-0").visible(),
            "a canceled build can be started again"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn a_refused_build_says_why(cx: &mut TestAppContext) {
    let api = Arc::new(MapApi::default());
    *api.refuse_start.lock().unwrap() = Some(CommandError::new("A map build is already running."));
    let (handle, _) = open_maps_with(cx, one_profile(), Some(api.clone())).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("build-map-0", cx);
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
            "The game loaded an old CabPilot plugin.",
        ] {
            assert!(window.try_find_by_label(label).is_none());
        }
    })
    .unwrap();

    let problem = MapIdentityState::Problem(MapIdentityProblem {
        what: "The game loaded an old CabPilot plugin.".into(),
        recovery: "Install the current plugin.".into(),
    });
    cx.update_window(handle, |_, window, cx| {
        overview.update(cx, |view, cx| view.set_status(driving(problem), cx));
        window.render_frame(cx);
        assert_eq!(
            window.find("map-identity").label(),
            Some("The game loaded an old CabPilot plugin.")
        );
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        overview.update(cx, |view, cx| {
            view.set_status(driving(MapIdentityState::Identified), cx);
        });
        window.render_frame(cx);
        assert_eq!(
            window.find("map-identity").label(),
            Some("Game map recognized")
        );
    })
    .unwrap();
}

/// Records the plugin installs the Overview asks for.
#[derive(Default)]
struct PluginApi {
    installs: Mutex<u32>,
    refuse: Mutex<Option<CommandError>>,
}

impl AdminApi for PluginApi {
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

    fn install_plugin(&self) -> Result<(), CommandError> {
        *self.installs.lock().unwrap() += 1;
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)
    }
}

#[gpui_kit::test]
async fn the_plugin_card_installs_and_says_why_a_refusal_happened(cx: &mut TestAppContext) {
    let api = Arc::new(PluginApi::default());
    let status = |plugin| AdminStatus {
        plugin,
        ..AdminStatus::default()
    };
    let (handle, overview) =
        open_overview_with(cx, status(PluginState::Outdated), Some(api.clone())).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("plugin-status").label(),
            Some("Plugin needs an update")
        );
        *api.refuse.lock().unwrap() =
            Some(CommandError::new("Close Euro Truck Simulator 2 first."));
        window.click("install-plugin", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("plugin-error").label(),
            Some("Close Euro Truck Simulator 2 first.")
        );
        // The game is closed now: the next click goes through.
        *api.refuse.lock().unwrap() = None;
        window.click("install-plugin", cx);
    })
    .unwrap();
    assert_eq!(*api.installs.lock().unwrap(), 2);

    // The service then reports the plugin as current; the card says what to do next.
    cx.update_window(handle, |_, window, cx| {
        overview.update(cx, |view, cx| {
            view.set_status(status(PluginState::Current), cx)
        });
        window.render_frame(cx);
        assert_eq!(
            window.find("plugin-status").label(),
            Some("Plugin installed")
        );
        assert!(
            window
                .try_find_by_label("Close Euro Truck Simulator 2 first.")
                .is_none()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn a_map_is_deleted_only_after_the_second_click(cx: &mut TestAppContext) {
    let package = |id: &str, module: &str| PublishedMap {
        id: id.into(),
        game: Some("ets2".into()),
        module: Some(module.into()),
        size_bytes: 13_800_000,
        built_ms: 0,
        profile: companion_service::ProfileRef {
            id: "41686D6164".into(),
            name: "Ahmad".into(),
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
            window.find("map-row-1").label(),
            Some("ETS2 usa for Ahmad, 13.8 MB")
        );
        window.click("delete-map-1", cx);
        window.render_frame(cx);
        // Asked once; nothing is deleted yet.
        assert!(api.deleted.lock().unwrap().is_empty());
        window.click("keep-map-1", cx);
        window.render_frame(cx);
        assert!(window.find("delete-map-1").visible(), "keeping goes back");
        window.click("delete-map-1", cx);
        window.render_frame(cx);
        window.click("confirm-delete-map-1", cx);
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
        id: id.into(),
        name: name.into(),
        active,
        mods: (!mods.is_empty()).then(|| companion_service::ProfileMods {
            module: Some("europe".into()),
            mod_count: mods.len(),
            promods: false,
            mods: mods.iter().map(|m| (*m).to_owned()).collect(),
        }),
        blocked: mods.is_empty().then(|| companion_service::MapBuildProblem {
            what: "CabPilot cannot find the file of the profile.".into(),
            recovery: "Open the profile once in the game.".into(),
        }),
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
                "41686D6164",
                "Ahmad",
                true,
                &["PE-BASE1", "PE-BASE2"],
                Some(true),
            ),
            profile("5A6F", "Zo", false, &["ProMods"], None),
            profile("4661697A", "Faiz", false, &[], None),
        ],
        ..AdminStatus::default()
    };
    let api = Arc::new(MapApi::default());
    let (handle, _) = open_maps_with(cx, status, Some(api.clone())).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("profile-detail-0").label(),
            Some("In the game now · 2 mods · europe · Map is up to date")
        );
        assert_eq!(
            window.find("profile-detail-1").label(),
            Some("1 mod · europe · No map built yet")
        );
        window.click("build-map-1", cx);
    })
    .unwrap();
    assert_eq!(*api.calls.lock().unwrap(), ["start"]);
    assert_eq!(api.profile.lock().unwrap().as_deref(), Some("5A6F"));

    // A profile whose file cannot be read cannot be built, and says what to do.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("profile-detail-2").label(),
            Some("No map built yet")
        );
        window.click("build-map-2", cx);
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
            profile("41686D6164", "Ahmad", false, &["a"], Some(true)),
            profile("4661697A", "Faiz", false, &["b"], None),
        ],
        map_packages: vec![PublishedMap {
            id: "blake3:x".into(),
            game: Some("ets2".into()),
            module: Some("europe".into()),
            size_bytes: 13_800_000,
            built_ms: 0,
            profile: companion_service::ProfileRef {
                id: "41686D6164".into(),
                name: "Ahmad".into(),
            },
            source_map_id: "blake3:source".into(),
        }],
        ..AdminStatus::default()
    };
    let (handle, _) = open_maps(cx, status).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("build-map-0").label(),
            Some("Build again for Ahmad")
        );
        assert_eq!(
            window.find("build-map-1").label(),
            Some("Build map for Faiz")
        );
        // Ahmad's map is listed with Ahmad, not apart as another map.
        assert!(window.find("map-row-0").visible());
        assert!(window.try_find_by_label("Other maps").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn without_profiles_there_is_nothing_to_build_and_it_says_so(cx: &mut TestAppContext) {
    let api = Arc::new(MapApi::default());
    let (handle, _) = open_maps_with(cx, AdminStatus::default(), Some(api.clone())).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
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
        maps.update(cx, |view, cx| {
            view.set_status(
                AdminStatus {
                    map_build: MapBuildState::Running(MapBuildPhase::Tiling),
                    map_build_percent: 42,
                    ..one_profile()
                },
                cx,
            );
        });
        window.render_frame(cx);
        assert_eq!(
            window.find("map-build-progress").label(),
            Some("Drawing the roads…: 42% done")
        );
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        maps.update(cx, |view, cx| {
            view.set_status(map_status(MapBuildState::Canceled), cx);
        });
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

/// What the Overview's setup buttons were asked to do.
#[derive(Default)]
struct StepCalls(Mutex<Vec<&'static str>>);

#[gpui_kit::test]
async fn the_setup_steps_show_what_is_done_and_their_buttons_go_where_they_say(
    cx: &mut TestAppContext,
) {
    use cabpilot_desktop::features::overview::OverviewActions;
    use std::rc::Rc;

    let calls = Arc::new(StepCalls::default());
    cx.update(gpui_kit::init);
    let (handle, overview) = cx
        .update(|cx| {
            let calls = Arc::clone(&calls);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(760.), px(900.)),
                    ))),
                    ..Default::default()
                },
                cx,
                move |_, cx| {
                    let actions = OverviewActions {
                        open_maps: {
                            let calls = Arc::clone(&calls);
                            Rc::new(move |_, _| calls.0.lock().unwrap().push("maps"))
                        },
                        add_device: Rc::new(move |_, _| calls.0.lock().unwrap().push("device")),
                    };
                    cx.new(|_| Overview::new(AdminStatus::default()).with_actions(actions))
                },
            )
        })
        .await
        .expect("open test window");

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
    assert_eq!(*calls.0.lock().unwrap(), ["maps", "device"]);

    // A published map only counts once it is current for the profile in the game.
    let mut done = AdminStatus {
        plugin: PluginState::Current,
        map_profiles: vec![profile("41686D6164", "Ahmad", true, &["a"], Some(false))],
        map_packages: vec![PublishedMap {
            id: "blake3:x".into(),
            game: Some("ets2".into()),
            module: Some("europe".into()),
            size_bytes: 13_800_000,
            built_ms: 0,
            profile: companion_service::ProfileRef {
                id: "41686D6164".into(),
                name: "Ahmad".into(),
            },
            source_map_id: "blake3:source".into(),
        }],
        devices: vec![companion_service::DeviceEntry {
            id: "d1".into(),
            name: "Tablet".into(),
            paired_at_ms: 0,
            last_seen_ms: 0,
        }],
        ..AdminStatus::default()
    };
    let package_owner = done.map_packages[0].profile.id.clone();
    done.map_packages[0].profile.id = "other-profile".into();
    done.map_profiles[0].map.as_mut().unwrap().up_to_date = true;
    cx.update_window(handle, |_, window, cx| {
        overview.update(cx, |view, cx| view.set_status(done.clone(), cx));
        window.render_frame(cx);
        assert_eq!(window.find("setup-progress").label(), Some("2 of 3 done"));
        assert_eq!(
            window.find("map-step").label(),
            Some("No map ready for Ahmad")
        );
    })
    .unwrap();
    done.map_packages[0].profile.id = package_owner;
    done.map_profiles[0].map.as_mut().unwrap().up_to_date = false;
    cx.update_window(handle, |_, window, cx| {
        overview.update(cx, |view, cx| view.set_status(done.clone(), cx));
        window.render_frame(cx);
        assert_eq!(window.find("setup-progress").label(), Some("2 of 3 done"));
        assert_eq!(
            window.find("map-step").label(),
            Some("Map for Ahmad needs rebuilding")
        );
        assert!(window.find("open-maps").visible());
    })
    .unwrap();
    done.map_profiles[0].map.as_mut().unwrap().up_to_date = true;
    cx.update_window(handle, |_, window, cx| {
        overview.update(cx, |view, cx| view.set_status(done, cx));
        window.render_frame(cx);
        assert_eq!(window.find("setup-progress").label(), Some("3 of 3 done"));
        assert_eq!(
            window.find("map-step").label(),
            Some("Map for Ahmad ready for your tablet")
        );
        assert_eq!(window.find("device-step").label(), Some("1 device paired"));
        assert!(window.try_find("open-maps").is_none());
        assert!(window.try_find("setup-add-device").is_none());
    })
    .unwrap();
}
