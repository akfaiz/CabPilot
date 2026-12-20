//! Tile addressing shared by the projection and the vector tiler.

/// The highest zoom level supported (2^24 tiles per side keeps every
/// intermediate product exactly representable in an `f64`).
pub const MAX_ZOOM: u8 = 24;

/// One tile of the pyramid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    pub zoom: u8,
    pub x: u32,
    pub y: u32,
}

/// Why a projection could not be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectionError {
    /// Origin or span is not a finite number, or the span is not positive.
    NotFinite,
    /// A zoom above [`MAX_ZOOM`].
    ZoomTooHigh(u8),
}

impl std::fmt::Display for ProjectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFinite => write!(
                f,
                "the projection origin and span must be finite and the span positive"
            ),
            Self::ZoomTooHigh(z) => write!(f, "zoom {z} is above the maximum of {MAX_ZOOM}"),
        }
    }
}

impl std::error::Error for ProjectionError {}
