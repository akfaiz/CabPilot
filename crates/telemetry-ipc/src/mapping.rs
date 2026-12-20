//! Windows named file mapping backing a [`Region`].
//!
//! The publisher (in the game process) creates the mapping read-write. The
//! companion opens it **read-only**, so the OS, not just convention, prevents a
//! reader from corrupting what the game publishes. The default security
//! descriptor applies: access is limited to the creating user (plus the
//! administrators and the system), which is who runs the game.

use std::io;
use std::ptr::null;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
    MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};

use crate::region::{REGION_SIZE, Region, RegionBacking};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// A mapped view of the shared region. Unmaps and closes on drop.
#[derive(Debug)]
pub struct NamedMapping {
    handle: HANDLE,
    view: *mut u8,
    /// True if this call created the mapping (as opposed to opening an
    /// existing one, for example after the companion created it first).
    created: bool,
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
    pub fn create(name: &str) -> io::Result<Self> {
        let wide_name = wide(name);
        // SAFETY: `wide_name` is NUL-terminated and outlives the call; a null
        // security descriptor selects the default per-user access control.
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                null(),
                PAGE_READWRITE,
                0,
                REGION_SIZE as u32,
                wide_name.as_ptr(),
            )
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: read immediately after the call that sets it.
        let created = unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
        Self::map(handle, FILE_MAP_ALL_ACCESS, created)
    }

    /// Open an existing mapping read-only. Fails if the publisher has not
    /// created it yet; callers retry.
    pub fn open_read_only(name: &str) -> io::Result<Self> {
        let wide_name = wide(name);
        // SAFETY: `wide_name` is NUL-terminated and outlives the call.
        let handle = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, wide_name.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Self::map(handle, FILE_MAP_READ, false)
    }

    fn map(handle: HANDLE, access: u32, created: bool) -> io::Result<Self> {
        // SAFETY: `handle` is a valid mapping handle owned by this function.
        let view = unsafe { MapViewOfFile(handle, access, 0, 0, REGION_SIZE) };
        if view.Value.is_null() {
            let error = io::Error::last_os_error();
            // SAFETY: `handle` is valid and not used afterwards.
            unsafe { CloseHandle(handle) };
            return Err(error);
        }
        Ok(Self {
            handle,
            view: view.Value.cast::<u8>(),
            created,
        })
    }

    /// Whether this call created the mapping.
    pub fn created(&self) -> bool {
        self.created
    }
}

impl RegionBacking for NamedMapping {
    fn region(&self) -> Region<'_> {
        // SAFETY: the view is `REGION_SIZE` bytes, page-aligned (so 8-byte
        // aligned) and stays mapped until `self` drops. Writers use atomics.
        unsafe { Region::from_raw(self.view, REGION_SIZE) }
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
        format!("Local\\akfaiz.CabPilot.Test.{tag}.{}", std::process::id())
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
