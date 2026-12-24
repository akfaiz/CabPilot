//! Single-instance guard with a local activation signal.
//!
//! On Windows the first process owns a per-user named mutex and listens on a
//! named event. On Linux it listens on a per-user abstract socket, which has no
//! file and is free again as soon as the process ends. A later launch signals
//! the first and exits, so repeated launches restore the existing window instead
//! of starting a second service.
//!
//! Other targets always report `Primary` and never receive an activation.

use std::sync::mpsc::Receiver;

/// Result of trying to become the single running instance.
#[derive(Debug)]
pub enum Acquired {
    /// This process is the running instance. Keep the value alive until exit.
    Primary(PrimaryInstance),
    /// Another instance exists and has been asked to show its window.
    Secondary,
}

/// Application-wide name; the OS keeps one mutex and one event per user session.
pub const APP_NAME: &str = "CabPilot";

#[cfg(windows)]
pub use windows_impl::{PrimaryInstance, acquire_named};

#[cfg(target_os = "linux")]
pub use linux_impl::{PrimaryInstance, acquire_named};

#[cfg(not(any(windows, target_os = "linux")))]
pub use fallback_impl::{PrimaryInstance, acquire_named};

/// Become the single instance for the real application.
pub fn acquire() -> std::io::Result<Acquired> {
    acquire_named(APP_NAME)
}

impl PrimaryInstance {
    /// Number of activation requests received since the last call.
    pub fn take_activations(&self) -> usize {
        let receiver: &Receiver<()> = self.receiver();
        receiver.try_iter().count()
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::io;
    use std::ptr::null;
    use std::sync::mpsc::{self, Receiver};
    use std::thread::JoinHandle;

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForMultipleObjects,
    };

    use super::Acquired;

    #[derive(Debug)]
    pub struct PrimaryInstance {
        mutex: usize,
        activate: usize,
        stop: usize,
        listener: Option<JoinHandle<()>>,
        activations: Receiver<()>,
    }

