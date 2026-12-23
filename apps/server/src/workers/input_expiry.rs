//! Advance expired input on the existing Message maintenance tick.

use std::collections::VecDeque;

use azami_storage::{DeliveryInputExpiry, InputExpiryOutcome, LedgerError};
use tokio::time::Instant;

use super::WorkerTransport;

#[derive(Default)]
pub(crate) struct InputExpirySweep {
    after: i64,
    pending: VecDeque<DeliveryInputExpiry>,
}

impl InputExpirySweep {
    pub(crate) async fn sweep(&mut self, workers: &WorkerTransport, observed_at: Instant) {
        match workers
            .storage
            .scan_delivery_input_expiries(self.after)
            .await
        {
            Ok((through, candidates)) => {
                self.pending.extend(candidates);
                self.after = through;
            }
            Err(error) => tracing::warn!(%error, "Could not discover Delivery input admissions"),
        }
        for _ in 0..self.pending.len() {
            let Some(candidate) = self.pending.front() else {
                break;
            };
            let delivery = candidate.delivery();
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
                    self.pending.pop_front();
                    if let Some(sender) = sender {
                        workers.wake_direct(sender);
                    }
                }
                Ok(InputExpiryOutcome::Pending) => self.pending.rotate_left(1),
                Err(error) => {
                    if !matches!(error, LedgerError::EventKindUnavailable) {
                        tracing::warn!(%error, "Could not settle Delivery input");
                    }
                    self.pending.rotate_left(1);
                }
            }
        }
    }
}
