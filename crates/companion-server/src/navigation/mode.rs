//! The navigation mode, and the file it is kept in.

use std::fs;
use std::io::{self, Read as _};
use std::path::Path;

use cabpilot_protocol::messages::{NavigationMode, SetNavigationMode};
use map_route::RouteMode;

/// The most that is read of the file that keeps the mode; it holds one word.
const MODE_FILE_BYTES: u64 = 1024;

pub(super) fn route_mode(mode: NavigationMode) -> RouteMode {
    match mode {
        NavigationMode::Best => RouteMode::Best,
        NavigationMode::Shortest => RouteMode::Shortest,
        NavigationMode::SmallRoads => RouteMode::SmallRoads,
    }
}

/// The mode kept in the file at `path`; the default when there is none that can be read.
pub(super) fn read_mode(path: &Path) -> NavigationMode {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MODE_FILE_BYTES).read_to_end(&mut bytes))
        .ok()
        .and_then(|_| serde_json::from_slice::<SetNavigationMode>(&bytes).ok())
        .map_or_else(NavigationMode::default, |kept| kept.mode)
}

/// Keeps the mode in the file at `path`.
pub(super) fn write_mode(path: &Path, mode: NavigationMode) -> io::Result<()> {
    let bytes = serde_json::to_vec(&SetNavigationMode { mode })?;
    crate::identity::write_atomic(path, &bytes)
}
