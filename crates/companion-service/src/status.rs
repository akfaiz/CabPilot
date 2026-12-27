//! The small administrative snapshot the desktop UI observes.
//!
//! It deliberately excludes the 20 Hz telemetry stream: the UI never renders
//! live driving data. Every type is plain data and `PartialEq`, so a view can
//! poll cheaply and redraw only when something changed.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::time::Instant;

use scs_vfs::Game;

use crate::problem::{MapIdentityProblem, ServerProblem};

/// How the game plugin connection currently looks to the administrator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameConnection {
    /// No game process or publisher detected.
    #[default]
    Disconnected,
    /// Publisher present but heartbeat is older than the stale threshold.
    Stale,
    /// Fresh frames are arriving.
    Connected,
}

/// State of the LAN API server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ServerState {
    /// `start` has not been called, or the service shut down.
    #[default]
    Stopped,
    /// The first (or a restarted) listener is being set up.
    Starting,
    /// Listening on these addresses. The service retries by itself when a
    /// private network address appears or disappears.
    Running { addresses: Vec<Ipv4Addr>, port: u16 },
    /// Not listening. The service retries every few seconds.
    Failed(ServerProblem),
}

/// Whether the PC announces itself with mDNS so paired devices can find it
/// again after its address changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum DiscoveryState {
    #[default]
    Off,
    Announcing,
    /// Pairing by QR code still works; only automatic re-finding does not.
    Failed(String),
}

/// A paired device as the administrator sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceEntry {
    pub id: String,
    pub name: String,
    /// Unix milliseconds.
    pub paired_at_ms: u64,
    /// Unix milliseconds; 0 means never seen since pairing.
    pub last_seen_ms: u64,
    /// The device has a live connection now.
    pub connected: bool,
}

/// The pairing link behind a QR code. It carries the one-use secret, so it
/// never appears in `Debug` output.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingCode {
    link: String,
    address: Ipv4Addr,
    port: u16,
    expires_at: Instant,
}

impl PairingCode {
    /// Built by the service. Public so a UI test can stand in for the service.
    pub fn new(link: String, address: Ipv4Addr, port: u16, expires_at: Instant) -> Self {
        Self {
            link,
            address,
            port,
            expires_at,
        }
    }

    /// The text to encode in the QR code. Show it, do not log it.
    pub fn link(&self) -> &str {
        &self.link
    }

    /// The PC address the code points the device to.
    pub fn address(&self) -> Ipv4Addr {
        self.address
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// When the code stops working.
    pub fn expires_at(&self) -> Instant {
        self.expires_at
    }
}

impl fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingCode")
            .field("link", &"<redacted>")
            .field("address", &self.address)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

/// Why a pairing code is no longer on offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingEnd {
    /// A device paired with the code.
    Paired { device_name: String },
    /// Nobody used it in time.
    Expired,
    /// Used or withdrawn without a new device (for example the request was denied).
    NotCompleted,
}

/// The pairing code dialog's state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PairingState {
    #[default]
    Idle,
    /// A code is on offer.
    Showing(PairingCode),
    /// The last code ended. Cleared by `begin_pairing` or `cancel_pairing`.
    Ended(PairingEnd),
}

/// A device that holds a valid code and waits for the administrator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalPrompt {
    /// Identifies this request when answering, so a late click cannot answer the next one.
    pub id: u64,
    pub device_name: String,
    pub peer: IpAddr,
    /// When the PC stops waiting and denies.
    pub expires_at: Instant,
}

/// Whether the map the game has loaded is known, so a tablet can show the
/// truck on a downloaded map.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MapIdentityState {
    /// Nothing to report: the game is not driving yet.
    #[default]
    Unknown,
    /// The game's map is identified.
    Identified,
    /// The game is driving, but its map cannot be identified.
    Problem(MapIdentityProblem),
}

/// Where the identity worker leaves its latest problem for [`AdminStatus`].
pub(crate) type IdentityProblemSlot = std::sync::Arc<std::sync::Mutex<Option<MapIdentityProblem>>>;

/// The folders of a game as of the last look: chosen ones, or those that were found. `None` for one that is not there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoundFolders {
    pub installation: Option<PathBuf>,
    /// Where the profiles and mods are.
    pub user_data: Option<PathBuf>,
}

/// Everything the UI shows about the companion service.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdminStatus {
    /// The folders of each game that are in use, in [`Game::ALL`] order.
    pub folders: [FoundFolders; 2],
    pub game: GameConnection,
    /// Which game that connection is or was last with. None while disconnected, and for a game that says no name.
    pub connected_game: Option<Game>,
    pub server: ServerState,
    /// The service itself could not start. Its game, map and device data are unavailable.
    pub startup_problem: Option<ServerProblem>,
    pub discovery: DiscoveryState,
    pub devices: Vec<DeviceEntry>,
    /// Devices that currently have a live telemetry screen open.
    pub connected_devices: u32,
    pub pairing: PairingState,
    pub approval: Option<ApprovalPrompt>,
    /// Paired devices may press the game's buttons.
    pub button_box: bool,
    /// Paired devices may be led by the checkpoints of the in-game map, which are read from a save.
    pub game_checkpoints: bool,
    /// The map package build job.
    pub map_build: crate::map_build::MapBuildState,
    /// How far the running build is, 0 to 100 (an estimate from the steps the tool announces).
    pub map_build_percent: u8,
    /// Whether each game has the plugin that ships with this app.
    pub plugins: crate::plugin_install::Plugins,
    /// The map packages on this PC that devices can download, newest first.
    pub map_packages: Vec<crate::map_build::PublishedMap>,
    /// The game profiles on this PC with what is known of their mods and maps
    ///. The profile in the game's log comes first.
    pub map_profiles: Vec<crate::profiles::ProfileStatus>,
    /// Whether the profiles have been read.
    pub profile_listing: crate::profiles::ProfileListing,
    /// Whether the game's loaded map is identified.
    pub map_identity: MapIdentityState,
    /// A newer version of the app.
    pub update: crate::update::UpdateStatus,
}

impl AdminStatus {
    pub fn folders(&self, game: Game) -> &FoundFolders {
        let [ets2, ats] = &self.folders;
        match game {
            Game::Ets2 => ets2,
            Game::Ats => ats,
        }
    }

    pub fn server_running(&self) -> bool {
        matches!(self.server, ServerState::Running { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_status_is_idle() {
        let status = AdminStatus::default();
        assert_eq!(status.game, GameConnection::Disconnected);
        assert_eq!(status.connected_devices, 0);
        assert!(!status.server_running());
        assert_eq!(status.pairing, PairingState::Idle);
        assert!(status.approval.is_none());
    }

    #[test]
    fn a_pairing_code_never_prints_its_secret() {
        let code = PairingCode::new(
            "cabpilot://pair?s=SECRET-VALUE".to_owned(),
            Ipv4Addr::new(192, 168, 1, 5),
            47890,
            Instant::now(),
        );
        let printed = format!("{code:?} {:?}", PairingState::Showing(code.clone()));
        assert!(!printed.contains("SECRET-VALUE"), "{printed}");
        assert_eq!(code.link(), "cabpilot://pair?s=SECRET-VALUE");
    }
}
