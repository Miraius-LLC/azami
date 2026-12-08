use azami_agent_runtime::{AgentDefinition, NativeRoute};
use azami_config::ResolvedSettings;
use azami_message::HandoffOutcome;
use azami_plugin::{
    HandoffEvidence, HostFuture, NonSubmissionReason, Submission, SubmissionOutcome, WorkerHost,
};

/// The live session adapter for a route declared in an agent definition.
pub trait NativeDelivery: Send + Sync {
    /// Attempt this route for the expected session. Return unavailable if the
    /// route cannot verify the live target or cannot preserve the guard.
    fn submit<'a>(
        &'a self,
        route: NativeRoute,
        request: Submission<'a>,
    ) -> HostFuture<'a, SubmissionOutcome>;
}

/// Identifies the attempted route for receipt storage or reconciliation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryRoute {
    Native(NativeRoute),
    Herdr,
}

/// The reason to publish a pending Delivery and notify its coordinator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeferralReason {
    DeadlineExpired,
    NoEligibleRoute,
}

/// The next action for the Worker connection to report to the server.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeliveryDisposition {
    Confirmed {
        route: DeliveryRoute,
        evidence: HandoffEvidence,
    },
    /// Publish a visible deferral and notify the coordinator.
    Deferred(DeferralReason),
    /// Reconcile the original attempt. Do not try another route.
    Reconcile(DeliveryRoute),
}

/// Evaluate native routes in declaration order, then an eligible Herdr route.
///
/// The supplied settings must carry the server deployment's resolved policy.
/// Route adapters enforce the live-session precondition and the absolute deadline.
pub async fn route_delivery(
    agent: &AgentDefinition,
    native: &dyn NativeDelivery,
    herdr: Option<&dyn WorkerHost>,
    policy: &ResolvedSettings<'_>,
    request: Submission<'_>,
) -> DeliveryDisposition {
    for &route in &agent.native_routes {
        if request.deadline <= std::time::Instant::now() {
            return DeliveryDisposition::Deferred(DeferralReason::DeadlineExpired);
        }
        let attempt = Submission { ..request };
        let outcome = native.submit(route, attempt).await;
        if let Some(disposition) = classify(DeliveryRoute::Native(route), outcome) {
            return disposition;
        }
    }
    if request.deadline <= std::time::Instant::now() {
        return DeliveryDisposition::Deferred(DeferralReason::DeadlineExpired);
    }
    if let Some(herdr) = herdr.filter(|_| policy.allow_herdr.value)
        && let Some(disposition) = classify(DeliveryRoute::Herdr, herdr.submit(request).await)
    {
        return disposition;
    }
    DeliveryDisposition::Deferred(DeferralReason::NoEligibleRoute)
}

