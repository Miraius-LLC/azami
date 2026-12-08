use azami_agent_runtime::{AgentDefinition, NativeRoute};
use azami_message::HandoffOutcome;
use azami_plugin::{
    HandoffEvidence, HostFuture, NonSubmissionReason, Submission, SubmissionOutcome,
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
        route: NativeRoute,
        evidence: HandoffEvidence,
    },
    /// Publish a visible deferral and notify the coordinator.
    Deferred(DeferralReason),
    /// Reconcile the original attempt. Do not try another route.
    Reconcile(NativeRoute),
}

/// Evaluate native routes in declaration order.
///
/// Route adapters enforce the live-session precondition and the absolute deadline.
pub async fn route_delivery(
    agent: &AgentDefinition,
    native: &dyn NativeDelivery,
    request: Submission<'_>,
) -> DeliveryDisposition {
    for &route in &agent.native_routes {
        if request.deadline <= std::time::Instant::now() {
            return DeliveryDisposition::Deferred(DeferralReason::DeadlineExpired);
        }
        let attempt = Submission { ..request };
        let outcome = native.submit(route, attempt).await;
        if let Some(disposition) = classify(route, outcome) {
            return disposition;
        }
    }
    if request.deadline <= std::time::Instant::now() {
        return DeliveryDisposition::Deferred(DeferralReason::DeadlineExpired);
    }
    DeliveryDisposition::Deferred(DeferralReason::NoEligibleRoute)
}

fn classify(route: NativeRoute, outcome: SubmissionOutcome) -> Option<DeliveryDisposition> {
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

    use azami_plugin::{SessionId, TargetId};

    use super::*;

    struct FakeRoute {
        outcomes: Mutex<VecDeque<SubmissionOutcome>>,
        calls: Mutex<Vec<NativeRoute>>,
    }

    impl FakeRoute {
        fn new(outcomes: impl IntoIterator<Item = SubmissionOutcome>) -> Self {
            Self {
                outcomes: Mutex::new(outcomes.into_iter().collect()),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn attempt(&self, route: NativeRoute) -> SubmissionOutcome {
            self.calls.lock().unwrap().push(route);
            self.outcomes
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected attempt")
        }

        fn calls(&self) -> Vec<NativeRoute> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl NativeDelivery for FakeRoute {
        fn submit<'a>(
            &'a self,
            route: NativeRoute,
            _: Submission<'a>,
        ) -> HostFuture<'a, SubmissionOutcome> {
            Box::pin(async move { self.attempt(route) })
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

    async fn deliver(agent: &AgentDefinition, native: &FakeRoute) -> DeliveryDisposition {
        route_delivery(
            agent,
            native,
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

            assert_eq!(
                deliver(agent, &native).await,
                DeliveryDisposition::Confirmed { route, evidence },
            );
            assert_eq!(native.calls(), [route]);
        }
    }

    #[tokio::test]
    async fn exhaustive_native_non_submission_defers_for_the_coordinator() {
        let native = FakeRoute::new([
            SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::RejectedBeforeInput),
            SubmissionOutcome::Unavailable,
        ]);

        assert_eq!(
            deliver(&agent(), &native).await,
            DeliveryDisposition::Deferred(DeferralReason::NoEligibleRoute)
        );
        assert_eq!(
            native.calls(),
            [NativeRoute::SessionQueue, NativeRoute::SessionSocket]
        );
    }

    #[tokio::test]
    async fn possible_input_requires_reconciliation_without_fallback() {
        let native = FakeRoute::new([SubmissionOutcome::Uncertain]);

        assert_eq!(
            deliver(&agent(), &native).await,
            DeliveryDisposition::Reconcile(NativeRoute::SessionQueue)
        );
        assert_eq!(native.calls(), [NativeRoute::SessionQueue]);
    }
}
