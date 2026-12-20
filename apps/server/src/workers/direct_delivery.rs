//! Push committed Message deliveries and store the Worker's outcome.
use super::*;
use azami_formation::{ShortReference, message::MessageEndpoint};
use azami_protocol::azami::v1::{
    DeliveryAction, DeliveryPurpose, DirectDeliveryOutcome, DirectDeliveryRoute,
    DirectDeliveryService, Message, ReportDirectDeliveryOutcomeRequest,
    ReportDirectDeliveryOutcomeResponse,
};
use azami_storage::ClosureRecipient;
use azami_storage::messages::DirectMessage;
use sha2::{Digest as _, Sha256};

use super::registry::DirectWindow;

impl WorkerTransport {
    pub(crate) async fn cancel_closure_notices(
        &self,
        team: &RunId,
        command: &str,
        recipients: &[ClosureRecipient],
        deadline: tokio::time::Instant,
        render: impl FnOnce(&azami_formation::Run) -> Option<String> + Send,
    ) -> Vec<String> {
        let advance = format!("team-close:advance:{command}");
        let ids: std::collections::HashSet<_> = recipients
            .iter()
            .map(|seat| {
                azami_storage::messages::formation_notice_delivery_id(&advance, &seat.member)
            })
            .collect();
        let gates = Self::lock_direct_dispatch(self.connections.direct_dispatch_gates()).await;
        let canceled = self
            .storage
            .cancel_run_end_notices(team, command, recipients, render)
            .await;
        self.connections
            .withdraw_direct_where(|delivery, _, _, _, _| ids.contains(delivery));
        drop(gates);
        match canceled {
            Ok((recipients, mut unconfirmed)) => {
                // Withdrawal has committed. Dispatch may continue after the reply.
                if !recipients.is_empty() {
                    let connections = Arc::clone(&self.connections);
                    let storage = Arc::clone(&self.storage);
                    let team = team.clone();
                    let dispatch = recipients.clone();
                    tokio::spawn(async move {
                        connections
                            .push_closure_notices(&storage, &team, &dispatch)
                            .await;
                    });
                }
                unconfirmed.extend(
                    self.wait_for_closure_notices(
                        &format!("team-close:cancel:{command}"),
                        recipients,
                        deadline,
                    )
                    .await,
                );
                unconfirmed
            }
            Err(error) => {
                tracing::warn!(%error, "Could not record the Team closure cancellation notices");
                recipients.iter().map(|seat| seat.role.clone()).collect()
            }
        }
    }

    pub(crate) async fn announce_closure(
        &self,
        team: &RunId,
        command: &str,
        recipients: Vec<ClosureRecipient>,
        deadline: tokio::time::Instant,
    ) -> Vec<String> {
        let notice = format!("team-close:advance:{command}");
        let _ = tokio::time::timeout_at(
            deadline,
            self.connections
                .push_closure_notices(&self.storage, team, &recipients),
        )
        .await;
        self.wait_for_closure_notices(&notice, recipients, deadline)
            .await
    }

