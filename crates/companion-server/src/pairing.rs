//! Pairing: a one-use, expiring secret plus the administrator's approval.
//!
//! The administrator opens a pairing offer in the desktop app (which shows the
//! QR code). A device redeems the secret over TLS it has already pinned. The
//! secret is consumed by the first correct attempt, expires after two minutes,
//! and the offer is withdrawn after a few wrong attempts. Redeeming still does
//! not grant access: the administrator must approve the named device.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use subtle::ConstantTimeEq as _;
use tokio::sync::{mpsc, oneshot};

use crate::util::{base64url, random, sha256};

pub const OFFER_LIFETIME: Duration = Duration::from_secs(120);
pub const MAX_WRONG_ATTEMPTS: u8 = 5;

/// A pairing secret ready to be shown as a QR code.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingOffer {
    /// base64url, 256 random bits.
    pub secret: String,
    pub expires_in: Duration,
}

impl fmt::Debug for PairingOffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingOffer")
            .field("secret", &"<redacted>")
            .field("expires_in", &self.expires_in)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedeemError {
    /// No offer is open, it expired, was already used, or was withdrawn after wrong attempts.
    Unavailable,
    /// The secret did not match.
    Rejected,
}

struct Offer {
    verifier: [u8; 32],
    expires: Instant,
    wrong_attempts: u8,
}

pub struct PairingManager {
    lifetime: Duration,
    offer: Mutex<Option<Offer>>,
}

impl fmt::Debug for PairingManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingManager").finish_non_exhaustive()
    }
}

impl Default for PairingManager {
    fn default() -> Self {
        Self::new(OFFER_LIFETIME)
    }
}

