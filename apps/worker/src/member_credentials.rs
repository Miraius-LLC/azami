use azami_client::{Client, ClientError, Credential};
use azami_plugin::{SessionId, TargetId, WorkerHost};

use crate::observations::verify_local_binding;

/// Exchange a freshly verified local binding for the same Member's credential.
///
/// Recovery calls this function again with the original Run and binding. It
/// never submits or replays a Run command.
pub async fn exchange_member_credential(
    host: &dyn WorkerHost,
    worker_client: &Client,
    run_id: &str,
    member_id: &str,
    pane: &TargetId,
    session: &SessionId,
) -> Result<Option<Credential>, ClientError> {
    let generation = worker_client.member_credential_generation().await?;
    request_member_credential(host, pane, session, async |pane, session| {
        worker_client
            .exchange_member_credential(run_id, member_id, &pane.0, &session.0, &generation)
            .await
    })
    .await
}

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
