//! Push committed Message deliveries and store the Worker's outcome.
use super::*;
use azami_formation::{ShortReference, message::MessageEndpoint};
use azami_protocol::azami::v1::{
    DeliveryAction, DeliveryPurpose, DirectDeliveryOutcome, DirectDeliveryService, Message,
    ReportDirectDeliveryOutcomeRequest, ReportDirectDeliveryOutcomeResponse,
};
use azami_storage::messages::DirectMessage;
use sha2::{Digest as _, Sha256};

impl WorkerTransport {
    pub(super) async fn push_direct_to(&self, recipient: &MessageEndpoint) {
        match self.storage.direct_message_seat(recipient).await {
            Ok(Some((node, pane))) => self.push_direct_node(&node, Some(&pane)).await,
            Ok(None) => {}
            Err(error) => tracing::debug!(%error, "Could not read the direct delivery seat"),
        }
    }

    pub(crate) async fn push_direct_node(&self, node: &str, pane: Option<&str>) {
        let Some((generation, dispatch)) = self.connections.direct_gate(node) else {
            return;
        };
        let _dispatch = dispatch.lock().await;
        let messages = match self.storage.waiting_direct_messages(node, pane).await {
            Ok(messages) => messages,
            Err(error) => {
                tracing::debug!(%error, "Could not read waiting direct deliveries");
                return;
            }
        };
        let waiting = messages
            .iter()
            .map(|item| item.delivery_id.as_str())
            .collect();
        self.connections
            .forget_completed_direct(node, &generation, pane, &waiting);
        for message in messages {
            self.connections
                .send_direct(node, &generation, wire_offer(message));
        }
    }
}

fn wire_offer(item: DirectMessage) -> Delivery {
    let short_reference = ShortReference::from_message_id(&item.message_id).map_or_else(
        || hex::encode(&Sha256::digest(item.delivery_id.as_bytes())[..4]),
        |reference| reference.to_string(),
    );
    let operator_sender = item.source_team.is_empty() && item.message_id.starts_with("message:");
    Delivery {
        delivery_id: item.delivery_id,
        run_id: item.recipient.team.0,
        member_id: item.recipient.member.0,
        pane_id: item.pane_id,
        purpose: DeliveryPurpose::TeamMessage.into(),
        action: DeliveryAction::DirectHandOff.into(),
        short_reference,
        message: Message {
            message_id: item.message_id,
            body: item.body,
            source_team_id: item.source_team,
            source_member_id: item.source_member,
            operator_sender,
            announcement: item.announcement,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

impl DirectDeliveryService for WorkerTransport {
    async fn report_direct_delivery_outcome<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, ReportDirectDeliveryOutcomeRequest>,
    ) -> ServiceResult<impl Encodable<ReportDirectDeliveryOutcomeResponse> + Send + use<'a>> {
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let request = request.to_owned_message();
        let failure = match request.outcome.as_known() {
            Some(DirectDeliveryOutcome::HandedOff) if request.reason.is_empty() => None,
            Some(DirectDeliveryOutcome::NotHandedOff) if !request.reason.trim().is_empty() => {
                Some(request.reason.as_str())
            }
            _ => {
                return Err(ConnectError::invalid_argument(
                    "direct_delivery_outcome_invalid",
                ));
            }
        };
        let generation = &request.connection_generation;
        let delivery = &request.delivery_id;
        self.connections
            .require_direct_offer(&node, generation, delivery)?;
        let pending = self
            .storage
            .record_direct_message_outcome(delivery, &node, (origin, &digest), failure)
            .await
            .map_err(team_messages::message_error)?;
        self.connections
            .finish_direct_offer(&node, generation, delivery, failure.is_some());
        if let Some(recipient) = pending {
            self.push_direct_to(&recipient).await;
        }
        Response::ok(ReportDirectDeliveryOutcomeResponse::default())
    }
}
