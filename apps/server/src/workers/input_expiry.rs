//! Advance expired input on the existing Message maintenance tick.

use std::collections::VecDeque;

use azami_storage::{DeliveryInputExpiry, InputExpiryOutcome, LedgerError};
use tokio::time::Instant;

use super::WorkerTransport;

#[derive(Default)]
pub(crate) struct InputExpirySweep {
    after: i64,
    pending: VecDeque<DeliveryInputExpiry>,
    #[cfg(test)]
    pub(super) pause_candidate: Option<(
        azami_formation::DeliveryId,
        tokio::sync::oneshot::Sender<()>,
        tokio::sync::oneshot::Receiver<()>,
    )>,
}

impl InputExpirySweep {
    pub(crate) async fn sweep(&mut self, workers: &WorkerTransport, observed_at: Instant) {
        let mut unchecked = self.pending.len();
        loop {
            let advanced = match workers
                .storage
                .scan_delivery_input_expiries(self.after)
                .await
            {
                Ok((through, candidates)) => {
                    unchecked += candidates.len();
                    self.pending.extend(candidates);
                    let advanced = self.after < through;
                    self.after = through;
                    advanced
                }
                Err(error) => {
                    tracing::warn!(%error, "Could not discover Delivery input admissions");
                    false
                }
            };
            // Entries already checked this tick precede the new page.
            self.pending.rotate_left(self.pending.len() - unchecked);
            self.settle_pending(workers, observed_at, unchecked).await;
            unchecked = 0;
            if !advanced {
                break;
            }
        }
    }

    async fn settle_pending(
        &mut self,
        workers: &WorkerTransport,
        observed_at: Instant,
        unchecked: usize,
    ) {
        for _ in 0..unchecked {
            // The maintenance deadline can cancel the await, leaving the
            // candidate queued behind the other work for the next tick.
            self.pending.rotate_left(1);
            let Some(candidate) = self.pending.back() else {
                break;
            };
            let delivery = candidate.delivery();
            #[cfg(test)]
            if self
                .pause_candidate
                .as_ref()
                .is_some_and(|(paused, _, _)| paused == delivery)
            {
                let (_, entered, resume) = self.pause_candidate.take().unwrap();
                entered.send(()).unwrap();
                let _ = resume.await;
            }
            let outcome = workers
                .storage
                .expire_delivery_input(candidate, |admitted, deadline, now| {
                    workers.connections.confirm_input_lease(
                        delivery,
                        admitted,
                        deadline,
                        now,
                        observed_at,
                    )
                })
                .await;
            match outcome {
                Ok(InputExpiryOutcome::Finished(sender)) => {
                    workers.connections.forget_input_admission(delivery);
                    workers.connections.wake_observation_order(None);
                    self.pending.pop_back();
                    if let Some(sender) = sender {
                        workers.wake_direct(sender);
                    }
                }
                Ok(InputExpiryOutcome::Pending) => {}
                Err(error) => {
                    if !matches!(error, LedgerError::EventKindUnavailable) {
                        tracing::warn!(%error, "Could not settle Delivery input");
                    }
                }
            }
        }
    }
}
