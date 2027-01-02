//! Verified-seat access to private correspondence.

use azami_formation::message::{
    MESSAGE_BODY_LIMIT, MessageBodyError, MessagePlacement, MessageRoute,
};
use azami_protocol::{
    azami::v1::{
        ReadTeamMessage, SentTeamMessage, SentTeamMessagePage, TeamMessageItem, TeamMessagePage,
        TeamMessagePending, TeamMessageReceipt, TeamMessageResponse,
        execute_formation_entry_request::Command, prepare_team_message::Destination,
        team_message_request::Action, team_message_response::Result as WireResult,
    },
    formation_entry::Intent,
};
use azami_storage::{
    LedgerError,
    messages::{
        MessageAuthor, MessageDestination, MessageError, MessageNotice, MessageOutcome,
        MessageRead, MessageReceipt, MessageScope, MessageWriteReceipt,
    },
};
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;

use super::{
    direct_delivery::index_windows, formation_entry::PreparedEntry, registry::DirectWindow, *,
};

pub(super) fn message_destination(
    destination: Option<Destination>,
) -> Result<MessageDestination, ConnectError> {
    match destination {
        Some(Destination::OwnCoordinator(true)) => Ok(MessageRoute::OwnCoordinator.into()),
        Some(Destination::CoordinatorTeamId(team)) if team_id(&team) => {
            Ok(MessageRoute::TeamCoordinator(RunId(team)).into())
        }
        Some(Destination::CoordinatorTeamName(team)) => {
            let name =
                azami_formation::TeamName::parse_selector(&team).map_err(|_| invalid_input())?;
            Ok(MessageDestination::TeamName(name))
        }
        Some(Destination::OwnMemberId(member)) if identifier(&member) => {
            Ok(MessageRoute::OwnMember(MemberId(member)).into())
        }
        Some(Destination::OwnExactMemberId(member)) if identifier(&member) => {
            Ok(MessageDestination::ExactOwnMember(MemberId(member)))
        }
        _ => Err(invalid_input()),
    }
}

