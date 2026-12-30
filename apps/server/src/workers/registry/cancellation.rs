//! Discover cancellation intent even when no first reservation survived a crash.
use super::*;
use azami_protocol::{
    WORKER_CANCELLATION_NOTICE_CAPABILITY,
    azami::v1::{DeliveryPurpose, Message},
};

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
        // Revisit skipped/unavailable candidates on the next bounded sweep.
        self.cancellation_cursor = cursor;
        self.next_cancellation_scan = Instant::now() + RECOVERY_SCAN_INTERVAL;
        let capabilities = self
            .connections
            .capabilities(&self.node, &self.generation)?;
        let supported = capabilities
            .iter()
            .any(|c| c == WORKER_CANCELLATION_NOTICE_CAPABILITY);
        for candidate in candidates {
            if let Some(offer) = self
                .offer_cancellation(candidate, &capabilities, supported)
                .await?
            {
                // Earlier rejected candidates and the unread remainder still get
                // their usual bounded sweep.
                self.cancellation_cursor = 0;
                return Ok(Some(offer));
            }
        }
        Ok(None)
    }

    pub(super) async fn offer_cancellation(
        &mut self,
        candidate: azami_storage::CancellationOffer,
        capabilities: &[String],
        supported: bool,
    ) -> Result<Option<Delivery>, ConnectError> {
        let Some(revision) = self
            .connections
            .native_recovery_binding(&candidate.destination, &self.generation)
        else {
            return Ok(None);
        };
        let confirm = || {
            (self
                .connections
                .native_recovery_binding(&candidate.destination, &self.generation)
                .as_ref()
                == Some(&revision))
            .then_some(())
            .ok_or(LedgerError::WorkerDeliveryConnectionExpired)
        };
        let mut publication = None;
        let reserved = match self
            .storage
            .reserve_cancellation_offer(
                &candidate,
                &self.generation,
                (&self.credential.0, &self.credential.1),
                supported,
                || {
                    confirm()?;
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
            Err(LedgerError::EventKindUnavailable) => return Ok(None),
            Err(error) => {
                #[cfg(test)]
                eprintln!("Cancellation reservation: {}", candidate.delivery.0);
                return Err(recovery_error(error));
            }
        };
        if !reserved {
            #[cfg(test)]
            self.connections.pause_after_recovery_commit().await;
            return Ok(None);
        }
        confirm().map_err(|error| {
            #[cfg(test)]
            eprintln!("Cancellation publication: {}", candidate.delivery.0);
            recovery_error(error)
        })?;
        self.publication = publication.map(Arc::new);
        #[cfg(test)]
        self.connections.pause_after_recovery_commit().await;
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
