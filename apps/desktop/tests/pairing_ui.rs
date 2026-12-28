//! UI integration tests for the Devices page, the pairing dialogs and what the
//! shell wires between pages: real components in a headless window, driven by
//! clicks and keys, with a fake service behind the same `AdminApi` the app uses.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use cabpilot_desktop::i18n::{self, Language};
use cabpilot_desktop::platform::take_quit_request;
use cabpilot_desktop::settings::{self, CloseAction, ThemePreference};
use cabpilot_desktop::shell::{Page, Shell};
use companion_service::{
    AdminApi, AdminStatus, ApprovalPrompt, CommandError, DeviceEntry, DiscoveryState, PairingCode,
    PairingEnd, PairingState, PluginState, ServerProblem, ServerState,
};
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Entity, Pixels, TestAppContext, VisualTestContext,
    WindowBounds, WindowOptions, px, size,
};

const PC: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 5);

#[derive(Default)]
struct Fake {
    status: Mutex<AdminStatus>,
    calls: Mutex<Vec<String>>,
    begin_error: Mutex<Option<CommandError>>,
    revoke_error: Mutex<Option<CommandError>>,
}

impl Fake {
    fn new(status: AdminStatus) -> Arc<Self> {
        Arc::new(Self {
            status: Mutex::new(status),
            ..Self::default()
        })
    }

    fn status_mut(&self) -> MutexGuard<'_, AdminStatus> {
        self.status.lock().unwrap()
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn record(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }
}

fn code(address: Ipv4Addr, seconds: u64) -> PairingCode {
    PairingCode::new(
        "cabpilot://pair?v=1&id=0123456789abcdef0123456789abcdef&h=192.168.1.5&p=47890&fp=9x_RXxCV9TG0w6imWONYYOGSUC38g0vZlQKuIAZBx8Q&s=TESTSECRETTESTSECRETTESTSECRETTESTSECRETTES".to_owned(),
        address,
        47890,
        Instant::now() + Duration::from_secs(seconds),
    )
}

impl AdminApi for Fake {
    fn status(&self) -> AdminStatus {
        self.status_mut().clone()
    }

    fn begin_pairing(&self, address: Option<Ipv4Addr>) -> Result<(), CommandError> {
        self.record(format!(
            "begin:{}",
            address.map_or("default".to_owned(), |a| a.to_string())
        ));
        if let Some(error) = self.begin_error.lock().unwrap().clone() {
            return Err(error);
        }
        self.status_mut().pairing = PairingState::Showing(code(address.unwrap_or(PC), 120));
        Ok(())
    }

    fn cancel_pairing(&self) {
        self.record("cancel".to_owned());
        self.status_mut().pairing = PairingState::Idle;
    }

    fn answer_approval(&self, id: u64, allow: bool) -> bool {
        self.record(format!("answer:{id}:{allow}"));
        let mut status = self.status_mut();
        if status
            .approval
            .as_ref()
            .is_some_and(|prompt| prompt.id == id)
        {
            status.approval = None;
            true
        } else {
            false
        }
    }

    fn revoke_device(&self, id: &str) -> Result<(), CommandError> {
        self.record(format!("revoke:{id}"));
        if let Some(error) = self.revoke_error.lock().unwrap().clone() {
            return Err(error);
        }
        self.status_mut().devices.retain(|device| device.id != id);
        Ok(())
    }
}

fn running() -> AdminStatus {
    AdminStatus {
        server: ServerState::Running {
            addresses: vec![PC],
            port: 47890,
        },
        ..AdminStatus::default()
    }
}

fn tablet() -> DeviceEntry {
    DeviceEntry {
        id: "d1".to_owned(),
        name: "Pixel Tablet".to_owned(),
        paired_at_ms: 1,
        last_seen_ms: 0,
        connected: false,
    }
}

fn prompt(id: u64, name: &str) -> ApprovalPrompt {
    ApprovalPrompt {
        id,
        device_name: name.to_owned(),
        peer: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)),
        expires_at: Instant::now() + Duration::from_secs(60),
    }
}

async fn open_shell(cx: &mut TestAppContext, api: Arc<Fake>) -> (AnyWindowHandle, Entity<Shell>) {
    open_shell_with_options(cx, api, 560., true).await
}

async fn open_shell_with_options(
    cx: &mut TestAppContext,
    api: Arc<Fake>,
    height: f32,
    tray_available: bool,
) -> (AnyWindowHandle, Entity<Shell>) {
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(780.), px(height)),
                ))),
                ..Default::default()
            },
            cx,
            move |window, cx| cx.new(|cx| Shell::new(api, tray_available, window, cx)),
        )
    })
    .await
    .expect("open test window")
}

