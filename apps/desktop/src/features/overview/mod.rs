//! Overview screen: the administrator's first look at game and server state.
//!
//! Primary task: see whether the game plugin is talking to the companion and
//! what to do next. The desktop never renders live driving data, only this
//! small administrative status.

use std::rc::Rc;
use std::sync::Arc;

use companion_service::{
    AdminApi, AdminStatus, GameConnection, MapIdentityState, PluginState, ServerState,
};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    scroll::{Scrollbar, ScrollbarMode},
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, FocusHandle, Role, ScrollHandle, SharedString, Subscription, TestSupportExt as _, Window,
    div, px,
};

use crate::i18n::{self, Catalog};
use crate::ui::server_problem::server_problem;
use crate::ui::theme::{PAGE_PADDING, TITLE_SIZE};

mod text;
use text::{device_step_text, map_step_text, plugin_text};

/// What a setup step's button asks the shell to do.
pub type StepHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The shell's answers to the setup steps' buttons: open the Maps page, open the Add device dialog.
pub struct OverviewActions {
    pub open_maps: StepHandler,
    pub add_device: StepHandler,
}

impl std::fmt::Debug for OverviewActions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OverviewActions").finish_non_exhaustive()
    }
}

pub struct Overview {
    status: AdminStatus,
    /// Where the Install plugin button sends its command. Absent in views that only show status.
    api: Option<Arc<dyn AdminApi>>,
    /// What came of the last plugin install click, until the next click.
    plugin_result: Option<Result<(), SharedString>>,
    /// Where the Maps and Add device buttons of the setup steps go. Absent in views that only show status.
    actions: Option<OverviewActions>,
    scroll: ScrollHandle,
    focus: Option<OverviewFocus>,
}

struct OverviewFocus {
    page: FocusHandle,
    steps: [FocusHandle; 3],
    _reveal: [Subscription; 3],
}

