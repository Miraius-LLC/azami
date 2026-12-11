use std::{future::Future, time::Duration};

use azami_client::{Client, ClientError, Credential, MemberCredentialBinding};
use azami_plugin::{HostUnavailable, SessionId, TargetId, WorkerHost};

use crate::observations::verify_local_binding;

/// A failure while preparing or exchanging a Member credential.
#[derive(Debug, thiserror::Error)]
pub enum MemberCredentialExchangeError {
    /// The local provider did not finish verifying the binding before its deadline.
    #[error("Local Member binding observation timed out")]
    ObservationTimedOut,
    /// A failure classified by the shared client.
    #[error(transparent)]
    Client(#[from] ClientError),
}

/// Exchange a freshly verified local binding for the same Member's credential.
///
/// Recovery calls this function again with the original Run and binding. It
/// never submits or replays a Run command. The observation deadline only bounds
/// the local binding check. Server calls keep the client's unary deadlines.
pub async fn exchange_member_credential(
    host: &dyn WorkerHost,
    worker_client: &Client,
    run_id: &str,
    member_id: &str,
    pane: &TargetId,
    session: &SessionId,
    observation_deadline: Duration,
) -> Result<Option<Credential>, MemberCredentialExchangeError> {
    let binding = MemberCredentialBinding {
        run_id: run_id.to_owned(),
        member_id: member_id.to_owned(),
        pane_id: pane.0.clone(),
        session_id: session.0.clone(),
        ..Default::default()
    };
    let exchange = worker_client.member_credential_exchange().await?;
    let Some(revision) = prepare_verified_revision(
        exchange.prepare_member_credential(binding.clone()),
        verify_local_binding(host, pane, session),
        observation_deadline,
    )
    .await?
    else {
        return Ok(None);
    };
    member_credential(
        exchange
            .exchange_member_credential(binding, revision)
            .await?,
    )
    .map_err(Into::into)
}

async fn prepare_verified_revision<T>(
    prepare: impl Future<Output = Result<T, ClientError>>,
    verify: impl Future<Output = Result<bool, HostUnavailable>>,
    observation_budget: Duration,
) -> Result<Option<T>, MemberCredentialExchangeError> {
    let revision = prepare.await?;
    let verified = tokio::time::timeout(observation_budget, verify)
        .await
        .map_err(|_| MemberCredentialExchangeError::ObservationTimedOut)?
        .map_err(|_| ClientError::Unavailable)?;
    Ok(verified.then_some(revision))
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

    member_credential(request(target, session).await?)
}

fn member_credential(credential: Credential) -> Result<Option<Credential>, ClientError> {
    match credential {
        Credential::Member(_) => Ok(Some(credential)),
        _ => Err(ClientError::ProtocolIncompatible),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{Instant, sleep};

    #[tokio::test(start_paused = true)]
    async fn local_recheck_gets_its_own_budget_after_member_preparation() {
        let started = Instant::now();
        let stage = Duration::from_millis(700);
        let budget = Duration::from_millis(1_200);
        let result = prepare_verified_revision(
            async {
                sleep(stage).await;
                Ok(42)
            },
            async {
                assert_eq!(started.elapsed(), stage);
                sleep(stage).await;
                Ok(true)
            },
            budget,
        )
        .await
        .unwrap();
        assert_eq!(result, Some(42));
        assert_eq!(started.elapsed(), stage * 2);
    }
}
