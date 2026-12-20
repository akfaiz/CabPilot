//! Narrow platform seams for the desktop shell: single-instance handling and
//! the notification-area (tray) icon. Windows is the only validated platform in
//! spike S1; other targets compile with documented fallbacks.

pub mod single_instance;
pub mod tray;

use std::sync::atomic::{AtomicBool, Ordering};

static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

/// The sidebar's Quit button asks the composition root to quit, which stops the service and removes the tray
/// icon before the process ends, exactly as the tray's Quit does.
pub fn request_quit() {
    QUIT_REQUESTED.store(true, Ordering::Release);
}

/// Whether a quit was asked for since the last call.
pub fn take_quit_request() -> bool {
    QUIT_REQUESTED.swap(false, Ordering::AcqRel)
}