impl std::fmt::Debug for Overview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Overview")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl Overview {
    pub fn new(status: AdminStatus) -> Self {
        Self {
            status,
            api: None,
            plugin_result: None,
            actions: None,
            scroll: ScrollHandle::new(),
            focus: None,
        }
    }

    /// Let the setup steps open the Maps page and the Add device dialog.
    #[must_use]
    pub fn with_actions(mut self, actions: OverviewActions) -> Self {
        self.actions = Some(actions);
        self
    }

    /// Let the Install plugin button command the service.
    #[must_use]
    pub fn with_api(mut self, api: Arc<dyn AdminApi>) -> Self {
        self.api = Some(api);
        self
    }

    fn install_plugin(&mut self, cx: &mut Context<Self>) {
        self.plugin_result = self.api.as_ref().map(|api| {
            api.install_plugin()
                .map_err(|error| SharedString::from(error.message().to_owned()))
        });
        cx.notify();
    }

    /// Show a newer status. Redraws only when something changed.
    pub fn set_status(&mut self, status: AdminStatus, cx: &mut Context<Self>) {
        if self.status != status {
            self.status = status;
            cx.notify();
        }
    }

    fn server_summary(&self, t: &Catalog) -> SharedString {
        match &self.status.server {
            ServerState::Stopped => t.server_stopped.into(),
            ServerState::Starting => t.server_starting.into(),
            ServerState::Running { .. } => t.server_running.into(),
            ServerState::Failed(_) => t.server_stopped.into(),
        }
    }

    fn connection_summary(&self, t: &Catalog) -> (IconName, &'static str, &'static str) {
        match self.status.game {
            GameConnection::Disconnected => (
                IconName::CircleX,
                t.game_not_connected,
                // Telling someone to install what they installed is the worst advice: say so only when it is true.
                if matches!(
                    self.status.plugin,
                    PluginState::NotInstalled | PluginState::Outdated
                ) {
                    t.game_not_connected_install_detail
                } else {
                    t.game_not_connected_detail
                },
            ),
            GameConnection::Stale => (IconName::CircleAlert, t.game_stale, t.game_stale_detail),
            GameConnection::Connected => (
                IconName::CircleCheck,
                t.game_connected,
                t.game_connected_detail,
            ),
        }
    }

    /// Whether the game's map is known, which decides if a tablet can show the
    /// truck. Silent until the game is driving.
    fn map_identity_line(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let t = i18n::t(cx);
        let (icon, headline, detail, color) = match &self.status.map_identity {
            MapIdentityState::Unknown => return None,
            MapIdentityState::Identified => (
                IconName::CircleCheck,
                SharedString::from(t.map_identified),
                None,
                cx.theme().muted_foreground,
            ),
            MapIdentityState::Problem(problem) => (
                IconName::CircleAlert,
                SharedString::from(problem.what.clone()),
                Some(SharedString::from(problem.recovery.clone())),
                cx.theme().danger,
            ),
        };
        Some(
            h_flex()
                .id("map-identity")
                .role(Role::Status)
                .test_support()
                .aria_label(headline.clone())
                .gap_3()
                .items_start()
                .child(Icon::new(icon).text_color(color))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(div().text_color(color).child(headline))
                        .children(detail.map(|detail| {
                            div().text_color(cx.theme().muted_foreground).child(detail)
                        })),
                )
                .into_any_element(),
        )
    }

    /// One setup step: a marker (a tick when done, its number when not), what it is, what state it is in and what
    /// to do about it. `body` carries the state's words and the button.
    fn step(
        &self,
        number: usize,
        done: bool,
        body: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let marker = if done {
            Icon::new(IconName::CircleCheck)
                .large()
                .text_color(cx.theme().success)
                .into_any_element()
        } else {
            div()
                .size(px(24.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(cx.theme().muted_foreground)
                .text_color(cx.theme().muted_foreground)
                .text_size(px(12.0))
                .child(number.to_string())
                .into_any_element()
        };
        h_flex()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_3()
            .pb_2()
            .gap_3()
            .items_start()
            .child(div().pt(px(1.0)).child(marker))
            .child(v_flex().flex_1().min_w_0().child(body))
            .into_any_element()
    }

    /// Step 1, the game plugin: whether the game has the one that ships with this app, and a button to install or
    /// update it.
    fn plugin_step(&self, focus: &FocusHandle, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::t(cx);
        let (headline, detail, action) = plugin_text(self.status.plugin, t);
        let installed_now = matches!(self.plugin_result, Some(Ok(())));
        // A finished step is one line; the longer explanation is for a step that still needs something.
        let done = self.status.plugin == PluginState::Current;
        let (headline, detail): (SharedString, Option<SharedString>) = if installed_now && done {
            (
                t.plugin_current.into(),
                Some(t.plugin_installed_now_detail.into()),
            )
        } else {
            (headline, (!done).then_some(detail))
        };
        let body =
            v_flex()
                .gap_3()
                .child(
                    v_flex()
                        .id("plugin-status")
                        .role(Role::Status)
                        .test_support()
                        .aria_label(headline.clone())
                        .gap_1()
                        .child(
                            div()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(headline),
                        )
                        .children(detail.map(|detail| {
                            div().text_color(cx.theme().muted_foreground).child(detail)
                        })),
                )
                .when_some(
                    self.plugin_result.clone().and_then(Result::err),
                    |body, error| {
                        body.child(
                            div()
                                .id("plugin-error")
                                .role(Role::Alert)
                                .test_support()
                                .aria_label(error.clone())
                                .text_color(cx.theme().danger)
                                .child(error),
                        )
                    },
                )
                .when_some(action, |body, label| {
                    body.child(
                        h_flex().gap_3().child(
                            Button::new("install-plugin")
                                .track_focus(focus)
                                .primary()
                                .label(label)
                                .on_click(cx.listener(|this, _, _, cx| this.install_plugin(cx))),
                        ),
                    )
                });
        self.step(1, done, body, cx)
    }

    /// Step 2, a map on offer for the tablet; the button goes to the Maps page, where it is built.
    fn map_step(
        &self,
        focus: &FocusHandle,
        (headline, detail, ready): (SharedString, &'static str, bool),
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::t(cx);
        let go = self.actions.as_ref().map(|a| Rc::clone(&a.open_maps));
        let body = self.step_body(
            "map-step",
            headline,
            Some(detail.into()),
            (!ready).then_some(("open-maps", t.setup_map_action, go, focus)),
            cx,
        );
        self.step(2, ready, body, cx)
    }

    /// Step 3, a paired device; the button opens the Add device dialog.
    fn device_step(&self, focus: &FocusHandle, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::t(cx);
        let count = self.status.devices.len();
        let (headline, detail) = device_step_text(count, t);
        let add = self.actions.as_ref().map(|a| Rc::clone(&a.add_device));
        let body = self.step_body(
            "device-step",
            headline,
            (count == 0).then_some(detail),
            (count == 0).then_some(("setup-add-device", t.add_device_button, add, focus)),
            cx,
        );
        self.step(3, count > 0, body, cx)
    }

    /// A step's state in words, and its button when there is something to do.
    fn step_body(
        &self,
        id: &'static str,
        headline: SharedString,
        detail: Option<SharedString>,
        action: Option<(
            &'static str,
            &'static str,
            Option<StepHandler>,
            &FocusHandle,
        )>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        v_flex()
            .gap_3()
            .child(
                v_flex()
                    .id(id)
                    .role(Role::Status)
                    .test_support()
                    .aria_label(headline.clone())
                    .gap_1()
                    .child(
                        div()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(headline),
                    )
                    .children(
                        detail.map(|detail| {
                            div().text_color(cx.theme().muted_foreground).child(detail)
                        }),
                    ),
            )
            .when_some(action, |body, (button_id, label, handler, focus)| {
                body.child(
                    h_flex().child(
                        Button::new(button_id)
                            .track_focus(focus)
                            .primary()
                            .label(label)
                            .on_click(move |_, window, cx| {
                                if let Some(handler) = &handler {
                                    handler(window, cx);
                                }
                            }),
                    ),
                )
            })
            .into_any_element()
    }

    fn setup_heading(&self, map_ready: bool, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::t(cx);
        let done = [
            self.status.plugin == PluginState::Current,
            map_ready,
            !self.status.devices.is_empty(),
        ];
        let finished = done.iter().filter(|done| **done).count();
        let progress = (t.setup_progress)(finished, done.len());
        h_flex()
            .id("setup")
            .gap_3()
            .justify_between()
            .items_baseline()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(t.setup_heading),
            )
            .child(
                div()
                    .id("setup-progress")
                    .test_support()
                    .aria_label(progress.clone())
                    .flex_none()
                    .text_color(cx.theme().muted_foreground)
                    .child(progress),
            )
            .into_any_element()
    }

    fn status_summary(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::t(cx);
        let (icon, headline, detail) = self.connection_summary(t);
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .gap_x_4()
                    .flex_wrap()
                    .items_center()
                    .child(
                        h_flex()
                            .id("game-status")
                            .role(Role::Status)
                            .test_support()
                            .aria_label(headline)
                            .gap_2()
                            .child(Icon::new(icon))
                            .child(
                                div()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(headline),
                            ),
                    )
                    .child(div().child((t.devices_connected)(self.status.connected_devices))),
            )
            .child(div().text_color(cx.theme().muted_foreground).child(detail))
            .child(
                div()
                    .id("server-summary")
                    .text_color(cx.theme().muted_foreground)
                    .child(self.server_summary(t)),
            )
            .children(match &self.status.server {
                ServerState::Failed(problem) => {
                    Some(server_problem("overview-server-problem", problem, cx))
                }
                _ => None,
            })
            .children(self.map_identity_line(cx))
    }
}

