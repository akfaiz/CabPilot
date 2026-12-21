//! The seam between the desktop UI and the service: a small typed command set
//! and one cheap status snapshot. The UI holds an `Arc<dyn AdminApi>`, so tests
//! can substitute a fake and the service can run without any UI.

use std::fmt;
use std::net::Ipv4Addr;

use crate::status::{AdminStatus, GameConnection};

/// A command could not be carried out. The text says what happened and what to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandError {
    message: String,
}

impl CommandError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CommandError {}

/// What the desktop UI can ask of the companion service. Every method is quick
/// and never waits on the network, so it is safe to call from the UI thread.
pub trait AdminApi: Send + Sync + 'static {
    /// The current snapshot. Cheap; poll a few times a second.
    fn status(&self) -> AdminStatus;

    /// Live game state for the tray, where no map or device snapshot is needed.
    fn game_connection(&self) -> Option<GameConnection> {
        let status = self.status();
        status.startup_problem.is_none().then_some(status.game)
    }

    /// Open a pairing code for a new device. `address` picks the PC address the
    /// device is told to connect to; `None` chooses the one the PC reaches the
    /// network through. Replaces any code that is open.
    fn begin_pairing(&self, address: Option<Ipv4Addr>) -> Result<(), CommandError>;

    /// Withdraw the open code, or dismiss the result of the last one.
    fn cancel_pairing(&self);

    /// Answer the approval prompt `id`. False if it is no longer open.
    fn answer_approval(&self, id: u64, allow: bool) -> bool;

    /// The id of the approval prompt that is waiting, if any. Cheaper than
    /// [`AdminApi::status`]; the shell asks it often to notice a device that
    /// needs an answer while the window is hidden in the tray.
    fn pending_approval_id(&self) -> Option<u64> {
        self.status().approval.map(|prompt| prompt.id)
    }

    /// Stop serving and withdraw the network announcement. Safe to call twice.
    /// Call it before the process exits, so devices see the PC leave at once.
    fn shutdown(&self) {}

    /// Build the map package for a profile's mods, in the background. Watch
    /// [`AdminStatus::map_build`]. `profile` is the id of a profile from
    /// [`AdminStatus::map_profiles`]. Fails at once if a build is already
    /// running or the service cannot build at all.
    fn start_map_build(&self, _profile: String) -> Result<(), CommandError> {
        Err(CommandError::new("Building maps is not available."))
    }

    /// Stop the running map build. Nothing is published. Safe at any time.
    fn cancel_map_build(&self) {}

    /// Delete a map package from this PC by its ID (see [`AdminStatus::map_packages`]).
    /// Tablets that already saved it keep their copy. Refused while a build runs.
    fn delete_map(&self, _id: &str) -> Result<(), CommandError> {
        Err(CommandError::new("Deleting maps is not available."))
    }

    /// Where the package of map `id` is on this PC (see [`AdminStatus::map_packages`]),
    /// so the app can draw a preview of it. `None` if that map is no longer here.
    fn map_package_path(&self, _id: &str) -> Option<std::path::PathBuf> {
        None
    }

    /// Copy the telemetry plugin that ships with the app into the game's
    /// `plugins` folder, keeping the old one as `.bak`. Refused while the game
    /// runs. Watch [`AdminStatus::plugin`].
    fn install_plugin(&self) -> Result<(), CommandError> {
        Err(CommandError::new("Installing the plugin is not available."))
    }

    /// Remove a paired device. Its open screens are closed and its token stops working.
    fn revoke_device(&self, id: &str) -> Result<(), CommandError>;
}
