//! Typed failures for verified-seat Message commands.

use super::*;
use azami_protocol::azami::v1::TeamMessageRefusal;
pub use azami_protocol::azami::v1::{
    CoordinatorAnnouncementReceipt, ListSentTeamMessages, LookupTeamMessage, PrepareTeamMessage,
    ReadTeamMessage, SentTeamMessage, SentTeamMessagePage, SubmitTeamMessage, TeamMessagePage,
    TeamMessageReceipt, TeamMessageRequest, TeamMessageResponse, prepare_team_message,
    team_message_request, team_message_response,
};

/// Redacted failures from a Message call.
#[derive(Clone, Copy, Debug, thiserror::Error)]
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
    #[error("only a coordinator can message another Team")]
    CrossTeamCoordinatorRequired,
    #[error("the Message destination changed")]
    DestinationChanged,
    #[error("the announcement audience exceeds the limit")]
    AudienceLimit,
    #[error("no eligible coordinator can receive the announcement")]
    EmptyAudience,
    #[error("the announcement preparation expired and was closed")]
    AnnouncementExpired,
    #[error("the announcement receipt is too large for the transport")]
    AnnouncementResponseTooLarge,
    #[error("the Command ID conflicts with the recorded intent")]
    Conflict,
    #[error("the Message write outcome is unknown")]
    Unknown,
    #[error("the Message outcome is unavailable")]
    OutcomeUnavailable,
    #[error("the Message was not recorded")]
    NotRecorded,
    #[error("the Message is not available to this reader")]
    NotFound,
    #[error("use the full Message ID")]
    FullIdRequired,
    #[error("the live Message body is missing from the ledger")]
    BodyMissing,
    #[error("this Server does not support listing sent Messages yet")]
    SentListUnsupported,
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

impl MessageCallError {
    /// Recover the typed Message refusal classified by shared entry.
    #[must_use]
    pub fn from_shared(error: ClientError) -> Self {
        if error == ClientError::MemberCredentialRejected {
            return Self::Source;
        }
        if let ClientError::MessageRateLimited(retry_after_ms) = error {
            return Self::Rate { retry_after_ms };
        }
        if error == ClientError::OutcomeUnknown {
            return Self::Unknown;
        }
        REFUSALS
            .iter()
            .find(|(_, code, _, _)| *code == error.code())
            .map_or(Self::Connection(error), |&(_, _, _, failure)| failure)
    }
}

const REFUSALS: &[(ErrorCode, &str, u8, MessageCallError)] = {
    use ErrorCode::*;
    use MessageCallError as Failure;
    &[
        (
            InvalidArgument,
            "message_invalid_input",
            2,
            Failure::InvalidInput,
        ),
        (InvalidArgument, "message_page_invalid", 2, Failure::Page),
        (
            PermissionDenied,
            "message_source_seat_required",
            6,
            Failure::Source,
        ),
        (
            FailedPrecondition,
            "message_outcome_unavailable",
            9,
            Failure::OutcomeUnavailable,
        ),
        (
            FailedPrecondition,
            "message_announcement_response_too_large",
            5,
            Failure::AnnouncementResponseTooLarge,
        ),
        (
            FailedPrecondition,
            "message_not_recorded",
            5,
            Failure::NotRecorded,
        ),
        (NotFound, "message_not_found", 5, Failure::NotFound),
        (
            NotFound,
            "message_full_id_required",
            5,
            Failure::FullIdRequired,
        ),
        (DataLoss, "message_body_missing", 5, Failure::BodyMissing),
        (InvalidArgument, "message_body_blank", 2, Failure::Blank),
        (
            InvalidArgument,
            "message_body_too_large",
            2,
            Failure::TooLarge,
        ),
        (
            InvalidArgument,
            "message_body_encoding",
            2,
            Failure::Encoding,
        ),
        (
            InvalidArgument,
            "ledger_contains_secret",
            2,
            Failure::Secret,
        ),
        (
            FailedPrecondition,
            "message_destination_unavailable",
            5,
            Failure::DestinationUnavailable,
        ),
        (
            FailedPrecondition,
            "message_cross_team_coordinator_required",
            5,
            Failure::CrossTeamCoordinatorRequired,
        ),
        (
            FailedPrecondition,
            "message_destination_changed",
            5,
            Failure::DestinationChanged,
        ),
        (
            FailedPrecondition,
            "message_audience_limit",
            5,
            Failure::AudienceLimit,
        ),
        (
            FailedPrecondition,
            "message_audience_empty",
            5,
            Failure::EmptyAudience,
        ),
        (
            FailedPrecondition,
            "message_announcement_expired",
            5,
            Failure::AnnouncementExpired,
        ),
        (
            FailedPrecondition,
            "ledger_command_conflict",
            5,
            Failure::Conflict,
        ),
        (
            ResourceExhausted,
            "message_capacity_exhausted",
            5,
            Failure::Capacity,
        ),
    ]
};

pub(super) fn shared_rejection(error: &ConnectError) -> Option<ClientError> {
    match (error.code, error.message.as_deref()) {
        (ErrorCode::FailedPrecondition, Some("message_commit_unknown")) => {
            Some(ClientError::OutcomeUnknown)
        }
        (ErrorCode::ResourceExhausted, Some("message_rate_limited")) => {
            Some(ClientError::MessageRateLimited(rate_detail(error)))
        }
        _ => REFUSALS
            .iter()
            .find_map(|&(status, code, exit, _)| RunRejection::exact(error, status, code, exit)),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_live_body_and_invisible_message_remain_distinct() {
        for (error, missing_body) in [
            (ConnectError::data_loss("message_body_missing"), true),
            (ConnectError::not_found("message_not_found"), false),
        ] {
            let actual = MessageCallError::from_shared(shared_rejection(&error).unwrap());
            assert!(if missing_body {
                matches!(actual, MessageCallError::BodyMissing)
            } else {
                matches!(actual, MessageCallError::NotFound)
            });
        }
    }
}
