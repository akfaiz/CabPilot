use std::fmt;

use crate::sector::ItemKind;

/// Why a sector could not be parsed. Sector files are untrusted input, so
/// every one of these is a normal outcome, never a panic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapError {
    /// The file is shorter than a field that has to be read.
    Truncated {
        at: usize,
        needed: usize,
        len: usize,
    },
    /// A value is impossible (a negative count, a count larger than the file).
    Corrupt(String),
    /// A sector version this parser has no rules for.
    UnsupportedVersion(i32),
    /// An item kind whose layout in this sector version is not known to be
    /// right: it changed over time and no real file has confirmed the older
    /// layout, so the item is refused rather than sized by a guess.
    UnverifiedLayout { kind: ItemKind, version: i32 },
    /// An item type this parser cannot size, so the items after it are lost.
    UnknownItem { kind: u32, offset: usize },
    /// The items, nodes and trailer do not add up to the file's length, so
    /// some item was sized wrongly.
    SizeMismatch { walked: usize, len: usize },
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated { at, needed, len } => {
                write!(
                    f,
                    "file ends at {len}, but {needed} bytes are needed at {at}"
                )
            }
            Self::Corrupt(what) => write!(f, "sector is damaged: {what}"),
            Self::UnsupportedVersion(v) => write!(f, "sector version {v} is not supported"),
            Self::UnverifiedLayout { kind, version } => write!(
                f,
                "{kind:?} items of sector version {version} have no verified layout"
            ),
            Self::UnknownItem { kind, offset } => {
                write!(f, "item type {kind} at {offset} has no known size")
            }
            Self::SizeMismatch { walked, len } => write!(
                f,
                "items and nodes end at {walked}, but the file is {len} bytes long"
            ),
        }
    }
}

impl std::error::Error for MapError {}
