use std::time::{Instant, SystemTime};

use azami_agent_runtime::{AgentDefinition, NativeRoute};
use azami_client::{
    ClientError, ConnectedWorker, DeliveryReceipt, ReceiptSource, ReceiptStage,
    RecordDeliveryReceiptRequest,
};
use azami_message::{HandoffAdapter, HandoffKey, HandoffOutcome};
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

impl DeliveryDisposition {
    /// Record a verified pane handoff using the caller's stable command ID.
    ///
    /// A deferral or uncertain outcome has no receipt to submit.
    /// # Errors
    /// Returns a client error if the receipt cannot be sent or committed.
    pub async fn persist_receipt(
        &self,
        worker: &ConnectedWorker,
        command_id: &str,
        delivery_id: &str,
    ) -> Result<Option<String>, ClientError> {
        match self {
            Self::Confirmed { evidence, .. } => worker
                .record_delivery_receipt(pane_receipt(
                    command_id,
                    delivery_id,
                    evidence.observed_at,
                )?)
                .await
                .map(Some),
            Self::Deferred(_) | Self::Reconcile(_) => Ok(None),
        }
    }

    /// Look up proof for an earlier offer without sending input.
    ///
    /// Use the Delivery ID as the handoff key's correlation key, and reuse the
    /// original receipt command ID if it may already have committed.
    /// # Errors
    /// Returns a client error if confirmed evidence cannot be recorded.
    pub async fn reconcile_receipt(
        adapter: &dyn HandoffAdapter,
        worker: &ConnectedWorker,
        command_id: &str,
        key: HandoffKey<'_>,
        deadline: Instant,
    ) -> Result<Option<String>, ClientError> {
        match lookup_receipt(adapter, command_id, key, deadline).await? {
            Some(receipt) => worker.record_delivery_receipt(receipt).await.map(Some),
            None => Ok(None),
        }
    }
}

async fn lookup_receipt(
    adapter: &dyn HandoffAdapter,
    command_id: &str,
    key: HandoffKey<'_>,
    deadline: Instant,
) -> Result<Option<RecordDeliveryReceiptRequest>, ClientError> {
    match adapter.lookup_evidence(key, deadline).await {
        HandoffOutcome::Confirmed(evidence) => {
            pane_receipt(command_id, key.correlation_key, evidence.observed_at).map(Some)
        }
        HandoffOutcome::Uncertain | HandoffOutcome::ProvenNonSubmission(_) => Ok(None),
    }
}

fn pane_receipt(
    command_id: &str,
    delivery_id: &str,
    observed_at: Option<SystemTime>,
) -> Result<RecordDeliveryReceiptRequest, ClientError> {
    let mut receipt = DeliveryReceipt {
        delivery_id: delivery_id.to_owned(),
        stage: ReceiptStage::Received.into(),
        source: ReceiptSource::Worker.into(),
        ..Default::default()
    };
    if let Some(observed_at) = observed_at {
        let elapsed = observed_at
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|_| ClientError::InvalidConfiguration)?;
        let mut timestamp = receipt.source_at.as_option().cloned().unwrap_or_default();
        timestamp.seconds =
            i64::try_from(elapsed.as_secs()).map_err(|_| ClientError::InvalidConfiguration)?;
        timestamp.nanos =
            i32::try_from(elapsed.subsec_nanos()).map_err(|_| ClientError::InvalidConfiguration)?;
        receipt.source_at = timestamp.into();
    }
    Ok(RecordDeliveryReceiptRequest {
        command_id: command_id.to_owned(),
        receipt: receipt.into(),
        ..Default::default()
    })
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
    async fn reconcile_builds_a_receipt_only_from_existing_proof_without_submitting() {
        use azami_message::{HandoffEvidence as Evidence, HandoffRequest, MessageFuture};

        struct EvidenceLookup(Option<Evidence>);

        impl HandoffAdapter for EvidenceLookup {
            fn submit<'a>(&'a self, _: HandoffRequest<'a>) -> MessageFuture<'a, HandoffOutcome> {
                panic!("receipt reconciliation must not submit input");
            }

            fn lookup_evidence<'a>(
                &'a self,
                key: HandoffKey<'a>,
                _: Instant,
            ) -> MessageFuture<'a, HandoffOutcome> {
                assert_eq!(key.correlation_key, "delivery");
                assert_eq!(key.destination, "destination");
                let result = self
                    .0
                    .clone()
                    .map_or(HandoffOutcome::Uncertain, HandoffOutcome::Confirmed);
                Box::pin(std::future::ready(result))
            }
        }

        let key = HandoffKey {
            correlation_key: "delivery",
            destination: "destination",
        };
        let deadline = Instant::now() + Duration::from_secs(1);
        assert!(
            lookup_receipt(&EvidenceLookup(None), "original-command", key, deadline)
                .await
                .unwrap()
                .is_none()
        );
        let adapter = EvidenceLookup(Some(Evidence {
            source: "pane handoff".into(),
            reference: None,
            observed_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(12)),
        }));
        let request = lookup_receipt(&adapter, "original-command", key, deadline)
            .await
            .unwrap()
            .unwrap();
        let receipt = request.receipt.as_option().unwrap();
        assert_eq!(request.command_id, "original-command");
        assert_eq!(receipt.delivery_id, "delivery");
        assert_eq!(receipt.stage.as_known(), Some(ReceiptStage::Received));
        assert_eq!(receipt.source.as_known(), Some(ReceiptSource::Worker));
        assert_eq!(receipt.source_at.as_option().unwrap().seconds, 12);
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