fn validate_submit(
    request: &azami_protocol::azami::v1::SubmitTeamMessage,
    command_id: Option<&str>,
    check_payload: impl FnOnce(Intent<'_>) -> Result<(), ConnectError>,
) -> Result<(), ConnectError> {
    if request.body.len() > MESSAGE_BODY_LIMIT {
        return Err(message_error(MessageBodyError::TooLarge.into()));
    }
    check_payload(Intent::MessageWrite(Sha256::digest(&request.body).into()))?;
    if command_id != Some(&request.command_id) {
        return Err(invalid_input());
    }
    Ok(())
}

impl WorkerTransport {
    pub(super) async fn execute_prepared_message(
        &self,
        command: Command,
        proof: &PreparedEntry,
        token: &str,
        admission: Option<&crate::AdmittedRequest>,
    ) -> Result<TeamMessageResponse, ConnectError> {
        let [placement] = proof.placements.as_slice() else {
            return Err(source_required());
        };
        let confirm = |current: &MessagePlacement| {
            if current.epoch != placement.event_id {
                return Err(LedgerError::SeatBindingChanged);
            }
            self.confirm_recoverable_observation(proof)
        };
        let commit_gate = proof
            .is_owned()
            .then(|| self.connections.authorization_gate(&proof.binding.node_id));
        let scope = MessageScope {
            team: &placement.seat.run,
            member: &placement.seat.member,
            binding: &proof.binding,
            credential: (&proof.origin, &proof.worker_digest),
            confirm_live: &confirm,
            commit_gate: commit_gate.as_ref(),
        };
        let consume = || {
            self.consume_entry_proof(proof, token)
                .map_err(|_| LedgerError::SeatBindingChanged)
        };
        let result = match command {
            Command::ReadMessage(request) => {
                proof.check_payload(Intent::MessageRead(&request))?;
                consume().map_err(|error| message_error(error.into()))?;
                match request.action {
                    Some(action) => self.read_message_action(scope, action).await?,
                    None => return Err(invalid_input()),
                }
            }
            Command::SubmitMessage(request) => {
                validate_submit(&request, proof.request.command_id.as_deref(), |intent| {
                    proof.check_payload(intent)
                })?;
                let receipt = self
                    .storage
                    .submit_direct_message(scope, &request.command_id, &request.body, consume)
                    .await;
                if matches!(&receipt, Err(MessageError::Source)) {
                    // Source verification can fail before the writer spends the proof.
                    let _ = consume();
                }
                self.finish_message_delivery(receipt, admission).await?
            }
            _ => return Err(invalid_input()),
        };
        Ok(TeamMessageResponse {
            result: Some(result),
            ..Default::default()
        })
    }

    pub(super) async fn read_message_action(
        &self,
        scope: MessageScope<'_>,
        action: Action,
    ) -> Result<WireResult, ConnectError> {
        let result = match action {
            Action::Lookup(request) => {
                if !identifier(&request.command_id) {
                    return Err(invalid_input());
                }
                self.wire_outcome(
                    self.storage
                        .lookup_message(scope, &request.command_id)
                        .await
                        .map_err(message_error)?,
                )?
            }
            Action::ListSent(request) => {
                let page = self
                    .storage
                    .sent_messages(scope, request.undelivered)
                    .await
                    .map_err(message_error)?;
                let mut windows = HashMap::new();
                WireResult::Sent(Box::new(SentTeamMessagePage {
                    remaining: page.remaining,
                    messages: page
                        .messages
                        .into_iter()
                        .map(|item| {
                            let stage = item
                                .awaiting_outcome_at
                                .as_deref()
                                .map(|node| {
                                    let delivery = format!("delivery:{}", item.message_id);
                                    self.stage_with_live_offer(&item.stage, Some((node, &delivery)))
                                        .to_owned()
                                })
                                .unwrap_or(item.stage);
                            let reason = self
                                .offline_reason(item.unoffered_node.as_deref())
                                .or_else(|| {
                                    item.reason.filter(|reason| {
                                        stage != "awaiting_confirmation"
                                            || reason == azami_storage::messages::CODEX_QUEUED
                                    })
                                });
                            let reason = reason.or_else(|| {
                                self.skipped_reason(
                                    &mut windows,
                                    item.unoffered_node?,
                                    item.unoffered_window.as_deref()?,
                                )
                            });
                            SentTeamMessage {
                                receipt: TeamMessageReceipt {
                                    message_id: item.message_id,
                                    source_team_id: scope.team.0.clone(),
                                    source_member_id: scope.member.0.clone(),
                                    recipient_team_id: item.recipient.team.0,
                                    recipient_member_id: item.recipient.member.0,
                                    accepted_unix_ms: item.accepted_ms,
                                    delivery_stage: Some(stage),
                                    notice_reason: reason,
                                    ..Default::default()
                                }
                                .into(),
                                preview: item.preview,
                                delivery_unix_ms: item.delivery_ms,
                                ..Default::default()
                            }
                        })
                        .collect(),
                    ..Default::default()
                }))
            }
            Action::Read(request) => {
                WireResult::Page(Box::new(self.read_team_messages(scope, *request).await?))
            }
        };
        Ok(result)
    }

    async fn read_team_messages(
        &self,
        scope: MessageScope<'_>,
        request: ReadTeamMessage,
    ) -> Result<TeamMessagePage, ConnectError> {
        let (messages, next_page_token) = if request.message_id.is_empty() {
            let page = self
                .storage
                .message_inbox(
                    scope,
                    (!request.page_token.is_empty()).then_some(request.page_token.as_str()),
                    (request.page_size != 0).then_some(request.page_size),
                )
                .await
                .map_err(message_error)?;
            (page.messages, page.next.unwrap_or_default())
        } else {
            if !request.page_token.is_empty()
                || request.page_size != 0
                || !identifier(&request.message_id)
            {
                return Err(invalid_input());
            }
            (
                vec![
                    self.storage
                        .read_message(scope, &request.message_id)
                        .await
                        .map_err(message_error)?,
                ],
                String::new(),
            )
        };
        Ok(TeamMessagePage {
            messages: messages.into_iter().map(wire_item).collect(),
            next_page_token,
            ..Default::default()
        })
    }
}

fn identifier(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

fn team_id(value: &str) -> bool {
    value.strip_prefix("run:").is_some_and(identifier)
}

fn notice_fields(code: &'static str) -> (String, Option<String>) {
    code.strip_suffix("_codex_thread_missing").map_or_else(
        || (code.into(), None),
        |base| (base.into(), Some("codex_thread_missing".into())),
    )
}

impl WorkerTransport {
    pub(super) async fn finish_message_delivery(
        &self,
        receipt: Result<MessageWriteReceipt, MessageError>,
        admission: Option<&crate::AdmittedRequest>,
    ) -> Result<WireResult, ConnectError> {
        let receipt = receipt.map_err(|error| match error {
            MessageError::DeliveryCommitUnknown(recipients) => {
                for recipient in recipients {
                    drop(self.wake_admitted_direct(recipient, admission.cloned()));
                }
                message_error(MessageError::CommitUnknown)
            }
            error => message_error(error),
        })?;
        let dispatch =
            self.wake_admitted_direct(receipt.receipt.recipient.clone(), admission.cloned());
        let node = tokio::time::timeout(Duration::from_millis(250), dispatch)
            .await
            .unwrap_or(None);
        Ok(WireResult::Recorded(Box::new(
            self.wire_write_receipt(receipt, node.as_deref()),
        )))
    }

    fn notice_code(&self, notice: &MessageNotice) -> &'static str {
        match notice {
            MessageNotice::State(code) => code,
            MessageNotice::Direct { compatibility, .. } => compatibility,
            MessageNotice::Pending {
                codex_thread_missing: true,
                ..
            } => "retrying_codex_thread_missing",
            MessageNotice::Pending {
                destination,
                retrying,
                ..
            } => self
                .connections
                .with_active_projection(&destination.node_id, |_, projection| {
                    use crate::observations::PaneView;

                    let PaneView::Current(pane) = projection.pane(&destination.pane_id) else {
                        return "observation_unavailable";
                    };
                    match pane.observation.session.as_ref() {
                        Some(session) if session.continuity_only => "observation_unavailable",
                        Some(session) if session.session_id != destination.session_id => {
                            "binding_changed"
                        }
                        Some(_) if *retrying => "retrying",
                        Some(_) => "pending",
                        None => "observation_unavailable",
                    }
                })
                .unwrap_or("observation_unavailable"),
        }
    }

    fn offline_reason(&self, node: Option<&str>) -> Option<String> {
        let node = node?;
        self.connections
            .with_active_projection(node, |_, _| ())
            .is_none()
            .then(|| "worker_offline".into())
    }

    // Dispatch skips these windows without recording why.
    fn skipped_reason(
        &self,
        windows: &mut HashMap<String, Option<HashMap<String, DirectWindow>>>,
        node: String,
        window: &str,
    ) -> Option<String> {
        let observed = windows
            .entry(node.clone())
            .or_insert_with_key(|node| self.connections.direct_windows(node))
            .as_ref()?;
        let reason = match *index_windows(observed).get(window)? {
            Some((pane, window)) if window.session.is_some() => self
                .connections
                .waits_for_receiver(&node, pane, false)
                .then_some("receiver_at_capacity")?,
            _ => "observation_unavailable",
        };
        Some(reason.into())
    }

    fn wire_write_receipt(
        &self,
        write: MessageWriteReceipt,
        dispatch_node: Option<&str>,
    ) -> TeamMessageReceipt {
        let mut receipt = wire_receipt(write.receipt);
        let code = self.notice_code(&write.notice);
        (receipt.notice_state, receipt.notice_reason) =
            self.message_notice_fields(&write.notice, code);
        if matches!(
            &write.notice,
            MessageNotice::Direct {
                unoffered_node: Some(_),
                ..
            } | MessageNotice::Pending {
                retrying: false,
                codex_thread_missing: false,
                ..
            }
        ) && let Some(reason) = self.offline_reason(dispatch_node)
        {
            receipt.notice_reason = Some(reason);
        }
        let stage = self.delivery_stage(&write.notice, code);
        if stage == "waiting"
            && receipt.notice_reason.is_none()
            && let MessageNotice::Direct {
                unoffered_node: Some(node),
                unoffered_window: Some(window),
                ..
            } = &write.notice
            && dispatch_node.is_none_or(|current| current == node)
            && self
                .connections
                .observed_direct_window_missing(node, window)
        {
            receipt.notice_reason = Some(azami_storage::messages::DIRECT_WINDOW_MISSING.into());
        }
        receipt.delivery_stage = Some(stage.into());
        receipt
    }

    fn wire_outcome(&self, outcome: MessageOutcome) -> Result<WireResult, ConnectError> {
        Ok(match outcome {
            MessageOutcome::Recorded(receipt) => {
                let node = match &receipt.notice {
                    MessageNotice::Direct { unoffered_node, .. } => unoffered_node.clone(),
                    _ => None,
                };
                WireResult::Recorded(Box::new(self.wire_write_receipt(*receipt, node.as_deref())))
            }
            MessageOutcome::Pending { remaining_ms } => {
                WireResult::Pending(Box::new(TeamMessagePending {
                    remaining_ms: remaining_ms.max(0) as u64,
                    ..Default::default()
                }))
            }
            MessageOutcome::NotRecorded => {
                return Err(message_error(MessageError::NotRecorded));
            }
            MessageOutcome::Unavailable => {
                return Err(message_error(MessageError::OutcomeUnavailable));
            }
        })
    }

    fn message_notice_fields(
        &self,
        notice: &MessageNotice,
        code: &'static str,
    ) -> (String, Option<String>) {
        let (state, mut reason) = notice_fields(code);
        if let MessageNotice::Direct {
            detail: Some(detail),
            ..
        } = notice
        {
            reason = Some((*detail).into());
        }
        (state, reason)
    }

    fn delivery_stage(&self, notice: &MessageNotice, code: &str) -> &'static str {
        if let MessageNotice::Direct {
            stage,
            awaiting_outcome,
            ..
        } = notice
        {
            return self.stage_with_live_offer(
                stage,
                awaiting_outcome
                    .as_ref()
                    .map(|(node, delivery)| (node.as_str(), delivery.as_str())),
            );
        }
        match code {
            "received" => "handed_off",
            "turn_started" => "started",
            "pending"
            | "retrying"
            | "retrying_codex_thread_missing"
            | "binding_changed"
            | "observation_unavailable"
            | "awaiting_first_turn" => "waiting",
            _ => "unknown",
        }
    }
    fn stage_with_live_offer<'a>(
        &self,
        stage: &'a str,
        awaiting_outcome: Option<(&str, &str)>,
    ) -> &'a str {
        awaiting_outcome
            .and_then(|(node, delivery)| self.connections.live_direct_stage(node, delivery))
            .unwrap_or(stage)
    }
}

