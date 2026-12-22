//! CabPilot wire contract shared by the desktop service and (via
//! language-independent fixtures in `docs/protocol/fixtures`) the Android client.
//!
//! It holds the protocol identity, the JSON message types of the LAN API and
//! the pairing link carried in the QR code. [`builder`] is apart from that: the
//! messages between the service and its map builder process on the PC.

pub mod builder;
pub mod discovery;
pub mod messages;
pub mod pairing_uri;

/// TCP port the companion listens on by default.
pub const DEFAULT_PORT: u16 = 47890;

/// LAN API major version. Bumped only for breaking changes (`/api/v1/...`).
pub const API_MAJOR: u16 = 1;

/// Schema version carried in every WebSocket message (`schemaVersion`).
pub const SCHEMA_VERSION: u32 = 1;

/// DNS-SD service type advertised by the desktop companion.
pub const DNS_SD_SERVICE: &str = "_cabpilot._tcp.local.";

/// Staleness threshold for telemetry without a heartbeat, in milliseconds.
pub const STALE_AFTER_MS: u64 = 1_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_sd_service_is_fully_qualified() {
        assert!(DNS_SD_SERVICE.starts_with("_cabpilot._tcp"));
        assert!(DNS_SD_SERVICE.ends_with('.'));
    }

    #[test]
    fn versions_start_at_one() {
        assert_eq!(API_MAJOR, 1);
        assert_eq!(SCHEMA_VERSION, 1);
    }
}
