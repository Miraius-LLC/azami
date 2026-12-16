//! Verified-seat access to private correspondence.

use azami_formation::message::{
    MESSAGE_BODY_LIMIT, MessageBodyError, MessagePlacement, MessageRoute,
};
use azami_protocol::{
    azami::v1::{
        ReadTeamMessage, TeamMessageItem, TeamMessagePage, TeamMessagePending, TeamMessageReceipt,
        TeamMessageRefusal, TeamMessageResponse, execute_formation_entry_request::Command,
        prepare_team_message::Destination, team_message_request::Action,
        team_message_response::Result as WireResult,
    },
    formation_entry::Intent,
};
use azami_storage::{
    LedgerError,
    messages::{
        MessageDestination, MessageError, MessageOutcome, MessageRead, MessageReceipt,
        MessageScope, MessageWriteReceipt,
    },
};
use sha2::{Digest as _, Sha256};

use super::{formation_entry::PreparedEntry, *};

pub(super) fn message_destination(
    destination: Option<Destination>,
) -> Result<MessageDestination, ConnectError> {
    match destination {
        Some(Destination::OwnCoordinator(true)) => Ok(MessageRoute::OwnCoordinator.into()),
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
        _ => Err(invalid_input()),
    }
}

impl WorkerTransport {
    pub(super) async fn execute_prepared_message(
        &self,
        command: Command,
        proof: &PreparedEntry,
        token: &str,
    ) -> Result<TeamMessageResponse, ConnectError> {
        let [placement] = proof.placements.as_slice() else {
            return Err(source_required());
        };
        let confirm = |current: &MessagePlacement| {
            if current.epoch != placement.event_id {
                return Err(LedgerError::SeatBindingChanged);
            }
            self.confirm_entry_live(proof)
        };
        let scope = MessageScope {
            team: &placement.seat.run,
            member: &placement.seat.member,
            binding: &proof.binding,
            credential: (&proof.origin, &proof.worker_digest),
            confirm_live: &confirm,
        };
        let consume = || {
            self.consume_entry_proof(proof, token)
                .map_err(|_| LedgerError::SeatBindingChanged)
        };
        let result = match command {
            Command::ReadMessage(request) => {
                proof.check_payload(Intent::MessageRead(&request))?;
                let result = match request.action {
                    Some(action) => self.read_message_action(scope, action).await,
                    None => Err(invalid_input()),
                };
                consume().map_err(|error| message_error(error.into()))?;
                result?
            }
            Command::SubmitMessage(request) => {
                if request.body.len() > MESSAGE_BODY_LIMIT {
                    return Err(message_error(MessageBodyError::TooLarge.into()));
                }
                proof.check_payload(Intent::MessageWrite(Sha256::digest(&request.body).into()))?;
                if proof.request.command_id.as_deref() != Some(request.command_id.as_str()) {
                    return Err(invalid_input());
                }
                let receipt = self
                    .storage
                    .submit_entry_message(scope, &request.command_id, &request.body, consume)
                    .await;
                if matches!(&receipt, Err(MessageError::Source)) {
                    // Source verification can fail before the writer spends the proof.
                    let _ = consume();
                }
                WireResult::Recorded(Box::new(wire_write_receipt(
                    receipt.map_err(message_error)?,
                )))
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
                match self
                    .storage
                    .lookup_message(scope, &request.command_id)
                    .await
                    .map_err(message_error)?
                {
                    MessageOutcome::Recorded(receipt) => {
                        WireResult::Recorded(Box::new(wire_write_receipt(receipt)))
                    }
                    MessageOutcome::Pending { remaining_ms } => {
                        WireResult::Pending(Box::new(TeamMessagePending {
                            remaining_ms: remaining_ms.max(0) as u64,
                            ..Default::default()
                        }))
                    }
                    MessageOutcome::Unavailable => {
                        return Err(message_error(MessageError::OutcomeUnavailable));
                    }
                }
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

fn wire_write_receipt(write: MessageWriteReceipt) -> TeamMessageReceipt {
    let mut receipt = wire_receipt(write.receipt);
    receipt.notice_state = write.notice_state.into();
    receipt
}

fn wire_receipt(receipt: MessageReceipt) -> TeamMessageReceipt {
    TeamMessageReceipt {
        message_id: receipt.id,
        source_team_id: receipt.source.team.0,
        source_member_id: receipt.source.member.0,
        recipient_team_id: receipt.recipient.team.0,
        recipient_member_id: receipt.recipient.member.0,
        accepted_unix_ms: receipt.accepted_ms,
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
        MessageError::DestinationUnavailable => {
            ConnectError::failed_precondition("message_destination_unavailable")
        }
        MessageError::DestinationChanged => {
            ConnectError::failed_precondition("message_destination_changed")
        }
        MessageError::Conflict => ConnectError::failed_precondition("ledger_command_conflict"),
        MessageError::OutcomeUnavailable => {
            ConnectError::failed_precondition("message_outcome_unavailable")
        }
        MessageError::NotFound => ConnectError::not_found("message_not_found"),
        MessageError::BodyMissing => ConnectError::data_loss("message_body_missing"),
        MessageError::Page => ConnectError::invalid_argument("message_page_invalid"),
        MessageError::Rate { retry_after_ms } => ConnectError::resource_exhausted(
            "message_rate_limited",
        )
        .with_detail(ErrorDetail::from_message(
            "azami.v1.TeamMessageRefusal",
            &TeamMessageRefusal {
                retry_after_ms: retry_after_ms.max(0) as u64,
                ..Default::default()
            },
        )),
        MessageError::Capacity => ConnectError::resource_exhausted("message_capacity_exhausted"),
        MessageError::Storage => registry_unavailable(),
        MessageError::CommitUnknown => ConnectError::failed_precondition("message_commit_unknown"),
    }
}
