//! A switch of the administrator, kept in a small file of the data folder.

use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

/// The most that is read of the file.
const FILE_BYTES: u64 = 1024;

#[derive(Serialize, Deserialize)]
struct Kept {
    enabled: bool,
}

/// On, unless the file at `path` says otherwise. A file that is there and
/// cannot be read is off: the player may have switched it off.
pub(crate) fn read(path: &Path) -> bool {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) => return error.kind() == io::ErrorKind::NotFound,
    };
    let mut bytes = Vec::new();
    file.take(FILE_BYTES).read_to_end(&mut bytes).is_ok()
        && serde_json::from_slice::<Kept>(&bytes).is_ok_and(|kept| kept.enabled)
}

pub(crate) fn write(path: &Path, enabled: bool) -> io::Result<()> {
    crate::identity::write_atomic(path, &serde_json::to_vec(&Kept { enabled })?)
}

/// A switch that stays as it was set after a restart.
#[derive(Debug)]
pub struct KeptSwitch {
    on: AtomicBool,
    file: PathBuf,
}

impl KeptSwitch {
    /// The switch kept in the file at `path`; on when there is no such file.
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let file = path.into();
        Self {
            on: AtomicBool::new(read(&file)),
            file,
        }
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    /// In force at once, also when it cannot be kept on the disk, which is the error.
    pub fn set(&self, on: bool) -> io::Result<()> {
        self.on.store(on, Ordering::Relaxed);
        write(&self.file, on)
    }
}
