//! The administrator's yes or no for a device that holds a valid pairing code.
//!
//! One request is open at a time, because a prompt that stacks up is a prompt
//! nobody reads: a second device that asks while one is waiting is denied. The
//! server drops the waiting future when its own timeout passes, and the guard
//! below then clears the prompt, so a stale prompt cannot be answered later.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use companion_server::pairing::{ApprovalRequest, Approver, BoxFuture};
use tokio::sync::oneshot;

use crate::status::ApprovalPrompt;

struct Pending {
    id: u64,
    request: ApprovalRequest,
    reply: oneshot::Sender<bool>,
    expires_at: Instant,
}

/// Shared between the server (which asks) and the service (which exposes the prompt).
pub(crate) struct ApprovalSlot {
    pending: Mutex<Option<Pending>>,
    /// When the administrator last allowed a device. The server stores the new
    /// device only after this, so for a moment nothing is waiting and the device
    /// is not in the list yet.
    last_allowed: Mutex<Option<Instant>>,
    next_id: AtomicU64,
    wait: Duration,
}

/// How long after an "allow" the device may still be on its way into the list.
const STORE_GRACE: Duration = Duration::from_secs(5);

impl ApprovalSlot {
    pub(crate) fn new(wait: Duration) -> Arc<Self> {
        Arc::new(Self {
            pending: Mutex::new(None),
            last_allowed: Mutex::new(None),
            next_id: AtomicU64::new(1),
            wait,
        })
    }

    /// True while an allowed device is probably still being stored.
    pub(crate) fn storing_allowed_device(&self) -> bool {
        self.last_allowed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some_and(|at| at.elapsed() < STORE_GRACE)
    }

    fn lock(&self) -> MutexGuard<'_, Option<Pending>> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The prompt to show, if a request is waiting.
    pub(crate) fn prompt(&self) -> Option<ApprovalPrompt> {
        self.lock().as_ref().map(|pending| ApprovalPrompt {
            id: pending.id,
            device_name: pending.request.device_name.clone(),
            peer: pending.request.peer,
            expires_at: pending.expires_at,
        })
    }

    /// Answer request `id`. False if it is gone (timed out, or a newer one replaced it).
    pub(crate) fn answer(&self, id: u64, allow: bool) -> bool {
        let mut slot = self.lock();
        if slot.as_ref().is_some_and(|pending| pending.id == id) {
            let pending = slot.take().expect("checked above");
            if allow {
                *self
                    .last_allowed
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
            }
            // The receiver may already be gone (timeout); then nobody is waiting and that is fine.
            let _ = pending.reply.send(allow);
            true
        } else {
            false
        }
    }
}

/// Clears the prompt when the waiting future ends for any reason.
struct ClearOnDrop {
    slot: Arc<ApprovalSlot>,
    id: u64,
}

impl Drop for ClearOnDrop {
    fn drop(&mut self) {
        let mut slot = self.slot.lock();
        if slot.as_ref().is_some_and(|pending| pending.id == self.id) {
            *slot = None;
        }
    }
}

/// The [`Approver`] the server calls.
pub(crate) struct ServiceApprover {
    slot: Arc<ApprovalSlot>,
}

impl ServiceApprover {
    pub(crate) fn new(slot: Arc<ApprovalSlot>) -> Self {
        Self { slot }
    }
}

