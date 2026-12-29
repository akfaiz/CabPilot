//! The commands and the status snapshot the desktop UI uses.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::atomic::Ordering;
use std::time::Instant;

use cabpilot_protocol::builder::MapPart;
use companion_server::devices::{DeviceError, MAX_DEVICES};
use scs_vfs::Game;

use super::{CompanionService, PairingSession};
use crate::api::AdminApi;
use crate::problem::CommandError;
use crate::status::{
    AdminStatus, DeviceEntry, GameConnection, PairingCode, PairingEnd, PairingState, ServerState,
};
use crate::update::ReadyUpdate;

impl AdminApi for CompanionService {
    fn game_connection(&self) -> Option<GameConnection> {
        Some(match self.shared.hub.current().game_status {
            cabpilot_protocol::messages::GameStatus::Disconnected => GameConnection::Disconnected,
            cabpilot_protocol::messages::GameStatus::Stale => GameConnection::Stale,
            _ => GameConnection::Connected,
        })
    }

    fn status(&self) -> AdminStatus {
        let shared = &self.shared;
        let devices = shared.registry.list();
        let approval = shared.approvals.prompt();

        let mut live = shared.live();
        // A code that is no longer open has ended; say how, once.
        if let Some(session) = &live.session
            && !shared.pairing.has_open_offer()
            && approval.is_none()
        {
            let new_device = devices
                .iter()
                .find(|device| !session.known_devices.contains(&device.id));
            let end = if let Some(device) = new_device {
                Some(PairingEnd::Paired {
                    device_name: device.name.clone(),
                })
            } else if shared.approvals.storing_allowed_device() {
                // Allowed a moment ago; the server is still saving the device.
                // Ending now would report a failure for a pairing that worked.
                None
            } else if Instant::now() >= session.code.expires_at() {
                Some(PairingEnd::Expired)
            } else {
                Some(PairingEnd::NotCompleted)
            };
            if let Some(end) = end {
                live.session = None;
                live.pairing = PairingState::Ended(end);
            }
        }

        let telemetry = shared.hub.current();
        let game = self.game_connection().unwrap_or_default();
        AdminStatus {
            game,
            connected_game: game_of(telemetry.game)
                .filter(|_| game != GameConnection::Disconnected),
            server: live.server.clone(),
            startup_problem: None,
            discovery: live.discovery.clone(),
            devices: devices
                .into_iter()
                .map(|device| DeviceEntry {
                    id: device.id,
                    name: device.name,
                    paired_at_ms: device.created_ms,
                    last_seen_ms: device.last_seen_ms,
                    connected: device.connected,
                })
                .collect(),
            connected_devices: u32::try_from(shared.streams.load(Ordering::Relaxed))
                .unwrap_or(u32::MAX),
            pairing: live.pairing.clone(),
            approval,
            button_box: shared.controls.is_enabled(),
            game_checkpoints: shared.checkpoints.switch.is_on(),
            map_build: shared
                .map_builder
                .as_ref()
                .map(crate::map_build::MapBuilder::state)
                .unwrap_or_default(),
            map_build_percent: shared
                .map_builder
                .as_ref()
                .map_or(0, crate::map_build::MapBuilder::percent),
            folders: {
                let [ets2, ats] = shared
                    .user_dirs
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                [(Game::Ets2, ets2), (Game::Ats, ats)].map(|(game, user_data)| {
                    crate::status::FoundFolders {
                        installation: shared.plugin(game).installation(),
                        user_data,
                    }
                })
            },
            plugins: {
                let [ets2, ats] = &shared.plugins;
                crate::plugin_install::Plugins {
                    ets2: ets2.state(),
                    ats: ats.state(),
                }
            },
            map_packages: shared
                .map_builder
                .as_ref()
                .map(crate::map_build::MapBuilder::published)
                .unwrap_or_default(),
            map_profiles: shared
                .map_builder
                .as_ref()
                .map(|builder| {
                    let active = game_of(telemetry.game).zip(telemetry.profile.as_ref());
                    builder.profiles_with_active(active)
                })
                .unwrap_or_default(),
            profile_listing: shared
                .map_builder
                .as_ref()
                .map(crate::map_build::MapBuilder::profile_listing)
                .unwrap_or_default(),
            map_identity: if telemetry.source_map_id.is_some() {
                crate::status::MapIdentityState::Identified
            } else {
                shared
                    .identity_problem
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone()
                    .map_or(
                        crate::status::MapIdentityState::Unknown,
                        crate::status::MapIdentityState::Problem,
                    )
            },
            update: shared
                .updater
                .as_ref()
                .map(|updater| updater.status())
                .unwrap_or_default(),
        }
    }

    fn delete_map(&self, id: &str) -> Result<(), CommandError> {
        match &self.shared.map_builder {
            Some(builder) => builder.delete(id),
            None => Err(CommandError::NoMaps),
        }
    }

    fn map_package_path(&self, id: &str) -> Option<std::path::PathBuf> {
        self.shared.map_builder.as_ref()?.package_path(id)
    }

    fn install_plugin(&self, game: Game) -> Result<(), CommandError> {
        Ok(self
            .shared
            .plugin(game)
            .install(self.shared.may_run(game))?)
    }

    fn remove_plugin(&self, game: Game) -> Result<(), CommandError> {
        Ok(self.shared.plugin(game).remove(self.shared.may_run(game))?)
    }

    fn start_map_build(
        &self,
        game: Game,
        profile: String,
        without: Vec<MapPart>,
    ) -> Result<(), CommandError> {
        match &self.shared.map_builder {
            Some(builder) => builder.start(game, profile, without),
            None => Err(CommandError::NoUserFolder(game)),
        }
    }

