//! The main window's content: page navigation, the status poll, and the owner of
//! what spans pages (adding a device, answering a pairing request, revoking).
//!
//! The shell has the [`ServiceModel`] read the service's status a few times a
//! second; the views observe the model and redraw only when it changed. It never
//! touches the network or the disk itself: every command is a quick call on
//! [`AdminApi`], and reading the status only reads memory.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use companion_service::{AdminApi, DeviceEntry, Game};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::{DialogClose, DialogFooter};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, FocusHandle, ScrollHandle, Subscription, Task, Window, div, px};

use crate::features::add_device::AddDevice;
use crate::features::devices::{DevicesActions, devices_page};
use crate::features::maps::{Maps, MapsEvent};
use crate::features::overview::{Overview, OverviewEvent};
use crate::features::settings::SettingsPage;
use crate::i18n::{self, tr};
use crate::model::ServiceModel;
use crate::settings::{self, CloseAction};
use crate::ui::confirm::{Question, confirm};
use crate::ui::page::with_scrollbar;
use crate::ui::sidebar::sidebar;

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
    model: Entity<ServiceModel>,
    page: Page,
    page_focus: FocusHandle,
    overview: Entity<Overview>,
    maps: Entity<Maps>,
    settings: Entity<SettingsPage>,
    devices_scroll: ScrollHandle,
    add_device: Option<Entity<AddDevice>>,
    tray_available: bool,
    exit_confirmation_open: bool,
    last_redraw: Instant,
    /// Owns the polling loop; dropping the shell cancels it.
    _poll: Task<()>,
    _subscriptions: [Subscription; 3],
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell")
            .field("page", &self.page)
            .finish_non_exhaustive()
    }
}

