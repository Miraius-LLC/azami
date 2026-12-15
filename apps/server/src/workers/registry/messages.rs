//! Discover private Message notices without using the live Task queue.
use super::*;
use azami_protocol::azami::v1::{DeliveryAction, DeliveryPurpose, Message};

impl DeliveryRecovery {
    pub(super) async fn next_message_notice(&mut self) -> Result<Option<Delivery>, ConnectError> {
        if Instant::now() < self.next_message_scan {
            return Ok(None);
        }
        self.next_message_scan = Instant::now() + RECOVERY_SCAN_INTERVAL;
        let candidates = self
            .storage
            .message_notice_candidates(&self.node, &self.generation)
            .await
            .map_err(recovery_error)?;
        for offer in candidates {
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
                Err(error) => return Err(recovery_error(error)),
            }
            confirm().map_err(recovery_error)?;
            return Ok(Some(Delivery {
                delivery_id: offer.delivery.0,
                run_id: offer.team.0,
                member_id: offer.member.0,
                pane_id: offer.destination.pane_id,
                expected_session_id: offer.destination.session_id,
                action: DeliveryAction::HandOff.into(),
                purpose: DeliveryPurpose::TeamMessage.into(),
                message: Message {
                    message_id: offer.message_id,
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }));
        }
        Ok(None)
    }
}