/// Run one status poll, as the app's loop would, and draw.
fn poll(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    cx.update_window(handle, |_, window, cx| {
        shell.update(cx, |shell, cx| shell.refresh(window, cx));
        window.render_frame(cx);
    })
    .unwrap();
}

fn click(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &'static str) {
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &'static str) {
    cx.update_window(handle, |_, window, cx| {
        window.press(key, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn go_to_devices(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    cx.update_window(handle, |_, window, cx| {
        shell.update(cx, |shell, cx| shell.select_page(Page::Devices, cx));
        window.render_frame(cx);
    })
    .unwrap();
}

fn label(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &'static str) -> Option<String> {
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window
            .try_find(id)
            .and_then(|element| element.label().map(str::to_owned))
    })
    .unwrap()
}

fn visible(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &'static str) -> bool {
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some_and(|element| element.visible())
    })
    .unwrap()
}

fn dialog_open(cx: &mut TestAppContext, handle: AnyWindowHandle) -> bool {
    cx.update_window(handle, |_, window, cx| window.has_active_dialog(cx))
        .unwrap()
}

// ---------------------------------------------------------------- the page

#[gpui_kit::test]
async fn the_devices_page_lists_devices_and_is_quiet_when_the_pc_is_ready(cx: &mut TestAppContext) {
    let mut status = running();
    status.devices = vec![tablet()];
    let (handle, shell) = open_shell(cx, Fake::new(status)).await;
    go_to_devices(cx, handle, &shell);

    assert_eq!(label(cx, handle, "server-line"), None);
    assert_eq!(
        label(cx, handle, "device-d1").as_deref(),
        Some("Pixel Tablet")
    );
    assert!(visible(cx, handle, "revoke-d1"));
    assert!(!visible(cx, handle, "no-devices"));
}

#[gpui_kit::test]
async fn with_no_devices_the_page_says_so_and_how_to_add_one(cx: &mut TestAppContext) {
    let (handle, shell) = open_shell(cx, Fake::new(running())).await;
    go_to_devices(cx, handle, &shell);
    assert!(visible(cx, handle, "no-devices"));
    assert!(visible(cx, handle, "add-device"));
}

#[gpui_kit::test]
async fn a_server_that_cannot_listen_explains_what_to_do(cx: &mut TestAppContext) {
    let status = AdminStatus {
        server: ServerState::Failed(ServerProblem::PortInUse { port: 47890 }),
        discovery: DiscoveryState::Failed("no usable interface".to_owned()),
        ..AdminStatus::default()
    };
    let (handle, shell) = open_shell(cx, Fake::new(status)).await;
    go_to_devices(cx, handle, &shell);
    assert!(visible(cx, handle, "server-problem"));
    assert!(visible(cx, handle, "discovery-note"));
    assert!(
        !visible(cx, handle, "server-line"),
        "the alert replaces the summary line"
    );
}

#[gpui_kit::test]
async fn the_page_follows_the_service_when_a_device_appears(cx: &mut TestAppContext) {
    let api = Fake::new(running());
    let (handle, shell) = open_shell(cx, api.clone()).await;
    go_to_devices(cx, handle, &shell);
    assert!(visible(cx, handle, "no-devices"));

    api.status_mut().devices.push(tablet());
    poll(cx, handle, &shell);
    assert!(visible(cx, handle, "device-d1"));
    assert!(!visible(cx, handle, "no-devices"));
}

// ------------------------------------------------------------- add a device

#[gpui_kit::test]
async fn add_device_shows_a_code_and_cancel_withdraws_it(cx: &mut TestAppContext) {
    let api = Fake::new(running());
    let (handle, shell) = open_shell(cx, api.clone()).await;
    go_to_devices(cx, handle, &shell);

    click(cx, handle, "add-device");
    assert!(dialog_open(cx, handle));
    assert_eq!(api.calls(), ["begin:default"]);
    assert_eq!(
        label(cx, handle, "pairing-state").as_deref(),
        Some("Scan the code")
    );
    assert!(visible(cx, handle, "pairing-qr"));
    assert!(
        label(cx, handle, "pairing-countdown")
            .is_some_and(|text| text.starts_with("Code expires in 1:5")
                || text.starts_with("Code expires in 2:0")),
        "{:?}",
        label(cx, handle, "pairing-countdown")
    );

    click(cx, handle, "pairing-cancel");
    assert!(!dialog_open(cx, handle));
    assert!(
        api.calls().iter().any(|call| call == "cancel"),
        "{:?}",
        api.calls()
    );
    poll(cx, handle, &shell);
    assert!(!cx.read_entity(&shell, |shell, _| shell.add_device_open()));
}

