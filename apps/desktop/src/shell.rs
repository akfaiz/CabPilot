//! The main window's content: page navigation, and the owner of every command
//! the pages can raise (adding a device, answering a pairing request, revoking).
//!
//! The shell reads the service's status a few times a second and redraws only
//! when it changed. It never touches the network or the disk itself: every
//! command is a quick call on [`AdminApi`].

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use companion_service::{AdminApi, AdminStatus, DeviceEntry};
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Entity, FocusHandle, PathPromptOptions, ScrollHandle, Subscription, Task, Window, div, px,
};

use crate::features::add_device::AddDevice;
use crate::features::devices::{DevicesActions, devices_page};
use crate::features::maps::Maps;
use crate::features::overview::{Overview, OverviewActions};
use crate::features::settings::{SettingsActions, settings_page};
use crate::i18n::{self, Language};
use crate::settings::{self, GameFolder, Settings, ThemePreference};
use crate::ui::{sidebar::sidebar, theme};

/// How often the shell reads the service's status. Administrative state is
/// coalesced to a few hertz; it never follows the 20 Hz telemetry stream.
pub const STATUS_POLL: Duration = Duration::from_millis(250);

/// "Last seen 2 minutes ago" ages by itself; redraw the list this often even when nothing else changed.
const AGE_REFRESH: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Maps,
    Devices,
    Settings,
}

impl Page {
    pub const ALL: [Self; 4] = [Self::Overview, Self::Maps, Self::Devices, Self::Settings];
}