fn wire_receipt(receipt: MessageReceipt) -> TeamMessageReceipt {
    let (source_team_id, source_member_id, operator_sender) = match receipt.source {
        MessageAuthor::Member(endpoint) => (endpoint.team.0, endpoint.member.0, false),
        MessageAuthor::Operator => (String::new(), String::new(), true),
    };
    TeamMessageReceipt {
        message_id: receipt.id,
        source_team_id,
        source_member_id,
        recipient_team_id: receipt.recipient.team.0,
        recipient_member_id: receipt.recipient.member.0,
        accepted_unix_ms: receipt.accepted_ms,
        operator_sender,
        ..Default::default()
    }
}

fn wire_item(record: MessageRead) -> TeamMessageItem {
    let mut receipt = wire_receipt(record.receipt);
    if record.awaiting_window_input {
        receipt.notice_state = "pending".into();
    }
    TeamMessageItem {
        receipt: receipt.into(),
        body: record.body,
        ..Default::default()
    }
}

fn invalid_input() -> ConnectError {
    ConnectError::invalid_argument("message_invalid_input")
}

pub(super) fn source_required() -> ConnectError {
    ConnectError::permission_denied("message_source_seat_required")
}

pub(super) fn message_error(error: MessageError) -> ConnectError {
    use azami_formation::message::MessageBodyError;
    match error {
        MessageError::Body(MessageBodyError::Blank) => {
            ConnectError::invalid_argument("message_body_blank")
        }
        MessageError::Body(MessageBodyError::TooLarge) => {
            ConnectError::invalid_argument("message_body_too_large")
        }
        MessageError::Encoding => ConnectError::invalid_argument("message_body_encoding"),
        MessageError::Secret => ConnectError::invalid_argument("ledger_contains_secret"),
        MessageError::Source => source_required(),
        MessageError::ObservationUnavailable => {
            ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
        }
        MessageError::DestinationUnavailable => crate::run_commands::recipient_unavailable(),
        MessageError::CrossTeamCoordinatorRequired => {
            ConnectError::failed_precondition("message_cross_team_coordinator_required")
        }
        MessageError::DestinationChanged => {
            ConnectError::failed_precondition("message_destination_changed")
        }
        MessageError::Conflict => ConnectError::failed_precondition("ledger_command_conflict"),
        MessageError::OutcomeUnavailable => {
            ConnectError::failed_precondition("message_outcome_unavailable")
        }
        MessageError::NotRecorded => ConnectError::failed_precondition("message_not_recorded"),
        MessageError::NotFound => ConnectError::not_found("message_not_found"),
        MessageError::FullIdRequired => ConnectError::not_found("message_full_id_required"),
        MessageError::BodyMissing => ConnectError::data_loss("message_body_missing"),
        MessageError::Page => ConnectError::invalid_argument("message_page_invalid"),
        MessageError::Capacity => ConnectError::resource_exhausted("message_capacity_exhausted"),
        MessageError::InvalidRecord | MessageError::Storage => registry_unavailable(),
        MessageError::CommitUnknown | MessageError::DeliveryCommitUnknown(_) => {
            ConnectError::failed_precondition("message_commit_unknown")
        }
    }
}
