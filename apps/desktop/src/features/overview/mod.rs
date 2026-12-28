//! Overview screen: the administrator's first look at game and server state.
//!
//! Primary task: see whether the game plugin is talking to the companion and
//! what to do next. The setup steps are here while one of them is unfinished,
//! with one of them standing out; then one line takes their place. The desktop
//! never renders live driving data, only this small administrative status.

use companion_service::{
    AdminStatus, CommandError, Game, GameConnection, MapIdentityState, PluginState, ServerState,
};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Entity, EventEmitter, FocusHandle, Role, ScrollHandle, SharedString, Subscription,
    TestSupportExt as _, Window, div, px,
};

use crate::i18n::{self, Language, tr};
use crate::model::ServiceModel;
use crate::ui::card::card;
use crate::ui::feedback::{inline_error, status_text};
use crate::ui::page::{page_title, scrollable_page, with_scrollbar};
use crate::ui::plugin::plugin_text;
use crate::ui::server_problem::server_problem;
use crate::ui::theme::CONTENT_WIDTH;
use crate::ui::update;

mod text;
use text::{
    Step, device_step_text, games_name, games_with_plugin, map_step_text, plugin_needed,
    shown_games,
};

/// What the setup steps' buttons ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewEvent {
    OpenMaps,
    AddDevice,
    /// Show the folders of this game in Settings.
    OpenFolders(Game),
}

pub struct Overview {
    model: Entity<ServiceModel>,
    /// What came of the last click to install a plugin, and for which game, until the next click.
    plugin_result: Option<(Game, Result<(), CommandError>)>,
    scroll: ScrollHandle,
    focus: Option<OverviewFocus>,
    _status: Subscription,
}

