//! Notification-area (tray) icon.
//!
//! The icon must be created on the thread that runs the Win32 message loop,
//! which for this application is GPUI's main thread. `tray-icon` delivers
//! events from that loop to handlers; the handlers only forward a small
//! [`TrayCommand`] over a channel, and the application drains it from a GPUI
//! task. No UI work happens inside the handlers.
//!
//! On Linux the icon is a D-Bus service (StatusNotifierItem) with a thread of
//! its own. A desktop without a tray, such as the Steam Deck's Game Mode, would
//! take it and show nothing, so the desktop is asked first.

use std::fmt;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use companion_service::GameConnection;

use crate::i18n::{Language, tr};
use gpui_kit::SharedString;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// What the user asked for through the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    /// Show or focus the main window.
    Open,
    /// Quit the application completely (stops the service).
    Quit,
}

#[derive(Debug)]
pub enum TrayError {
    Icon(String),
    Menu(String),
    Build(String),
}

impl fmt::Display for TrayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Icon(error) => write!(f, "could not create the tray icon image: {error}"),
            Self::Menu(error) => write!(f, "could not build the tray menu: {error}"),
            Self::Build(error) => write!(f, "could not create the tray icon: {error}"),
        }
    }
}

impl std::error::Error for TrayError {}

const OPEN_ID: &str = "cabpilot.tray.open";
const QUIT_ID: &str = "cabpilot.tray.quit";

/// Owns the tray icon. Dropping it removes the icon from the notification area.
pub struct Tray {
    _icon: TrayIcon,
    commands: Receiver<TrayCommand>,
    open_item: MenuItem,
    game_item: MenuItem,
    quit_item: MenuItem,
    game: Option<GameConnection>,
    language: Language,
}

impl fmt::Debug for Tray {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tray").finish_non_exhaustive()
    }
}

impl Tray {
    /// Create the tray icon. Call on the main (message loop) thread.
    pub fn new(language: Language, game: Option<GameConnection>) -> Result<Self, TrayError> {
        #[cfg(target_os = "linux")]
        desktop_has_tray()?;
        let icon = load_icon()?;
        let (sender, commands) = mpsc::channel();

        let menu = Menu::new();
        let open = MenuItem::with_id(OPEN_ID, tr!(language, "tray_open"), true, None);
        let status = MenuItem::new(game_status_text(language, game), false, None);
        let quit = MenuItem::with_id(QUIT_ID, tr!(language, "tray_quit"), true, None);
        menu.append_items(&[&open, &status, &PredefinedMenuItem::separator(), &quit])
            .map_err(|error| TrayError::Menu(error.to_string()))?;

        let menu_sender = sender.clone();
        // muda 0.22 takes an `Arc<dyn Fn>` here, unlike `TrayIconEvent`.
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let command = if event.id == MenuId::new(OPEN_ID) {
                Some(TrayCommand::Open)
            } else if event.id == MenuId::new(QUIT_ID) {
                Some(TrayCommand::Quit)
            } else {
                None
            };
            if let Some(command) = command {
                let _ = menu_sender.send(command);
            }
        })));

        let click_sender = sender;
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                let _ = click_sender.send(TrayCommand::Open);
            } else if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = click_sender.send(TrayCommand::Open);
            }
        }));

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(language.app_name())
            .with_icon(icon)
            .build()
            .map_err(|error| TrayError::Build(error.to_string()))?;

        Ok(Self {
            _icon: tray,
            commands,
            open_item: open,
            game_item: status,
            quit_item: quit,
            game,
            language,
        })
    }

    pub fn update(&mut self, language: Language, game: Option<GameConnection>) {
        if self.language != language || self.game != game {
            self.game = game;
            self.game_item.set_text(game_status_text(language, game));
        }
        if self.language != language {
            self.language = language;
            self.open_item.set_text(tr!(language, "tray_open"));
            self.quit_item.set_text(tr!(language, "tray_quit"));
        }
    }

    /// Drain pending commands without blocking.
    pub fn take_commands(&self) -> Vec<TrayCommand> {
        self.commands.try_iter().collect()
    }
}

fn game_status_text(language: Language, game: Option<GameConnection>) -> SharedString {
    match game {
        Some(GameConnection::Disconnected) => tr!(language, "tray_game_status"),
        Some(GameConnection::Connected) => tr!(language, "tray_game_connected"),
        Some(GameConnection::Stale) => tr!(language, "tray_game_stale"),
        None => tr!(language, "tray_game_unavailable"),
    }
}

#[cfg(windows)]
fn load_icon() -> Result<Icon, TrayError> {
    // The application icon in assets/cabpilot.rc. Windows selects the tray size.
    const APP_ICON_RESOURCE_ID: u16 = 1;
    Icon::from_resource(APP_ICON_RESOURCE_ID, None)
        .map_err(|error| TrayError::Icon(error.to_string()))
}

#[cfg(target_os = "linux")]
fn load_icon() -> Result<Icon, TrayError> {
    const ICON: &[u8] = include_bytes!("../../assets/icons/app-128.png");
    let failed = |error: png::DecodingError| TrayError::Icon(error.to_string());
    let mut reader = png::Decoder::new(std::io::Cursor::new(ICON))
        .read_info()
        .map_err(failed)?;
    let size = reader.output_buffer_size().unwrap_or(0);
    let mut pixels = vec![0; size];
    let info = reader.next_frame(&mut pixels).map_err(failed)?;
    // Refuses pixels that are not four bytes each.
    Icon::from_rgba(pixels, info.width, info.height)
        .map_err(|error| TrayError::Icon(error.to_string()))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn load_icon() -> Result<Icon, TrayError> {
    Err(TrayError::Icon("no tray icon on this system".into()))
}

/// Whether the desktop shows tray icons at all.
#[cfg(target_os = "linux")]
fn desktop_has_tray() -> Result<(), TrayError> {
    let host = async {
        let session = zbus::Connection::session().await?;
        zbus::Proxy::new(
            &session,
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
        )
        .await?
        .get_property::<bool>("IsStatusNotifierHostRegistered")
        .await
    };
    match zbus::block_on(host) {
        Ok(true) => Ok(()),
        Ok(false) => Err(TrayError::Build("the desktop has no tray".into())),
        Err(error) => Err(TrayError::Build(error.to_string())),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn icon_image_is_valid() {
        let icon = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/cabpilot.ico");
        Icon::from_path(icon, None).expect("Windows can load the checked-in icon");
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn icon_image_is_valid() {
        super::load_icon().expect("the checked-in icon is RGBA");
    }
}
