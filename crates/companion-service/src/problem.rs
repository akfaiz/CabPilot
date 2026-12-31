//! Everything that can go wrong, as data. The service says what happened; the UI has the words for it, in the player's
//! language. A `detail` is a technical reason from the system or from the code that read a file, shown as it is.

use std::fmt;
use std::path::PathBuf;

use scs_vfs::Game;

/// Why the LAN server is not serving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerProblem {
    /// There is no folder for CabPilot's data. Only the app can find this, before the service exists.
    DataFolderMissing,
    /// The saved server identity cannot be read back.
    IdentityDamaged {
        data_dir: PathBuf,
    },
    /// The list of paired devices cannot be read back.
    DeviceListDamaged {
        data_dir: PathBuf,
    },
    /// The data folder cannot be read or written.
    DataFolderUnusable {
        data_dir: PathBuf,
    },
    /// The background runtime could not start.
    RuntimeFailed,
    /// The PC is on no private network.
    NoNetwork,
    PortInUse {
        port: u16,
    },
    PortDenied {
        port: u16,
    },
    NetworkStartFailed {
        detail: String,
    },
}

/// What the finished package failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageCheck {
    /// The builder wrote no package the server would list.
    NoPackage,
    /// It was built from other files than the ones planned.
    OtherSource,
    OtherProfile,
    WrongGameOrModule,
    MapId,
    Manifest,
}

/// Why a map was not built, or cannot be built for a profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapBuildProblem {
    /// No profile has the id asked for.
    UnknownProfile,
    ProfileNotFound {
        name: String,
    },
    ProfileFileMissing {
        name: String,
    },
    ProfileUnreadable {
        name: String,
        detail: String,
    },
    /// The profile's mods or map cannot be used. `mod_fault` says that one mod is the cause.
    ProfileUnmappable {
        name: String,
        detail: String,
        mod_fault: bool,
    },
    GameNotFound(Game),
    GameUnreadable {
        game: Game,
        detail: String,
    },
    /// A file changed while it was being looked at.
    GameFilesChanged {
        detail: String,
    },
    /// The builder process could not read the profiles.
    ProfilesUnreadable {
        detail: String,
    },
    BuilderNotStarted {
        detail: String,
    },
    BuildFailed {
        detail: String,
    },
    /// The build failed on a file of this mod, which the map needs and which cannot be read.
    ModUnreadable {
        name: String,
        detail: String,
    },
    StagingNotCleared {
        detail: String,
    },
    StagingNotCreated {
        detail: String,
    },
    PackageRejected(PackageCheck),
    PackageNotMoved {
        detail: String,
    },
}

/// Why the game's map cannot be identified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapIdentityProblem {
    LogNotFound { game: Game, path: PathBuf },
    LogBusy,
    LogUnreadable { detail: String },
    PluginMissing,
    OtherSession,
    NoMapLoaded,
    UnsupportedMod { name: String, reason: String },
    FilesChanged,
    Unidentified { detail: String },
}

/// The step of a plugin install or removal that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginStep {
    CreateFolder,
    Write,
    ReplaceOld,
    PutInPlace,
    Remove,
}

/// Why the plugin was not installed or removed. Nothing in the game's folder was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginProblem {
    /// The plugin that ships with the app is missing.
    BundleMissing,
    GameNotFound(Game),
    GameRunning(Game),
    /// Windows refused, or another program holds the file.
    Denied {
        step: PluginStep,
        dir: PathBuf,
    },
    Failed {
        step: PluginStep,
        dir: PathBuf,
        detail: String,
    },
    CopyMismatch,
    /// The installed file did not match, and the old one was put back.
    InstalledMismatch,
}

/// Why there is no word of a newer version, or it was not installed. The app is as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateProblem {
    /// GitHub did not answer, or refused.
    Unreachable {
        detail: String,
    },
    /// The answer is not what GitHub's releases look like.
    Unreadable,
    /// What was downloaded is not the file of the release.
    Damaged,
    NotWritten {
        folder: PathBuf,
        detail: String,
    },
}

/// A command could not be carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    BuildingUnavailable,
    DeletingUnavailable,
    PluginInstallUnavailable,
    /// The service did not start.
    ServiceUnavailable(ServerProblem),
    NoPairedDevices,
    NoMaps,
    /// The game's user folder is unknown.
    NoUserFolder(Game),
    NetworkNotRunning,
    TooManyDevices {
        max: usize,
    },
    NoPairingAddress,
    PairingCodeFailed,
    DeviceAlreadyRemoved,
    DeviceListNotSaved,
    /// The switch is in force, but only until the app closes.
    SwitchNotSaved,
    BuildAlreadyRunning,
    BuildNotStarted {
        detail: String,
    },
    /// A map cannot be deleted while one is being built.
    BuildRunning,
    MapGone,
    MapNotDeleted {
        detail: String,
    },
    Plugin(PluginProblem),
    /// There is no newer version to install, or it is being installed.
    UpdateUnavailable,
}

/// For logs. What a person reads comes from the app's catalog.
impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for CommandError {}

impl From<PluginProblem> for CommandError {
    fn from(problem: PluginProblem) -> Self {
        Self::Plugin(problem)
    }
}