    async fn wait_for_closure_notices(
        &self,
        notice: &str,
        mut recipients: Vec<ClosureRecipient>,
        deadline: tokio::time::Instant,
    ) -> Vec<String> {
        let _ = tokio::time::timeout_at(deadline, async {
            while !recipients.is_empty() {
                let mut index = 0;
                while let Some(seat) = recipients.get(index) {
                    if matches!(
                        self.storage
                            .formation_notice_status(notice, &seat.member)
                            .await
                            .as_str(),
                        "received" | "turn_started"
                    ) {
                        recipients.remove(index);
                    } else {
                        index += 1;
                    }
                }
                if !recipients.is_empty() {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            }
        })
        .await;
        recipients.into_iter().map(|seat| seat.role).collect()
    }
    pub(super) async fn retry_pending_window_sessions(
        &self,
        node: &str,
        generation: &str,
        credential: (&str, &[u8; 32]),
    ) {
        let Some(windows) = self.connections.direct_windows(node) else {
            return;
        };
        if !windows
            .values()
            .any(|window| window.window_id.is_some() && window.session.is_some())
        {
            return;
        }
        // A stable observation may never change after a failed attachment.
        // Recheck only placements still waiting in the Ledger.
        let pending = match self.storage.pending_window_sessions(node).await {
            Ok(pending) => pending,
            Err(error) => {
                tracing::debug!(
                    code = error.code(),
                    "Could not read pending window sessions"
                );
                return;
            }
        };
        for (pane, window_id) in pending {
            if let Some(window) = windows.get(&pane)
                && window.window_id.as_deref() == Some(&window_id)
                && window.session.is_some()
            {
                self.complete_observed_window(node, generation, &pane, window, credential)
                    .await;
                self.push_direct_node(node, Some(&pane)).await;
            }
        }
    }

    pub(super) async fn complete_observed_window(
        &self,
        node: &str,
        generation: &str,
        pane: &str,
        window: &DirectWindow,
        credential: (&str, &[u8; 32]),
    ) {
        let (Some(window_id), Some(session)) = (&window.window_id, &window.session) else {
            return;
        };
        let binding = azami_formation::SeatBinding {
            node_id: node.to_owned(),
            pane_id: pane.to_owned(),
            session_id: String::new(),
            window_id: Some(window_id.clone()),
        };
        let confirm = async {
            let guard = self.connections.create_observations.read().await;
            self.connections
                .window_session_is_current(&binding, generation, session)
                .then_some(guard)
        };
        let reserve = |destination: &azami_formation::SeatBinding| {
            let offer = self
                .connections
                .reserve_task_offer(destination, None)
                .ok()?;
            Some((
                offer.generation.clone(),
                offer.fenced,
                (destination.clone(), offer),
            ))
        };
        let offers = match self
            .storage
            .attach_window_session(&binding, session, credential, confirm, reserve)
            .await
        {
            Ok(offers) => offers,
            Err(error) => {
                tracing::debug!(
                    code = error.code(),
                    "Could not attach the session to a pending seat"
                );
                return;
            }
        };
        for (run, delivery, task, (destination, reservation)) in offers {
            let command = delivery.0.strip_prefix("delivery:").unwrap_or(&delivery.0);
            let mut offer = crate::run_commands::task_offer(
                &run,
                command,
                &task.id.0,
                &task.member.0,
                &destination,
                task.summary,
            );
            offer.short_reference = self
                .lifecycle
                .task_delivery_reference(&run, &task.id, &task.member, &destination)
                .await
                .map_or_else(String::new, |reference| reference.to_string());
            self.connections
                .dispatch_task_offer(&self.lifecycle, reservation, offer)
                .await;
        }
    }

    pub(crate) async fn withdraw_moved_direct_offers(&self, team: &RunId) {
        // Do not miss an offer that selected the old seat while its write
        // was committing. Dispatch and withdrawal use the same gates.
        let gates = self.connections.direct_dispatch_gates();
        if gates.is_empty() {
            return;
        }
        let _dispatch = Self::lock_direct_dispatch(gates).await;
        match self.storage.direct_seats_for_team(team).await {
            Ok(seats) => {
                self.connections
                    .withdraw_direct_where(|_, node, run, member, pane| {
                        run == team.0
                            && !seats
                                .get(member)
                                .is_some_and(|(current_node, current_pane, _)| {
                                    current_node == node && current_pane == pane
                                })
                    });
                self.connections
                    .withdraw_seating_notices(team, |node, notice| {
                        seats.get(&notice.member_id).is_some_and(
                            |(current_node, pane, placement)| {
                                current_node == node
                                    && pane == &notice.pane_id
                                    && placement == &notice.delivery_id
                            },
                        )
                    });
            }
            Err(error) => {
                tracing::warn!(%error, "Could not withdraw direct offers for changed seats")
            }
        }
    }

    pub(super) async fn withdraw_started_direct_offer(&self, delivery: &str) {
        let _dispatch = Self::lock_direct_dispatch(self.connections.direct_dispatch_gates()).await;
        self.connections
            .withdraw_direct_where(|id, _, _, _, _| id == delivery);
    }

    async fn lock_direct_dispatch(
        gates: Vec<Arc<tokio::sync::Mutex<()>>>,
    ) -> Vec<tokio::sync::OwnedMutexGuard<()>> {
        let mut guards = Vec::with_capacity(gates.len());
        for gate in gates {
            guards.push(gate.lock_owned().await);
        }
        guards
    }

    pub(crate) async fn push_direct_to(&self, recipient: &MessageEndpoint) {
        self.connections
            .push_direct_to(&self.storage, recipient)
            .await;
    }

    pub(crate) async fn push_direct_node(&self, node: &str, pane: Option<&str>) {
        self.connections
            .push_direct_node(&self.storage, node, pane)
            .await;
    }
}

impl WorkerConnections {
    async fn push_closure_notices(
        &self,
        storage: &Storage,
        team: &RunId,
        recipients: &[ClosureRecipient],
    ) {
        futures_util::future::join_all(recipients.iter().map(|seat| async move {
            self.push_direct_to(
                storage,
                &MessageEndpoint {
                    team: team.clone(),
                    member: seat.member.clone(),
                },
            )
            .await;
        }))
        .await;
    }

    async fn push_direct_to(&self, storage: &Storage, recipient: &MessageEndpoint) {
        match storage.direct_message_seat(recipient).await {
            Ok(Some((node, pane))) => self.push_direct_node(storage, &node, Some(&pane)).await,
            Ok(None) => {}
            Err(error) => tracing::debug!(%error, "Could not read the direct delivery seat"),
        }
    }

