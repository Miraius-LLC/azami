//! Member-only access to private correspondence.

use azami_formation::message::MessageRoute;
use azami_protocol::{
    MESSAGE_MEMBER_AUTHORIZATION,
    azami::v1::{
        ReadTeamMessage, TeamMessageItem, TeamMessagePage, TeamMessagePending, TeamMessagePrepared,
        TeamMessageReceipt, TeamMessageRefusal, TeamMessageRequest, TeamMessageResponse,
        prepare_team_message::Destination, team_message_request::Action,
        team_message_response::Result as WireResult,
    },
};
use azami_storage::{
    LedgerError,
    messages::{
        MessageDestination, MessageError, MessageOutcome, MessageRead, MessageReceipt,
        MessageScope, MessageWriteReceipt,
    },
};

use super::formation_entry::PreparedEntry;
use super::*;

impl WorkerTransport {
    pub(super) async fn execute_team_message(
        &self,
        ctx: RequestContext,
        request: TeamMessageRequest,
    ) -> ServiceResult<TeamMessageResponse> {
        let action = request.action.ok_or_else(invalid_input)?;
        if matches!(action, Action::Read(_)) {
            return Err(invalid_input());
        }
        let (origin, worker_digest) = request_credential(&ctx)?;
        let mut headers = HeaderMap::new();
        let mut bearer = ctx
            .header(MESSAGE_MEMBER_AUTHORIZATION)
            .cloned()
            .ok_or_else(source_required)?;
        bearer.set_sensitive(true);
        headers.insert(header::AUTHORIZATION, bearer);
        let token = crate::bearer_token(&headers)
            .map(SecretString::from)
            .ok_or_else(source_required)?;
        let seat = self
            .members
            .lock()
            .expect("Member credentials mutex")
            .binding(&token, std::time::Instant::now())
            .ok_or_else(source_required)?;
        let run = RunId(seat.run_id.clone());
        let member = MemberId(seat.member_id.clone());
        let binding = azami_formation::SeatBinding {
            node_id: seat.node_id.clone(),
            pane_id: seat.pane_id.clone(),
            session_id: seat.session_id.clone(),
        };
        let confirm = |_: &azami_formation::message::MessagePlacement| {
            self.member_credential_is_current(&token, &seat)
                .then_some(())
                .ok_or(LedgerError::SeatBindingChanged)
        };
        let scope = MessageScope {
            team: &run,
            member: &member,
            binding: &binding,
            credential: (origin, &worker_digest),
            confirm_live: &confirm,
        };
        self.message_action(scope, action).await.map(Response::new)
    }

    pub(super) async fn read_prepared_message(
        &self,
        proof: &PreparedEntry,
        request: TeamMessageRequest,
    ) -> Result<TeamMessageResponse, ConnectError> {
        let [placement] = proof.placements.as_slice() else {
            return Err(source_required());
        };
        let action = request
            .action
            .filter(|action| matches!(action, Action::Read(_) | Action::Lookup(_)))
            .ok_or_else(invalid_input)?;
        let confirm = |current: &azami_formation::message::MessagePlacement| {
            if current.epoch != placement.event_id {
                return Err(LedgerError::SeatBindingChanged);
            }
            self.confirm_entry_live(proof)
        };
        self.message_action(
            MessageScope {
                team: &placement.seat.run,
                member: &placement.seat.member,
                binding: &proof.binding,
                credential: (&proof.origin, &proof.worker_digest),
                confirm_live: &confirm,
            },
            action,
        )
        .await
    }

    async fn message_action(
        &self,
        scope: MessageScope<'_>,
        action: Action,
    ) -> Result<TeamMessageResponse, ConnectError> {
        let result = match action {
            Action::Prepare(request) => {
                let route = match request.destination {
                    Some(Destination::OwnCoordinator(true)) => MessageRoute::OwnCoordinator.into(),
                    Some(Destination::CoordinatorTeamId(team)) if team_id(&team) => {
                        MessageRoute::TeamCoordinator(RunId(team)).into()
                    }
                    Some(Destination::CoordinatorTeamName(team)) => {
                        let name = azami_formation::TeamName::try_from(team)
                            .map_err(|_| invalid_input())?;
                        MessageDestination::TeamName(name)
                    }
                    Some(Destination::OwnMemberId(member)) if identifier(&member) => {
                        MessageRoute::OwnMember(MemberId(member)).into()
                    }
                    _ => return Err(invalid_input()),
                };
                let digest = request
                    .body_sha256
                    .as_slice()
                    .try_into()
                    .map_err(|_| invalid_input())?;
                let prepared = self
                    .storage
                    .prepare_message(scope, route, digest)
                    .await
                    .map_err(message_error)?;
                WireResult::Prepared(Box::new(TeamMessagePrepared {
                    command_id: prepared.command_id,
                    source_team_id: scope.team.0.clone(),
                    recipient_team_id: prepared.recipient.team.0,
                    recipient_member_id: prepared.recipient.member.0,
                    ..Default::default()
                }))
            }
            Action::Submit(request) => {
                if !identifier(&request.command_id) {
                    return Err(invalid_input());
                }
                let result = self
                    .storage
                    .submit_message(scope, &request.command_id, &request.body)
                    .await;
                WireResult::Recorded(Box::new(wire_write_receipt(result.map_err(message_error)?)))
            }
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
        Ok(TeamMessageResponse {
            result: Some(result),
            ..Default::default()
        })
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

fn message_error(error: MessageError) -> ConnectError {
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