#[gpui_kit::test]
async fn the_link_of_the_code_can_be_copied_for_a_device_without_a_camera(cx: &mut TestAppContext) {
    let api = Fake::new(running());
    let (handle, shell) = open_shell(cx, api.clone()).await;
    go_to_devices(cx, handle, &shell);
    click(cx, handle, "add-device");
    assert!(
        cx.read_from_clipboard().is_none(),
        "nothing is copied unasked"
    );

    click(cx, handle, "pairing-copy-link");
    let PairingState::Showing(code) = api.status().pairing else {
        panic!("the code is still on offer");
    };
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(code.link().to_owned())
    );
    assert!(dialog_open(cx, handle));
}

#[gpui_kit::test]
async fn escape_closes_the_dialog_and_withdraws_the_code(cx: &mut TestAppContext) {
    let api = Fake::new(running());
    let (handle, shell) = open_shell(cx, api.clone()).await;
    go_to_devices(cx, handle, &shell);
    click(cx, handle, "add-device");
    assert!(dialog_open(cx, handle));

    press(cx, handle, "escape");
    poll(cx, handle, &shell);
    assert!(!dialog_open(cx, handle));
    assert!(
        api.calls().iter().any(|call| call == "cancel"),
        "{:?}",
        api.calls()
    );
    assert!(!cx.read_entity(&shell, |shell, _| shell.add_device_open()));
    assert_eq!(
        api.status().pairing,
        PairingState::Idle,
        "no code stays open"
    );

    // And the dialog can be opened again afterwards.
    click(cx, handle, "add-device");
    assert!(dialog_open(cx, handle));
}

#[gpui_kit::test]
async fn when_no_code_can_be_made_the_dialog_says_why(cx: &mut TestAppContext) {
    let api = Fake::new(AdminStatus {
        server: ServerState::Failed(ServerProblem::NoNetwork),
        ..AdminStatus::default()
    });
    *api.begin_error.lock().unwrap() = Some(CommandError::NetworkNotRunning);
    let (handle, shell) = open_shell(cx, api.clone()).await;
    go_to_devices(cx, handle, &shell);

    click(cx, handle, "add-device");
    assert_eq!(
        label(cx, handle, "pairing-state").as_deref(),
        Some("A code can’t be made")
    );
    assert!(visible(cx, handle, "pairing-unavailable"));
    assert!(
        !visible(cx, handle, "pairing-qr"),
        "no code is drawn without a code"
    );
    click(cx, handle, "pairing-close");
    assert!(!dialog_open(cx, handle));
}

#[gpui_kit::test]
async fn an_expired_code_offers_a_new_one(cx: &mut TestAppContext) {
    let api = Fake::new(running());
    let (handle, shell) = open_shell(cx, api.clone()).await;
    go_to_devices(cx, handle, &shell);
    click(cx, handle, "add-device");

    api.status_mut().pairing = PairingState::Ended(PairingEnd::Expired);
    poll(cx, handle, &shell);
    assert_eq!(
        label(cx, handle, "pairing-state").as_deref(),
        Some("The code expired")
    );
    assert!(
        !visible(cx, handle, "pairing-qr"),
        "an expired code is not drawn"
    );

    click(cx, handle, "pairing-new-code");
    assert_eq!(
        api.calls()
            .iter()
            .filter(|c| c.starts_with("begin"))
            .count(),
        2
    );
    assert_eq!(
        label(cx, handle, "pairing-state").as_deref(),
        Some("Scan the code")
    );
    assert!(visible(cx, handle, "pairing-qr"));
}

/// The right edges of `inner` and `outer`: words that do not wrap push the first past the second.
fn right_edges(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    inner: &'static str,
    outer: &'static str,
) -> (Pixels, Pixels) {
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        (
            window.find(inner).bounds().right(),
            window.find(outer).bounds().right(),
        )
    })
    .unwrap()
}