    async fn push_direct_node(&self, storage: &Storage, node: &str, pane: Option<&str>) {
        let Some((generation, dispatch)) = self.direct_gate(node) else {
            return;
        };
        let Some(windows) = self.direct_windows(node) else {
            return;
        };
        let _dispatch = dispatch.lock().await;
        for (target, observation) in &windows {
            if pane.is_none_or(|pane| pane == target)
                && let (Some(session), Some(window)) =
                    (&observation.session, &observation.window_id)
                && let Err(error) = storage
                    .remember_direct_window(node, target, session, window)
                    .await
            {
                tracing::debug!(%error, "Could not bind the direct delivery window");
            }
        }
        let observed_window = pane
            .and_then(|pane| windows.get(pane))
            .and_then(|window| window.window_id.as_deref());
        let messages = match storage
            .waiting_direct_messages_for_window(node, pane, observed_window)
            .await
        {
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
        self.forget_completed_direct(node, &generation, pane, &waiting);
        let mut notices = Vec::new();
        for mut message in messages {
            let Some(window) = message.window_id.as_deref() else {
                continue;
            };
            let mut matching = windows
                .iter()
                .filter(|(_, pane)| pane.window_id.as_deref() == Some(window));
            if let Some((pane, observation)) = matching.next()
                && matching.next().is_none()
            {
                let Some(session) = observation.session.as_deref() else {
                    continue;
                };
                if !self.needs_direct_offer(node, &generation, &message.delivery_id, pane, window) {
                    continue;
                }
                let reference = preferred_reference(&message);
                let (reference, retransmission) = match storage
                    .claim_direct_offer(&message.delivery_id, node, window, session, &reference)
                    .await
                {
                    Ok(Some(claim)) => claim,
                    Ok(None) => continue,
                    Err(error) => {
                        tracing::debug!(%error, "Could not commit the direct delivery offer");
                        continue;
                    }
                };
                message.pane_id.clone_from(pane);
                self.send_direct(
                    node,
                    &generation,
                    wire_offer(message, reference, retransmission),
                );
            } else {
                match storage
                    .record_direct_window_unavailable(
                        &message.delivery_id,
                        node,
                        &message.pane_id,
                        window,
                    )
                    .await
                {
                    Ok(Some(recipient)) => notices.push(recipient),
                    Ok(None) => {}
                    Err(error) => {
                        tracing::debug!(%error, "Could not record a missing delivery window")
                    }
                }
            }
        }
        drop(_dispatch);
        for recipient in notices {
            Box::pin(self.push_direct_to(storage, &recipient)).await;
        }
    }
}

fn preferred_reference(item: &DirectMessage) -> String {
    ShortReference::from_message_id(&item.message_id).map_or_else(
        || hex::encode(&Sha256::digest(item.delivery_id.as_bytes())[..4]),
        |reference| reference.to_string(),
    )
}

fn wire_offer(item: DirectMessage, short_reference: String, retransmission: bool) -> Delivery {
    let operator_sender = item.source_team.is_empty() && item.message_id.starts_with("message:");
    Delivery {
        delivery_id: item.delivery_id,
        run_id: item.recipient.team.0,
        member_id: item.recipient.member.0,
        pane_id: item.pane_id,
        window_id: item.window_id,
        purpose: DeliveryPurpose::TeamMessage.into(),
        action: DeliveryAction::DirectHandOff.into(),
        short_reference,
        retransmission,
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
        let (failure, input_unknown) = match request.outcome.as_known() {
            Some(DirectDeliveryOutcome::HandedOff) if request.reason.is_empty() => (None, false),
            Some(DirectDeliveryOutcome::NotHandedOff) if !request.reason.trim().is_empty() => {
                (Some(request.reason.as_str()), false)
            }
            Some(DirectDeliveryOutcome::InputUnknown) if !request.reason.trim().is_empty() => {
                (Some(request.reason.as_str()), true)
            }
            _ => {
                return Err(ConnectError::invalid_argument(
                    "direct_delivery_outcome_invalid",
                ));
            }
        };
        let generation = &request.connection_generation;
        let delivery = &request.delivery_id;
        let window = request
            .window_id
            .as_deref()
            .filter(|window| !window.is_empty() && window.len() <= 256)
            .ok_or_else(|| ConnectError::invalid_argument("direct_delivery_window_unavailable"))?;
        if !self
            .connections
            .is_current_direct_offer(&node, generation, delivery, window)?
        {
            return Response::ok(ReportDirectDeliveryOutcomeResponse::default());
        }
        let (recorded, pending) = self
            .storage
            .record_direct_message_outcome(
                delivery,
                &node,
                window,
                (origin, &digest),
                failure,
                input_unknown,
            )
            .await
            .map_err(team_messages::message_error)?;
        if recorded {
            let route = match request.route.as_known() {
                Some(DirectDeliveryRoute::SessionQueue) => "session_queue",
                Some(DirectDeliveryRoute::SessionSocket) => "session_socket",
                Some(DirectDeliveryRoute::Terminal) => "terminal",
                _ => "unknown",
            };
            tracing::info!(event = "direct_delivery_outcome", delivery_id = %delivery, route, handed_off = failure.is_none(), "Direct delivery outcome recorded");
            self.connections.finish_direct_offer(
                &node,
                generation,
                delivery,
                window,
                failure.is_some(),
            );
        }
        if let Some(recipient) = pending {
            self.push_direct_to(&recipient).await;
        }
        Response::ok(ReportDirectDeliveryOutcomeResponse::default())
    }
}