pub struct Shell {
    api: Arc<dyn AdminApi>,
    status: AdminStatus,
    page: Page,
    page_focus: FocusHandle,
    settings: Settings,
    settings_scroll: ScrollHandle,
    game_folder_focus: [FocusHandle; 4],
    _game_folder_reveal: [Subscription; 4],
    overview: Entity<Overview>,
    maps: Entity<Maps>,
    add_device: Option<Entity<AddDevice>>,
    last_redraw: Instant,
    /// Owns the polling loop; dropping the shell cancels it.
    _poll: Task<()>,
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell")
            .field("page", &self.page)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl Shell {
    pub fn new(api: Arc<dyn AdminApi>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let status = api.status();
        let overview = cx.new({
            let status = status.clone();
            let api = Arc::clone(&api);
            let shell = cx.entity().downgrade();
            move |_| {
                let actions = OverviewActions {
                    open_maps: {
                        let shell = shell.clone();
                        Rc::new(move |window, cx| {
                            let _ = shell
                                .update(cx, |shell, cx| shell.navigate(Page::Maps, window, cx));
                        })
                    },
                    add_device: Rc::new(move |window, cx| {
                        let _ =
                            shell.update(cx, |shell, cx| shell.open_add_device(true, window, cx));
                    }),
                };
                Overview::new(status).with_api(api).with_actions(actions)
            }
        });
        let maps = cx.new({
            let status = status.clone();
            let api = Arc::clone(&api);
            move |_| Maps::new(status).with_api(api)
        });
        let poll = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(STATUS_POLL).await;
                let alive = this
                    .update_in(cx, |shell, window, cx| shell.refresh(window, cx))
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });
        let game_folder_focus = std::array::from_fn(|_| cx.focus_handle());
        let game_folder_reveal = std::array::from_fn(|index| {
            cx.on_focus(&game_folder_focus[index], window, |shell, _, cx| {
                // The game folders card follows the title and appearance controls.
                shell.settings_scroll.scroll_to_item(2);
                cx.notify();
            })
        });
        let mut shell = Self {
            api,
            status,
            page: Page::Overview,
            page_focus: cx.focus_handle(),
            settings: settings::current(cx),
            settings_scroll: ScrollHandle::new(),
            game_folder_focus,
            _game_folder_reveal: game_folder_reveal,
            overview,
            maps,
            add_device: None,
            last_redraw: Instant::now(),
            _poll: poll,
        };
        // A device may already be waiting (the window was closed to the tray when it asked).
        shell.surface_pending_approval(window, cx);
        shell
    }

    /// The settings in force on this window.
    pub fn settings(&self) -> Settings {
        self.settings.clone()
    }

    /// Paint the app in the chosen theme and keep the choice.
    pub fn set_theme(
        &mut self,
        theme_preference: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.theme = theme_preference;
        theme::set(theme_preference, Some(window), cx);
        self.save_settings(window, cx);
        cx.notify();
    }

    /// Show every view in the chosen language and keep the choice.
    pub fn set_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.language = language;
        i18n::set_language(language, cx);
        self.save_settings(window, cx);
        cx.notify();
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if settings::change(self.settings.clone(), cx).is_err() {
            let text = i18n::t(cx).settings_save_failed;
            window.push_notification(Notification::warning(text), cx);
        }
    }

    fn choose_game_folder(&self, folder: GameFolder, window: &mut Window, cx: &mut Context<Self>) {
        let t = i18n::t(cx);
        let prompt = match folder {
            GameFolder::Installation => t.game_install_heading,
            GameFolder::UserData => t.game_user_dir_heading,
        };
        let selected = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = selected.await;
            let _ = this.update_in(cx, |shell, window, cx| {
                let t = i18n::t(cx);
                match result {
                    Ok(Ok(Some(paths))) => {
                        let Some(path) = paths.into_iter().next() else {
                            return;
                        };
                        let invalid = match folder {
                            GameFolder::Installation => {
                                (!companion_service::paths::is_game_dir(&path))
                                    .then_some(t.game_install_invalid)
                            }
                            GameFolder::UserData => (!path.is_absolute() || !path.is_dir())
                                .then_some(t.game_user_dir_invalid),
                        };
                        if let Some(message) = invalid {
                            window.push_notification(Notification::warning(message), cx);
                        } else {
                            shell.set_game_folder(folder, Some(path), window, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => window
                        .push_notification(Notification::warning(t.game_dir_picker_failed), cx),
                }
            });
        })
        .detach();
    }

    fn set_game_folder(
        &mut self,
        folder: GameFolder,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if folder.path(&self.settings) == &path {
            return;
        }
        let mut settings = self.settings.clone();
        match folder {
            GameFolder::Installation => settings.game_dir = path,
            GameFolder::UserData => settings.game_user_dir = path,
        }
        let t = i18n::t(cx);
        if let Err(error) = settings::store(&settings, cx) {
            eprintln!("cabpilot: could not save game folder setting ({error})");
            window.push_notification(Notification::warning(t.game_dir_save_failed), cx);
            return;
        }
        self.settings = settings.clone();
        cx.set_global(settings);
        window.push_notification(Notification::info(t.game_dir_restart), cx);
        cx.notify();
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn select_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            cx.notify();
        }
    }

    /// Move focus out of the page that is about to disappear.
    pub fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != page {
            self.select_page(page, cx);
            window.focus(&self.page_focus, cx);
        }
    }

    /// Whether the Add device dialog is open.
    pub fn add_device_open(&self) -> bool {
        self.add_device.is_some()
    }

    /// Read the service's status and show what changed. Called by the poll loop.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let status = self.api.status();
        let now = Instant::now();

        if status != self.status {
            self.overview
                .update(cx, |overview, cx| overview.set_status(status.clone(), cx));
            self.maps
                .update(cx, |maps, cx| maps.set_status(status.clone(), cx));
            self.status = status.clone();
            self.last_redraw = now;
            cx.notify();
        } else if self.page == Page::Devices && now.duration_since(self.last_redraw) >= AGE_REFRESH
        {
            self.last_redraw = now;
            cx.notify();
        }

        // The dialog is gone (closed by Escape or the close button) without telling us.
        if self.add_device.is_some() && !window.has_active_dialog(cx) {
            self.dialog_closed();
        }

        match &self.add_device {
            Some(dialog) => dialog.update(cx, |dialog, cx| dialog.set_status(&status, now, cx)),
            None => self.surface_pending_approval(window, cx),
        }
    }

    /// A device that holds a valid code is waiting. Answering must always be possible.
    fn surface_pending_approval(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.add_device.is_none() && self.api.status().approval.is_some() {
            self.open_add_device(false, window, cx);
        }
    }

    /// Open the Add device dialog. `new_code` also asks the service for a code.
    pub fn open_add_device(&mut self, new_code: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.add_device.is_some() {
            return;
        }
        let view = cx.new({
            let api = Arc::clone(&self.api);
            let status = self.status.clone();
            move |_| AddDevice::new(api, &status, Instant::now())
        });
        if new_code {
            view.update(cx, |view, cx| view.show_code(None, cx));
        }
        self.add_device = Some(view.clone());

        let shell = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let shell = shell.clone();
            dialog
                .title(i18n::t(cx).add_device_title)
                .w(px(600.))
                .overlay_closable(false)
                .child(view.clone())
                .on_close(move |_, _, cx| {
                    let _ = shell.update(cx, |shell, cx| {
                        shell.dialog_closed();
                        cx.notify();
                    });
                })
        });
    }

    /// The dialog is closed: withdraw the code and deny a device that is still waiting.
    fn dialog_closed(&mut self) {
        if self.add_device.take().is_some() {
            if let Some(prompt) = self.api.status().approval {
                self.api.answer_approval(prompt.id, false);
            }
            self.api.cancel_pairing();
        }
    }

    fn confirm_revoke(&mut self, device: DeviceEntry, window: &mut Window, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let (api, device) = (Arc::clone(&api), device.clone());
            let t = i18n::t(cx);
            alert
                .title((t.revoke_title)(&device.name))
                .description(t.revoke_description)
                .confirm()
                .ok_text(t.revoke_ok)
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    if let Err(error) = api.revoke_device(&device.id) {
                        window
                            .push_notification(Notification::error(error.message().to_owned()), cx);
                    }
                    true
                })
        });
    }
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = cx.entity().downgrade();
        let actions = DevicesActions {
            add_device: {
                let shell = shell.clone();
                Rc::new(move |_, window, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.open_add_device(true, window, cx));
                })
            },
            revoke: {
                let shell = shell.clone();
                Rc::new(move |device, window, cx| {
                    let device = device.clone();
                    let _ = shell.update(cx, |shell, cx| shell.confirm_revoke(device, window, cx));
                })
            },
        };
        let settings_actions = SettingsActions {
            set_theme: {
                let shell = shell.clone();
                Rc::new(move |choice, window, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.set_theme(choice, window, cx));
                })
            },
            set_language: {
                let shell = shell.clone();
                Rc::new(move |language, window, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.set_language(language, window, cx));
                })
            },
            choose_game_folder: {
                let shell = shell.clone();
                Rc::new(move |folder, window, cx| {
                    let _ =
                        shell.update(cx, |shell, cx| shell.choose_game_folder(folder, window, cx));
                })
            },
            reset_game_folder: Rc::new(move |folder, window, cx| {
                let _ = shell.update(cx, |shell, cx| {
                    shell.set_game_folder(folder, None, window, cx)
                });
            }),
        };

        let page = match self.page {
            Page::Overview => self.overview.clone().into_any_element(),
            Page::Maps => self.maps.clone().into_any_element(),
            Page::Devices => devices_page(&self.status, unix_ms(), &actions, cx).into_any_element(),
            Page::Settings => settings_page(
                &self.settings,
                &settings_actions,
                &self.settings_scroll,
                &self.game_folder_focus,
                cx,
            )
            .into_any_element(),
        };

        h_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(sidebar(self.page, cx))
            .child(
                div()
                    .id("page-content")
                    .track_focus(&self.page_focus)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .border_1()
                    .border_color(cx.theme().background)
                    .focus_visible(|style| style.border_color(cx.theme().ring))
                    .child(page),
            )
    }
}