impl EventEmitter<OverviewEvent> for Overview {}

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
            scroll: ScrollHandle::new(),
            focus: None,
            _status: status,
        }
    }

    fn install_plugin(&mut self, game: Game, cx: &mut Context<Self>) {
        let result = self.model.read(cx).api().install_plugin(game);
        self.plugin_result = Some((game, result));
        cx.notify();
    }

    fn server_summary(status: &AdminStatus, t: Language) -> SharedString {
        match &status.server {
            ServerState::Stopped | ServerState::Failed(_) => tr!(t, "server_stopped"),
            ServerState::Starting => tr!(t, "server_starting"),
            ServerState::Running { .. } => tr!(t, "server_running"),
        }
    }

    /// The connection's icon with its colour, headline and what to do about it.
    fn connection_summary(
        status: &AdminStatus,
        cx: &App,
    ) -> (Icon, SharedString, Option<SharedString>) {
        let t = i18n::current(cx);
        match status.game {
            GameConnection::Disconnected => (
                // A game that is not running is no fault.
                Icon::new(IconName::Info).text_color(cx.theme().muted_foreground),
                tr!(t, "game_not_connected"),
                // Telling someone to install what they installed is the worst advice: say so only when it is true.
                Some({
                    let games = shown_games(status);
                    let needs_plugin = games.iter().all(|game| {
                        matches!(
                            status.plugins.get(*game),
                            PluginState::NotInstalled | PluginState::Outdated
                        )
                    });
                    if needs_plugin {
                        let game = games_name(&games, t);
                        tr!(t, "game_not_connected_install_detail", game = &game)
                    } else {
                        // Starting a game without the plugin would connect nothing.
                        let ready = games_with_plugin(status);
                        let games = if ready.is_empty() { games } else { ready };
                        let game = games_name(&games, t);
                        tr!(t, "game_not_connected_detail", game = &game)
                    }
                }),
            ),
            GameConnection::Stale => (
                Icon::new(IconName::CircleAlert).text_color(cx.theme().warning),
                tr!(t, "game_stale"),
                Some(tr!(t, "game_stale_detail")),
            ),
            GameConnection::Connected => (
                Icon::new(IconName::CircleCheck).text_color(cx.theme().success),
                status.connected_game.map_or_else(
                    || tr!(t, "game_connected"),
                    |game| tr!(t, "game_connected_named", game = game.name()),
                ),
                None,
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
                .gap_2()
                .items_start()
                .child(div().pt(px(5.0)).child(Icon::new(icon).text_color(color)))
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
        number: usize,
        done: bool,
        body: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let marker = if done {
            Self::tick(cx)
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
        Self::row(marker, body, cx)
    }

    fn tick(cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        Icon::new(IconName::CircleCheck)
            .large()
            .text_color(cx.theme().success)
            .into_any_element()
    }

    fn row(
        marker: gpui_kit::AnyElement,
        body: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        h_flex()
            .w_full()
            .max_w(px(CONTENT_WIDTH))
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

    /// A step's button: the one that stands out belongs to the next thing to do.
    fn step_button(id: &'static str, label: SharedString, next: bool) -> Button {
        let button = Button::new(id).label(label);
        if next {
            button.primary()
        } else {
            button.outline()
        }
    }

    fn settings_button(id: &'static str, game: Game, cx: &mut Context<Self>) -> Button {
        Button::new(id)
            .outline()
            .label(tr!(i18n::current(cx), "open_settings"))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(OverviewEvent::OpenFolders(game))))
    }

    /// Words with their button at the right, or under them where the words would get too narrow.
    fn beside(words: impl IntoElement, button: Option<Button>) -> impl IntoElement {
        h_flex()
            .flex_wrap()
            .items_center()
            .gap_x_4()
            .gap_y_3()
            .child(div().flex_1().min_w_64().child(words))
            .children(button.map(|button| div().flex_none().child(button)))
    }

    /// Step 1, the game plugin: whether each installed game has the one that ships with this app, and buttons to
    /// install or update it. It is removed in Settings.
    fn plugin_step(
        &self,
        status: &AdminStatus,
        next: bool,
        focus: &[FocusHandle; 2],
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let games = shown_games(status);
        let states: Vec<_> = games.iter().map(|game| status.plugins.get(*game)).collect();
        // Neither game known: one line for both, with nothing to install.
        let neither = states
            .iter()
            .all(|state| matches!(state, PluginState::Unknown | PluginState::GameNotFound));
        let body = if neither {
            let (headline, detail, _) = plugin_text(&games_name(&games, t), states[0], t);
            let settings = (states[0] == PluginState::GameNotFound).then(|| {
                Self::settings_button("open-settings", games[0], cx).track_focus(&focus[0])
            });
            v_flex().child(Self::beside(
                status_text("plugin-status", headline, Some(detail), cx),
                settings,
            ))
        } else {
            let lines: Vec<_> = games
                .iter()
                .map(|&game| self.plugin_line(status, game, next, focus, cx))
                .collect();
            v_flex().gap_4().children(lines)
        };
        Self::step(1, Step::Plugin.done(status, t), body, cx)
    }

    /// One game's plugin, in words and with its button. The game's name comes first when both games are shown.
    fn plugin_line(
        &self,
        status: &AdminStatus,
        game: Game,
        next: bool,
        focus: &[FocusHandle; 2],
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let plugin = status.plugins.get(game);
        let needed = plugin_needed(status, game);
        let (headline, detail, action) = plugin_text(game.name(), plugin, t);
        let result = self
            .plugin_result
            .as_ref()
            .filter(|(of, _)| *of == game)
            .map(|(_, result)| result);
        // A finished step is one line; the longer explanation is for a step that still needs something.
        let detail = match plugin {
            PluginState::Current => matches!(result, Some(Ok(())))
                .then(|| tr!(t, "plugin_installed_now_detail", game = game.name())),
            PluginState::NotInstalled if !needed => {
                Some(tr!(t, "plugin_optional_detail", game = game.name()))
            }
            // Neither game has it: the line above has just explained it.
            PluginState::NotInstalled
                if game == Game::Ats && status.plugins.ets2 == PluginState::NotInstalled =>
            {
                None
            }
            _ => Some(detail),
        };
        let headline = if shown_games(status).len() > 1 {
            format!("{}: {headline}", game.name()).into()
        } else {
            headline
        };
        let (status_id, button_id, settings_id, error_id, focus) = match game {
            Game::Ets2 => (
                "plugin-status-ets2",
                "install-plugin-ets2",
                "open-settings-ets2",
                "plugin-error-ets2",
                &focus[0],
            ),
            Game::Ats => (
                "plugin-status-ats",
                "install-plugin-ats",
                "open-settings-ats",
                "plugin-error-ats",
                &focus[1],
            ),
        };
        let button = match (action, plugin) {
            (Some(label), _) => Some(
                Self::step_button(button_id, label, next && needed)
                    .on_click(cx.listener(move |this, _, _, cx| this.install_plugin(game, cx))),
            ),
            (None, PluginState::ChosenFolderInvalid) => {
                Some(Self::settings_button(settings_id, game, cx))
            }
            _ => None,
        };
        v_flex()
            .gap_3()
            .child(Self::beside(
                status_text(status_id, headline, detail, cx),
                button.map(|button| button.track_focus(focus)),
            ))
            .when_some(
                result.and_then(|result| result.as_ref().err()),
                |body, error| body.child(inline_error(error_id, t.command_error(error), cx)),
            )
            .into_any_element()
    }

    /// Step 2, a map on offer for the tablet; the button goes to the Maps page, where it is built.
    fn map_step(
        status: &AdminStatus,
        next: bool,
        focus: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let (headline, detail, ready) = map_step_text(status, t);
        let button = (!ready).then(|| {
            Self::step_button("open-maps", tr!(t, "setup_map_action"), next)
                .track_focus(focus)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(OverviewEvent::OpenMaps)))
        });
        let body = Self::step_body("map-step", headline, detail, button, cx);
        Self::step(2, ready, body, cx)
    }

    /// Step 3, a paired device; the button opens the Add device dialog.
    fn device_step(
        status: &AdminStatus,
        next: bool,
        focus: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let count = status.devices.len();
        let (headline, detail) = device_step_text(count, t);
        let button = (count == 0).then(|| {
            Self::step_button("setup-add-device", tr!(t, "add_device_button"), next)
                .track_focus(focus)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(OverviewEvent::AddDevice)))
        });
        let body = Self::step_body("device-step", headline, detail, button, cx);
        Self::step(3, count > 0, body, cx)
    }

    /// A step's state in words, and its button when there is something to do.
    fn step_body(
        id: &'static str,
        headline: SharedString,
        detail: Option<SharedString>,
        button: Option<Button>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        Self::beside(status_text(id, headline, detail, cx), button).into_any_element()
    }

    /// What takes the steps' place once all are done: which map and how many devices, and the one thing this PC
    /// cannot see, whether the tablet has that map.
    fn finished(status: &AdminStatus, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let (map, ..) = map_step_text(status, t);
        let (devices, _) = device_step_text(status.devices.len(), t);
        let body = v_flex()
            .gap_1()
            .child(status_text(
                "setup-done",
                tr!(t, "setup_done"),
                Some(format!("{map} · {devices}").into()),
                cx,
            ))
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr!(t, "setup_map_ready_detail")),
            );
        let tick = Self::tick(cx);
        Self::row(tick, body, cx)
    }

    /// Once the setup is done, the plugin of a game is spoken of only if it can still be had, or was installed just
    /// now.
    fn plugin_offers(
        &self,
        status: &AdminStatus,
        focus: &[FocusHandle; 2],
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let lines: Vec<_> = shown_games(status)
            .into_iter()
            .filter(|game| {
                status.plugins.get(*game) == PluginState::NotInstalled
                    || self
                        .plugin_result
                        .as_ref()
                        .is_some_and(|(of, _)| of == game)
            })
            .map(|game| self.plugin_line(status, game, false, focus, cx))
            .collect();
        // In line with the words of the row above, past its tick.
        v_flex()
            .w_full()
            .max_w(px(CONTENT_WIDTH))
            .pl(px(36.0))
            .gap_4()
            .children(lines)
            .into_any_element()
    }

    fn setup_heading(finished: usize, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let progress = tr!(
            t,
            "setup_progress",
            done = finished,
            total = Step::ALL.len()
        );
        h_flex()
            .id("setup")
            .w_full()
            .max_w(px(CONTENT_WIDTH))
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
        let (icon, headline, detail) = Self::connection_summary(status, cx);
        let mut server = Self::server_summary(status, t);
        if status.server_running() {
            let devices = tr!(t, "devices_connected", n = status.connected_devices);
            server = format!("{server} · {devices}").into();
        }
        // Under the headline and past its icon, so that all the words start on one line.
        let line = || div().pl(px(24.0)).text_color(cx.theme().muted_foreground);
        card(cx)
            .gap_1()
            .child(
                h_flex()
                    .id("game-status")
                    .role(Role::Status)
                    .test_support()
                    .aria_label(&headline)
                    .gap_2()
                    .child(icon)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(headline),
                    ),
            )
            .children(detail.map(|detail| line().child(detail)))
            .child(line().id("server-summary").child(server))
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
                    // both in the first row. After the setup they are in the third item, too.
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
                    .w_full()
                    .max_w(px(CONTENT_WIDTH))
                    .gap_3()
                    .child(page_title(tr!(t, "nav_overview")))
                    .when_some(status.startup_problem.as_ref(), |header, problem| {
                        header.child(server_problem("overview-server-problem", problem, cx))
                    })
                    .when(status.startup_problem.is_none(), |header| {
                        header.child(Self::status_summary(&status, cx))
                    })
                    // Part of the header, so that the steps below keep their places for the scrolling above.
                    .when(update::concerns(&status.update.state), |header| {
                        header.child(card(cx).child(update::update_line(&self.model, &status, cx)))
                    }),
            );
        if status.startup_problem.is_none() {
            let plugins = [ets2, ats];
            let finished = Step::ALL
                .into_iter()
                .filter(|step| step.done(&status, t))
                .count();
            page = if finished == Step::ALL.len() {
                page.child(Self::finished(&status, cx))
                    .child(self.plugin_offers(&status, &plugins, cx))
            } else {
                let next = Step::next(&status, t);
                page.child(Self::setup_heading(finished, cx))
                    .child(self.plugin_step(&status, next == Some(Step::Plugin), &plugins, cx))
                    .child(Self::map_step(&status, next == Some(Step::Map), &map, cx))
                    .child(Self::device_step(
                        &status,
                        next == Some(Step::Device),
                        &device,
                        cx,
                    ))
            };
        }
        with_scrollbar(page, &self.scroll)
    }
}
