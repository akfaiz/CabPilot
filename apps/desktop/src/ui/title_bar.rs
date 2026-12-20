//! The window's title bar. On Windows it is the system's, drawn light unless told otherwise, so a dark window would
//! have a white strip across its top.

use gpui_kit::Window;

/// Makes the system's title bar dark when `dark` and light when not. It does nothing where the title bar is not
/// the system's, or on a Windows too old to have a dark one.
pub fn follow(window: &Window, dark: bool) {
    #[cfg(windows)]
    imp::follow(window, dark);
    #[cfg(not(windows))]
    let _ = (window, dark);
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use gpui_kit::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};

    pub fn follow(window: &Window, dark: bool) {
        // `Window` has a method of its own by this name, which is not the raw handle.
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        // The attribute is a Win32 BOOL: a 32-bit 0 or 1.
        let value = i32::from(dark);
        // SAFETY: the handle is this window's own, and `value` is a live 4-byte BOOL for the length given.
        // A failure only leaves the title bar as it was.
        unsafe {
            DwmSetWindowAttribute(
                handle.hwnd.get() as *mut c_void,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                std::ptr::from_ref(&value).cast(),
                size_of::<i32>() as u32,
            );
        }
    }
}
