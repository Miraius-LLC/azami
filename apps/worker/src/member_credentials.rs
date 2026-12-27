use std::{future::Future, time::Duration};

use azami_client::{Client, ClientError, Credential, MemberCredentialBinding};
use azami_plugin::{SessionId, TargetId, WorkerHost};

use crate::observations::{check_local_member_binding, verify_local_binding};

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
/// The caller retains the reprepare allowance across transient retries and
/// bounds this function by the invocation deadline. This never dispatches a Run command.
pub async fn exchange_member_credential(
    host: &dyn WorkerHost,
    worker_client: &Client,
    (run_id, member_id): (&str, &str),
    pane: &TargetId,
    session: &SessionId,
    observation_deadline: Duration,
    reprepare: &mut bool,
) -> Result<Option<Credential>, MemberCredentialExchangeError> {
    let binding = MemberCredentialBinding {
        run_id: run_id.to_owned(),
        member_id: member_id.to_owned(),
        pane_id: pane.0.clone(),
        session_id: session.0.clone(),
        ..Default::default()
    };
    let exchange = worker_client.member_credential_exchange().await?;
    loop {
        let revision = prepare_verified_revision(
            exchange.prepare_member_credential(binding.clone()),
            async {
                check_local_member_binding(host, pane, session)
                    .await
                    .map_err(ClientError::MemberBinding)
            },
            observation_deadline,
        )
        .await?;
        match exchange
            .exchange_member_credential(binding.clone(), revision)
            .await
        {
            Err(ClientError::MemberCredentialRejected) if std::mem::take(reprepare) => {}
            result => return member_credential(result?).map_err(Into::into),
        }
    }
}

/// Discover a complete point-in-time seat set for a freshly observed local binding.
/// This does not issue credentials or authorize a later Member command. One
/// deadline bounds both local checks, negotiation and the remote read.
pub async fn discover_member_seats(
    host: &dyn WorkerHost,
    worker_client: &Client,
    pane: &TargetId,
    session: &SessionId,
    budget: Duration,
) -> Result<Vec<azami_client::DiscoveredMemberSeat>, MemberCredentialExchangeError> {
    verified_discovery(host, pane, session, budget, async {
        worker_client
            .discover_member_seats(azami_client::DiscoverMemberSeatsRequest {
                pane_id: pane.0.clone(),
                session_id: session.0.clone(),
                ..Default::default()
            })
            .await
    })
    .await
}

async fn verified_discovery(
    host: &dyn WorkerHost,
    pane: &TargetId,
    session: &SessionId,
    budget: Duration,
    read: impl Future<Output = Result<azami_client::DiscoverMemberSeatsResponse, ClientError>>,
) -> Result<Vec<azami_client::DiscoveredMemberSeat>, MemberCredentialExchangeError> {
    tokio::time::timeout(budget, async {
        check_local_member_binding(host, pane, session)
            .await
            .map_err(ClientError::MemberBinding)?;
        let response = read.await?;
        check_local_member_binding(host, pane, session)
            .await
            .map_err(ClientError::MemberBinding)?;
        Ok(response.seats)
    })
    .await
    .map_err(|_| MemberCredentialExchangeError::ObservationTimedOut)?
}

