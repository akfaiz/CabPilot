//! Windows named file mapping backing a [`Region`].
//!
//! The publisher (in the game process) creates the mapping read-write. The
//! companion opens it **read-only**, so the OS, not just convention, prevents a
//! reader from corrupting what the game publishes. The default security
//! descriptor applies: access is limited to the creating user (plus the
//! administrators and the system), which is who runs the game.
//!
//! Under Wine (the game on Linux, through Proton) a named mapping exists only
//! inside Wine. There the publisher backs it with a file in the Linux side's
//! `/dev/shm`, so a native program can map the same memory. The name works as
//! before for programs in the same Wine prefix.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::AsRawHandle as _;
use std::ptr::null;
use std::sync::atomic::AtomicU64;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, FILE_MAP_READ, FILE_MAP_WRITE,
    MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};

use crate::region::{REGION_SIZE, Region, RegionBacking};
use crate::{HOST_DIR, host_file_name};

/// Whether this process runs under Wine, by the export Wine documents for it.
fn under_wine() -> bool {
    let ntdll = wide("ntdll.dll");
    // SAFETY: both names are NUL-terminated and outlive the calls; ntdll is
    // loaded in every process and never unloaded.
    unsafe {
        let module = GetModuleHandleW(ntdll.as_ptr());
        !module.is_null() && GetProcAddress(module, c"wine_get_version".as_ptr().cast()).is_some()
    }
}

/// The file behind the mapping `name` on the Linux side. Wine removes it when
/// its last handle closes, also when the game crashes, so a reader does not
/// find it once the game is gone.
fn create_host_file(name: &str) -> io::Result<File> {
    let file = host_file_name(name)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "unusable mapping name"))?;
    // Wine's Z: drive is the root of the Linux file system.
    OpenOptions::new()
        .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .write(true)
        .create(true)
        .truncate(false)
        .open(format!("Z:{HOST_DIR}/{file}"))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// A mapped view of the shared region. Unmaps and closes on drop.
#[derive(Debug)]
pub struct NamedMapping {
    handle: HANDLE,
    view: *mut u8,
    /// Bytes mapped at `view`.
    size: usize,
    /// True if this call created the mapping (as opposed to opening an
    /// existing one, for example after the companion created it first).
    created: bool,
    /// Under Wine: the file behind the mapping, held open because closing it
    /// deletes it, or why there is none.
    host_file: Option<io::Result<File>>,
}

// SAFETY: the mapping is plain process-wide memory addressed through atomics;
// the handle and pointer may move between threads. `Sync` is not implemented
// because dropping while shared would be unsound, but `&NamedMapping` is only
// used to produce `Region`s of atomics, which are safe to share. A shared
// reference is therefore sufficient to be `Sync` as well.
unsafe impl Send for NamedMapping {}
// SAFETY: see above; all access through `region()` is atomic.
unsafe impl Sync for NamedMapping {}

impl NamedMapping {
    /// Create the mapping read-write, or open the existing one read-write when
    /// it already exists (for example a restarted publisher).
    ///
    /// Under Wine it is also a file for programs on the Linux side. If that
    /// file cannot be made the mapping still works inside Wine; see
    /// [`Self::host_error`].
    pub fn create(name: &str) -> io::Result<Self> {
        Self::create_sized(name, REGION_SIZE)
    }

    pub(crate) fn create_sized(name: &str, size: usize) -> io::Result<Self> {
        let mut host_file = under_wine().then(|| create_host_file(name));
        let backed = match &host_file {
            Some(Ok(file)) => match Self::create_over(file.as_raw_handle(), name, size) {
                Ok(mapping) => Some(mapping),
                Err(error) => {
                    host_file = Some(Err(error));
                    None
                }
            },
            _ => None,
        };
        let mut mapping = match backed {
            Some(mapping) => mapping,
            None => Self::create_over(INVALID_HANDLE_VALUE, name, size)?,
        };
        mapping.host_file = host_file;
        Ok(mapping)
    }