impl Render for Overview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.get_or_insert_with(|| {
            let steps = std::array::from_fn(|_| cx.focus_handle());
            let reveal = std::array::from_fn(|index| {
                cx.on_focus(&steps[index], window, move |this, _, cx| {
                    // The heading and the checklist header precede the three step rows.
                    this.scroll.scroll_to_item(index + 2);
                    cx.notify();
                })
            });
            OverviewFocus {
                page: cx.focus_handle(),
                steps,
                _reveal: reveal,
            }
        });
        let page_focus = focus.page.clone();
        let [plugin, map, device] = focus.steps.clone();
        let t = i18n::t(cx);
        let scroll = self.scroll.clone();
        let mut page = v_flex()
            .id("overview")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .track_focus(&page_focus)
            .tab_stop(true)
            .aria_label(t.nav_overview)
            .border_1()
            .border_color(cx.theme().background)
            .focus_visible(|style| style.border_color(cx.theme().ring))
            .on_key_down(move |event, window, cx| {
                let mut offset = scroll.offset();
                let max = scroll.max_offset().y;
                let height = scroll.bounds().size.height;
                offset.y = match event.keystroke.key.as_str() {
                    "up" => offset.y + px(40.),
                    "down" => offset.y - px(40.),
                    "pageup" => offset.y + height,
                    "pagedown" => offset.y - height,
                    "home" => px(0.),
                    "end" => -max,
                    _ => return,
                }
                .clamp(-max, px(0.));
                scroll.set_offset(offset);
                window.refresh();
                window.prevent_default();
                cx.stop_propagation();
            })
            .p(px(PAGE_PADDING))
            .gap_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                v_flex()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(TITLE_SIZE))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(t.nav_overview),
                    )
                    .when_some(self.status.startup_problem.as_ref(), |header, problem| {
                        header.child(server_problem("overview-server-problem", problem, cx))
                    })
                    .when(self.status.startup_problem.is_none(), |header| {
                        header.child(self.status_summary(cx))
                    }),
            );
        if self.status.startup_problem.is_none() {
            let map_state = map_step_text(&self.status, t);
            page = page
                .child(self.setup_heading(map_state.2, cx))
                .child(self.plugin_step(&plugin, cx))
                .child(self.map_step(&map, map_state, cx))
                .child(self.device_step(&device, cx));
        }
        div()
            .relative()
            .size_full()
            .child(page)
            .child(Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always))
    }
}
