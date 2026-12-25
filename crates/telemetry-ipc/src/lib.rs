//! Versioned shared-memory ABI between the in-game plugin and the companion.
//!
//! * [`frame`]: the plain-data telemetry payload, with [`channels`].
//! * [`details`]: configurations and gameplay events, written when they change.
//! * [`region`]: the header, seqlock protocol, [`FrameWriter`] and
//!   [`FrameReader`]. Safe to use over any [`RegionBacking`].
//! * [`input`]: the way back, the buttons a device holds down.
//! * `mapping` (Windows and Linux): backs a region across processes. On Windows
//!   a named file mapping; under Wine that mapping is also a file, which the
//!   companion maps on Linux.
//!
//! Nothing here holds a lock the game could wait on, allocates in the publish
//! path, or stores a pointer in shared memory.

pub mod channels;
pub mod details;
pub mod frame;
pub mod input;
#[cfg(windows)]
pub mod mapping;
#[cfg(target_os = "linux")]
#[path = "mapping_linux.rs"]
pub mod mapping;
pub mod region;

pub use details::TelemetryDetails;
pub use frame::{FRAME_WORDS, TelemetryFrame};
pub use region::{
    FrameReader, FrameWriter, HeapRegion, MAGIC, REGION_SIZE, Region, RegionBacking, RegionError,
    RegionInfo, Snapshot, VERSION_MAJOR, VERSION_MINOR,
};

/// Default name of the mapping. `Local\` keeps it inside the user's session,
/// where the game and the companion both run.
pub const DEFAULT_MAPPING_NAME: &str = "Local\\CabPilot.Telemetry.v1";

/// Default name of the mapping the companion presses the game's buttons through.
pub const DEFAULT_INPUT_MAPPING_NAME: &str = "Local\\CabPilot.Input.v1";

/// Where the plugin puts the mapping's file when the game runs under Wine: the
/// Linux side's shared memory, which both sides can reach.
#[cfg(any(windows, target_os = "linux"))]
const HOST_DIR: &str = "/dev/shm";

/// The file in [`HOST_DIR`] of the mapping called `name`: the name without its
/// namespace. `None` if that is not a plain file name.
#[cfg(any(windows, target_os = "linux"))]
fn host_file_name(name: &str) -> Option<&str> {
    let file = name.strip_prefix("Local\\").unwrap_or(name);
    (file.starts_with(|c: char| c.is_ascii_alphanumeric())
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')))
    .then_some(file)
}
