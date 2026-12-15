//! Member-only access to private correspondence.

use azami_application::RunPrincipal;
use azami_formation::message::{MESSAGE_BODY_LIMIT, MessageRoute};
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
    LedgerError, MemberEntryQuery, MemberReadScope,
    messages::{MessageError, MessageOutcome, MessageRead, MessageReceipt, MessageWriteReceipt},
};

use super::*;

impl WorkerTransport {
    pub(super) async fn execute_team_message(
        &self,
        ctx: RequestContext,
        request: TeamMessageRequest,
    ) -> ServiceResult<TeamMessageResponse> {
        let action = request.action.ok_or_else(invalid_input)?;
        if let Action::Submit(submit) = &action
            && submit.body.len() > MESSAGE_BODY_LIMIT
        {
            return Err(ConnectError::invalid_argument("message_body_too_large"));
        }
        let (origin, worker_digest) = request_credential(&ctx)?;
        let mut headers = HeaderMap::new();
        let mut bearer = ctx
            .header(MESSAGE_MEMBER_AUTHORIZATION)
            .cloned()
            .ok_or_else(source_required)?;
        bearer.set_sensitive(true);
        headers.insert(header::AUTHORIZATION, bearer);
        let RunPrincipal::Member {
            run,
            member,
            role,
            binding,
        } = self
            .authenticate_member(&headers, false)
            .await
            .map_err(|failure| match failure {
                MemberAuthFailure::Unavailable => registry_unavailable(),
                _ => source_required(),
            })?
        else {
            return Err(source_required());
        };
        let seat = MemberBinding {
            node_id: binding.node_id.clone(),
            run_id: run.0.clone(),
            member_id: member.0.clone(),
            pane_id: binding.pane_id.clone(),
            session_id: binding.session_id.clone(),
        };
        let confirm = || {
            self.recheck_member_credential(&headers, &seat)
                .then_some(())
                .ok_or(LedgerError::SeatBindingChanged)
        };
        let query = MemberEntryQuery {
            binding: &binding,
            team: Some(&run),
            allow_ended_coordinator: false,
            infer_task: false,
        };
        let placement = self
            .storage
            .with_member_entry(query, (origin, &worker_digest), |placements| {
                confirm()?;
                placements
                    .into_iter()
                    .find(|entry| entry.seat.member == member && entry.seat.role == role)
                    .ok_or(LedgerError::SeatBindingChanged)
            })
            .await
            .map_err(|error| message_error(error.into()))?;
        let scope = MemberReadScope {
            placement: &placement,
            binding: &binding,
            credential: (origin, &worker_digest),
            confirm_live: &confirm,
        };
        let result = match action {
            Action::Prepare(request) => {
                let route = match request.destination {
                    Some(Destination::OwnCoordinator(true)) => MessageRoute::OwnCoordinator,
                    Some(Destination::CoordinatorTeamId(team)) if team_id(&team) => {
                        MessageRoute::TeamCoordinator(RunId(team))
                    }
                    Some(Destination::OwnMemberId(member)) if identifier(&member) => {
                        MessageRoute::OwnMember(MemberId(member))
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
                    source_team_id: run.0,
                    recipient_team_id: prepared.recipient.team.0,
                    recipient_member_id: prepared.recipient.member.0,
                    ..Default::default()
                }))
            }
            Action::Submit(request) => {
                if !identifier(&request.command_id) {
                    return Err(invalid_input());
                }
                let body = std::str::from_utf8(&request.body)
                    .map_err(|_| ConnectError::invalid_argument("message_body_encoding"))?;
                let result = self
                    .storage
                    .submit_message(scope, &request.command_id, body)
                    .await;
                if matches!(
                    result,
                    Err(MessageError::Body(_)
                        | MessageError::Secret
                        | MessageError::DestinationUnavailable
                        | MessageError::DestinationChanged
                        | MessageError::Rate { .. }
                        | MessageError::Capacity)
                ) && let Err(error) = self.storage.seal_message(scope, &request.command_id).await
                {
                    tracing::debug!(%error, "Message preparation could not be sealed");
                }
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
        Response::ok(TeamMessageResponse {
            result: Some(result),
            ..Default::default()
        })
    }

    async fn read_team_messages(
        &self,
        scope: MemberReadScope<'_>,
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