    fn cancel_map_build(&self) {
        if let Some(builder) = &self.shared.map_builder {
            builder.cancel();
        }
    }

    fn begin_pairing(&self, address: Option<Ipv4Addr>) -> Result<(), CommandError> {
        let shared = &self.shared;
        let (addresses, port) = match &shared.live().server {
            ServerState::Running { addresses, port } => (addresses.clone(), *port),
            _ => {
                return Err(CommandError::NetworkNotRunning);
            }
        };
        let devices = shared.registry.list();
        if devices.len() >= MAX_DEVICES {
            return Err(CommandError::TooManyDevices { max: MAX_DEVICES });
        }
        let address = choose_address(&addresses, address).ok_or(CommandError::NoPairingAddress)?;

        let offer = shared.pairing.create_offer();
        let link = match companion_server::pairing_uri(
            &shared.identity,
            &address.to_string(),
            port,
            &offer,
        ) {
            Ok(link) => link,
            Err(_) => {
                shared.pairing.cancel();
                return Err(CommandError::PairingCodeFailed);
            }
        };
        let code = PairingCode::new(link, address, port, Instant::now() + offer.expires_in);
        let mut live = shared.live();
        live.session = Some(PairingSession {
            known_devices: devices.into_iter().map(|device| device.id).collect(),
            code: code.clone(),
        });
        live.pairing = PairingState::Showing(code);
        Ok(())
    }

    fn cancel_pairing(&self) {
        self.shared.pairing.cancel();
        let mut live = self.shared.live();
        live.session = None;
        live.pairing = PairingState::Idle;
    }

    fn answer_approval(&self, id: u64, allow: bool) -> bool {
        self.shared.approvals.answer(id, allow)
    }

    fn pending_approval_id(&self) -> Option<u64> {
        self.shared.approvals.prompt().map(|prompt| prompt.id)
    }

    fn shutdown(&self) {
        self.stop_supervisor();
    }

    fn set_button_box(&self, on: bool) -> Result<(), CommandError> {
        self.shared
            .controls
            .set_enabled(on)
            .map_err(|_| CommandError::SwitchNotSaved)
    }

    fn set_game_checkpoints(&self, on: bool) -> Result<(), CommandError> {
        self.shared
            .checkpoints
            .switch
            .set(on)
            .map_err(|_| CommandError::SwitchNotSaved)
    }

    fn check_for_update(&self) {
        if let Some(updater) = &self.shared.updater {
            updater.check();
        }
    }

    fn set_update_check(&self, on: bool) -> Result<(), CommandError> {
        match &self.shared.updater {
            Some(updater) => updater.set_automatic(on),
            None => Err(CommandError::UpdateUnavailable),
        }
    }

    fn install_update(&self) -> Result<(), CommandError> {
        match &self.shared.updater {
            Some(updater) => updater.install(),
            None => Err(CommandError::UpdateUnavailable),
        }
    }

    fn ready_update(&self) -> Option<ReadyUpdate> {
        let ready = self.shared.updater.as_ref()?.ready()?;
        let building = self
            .shared
            .map_builder
            .as_ref()
            .is_some_and(|builder| builder.state().is_running());
        (!building).then_some(ready)
    }

    fn revoke_device(&self, id: &str) -> Result<(), CommandError> {
        self.shared
            .registry
            .revoke(id)
            .map_err(|error| match error {
                DeviceError::UnknownDevice => CommandError::DeviceAlreadyRemoved,
                _ => CommandError::DeviceListNotSaved,
            })
    }
}

impl super::Shared {
    fn plugin(&self, game: Game) -> &crate::plugin_install::PluginInstaller {
        let [ets2, ats] = &self.plugins;
        match game {
            Game::Ets2 => ets2,
            Game::Ats => ats,
        }
    }

    /// Whether `game` may be running. A running game whose kind is not known may be this one.
    fn may_run(&self, game: Game) -> bool {
        use cabpilot_protocol::messages::GameStatus;
        let telemetry = self.hub.current();
        !matches!(telemetry.game_status, GameStatus::Disconnected)
            && game_of(telemetry.game).is_none_or(|running| running == game)
    }
}

fn game_of(kind: cabpilot_protocol::messages::GameKind) -> Option<Game> {
    use cabpilot_protocol::messages::GameKind;
    match kind {
        GameKind::Ets2 => Some(Game::Ets2),
        GameKind::Ats => Some(Game::Ats),
        GameKind::Unknown => None,
    }
}

/// The PC address the operating system would use to reach the local network.
/// A UDP "connect" only selects a route; nothing is sent.
fn default_route_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) => Some(address),
        IpAddr::V6(_) => None,
    }
}

fn choose_address(addresses: &[Ipv4Addr], requested: Option<Ipv4Addr>) -> Option<Ipv4Addr> {
    requested
        .filter(|address| addresses.contains(address))
        .or_else(|| default_route_address().filter(|address| addresses.contains(address)))
        .or_else(|| addresses.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_choice_prefers_the_request_then_the_route_then_the_first() {
        let a = Ipv4Addr::new(10, 0, 0, 5);
        let b = Ipv4Addr::new(192, 168, 1, 9);
        assert_eq!(choose_address(&[a, b], Some(b)), Some(b));
        // A request that is not one of ours is ignored rather than trusted.
        let stranger = Some(Ipv4Addr::new(8, 8, 8, 8));
        let chosen = choose_address(&[a, b], stranger).unwrap();
        assert!(chosen == a || chosen == b);
        assert_eq!(choose_address(&[], None), None);
    }
}
