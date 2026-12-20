//! Capability-gated enrollment at one verified HTTPS origin.

pub use azami_protocol::azami::v1::{
    CancelCodeEnrollmentByOperatorRequest, CodeEnrollmentApprovalStatusRequest,
    CodeEnrollmentAttempt, CodeEnrollmentBearerProof, CodeEnrollmentCandidate,
    CodeEnrollmentEffect, CodeEnrollmentPreview, CodeEnrollmentProofRequest,
    CompleteCodeEnrollmentRequest, DecideCodeEnrollmentRequest, EnrollmentScope,
    PreviewCodeEnrollmentRequest, StartCodeEnrollmentRequest, code_enrollment_attempt::State,
    code_enrollment_proof_request::Attempt as AttemptLookup,
    code_enrollment_rejection::Code as Refusal, decide_code_enrollment_request::Decision,
};

use std::time::Duration;

use azami_protocol::{
    CODE_ENROLLMENT_CAPABILITY, ENROLLMENT_CAPABILITY, WORKER_ENROLLMENT_INSPECTION_CAPABILITY,
    azami::v1::{
        CodeEnrollmentRejection, CodeEnrollmentResponse, CodeEnrollmentServiceClient,
        HandshakeRequest, HandshakeServiceClient, PeerCompatibility, code_enrollment_response,
        preview_code_enrollment_response, start_code_enrollment_response,
    },
};
use connectrpc::{
    ConnectError, ErrorCode,
    client::{CallOptions, ClientConfig},
};
use http::{HeaderValue, header::AUTHORIZATION};
use secrecy::SecretString;
use thiserror::Error;
use tokio::time::timeout_at;

use crate::{
    CaCertificates, ClientError, Credential, HIGHEST_WIRE_VERSION, MINIMUM_WIRE_VERSION,
    OriginTransport, RecoveryAction, connect_failed_before_dispatch, deadline_after,
    negotiated_version, transport_failure, validate_origin,
};

/// One negotiated short-code operation failed. Raw RPC text is never retained.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum CodeEnrollmentError {
    #[error("the server does not advertise short-code enrollment")]
    Unsupported,
    #[error("the server refused code enrollment ({reason:?})")]
    Refused {
        reason: Refusal,
        retry_after_ms: Option<u64>,
    },
    #[error(transparent)]
    Connection(#[from] ClientError),
}

impl CodeEnrollmentError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unsupported => "code_enrollment_unsupported",
            Self::Refused { reason, .. } => match reason {
                Refusal::InvalidRequest => "code_enrollment_invalid_request",
                Refusal::LookupRejected => "code_enrollment_lookup_rejected",
                Refusal::RequesterProofRejected => "code_enrollment_requester_proof_rejected",
                Refusal::CandidateProofRejected => "code_enrollment_candidate_proof_rejected",
                Refusal::AuthorityRejected => "code_enrollment_authority_rejected",
                Refusal::IntentConflict => "code_enrollment_intent_conflict",
                Refusal::Capacity => "code_enrollment_capacity",
                Refusal::SlowDown => "code_enrollment_slow_down",
                Refusal::RetryAllocation => "code_enrollment_retry_allocation",
                Refusal::RegistryUnavailable => "code_enrollment_registry_unavailable",
                Refusal::Unspecified => "client_protocol_incompatible",
            },
            Self::Connection(error) => error.code(),
        }
    }

    pub fn retry_after_ms(self) -> Option<u64> {
        match self {
            Self::Refused { retry_after_ms, .. } => retry_after_ms,
            _ => None,
        }
    }

    pub fn retry_safe(self) -> bool {
        match self {
            Self::Refused { reason, .. } => matches!(
                reason,
                Refusal::Capacity | Refusal::SlowDown | Refusal::RetryAllocation
            ),
            Self::Unsupported => false,
            Self::Connection(error) => error.retry_safe(),
        }
    }

    pub fn next_action(self) -> RecoveryAction {
        match self {
            Self::Unsupported => RecoveryAction::CheckVersion,
            Self::Connection(error) => error.next_action(),
            error if error.retry_safe() => RecoveryAction::RetrySameOperation,
            Self::Refused { .. } => RecoveryAction::InspectOutcome,
        }
    }

    pub fn exit_code(self) -> u8 {
        match self {
            Self::Unsupported => ClientError::ProtocolIncompatible.exit_code(),
            Self::Refused {
                reason: Refusal::InvalidRequest,
                ..
            } => 2,
            Self::Refused {
                reason: Refusal::AuthorityRejected,
                ..
            } => 6,
            Self::Refused { .. } => 5,
            Self::Connection(error) => error.exit_code(),
        }
    }
}