    /// Create or open the mapping over `file`, or over memory for
    /// `INVALID_HANDLE_VALUE`.
    fn create_over(file: HANDLE, name: &str, size: usize) -> io::Result<Self> {
        let wide_name = wide(name);
        // SAFETY: `file` is an open handle or the documented placeholder;
        // `wide_name` is NUL-terminated and outlives the call; a null security
        // descriptor selects the default per-user access control.
        let handle = unsafe {
            CreateFileMappingW(
                file,
                null(),
                PAGE_READWRITE,
                0,
                size as u32,
                wide_name.as_ptr(),
            )
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: read immediately after the call that sets it.
        let created = unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
        Self::map(handle, FILE_MAP_ALL_ACCESS, created, size)
    }

    /// Open an existing mapping read-only. Fails if the publisher has not
    /// created it yet; callers retry.
    pub fn open_read_only(name: &str) -> io::Result<Self> {
        Self::open(name, FILE_MAP_READ, REGION_SIZE)
    }

    /// Open an existing mapping for writing too.
    pub(crate) fn open_read_write(name: &str, size: usize) -> io::Result<Self> {
        Self::open(name, FILE_MAP_READ | FILE_MAP_WRITE, size)
    }

    fn open(name: &str, access: u32, size: usize) -> io::Result<Self> {
        let wide_name = wide(name);
        // SAFETY: `wide_name` is NUL-terminated and outlives the call.
        let handle = unsafe { OpenFileMappingW(access, 0, wide_name.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Self::map(handle, access, false, size)
    }

    fn map(handle: HANDLE, access: u32, created: bool, size: usize) -> io::Result<Self> {
        // SAFETY: `handle` is a valid mapping handle owned by this function.
        let view = unsafe { MapViewOfFile(handle, access, 0, 0, size) };
        if view.Value.is_null() {
            let error = io::Error::last_os_error();
            // SAFETY: `handle` is valid and not used afterwards.
            unsafe { CloseHandle(handle) };
            return Err(error);
        }
        Ok(Self {
            handle,
            view: view.Value.cast::<u8>(),
            size,
            created,
            host_file: None,
        })
    }

    /// Why a program on the Linux side cannot see this mapping, when the game
    /// runs under Wine. `None` if it can, and on Windows.
    pub fn host_error(&self) -> Option<&io::Error> {
        self.host_file.as_ref()?.as_ref().err()
    }

    pub(crate) fn words(&self) -> &[AtomicU64] {
        // SAFETY: the view is `size` bytes, page-aligned, and stays mapped as
        // long as `self`; both sides reach it through atomics only.
        unsafe { std::slice::from_raw_parts(self.view.cast::<AtomicU64>(), self.size / 8) }
    }

    /// Whether this call created the mapping.
    pub fn created(&self) -> bool {
        self.created
    }
}

impl RegionBacking for NamedMapping {
    fn region(&self) -> Region<'_> {
        // SAFETY: the view is `size` bytes, page-aligned (so 8-byte aligned)
        // and stays mapped until `self` drops. Writers use atomics.
        unsafe { Region::from_raw(self.view, self.size) }
            .expect("a mapped view has the requested size and page alignment")
    }
}

impl Drop for NamedMapping {
    fn drop(&mut self) {
        // SAFETY: the view and handle are valid and owned by `self`.
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.view.cast(),
            });
            CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{TelemetryFrame, valid};
    use crate::region::{FrameReader, FrameWriter, RegionError};

    fn unique_name(tag: &str) -> String {
        format!("Local\\CabPilot.Test.{tag}.{}", std::process::id())
    }

    #[test]
    fn reader_cannot_open_before_the_publisher_creates_it() {
        let name = unique_name("absent");
        assert!(NamedMapping::open_read_only(&name).is_err());
    }

    #[test]
    fn frames_flow_through_a_named_mapping() {
        let name = unique_name("flow");
        let publisher = NamedMapping::create(&name).unwrap();
        assert!(publisher.created());
        let mut writer = FrameWriter::initialize(publisher, 42, valid::SPEED);

        let consumer = NamedMapping::open_read_only(&name).unwrap();
        assert!(!consumer.created());
        let reader = FrameReader::open(consumer).unwrap();

        let frame = TelemetryFrame {
            valid: valid::SPEED,
            speed_mps: 31.5,
            ..TelemetryFrame::default()
        };
        writer.publish(&frame, 123);
        let snapshot = reader.read().unwrap();
        assert_eq!(snapshot.frame, frame);
        assert_eq!(snapshot.generation, 42);
    }

    #[test]
    fn a_second_publisher_reinitializes_the_same_mapping() {
        let name = unique_name("restart");
        let first = NamedMapping::create(&name).unwrap();
        let mut writer = FrameWriter::initialize(first, 1, 0);
        writer.publish(&TelemetryFrame::default(), 1);

        let reader = FrameReader::open(NamedMapping::open_read_only(&name).unwrap()).unwrap();
        assert_eq!(reader.info().unwrap().generation, 1);

        // The companion still holds the mapping, so a restarted plugin opens
        // the same object rather than creating a new one.
        let second = NamedMapping::create(&name).unwrap();
        assert!(!second.created());
        let _restarted = FrameWriter::initialize(second, 2, 0);
        assert_eq!(reader.info().unwrap().generation, 2);
    }

    #[test]
    fn a_read_only_view_still_validates_the_header() {
        let name = unique_name("validate");
        let publisher = NamedMapping::create(&name).unwrap();
        // Created but never initialized: magic is zero.
        let consumer = NamedMapping::open_read_only(&name).unwrap();
        assert_eq!(
            FrameReader::open(consumer).unwrap_err(),
            RegionError::BadMagic
        );
        drop(publisher);
    }
}
