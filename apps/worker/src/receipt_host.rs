//! Receipt ownership that survives replacement of a delivery process.

use std::{io, sync::Mutex, time::Duration};

use azami_client::{ClientError, RecordDeliveryReceiptRequest};
use azami_plugin::WorkerHost;
use tokio::time::Instant;

use crate::{
    connection::{PendingHookReceipt, ReceiptSubmission, classify_receipt_submission},
    hook_receipts::{
        Listener, LocalHookReport, MAX_PENDING_RECEIPTS, ReceiptStore, acknowledge_intake,
        log_intake_failure, receipt_delivery_id, same_receipt_evidence, validate_intake,
    },
    native_input::HookReceiptValidationError,
};

/// Credentials and identity supplied by the authenticated child control channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptChild {
    pub origin: String,
    pub node: String,
    pub instance: String,
    pub generation: String,
}

/// An opaque claim tied to the host's active child and one submission attempt.
#[derive(Clone)]
pub struct ReceiptClaim {
    child: ReceiptChild,
    attempt: u64,
    request: RecordDeliveryReceiptRequest,
}

impl ReceiptClaim {
    /// Submit this exact payload with its existing command ID on every retry.
    pub fn attempt(&self) -> u64 {
        self.attempt
    }

    pub fn request(&self) -> &RecordDeliveryReceiptRequest {
        &self.request
    }
}

#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ReceiptSettlement {
    Accepted,
    Rejected,
    Retained,
}