#[gpui_kit::test]
async fn the_result_of_pairing_wraps_inside_the_dialog(cx: &mut TestAppContext) {
    let api = Fake::new(running());
    let (handle, shell) = open_shell(cx, api.clone()).await;
    cx.update(|cx| i18n::set_language(Language::German, cx));
    go_to_devices(cx, handle, &shell);
    click(cx, handle, "add-device");

    let paired = PairingEnd::Paired {
        device_name: "A tablet with a very long name ".repeat(5),
    };
    for end in [paired, PairingEnd::Expired, PairingEnd::NotCompleted] {
        api.status_mut().pairing = PairingState::Ended(end.clone());
        poll(cx, handle, &shell);
        let (words, dialog) = right_edges(cx, handle, "pairing-result", "pairing-state");
        assert!(words <= dialog, "{end:?}: {words:?} is past {dialog:?}");
    }
}

#[gpui_kit::test]
async fn add_device_stays_in_the_smallest_window_beside_the_longest_line(cx: &mut TestAppContext) {
    let api = Fake::new(AdminStatus::default());
    let (handle, shell) = open_shell(cx, api).await;
    cx.update(|cx| i18n::set_language(Language::BrazilianPortuguese, cx));
    VisualTestContext::from_window(handle, cx).simulate_resize(size(px(640.), px(480.)));
    go_to_devices(cx, handle, &shell);

    let (button, page) = right_edges(cx, handle, "add-device", "no-devices");
    assert!(button <= page, "{button:?} is past {page:?}");
}

#[gpui_kit::test]
async fn several_networks_offer_a_choice_that_makes_a_code_for_that_address(
    cx: &mut TestAppContext,
) {
    let other = Ipv4Addr::new(10, 0, 0, 7);
    let api = Fake::new(AdminStatus {
        server: ServerState::Running {
            addresses: vec![other, PC],
            port: 47890,
        },
        ..AdminStatus::default()
    });
    let (handle, shell) = open_shell(cx, api.clone()).await;
    go_to_devices(cx, handle, &shell);
    click(cx, handle, "add-device");
    assert!(visible(cx, handle, "pairing-address"));
}

#[gpui_kit::test]
async fn one_network_shows_no_choice(cx: &mut TestAppContext) {
    let (handle, shell) = open_shell(cx, Fake::new(running())).await;
    go_to_devices(cx, handle, &shell);
    click(cx, handle, "add-device");
    assert!(!visible(cx, handle, "pairing-address"));
}

// ------------------------------------------------------------ approval

#[gpui_kit::test]
async fn a_device_waiting_for_approval_opens_the_dialog_by_itself_and_allow_answers_it(
    cx: &mut TestAppContext,
) {
    let api = Fake::new(running());
    let (handle, shell) = open_shell(cx, api.clone()).await;
    // The window is on the Overview page and no dialog is open.
    assert!(!dialog_open(cx, handle));

    api.status_mut().approval = Some(prompt(7, "Pixel Tablet"));
    poll(cx, handle, &shell);
    assert!(
        dialog_open(cx, handle),
        "a request must always be answerable"
    );
    assert_eq!(
        label(cx, handle, "pairing-state").as_deref(),
        Some("Allow “Pixel Tablet”?")
    );
    assert!(
        api.calls().is_empty(),
        "opening it for a request makes no new code"
    );

    click(cx, handle, "approval-allow");
    assert_eq!(api.calls(), ["answer:7:true"]);

    // The service then reports the device as paired.
    api.status_mut().pairing = PairingState::Ended(PairingEnd::Paired {
        device_name: "Pixel Tablet".to_owned(),
    });
    api.status_mut().devices.push(tablet());
    poll(cx, handle, &shell);
    assert_eq!(
        label(cx, handle, "pairing-state").as_deref(),
        Some("“Pixel Tablet” is paired")
    );
    click(cx, handle, "pairing-done");
    assert!(!dialog_open(cx, handle));
}

#[gpui_kit::test]
async fn deny_answers_no_and_closes(cx: &mut TestAppContext) {
    let api = Fake::new(running());
    let (handle, shell) = open_shell(cx, api.clone()).await;
    api.status_mut().approval = Some(prompt(3, "Stranger"));
    poll(cx, handle, &shell);
    click(cx, handle, "approval-deny");
    assert!(
        api.calls().contains(&"answer:3:false".to_owned()),
        "{:?}",
        api.calls()
    );
    assert!(!dialog_open(cx, handle));
    assert!(api.status().approval.is_none());
}

