//! The Devices page: the server's state, the paired devices and the command to
//! add one. Stateless: the shell owns every command, this only draws the
//! current status and reports clicks.

use std::rc::Rc;

use companion_service::{AdminStatus, DeviceEntry, DiscoveryState, ServerState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Role, SharedString, TestSupportExt as _, Window, div, px};

use crate::i18n::{self, Catalog};
use crate::time_text::ago;
use crate::ui::server_problem::server_problem;
use crate::ui::theme::{PAGE_PADDING, TITLE_SIZE};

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
pub fn server_line(status: &AdminStatus, t: &Catalog) -> Option<String> {
    match &status.server {
        ServerState::Running { .. } => None,
        ServerState::Starting => Some(t.server_line_starting.to_owned()),
        ServerState::Stopped => Some(t.server_line_stopped.to_owned()),
        ServerState::Failed(_) => None, // shown as an alert with its recovery
    }
}

/// How one device row reads: pairing age and last use.
pub fn device_detail(device: &DeviceEntry, now_ms: u64, t: &Catalog) -> String {
    let paired =
        ago(now_ms, device.paired_at_ms, t).map_or_else(String::new, |when| (t.paired_ago)(&when));
    let seen = ago(now_ms, device.last_seen_ms, t).map_or_else(
        || t.not_seen_yet.to_owned(),
        |when| (t.last_seen_ago)(&when),
    );
    if paired.is_empty() {
        seen
    } else {
        format!("{paired} · {seen}")
    }
}

pub fn devices_page(
    status: &AdminStatus,
    now_ms: u64,
    actions: &DevicesActions,
    cx: &App,
) -> impl IntoElement {
    let add = Rc::clone(&actions.add_device);
    let t = i18n::t(cx);

    let mut page = v_flex()
        .id("devices")
        .size_full()
        .overflow_y_scroll()
        .p(px(PAGE_PADDING))
        .gap_4()
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(TITLE_SIZE))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(t.devices_title),
                        )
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
                        .primary()
                        .icon(IconName::Plus)
                        .label(t.add_device_button)
                        .disabled(status.startup_problem.is_some())
                        .on_click(move |event, window, cx| add(event, window, cx)),
                ),
        );

    if let ServerState::Failed(problem) = &status.server {
        page = page.child(
            div()
                .id("server-problem")
                .test_support()
                .aria_label(problem.what.clone())
                .child(server_problem("server-problem-alert", problem, cx)),
        );
    }
    if let DiscoveryState::Failed(why) = &status.discovery {
        page = page.child(
            div()
                .id("discovery-note")
                .test_support()
                .aria_label(t.discovery_unavailable_label)
                .text_color(cx.theme().muted_foreground)
                .child((t.discovery_unavailable)(why)),
        );
    }

    if status.startup_problem.is_some() {
        page
    } else if status.devices.is_empty() {
        page.child(
            v_flex()
                .id("no-devices")
                .test_support()
                .aria_label(t.no_devices)
                .flex_1()
                .items_center()
                .justify_center()
                .gap_1()
                .text_color(cx.theme().muted_foreground)
                .child(Icon::new(IconName::Network).large())
                .child(
                    div()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(t.no_devices),
                )
                .child(t.no_devices_hint),
        )
    } else {
        let mut list = v_flex()
            .id("device-list")
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius);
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
                            .label(t.revoke_button)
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
    use crate::i18n::Language;

    fn device(paired: u64, seen: u64) -> DeviceEntry {
        DeviceEntry {
            id: "d1".into(),
            name: "Tablet".into(),
            paired_at_ms: paired,
            last_seen_ms: seen,
        }
    }

    #[test]
    fn the_server_line_appears_only_while_the_pc_is_not_ready() {
        let t = Language::English.text();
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
            server: ServerState::Failed(ServerProblem {
                what: "x".into(),
                recovery: "y".into(),
            }),
            ..AdminStatus::default()
        };
        assert_eq!(server_line(&failed, t), None);
    }

    #[test]
    fn a_device_row_says_when_it_was_paired_and_last_seen() {
        let t = Language::English.text();
        let now = 100 * 86_400_000;
        assert_eq!(
            device_detail(&device(now - 3 * 86_400_000, now - 120_000), now, t),
            "Paired 3 days ago · Last seen 2 minutes ago"
        );
        assert_eq!(
            device_detail(&device(now - 3_600_000, 0), now, t),
            "Paired 1 hour ago · Not seen yet"
        );
    }
}
