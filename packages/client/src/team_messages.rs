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
    #[error("the live Message body is missing from the ledger")]
    BodyMissing,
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
    pub fn from_shared_read(error: ClientError) -> Self {
        if error == ClientError::MemberCredentialRejected {
            return Self::Source;
        }
        READ_REFUSALS
            .iter()
            .find(|(_, code, _, _)| *code == error.code())
            .map_or(Self::Connection(error), |&(_, _, _, failure)| failure)
    }
}

const READ_REFUSALS: &[(ErrorCode, &str, u8, MessageCallError)] = {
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
        (NotFound, "message_not_found", 5, Failure::NotFound),
        (DataLoss, "message_body_missing", 5, Failure::BodyMissing),
    ]
};

fn read_refusal(error: &ConnectError) -> Option<(ClientError, MessageCallError)> {
    READ_REFUSALS
        .iter()
        .find_map(|&(status, code, exit, failure)| {
            RunRejection::exact(error, status, code, exit).map(|rejection| (rejection, failure))
        })
}

pub(super) fn shared_read_rejection(error: &ConnectError) -> Option<ClientError> {
    read_refusal(error).map(|(rejection, _)| rejection)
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
    if let Some((_, failure)) = read_refusal(&error) {
        return failure;
    }
    match (error.code, error.message.as_deref()) {
        (ErrorCode::InvalidArgument, Some("message_body_blank")) => Failure::Blank,
        (ErrorCode::InvalidArgument, Some("message_body_too_large")) => Failure::TooLarge,
        (ErrorCode::InvalidArgument, Some("message_body_encoding")) => Failure::Encoding,
        (ErrorCode::InvalidArgument, Some("ledger_contains_secret")) => Failure::Secret,
        (ErrorCode::FailedPrecondition, Some("message_destination_unavailable")) => {
            Failure::DestinationUnavailable
        }
        (ErrorCode::FailedPrecondition, Some("message_destination_changed")) => {
            Failure::DestinationChanged
        }
        (ErrorCode::FailedPrecondition, Some("ledger_command_conflict")) => Failure::Conflict,
        (ErrorCode::FailedPrecondition, Some("message_commit_unknown")) => Failure::Unknown,
        (ErrorCode::ResourceExhausted, Some("message_capacity_exhausted")) => Failure::Capacity,
        (ErrorCode::ResourceExhausted, Some("message_rate_limited")) => Failure::Rate {
            retry_after_ms: rate_detail(&error),
        },
        (ErrorCode::Unimplemented, _) => ClientError::ProtocolIncompatible.into(),
        (ErrorCode::Unauthenticated, _) => Failure::Source,
        (ErrorCode::Internal, _) if !submit && response_interrupted(&error) => {
            ClientError::Unavailable.into()
        }
        _ => {
            let unsent =
                connect_failed_before_dispatch(&error) || ledger_reader_unavailable(&error);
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, response::Response, routing::post};

    #[tokio::test]
    async fn message_connection_refusal_is_a_proven_unsent_request() {
        use team_message_request::Action;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let worker =
            Client::new(&origin, 1_000, Credential::Worker("fixture-worker".into())).unwrap();
        let member =
            Client::new(&origin, 1_000, Credential::Member("fixture-member".into())).unwrap();
        for action in [
            Action::Prepare(Box::default()),
            Action::Submit(Box::default()),
            Action::Lookup(Box::default()),
        ] {
            let result = worker
                .team_message(
                    &member,
                    TeamMessageRequest {
                        action: Some(action),
                        ..Default::default()
                    },
                )
                .await;
            assert!(
                matches!(
                    result,
                    Err(MessageCallError::Connection(ClientError::Unavailable))
                ),
                "{result:?}"
            );
        }
    }

    #[tokio::test]
    async fn message_submit_does_not_repeat_when_the_reply_has_no_outcome() {
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let record = Arc::clone(&requests);
        let router = Router::new().route(
            "/azami.v1.WorkerService/TeamMessage",
            post(move || {
                let record = Arc::clone(&record);
                async move {
                    record.fetch_add(1, Ordering::Relaxed);
                    Response::builder()
                        .header("content-type", "application/proto")
                        .body(Body::empty())
                        .unwrap()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let worker =
            Client::new(&origin, 1_000, Credential::Worker("fixture-worker".into())).unwrap();
        let member =
            Client::new(&origin, 1_000, Credential::Member("fixture-member".into())).unwrap();
        let request = TeamMessageRequest {
            action: Some(team_message_request::Action::Submit(Box::new(
                SubmitTeamMessage {
                    command_id: "synthetic-command".into(),
                    body: b"synthetic body".to_vec(),
                    ..Default::default()
                },
            ))),
            ..Default::default()
        };
        assert!(matches!(
            worker.team_message(&member, request).await,
            Err(MessageCallError::Unknown)
        ));
        assert_eq!(requests.load(Ordering::Relaxed), 1);
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }

    #[test]
    fn missing_live_body_and_invisible_message_remain_distinct() {
        let client = Client::new(
            "http://127.0.0.1:1",
            1_000,
            Credential::Worker("fixture".into()),
        )
        .unwrap();
        for (error, missing_body) in [
            (ConnectError::data_loss("message_body_missing"), true),
            (ConnectError::not_found("message_not_found"), false),
        ] {
            let actual = classify(&client, error, false, false);
            assert!(if missing_body {
                matches!(actual, MessageCallError::BodyMissing)
            } else {
                matches!(actual, MessageCallError::NotFound)
            });
        }
    }
}