async fn prepare_verified_revision<T>(
    prepare: impl Future<Output = Result<T, ClientError>>,
    verify: impl Future<Output = Result<(), ClientError>>,
    observation_budget: Duration,
) -> Result<T, MemberCredentialExchangeError> {
    let revision = prepare.await?;
    tokio::time::timeout(observation_budget, verify)
        .await
        .map_err(|_| MemberCredentialExchangeError::ObservationTimedOut)??;
    Ok(revision)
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
                Ok(())
            },
            budget,
        )
        .await
        .unwrap();
        assert_eq!(result, 42);
        assert_eq!(started.elapsed(), stage * 2);
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;
    use azami_plugin::{
        ContinuityLost, HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot,
        ObservationSubscription, ObservationUpdates, PaneObservation, SessionObservation,
        Submission, SubmissionOutcome,
    };
    use std::{collections::VecDeque, sync::Mutex};

    struct Host(Mutex<VecDeque<Vec<PaneObservation>>>);
    struct Pending;
    impl ObservationUpdates for Pending {
        fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
            Box::pin(std::future::pending())
        }
    }
    impl WorkerHost for Host {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            let panes = self
                .0
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected observation");
            Box::pin(async move {
                Ok(ObservationSubscription {
                    initial: ObservationSnapshot { panes },
                    updates: Box::new(Pending),
                })
            })
        }
        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            panic!("discovery must not submit input")
        }
    }
    fn pane(session: &str) -> PaneObservation {
        PaneObservation {
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::Adapter,
            target: TargetId("pane".into()),
            window_id: None,
            workspace_id: None,
            label: None,
            session: Some(SessionObservation {
                ended_predecessor: None,
                window_rebind_verified: false,
                id: SessionId(session.into()),
                agent_label: None,
                activity: None,
            }),
        }
    }
    fn response() -> azami_client::DiscoverMemberSeatsResponse {
        azami_client::DiscoverMemberSeatsResponse {
            seats: vec![azami_client::DiscoveredMemberSeat {
                run_id: "run".into(),
                member_id: "member".into(),
                role: "lead".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    #[tokio::test]
    async fn discovery_rejects_absent_duplicate_and_session_mismatched_panes_before_network() {
        use azami_client::MemberBindingFailure as Stage;
        for (panes, expected) in [
            (vec![], Stage::ObservationMissing),
            (
                vec![pane("session"), pane("session")],
                Stage::ObservationMissing,
            ),
            (vec![pane("other")], Stage::BindingChanged),
        ] {
            let host = Host(Mutex::new(VecDeque::from([panes])));
            let error = verified_discovery(
                &host,
                &TargetId("pane".into()),
                &SessionId("session".into()),
                Duration::from_secs(1),
                async { panic!("unverified discovery sent") },
            )
            .await
            .unwrap_err();
            assert!(matches!(
                error,
                MemberCredentialExchangeError::Client(ClientError::MemberBinding(stage)) if stage == expected
            ));
        }
    }
    #[tokio::test]
    async fn discovery_allows_selecting_another_real_pane_within_the_trusted_os_user() {
        // The selector can be changed by the OS user; it is not process identity.
        let mut other = pane("other-session");
        other.target = TargetId("other-pane".into());
        let snapshot = vec![pane("session"), other.clone()];
        let host = Host(Mutex::new(VecDeque::from([snapshot.clone(), snapshot])));
        let expected = azami_client::DiscoveredMemberSeat {
            run_id: "other-run".into(),
            member_id: "other-member".into(),
            role: "reviewer".into(),
            ..Default::default()
        };
        let result = verified_discovery(
            &host,
            &other.target,
            &other.session.unwrap().id,
            Duration::from_secs(1),
            async {
                Ok(azami_client::DiscoverMemberSeatsResponse {
                    seats: vec![expected.clone()],
                    ..Default::default()
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(result, vec![expected]);
    }

    #[tokio::test]
    async fn discovery_returns_only_after_final_local_recheck() {
        for final_session in ["session", "replacement"] {
            let host = Host(Mutex::new(VecDeque::from([
                vec![pane("session")],
                vec![pane(final_session)],
            ])));
            let result = verified_discovery(
                &host,
                &TargetId("pane".into()),
                &SessionId("session".into()),
                Duration::from_secs(1),
                async { Ok(response()) },
            )
            .await;
            if final_session == "session" {
                assert_eq!(result.unwrap().len(), 1);
            } else {
                assert!(matches!(
                    result,
                    Err(MemberCredentialExchangeError::Client(
                        ClientError::MemberBinding(
                            azami_client::MemberBindingFailure::BindingChanged
                        )
                    ))
                ));
            }
        }
    }
    #[tokio::test(start_paused = true)]
    async fn discovery_bounds_remote_wait_and_propagates_revocation_without_secrets() {
        let host = Host(Mutex::new(VecDeque::from([vec![pane("session")]])));
        let error = verified_discovery(
            &host,
            &TargetId("pane".into()),
            &SessionId("session".into()),
            Duration::from_secs(1),
            std::future::pending(),
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            MemberCredentialExchangeError::ObservationTimedOut
        ));
        let host = Host(Mutex::new(VecDeque::from([vec![pane("session")]])));
        let error = verified_discovery(
            &host,
            &TargetId("pane".into()),
            &SessionId("session".into()),
            Duration::from_secs(1),
            async { Err(ClientError::AuthenticationFailed) },
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            MemberCredentialExchangeError::Client(ClientError::AuthenticationFailed)
        ));
        assert!(!format!("{error:?} {error}").contains("session"));
    }
}