/// The outcome of Start, with initiator-only display values protected from Debug output.
#[derive(Debug)]
pub struct StartedEnrollment {
    pub attempt: CodeEnrollmentAttempt,
    pub code: Option<SecretString>,
    pub verification_phrase: Option<SecretString>,
}

/// Short-code client fixed to one origin. There is no implicit credential or legacy fallback.
pub struct CodeEnrollmentClient {
    origin: String,
    transport: OriginTransport,
    config: ClientConfig,
    budget: Duration,
    worker_inspection_required: bool,
}

impl CodeEnrollmentClient {
    /// Construct a client for an exact canonical HTTPS origin using the shared TLS transport.
    pub fn new(origin: &str, unary_deadline_ms: u64) -> Result<Self, CodeEnrollmentError> {
        let origin = azami_origin::parse(origin).map_err(|_| ClientError::EndpointRejected)?;
        let url = origin.into_url();
        if url.scheme() != "https" {
            return Err(ClientError::EndpointRejected.into());
        }
        if unary_deadline_ms == 0 {
            return Err(ClientError::InvalidConfiguration.into());
        }
        let origin = url.origin().ascii_serialization();
        let config = ClientConfig::new(validate_origin(&origin)?);
        Ok(Self {
            origin,
            transport: OriginTransport::new(None)?,
            config,
            budget: Duration::from_millis(unary_deadline_ms),
            worker_inspection_required: false,
        })
    }

