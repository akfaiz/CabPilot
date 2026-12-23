//! Overview screen: the administrator's first look at game and server state.
//!
//! Primary task: see whether the game plugin is talking to the companion and
//! what to do next. The desktop never renders live driving data, only this
//! small administrative status.

use companion_service::{
    AdminStatus, CommandError, Game, GameConnection, MapIdentityState, PluginState, ServerState,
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
    Entity, EventEmitter, FocusHandle, Role, ScrollHandle, SharedString, Subscription,
    TestSupportExt as _, Window, div, px,
};

use crate::i18n::{self, Language, tr};
use crate::model::ServiceModel;
use crate::ui::feedback::{inline_error, status_text};
use crate::ui::page::{page_title, scrollable_page};
use crate::ui::server_problem::server_problem;

mod text;
use text::{device_step_text, games_name, map_step_text, plugin_text, shown_games};

/// What the setup steps' buttons ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewEvent {
    OpenMaps,
    AddDevice,
}

pub struct Overview {
    model: Entity<ServiceModel>,
    /// What came of the last click to install or remove a plugin, and for which game, until the next click.
    plugin_result: Option<(Game, PluginChange, Result<(), CommandError>)>,
    /// The game whose plugin is about to be removed, once the button was pressed and until it is confirmed.
    confirm_remove: Option<Game>,
    scroll: ScrollHandle,
    focus: Option<OverviewFocus>,
    _status: Subscription,
}

impl EventEmitter<OverviewEvent> for Overview {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PluginChange {
    Install,
    Remove,
}

struct OverviewFocus {
    page: FocusHandle,
    /// The install button of each game, then the map and the device step's buttons.
    steps: [FocusHandle; 4],
    _reveal: [Subscription; 4],
}

impl std::fmt::Debug for Overview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Overview").finish_non_exhaustive()
    }
}

