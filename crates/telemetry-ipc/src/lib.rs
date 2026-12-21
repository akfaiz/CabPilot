//! Versioned shared-memory ABI between the in-game plugin and the companion.
//!
//! * [`frame`]: the plain-data telemetry payload, with [`channels`].
//! * [`details`]: configurations and gameplay events, written when they change.
//! * [`region`]: the header, seqlock protocol, [`FrameWriter`] and
//!   [`FrameReader`]. Safe to use over any [`RegionBacking`].
//! * `mapping` (Windows): a named file mapping that backs a region across
//!   processes.
//!
//! Nothing here holds a lock the game could wait on, allocates in the publish
//! path, or stores a pointer in shared memory.

pub mod channels;
pub mod details;
pub mod frame;
#[cfg(windows)]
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
pub const DEFAULT_MAPPING_NAME: &str = "Local\\akfaiz.CabPilot.Telemetry.v1";
