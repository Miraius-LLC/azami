//! Discover private Message notices without using the live Task queue.
use super::*;
use azami_formation::TransitionError;
use azami_protocol::{
    WORKER_COORDINATOR_GUIDE_CAPABILITY,
    azami::v1::{DeliveryAction, DeliveryPurpose, Message},
    valid_coordinator_guide_team_id,
};

impl DeliveryRecovery {
    pub(super) async fn next_message_notice(&mut self) -> Result<Option<Delivery>, ConnectError> {
        if self.message_notices.is_empty() {
            if Instant::now() < self.next_message_scan {
                return Ok(None);
            }
            self.next_message_scan = Instant::now() + RECOVERY_SCAN_INTERVAL;
            let capabilities = self
                .connections
                .capabilities(&self.node, &self.generation)?;
            let has = |needed: &str| capabilities.iter().any(|capability| capability == needed);
            match self
                .storage
                .scan_message_notice_candidates(
                    &self.node,
                    &self.generation,
                    has(WORKER_COORDINATOR_GUIDE_CAPABILITY),
                    has(azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY),
                    &mut self.unreadable_teams,
                )
                .await
            {
                Ok(candidates) => self.message_notices = candidates.into(),
                Err(error) => {
                    tracing::debug!(%error, "Message notice discovery failed");
                    return Ok(None);
                }
            }
        }
        while let Some(offer) = self.message_notices.pop_front() {
            if offer.continuation.is_some()
                && !self
                    .connections
                    .capabilities(&self.node, &self.generation)?
                    .iter()
                    .any(|capability| capability == azami_protocol::WORKER_CONTINUATION_CAPABILITY)
            {
                continue;
            }
            let guide = offer.coordinator_guide;
            if guide && !valid_coordinator_guide_team_id(&offer.team.0) {
                continue;
            }
            let Some(revision) = self
                .connections
                .recovery_binding(&offer.destination, &self.generation)
            else {
                continue;
            };
            let confirm = || {
                (self
                    .connections
                    .recovery_binding(&offer.destination, &self.generation)
                    .as_ref()
                    == Some(&revision))
                .then_some(())
                .ok_or(LedgerError::WorkerDeliveryConnectionExpired)
            };
            match self
                .storage
                .reserve_message_notice(
                    &offer,
                    &self.generation,
                    (&self.credential.0, &self.credential.1),
                    confirm,
                )
                .await
            {
                Ok(true) => {}
                Ok(false) | Err(LedgerError::EventKindUnavailable) => continue,
                Err(error) => {
                    tracing::debug!(%error, "Message notice reservation failed");
                    return Ok(None);
                }
            }
            #[cfg(test)]
            self.connections.pause_after_recovery_commit().await;
            let short_reference = if guide {
                String::new()
            } else {
                self.storage
                    .message_notice_reference(&offer)
                    .await
                    .unwrap_or_default()
                    .map_or_else(String::new, |reference| reference.to_string())
            };
            if let Err(binding_lost) = confirm() {
                // The offer is still local to the Server. Release the reservation
                // without interrupting other deliveries on this Worker stream.
                match self
                    .storage
                    .retry_message_notice(
                        &offer.delivery,
                        (&self.node, &self.generation),
                        offer.attempt,
                        false,
                        (&self.credential.0, &self.credential.1),
                        || {
                            self.connections
                                .confirm_delivery_generation(&self.node, &self.generation)
                        },
                    )
                    .await
                {
                    Ok(Some(_)) => {
                        #[cfg(test)]
                        self.connections.pause_after_recovery_commit().await;
                        continue;
                    }
                    Err(LedgerError::DeliveryTransition(
                        TransitionError::InvalidDeliveryDestination
                        | TransitionError::DeliveryOutcomeRecorded,
                    )) => continue,
                    Ok(None) => return Err(recovery_error(binding_lost)),
                    Err(error) => return Err(recovery_error(error)),
                }
            }
            let (continuation_member_id, continuation_moved) = offer.continuation.map_or_else(
                || (String::new(), None),
                |(member, moved)| (member, Some(moved)),
            );
            return Ok(Some(Delivery {
                delivery_id: offer.delivery.0,
                run_id: offer.team.0,
                member_id: offer.member.0,
                pane_id: offer.destination.pane_id,
                expected_session_id: offer.destination.session_id,
                action: DeliveryAction::HandOff.into(),
                purpose: DeliveryPurpose::TeamMessage.into(),
                notice_attempt: offer.attempt,
                short_reference,
                destination_team_name: offer.destination_team_name.unwrap_or_default(),
                message: Message {
                    message_id: offer.message_id,
                    source_team_id: offer.source_team_id,
                    source_team_name: offer.source_team_name.unwrap_or_default(),
                    source_member_id: offer.source_member_id,
                    operator_sender: offer.operator_sender,
                    announcement: offer.announcement,
                    continuation_member_id,
                    continuation_moved,
                    // Field presence identifies a guide. Its text uses the Team ID.
                    coordinator_guide_team_name: guide.then(String::new),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }));
        }
        Ok(None)
    }
}
