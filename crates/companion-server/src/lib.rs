//! The CabPilot LAN API: a pinned-TLS HTTPS and WebSocket server that lets
//! paired Android devices read live telemetry.
//!
//! * [`identity`]: the long-lived server key, certificate and pin.
//! * [`limit`]: how often one address may ask without a credential.
//! * [`devices`]: paired devices and their revocable credentials.
//! * [`discovery`]: announcing the server with mDNS so clients can find it again.
//! * [`maps`]: the map packages a device may download.
//! * [`navigation`]: the CabPilot route to the player's job or to a point a device chose, and the stops on the way.
//! * [`pairing`]: single-use, expiring pairing secrets and administrator approval.
//! * [`telemetry`]: turning shared-memory frames into wire snapshots.
//! * [`api`] and [`tls`]: the HTTP routes and the listener that serves them.

pub mod api;
pub mod devices;
pub mod discovery;
pub mod identity;
pub mod limit;
pub mod maps;
pub mod navigation;
pub mod pairing;
pub mod protect;
pub mod telemetry;
pub mod tls;

mod util;

use cabpilot_protocol::pairing_uri::{PairingUri, PairingUriError};

use crate::identity::Identity;
use crate::pairing::PairingOffer;

/// The link to put in the QR code: where to connect, which key to pin, and the one-use secret.
///
/// The result contains the secret. Show it, do not log it.
pub fn pairing_uri(
    identity: &Identity,
    host: &str,
    port: u16,
    offer: &PairingOffer,
) -> Result<String, PairingUriError> {
    PairingUri {
        server_id: identity.server_id().to_owned(),
        host: host.to_owned(),
        port,
        fingerprint: identity.fingerprint_text(),
        secret: offer.secret.clone(),
    }
    .to_uri()
}
