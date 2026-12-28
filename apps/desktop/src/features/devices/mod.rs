//! The Devices page: the server's state, the paired devices and the command to
//! add one. Stateless: the shell owns every command, this only draws the
//! current status and reports clicks.

use std::rc::Rc;

use companion_service::{AdminStatus, DeviceEntry, DiscoveryState, ServerState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Role, ScrollHandle, SharedString, TestSupportExt as _, Window, div, px,
};

use crate::i18n::{self, Language, tr};
use crate::shell::Page;
use crate::time_text::ago;
use crate::ui::icons;
use crate::ui::page::{page_title, scrollable_page};
use crate::ui::server_problem::server_problem;
use crate::ui::theme::CARD_RADIUS;

/// Reports a click on "Add device…".
pub type AddDeviceHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// Reports a click on "Revoke…" for one device.
pub type RevokeHandler = Rc<dyn Fn(&DeviceEntry, &mut Window, &mut App)>;

/// What the page asks the shell to do.
pub struct DevicesActions {
    pub add_device: AddDeviceHandler,
    pub revoke: RevokeHandler,
}

impl std::fmt::Debug for DevicesActions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DevicesActions").finish_non_exhaustive()
    }
}

/// The one-line note under the page title, only when the PC is not yet ready for devices. A PC that is ready needs
/// no line: the Add device dialog picks the network.
pub fn server_line(status: &AdminStatus, t: Language) -> Option<SharedString> {
    match &status.server {
        ServerState::Running { .. } => None,
        ServerState::Starting => Some(tr!(t, "server_line_starting")),
        ServerState::Stopped => Some(tr!(t, "server_line_stopped")),
        ServerState::Failed(_) => None, // shown as an alert with its recovery
    }
}

/// How one device row reads: pairing age and last use.
pub fn device_detail(device: &DeviceEntry, now_ms: u64, t: Language) -> SharedString {
    let paired = ago(now_ms, device.paired_at_ms, t).map(|when| tr!(t, "paired_ago", when = &when));
    let seen = if device.connected {
        tr!(t, "connected_now")
    } else {
        ago(now_ms, device.last_seen_ms, t).map_or_else(
            || tr!(t, "not_seen_yet"),
            |when| tr!(t, "last_seen_ago", when = &when),
        )
    };
    if let Some(paired) = paired {
        format!("{paired} · {seen}").into()
    } else {
        seen
    }
}

pub fn devices_page(
    status: &AdminStatus,
    now_ms: u64,
    actions: &DevicesActions,
    scroll: &ScrollHandle,
    cx: &App,
) -> impl IntoElement {
    let add = Rc::clone(&actions.add_device);
    let t = i18n::current(cx);

    let mut page = scrollable_page("devices")
        .track_scroll(scroll)
        .gap_4()
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(page_title(tr!(t, "devices_title")))
                        .children(server_line(status, t).map(|line| {
                            div()
                                .id("server-line")
                                .role(Role::Status)
                                .test_support()
                                .aria_label(line.clone())
                                .text_color(cx.theme().muted_foreground)
                                .child(line)
                        })),
                )
                .child(
                    Button::new("add-device")
                        .flex_none()
                        .primary()
                        .icon(IconName::Plus)
                        .label(tr!(t, "add_device_button"))
                        .disabled(status.startup_problem.is_some())
                        .on_click(move |event, window, cx| add(event, window, cx)),
                ),
        );

    if let ServerState::Failed(problem) = &status.server {
        page = page.child(
            div()
                .id("server-problem")
                .test_support()
                .aria_label(t.server_problem(problem).what)
                .child(server_problem("server-problem-alert", problem, cx)),
        );
    }
    if let DiscoveryState::Failed(why) = &status.discovery {
        page = page.child(
            div()
                .id("discovery-note")
                .test_support()
                .aria_label(tr!(t, "discovery_unavailable_label"))
                .text_color(cx.theme().muted_foreground)
                .child(tr!(t, "discovery_unavailable", why = why)),
        );
    }

    if status.startup_problem.is_some() {
        page
    } else if status.devices.is_empty() {
        page.child(
            v_flex()
                .id("no-devices")
                .test_support()
                .aria_label(tr!(t, "no_devices"))
                .flex_1()
                .items_center()
                .justify_center()
                .gap_1()
                .text_color(cx.theme().muted_foreground)
                .child(icons::of(Page::Devices).large())
                .child(
                    div()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(tr!(t, "no_devices")),
                )
                .child(div().text_center().child(tr!(t, "no_devices_hint"))),
        )
    } else {
        let mut list = v_flex()
            .id("device-list")
            .border_1()
            .border_color(cx.theme().border)
            .rounded(px(CARD_RADIUS));
        for (index, device) in status.devices.iter().enumerate() {
            let revoke = Rc::clone(&actions.revoke);
            let entry = device.clone();
            let id: SharedString = format!("revoke-{}", device.id).into();
            let row_id: SharedString = format!("device-{}", device.id).into();
            let mut row = h_flex()
                .id(row_id)
                .test_support()
                .aria_label(device.name.clone())
                .items_center()
                .justify_between()
                .gap_4()
                .px_4()
                .py_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(device.name.clone()),
                        )
                        .child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(device_detail(device, now_ms, t)),
                        ),
                )
                .child(
                    div().flex_none().child(
                        Button::new(id)
                            .outline()
                            .label(tr!(t, "revoke_button"))
                            .on_click(move |_, window, cx| revoke(&entry, window, cx)),
                    ),
                );
            if index > 0 {
                row = row.border_t_1().border_color(cx.theme().border);
            }
            list = list.child(row);
        }
        page.child(list)
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use companion_service::ServerProblem;

    use super::*;

    fn device(paired: u64, seen: u64) -> DeviceEntry {
        DeviceEntry {
            id: "d1".into(),
            name: "Tablet".into(),
            paired_at_ms: paired,
            last_seen_ms: seen,
            connected: false,
        }
    }

    #[test]
    fn the_server_line_appears_only_while_the_pc_is_not_ready() {
        let t = Language::English;
        let status = AdminStatus {
            server: ServerState::Running {
                addresses: vec![Ipv4Addr::new(10, 0, 0, 5), Ipv4Addr::new(192, 168, 1, 9)],
                port: 47890,
            },
            ..AdminStatus::default()
        };
        assert_eq!(server_line(&status, t), None);
        let starting = AdminStatus {
            server: ServerState::Starting,
            ..AdminStatus::default()
        };
        assert_eq!(server_line(&starting, t).as_deref(), Some("Getting ready…"));
        let failed = AdminStatus {
            server: ServerState::Failed(ServerProblem::NoNetwork),
            ..AdminStatus::default()
        };
        assert_eq!(server_line(&failed, t), None);
    }

    #[test]
    fn a_device_row_says_when_it_was_paired_and_last_seen() {
        let t = Language::English;
        let now = 100 * 86_400_000;
        assert_eq!(
            device_detail(&device(now - 3 * 86_400_000, now - 120_000), now, t),
            "Paired 3 days ago · Last seen 2 minutes ago"
        );
        assert_eq!(
            device_detail(&device(now - 3_600_000, 0), now, t),
            "Paired 1 hour ago · Not seen yet"
        );
        let mut streaming = device(now - 3_600_000, now - 120_000);
        streaming.connected = true;
        assert_eq!(
            device_detail(&streaming, now, t),
            "Paired 1 hour ago · Connected now"
        );
    }
}
