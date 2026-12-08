use std::{
    future::ready,
    num::NonZeroU64,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use azami_agent_runtime::{AgentDefinition, NativeRoute};
use azami_config::{ConfigFile, Environment, Execution, Invocation, ResolveInputs, ServerDefaults};
use azami_plugin::{
    ContinuityLost, HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot,
    ObservationSubscription, ObservationUpdates, PaneObservation, ProviderSettings, SessionId,
    SessionObservation, Submission, SubmissionOutcome, TargetId, WorkerHost, WorkerProvider,
};
use azami_worker::{
    ActiveHost, DeferralReason, DeliveryDisposition, DeliveryRoute, NativeDelivery,
    WorkerObservations, route_delivery, start_host,
};

const DELIVERY_DEADLINE_MS: u64 = 75;

struct Provider {
    can_observe: bool,
}

impl WorkerProvider for Provider {
    fn activate(&self, settings: ProviderSettings) -> Result<Box<dyn WorkerHost>, HostUnavailable> {
        assert_eq!(settings.delivery_deadline_ms().get(), DELIVERY_DEADLINE_MS);
        Ok(Box::new(Host {
            can_observe: self.can_observe,
            subscriptions: AtomicUsize::new(0),
            submissions: AtomicUsize::new(0),
        }))
    }
}

struct Host {
    can_observe: bool,
    subscriptions: AtomicUsize,
    submissions: AtomicUsize,
}

impl WorkerHost for Host {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        if !self.can_observe {
            return Box::pin(ready(Err(HostUnavailable)));
        }
        let number = self.subscriptions.fetch_add(1, Ordering::Relaxed);
        Box::pin(ready(Ok(ObservationSubscription {
            initial: ObservationSnapshot {
                panes: vec![PaneObservation {
                    target: TargetId("pane".into()),
                    label: None,
                    session: Some(SessionObservation {
                        id: SessionId(format!("session-{number}")),
                        agent_label: None,
                        activity: None,
                    }),
                }],
            },
            updates: Box::new(InterruptedUpdates),
        })))
    }

    fn submit<'a>(&'a self, request: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        assert_eq!(self.submissions.fetch_add(1, Ordering::Relaxed), 0);
        assert_eq!(request.target, &TargetId("pane".into()));
        assert_eq!(request.expected_session, &SessionId("session-1".into()));
        assert_eq!(request.text, "fixture");
        Box::pin(ready(SubmissionOutcome::Uncertain))
    }
}

struct InterruptedUpdates;

impl ObservationUpdates for InterruptedUpdates {
    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        Box::pin(ready(Err(ContinuityLost::Gap)))
    }
}

struct UnavailableNative;

impl NativeDelivery for UnavailableNative {
    fn submit<'a>(
        &'a self,
        _: NativeRoute,
        _: Submission<'a>,
    ) -> HostFuture<'a, SubmissionOutcome> {
        Box::pin(ready(SubmissionOutcome::Unavailable))
    }
}

#[tokio::test]
async fn activated_host_supports_fresh_observations_and_typed_delivery() {
    let invocation = Invocation {
        delivery_deadline_ms: NonZeroU64::new(DELIVERY_DEADLINE_MS),
        ..Invocation::default()
    };
    let environment = Environment::default();
    let default_policy =
        azami_config::resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
    let provider = Provider { can_observe: true };
    let ActiveHost {
        host,
        mut observations,
    } = start_host(Some(&provider), &default_policy)
        .await
        .unwrap()
        .unwrap();
    let target = TargetId("pane".into());
    let initial = observations
        .current_pane(&target)
        .unwrap()
        .session
        .as_ref()
        .unwrap();
    assert_eq!(initial.id, SessionId("session-0".into()));
    assert_eq!(observations.next_change().await, Err(ContinuityLost::Gap));
    assert!(observations.current_pane(&target).is_none());

    let fresh = WorkerObservations::subscribe(host.as_ref()).await.unwrap();
    let session = &fresh
        .current_pane(&target)
        .unwrap()
        .session
        .as_ref()
        .unwrap()
        .id;
    assert_eq!(session, &SessionId("session-1".into()));

    let deployment = ConfigFile {
        path: "deployment.toml".into(),
        settings: ServerDefaults {
            allow_herdr: Some(true),
            ..ServerDefaults::default()
        },
    };
    let permitted_policy = azami_config::resolve(
        ResolveInputs {
            execution: Execution::Server(Some(&deployment)),
            ..ResolveInputs::default()
        },
        &environment,
        &invocation,
    )
    .unwrap();
    let agent = AgentDefinition::parse(
        r#"version = 1
id = "fixture"
display_name = "Fixture"
native_routes = ["session-queue"]
"#,
    )
    .unwrap();

    for (policy, expected) in [
        (
            &default_policy,
            DeliveryDisposition::Deferred(DeferralReason::NoEligibleRoute),
        ),
        (
            &permitted_policy,
            DeliveryDisposition::Reconcile(DeliveryRoute::Herdr),
        ),
    ] {
        let disposition = route_delivery(
            &agent,
            &UnavailableNative,
            Some(host.as_ref()),
            policy,
            Submission {
                target: &target,
                expected_session: session,
                text: "fixture",
                deadline: Instant::now() + Duration::from_secs(5),
            },
        )
        .await;
        assert_eq!(disposition, expected);
    }
}

#[tokio::test]
async fn host_start_distinguishes_disabled_from_unavailable() {
    let settings = azami_config::resolve(
        ResolveInputs::default(),
        &Environment::default(),
        &Invocation {
            delivery_deadline_ms: NonZeroU64::new(DELIVERY_DEADLINE_MS),
            ..Invocation::default()
        },
    )
    .unwrap();
    assert!(matches!(start_host(None, &settings).await, Ok(None)));

    let provider = Provider { can_observe: false };
    assert!(matches!(
        start_host(Some(&provider), &settings).await,
        Err(HostUnavailable)
    ));
}