#[gpui_kit::test]
async fn closing_the_dialog_with_escape_denies_a_waiting_device(cx: &mut TestAppContext) {
    let api = Fake::new(running());
    let (handle, shell) = open_shell(cx, api.clone()).await;
    api.status_mut().approval = Some(prompt(9, "Unsure"));
    poll(cx, handle, &shell);
    assert!(dialog_open(cx, handle));

    press(cx, handle, "escape");
    poll(cx, handle, &shell);
    assert!(
        api.calls().contains(&"answer:9:false".to_owned()),
        "{:?}",
        api.calls()
    );
    assert!(
        api.status().approval.is_none(),
        "dismissing must not leave the request open"
    );
    assert!(
        !dialog_open(cx, handle),
        "and the dialog must not reopen for an answered request"
    );
}

#[gpui_kit::test]
async fn a_request_that_times_out_leaves_the_dialog_usable(cx: &mut TestAppContext) {
    let api = Fake::new(running());
    let (handle, shell) = open_shell(cx, api.clone()).await;
    go_to_devices(cx, handle, &shell);
    click(cx, handle, "add-device");
    api.status_mut().approval = Some(prompt(4, "Slow"));
    poll(cx, handle, &shell);
    assert_eq!(
        label(cx, handle, "pairing-state").as_deref(),
        Some("Allow “Slow”?")
    );

    // The PC stopped waiting (its own timeout) and the code is spent.
    api.status_mut().approval = None;
    api.status_mut().pairing = PairingState::Ended(PairingEnd::NotCompleted);
    poll(cx, handle, &shell);
    assert_eq!(
        label(cx, handle, "pairing-state").as_deref(),
        Some("The code wasn’t used")
    );
    assert!(visible(cx, handle, "pairing-new-code"));
}

// ---------------------------------------------------------------- revoke

#[gpui_kit::test]
async fn revoking_asks_first_and_names_the_device(cx: &mut TestAppContext) {
    let mut status = running();
    status.devices = vec![tablet()];
    let api = Fake::new(status);
    let (handle, shell) = open_shell(cx, api.clone()).await;
    go_to_devices(cx, handle, &shell);

    click(cx, handle, "revoke-d1");
    assert!(dialog_open(cx, handle));
    assert!(
        api.calls().is_empty(),
        "nothing is revoked before the answer"
    );

    // Cancel changes nothing.
    click(cx, handle, "cancel");
    assert!(!dialog_open(cx, handle));
    assert!(api.calls().is_empty());

    click(cx, handle, "revoke-d1");
    click(cx, handle, "ok");
    assert_eq!(api.calls(), ["revoke:d1"]);
    poll(cx, handle, &shell);
    assert!(visible(cx, handle, "no-devices"));
}

#[gpui_kit::test]
async fn a_failed_revoke_is_reported_not_swallowed(cx: &mut TestAppContext) {
    let mut status = running();
    status.devices = vec![tablet()];
    let api = Fake::new(status);
    *api.revoke_error.lock().unwrap() = Some(CommandError::DeviceListNotSaved);
    let (handle, shell) = open_shell(cx, api.clone()).await;
    go_to_devices(cx, handle, &shell);
    click(cx, handle, "revoke-d1");
    click(cx, handle, "ok");

    assert_eq!(api.calls(), ["revoke:d1"]);
    poll(cx, handle, &shell);
    assert!(
        visible(cx, handle, "device-d1"),
        "the device is still listed"
    );
    let notifications = cx
        .update_window(handle, |_, window, cx| window.notifications(cx).len())
        .unwrap();
    assert_eq!(notifications, 1, "the administrator is told");
}

// ---------------------------------------------------------------- between pages

#[gpui_kit::test]
async fn the_setup_steps_lead_to_the_maps_page_and_the_pairing_dialog(cx: &mut TestAppContext) {
    let api = Fake::new(running());
    // Tall enough for every setup step: the page scrolls in a small window.
    let (handle, shell) = open_shell_with_options(cx, api.clone(), 900., true).await;

    click(cx, handle, "open-maps");
    assert_eq!(cx.update(|cx| shell.read(cx).page()), Page::Maps);

    cx.update(|cx| shell.update(cx, |shell, cx| shell.select_page(Page::Overview, cx)));
    click(cx, handle, "setup-add-device");
    assert!(dialog_open(cx, handle));
    assert_eq!(api.calls(), ["begin:default"]);
}

