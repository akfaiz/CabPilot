//! Narrow platform seams for the desktop shell: single-instance handling, the
//! notification-area (tray) icon, the games' folders, the Steam Deck's Game Mode
//! and how the app starts again. Windows and Linux are supported; other targets compile with fallbacks.

pub mod game_mode;
pub mod single_instance;
pub mod tray;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use companion_service::{Game, UpdateTarget};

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

/// The games run under Proton, which has a Documents folder of its own.
#[cfg(not(windows))]
pub fn default_game_user_dir(game: Game) -> Option<PathBuf> {
    companion_service::paths::default_game_user_dir(game)
}

/// The program to run to start this app again. In an AppImage the executable is
/// in a mount that goes away with this process, so it is the AppImage itself.
pub fn program_to_restart() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    Ok(restart_target(exe, var("APPDIR"), var("APPIMAGE")))
}

/// How this copy was installed, if it is one that can update itself: from the Windows installer, or as an AppImage.
/// One that was built here, or unpacked by hand, is left alone.
pub fn update_target() -> Option<UpdateTarget> {
    let program = program_to_restart().ok()?;
    if cfg!(windows) {
        installed_by_setup(&program).then_some(UpdateTarget::WindowsInstaller)
    } else {
        // It is another file than the running one only in an AppImage.
        (std::env::current_exe().ok()? != program).then_some(UpdateTarget::AppImage(program))
    }
}

/// The installer gives the program this name and puts its uninstaller beside it (`packaging/windows/cabpilot.nsi`).
fn installed_by_setup(program: &std::path::Path) -> bool {
    program
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("cabpilot.exe"))
        && program.with_file_name("uninstall.exe").is_file()
}

/// `APPIMAGE` counts only if this executable is in its mount: a program started
/// from another AppImage, such as a terminal, inherits both variables.
fn restart_target(exe: PathBuf, mount: Option<PathBuf>, image: Option<PathBuf>) -> PathBuf {
    match (mount, image) {
        (Some(mount), Some(image)) if exe.starts_with(&mount) => image,
        _ => exe,
    }
}

/// Let a map build during a drive give way to the game. On Windows the service
/// sets the priority when it starts the builder.
pub fn lower_priority() {
    #[cfg(target_os = "linux")]
    let _ = rustix::process::nice(10);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_installer_put_there_counts_as_installed() {
        let dir = std::env::temp_dir().join(format!("cabpilot-installed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // As `cargo build` leaves it.
        assert!(!installed_by_setup(&dir.join("cabpilot.exe")));
        std::fs::write(dir.join("uninstall.exe"), "").unwrap();
        assert!(installed_by_setup(&dir.join("cabpilot.exe")));
        assert!(!installed_by_setup(&dir.join("cabpilot-0.1.0.exe")));
        std::fs::remove_dir_all(&dir).unwrap();
        // Tests never look for updates.
        assert_eq!(update_target(), None);
    }

    #[test]
    fn an_appimage_starts_again_as_the_appimage() {
        let path = |text: &str| Some(PathBuf::from(text));
        let exe = PathBuf::from("/tmp/.mount_Cab/usr/bin/cabpilot");
        let image = path("/home/x/CabPilot.AppImage");
        assert_eq!(
            Some(restart_target(
                exe.clone(),
                path("/tmp/.mount_Cab"),
                image.clone()
            )),
            image
        );
        assert_eq!(
            restart_target(exe.clone(), path("/tmp/.mount_Term"), image),
            exe
        );
        assert_eq!(restart_target(exe.clone(), None, None), exe);
    }
}
