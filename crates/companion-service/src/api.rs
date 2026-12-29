//! The seam between the desktop UI and the service: a small typed command set
//! and one cheap status snapshot. The UI holds an `Arc<dyn AdminApi>`, so tests
//! can substitute a fake and the service can run without any UI.

use std::net::Ipv4Addr;

use cabpilot_protocol::builder::MapPart;
use scs_vfs::Game;

use crate::problem::CommandError;
use crate::status::{AdminStatus, GameConnection};
use crate::update::ReadyUpdate;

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
    /// [`AdminStatus::map_build`]. `game` and `profile` name a profile from
    /// [`AdminStatus::map_profiles`] (the two games may have profiles of the
    /// same id). `without` is left out of the map. Fails at once if a build is already running or the service
    /// cannot build at all.
    fn start_map_build(
        &self,
        _game: Game,
        _profile: String,
        _without: Vec<MapPart>,
    ) -> Result<(), CommandError> {
        Err(CommandError::BuildingUnavailable)
    }

    /// Stop the running map build. Nothing is published. Safe at any time.
    fn cancel_map_build(&self) {}

    /// Delete a map package from this PC by its ID (see [`AdminStatus::map_packages`]).
    /// Tablets that already saved it keep their copy. Refused while a build runs.
    fn delete_map(&self, _id: &str) -> Result<(), CommandError> {
        Err(CommandError::DeletingUnavailable)
    }

    /// Where the package of map `id` is on this PC (see [`AdminStatus::map_packages`]),
    /// so the app can draw a preview of it. `None` if that map is no longer here.
    fn map_package_path(&self, _id: &str) -> Option<std::path::PathBuf> {
        None
    }

    /// Copy the telemetry plugin that ships with the app into `game`'s
    /// `plugins` folder, keeping the old one as `.bak`. Refused while that game
    /// runs. Watch [`AdminStatus::plugins`].
    fn install_plugin(&self, _game: Game) -> Result<(), CommandError> {
        Err(CommandError::PluginInstallUnavailable)
    }

    /// Take the telemetry plugin out of `game`'s `plugins` folder. Refused while
    /// that game runs. Fine when it is not there.
    fn remove_plugin(&self, _game: Game) -> Result<(), CommandError> {
        Err(CommandError::PluginInstallUnavailable)
    }

    /// Let paired devices press the game's buttons, or not (see
    /// [`AdminStatus::button_box`]). Off lets go of what they hold at once.
    fn set_button_box(&self, _on: bool) -> Result<(), CommandError> {
        Err(CommandError::SwitchNotSaved)
    }

    /// Let paired devices be led by the checkpoints of the in-game map, or not
    /// (see [`AdminStatus::game_checkpoints`]). While off no save is read.
    fn set_game_checkpoints(&self, _on: bool) -> Result<(), CommandError> {
        Err(CommandError::SwitchNotSaved)
    }

    /// Look for a newer version of the app now. Watch [`AdminStatus::update`].
    fn check_for_update(&self) {}

    /// Look for a newer version once a day, or not.
    fn set_update_check(&self, _on: bool) -> Result<(), CommandError> {
        Err(CommandError::SwitchNotSaved)
    }

    /// Download the newer version that was found and make it ready. Watch [`AdminStatus::update`] and
    /// [`AdminApi::ready_update`].
    fn install_update(&self) -> Result<(), CommandError> {
        Err(CommandError::UpdateUnavailable)
    }

    /// Set once a newer version waits for the app to close: the app then quits and starts it. Not while a map is
    /// being built, which would be lost. Cheap; the shell asks it often.
    fn ready_update(&self) -> Option<ReadyUpdate> {
        None
    }

    /// Remove a paired device. Its open screens are closed and its token stops working.
    fn revoke_device(&self, id: &str) -> Result<(), CommandError>;
}