impl Overview {
    pub fn new(model: Entity<ServiceModel>, cx: &mut Context<Self>) -> Self {
        let status = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            plugin_result: None,
            confirm_remove: None,
            scroll: ScrollHandle::new(),
            focus: None,
            _status: status,
        }
    }

    fn install_plugin(&mut self, game: Game, cx: &mut Context<Self>) {
        let result = self.model.read(cx).api().install_plugin(game);
        self.plugin_result = Some((game, PluginChange::Install, result));
        self.confirm_remove = None;
        cx.notify();
    }

    fn ask_to_remove(&mut self, game: Option<Game>, cx: &mut Context<Self>) {
        self.confirm_remove = game;
        cx.notify();
    }

    fn remove_plugin(&mut self, game: Game, cx: &mut Context<Self>) {
        let result = self.model.read(cx).api().remove_plugin(game);
        self.plugin_result = Some((game, PluginChange::Remove, result));
        self.confirm_remove = None;
        cx.notify();
    }

    fn server_summary(status: &AdminStatus, t: Language) -> SharedString {
        match &status.server {
            ServerState::Stopped | ServerState::Failed(_) => tr!(t, "server_stopped"),
            ServerState::Starting => tr!(t, "server_starting"),
            ServerState::Running { .. } => tr!(t, "server_running"),
        }
    }

    fn connection_summary(
        status: &AdminStatus,
        t: Language,
    ) -> (IconName, SharedString, SharedString) {
        match status.game {
            GameConnection::Disconnected => (
                IconName::CircleX,
                tr!(t, "game_not_connected"),
                // Telling someone to install what they installed is the worst advice: say so only when it is true.
                {
                    let games = shown_games(status);
                    let game = games_name(&games, t);
                    let needs_plugin = games.iter().all(|game| {
                        matches!(
                            status.plugins.get(*game),
                            PluginState::NotInstalled | PluginState::Outdated
                        )
                    });
                    if needs_plugin {
                        tr!(t, "game_not_connected_install_detail", game = &game)
                    } else {
                        tr!(t, "game_not_connected_detail", game = &game)
                    }
                },
            ),
            GameConnection::Stale => (
                IconName::CircleAlert,
                tr!(t, "game_stale"),
                tr!(t, "game_stale_detail"),
            ),
            GameConnection::Connected => (
                IconName::CircleCheck,
                tr!(t, "game_connected"),
                tr!(t, "game_connected_detail"),
            ),
        }
    }

    /// Whether the game's map is known, which decides if a tablet can show the
    /// truck. Silent until the game is driving.
    fn map_identity_line(
        status: &AdminStatus,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let t = i18n::current(cx);
        let (icon, headline, detail, color) = match &status.map_identity {
            MapIdentityState::Unknown => return None,
            MapIdentityState::Identified => (
                IconName::CircleCheck,
                tr!(t, "map_identified"),
                None,
                cx.theme().muted_foreground,
            ),
            MapIdentityState::Problem(problem) => {
                let problem = t.map_identity_problem(problem);
                (
                    IconName::CircleAlert,
                    problem.what,
                    Some(problem.recovery),
                    cx.theme().danger,
                )
            }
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

    /// Step 1, the game plugin: whether each installed game has the one that ships with this app, and buttons to
    /// install, update or remove it.
    fn plugin_step(
        &self,
        status: &AdminStatus,
        focus: &[FocusHandle; 2],
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let games = shown_games(status);
        let states: Vec<_> = games.iter().map(|game| status.plugins.get(*game)).collect();
        let done = states.iter().all(|state| *state == PluginState::Current);
        // Neither game known: one line for both, with nothing to install.
        let neither = states
            .iter()
            .all(|state| matches!(state, PluginState::Unknown | PluginState::GameNotFound));
        let body = if neither {
            let (headline, detail, _) = plugin_text(&games_name(&games, t), states[0], t);
            v_flex().child(status_text("plugin-status", headline, Some(detail), cx))
        } else {
            let lines: Vec<_> = games
                .iter()
                .map(|&game| self.plugin_line(status, game, games.len() > 1, focus, cx))
                .collect();
            v_flex().gap_4().children(lines)
        };
        self.step(1, done, body, cx)
    }

    /// One game's plugin, in words and with its buttons. `named` puts the game before the headline.
    fn plugin_line(
        &self,
        status: &AdminStatus,
        game: Game,
        named: bool,
        focus: &[FocusHandle; 2],
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let plugin = status.plugins.get(game);
        let (headline, detail, action) = plugin_text(game.name(), plugin, t);
        let result = self
            .plugin_result
            .as_ref()
            .filter(|(of, ..)| *of == game)
            .map(|(_, change, result)| (*change, result));
        let changed_now = |change| matches!(result, Some((of, Ok(()))) if of == change);
        // A finished step is one line; the longer explanation is for a step that still needs something.
        let done = plugin == PluginState::Current;
        let (headline, detail): (SharedString, Option<SharedString>) =
            if done && changed_now(PluginChange::Install) {
                (
                    tr!(t, "plugin_current"),
                    Some(tr!(t, "plugin_installed_now_detail", game = game.name())),
                )
            } else if plugin == PluginState::NotInstalled && changed_now(PluginChange::Remove) {
                (
                    tr!(t, "plugin_removed"),
                    Some(tr!(t, "plugin_removed_detail", game = game.name())),
                )
            } else {
                (headline, (!done).then_some(detail))
            };
        let headline = if named {
            format!("{}: {headline}", game.name()).into()
        } else {
            headline
        };
        let (status_id, button_id, error_id, focus) = match game {
            Game::Ets2 => (
                "plugin-status-ets2",
                "install-plugin-ets2",
                "plugin-error-ets2",
                &focus[0],
            ),
            Game::Ats => (
                "plugin-status-ats",
                "install-plugin-ats",
                "plugin-error-ats",
                &focus[1],
            ),
        };
        v_flex()
            .gap_3()
            .child(status_text(status_id, headline, detail, cx))
            .when_some(
                result.and_then(|(_, result)| result.as_ref().err()),
                |body, error| body.child(inline_error(error_id, t.command_error(error), cx)),
            )
            .child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .when_some(action, |row, label| {
                        row.child(
                            Button::new(button_id)
                                .track_focus(focus)
                                .primary()
                                .label(label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.install_plugin(game, cx);
                                })),
                        )
                    })
                    .when(
                        matches!(plugin, PluginState::Current | PluginState::Outdated),
                        |row| row.children(self.remove_buttons(game, cx)),
                    ),
            )
            .into_any_element()
    }

    /// Removing asks once more, in place, as deleting a map does.
    fn remove_buttons(&self, game: Game, cx: &mut Context<Self>) -> Vec<Button> {
        let t = i18n::current(cx);
        let (remove_id, confirm_id, keep_id) = match game {
            Game::Ets2 => (
                "remove-plugin-ets2",
                "confirm-remove-plugin-ets2",
                "keep-plugin-ets2",
            ),
            Game::Ats => (
                "remove-plugin-ats",
                "confirm-remove-plugin-ats",
                "keep-plugin-ats",
            ),
        };
        if self.confirm_remove == Some(game) {
            vec![
                Button::new(confirm_id)
                    .danger()
                    .label(tr!(t, "plugin_remove_confirm"))
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_plugin(game, cx))),
                Button::new(keep_id)
                    .outline()
                    .label(tr!(t, "cancel"))
                    .on_click(cx.listener(|this, _, _, cx| this.ask_to_remove(None, cx))),
            ]
        } else {
            vec![
                Button::new(remove_id)
                    .outline()
                    .label(tr!(t, "plugin_remove"))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.ask_to_remove(Some(game), cx)),
                    ),
            ]
        }
    }

    /// Step 2, a map on offer for the tablet; the button goes to the Maps page, where it is built.
    fn map_step(
        &self,
        focus: &FocusHandle,
        (headline, detail, ready): (SharedString, SharedString, bool),
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let body = self.step_body(
            "map-step",
            headline,
            Some(detail),
            (!ready).then_some((
                "open-maps",
                tr!(t, "setup_map_action"),
                OverviewEvent::OpenMaps,
                focus,
            )),
            cx,
        );
        self.step(2, ready, body, cx)
    }

    /// Step 3, a paired device; the button opens the Add device dialog.
    fn device_step(
        &self,
        count: usize,
        focus: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let (headline, detail) = device_step_text(count, t);
        let body = self.step_body(
            "device-step",
            headline,
            (count == 0).then_some(detail),
            (count == 0).then_some((
                "setup-add-device",
                tr!(t, "add_device_button"),
                OverviewEvent::AddDevice,
                focus,
            )),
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
        action: Option<(&'static str, SharedString, OverviewEvent, &FocusHandle)>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        v_flex()
            .gap_3()
            .child(status_text(id, headline, detail, cx))
            .when_some(action, |body, (button_id, label, event, focus)| {
                body.child(
                    h_flex().child(
                        Button::new(button_id)
                            .track_focus(focus)
                            .primary()
                            .label(label)
                            .on_click(cx.listener(move |_, _, _, cx| cx.emit(event))),
                    ),
                )
            })
            .into_any_element()
    }

    fn setup_heading(
        status: &AdminStatus,
        map_ready: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let done = [
            shown_games(status)
                .iter()
                .all(|game| status.plugins.get(*game) == PluginState::Current),
            map_ready,
            !status.devices.is_empty(),
        ];
        let finished = done.iter().filter(|done| **done).count();
        let progress = tr!(t, "setup_progress", done = finished, total = done.len());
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
                    .child(tr!(t, "setup_heading")),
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

    fn status_summary(status: &AdminStatus, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        let (icon, headline, detail) = Self::connection_summary(status, t);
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
                            .aria_label(&headline)
                            .gap_2()
                            .child(Icon::new(icon))
                            .child(
                                div()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(headline),
                            ),
                    )
                    .child(div().child(tr!(t, "devices_connected", n = status.connected_devices))),
            )
            .child(div().text_color(cx.theme().muted_foreground).child(detail))
            .child(
                div()
                    .id("server-summary")
                    .text_color(cx.theme().muted_foreground)
                    .child(Self::server_summary(status, t)),
            )
            .children(match &status.server {
                ServerState::Failed(problem) => {
                    Some(server_problem("overview-server-problem", problem, cx))
                }
                _ => None,
            })
            .children(Self::map_identity_line(status, cx))
    }
}

