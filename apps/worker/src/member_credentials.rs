use azami_client::{ClientError, Credential};
use azami_plugin::{SessionId, TargetId, WorkerHost};

use crate::observations::verify_local_binding;

/// Request or recover a Member credential for the same authorized local
/// binding using a fresh provider observation.
///
/// The request must target the authorized Run and Member. It performs
/// credential issuance only, leaving recovery of command outcomes to the
/// caller. A missing or replaced binding leaves the request unsent.
pub async fn request_member_credential(
    host: &dyn WorkerHost,
    target: &TargetId,
    session: &SessionId,
    request: impl AsyncFnOnce(&TargetId, &SessionId) -> Result<Credential, ClientError>,
) -> Result<Option<Credential>, ClientError> {
    if !verify_local_binding(host, target, session)
        .await
        .map_err(|_| ClientError::Unavailable)?
    {
        return Ok(None);
    }

    let credential = request(target, session).await?;
    match credential {
        Credential::Member(_) => Ok(Some(credential)),
        _ => Err(ClientError::ProtocolIncompatible),
    }
}