#[gpui_kit::test]
async fn a_theme_chosen_in_settings_is_the_one_in_force(cx: &mut TestAppContext) {
    let (handle, shell) = open_shell(cx, Fake::new(running())).await;
    cx.update(|cx| shell.update(cx, |shell, cx| shell.select_page(Page::Settings, cx)));

    click(cx, handle, "theme-dark");
    assert_eq!(
        cx.update(|cx| settings::current(cx).theme),
        ThemePreference::Dark
    );
    click(cx, handle, "theme-light");
    assert_eq!(
        cx.update(|cx| settings::current(cx).theme),
        ThemePreference::Light
    );
}

#[gpui_kit::test]
async fn the_language_dropdown_updates_the_desktop_interface(cx: &mut TestAppContext) {
    let (handle, _) = open_shell(cx, Fake::new(running())).await;
    click(cx, handle, "nav-settings");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("settings-language").value(), Some("English"));
        window.within("settings-language").click("input", cx);
        window.press("down", cx);
        window.press("enter", cx);
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(settings::current(cx).language, Language::Indonesian);
        assert_eq!(
            window.find("settings-language").value(),
            Some("Bahasa Indonesia")
        );
        assert_eq!(window.find("nav-settings").label(), Some("Pengaturan"));
        window.click("nav-overview", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("setup-progress").label(),
            Some("0 dari 3 selesai")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn the_sidebar_and_window_close_share_the_exit_confirmation(cx: &mut TestAppContext) {
    let (handle, _) = open_shell(cx, Fake::new(running())).await;
    click(cx, handle, "nav-quit");
    assert!(visible(cx, handle, "exit-keep-in-tray"));
    press(cx, handle, "escape");
    assert!(!dialog_open(cx, handle));

    let mut window = VisualTestContext::from_window(handle, cx);
    assert!(!window.simulate_close());
    assert!(!window.simulate_close());
    assert!(visible(cx, handle, "exit-quit"));
    press(cx, handle, "escape");
    assert!(
        !dialog_open(cx, handle),
        "repeated close requests open only one dialog"
    );

    assert!(!window.simulate_close());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("exit-keep-in-tray", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.windows().is_empty()));
}

#[gpui_kit::test]
async fn a_remembered_choice_closes_the_window_without_asking(cx: &mut TestAppContext) {
    let (handle, _) = open_shell(cx, Fake::new(running())).await;
    let mut window = VisualTestContext::from_window(handle, cx);
    assert!(!window.simulate_close());
    click(cx, handle, "exit-remember");
    click(cx, handle, "exit-keep-in-tray");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| settings::current(cx).close),
        CloseAction::Tray
    );
    assert!(cx.update(|cx| cx.windows().is_empty()));
}

#[gpui_kit::test]
async fn without_a_tray_the_exit_dialog_can_cancel_or_request_quit(cx: &mut TestAppContext) {
    let (handle, _) = open_shell_with_options(cx, Fake::new(running()), 480., false).await;
    click(cx, handle, "nav-quit");
    assert!(!visible(cx, handle, "exit-keep-in-tray"));
    assert!(visible(cx, handle, "exit-quit"));
    assert!(!take_quit_request());

    click(cx, handle, "close");
    assert!(!dialog_open(cx, handle));
    assert!(!take_quit_request());

    click(cx, handle, "nav-quit");
    click(cx, handle, "exit-quit");
    assert!(take_quit_request());
}

#[gpui_kit::test]
async fn settings_show_and_change_what_closing_the_window_does(cx: &mut TestAppContext) {
    let (handle, _) = open_shell(cx, Fake::new(running())).await;
    click(cx, handle, "nav-settings");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("settings-close").value(), Some("Ask me"));
        // Changed elsewhere, as by the question at closing, and in another language.
        i18n::set_language(Language::German, cx);
        let changed = settings::Settings {
            language: Language::German,
            close: CloseAction::Tray,
            ..settings::current(cx)
        };
        cx.set_global(changed);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("settings-close").value(),
            Some("Im Infobereich behalten")
        );
        window.within("settings-close").click("input", cx);
        window.render_frame(cx);
        window.press("down", cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| settings::current(cx).close),
        CloseAction::Quit
    );
}

#[gpui_kit::test]
async fn words_about_a_games_folder_lead_to_its_card_in_settings(cx: &mut TestAppContext) {
    let status = AdminStatus {
        plugins: companion_service::Plugins {
            ets2: PluginState::GameNotFound,
            ats: PluginState::ChosenFolderInvalid,
        },
        ..running()
    };
    let (handle, _) = open_shell(cx, Fake::new(status)).await;
    click(cx, handle, "open-settings-ats");
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    assert!(visible(cx, handle, "choose-ats-install"));
    assert!(!visible(cx, handle, "theme-dark"));
}
