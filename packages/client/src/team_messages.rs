//! Typed access to the verified-seat Message RPC.

use azami_protocol::MESSAGE_MEMBER_AUTHORIZATION;

use super::*;
use azami_protocol::azami::v1::TeamMessageRefusal;
pub use azami_protocol::azami::v1::{
    LookupTeamMessage, PrepareTeamMessage, ReadTeamMessage, SubmitTeamMessage, TeamMessagePage,
    TeamMessageReceipt, TeamMessageRequest, TeamMessageResponse, prepare_team_message,
    team_message_request, team_message_response,
};

/// Redacted failures from a Message call.
#[derive(Debug, thiserror::Error)]
pub enum MessageCallError {
    #[error("invalid Message inputs")]
    InvalidInput,
    #[error("the Message body is blank")]
    Blank,
    #[error("the Message body is too large")]
    TooLarge,
    #[error("the Message body is not UTF-8")]
    Encoding,
    #[error("the Message body could not be read")]
    Unreadable,
    #[error("the Message contains a recognized credential")]
    Secret,
    #[error("a verified Member seat is required")]
    Source,
    #[error("the Message destination is unavailable")]
    DestinationUnavailable,
    #[error("the Message destination changed")]
    DestinationChanged,
    #[error("the Command ID conflicts with the recorded intent")]
    Conflict,
    #[error("the Message write outcome is unknown")]
    Unknown,
    #[error("the Message outcome is unavailable")]
    OutcomeUnavailable,
    #[error("the Message is not available to this reader")]
    NotFound,
    #[error("the Message page cursor is invalid")]
    Page,
    #[error("the Message rate limit was reached")]
    Rate { retry_after_ms: Option<u64> },
    #[error("the Message capacity limit was reached")]
    Capacity,
    #[error("the Message outcome is pending")]
    Pending { remaining_ms: u64 },
    #[error(transparent)]
    Connection(#[from] ClientError),
}

impl Client {
    /// Execute one Message request with Worker and independent Member authority.
    ///
    /// # Errors
    /// Returns a redacted failure. The client never repeats a submission.
    pub async fn team_message(
        &self,
        member: &Client,
        request: TeamMessageRequest,
    ) -> Result<team_message_response::Result, MessageCallError> {
        if !matches!(self.credential, Credential::Worker(_))
            || !matches!(member.credential, Credential::Member(_))
            || self.origin != member.origin
        {
            return Err(MessageCallError::Source);
        }
        let submit = matches!(
            request.action,
            Some(team_message_request::Action::Submit(_))
        );
        let deadline = deadline_after(self.unary_budget)?;
        let (transport, config, bearer) = self.prepare()?;
        let response_failed = Arc::new(AtomicBool::new(false));
        let transport =
            transport.observe_body(BodyObservation::Error(Arc::clone(&response_failed)));
        let options = call_options(&bearer, deadline)?.with_header(
            MESSAGE_MEMBER_AUTHORIZATION,
            member.credential.bearer_header()?,
        );
        let client = WorkerServiceClient::new(transport, config);
        let response = timeout_at(deadline, client.team_message_with_options(request, options))
            .await
            .map_err(|_| {
                if submit {
                    MessageCallError::Unknown
                } else {
                    ClientError::DeadlineExceeded.into()
                }
            })?
            .map_err(|error| {
                classify(self, error, submit, response_failed.load(Ordering::Relaxed))
            })?;
        let (_, body, _) = response.into_owned_parts();
        body.result.ok_or(if submit {
            MessageCallError::Unknown
        } else {
            ClientError::ProtocolIncompatible.into()
        })
    }
}

fn classify(
    client: &Client,
    error: ConnectError,
    submit: bool,
    response_failed: bool,
) -> MessageCallError {
    use MessageCallError as Failure;
    match (error.code, error.message.as_deref()) {
        (ErrorCode::InvalidArgument, Some("message_invalid_input")) => Failure::InvalidInput,
        (ErrorCode::InvalidArgument, Some("message_body_blank")) => Failure::Blank,
        (ErrorCode::InvalidArgument, Some("message_body_too_large")) => Failure::TooLarge,
        (ErrorCode::InvalidArgument, Some("message_body_encoding")) => Failure::Encoding,
        (ErrorCode::InvalidArgument, Some("ledger_contains_secret")) => Failure::Secret,
        (ErrorCode::PermissionDenied, Some("message_source_seat_required")) => Failure::Source,
        (ErrorCode::FailedPrecondition, Some("message_destination_unavailable")) => {
            Failure::DestinationUnavailable
        }
        (ErrorCode::FailedPrecondition, Some("message_destination_changed")) => {
            Failure::DestinationChanged
        }
        (ErrorCode::FailedPrecondition, Some("ledger_command_conflict")) => Failure::Conflict,
        (ErrorCode::FailedPrecondition, Some("message_commit_unknown")) => Failure::Unknown,
        (ErrorCode::FailedPrecondition, Some("message_outcome_unavailable")) => {
            Failure::OutcomeUnavailable
        }
        (ErrorCode::NotFound, Some("message_not_found")) => Failure::NotFound,
        (ErrorCode::InvalidArgument, Some("message_page_invalid")) => Failure::Page,
        (ErrorCode::ResourceExhausted, Some("message_capacity_exhausted")) => Failure::Capacity,
        (ErrorCode::ResourceExhausted, Some("message_rate_limited")) => Failure::Rate {
            retry_after_ms: rate_detail(&error),
        },
        (ErrorCode::Unimplemented, _) => ClientError::ProtocolIncompatible.into(),
        (ErrorCode::Unauthenticated, _) => Failure::Source,
        _ => {
            let unsent = connect_failed_before_dispatch(&error);
            let failure = client.classify_rpc_error(error);
            if submit
                && !unsent
                && (response_failed
                    || failure.retry_safe()
                    || matches!(
                        failure,
                        ClientError::ServerErrorUnknown | ClientError::OutcomeUnknown
                    ))
            {
                Failure::Unknown
            } else {
                failure.into()
            }
        }
    }
}

fn rate_detail(error: &ConnectError) -> Option<u64> {
    error.details.iter().find_map(|detail| {
        if detail.type_url != TeamMessageRefusal::FULL_NAME
            && detail.type_url != TeamMessageRefusal::TYPE_URL
        {
            return None;
        }
        let value = detail.value.as_ref()?;
        let bytes = STANDARD_NO_PAD
            .decode(value)
            .or_else(|_| STANDARD.decode(value))
            .ok()?;
        Some(
            TeamMessageRefusal::decode_from_slice(&bytes)
                .ok()?
                .retry_after_ms,
        )
    })
}
