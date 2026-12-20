//! Announcing the server on the local network with mDNS / DNS-SD, so the
//! Android app can find the PC again when its address changes.
//!
//! The announcement is a hint, never trust (see
//! [`cabpilot_protocol::discovery`]): it carries the server id and a port, no
//! key and no secret, and clients still verify the pinned key. It is made only
//! on the interfaces the server itself listens on, so a VPN or virtual adapter
//! the server ignores never advertises the service either.

use std::collections::HashSet;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use cabpilot_protocol::DNS_SD_SERVICE;
use cabpilot_protocol::discovery::{
    TXT_SERVER_ID_KEY, TXT_VERSION, TXT_VERSION_KEY, host_name, instance_name, is_server_id,
    server_id_from_txt,
};
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};

#[derive(Debug)]
pub enum DiscoveryError {
    /// The mDNS responder could not start (no usable network interface, or sockets refused).
    Responder(String),
    /// Nothing to announce on.
    NoAddresses,
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Responder(message) => write!(f, "network announcement failed: {message}"),
            Self::NoAddresses => write!(f, "no network address to announce"),
        }
    }
}

impl std::error::Error for DiscoveryError {}

fn responder(error: impl fmt::Display) -> DiscoveryError {
    DiscoveryError::Responder(error.to_string())
}

/// Keeps one DNS-SD announcement alive. Dropping it withdraws the announcement.
pub struct Advertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl fmt::Debug for Advertiser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Advertiser")
            .field("fullname", &self.fullname)
            .finish_non_exhaustive()
    }
}

impl Advertiser {
    /// Announce `display_name` at `addresses:port` with the server id as the only identity.
    pub fn start(
        display_name: &str,
        server_id: &str,
        addresses: &[Ipv4Addr],
        port: u16,
    ) -> Result<Self, DiscoveryError> {
        if addresses.is_empty() {
            return Err(DiscoveryError::NoAddresses);
        }
        debug_assert!(is_server_id(server_id));
        let daemon = ServiceDaemon::new().map_err(responder)?;
        // Only the interfaces the server serves on; nothing else sees the announcement.
        daemon.disable_interface(IfKind::All).map_err(responder)?;
        for address in addresses {
            daemon
                .enable_interface(IfKind::Addr(IpAddr::V4(*address)))
                .map_err(responder)?;
        }

        let properties = [
            (TXT_VERSION_KEY, TXT_VERSION),
            (TXT_SERVER_ID_KEY, server_id),
        ];
        let info = ServiceInfo::new(
            DNS_SD_SERVICE,
            &instance_name(display_name),
            &host_name(server_id),
            addresses
                .iter()
                .copied()
                .map(IpAddr::V4)
                .collect::<Vec<_>>()
                .as_slice(),
            port,
            &properties[..],
        )
        .map_err(responder)?;
        let fullname = info.get_fullname().to_owned();
        daemon.register(info).map_err(responder)?;
        Ok(Self { daemon, fullname })
    }

    /// The DNS-SD instance name this announcement uses.
    pub fn fullname(&self) -> &str {
        &self.fullname
    }
}

impl Drop for Advertiser {
    fn drop(&mut self) {
        // Withdraw the announcement (so peers drop it now, not after its TTL), then stop.
        if let Ok(status) = self.daemon.unregister(&self.fullname) {
            let _ = status.recv_timeout(Duration::from_millis(500));
        }
        if let Ok(status) = self.daemon.shutdown() {
            let _ = status.recv_timeout(Duration::from_millis(500));
        }
    }
}

/// A CabPilot server seen on the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discovered {
    /// The display name the administrator gave the PC.
    pub name: String,
    pub server_id: String,
    pub port: u16,
    pub addresses: HashSet<Ipv4Addr>,
}

/// Look for CabPilot servers for up to `wait`. For tests, diagnostics and the
/// desktop self-check; the Android app does the equivalent with its own API.
pub fn browse(wait: Duration) -> Result<Vec<Discovered>, DiscoveryError> {
    let daemon = ServiceDaemon::new().map_err(responder)?;
    let events = daemon.browse(DNS_SD_SERVICE).map_err(responder)?;
    let deadline = Instant::now() + wait;
    let mut found: Vec<Discovered> = Vec::new();
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        let Ok(event) = events.recv_timeout(remaining) else {
            break;
        };
        if let ServiceEvent::ServiceResolved(service) = event {
            let version = service.get_property_val_str(TXT_VERSION_KEY).unwrap_or("");
            let id = service
                .get_property_val_str(TXT_SERVER_ID_KEY)
                .unwrap_or("");
            let Some(id) =
                server_id_from_txt([(TXT_VERSION_KEY, version), (TXT_SERVER_ID_KEY, id)])
            else {
                continue; // not one of ours, or malformed
            };
            let entry = Discovered {
                name: mdns_sd::instance_name_unescaped(service.get_fullname()),
                server_id: id.to_owned(),
                port: service.get_port(),
                addresses: service.get_addresses_v4(),
            };
            found.retain(|other| other.server_id != entry.server_id);
            found.push(entry);
        }
    }
    let _ = daemon.shutdown();
    Ok(found)
}