fn classify(route: DeliveryRoute, outcome: SubmissionOutcome) -> Option<DeliveryDisposition> {
    let outcome = match outcome {
        SubmissionOutcome::ConfirmedHandoff(evidence) => HandoffOutcome::Confirmed(evidence),
        SubmissionOutcome::DefinitiveNonSubmission(reason) => {
            HandoffOutcome::ProvenNonSubmission(Some(reason))
        }
        SubmissionOutcome::Unavailable => HandoffOutcome::ProvenNonSubmission(None),
        _ => HandoffOutcome::Uncertain,
    };

    match outcome {
        HandoffOutcome::Confirmed(evidence) => {
            Some(DeliveryDisposition::Confirmed { route, evidence })
        }
        HandoffOutcome::ProvenNonSubmission(Some(NonSubmissionReason::DeadlineExpired)) => Some(
            DeliveryDisposition::Deferred(DeferralReason::DeadlineExpired),
        ),
        HandoffOutcome::ProvenNonSubmission(_) => None,
        HandoffOutcome::Uncertain => Some(DeliveryDisposition::Reconcile(route)),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::Mutex,
        time::{Duration, Instant},
    };

    use azami_config::{
        ConfigFile, Environment, Execution, Invocation, ResolveInputs, ServerDefaults,
    };
    use azami_plugin::{HostUnavailable, ObservationSubscription, SessionId, TargetId};

    use super::*;

    struct FakeRoute {
        outcomes: Mutex<VecDeque<SubmissionOutcome>>,
        calls: Mutex<Vec<DeliveryRoute>>,
    }

    impl FakeRoute {
        fn new(outcomes: impl IntoIterator<Item = SubmissionOutcome>) -> Self {
            Self {
                outcomes: Mutex::new(outcomes.into_iter().collect()),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn attempt(&self, route: DeliveryRoute) -> SubmissionOutcome {
            self.calls.lock().unwrap().push(route);
            self.outcomes
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected attempt")
        }

        fn calls(&self) -> Vec<DeliveryRoute> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl NativeDelivery for FakeRoute {
        fn submit<'a>(
            &'a self,
            route: NativeRoute,
            _: Submission<'a>,
        ) -> HostFuture<'a, SubmissionOutcome> {
            Box::pin(async move { self.attempt(DeliveryRoute::Native(route)) })
        }
    }

    impl WorkerHost for FakeRoute {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            Box::pin(async { Err(HostUnavailable) })
        }

        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            Box::pin(async { self.attempt(DeliveryRoute::Herdr) })
        }
    }

    fn agent() -> AgentDefinition {
        AgentDefinition::parse(
            r#"version = 1
id = "fixture"
display_name = "Fixture"
native_routes = ["session-queue", "session-socket"]
"#,
        )
        .unwrap()
    }

    async fn deliver(
        agent: &AgentDefinition,
        native: &FakeRoute,
        herdr: &FakeRoute,
        allow_herdr: bool,
    ) -> DeliveryDisposition {
        let deployment = ConfigFile {
            path: "deployment.toml".into(),
            settings: ServerDefaults {
                allow_herdr: allow_herdr.then_some(true),
                ..ServerDefaults::default()
            },
        };
        let policy = azami_config::resolve(
            ResolveInputs {
                execution: Execution::Server(Some(&deployment)),
                ..ResolveInputs::default()
            },
            &Environment::default(),
            &Invocation::default(),
        )
        .unwrap();
        route_delivery(
            agent,
            native,
            Some(herdr),
            &policy,
            Submission {
                target: &TargetId("pane".into()),
                expected_session: &SessionId("session".into()),
                text: "text",
                deadline: Instant::now() + Duration::from_secs(5),
            },
        )
        .await
    }

    #[tokio::test]
    async fn deployment_permission_only_enables_fallback_after_native_routes() {
        let native = FakeRoute::new([
            SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::RejectedBeforeInput),
            SubmissionOutcome::Unavailable,
        ]);
        let evidence = HandoffEvidence {
            receipt_id: Some("receipt".into()),
            observed_at: None,
        };
        let herdr = FakeRoute::new([SubmissionOutcome::ConfirmedHandoff(evidence.clone())]);

        assert_eq!(
            deliver(&agent(), &native, &herdr, true).await,
            DeliveryDisposition::Confirmed {
                route: DeliveryRoute::Herdr,
                evidence,
            }
        );
        assert_eq!(
            native.calls(),
            [
                DeliveryRoute::Native(NativeRoute::SessionQueue),
                DeliveryRoute::Native(NativeRoute::SessionSocket),
            ]
        );
        assert_eq!(herdr.calls(), [DeliveryRoute::Herdr]);
    }

    #[tokio::test]
    async fn bundled_agent_definitions_select_their_native_adapters() {
        let definitions = azami_agent_runtime::bundled_definitions().unwrap();
        for (id, route) in [
            ("claude-code", NativeRoute::SessionSocket),
            ("codex", NativeRoute::SessionQueue),
        ] {
            let agent = definitions
                .iter()
                .find(|definition| definition.id.as_str() == id)
                .expect("bundled runtime definition");
            let evidence = HandoffEvidence {
                receipt_id: None,
                observed_at: None,
            };
            let native = FakeRoute::new([SubmissionOutcome::ConfirmedHandoff(evidence.clone())]);
            let herdr = FakeRoute::new([]);

            assert_eq!(
                deliver(agent, &native, &herdr, true).await,
                DeliveryDisposition::Confirmed {
                    route: DeliveryRoute::Native(route),
                    evidence,
                },
            );
            assert_eq!(native.calls(), [DeliveryRoute::Native(route)]);
            assert!(herdr.calls().is_empty());
        }
    }

    #[tokio::test]
    async fn missing_permission_or_host_guard_defers_for_the_coordinator() {
        for allowed in [false, true] {
            let native = FakeRoute::new([
                SubmissionOutcome::Unavailable,
                SubmissionOutcome::Unavailable,
            ]);
            let herdr = FakeRoute::new([SubmissionOutcome::Unavailable]);

            assert_eq!(
                deliver(&agent(), &native, &herdr, allowed).await,
                DeliveryDisposition::Deferred(DeferralReason::NoEligibleRoute)
            );
            assert_eq!(herdr.calls().len(), usize::from(allowed));
        }
    }

    #[tokio::test]
    async fn possible_input_requires_reconciliation_without_fallback() {
        let native = FakeRoute::new([SubmissionOutcome::Uncertain]);
        let herdr = FakeRoute::new([]);

        assert_eq!(
            deliver(&agent(), &native, &herdr, true).await,
            DeliveryDisposition::Reconcile(DeliveryRoute::Native(NativeRoute::SessionQueue))
        );
        assert_eq!(
            native.calls(),
            [DeliveryRoute::Native(NativeRoute::SessionQueue)]
        );
        assert!(herdr.calls().is_empty());
    }
}
