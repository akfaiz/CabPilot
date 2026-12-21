//! Notification-area (tray) icon.
//!
//! The icon must be created on the thread that runs the Win32 message loop,
//! which for this application is GPUI's main thread. `tray-icon` delivers
//! events from that loop to handlers; the handlers only forward a small
//! [`TrayCommand`] over a channel, and the application drains it from a GPUI
//! task. No UI work happens inside the handlers.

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

#[cfg(not(windows))]
fn load_icon() -> Result<Icon, TrayError> {
    Err(TrayError::Icon(
        "the tray icon is a Windows resource".into(),
    ))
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
