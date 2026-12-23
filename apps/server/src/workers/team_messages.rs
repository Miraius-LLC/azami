//! Verified-seat access to private correspondence.

use azami_formation::{
    SeatBinding,
    message::{MESSAGE_BODY_LIMIT, MessageBodyError, MessagePlacement, MessageRoute},
};
use azami_protocol::{
    azami::v1::{
        CoordinatorAnnouncementReceipt, CoordinatorAnnouncementRecipient, ReadTeamMessage,
        SentTeamMessage, SentTeamMessagePage, TeamMessageItem, TeamMessagePage, TeamMessagePending,
        TeamMessageReceipt, TeamMessageResponse, execute_formation_entry_request::Command,
        prepare_team_message::Destination, team_message_request::Action,
        team_message_response::Result as WireResult,
    },
    formation_entry::Intent,
};
use azami_storage::{
    LedgerError,
    messages::{
        AnnouncementAudience, AnnouncementReceipt, AnnouncementScope, MessageAuthor,
        MessageDestination, MessageError, MessageNotice, MessageOutcome, MessageRead,
        MessageReceipt, MessageScope, MessageWriteReceipt,
    },
};
use sha2::{Digest as _, Sha256};

use super::{
    formation_entry::{OperatorEntry, PreparedEntry},
    *,
};