impl ReceiptSettlement {
    /// Classify the RPC response in the authenticated delivery child.
    pub fn from_submission(result: Result<(), ClientError>) -> Self {
        match classify_receipt_submission(result) {
            Ok(ReceiptSubmission::Accepted) => Self::Accepted,
            Ok(ReceiptSubmission::Rejected(error)) => {
                crate::diagnostics::emit(
                    crate::diagnostics::Priority::Routine,
                    format_args!("Hook receipt rejected: {error}"),
                );
                Self::Rejected
            }
            Ok(ReceiptSubmission::Retry) | Err(_) => Self::Retained,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ReceiptHostError {
    #[error("receipt belongs to a different or inactive delivery child")]
    StaleChild,
    #[error("receipt submission claim is no longer current")]
    StaleClaim,
    #[error("receipt submission attempt counter is exhausted")]
    AttemptsExhausted,
    #[error("receipt store has reached its pending record limit")]
    Full,
    #[error("receipt store is unavailable")]
    Store(#[source] io::Error),
    #[error("receipt listener is unavailable")]
    Listener(#[source] io::Error),
    #[error("receipt provider verification failed")]
    Validation(#[from] HookReceiptValidationError),
}

struct Queue {
    store: ReceiptStore,
    pending: Vec<PendingHookReceipt>,
    child: Option<ReceiptChild>,
    child_pid: Option<u32>,
    next_attempt: u64,
    claim: Option<ReceiptClaim>,
}

impl Queue {
    fn at_capacity(&self, require_input_admission: bool) -> bool {
        self.pending
            .iter()
            .filter(|item| item.request.require_input_admission == require_input_admission)
            .count()
            >= MAX_PENDING_RECEIPTS
    }
}

/// Owns the validated durable intake independently of the forwarding child.
///
/// The service host keeps this object and the existing listener alive across
/// child exits. Queue operations run on the owner's storage thread.
pub struct ReceiptHost {
    queue: Mutex<Queue>,
}

impl ReceiptHost {
    /// Check that the selected Node still has a writable queue before handoff.
    ///
    /// # Errors
    /// The ordinary queue is full, there is no selected Node, or its
    /// directory is unwritable.
    pub fn check_intake(&self) -> Result<(), ReceiptHostError> {
        let queue = self.queue.lock().expect("receipt host queue");
        if queue.at_capacity(false) {
            return Err(ReceiptHostError::Full);
        }
        queue
            .store
            .check_writable()
            .map_err(ReceiptHostError::Store)
    }

    /// Open an already enrolled store. Receipt intake needs its durable Node
    /// association even when no delivery child is connected.
    ///
    /// # Errors
    /// Returns an error if the pending evidence cannot be loaded.
    pub fn new(store: ReceiptStore) -> Result<Self, ReceiptHostError> {
        let pending = load_pending(&store)?;
        Ok(Self {
            queue: Mutex::new(Queue {
                store,
                pending,
                child: None,
                child_pid: None,
                next_attempt: 0,
                claim: None,
            }),
        })
    }

    /// The selected Node remains known after its delivery child detaches.
    pub fn selected_node(&self) -> Option<String> {
        let queue = self.queue.lock().expect("receipt host queue");
        queue.store.scope().1.map(str::to_owned)
    }

    /// Set the forwarding identity after the local control boundary verifies it.
    ///
    /// # Errors
    /// Rejects a different origin or a conflicting active child.
    pub fn attach(&self, child: ReceiptChild) -> Result<(), ReceiptHostError> {
        self.attach_with_pid(child, None)
    }

    /// Associate owned receipt intake with the verified active delivery child.
    pub fn attach_with_pid(
        &self,
        child: ReceiptChild,
        pid: Option<u32>,
    ) -> Result<(), ReceiptHostError> {
        let mut queue = self.queue.lock().expect("receipt host queue");
        let (origin, node) = queue.store.scope();
        if child.origin != origin
            || child.node.is_empty()
            || child.instance.is_empty()
            || child.generation.is_empty()
        {
            return Err(ReceiptHostError::StaleChild);
        }
        if queue.child.as_ref().is_some_and(|active| active != &child) {
            return Err(ReceiptHostError::StaleChild);
        }
        if node != Some(child.node.as_str()) {
            let pending = queue
                .store
                .load_and_select_node(&child.node)
                .map_err(ReceiptHostError::Store)?;
            queue.pending = pending.into_iter().map(PendingHookReceipt::new).collect();
        }
        queue.child = Some(child);
        queue.child_pid = pid;
        Ok(())
    }

    /// Invalidate outstanding claims without discarding persisted evidence.
    pub fn detach(&self, child: &ReceiptChild) {
        let mut queue = self.queue.lock().expect("receipt host queue");
        if queue.child.as_ref() == Some(child) {
            queue.child = None;
            queue.child_pid = None;
            queue.claim = None;
        }
    }

    /// Receive a legacy hook report, verify its native session and save it
    /// before returning the legacy durable acknowledgement.
    ///
    /// # Errors
    /// An invalid observation, full store or storage error leaves the peer
    /// unacknowledged. A lost acknowledgement leaves the saved record intact.
    pub async fn receive(
        &self,
        listener: &Listener,
        provider: Option<&dyn WorkerHost>,
        budget: Duration,
    ) -> Result<(), ReceiptHostError> {
        self.receive_with_use(listener, provider, budget, |_, _, _| {})
            .await
    }

    /// Dispatch prompt use separately from durable Receipt storage.
    pub async fn receive_with_use(
        &self,
        listener: &Listener,
        provider: Option<&dyn WorkerHost>,
        budget: Duration,
        mut use_hook: impl FnMut(LocalHookReport, tokio::net::UnixStream, ReceiptChild),
    ) -> Result<(), ReceiptHostError> {
        let (request, mut peer) = loop {
            let (report, peer) = listener
                .receive_hook(budget)
                .await
                .map_err(ReceiptHostError::Listener)?;
            match report {
                LocalHookReport::Receipt(request) => break (*request, peer),
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                LocalHookReport::SharedReceipt(request, target) => {
                    let mut peer = peer;
                    let (child, pid) = {
                        let queue = self.queue.lock().expect("receipt host queue");
                        (queue.child.clone(), queue.child_pid)
                    };
                    crate::hook_receipts::validate_shared_intake(
                        &request, &target, budget, &mut peer, pid,
                    )
                    .await?;
                    {
                        let mut queue = self.queue.lock().expect("receipt host queue");
                        if queue.child != child || queue.child_pid != pid {
                            return Err(ReceiptHostError::StaleChild);
                        }
                        Self::persist(&mut queue, *request)?;
                    }
                    acknowledge_intake(&mut peer).await;
                    return Ok(());
                }
                LocalHookReport::OwnedReceipt(request) => {
                    let mut peer = peer;
                    let pid = listener.receipt_peer_pid(&peer);
                    self.save_owned(*request, pid)?;
                    acknowledge_intake(&mut peer).await;
                    return Ok(());
                }
                report => {
                    let child = self.queue.lock().expect("receipt host queue").child.clone();
                    if let Some(child) = child {
                        use_hook(report, peer, child);
                    }
                }
            }
        };
        let (saved, node) = {
            let queue = self.queue.lock().expect("receipt host queue");
            let saved = queue
                .pending
                .iter()
                .any(|item| same_receipt_evidence(&item.request, &request));
            (saved, queue.store.scope().1.map(str::to_owned))
        };
        if saved {
            acknowledge_intake(&mut peer).await;
            return Ok(());
        }
        let request = validate_intake(provider, request, budget, &peer).await?;
        let delivery_id = receipt_delivery_id(&request).map(str::to_owned);
        self.save(request, node.as_deref()).inspect_err(|error| {
            let (reason, kind) = match error {
                ReceiptHostError::Full => ("queue_full", None),
                ReceiptHostError::Store(error) => ("store_unavailable", Some(error.kind())),
                ReceiptHostError::StaleChild => ("node_changed", None),
                _ => ("store_unavailable", None),
            };
            log_intake_failure("persist", reason, delivery_id.as_deref(), kind);
        })?;
        acknowledge_intake(&mut peer).await;
        Ok(())
    }

    fn save(
        &self,
        request: RecordDeliveryReceiptRequest,
        node: Option<&str>,
    ) -> Result<(), ReceiptHostError> {
        let mut queue = self.queue.lock().expect("receipt host queue");
        if node != queue.store.scope().1 {
            return Err(ReceiptHostError::StaleChild);
        }
        Self::persist(&mut queue, request)
    }

    fn save_owned(
        &self,
        request: RecordDeliveryReceiptRequest,
        pid: Option<u32>,
    ) -> Result<(), ReceiptHostError> {
        let mut queue = self.queue.lock().expect("receipt host queue");
        if pid.is_none() || queue.child_pid != pid {
            return Err(ReceiptHostError::StaleChild);
        }
        let generation = request
            .owned_evidence
            .as_option()
            .map(|proof| proof.admission_generation.as_str());
        if generation != queue.child.as_ref().map(|child| child.generation.as_str()) {
            return Err(ReceiptHostError::StaleChild);
        }
        Self::persist(&mut queue, request)
    }

    fn persist(
        queue: &mut Queue,
        request: RecordDeliveryReceiptRequest,
    ) -> Result<(), ReceiptHostError> {
        let duplicate = queue.pending.iter().any(|item| item.request == request);
        if !duplicate && queue.at_capacity(request.require_input_admission) {
            return Err(ReceiptHostError::Full);
        }
        queue
            .store
            .save(&request)
            .map_err(ReceiptHostError::Store)?;
        if !duplicate {
            queue.pending.push(PendingHookReceipt::new(request));
        }
        Ok(())
    }

    /// Claim one pending receipt. The child may have at most one outstanding claim.
    ///
    /// # Errors
    /// Fails for an inactive child or exhausted attempt counter.
    pub fn claim(&self, child: &ReceiptChild) -> Result<Option<ReceiptClaim>, ReceiptHostError> {
        self.claim_supported(child, true)
    }

    /// Claim a pending receipt while optionally parking owned evidence.
    ///
    /// # Errors
    /// Fails for an inactive child or exhausted attempt counter.
    pub fn claim_supported(
        &self,
        child: &ReceiptChild,
        owned_receipts: bool,
    ) -> Result<Option<ReceiptClaim>, ReceiptHostError> {
        let mut queue = self.queue.lock().expect("receipt host queue");
        if queue.child.as_ref() != Some(child) {
            return Err(ReceiptHostError::StaleChild);
        }
        if queue.claim.is_some() {
            return Ok(None);
        }
        let now = Instant::now();
        let Some(request) = queue
            .pending
            .iter()
            .find(|item| {
                item.retry_at <= now
                    && (owned_receipts || item.request.owned_evidence.as_option().is_none())
            })
            .map(|item| item.request.clone())
        else {
            return Ok(None);
        };
        queue.next_attempt = queue
            .next_attempt
            .checked_add(1)
            .ok_or(ReceiptHostError::AttemptsExhausted)?;
        let claim = ReceiptClaim {
            child: child.clone(),
            attempt: queue.next_attempt,
            request,
        };
        queue.claim = Some(claim.clone());
        Ok(Some(claim))
    }

    /// Settle only the active claim and only from the typed RPC result.
    ///
    /// # Errors
    /// Stale confirmations and storage errors leave pending evidence intact.
    pub fn confirm(
        &self,
        claim: &ReceiptClaim,
        result: Result<(), ClientError>,
    ) -> Result<ReceiptSettlement, ReceiptHostError> {
        self.confirm_classified(claim, ReceiptSettlement::from_submission(result))
    }

    /// Accept only a result tied to this authenticated child's in-flight claim.
    pub fn confirm_classified(
        &self,
        claim: &ReceiptClaim,
        settlement: ReceiptSettlement,
    ) -> Result<ReceiptSettlement, ReceiptHostError> {
        let mut queue = self.queue.lock().expect("receipt host queue");
        if queue.child.as_ref() != Some(&claim.child)
            || !queue.claim.as_ref().is_some_and(|active| {
                active.attempt == claim.attempt && active.request == claim.request
            })
        {
            return Err(ReceiptHostError::StaleClaim);
        }
        if settlement != ReceiptSettlement::Retained {
            queue
                .store
                .settle(&claim.request, settlement == ReceiptSettlement::Rejected)
                .map_err(ReceiptHostError::Store)?;
            queue
                .pending
                .retain(|item| !same_receipt_evidence(&item.request, &claim.request));
        } else {
            let index = queue
                .pending
                .iter()
                .position(|item| item.request == claim.request)
                .ok_or(ReceiptHostError::StaleClaim)?;
            let mut item = queue.pending.remove(index);
            item.defer(Instant::now());
            queue.pending.push(item);
        }
        queue.claim = None;
        Ok(settlement)
    }
}

fn load_pending(store: &ReceiptStore) -> Result<Vec<PendingHookReceipt>, ReceiptHostError> {
    Ok(store
        .load()
        .map_err(ReceiptHostError::Store)?
        .into_iter()
        .map(PendingHookReceipt::new)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook_receipts::ReceiptPayload;

    #[test]
    fn verified_new_node_opens_its_own_receipt_queue_after_restart() {
        let root = tempfile::tempdir().unwrap();
        let old = ReceiptChild {
            origin: "https://example.test:8443".into(),
            node: "old-node".into(),
            instance: "old-child".into(),
            generation: "old-generation".into(),
        };
        let new = ReceiptChild {
            node: "new-node".into(),
            instance: "new-child".into(),
            generation: "new-generation".into(),
            ..old.clone()
        };
        let open =
            || ReceiptHost::new(ReceiptStore::open(root.path(), &old.origin).unwrap()).unwrap();
        let host = open();
        host.attach_with_pid(old.clone(), Some(101)).unwrap();
        let receipt = serde_json::from_value::<ReceiptPayload>(serde_json::json!({
            "command_id": "hook-turn-started:old-delivery",
            "delivery_id": "old-delivery",
            "native_session": "old-session",
            "token_digest": vec![1; 32],
        }))
        .unwrap()
        .into_request();
        host.save(receipt.clone(), Some(&old.node)).unwrap();
        assert!(matches!(
            host.attach_with_pid(new.clone(), Some(102)),
            Err(ReceiptHostError::StaleChild)
        ));
        drop(host);

        let host = open();
        host.attach_with_pid(new.clone(), Some(102)).unwrap();
        host.check_intake().unwrap();
        assert!(matches!(
            host.save(receipt.clone(), Some(&old.node)),
            Err(ReceiptHostError::StaleChild)
        ));
        assert!(host.claim(&new).unwrap().is_none());
        assert!(matches!(
            host.claim(&old),
            Err(ReceiptHostError::StaleChild)
        ));
        host.detach(&new);
        host.attach_with_pid(old.clone(), Some(103)).unwrap();
        assert_eq!(host.claim(&old).unwrap().unwrap().request(), &receipt);
    }

    #[tokio::test(start_paused = true)]
    async fn retained_receipt_backs_off_without_blocking_later_receipts() {
        let root = tempfile::tempdir().unwrap();
        let child = ReceiptChild {
            origin: "http://127.0.0.1:1234".into(),
            node: "test-node".into(),
            instance: "test-child".into(),
            generation: "test-generation".into(),
        };
        let host =
            ReceiptHost::new(ReceiptStore::open(root.path(), &child.origin).unwrap()).unwrap();
        host.attach(child.clone()).unwrap();
        let request = |delivery: &str| {
            serde_json::from_value::<ReceiptPayload>(serde_json::json!({
                "command_id": format!("hook-turn-started:{delivery}"),
                "delivery_id": delivery,
                "native_session": "test-session",
                "token_digest": vec![1; 32],
            }))
            .unwrap()
            .into_request()
        };
        let first = request("first");
        let later = request("later");
        host.save(first.clone(), Some(&child.node)).unwrap();
        host.save(later.clone(), Some(&child.node)).unwrap();

        let original = host.claim(&child).unwrap().unwrap();
        assert_eq!(original.request(), &first);
        host.confirm(&original, Err(ClientError::Unavailable))
            .unwrap();
        let next = host.claim(&child).unwrap().unwrap();
        assert_eq!(next.request(), &later);
        host.confirm(&next, Ok(())).unwrap();

        for delay in [250, 500] {
            tokio::time::advance(Duration::from_millis(delay - 1)).await;
            assert!(host.claim(&child).unwrap().is_none());
            tokio::time::advance(Duration::from_millis(1)).await;
            let retry = host.claim(&child).unwrap().unwrap();
            assert_eq!(retry.request(), original.request());
            assert_ne!(retry.attempt(), original.attempt());
            host.confirm(&retry, Err(ClientError::Unavailable)).unwrap();
        }
    }
}
