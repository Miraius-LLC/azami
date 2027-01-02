//! Discover cancellation intent even when no first reservation survived a crash.
use super::*;
use azami_protocol::{
    WORKER_CANCELLATION_NOTICE_CAPABILITY,
    azami::v1::{DeliveryPurpose, Message},
};

const CANCELLATION_DISCOVERY_PAGES: usize = 16;

impl DeliveryRecovery {
    pub(super) async fn next_cancellation_offer(
        &mut self,
    ) -> Result<Option<Delivery>, ConnectError> {
        let requested = std::mem::take(
            &mut current(&mut self.connections.nodes(), &self.node, &self.generation)?
                .cancellation_scan_requested,
        );
        if !requested && Instant::now() < self.next_cancellation_scan {
            return Ok(None);
        }
        // Cross settled history in bounded batches. Retain pending notices in
        // registration order so a skipped destination never rewinds the scan.
        for _ in 0..CANCELLATION_DISCOVERY_PAGES {
            let (cursor, candidates) = self
                .storage
                .cancellation_offer_candidates(
                    &self.node,
                    &self.generation,
                    self.cancellation_cursor,
                    &mut self.unreadable_teams,
                )
                .await
                .map_err(recovery_error)?;
            if cursor == 0 {
                break;
            }
            self.cancellation_cursor = cursor;
            let found_pending = !candidates.is_empty();
            self.pending_cancellations.extend(candidates);
            if found_pending {
                break;
            }
        }
        self.next_cancellation_scan = Instant::now() + RECOVERY_SCAN_INTERVAL;
        let capabilities = self
            .connections
            .capabilities(&self.node, &self.generation)?;
        let supported = capabilities
            .iter()
            .any(|c| c == WORKER_CANCELLATION_NOTICE_CAPABILITY);
        let mut blocked: Vec<SeatBinding> = Vec::new();
        let mut index = 0;
        while let Some(candidate) = self.pending_cancellations.get(index) {
            if blocked.iter().any(|seat| {
                seat.session_id == candidate.destination.session_id
                    && seat.same_delivery_window(&candidate.destination)
            }) {
                index += 1;
                continue;
            }
            let candidate = candidate.clone();
            let destination = candidate.destination.clone();
            match self
                .offer_cancellation(candidate, &capabilities, supported)
                .await
            {
                Ok(Some(offer)) => {
                    self.pending_cancellations.remove(index);
                    if !self.pending_cancellations.is_empty() {
                        self.next_cancellation_scan = Instant::now();
                    }
                    return Ok(Some(offer));
                }
                Ok(None) => {
                    self.pending_cancellations.remove(index);
                }
                Err((_, LedgerError::DeliveryObservationUnavailable)) => {
                    blocked.push(destination);
                    index += 1;
                }
                Err((_, LedgerError::EventKindUnavailable)) => break,
                Err((phase, error)) => return Err(recovery_error_at(phase, error)),
            }
        }
        Ok(None)
    }

    pub(super) async fn offer_cancellation(
        &mut self,
        candidate: azami_storage::CancellationOffer,
        capabilities: &[String],
        supported: bool,
    ) -> Result<Option<Delivery>, (&'static str, LedgerError)> {
        let Some(revision) = self
            .connections
            .native_recovery_binding(&candidate.destination, &self.generation)
        else {
            return Err((
                "cancellation_observation",
                LedgerError::DeliveryObservationUnavailable,
            ));
        };
        if self
            .connections
            .receiver_hold(&self.storage, &candidate.destination, Input::Cancellation)
            .await
            .is_some()
        {
            return Err((
                "cancellation_receiver_full",
                LedgerError::DeliveryObservationUnavailable,
            ));
        }
        let confirm = || {
            (self
                .connections
                .native_recovery_binding(&candidate.destination, &self.generation)
                .as_ref()
                == Some(&revision))
            .then_some(())
            .ok_or(LedgerError::WorkerDeliveryConnectionExpired)
        };
        #[cfg(test)]
        {
            let pause = self
                .connections
                .cancellation_reservation_pause
                .lock()
                .unwrap()
                .take();
            if let Some((selected, resume)) = pause {
                selected.notify_one();
                resume.notified().await;
            }
        }
        let mut publication = None;
        let reserved = match self
            .storage
            .reserve_cancellation_offer(
                &candidate,
                &self.generation,
                (&self.credential.0, &self.credential.1),
                supported,
                || {
                    if confirm().is_err() {
                        self.connections
                            .confirm_delivery_generation(&self.node, &self.generation)?;
                        return Err(LedgerError::DeliveryObservationUnavailable);
                    }
                    if supported {
                        publication = Some(
                            self.connections
                                .track_task_publication(
                                    &candidate.delivery,
                                    &candidate.destination,
                                    &self.generation,
                                )
                                .ok_or(LedgerError::WorkerDeliveryConnectionExpired)?,
                        );
                    }
                    Ok(())
                },
            )
            .await
        {
            Ok(value) => value,
            Err(error) => return Err(("cancellation_reservation", error)),
        };
        if !reserved {
            #[cfg(test)]
            self.connections.pause_after_recovery_commit().await;
            return Ok(None);
        }
        #[cfg(test)]
        self.connections.pause_after_recovery_commit().await;
        // The committed reservation cannot be issued again on this generation.
        confirm().map_err(|error| ("cancellation_after_commit", error))?;
        self.publication = publication.map(Arc::new);
        // The next Task depends on publication, not on a reply to this notice.
        self.next_scan = Instant::now();
        Ok(Some(Delivery {
            delivery_id: candidate.delivery.0.clone(),
            run_id: candidate.run.0,
            destination_team_name: candidate.team_name.unwrap_or_default(),
            assignment_id: candidate.task.0,
            member_id: candidate.member.0,
            pane_id: candidate.destination.pane_id,
            expected_session_id: candidate.destination.session_id,
            action: handoff_action(capabilities, false).into(),
            purpose: DeliveryPurpose::TaskCancellation.into(),
            message: Message {
                message_id: format!("message:{}", candidate.delivery.0),
                body: candidate.reason,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }))
    }
}