impl Render for Overview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.get_or_insert_with(|| {
            let steps = std::array::from_fn(|_| cx.focus_handle());
            let reveal = std::array::from_fn(|index| {
                cx.on_focus(&steps[index], window, move |this, _, cx| {
                    // The heading and the checklist header precede the three step rows; the first two buttons are
                    // both in the first row.
                    this.scroll.scroll_to_item(index.max(1) + 1);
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
        let [ets2, ats, map, device] = focus.steps.clone();
        let t = i18n::current(cx);
        let status = self.model.read(cx).status();
        let scroll = self.scroll.clone();
        let mut page = scrollable_page("overview")
            .track_scroll(&self.scroll)
            .track_focus(&page_focus)
            .tab_stop(true)
            .aria_label(tr!(t, "nav_overview"))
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
            .gap_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                v_flex()
                    .gap_3()
                    .child(page_title(tr!(t, "nav_overview")))
                    .when_some(status.startup_problem.as_ref(), |header, problem| {
                        header.child(server_problem("overview-server-problem", problem, cx))
                    })
                    .when(status.startup_problem.is_none(), |header| {
                        header.child(Self::status_summary(&status, cx))
                    }),
            );
        if status.startup_problem.is_none() {
            let map_state = map_step_text(&status, t);
            page = page
                .child(Self::setup_heading(&status, map_state.2, cx))
                .child(self.plugin_step(&status, &[ets2, ats], cx))
                .child(self.map_step(&map, map_state, cx))
                .child(self.device_step(status.devices.len(), &device, cx));
        }
        div()
            .relative()
            .size_full()
            .child(page)
            .child(Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always))
    }
}