impl PairingManager {
    pub fn new(lifetime: Duration) -> Self {
        Self {
            lifetime,
            offer: Mutex::new(None),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Offer>> {
        self.offer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Open a new offer, replacing any earlier one. Call only after the
    /// administrator asked to pair a device.
    pub fn create_offer(&self) -> PairingOffer {
        self.create_offer_at(Instant::now())
    }

    fn create_offer_at(&self, now: Instant) -> PairingOffer {
        let secret = base64url(&random::<32>());
        *self.lock() = Some(Offer {
            verifier: sha256(secret.as_bytes()),
            expires: now + self.lifetime,
            wrong_attempts: 0,
        });
        PairingOffer {
            secret,
            expires_in: self.lifetime,
        }
    }

    /// Withdraw the open offer, for example when the administrator closes the QR dialog.
    pub fn cancel(&self) {
        *self.lock() = None;
    }

    pub fn has_open_offer(&self) -> bool {
        self.lock()
            .as_ref()
            .is_some_and(|offer| offer.expires > Instant::now())
    }

    /// Check a presented secret. A correct secret is consumed.
    pub fn redeem(&self, presented: &str) -> Result<(), RedeemError> {
        self.redeem_at(presented, Instant::now())
    }

    fn redeem_at(&self, presented: &str, now: Instant) -> Result<(), RedeemError> {
        let mut slot = self.lock();
        let Some(offer) = slot.as_mut() else {
            return Err(RedeemError::Unavailable);
        };
        if now >= offer.expires {
            *slot = None;
            return Err(RedeemError::Unavailable);
        }
        let matches: bool = sha256(presented.as_bytes()).ct_eq(&offer.verifier).into();
        if matches {
            *slot = None;
            return Ok(());
        }
        offer.wrong_attempts += 1;
        if offer.wrong_attempts >= MAX_WRONG_ATTEMPTS {
            *slot = None;
        }
        Err(RedeemError::Rejected)
    }
}

/// What the administrator is asked to approve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub device_name: String,
    /// Address the request came from, to help recognize the device.
    pub peer: std::net::IpAddr,
}

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Decides whether a device that holds a valid pairing secret may pair.
pub trait Approver: Send + Sync + 'static {
    fn approve(&self, request: ApprovalRequest) -> BoxFuture<bool>;
}

/// Approves every request. Tests only.
#[derive(Clone, Copy, Debug, Default)]
pub struct AutoApprove;

impl Approver for AutoApprove {
    fn approve(&self, _request: ApprovalRequest) -> BoxFuture<bool> {
        Box::pin(async { true })
    }
}

/// Denies every request.
#[derive(Clone, Copy, Debug, Default)]
pub struct AutoDeny;

impl Approver for AutoDeny {
    fn approve(&self, _request: ApprovalRequest) -> BoxFuture<bool> {
        Box::pin(async { false })
    }
}

/// Forwards requests to the desktop UI, which answers through the `reply` channel.
#[derive(Clone, Debug)]
pub struct ChannelApprover {
    requests: mpsc::Sender<PendingApproval>,
}

#[derive(Debug)]
pub struct PendingApproval {
    pub request: ApprovalRequest,
    pub reply: oneshot::Sender<bool>,
}

impl ChannelApprover {
    pub fn new(capacity: usize) -> (Self, mpsc::Receiver<PendingApproval>) {
        let (requests, receiver) = mpsc::channel(capacity);
        (Self { requests }, receiver)
    }
}

impl Approver for ChannelApprover {
    fn approve(&self, request: ApprovalRequest) -> BoxFuture<bool> {
        let requests = self.requests.clone();
        Box::pin(async move {
            let (reply, answer) = oneshot::channel();
            if requests
                .send(PendingApproval { request, reply })
                .await
                .is_err()
            {
                return false;
            }
            answer.await.unwrap_or(false)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIFETIME: Duration = Duration::from_secs(120);

    #[test]
    fn a_correct_secret_works_exactly_once() {
        let manager = PairingManager::new(LIFETIME);
        let offer = manager.create_offer();
        assert_eq!(manager.redeem(&offer.secret), Ok(()));
        assert_eq!(manager.redeem(&offer.secret), Err(RedeemError::Unavailable));
    }

    #[test]
    fn nothing_can_be_redeemed_without_an_offer() {
        let manager = PairingManager::new(LIFETIME);
        assert_eq!(manager.redeem("anything"), Err(RedeemError::Unavailable));
        assert!(!manager.has_open_offer());
    }

    #[test]
    fn the_secret_expires() {
        let manager = PairingManager::new(LIFETIME);
        let start = Instant::now();
        let offer = manager.create_offer_at(start);
        assert_eq!(
            manager.redeem_at(&offer.secret, start + LIFETIME - Duration::from_secs(1)),
            Ok(())
        );
        let offer = manager.create_offer_at(start);
        assert_eq!(
            manager.redeem_at(&offer.secret, start + LIFETIME),
            Err(RedeemError::Unavailable)
        );
    }

    #[test]
    fn wrong_guesses_withdraw_the_offer_even_if_the_next_guess_is_right() {
        let manager = PairingManager::new(LIFETIME);
        let offer = manager.create_offer();
        for _ in 0..MAX_WRONG_ATTEMPTS {
            assert_eq!(manager.redeem("wrong"), Err(RedeemError::Rejected));
        }
        assert_eq!(manager.redeem(&offer.secret), Err(RedeemError::Unavailable));
    }

    #[test]
    fn a_few_typos_do_not_burn_the_offer() {
        let manager = PairingManager::new(LIFETIME);
        let offer = manager.create_offer();
        for _ in 0..MAX_WRONG_ATTEMPTS - 1 {
            assert_eq!(manager.redeem("wrong"), Err(RedeemError::Rejected));
        }
        assert_eq!(manager.redeem(&offer.secret), Ok(()));
    }

    #[test]
    fn a_new_offer_invalidates_the_old_secret() {
        let manager = PairingManager::new(LIFETIME);
        let old = manager.create_offer();
        let new = manager.create_offer();
        assert_ne!(old.secret, new.secret);
        assert_eq!(manager.redeem(&old.secret), Err(RedeemError::Rejected));
        assert_eq!(manager.redeem(&new.secret), Ok(()));
    }

    #[test]
    fn cancel_withdraws_the_offer() {
        let manager = PairingManager::new(LIFETIME);
        let offer = manager.create_offer();
        manager.cancel();
        assert_eq!(manager.redeem(&offer.secret), Err(RedeemError::Unavailable));
    }

    #[test]
    fn secrets_are_long_and_do_not_repeat() {
        let manager = PairingManager::new(LIFETIME);
        let secrets: std::collections::HashSet<_> =
            (0..20).map(|_| manager.create_offer().secret).collect();
        assert_eq!(secrets.len(), 20);
        assert!(secrets.iter().all(|s| s.len() == 43));
        let offer = manager.create_offer();
        let printed = format!("{offer:?}");
        assert!(printed.contains("<redacted>"));
        assert!(!printed.contains(&offer.secret));
    }

    #[tokio::test]
    async fn channel_approver_asks_the_ui_and_returns_its_answer() {
        let (approver, mut ui) = ChannelApprover::new(1);
        let request = ApprovalRequest {
            device_name: "Tablet".into(),
            peer: "192.168.1.9".parse().unwrap(),
        };
        let asked = tokio::spawn(async move { approver.approve(request).await });
        let pending = ui.recv().await.unwrap();
        assert_eq!(pending.request.device_name, "Tablet");
        pending.reply.send(true).unwrap();
        assert!(asked.await.unwrap());
    }

    #[tokio::test]
    async fn channel_approver_denies_when_the_ui_is_gone_or_ignores_the_request() {
        let (approver, ui) = ChannelApprover::new(1);
        drop(ui);
        let request = ApprovalRequest {
            device_name: "T".into(),
            peer: "10.0.0.2".parse().unwrap(),
        };
        assert!(!approver.approve(request.clone()).await);

        let (approver, mut ui) = ChannelApprover::new(1);
        let asked = tokio::spawn(async move { approver.approve(request).await });
        drop(ui.recv().await); // the dialog was closed without an answer
        assert!(!asked.await.unwrap());
    }
}