    /// Use the deployment roots resolved for this client's exact HTTPS origin.
    pub fn with_private_ca(mut self, ca: CaCertificates) -> Result<Self, CodeEnrollmentError> {
        self.transport = OriginTransport::new(Some(&ca.roots))?;
        Ok(self)
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// Start or recover the original immutable attempt. Pass a Worker credential only
    /// for an explicit Node replacement requiring continuity proof.
    pub async fn start(
        &self,
        request: StartCodeEnrollmentRequest,
        replacement_worker: Option<&SecretString>,
    ) -> Result<StartedEnrollment, CodeEnrollmentError> {
        let bearer = replacement_worker
            .map(|secret| Credential::Worker(secret.clone()).bearer_header())
            .transpose()?;
        let reply = self
            .call(bearer, true, async |client, options| {
                client.start_with_options(request, options).await
            })
            .await?
            .into_owned();
        match reply.outcome {
            Some(start_code_enrollment_response::Outcome::Started(started)) => {
                let attempt = self
                    .attempt(started.attempt.into_option())
                    .map_err(|_| ClientError::OutcomeUnknown)?;
                Ok(StartedEnrollment {
                    attempt,
                    code: started.code.map(SecretString::from),
                    verification_phrase: started.verification_phrase.map(SecretString::from),
                })
            }
            Some(start_code_enrollment_response::Outcome::Rejection(rejection)) => {
                Err(refusal(&rejection))
            }
            None => Err(ClientError::OutcomeUnknown.into()),
        }
    }

    /// Check a pending attempt using the requester proof.
    pub async fn poll(
        &self,
        proof: CodeEnrollmentProofRequest,
    ) -> Result<CodeEnrollmentAttempt, CodeEnrollmentError> {
        let reply = self
            .call(None, false, async |client, options| {
                client.poll_with_options(proof, options).await
            })
            .await?;
        self.outcome(reply.into_owned(), ClientError::ProtocolIncompatible)
    }

    /// Read an approved attempt through its separate recovery budget.
    pub async fn resume(
        &self,
        proof: CodeEnrollmentProofRequest,
    ) -> Result<CodeEnrollmentAttempt, CodeEnrollmentError> {
        let reply = self
            .call(None, false, async |client, options| {
                client.resume_with_options(proof, options).await
            })
            .await?;
        self.outcome(reply.into_owned(), ClientError::ProtocolIncompatible)
    }

    /// Get the exact approval handle and effects without disclosing the expected phrase.
    pub async fn preview(
        &self,
        operator: &SecretString,
        request: PreviewCodeEnrollmentRequest,
    ) -> Result<CodeEnrollmentPreview, CodeEnrollmentError> {
        let bearer = Credential::Client(operator.clone()).bearer_header()?;
        let reply = self
            .call(Some(bearer), false, async |client, options| {
                client.preview_with_options(request, options).await
            })
            .await?
            .into_owned();
        match reply.outcome {
            Some(preview_code_enrollment_response::Outcome::Preview(preview)) => {
                let attempt = self.attempt(preview.attempt.into_option())?;
                Ok(CodeEnrollmentPreview {
                    attempt: attempt.into(),
                    ..*preview
                })
            }
            Some(preview_code_enrollment_response::Outcome::Rejection(rejection)) => {
                Err(refusal(&rejection))
            }
            None => Err(ClientError::ProtocolIncompatible.into()),
        }
    }

    /// Submit a reviewed approval or denial using the original handle.
    pub async fn decide(
        &self,
        operator: &SecretString,
        request: DecideCodeEnrollmentRequest,
    ) -> Result<CodeEnrollmentAttempt, CodeEnrollmentError> {
        let bearer = Credential::Client(operator.clone()).bearer_header()?;
        let reply = self
            .call(Some(bearer), true, async |client, options| {
                client.decide_with_options(request, options).await
            })
            .await?;
        self.outcome(reply.into_owned(), ClientError::OutcomeUnknown)
    }

    /// Resolve a lost approval response using the original approval handle.
    pub async fn approval_status(
        &self,
        operator: &SecretString,
        request: CodeEnrollmentApprovalStatusRequest,
    ) -> Result<CodeEnrollmentAttempt, CodeEnrollmentError> {
        let bearer = Credential::Client(operator.clone()).bearer_header()?;
        let reply = self
            .call(Some(bearer), false, async |client, options| {
                client.approval_status_with_options(request, options).await
            })
            .await?;
        self.outcome(reply.into_owned(), ClientError::ProtocolIncompatible)
    }

    /// Submit all requested scope proofs in one call after verifying local staging.
    pub async fn complete(
        &self,
        request: CompleteCodeEnrollmentRequest,
    ) -> Result<CodeEnrollmentAttempt, CodeEnrollmentError> {
        let reply = self
            .call(None, true, async |client, options| {
                client.complete_with_options(request, options).await
            })
            .await?;
        self.outcome(reply.into_owned(), ClientError::OutcomeUnknown)
    }

    /// Cancel the identified attempt using the requester proof.
    pub async fn cancel(
        &self,
        proof: CodeEnrollmentProofRequest,
    ) -> Result<CodeEnrollmentAttempt, CodeEnrollmentError> {
        let reply = self
            .call(None, true, async |client, options| {
                client.cancel_with_options(proof, options).await
            })
            .await?;
        self.outcome(reply.into_owned(), ClientError::ProtocolIncompatible)
    }

    /// Cancel the identified attempt under deployment Operator authority.
    pub async fn cancel_by_operator(
        &self,
        operator: &SecretString,
        request: CancelCodeEnrollmentByOperatorRequest,
    ) -> Result<CodeEnrollmentAttempt, CodeEnrollmentError> {
        let bearer = Credential::Client(operator.clone()).bearer_header()?;
        let reply = self
            .call(Some(bearer), true, async |client, options| {
                client
                    .cancel_by_operator_with_options(request, options)
                    .await
            })
            .await?;
        self.outcome(reply.into_owned(), ClientError::ProtocolIncompatible)
    }

    /// Require Worker inspection before exposing a short-code enrollment attempt.
    #[must_use]
    pub fn with_worker_inspection(mut self) -> Self {
        self.worker_inspection_required = true;
        self
    }

    /// Check the registry before preparing persistent enrollment state.
    pub async fn check_capabilities(&self) -> Result<(), CodeEnrollmentError> {
        self.check_peer(deadline_after(self.budget)?).await
    }

    async fn check_peer(&self, deadline: tokio::time::Instant) -> Result<(), CodeEnrollmentError> {
        let handshake = HandshakeServiceClient::new(self.transport.clone(), self.config.clone());
        let request = HandshakeRequest {
            peer: PeerCompatibility {
                version: HIGHEST_WIRE_VERSION,
                minimum_supported_version: MINIMUM_WIRE_VERSION,
                // Older servers use the legacy marker to admit anonymous handshakes.
                // Only the new capability authorizes the short-code RPCs.
                capabilities: vec![
                    ENROLLMENT_CAPABILITY.into(),
                    CODE_ENROLLMENT_CAPABILITY.into(),
                ],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let peer = timeout_at(
            deadline,
            handshake.handshake_with_options(
                request,
                CallOptions::default()
                    .with_timeout(deadline.saturating_duration_since(tokio::time::Instant::now())),
            ),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map_err(|error| rpc_error(error, false))?
        .into_owned();
        negotiated_version(&peer)?;
        if !peer
            .peer
            .capabilities
            .iter()
            .any(|id| id == CODE_ENROLLMENT_CAPABILITY)
        {
            return Err(CodeEnrollmentError::Unsupported);
        }

        if self.worker_inspection_required
            && !peer
                .peer
                .capabilities
                .iter()
                .any(|id| id == WORKER_ENROLLMENT_INSPECTION_CAPABILITY)
        {
            return Err(ClientError::ProtocolIncompatible.into());
        }
        Ok(())
    }

    async fn call<T>(
        &self,
        bearer: Option<HeaderValue>,
        writes: bool,
        call: impl AsyncFnOnce(
            &CodeEnrollmentServiceClient<OriginTransport>,
            CallOptions,
        ) -> Result<T, ConnectError>,
    ) -> Result<T, CodeEnrollmentError> {
        let deadline = deadline_after(self.budget)?;
        self.check_peer(deadline).await?;
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(ClientError::DeadlineExceeded.into());
        }
        let options = CallOptions::default().with_timeout(remaining);
        let options = match bearer {
            Some(bearer) => options.with_header(AUTHORIZATION, bearer),
            None => options,
        };
        let client = CodeEnrollmentServiceClient::new(self.transport.clone(), self.config.clone());
        timeout_at(deadline, call(&client, options))
            .await
            .map_err(|_| match writes {
                true => ClientError::OutcomeUnknown,
                false => ClientError::DeadlineExceeded,
            })?
            .map_err(|error| rpc_error(error, writes))
    }

    fn attempt(
        &self,
        attempt: Option<CodeEnrollmentAttempt>,
    ) -> Result<CodeEnrollmentAttempt, CodeEnrollmentError> {
        let attempt = attempt.ok_or(ClientError::ProtocolIncompatible)?;
        if attempt.attempt_id.is_empty()
            || attempt.origin != self.origin
            || !matches!(attempt.state.as_known(), Some(state) if state != State::Unspecified)
        {
            return Err(ClientError::ProtocolIncompatible.into());
        }
        Ok(attempt)
    }

    fn outcome(
        &self,
        reply: CodeEnrollmentResponse,
        invalid_outcome: ClientError,
    ) -> Result<CodeEnrollmentAttempt, CodeEnrollmentError> {
        match reply.outcome {
            Some(code_enrollment_response::Outcome::Attempt(attempt)) => self
                .attempt(Some(*attempt))
                .map_err(|_| invalid_outcome.into()),
            Some(code_enrollment_response::Outcome::Rejection(rejection)) => {
                Err(refusal(&rejection))
            }
            None => Err(invalid_outcome.into()),
        }
    }
}

fn refusal(rejection: &CodeEnrollmentRejection) -> CodeEnrollmentError {
    match rejection.code.as_known() {
        Some(reason) if reason != Refusal::Unspecified => CodeEnrollmentError::Refused {
            reason,
            retry_after_ms: rejection.retry_after_ms,
        },
        _ => ClientError::ProtocolIncompatible.into(),
    }
}

fn rpc_error(error: ConnectError, writes: bool) -> CodeEnrollmentError {
    use std::error::Error as _;
    if let Some(failure) = error.source().and_then(transport_failure) {
        return failure.into();
    }
    if error.code == ErrorCode::PermissionDenied {
        return CodeEnrollmentError::Refused {
            reason: Refusal::AuthorityRejected,
            retry_after_ms: None,
        };
    }
    let failure = match error.code {
        ErrorCode::Unauthenticated => ClientError::RemoteAuthenticationRejected,
        ErrorCode::Unimplemented => ClientError::ProtocolIncompatible,
        ErrorCode::Unavailable => ClientError::Unavailable,
        ErrorCode::DeadlineExceeded => ClientError::DeadlineExceeded,
        _ => ClientError::ServerErrorUnknown,
    };
    if writes
        && !connect_failed_before_dispatch(&error)
        && (failure.retry_safe() || failure == ClientError::ServerErrorUnknown)
    {
        ClientError::OutcomeUnknown.into()
    } else {
        failure.into()
    }
}

#[cfg(test)]
mod tests;

pub(super) async fn discover_code_peer(
    handshake: &HandshakeServiceClient<OriginTransport>,
    deadline: tokio::time::Instant,
) -> Result<azami_protocol::azami::v1::HandshakeResponse, CodeEnrollmentError> {
    let request = HandshakeRequest {
        peer: PeerCompatibility {
            version: HIGHEST_WIRE_VERSION,
            minimum_supported_version: MINIMUM_WIRE_VERSION,
            capabilities: vec![CODE_ENROLLMENT_CAPABILITY.into()],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let peer = timeout_at(
        deadline,
        handshake.handshake_with_options(
            request,
            CallOptions::default()
                .with_timeout(deadline.saturating_duration_since(tokio::time::Instant::now())),
        ),
    )
    .await
    .map_err(|_| ClientError::DeadlineExceeded)?
    .map_err(|error| rpc_error(error, false))?
    .into_owned();
    negotiated_version(&peer)?;
    if !peer
        .peer
        .capabilities
        .iter()
        .any(|id| id == CODE_ENROLLMENT_CAPABILITY)
    {
        return Err(CodeEnrollmentError::Unsupported);
    }

    Ok(peer)
}