impl Shell {
    pub fn new(
        api: Arc<dyn AdminApi>,
        tray_available: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let model = cx.new(|_| ServiceModel::new(api));
        let overview = cx.new(|cx| Overview::new(model.clone(), cx));
        let maps = cx.new(|cx| Maps::new(model.clone(), cx));
        let settings = cx.new(|cx| SettingsPage::new(model.clone(), window, cx));
        let shell = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            shell
                .update(cx, |shell, cx| shell.window_close_requested(window, cx))
                .unwrap_or(true)
        });

        let subscriptions = [
            cx.observe(&model, |shell, _, cx| {
                shell.last_redraw = Instant::now();
                cx.notify();
            }),
            cx.subscribe_in(
                &overview,
                window,
                |shell, _, event, window, cx| match event {
                    OverviewEvent::OpenMaps => shell.navigate(Page::Maps, window, cx),
                    OverviewEvent::AddDevice => shell.open_add_device(true, window, cx),
                    OverviewEvent::OpenFolders(game) => shell.open_folders(*game, window, cx),
                },
            ),
            cx.subscribe_in(&maps, window, |shell, _, event, window, cx| match event {
                MapsEvent::OpenFolders(game) => shell.open_folders(*game, window, cx),
            }),
        ];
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
        let mut shell = Self {
            model,
            page: Page::Overview,
            page_focus: cx.focus_handle(),
            overview,
            maps,
            settings,
            devices_scroll: ScrollHandle::new(),
            add_device: None,
            tray_available,
            exit_confirmation_open: false,
            last_redraw: Instant::now(),
            _poll: poll,
            _subscriptions: subscriptions,
        };
        // A device may already be waiting (the window was closed to the tray when it asked).
        shell.surface_pending_approval(window, cx);
        shell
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

    /// Go to where the folders of `game` are chosen.
    fn open_folders(&mut self, game: Game, window: &mut Window, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |page, cx| page.show_game(game, cx));
        self.navigate(Page::Settings, window, cx);
    }

    /// Whether the Add device dialog is open.
    pub fn add_device_open(&self) -> bool {
        self.add_device.is_some()
    }

    /// The window's close button: do what was remembered, or ask. True lets the window close.
    fn window_close_requested(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match settings::current(cx).close {
            CloseAction::Tray if self.tray_available => true,
            CloseAction::Quit => {
                crate::platform::request_quit();
                false
            }
            _ => {
                self.confirm_exit(window, cx);
                false
            }
        }
    }

    pub(crate) fn confirm_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.exit_confirmation_open {
            return;
        }
        self.exit_confirmation_open = true;
        let shell = cx.entity().downgrade();
        let tray_available = self.tray_available;
        let remember = Rc::new(Cell::new(false));
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let t = i18n::current(cx);
            let shell = shell.clone();
            let description = if tray_available {
                tr!(t, "exit_description")
            } else {
                tr!(t, "exit_description_no_tray")
            };
            let cancel = tr!(t, "cancel");
            let (on_tick, on_tray, on_quit) =
                (remember.clone(), remember.clone(), remember.clone());
            dialog
                .centered()
                .width(px(480.))
                .title(tr!(t, "exit_title"))
                .description(description)
                .when(tray_available, |dialog| {
                    dialog.child(
                        Checkbox::new("exit-remember")
                            .label(tr!(t, "exit_remember"))
                            .checked(remember.get())
                            .on_click(move |checked, window, _| {
                                on_tick.set(*checked);
                                window.refresh();
                            }),
                    )
                })
                .footer(
                    DialogFooter::new()
                        // Boxed: by itself it takes all the width that the other buttons leave.
                        .child(div().flex_none().child(
                            DialogClose::new().trigger(|button| {
                                button.accessibility_label(&cancel).label(cancel)
                            }),
                        ))
                        .when(tray_available, |footer| {
                            footer.child(
                                Button::new("exit-keep-in-tray")
                                    .primary()
                                    .label(tr!(t, "exit_keep_in_tray"))
                                    .on_click(move |_, window, cx| {
                                        if on_tray.get() {
                                            remember_close(CloseAction::Tray, cx);
                                        }
                                        window.remove_window();
                                    }),
                            )
                        })
                        .child(
                            Button::new("exit-quit")
                                .danger()
                                .label(tr!(t, "exit_quit"))
                                .on_click(move |_, _, cx| {
                                    if on_quit.get() {
                                        remember_close(CloseAction::Quit, cx);
                                    }
                                    crate::platform::request_quit();
                                }),
                        ),
                )
                .on_close(move |_, _, cx| {
                    let _ = shell.update(cx, |shell, _| shell.exit_confirmation_open = false);
                })
        });
    }

    /// Read the service's status and show what changed. Called by the poll loop.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model.update(cx, ServiceModel::refresh);
        let now = Instant::now();
        if self.page == Page::Devices && now.duration_since(self.last_redraw) >= AGE_REFRESH {
            self.last_redraw = now;
            cx.notify();
        }

        // The dialog is gone (closed by Escape or the close button) without telling us.
        if self.add_device.is_some() && !window.has_active_dialog(cx) {
            self.dialog_closed(cx);
        }

        match &self.add_device {
            Some(dialog) => dialog.update(cx, |dialog, cx| dialog.sync(now, cx)),
            None => self.surface_pending_approval(window, cx),
        }
    }

    /// A device that holds a valid code is waiting. Answering must always be possible.
    fn surface_pending_approval(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.exit_confirmation_open
            && self.add_device.is_none()
            && self.model.read(cx).status().approval.is_some()
        {
            self.open_add_device(false, window, cx);
        }
    }

    /// Open the Add device dialog. `new_code` also asks the service for a code.
    pub fn open_add_device(&mut self, new_code: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.add_device.is_some() {
            return;
        }
        let model = self.model.clone();
        let view = cx.new(|cx| AddDevice::new(model, Instant::now(), cx));
        if new_code {
            view.update(cx, |view, cx| view.show_code(None, cx));
        }
        self.add_device = Some(view.clone());

        let shell = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let shell = shell.clone();
            dialog
                .title(tr!(i18n::current(cx), "add_device_title"))
                .w(px(600.))
                .overlay_closable(false)
                .child(view.clone())
                .on_close(move |_, _, cx| {
                    let _ = shell.update(cx, |shell, cx| {
                        shell.dialog_closed(cx);
                        cx.notify();
                    });
                })
        });
    }

    /// The dialog is closed: withdraw the code and deny a device that is still waiting.
    fn dialog_closed(&mut self, cx: &mut Context<Self>) {
        if self.add_device.take().is_some() {
            let api = self.model.read(cx).api();
            if let Some(prompt) = api.status().approval {
                api.answer_approval(prompt.id, false);
            }
            api.cancel_pairing();
            // So the request just answered does not open the dialog again.
            self.model.update(cx, ServiceModel::refresh);
        }
    }

    fn confirm_revoke(&mut self, device: DeviceEntry, window: &mut Window, cx: &mut Context<Self>) {
        let api = self.model.read(cx).api();
        let name = device.name.clone();
        confirm(
            window,
            cx,
            move |t| Question {
                title: tr!(t, "revoke_title", name = &name),
                description: tr!(t, "revoke_description"),
                action: tr!(t, "revoke_ok"),
            },
            move |window, cx| {
                if let Err(error) = api.revoke_device(&device.id) {
                    let text = i18n::current(cx).command_error(&error);
                    window.push_notification(Notification::error(text), cx);
                }
            },
        );
    }
}

/// Keep the choice made in the exit dialog. A failed write means being asked again next run.
fn remember_close(close: CloseAction, cx: &mut App) {
    let mut settings = settings::current(cx);
    settings.close = close;
    if let Err(error) = settings::change(settings, cx) {
        eprintln!("cabpilot: could not save the close setting ({error})");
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
        let page = match self.page {
            Page::Overview => self.overview.clone().into_any_element(),
            Page::Maps => self.maps.clone().into_any_element(),
            Page::Devices => {
                let status = self.model.read(cx).status();
                let page = devices_page(&status, unix_ms(), &actions, &self.devices_scroll, cx);
                with_scrollbar(page, &self.devices_scroll).into_any_element()
            }
            Page::Settings => self.settings.clone().into_any_element(),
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
