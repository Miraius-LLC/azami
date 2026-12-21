//! Exchange an origin-bound pairing input for an enrolled credential.

use azami_protocol::{
    ENROLLMENT_CAPABILITY, ENROLLMENT_CREDENTIAL_HEADER,
    azami::v1::{
        EnrollRequest, EnrollmentScope, EnrollmentServiceClient, HandshakeServiceClient,
        enroll_response::Outcome, enrollment_rejection::Code,
    },
};
use secrecy::SecretString;
use thiserror::Error;
use tokio::time::timeout_at;

use crate::{Client, ClientError, Credential, RecoveryAction, call_options, deadline_after};

/// The identity requested by an enrollment operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    Client,
    Worker,
}

/// Server-confirmed enrollment for the caller's protected credential store.
///
/// Use the returned origin and scope to select the store entry for the secret.
#[derive(Debug)]
pub struct Enrollment {
    pub origin: String,
    pub scope: Scope,
    pub node_id: Option<String>,
    pub secret: SecretString,
}

/// Stable enrollment failures. Server text and header values are omitted.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum EnrollmentError {
    #[error("the pairing input is invalid")]
    PairingInvalid,
    #[error("the pairing input has expired")]
    PairingExpired,
    #[error("the pairing input has been revoked")]
    PairingRevoked,
    #[error("the pairing input has the wrong enrollment scope")]
    ScopeMismatch,
    #[error(transparent)]
    Connection(#[from] ClientError),
}

impl EnrollmentError {
    pub fn code(self) -> &'static str {
        match self {
            Self::PairingInvalid => "enrollment_pairing_invalid",
            Self::PairingExpired => "enrollment_pairing_expired",
            Self::PairingRevoked => "enrollment_pairing_revoked",
            Self::ScopeMismatch => "enrollment_scope_mismatch",
            Self::Connection(error) => error.code(),
        }
    }

    pub fn retry_safe(self) -> bool {
        matches!(self, Self::Connection(error) if error.retry_safe())
    }

    pub fn next_action(self) -> RecoveryAction {
        match self {
            Self::Connection(error) => error.next_action(),
            _ => RecoveryAction::RestoreEnrollment,
        }
    }

    pub fn exit_code(self) -> u8 {
        match self {
            Self::Connection(error) => error.exit_code(),
            _ => ClientError::AuthenticationFailed.exit_code(),
        }
    }
}

/// Negotiate with the server origin from the pairing input and exchange its secret.
/// Enrollment can consume the input, so the exchange is sent at most once.
pub async fn enroll(
    pairing_origin: &str,
    unary_deadline_ms: u64,
    scope: Scope,
    pairing_secret: SecretString,
) -> Result<Enrollment, EnrollmentError> {
    if scope == Scope::Worker {
        let origin = crate::validate_origin(pairing_origin)?.to_string();
        let result = Client::enroll_worker(&origin, unary_deadline_ms, pairing_secret).await?;
        return Ok(Enrollment {
            origin,
            scope,
            node_id: Some(result.node_id),
            secret: result.credential,
        });
    }

    let connection = Client::new(
        pairing_origin,
        unary_deadline_ms,
        Credential::Client(pairing_secret),
    )?;
    let deadline = deadline_after(connection.unary_budget)?;
    let (transport, config, bearer) = connection.prepare().map_err(|error| match error {
        ClientError::AuthenticationFailed => EnrollmentError::PairingInvalid,
        error => error.into(),
    })?;
    let handshake = HandshakeServiceClient::new(transport.clone(), config.clone());
    connection
        .handshake(&handshake, &bearer, deadline, Some(ENROLLMENT_CAPABILITY))
        .await?;

    let client = EnrollmentServiceClient::new(transport, config);
    let request = EnrollRequest {
        scope: EnrollmentScope::Client.into(),
        ..Default::default()
    };
    let options = call_options(&bearer, deadline)?;
    let response = timeout_at(deadline, client.enroll_with_options(request, options))
        .await
        .map_err(|_| ClientError::OutcomeUnknown)?
        .map_err(|error| {
            let unsent = crate::connect_failed_before_dispatch(&error);
            let failure = connection.classify_rpc_error(error);
            if failure.retry_safe() && !unsent {
                ClientError::OutcomeUnknown
            } else {
                failure
            }
        })?;

    let (headers, response, _) = response.into_owned_parts();
    let confirmed = match response.outcome {
        Some(Outcome::Enrolled(confirmed)) => confirmed,
        Some(Outcome::Rejection(rejection)) => {
            return Err(match rejection.code.as_known() {
                Some(Code::PairingInvalid) => EnrollmentError::PairingInvalid,
                Some(Code::PairingExpired) => EnrollmentError::PairingExpired,
                Some(Code::PairingRevoked) => EnrollmentError::PairingRevoked,
                Some(Code::ScopeMismatch) => EnrollmentError::ScopeMismatch,
                _ => ClientError::ProtocolIncompatible.into(),
            });
        }
        None => return Err(ClientError::ProtocolIncompatible.into()),
    };
    if confirmed.scope.as_known() != Some(EnrollmentScope::Client) || confirmed.node_id.is_some() {
        return Err(ClientError::ProtocolIncompatible.into());
    }

    let mut values = headers.get_all(ENROLLMENT_CREDENTIAL_HEADER).iter();
    let secret = values
        .next()
        .filter(|_| values.next().is_none())
        .and_then(|value| value.to_str().ok())
        .map(SecretString::from)
        .ok_or(ClientError::ProtocolIncompatible)?;
    Credential::Client(secret.clone())
        .bearer_header()
        .map_err(|_| ClientError::ProtocolIncompatible)?;

    Ok(Enrollment {
        origin: connection.origin.to_string(),
        scope,
        node_id: None,
        secret,
    })
}