impl Approver for ServiceApprover {
    fn approve(&self, request: ApprovalRequest) -> BoxFuture<bool> {
        let slot = Arc::clone(&self.slot);
        Box::pin(async move {
            let (reply, answer) = oneshot::channel();
            let id = {
                let mut pending = slot.lock();
                if pending.is_some() {
                    return false; // one prompt at a time
                }
                let id = slot.next_id.fetch_add(1, Ordering::Relaxed);
                *pending = Some(Pending {
                    id,
                    request,
                    reply,
                    expires_at: Instant::now() + slot.wait,
                });
                id
            };
            let _clear = ClearOnDrop {
                slot: Arc::clone(&slot),
                id,
            };
            tokio::time::timeout(slot.wait, answer)
                .await
                .map(|answer| answer.unwrap_or(false))
                .unwrap_or(false)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;

    fn request(name: &str) -> ApprovalRequest {
        ApprovalRequest {
            device_name: name.to_owned(),
            peer: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)),
        }
    }

    async fn wait_for_prompt(slot: &ApprovalSlot) -> ApprovalPrompt {
        for _ in 0..200 {
            if let Some(prompt) = slot.prompt() {
                return prompt;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("no prompt appeared");
    }

    #[tokio::test]
    async fn allow_and_deny_reach_the_waiting_request() {
        for allow in [true, false] {
            let slot = ApprovalSlot::new(Duration::from_secs(5));
            let approver = ServiceApprover::new(Arc::clone(&slot));
            let waiting = tokio::spawn(approver.approve(request("Tablet")));
            let prompt = wait_for_prompt(&slot).await;
            assert_eq!(prompt.device_name, "Tablet");
            assert!(slot.answer(prompt.id, allow));
            assert_eq!(waiting.await.unwrap(), allow);
            assert!(slot.prompt().is_none());
        }
    }

    #[tokio::test]
    async fn an_allow_is_remembered_while_the_device_is_stored_but_a_deny_is_not() {
        for allow in [true, false] {
            let slot = ApprovalSlot::new(Duration::from_secs(5));
            let approver = ServiceApprover::new(Arc::clone(&slot));
            assert!(!slot.storing_allowed_device());
            let waiting = tokio::spawn(approver.approve(request("Tablet")));
            let prompt = wait_for_prompt(&slot).await;
            assert!(slot.answer(prompt.id, allow));
            // The prompt is gone at once; the device is not stored yet.
            assert!(slot.prompt().is_none());
            assert_eq!(slot.storing_allowed_device(), allow);
            let _ = waiting.await;
        }
    }

    #[tokio::test]
    async fn a_second_request_is_denied_while_one_waits() {
        let slot = ApprovalSlot::new(Duration::from_secs(5));
        let approver = ServiceApprover::new(Arc::clone(&slot));
        let first = tokio::spawn(approver.approve(request("First")));
        let prompt = wait_for_prompt(&slot).await;
        assert!(!approver.approve(request("Second")).await);
        // The first is untouched.
        assert_eq!(slot.prompt().unwrap().device_name, "First");
        assert!(slot.answer(prompt.id, true));
        assert!(first.await.unwrap());
    }

    #[tokio::test]
    async fn no_answer_means_denied_and_the_prompt_goes_away() {
        let slot = ApprovalSlot::new(Duration::from_millis(60));
        let approver = ServiceApprover::new(Arc::clone(&slot));
        assert!(!approver.approve(request("Slow")).await);
        assert!(slot.prompt().is_none());
    }

    #[tokio::test]
    async fn a_dropped_request_clears_its_prompt() {
        let slot = ApprovalSlot::new(Duration::from_secs(5));
        let approver = ServiceApprover::new(Arc::clone(&slot));
        let waiting = tokio::spawn(approver.approve(request("Gone")));
        let prompt = wait_for_prompt(&slot).await;
        waiting.abort(); // the server's own timeout does this
        let _ = waiting.await;
        assert!(slot.prompt().is_none());
        assert!(
            !slot.answer(prompt.id, true),
            "a late answer must not apply"
        );
    }

    #[tokio::test]
    async fn an_answer_for_an_older_request_does_not_apply_to_the_next() {
        let slot = ApprovalSlot::new(Duration::from_millis(60));
        let approver = ServiceApprover::new(Arc::clone(&slot));
        let old_id = {
            let waiting = tokio::spawn(approver.approve(request("Old")));
            let id = wait_for_prompt(&slot).await.id;
            assert!(!waiting.await.unwrap()); // timed out
            id
        };
        let slot2 = Arc::clone(&slot);
        let next = tokio::spawn(ServiceApprover::new(slot2).approve(request("New")));
        let prompt = wait_for_prompt(&slot).await;
        assert_ne!(prompt.id, old_id);
        assert!(!slot.answer(old_id, true));
        assert_eq!(slot.prompt().unwrap().device_name, "New");
        next.abort();
    }
}
