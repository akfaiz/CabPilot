//! How often one address may do something that needs no credential.
//!
//! A fixed window per address, in memory only. It slows a peer on the network
//! that keeps asking; it is not what protects the pairing secret, which is too
//! long to guess, nor the credentials.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Duration;

use tokio::time::Instant;

/// Addresses remembered at once. A home network has far fewer; when this many
/// are inside their window, a new one is refused.
const MAX_PEERS: usize = 1024;

#[derive(Debug)]
pub struct PeerLimit {
    max: u32,
    window: Duration,
    /// Per address: when its window began and how often it was admitted in it.
    seen: Mutex<HashMap<IpAddr, (Instant, u32)>>,
}

impl PeerLimit {
    /// At most `max` per address in each `window`.
    pub fn new(max: u32, window: Duration) -> Self {
        Self {
            max,
            window,
            seen: Mutex::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, (Instant, u32)>> {
        self.seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Count one more for `peer`, or say no.
    pub fn admit(&self, peer: IpAddr) -> bool {
        let now = Instant::now();
        let mut seen = self.lock();
        if seen.len() >= MAX_PEERS && !seen.contains_key(&peer) {
            seen.retain(|_, (began, _)| now.duration_since(*began) < self.window);
            if seen.len() >= MAX_PEERS {
                return false;
            }
        }
        let (began, count) = seen.entry(peer).or_insert((now, 0));
        if now.duration_since(*began) >= self.window {
            (*began, *count) = (now, 0);
        }
        if *count >= self.max {
            return false;
        }
        *count += 1;
        true
    }

    /// Take back one that [`admit`](Self::admit) counted and that turned out not
    /// to matter.
    pub fn forgive(&self, peer: IpAddr) {
        if let Some((_, count)) = self.lock().get_mut(&peer) {
            *count = count.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(n: u32) -> IpAddr {
        IpAddr::V4(std::net::Ipv4Addr::from(0x0a00_0000 + n))
    }

    #[tokio::test(start_paused = true)]
    async fn each_address_has_its_own_window() {
        let limit = PeerLimit::new(2, Duration::from_secs(60));
        assert!(limit.admit(address(1)));
        assert!(limit.admit(address(1)));
        assert!(!limit.admit(address(1)));
        assert!(limit.admit(address(2)), "another address is not held back");

        tokio::time::advance(Duration::from_secs(59)).await;
        assert!(!limit.admit(address(1)));
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(limit.admit(address(1)), "a new window");
    }

    #[tokio::test(start_paused = true)]
    async fn what_is_forgiven_does_not_count() {
        let limit = PeerLimit::new(1, Duration::from_secs(60));
        for _ in 0..5 {
            assert!(limit.admit(address(1)));
            limit.forgive(address(1));
        }
        assert!(limit.admit(address(1)));
        assert!(!limit.admit(address(1)));
    }

    #[tokio::test(start_paused = true)]
    async fn the_table_of_addresses_is_bounded() {
        let limit = PeerLimit::new(1, Duration::from_secs(60));
        for n in 0..MAX_PEERS as u32 {
            assert!(limit.admit(address(n)));
        }
        assert!(!limit.admit(address(MAX_PEERS as u32)), "no room");
        tokio::time::advance(Duration::from_secs(60)).await;
        assert!(limit.admit(address(MAX_PEERS as u32)), "old ones make room");
    }
}
