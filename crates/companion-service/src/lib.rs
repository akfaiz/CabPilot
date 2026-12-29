//! The reusable companion service. It must never depend on GPUI so it can run
//! headless for integration tests and a future CLI host.
//!
//! * [`CompanionService`] owns the LAN API server, pairing, the paired-device
//!   list, mDNS announcement and the telemetry source on its own Tokio runtime.
//! * [`AdminApi`] is the small command set and status snapshot the desktop UI
//!   uses; [`AdminStatus`] never includes the 20 Hz telemetry stream.

mod api;
mod approval;
mod checkpoints;
mod map_build;
#[cfg(any(windows, target_os = "linux", test))]
mod map_identity;
pub mod map_progress;
pub mod paths;
mod plugin_install;
mod problem;
mod profiles;
mod service;
mod status;
mod update;

pub use api::AdminApi;
pub use cabpilot_protocol::builder::{MapPart, ProfileMods};
pub use cabpilot_protocol::messages::ProfileRef;
pub use map_build::{
    BuildProcess, MAP_BUILD_FLAG, MapBuildPhase, MapBuildSettings, MapBuildState, MapBuildSummary,
    MapBuilder, ProcessEnd, PublishedMap, ToolProcess,
};
pub use plugin_install::{PLUGIN_FILE, PluginInstaller, PluginState, Plugins};
pub use problem::{
    CommandError, MapBuildProblem, MapIdentityProblem, PackageCheck, PluginProblem, PluginStep,
    ServerProblem, UpdateProblem,
};
pub use profiles::{GameSource, ProfileListing, ProfileMap, ProfileStatus, default_cloud_roots};
pub use scs_vfs::Game;
pub use service::{CompanionService, ServiceConfig, StartError, UnavailableService};
pub use status::{
    AdminStatus, ApprovalPrompt, DeviceEntry, DiscoveryState, FoundFolders, GameConnection,
    MapIdentityState, PairingCode, PairingEnd, PairingState, ServerState,
};
pub use update::{ReadyUpdate, UpdateState, UpdateStatus, UpdateTarget, release_page};
