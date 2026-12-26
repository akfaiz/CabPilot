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
    /// The road lines are collected.
    LinesCollected,
    /// Tiles are about to be cut, from zoom `first` to zoom `last`.
    TilingStarted {
        first: u8,
        last: u8,
    },
    ZoomBuilt {
        zoom: u8,
    },
    PackageWritten,
    /// One game profile, from the `profiles` command.
    Profile(Box<ProfileReport>),
    /// The checkpoints ahead in the newest saved game of a profile, from the `checkpoints` command.
    Checkpoints {
        /// When the game was saved, in milliseconds since 1970.
        saved_ms: u64,
        /// In order, in game meters (x east, z south).
        points: Vec<[f64; 2]>,
    },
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
    /// The identity of the mods and files the map is made from.
    pub source_map_id: String,
    /// How many mods are mounted.
    pub mods: usize,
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
            BuilderEvent::Checkpoints {
                saved_ms: 5,
                points: vec![[-72_784.859_375, 1.5]],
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
