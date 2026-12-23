//! The two games CabPilot reads, and what differs between their installations.

use std::path::Path;

/// Euro Truck Simulator 2 or American Truck Simulator. They share their file
/// formats; only names and Steam ids differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Game {
    Ets2,
    Ats,
}

impl Game {
    pub const ALL: [Self; 2] = [Self::Ets2, Self::Ats];

    /// The short word used on the wire, in package manifests and in file names.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Ets2 => "ets2",
            Self::Ats => "ats",
        }
    }

    /// The game's name, which is also its folder in a Steam library and in the
    /// user's Documents.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Ets2 => "Euro Truck Simulator 2",
            Self::Ats => "American Truck Simulator",
        }
    }

    /// The program in the installation's `bin/win_x64`.
    #[must_use]
    pub fn executable(self) -> &'static str {
        match self {
            Self::Ets2 => "eurotrucks2.exe",
            Self::Ats => "amtrucks.exe",
        }
    }

    /// The Steam application id, which names the Workshop and Cloud folders.
    #[must_use]
    pub fn steam_app_id(self) -> &'static str {
        match self {
            Self::Ets2 => "227300",
            Self::Ats => "270880",
        }
    }

    /// The game installed in `dir`: ATS if its program is there, else ETS2.
    #[must_use]
    pub fn of_installation(dir: &Path) -> Self {
        if dir
            .join("bin/win_x64")
            .join(Self::Ats.executable())
            .is_file()
        {
            Self::Ats
        } else {
            Self::Ets2
        }
    }
}
