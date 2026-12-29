//! The Steam Deck's Game Mode, where gamescope shows one window at a time.
//!
//! GPUI takes the scale from the screen's size in millimeters. The Deck's
//! screen is so small and dense that this gives about 2, which leaves room for
//! less than the smallest window the pages are laid out for. Here the scale
//! comes from how much of a page has to fit.

/// The part of a page that fits in Game Mode, in layout pixels. On the Deck's
/// 1280 x 800 this is a scale of 1.25, and a television shows the same amount.
#[cfg(target_os = "linux")]
const LAYOUT: (f32, f32) = (1024.0, 640.0);

/// GPUI reads the scale of X11 windows from here.
#[cfg(target_os = "linux")]
const SCALE_VARIABLE: &str = "GPUI_X11_SCALE_FACTOR";

/// Set the scale for Game Mode and say whether the app runs in it. A scale the
/// user has set stays. Changes the environment, so call it before anything
/// starts a thread.
#[cfg(target_os = "linux")]
pub fn prepare() -> bool {
    // gamescope gives programs an X server only. With Wayland this is a desktop.
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty()) {
        return false;
    }
    let Some((width, height)) = gamescope_screen() else {
        return false;
    };
    if std::env::var_os(SCALE_VARIABLE).is_none_or(|scale| scale.is_empty()) {
        // SAFETY: the caller has started no thread yet, so nothing reads the environment meanwhile.
        unsafe { std::env::set_var(SCALE_VARIABLE, scale(width, height).to_string()) };
    }
    true
}

/// Whether the app runs in Game Mode, for what it shows otherwise there. Absent means no.
#[derive(Clone, Copy, Debug)]
pub struct InGameMode(pub bool);

impl gpui_kit::Global for InGameMode {}

impl InGameMode {
    pub fn is_on(cx: &gpui_kit::App) -> bool {
        cx.try_global::<Self>().is_some_and(|mode| mode.0)
    }
}

#[cfg(not(target_os = "linux"))]
pub fn prepare() -> bool {
    false
}

/// The screen's size in pixels if gamescope runs the X server. It marks the
/// root window of each of its servers.
#[cfg(target_os = "linux")]
fn gamescope_screen() -> Option<(u16, u16)> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

    let (connection, screen) = x11rb::connect(None).ok()?;
    let screen = connection.setup().roots.get(screen)?;
    let mark = connection
        .intern_atom(true, b"GAMESCOPE_XWAYLAND_SERVER_ID")
        .ok()?
        .reply()
        .ok()?
        .atom;
    if mark == x11rb::NONE {
        return None;
    }
    let value = connection
        .get_property(false, screen.root, mark, AtomEnum::ANY, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    (value.type_ != x11rb::NONE).then_some((screen.width_in_pixels, screen.height_in_pixels))
}

#[cfg(target_os = "linux")]
fn scale(width: u16, height: u16) -> f32 {
    (f32::from(width) / LAYOUT.0)
        .min(f32::from(height) / LAYOUT.1)
        .max(1.0)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_same_part_of_a_page_fits_every_screen() {
        assert_eq!(scale(1280, 800), 1.25); // the Deck
        assert_eq!(scale(1920, 1080), 1.6875); // a television: its height decides
        assert_eq!(scale(3840, 2160), 3.375);
        assert_eq!(scale(800, 600), 1.0); // never smaller than designed
    }
}