pub(super) fn message_destination(
    destination: Option<Destination>,
    audience: AnnouncementAudience<'_>,
) -> Result<MessageDestination<'_>, ConnectError> {
    match destination {
        Some(Destination::OwnCoordinator(true)) => Ok(MessageRoute::OwnCoordinator.into()),
        Some(Destination::AllCoordinators(true)) => {
            Ok(MessageDestination::AllCoordinators(audience))
        }
        Some(Destination::CoordinatorTeamId(team)) if team_id(&team) => {
            Ok(MessageRoute::TeamCoordinator(RunId(team)).into())
        }
        Some(Destination::CoordinatorTeamName(team)) => {
            let name = azami_formation::TeamName::try_from(team).map_err(|_| invalid_input())?;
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
    pub(super) fn announcement_seat_absent(&self, binding: &SeatBinding) -> bool {
        use crate::observations::PaneView;

        !binding.awaiting_session()
            && self
                .connections
                .with_active_projection(&binding.node_id, |_, projection| {
                    matches!(projection.pane(&binding.pane_id), PaneView::Current(pane)
                    if pane.observation.session.as_ref().is_some_and(|session| {
                        !session.continuity_only && session.session_id != binding.session_id
                    }))
                })
                .unwrap_or(false)
    }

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
                let legacy = |binding: &azami_formation::SeatBinding| {
                    self.connections
                        .uses_legacy_message_notice(&binding.node_id)
                };
                let receipt = if proof.request.announcement {
                    self.storage
                        .submit_direct_announcement(
                            AnnouncementScope::Member(scope),
                            &request.command_id,
                            &request.body,
                            consume,
                            &legacy,
                        )
                        .await
                        .map(MessageOutcome::Announcement)
                } else {
                    self.storage
                        .submit_direct_message(
                            scope,
                            &request.command_id,
                            &request.body,
                            consume,
                            &legacy,
                        )
                        .await
                        .map(MessageOutcome::Recorded)
                };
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

    pub(super) async fn execute_operator_message(
        &self,
        command: Command,
        proof: &OperatorEntry,
        token: &str,
        admission: Option<&crate::AdmittedRequest>,
    ) -> Result<TeamMessageResponse, ConnectError> {
        use azami_protocol::formation_entry::Route;

        let consume = || self.consume_operator_entry_proof(proof, token);
        let result = match command {
            Command::ReadMessage(request) if proof.request.route == Route::MessageRead => {
                if proof.request.payload_digest != Intent::MessageRead(&request).payload_digest() {
                    return Err(invalid_input());
                }
                let Some(Action::Lookup(lookup)) = request.action else {
                    return Err(invalid_input());
                };
                if !identifier(&lookup.command_id) {
                    return Err(invalid_input());
                }
                let outcome = self
                    .storage
                    .lookup_operator_announcement(&proof.operator, &lookup.command_id)
                    .await;
                consume().map_err(|error| message_error(error.into()))?;
                self.wire_outcome(outcome.map_err(message_error)?)?
            }
            Command::SubmitMessage(request) if proof.request.route == Route::MessageWrite => {
                validate_submit(&request, proof.request.command_id.as_deref(), |intent| {
                    (proof.request.payload_digest == intent.payload_digest())
                        .then_some(())
                        .ok_or_else(invalid_input)
                })?;
                let legacy = |binding: &azami_formation::SeatBinding| {
                    self.connections
                        .uses_legacy_message_notice(&binding.node_id)
                };
                let receipt = self
                    .storage
                    .submit_direct_announcement(
                        AnnouncementScope::Operator(&proof.operator),
                        &request.command_id,
                        &request.body,
                        consume,
                        &legacy,
                    )
                    .await
                    .map(MessageOutcome::Announcement);
                self.finish_message_delivery(receipt, admission).await?
            }
            _ => return Err(invalid_input()),
        };
        Ok(TeamMessageResponse {
            result: Some(result),
            ..Default::default()
        })
    }

    async fn read_message_action(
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
                            SentTeamMessage {
                                receipt: TeamMessageReceipt {
                                    message_id: item.message_id,
                                    source_team_id: scope.team.0.clone(),
                                    source_member_id: scope.member.0.clone(),
                                    recipient_team_id: item.recipient.team.0,
                                    recipient_member_id: item.recipient.member.0,
                                    accepted_unix_ms: item.accepted_ms,
                                    delivery_stage: Some(stage),
                                    notice_reason: item.reason,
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
    async fn finish_message_delivery(
        &self,
        receipt: Result<MessageOutcome, MessageError>,
        admission: Option<&crate::AdmittedRequest>,
    ) -> Result<WireResult, ConnectError> {
        let receipt =
            match receipt {
                Err(MessageError::DeliveryCommitUnknown(recipients)) => {
                    futures_util::future::join_all(recipients.iter().map(|recipient| {
                        self.push_admitted_direct_to(recipient, admission.cloned())
                    }))
                    .await;
                    return Err(message_error(MessageError::CommitUnknown));
                }
                other => other.map_err(message_error)?,
            };
        Ok(match receipt {
            MessageOutcome::Recorded(receipt) => {
                self.push_admitted_direct_to(&receipt.receipt.recipient, admission.cloned())
                    .await;
                WireResult::Recorded(Box::new(self.wire_write_receipt(receipt)))
            }
            MessageOutcome::Announcement(receipt) => {
                self.push_announcement(receipt, admission).await
            }
            other => return self.wire_outcome(other),
        })
    }

    async fn push_announcement(
        &self,
        receipt: AnnouncementReceipt,
        admission: Option<&crate::AdmittedRequest>,
    ) -> WireResult {
        futures_util::future::join_all(
            receipt
                .recipients
                .iter()
                .filter(|recipient| {
                    !matches!(recipient.notice, MessageNotice::State("not_registered"))
                })
                .map(|recipient| {
                    self.push_admitted_direct_to(&recipient.endpoint, admission.cloned())
                }),
        )
        .await;
        self.wire_announcement(receipt)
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

    fn wire_write_receipt(&self, write: MessageWriteReceipt) -> TeamMessageReceipt {
        let mut receipt = wire_receipt(write.receipt);
        let code = self.notice_code(&write.notice);
        (receipt.notice_state, receipt.notice_reason) =
            self.message_notice_fields(&write.notice, code);
        receipt.delivery_stage = Some(self.delivery_stage(&write.notice, code).into());
        receipt
    }

    fn wire_outcome(&self, outcome: MessageOutcome) -> Result<WireResult, ConnectError> {
        Ok(match outcome {
            MessageOutcome::Recorded(receipt) => {
                WireResult::Recorded(Box::new(self.wire_write_receipt(receipt)))
            }
            MessageOutcome::Announcement(receipt) => self.wire_announcement(receipt),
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

    fn wire_announcement(&self, receipt: AnnouncementReceipt) -> WireResult {
        WireResult::Announcement(Box::new(CoordinatorAnnouncementReceipt {
            command_id: Some(receipt.command_id),
            recipients: receipt
                .recipients
                .into_iter()
                .map(|recipient| {
                    let code = self.notice_code(&recipient.notice);
                    let (notice_state, notice_reason) =
                        self.message_notice_fields(&recipient.notice, code);
                    CoordinatorAnnouncementRecipient {
                        team_id: recipient.endpoint.team.0,
                        member_id: recipient.endpoint.member.0,
                        notice_state,
                        notice_reason,
                        delivery_stage: (code != "not_registered")
                            .then(|| self.delivery_stage(&recipient.notice, code).into()),
                        ..Default::default()
                    }
                })
                .collect(),
            skipped_unseated_teams: receipt.skipped_unseated_teams,
            ..Default::default()
        }))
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
        if awaiting_outcome.is_some_and(|(node, delivery)| {
            self.connections.has_unresolved_direct_offer(node, delivery)
        }) {
            "waiting"
        } else {
            stage
        }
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
    TeamMessageItem {
        receipt: wire_receipt(record.receipt).into(),
        body: record.body,
        ..Default::default()
    }
}

fn invalid_input() -> ConnectError {
    ConnectError::invalid_argument("message_invalid_input")
}

fn source_required() -> ConnectError {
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
        MessageError::DestinationUnavailable => {
            ConnectError::failed_precondition("message_destination_unavailable")
        }
        MessageError::CrossTeamCoordinatorRequired => {
            ConnectError::failed_precondition("message_cross_team_coordinator_required")
        }
        MessageError::DestinationChanged => {
            ConnectError::failed_precondition("message_destination_changed")
        }
        MessageError::AudienceLimit => ConnectError::failed_precondition("message_audience_limit"),
        MessageError::EmptyAudience(skipped_unseated_teams) => {
            let error = ConnectError::failed_precondition("message_audience_empty");
            if skipped_unseated_teams.is_empty() {
                error
            } else {
                error.with_detail(connectrpc::ErrorDetail::from_message(
                    "azami.v1.CoordinatorAnnouncementReceipt",
                    &CoordinatorAnnouncementReceipt {
                        skipped_unseated_teams,
                        ..Default::default()
                    },
                ))
            }
        }
        MessageError::AnnouncementExpired => {
            ConnectError::failed_precondition("message_announcement_expired")
        }
        MessageError::AnnouncementResponseTooLarge => {
            ConnectError::failed_precondition("message_announcement_response_too_large")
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
        MessageError::Storage => registry_unavailable(),
        MessageError::CommitUnknown | MessageError::DeliveryCommitUnknown(_) => {
            ConnectError::failed_precondition("message_commit_unknown")
        }
    }
}
