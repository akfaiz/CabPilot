//! The companion's end of the shared region on Linux.
//!
//! The game runs under Proton there. The plugin notices Wine and backs its
//! mapping with a file in `/dev/shm` ([`HOST_DIR`]), which this module maps
//! **read-only**. The file is memory (tmpfs), never on the disk, and goes away
//! with the game.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;

use memmap2::{MmapOptions, MmapRaw};

use crate::region::{REGION_SIZE, Region, RegionBacking};
use crate::{HOST_DIR, host_file_name};

/// A mapped view of the shared region. Unmaps on drop.
#[derive(Debug)]
pub struct NamedMapping {
    view: MmapRaw,
}

impl NamedMapping {
    /// Open an existing mapping read-only. Fails if the publisher has not
    /// created it yet; callers retry.
    pub fn open_read_only(name: &str) -> io::Result<Self> {
        let file = host_file_name(name)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "unusable mapping name"))?;
        Self::open_file(&Path::new(HOST_DIR).join(file))
    }

    /// `/dev/shm` is open to every account, so only a regular file of this
    /// user's own is taken, and one that has room for the whole region.
    fn open_file(path: &Path) -> io::Result<Self> {
        let named = fs::symlink_metadata(path)?;
        let file = if named.is_file() {
            File::open(path)?
        } else {
            return Err(refused("not a regular file"));
        };
        let opened = file.metadata()?;
        if (opened.dev(), opened.ino()) != (named.dev(), named.ino()) {
            return Err(refused("replaced while it was opened"));
        }
        if opened.uid() != fs::metadata("/proc/self")?.uid() {
            return Err(refused("belongs to another user"));
        }
        if opened.len() < REGION_SIZE as u64 {
            return Err(refused("too small"));
        }
        let view = MmapOptions::new()
            .len(REGION_SIZE)
            .map_raw_read_only(&file)?;
        Ok(Self { view })
    }
}

fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("shared file {why}"))
}

impl RegionBacking for NamedMapping {
    fn region(&self) -> Region<'_> {
        // SAFETY: the view is `REGION_SIZE` bytes, page-aligned (so 8-byte
        // aligned) and stays mapped until `self` drops. The publisher writes
        // it with atomics and never shortens the file; readers only load.
        unsafe { Region::from_raw(self.view.as_ptr().cast_mut(), REGION_SIZE) }
            .expect("a mapped view has the requested size and page alignment")
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use super::*;
    use crate::frame::{TelemetryFrame, valid};
    use crate::region::{FrameReader, FrameWriter, RegionError};

    /// Stands in for the plugin: the same file, mapped for writing.
    struct Publisher(MmapRaw);

    impl RegionBacking for Publisher {
        fn region(&self) -> Region<'_> {
            // SAFETY: as in `NamedMapping::region`, over a writable view.
            unsafe { Region::from_raw(self.0.as_mut_ptr(), REGION_SIZE) }.unwrap()
        }
    }

    struct Shared {
        name: String,
        path: PathBuf,
    }

    impl Shared {
        fn new(tag: &str) -> Self {
            let name = format!("Local\\CabPilot.Test.{tag}.{}", std::process::id());
            let path = Path::new(HOST_DIR).join(host_file_name(&name).unwrap());
            Self { name, path }
        }

        fn publish(&self) -> Publisher {
            let file = File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&self.path)
                .unwrap();
            file.set_len(REGION_SIZE as u64).unwrap();
            Publisher(MmapOptions::new().len(REGION_SIZE).map_raw(&file).unwrap())
        }
    }

    impl Drop for Shared {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    #[test]
    fn frames_flow_through_the_shared_file() {
        let shared = Shared::new("flow");
        assert!(NamedMapping::open_read_only(&shared.name).is_err());

        let publisher = shared.publish();
        assert_eq!(
            FrameReader::open(NamedMapping::open_read_only(&shared.name).unwrap()).unwrap_err(),
            RegionError::BadMagic
        );
        let mut writer = FrameWriter::initialize(publisher, 42, valid::SPEED);
        let reader =
            FrameReader::open(NamedMapping::open_read_only(&shared.name).unwrap()).unwrap();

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
    fn a_file_that_is_not_the_plugins_is_refused() {
        let short = Shared::new("short");
        fs::write(&short.path, [0; 64]).unwrap();
        assert!(NamedMapping::open_read_only(&short.name).is_err());

        let target = Shared::new("target");
        let _publisher = target.publish();
        assert!(NamedMapping::open_read_only(&target.name).is_ok());
        let link = Shared::new("link");
        symlink(&target.path, &link.path).unwrap();
        assert!(NamedMapping::open_read_only(&link.name).is_err());

        assert!(NamedMapping::open_read_only("Local\\../etc/passwd").is_err());
    }
}
