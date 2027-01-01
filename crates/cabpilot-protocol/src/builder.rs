//! What the companion service and its `map-build` child process say to each other. Both run on the PC: none of this is
//! part of the LAN API.
//!
//! The child prints one message per line, [`LINE_PREFIX`] followed by JSON. Every other line is for a person reading
//! the tool's output and is ignored by the service, so its wording can change freely.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Marks a line of the tool's output as a message.
pub const LINE_PREFIX: &str = "@cabpilot ";

/// One thing the tool says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum BuilderEvent {
    /// The game and mod archives are mounted.
    Mounted,
    LibraryLoaded,
    SectorsRead,
    /// The roads are collected and set over and under each other.
    RoadsCollected,
    /// The next three run side by side and can come in any order. The route graph is written.
    GraphBuilt,
    /// The land and its coast are drawn.
    LandDrawn,
    /// The ground is read, or was not needed.
    GroundRead,
    /// All that goes into the tiles is collected.
    LinesCollected,
    /// Tiles are about to be cut, from zoom `first` to zoom `last`.
    TilingStarted {
        first: u8,
        last: u8,
    },
    /// The water on the land is worked out, or there is none.
    WaterDrawn,
    /// The heights for the shading are drawn, or were left out.
    ShadingDrawn,
    ZoomBuilt {
        zoom: u8,
    },
    PackageWritten,
    /// The build is about to fail on a file of this mod, given by display name: the map needs it, and it cannot be
    /// read. The reason follows as the tool's error.
    ModAtFault {
        name: String,
    },
    /// Which map the game loaded, from the `identity` command.
    Identity {
        /// What the identity was worked out from, as the service reads it off the files itself.
        loaded_id: String,
        /// The [`BuildPlan::source_map_id`] of the map that goes with it.
        source_map_id: String,
    },
    /// One game profile, from the `profiles` command.
    Profile(Box<ProfileReport>),
}

impl BuilderEvent {
    /// The line that says this, without its line break. `None` if it cannot be written as JSON, which only a path that
    /// is not Unicode can cause.
    #[must_use]
    pub fn to_line(&self) -> Option<String> {
        serde_json::to_string(self)
            .ok()
            .map(|json| format!("{LINE_PREFIX}{json}"))
    }

    /// The message on `line`, or `None` for a line that carries none or one this version does not know.
    #[must_use]
    pub fn from_line(line: &str) -> Option<Self> {
        serde_json::from_str(line.strip_prefix(LINE_PREFIX)?).ok()
    }
}

/// A part of a map that can be left out when it is built, for a smaller file. The roads and what goes with them are
/// always in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MapPart {
    /// The heights a client shades the slopes with.
    Shading,
    /// Rivers, lakes and canals on the land.
    Water,
    /// The colors of the land by its height.
    Elevation,
    Buildings,
}

impl MapPart {
    pub const ALL: [Self; 4] = [Self::Shading, Self::Water, Self::Elevation, Self::Buildings];

    /// Its name on the tool's command line, in a manifest and in a settings file.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Shading => "shading",
            Self::Water => "water",
            Self::Elevation => "elevation",
            Self::Buildings => "buildings",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|part| part.code() == code)
    }

    /// The parts as one value: their codes with commas between.
    #[must_use]
    pub fn join(parts: &[Self]) -> String {
        let codes: Vec<&str> = parts.iter().map(|part| part.code()).collect();
        codes.join(",")
    }
}

/// What a profile's own `profile.sii` says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileMods {
    /// The map module the profile plays on.
    pub module: Option<String>,
    pub mod_count: usize,
    /// A ProMods map is among the mods. It keeps the base game's module name, so the module alone does not tell the two
    /// apart.
    pub promods: bool,
    /// The active mods in the profile's order, by display name (the first few dozen when there are very many).
    pub mods: Vec<String>,
}

/// The inputs of a profile's map, as the installed files and the profile give them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildPlan {
    /// The installation the archives are in.
    pub game_dir: PathBuf,
    pub module: String,
    /// The identity of the game files and the mods with map data that the map is made from.
    pub source_map_id: String,
    /// How many mods are mounted.
    pub mods: usize,
    /// The active mods that are not installed, by display name. The map is made without them.
    pub missing_mods: Vec<String>,
    /// The active Workshop mods with no package for this version of the game, by display name. The map is made without
    /// them, and may lack something the game shows.
    pub outdated_mods: Vec<String>,
    /// The active mods whose archive cannot be read, by display name. The map is made without them, and may lack
    /// something the game shows.
    pub unreadable_mods: Vec<String>,
    /// The profile's `profile.sii`.
    pub profile_file: PathBuf,
}

/// Why a profile's map cannot be planned. A `detail` is the technical reason from the code that read the files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "problem", rename_all = "camelCase")]
pub enum PlanProblem {
    GameNotFound,
    GameUnreadable {
        detail: String,
    },
    ProfileFileMissing,
    ProfileUnreadable {
        detail: String,
    },
    /// The profile's mods or map cannot be used. `mod_fault` says that one mod is the cause.
    Unmappable {
        detail: String,
        mod_fault: bool,
    },
    /// A file changed while it was being looked at.
    FilesChanged {
        detail: String,
    },
}

/// One game profile and what can be built for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileReport {
    /// The profile's folder name: its name as hex.
    pub id: String,
    pub name: String,
    /// `None` if the profile's file cannot be read.
    pub mods: Option<ProfileMods>,
    pub plan: Result<BuildPlan, PlanProblem>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_survives_its_line() {
        let report = BuilderEvent::Profile(Box::new(ProfileReport {
            id: "41".into(),
            name: "A".into(),
            mods: None,
            plan: Err(PlanProblem::GameNotFound),
        }));
        for event in [
            BuilderEvent::Mounted,
            BuilderEvent::TilingStarted { first: 6, last: 14 },
            BuilderEvent::Identity {
                loaded_id: "blake3:1".into(),
                source_map_id: "blake3:2".into(),
            },
            report,
        ] {
            let line = event.to_line().unwrap();
            assert!(line.starts_with(LINE_PREFIX) && !line.contains('\n'));
            assert_eq!(BuilderEvent::from_line(&line), Some(event));
        }
    }

    #[test]
    fn other_output_is_not_a_message() {
        for line in [
            "mounted 3 game archives",
            "@cabpilot not json",
            "@cabpilot {\"event\":\"new\"}",
        ] {
            assert_eq!(BuilderEvent::from_line(line), None, "{line}");
        }
    }
}