    impl PrimaryInstance {
        pub(super) fn receiver(&self) -> &Receiver<()> {
            &self.activations
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// Try to become the single instance for `name`.
    pub fn acquire_named(name: &str) -> io::Result<Acquired> {
        let event_name = wide(&format!("Local\\{name}.Activate"));
        let mutex_name = wide(&format!("Local\\{name}.Instance"));

        // SAFETY: the name buffers are NUL-terminated and outlive the calls; a
        // null security descriptor selects the default per-user access.
        let activate = unsafe { CreateEventW(null(), 0, 0, event_name.as_ptr()) };
        if activate.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: as above. `GetLastError` is read immediately after the call
        // that sets it, before any other API can overwrite it.
        let (mutex, already_running) = unsafe {
            let mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
            (mutex, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        if mutex.is_null() {
            let error = io::Error::last_os_error();
            // SAFETY: `activate` is a valid handle owned by this function.
            unsafe { CloseHandle(activate) };
            return Err(error);
        }

        if already_running {
            // SAFETY: both handles are valid and owned here. The event stays
            // signaled until the primary waits on it, so there is no race with
            // a primary that is still starting up.
            unsafe {
                SetEvent(activate);
                CloseHandle(activate);
                CloseHandle(mutex);
            }
            return Ok(Acquired::Secondary);
        }

        // SAFETY: manual-reset, initially non-signaled, unnamed event.
        let stop = unsafe { CreateEventW(null(), 1, 0, std::ptr::null()) };
        if stop.is_null() {
            let error = io::Error::last_os_error();
            // SAFETY: both handles are valid and owned here.
            unsafe {
                CloseHandle(activate);
                CloseHandle(mutex);
            }
            return Err(error);
        }

        let (sender, activations) = mpsc::channel();
        let (activate_raw, stop_raw) = (activate as usize, stop as usize);
        let listener = std::thread::Builder::new()
            .name("cabpilot-activation".into())
            .spawn(move || {
                let handles: [HANDLE; 2] = [activate_raw as HANDLE, stop_raw as HANDLE];
                loop {
                    // SAFETY: both handles stay open until `PrimaryInstance`
                    // drops, which signals `stop` and joins this thread first.
                    let result =
                        unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                    if result == WAIT_OBJECT_0 {
                        if sender.send(()).is_err() {
                            break;
                        }
                    } else {
                        break;
                    }
                }
            })?;

        Ok(Acquired::Primary(PrimaryInstance {
            mutex: mutex as usize,
            activate: activate as usize,
            stop: stop as usize,
            listener: Some(listener),
            activations,
        }))
    }

    impl Drop for PrimaryInstance {
        fn drop(&mut self) {
            // SAFETY: the handles are valid until closed below. Signaling
            // `stop` ends the listener, which is joined before any close.
            unsafe {
                SetEvent(self.stop as HANDLE);
            }
            if let Some(listener) = self.listener.take() {
                let _ = listener.join();
            }
            // SAFETY: the listener has exited, so nothing else uses the handles.
            unsafe {
                CloseHandle(self.stop as HANDLE);
                CloseHandle(self.activate as HANDLE);
                CloseHandle(self.mutex as HANDLE);
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use std::io;
    use std::os::linux::net::SocketAddrExt as _;
    use std::os::unix::fs::MetadataExt as _;
    use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Receiver};
    use std::thread::JoinHandle;

    use super::Acquired;

    #[derive(Debug)]
    pub struct PrimaryInstance {
        address: SocketAddr,
        stop: Arc<AtomicBool>,
        listener: Option<JoinHandle<()>>,
        activations: Receiver<()>,
    }

    impl PrimaryInstance {
        pub(super) fn receiver(&self) -> &Receiver<()> {
            &self.activations
        }
    }

    /// Try to become the single instance for `name`. A connection is the whole
    /// message: it asks for the window and carries nothing.
    pub fn acquire_named(name: &str) -> io::Result<Acquired> {
        let user = std::fs::metadata("/proc/self")?.uid();
        let address = SocketAddr::from_abstract_name(format!("{name}.{user}"))?;
        let socket = match UnixListener::bind_addr(&address) {
            Ok(socket) => socket,
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                UnixStream::connect_addr(&address)?;
                return Ok(Acquired::Secondary);
            }
            Err(error) => return Err(error),
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let (sender, activations) = mpsc::channel();
        let listener = std::thread::Builder::new()
            .name("cabpilot-activation".into())
            .spawn(move || {
                for connection in socket.incoming() {
                    if stopped.load(Ordering::Acquire)
                        || connection.is_err()
                        || sender.send(()).is_err()
                    {
                        break;
                    }
                }
            })?;

        Ok(Acquired::Primary(PrimaryInstance {
            address,
            stop,
            listener: Some(listener),
            activations,
        }))
    }

    impl Drop for PrimaryInstance {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            // Wakes the listener, which then sees `stop`. If nothing answers it
            // has already ended.
            let _ = UnixStream::connect_addr(&self.address);
            if let Some(listener) = self.listener.take() {
                let _ = listener.join();
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod fallback_impl {
    use std::io;
    use std::sync::mpsc::{self, Receiver, Sender};

    use super::Acquired;

    #[derive(Debug)]
    pub struct PrimaryInstance {
        activations: Receiver<()>,
        _sender: Sender<()>,
    }

    impl PrimaryInstance {
        pub(super) fn receiver(&self) -> &Receiver<()> {
            &self.activations
        }
    }

    /// Always reports `Primary`.
    pub fn acquire_named(_name: &str) -> io::Result<Acquired> {
        let (sender, activations) = mpsc::channel();
        Ok(Acquired::Primary(PrimaryInstance {
            activations,
            _sender: sender,
        }))
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn unique_name(tag: &str) -> String {
        format!("CabPilot.Test.{tag}.{}", std::process::id())
    }

    #[test]
    fn second_acquire_is_secondary_and_activates_primary() {
        let name = unique_name("activate");
        let Acquired::Primary(primary) = acquire_named(&name).unwrap() else {
            panic!("first acquire must be primary");
        };
        assert!(matches!(acquire_named(&name).unwrap(), Acquired::Secondary));

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut seen = 0;
        while seen == 0 && Instant::now() < deadline {
            seen += primary.take_activations();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(seen, 1, "primary should receive one activation");
    }

    #[test]
    fn name_is_free_again_after_primary_drops() {
        let name = unique_name("release");
        let first = acquire_named(&name).unwrap();
        assert!(matches!(first, Acquired::Primary(_)));
        drop(first);
        assert!(matches!(
            acquire_named(&name).unwrap(),
            Acquired::Primary(_)
        ));
    }
}
