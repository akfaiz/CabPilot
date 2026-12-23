//! Narrow platform seams for the desktop shell: single-instance handling and
//! the notification-area (tray) icon. Windows is the only validated platform in
//! spike S1; other targets compile with documented fallbacks.

pub mod single_instance;
pub mod tray;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use companion_service::Game;

/// The games use the Windows Documents known folder, which can be redirected.
#[cfg(windows)]
pub fn default_game_user_dir(game: Game) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt as _;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Documents, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
    };

    let mut path = null_mut();
    // SAFETY: the API writes an allocated, NUL-terminated path for the current user.
    let result = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_Documents,
            KF_FLAG_DONT_VERIFY as u32,
            null_mut(),
            &mut path,
        )
    };
    if path.is_null() {
        return None;
    }
    let documents = if result >= 0 {
        // SAFETY: successful SHGetKnownFolderPath returned a valid wide string until freed below.
        let len = (0..)
            .find(|&i| unsafe { *path.add(i) == 0 })
            .expect("NUL-terminated path");
        let wide = unsafe { std::slice::from_raw_parts(path, len) };
        Some(PathBuf::from(OsString::from_wide(wide)))
    } else {
        None
    };
    // SAFETY: the caller must free the non-null pointer with CoTaskMemFree.
    unsafe { CoTaskMemFree(path.cast()) };
    documents.map(|dir| dir.join(game.name()))
}

#[cfg(not(windows))]
pub fn default_game_user_dir(_: Game) -> Option<PathBuf> {
    None
}

static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

static RESTART_REQUESTED: AtomicBool = AtomicBool::new(false);

/// As [`request_quit`], and start the app again once it has stopped.
pub fn request_restart() {
    RESTART_REQUESTED.store(true, Ordering::Release);
    request_quit();
}

/// Whether the quit under way is to be followed by a start.
pub fn restart_requested() -> bool {
    RESTART_REQUESTED.load(Ordering::Acquire)
}

/// Ask the composition root to stop the service and remove the tray icon before quitting.
pub fn request_quit() {
    QUIT_REQUESTED.store(true, Ordering::Release);
}

/// Whether a quit was asked for since the last call.
pub fn take_quit_request() -> bool {
    QUIT_REQUESTED.swap(false, Ordering::AcqRel)
}
