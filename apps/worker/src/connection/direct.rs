//! Schedule whole-body delivery in arrival order for each target.

use std::{
    collections::{HashMap, HashSet, VecDeque, hash_map::Entry},
    future::{Future, pending},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use azami_agent_runtime::AgentCatalog;
use azami_client::{
    ClientError, ConnectedWorker, Delivery, DirectDeliveryOutcome,
    ReportDirectDeliveryOutcomeRequest,
};
use azami_plugin::{SessionId, Submission, SubmissionOutcome, TargetId, WorkerHost};
use tokio::{task::JoinSet, time::sleep};

use crate::host::ObservationPayload;

const FIRST_RETRY: Duration = Duration::from_millis(250);
const MAX_RETRY: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum AttemptOutcome {
    Complete,
    Retry,
    Uncertain,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum DirectFailure {
    #[error("The delivery did not include a body.")]
    MissingBody,
    #[error("Could not submit the delivery to the recipient's window.")]
    WindowUnavailable,
    #[error("Could not confirm delivery. The body may already be in the recipient's window.")]
    Uncertain,
}

pub(super) async fn submit(
    worker: &ConnectedWorker,
    input: Option<(&dyn WorkerHost, &AgentCatalog)>,
    offer: Delivery,
    retrying: bool,
) -> Result<AttemptOutcome, ClientError> {
    let outcome = match input {
        Some((host, agents)) => {
            submit_body(
                host,
                agents,
                &offer,
                Duration::from_millis(azami_config::DEFAULT_DELIVERY_DEADLINE_MS.get()),
            )
            .await
        }
        None => Err(DirectFailure::WindowUnavailable),
    };
    let disposition = match outcome {
        Err(DirectFailure::WindowUnavailable) => AttemptOutcome::Retry,
        Err(DirectFailure::Uncertain) => AttemptOutcome::Uncertain,
        _ => AttemptOutcome::Complete,
    };
    if disposition == AttemptOutcome::Retry && retrying {
        return Ok(AttemptOutcome::Retry);
    }
    let (outcome, reason) = match outcome {
        Ok(()) => (DirectDeliveryOutcome::HandedOff, String::new()),
        Err(reason) => (DirectDeliveryOutcome::NotHandedOff, reason.to_string()),
    };
    worker
        .report_direct_delivery_outcome(ReportDirectDeliveryOutcomeRequest {
            delivery_id: offer.delivery_id,
            outcome: outcome.into(),
            reason,
            ..Default::default()
        })
        .await?;
    Ok(disposition)
}

async fn submit_body(
    host: &dyn WorkerHost,
    agents: &AgentCatalog,
    offer: &Delivery,
    budget: Duration,
) -> Result<(), DirectFailure> {
    let message = offer
        .message
        .as_option()
        .ok_or(DirectFailure::MissingBody)?;
    let target = TargetId(offer.pane_id.clone());
    let text = if offer.short_reference.is_empty() {
        message.body.clone()
    } else {
        azami_message::DeliveryFrame::append_reference(&message.body, &offer.short_reference)
    };
    let native = async {
        #[cfg(unix)]
        return crate::delivery::native_input::try_direct_input(
            host,
            agents,
            offer,
            &target,
            &text,
            Instant::now() + budget,
        )
        .await;
        #[cfg(not(unix))]
        {
            let _ = agents;
            SubmissionOutcome::Unavailable
        }
    };
    submit_current(native, async {
        // A direct handoff addresses the current agent at this target.
        host.submit(Submission {
            target: &target,
            expected_session: &SessionId(String::new()),
            text: &text,
            deadline: Instant::now() + budget,
        })
        .await
    })
    .await
}

async fn submit_current(
    native: impl Future<Output = SubmissionOutcome>,
    fallback: impl Future<Output = SubmissionOutcome>,
) -> Result<(), DirectFailure> {
    let native = native.await;
    if matches!(native, SubmissionOutcome::ConfirmedHandoff(_)) {
        return Ok(());
    }
    match (native, fallback.await) {
        (_, SubmissionOutcome::ConfirmedHandoff(_)) => Ok(()),
        (
            SubmissionOutcome::Unavailable | SubmissionOutcome::DefinitiveNonSubmission(_),
            SubmissionOutcome::Unavailable | SubmissionOutcome::DefinitiveNonSubmission(_),
        ) => Err(DirectFailure::WindowUnavailable),
        _ => Err(DirectFailure::Uncertain),
    }
}

// Track the lifetime of targets that have received offers. The existing
// observation stream invalidates retries when it sees a target disappear.
#[derive(Default)]
pub(super) struct DirectWindows(Mutex<HashMap<String, Arc<DirectWindow>>>);

#[derive(Default)]
struct DirectWindow {
    uncertain: Mutex<HashSet<String>>,
}

impl DirectWindows {
    pub(super) fn observe(&self, observation: &ObservationPayload) {
        match observation {
            ObservationPayload::Snapshot(panes) => {
                let present: HashSet<_> = panes.iter().map(|pane| pane.pane_id.as_str()).collect();
                self.0
                    .lock()
                    .unwrap()
                    .retain(|target, _| present.contains(target.as_str()));
            }
            ObservationPayload::PaneRemoved(target) => {
                self.0.lock().unwrap().remove(target);
            }
            _ => {}
        }
    }

    fn window(&self, target: &str) -> Arc<DirectWindow> {
        self.0
            .lock()
            .unwrap()
            .entry(target.into())
            .or_default()
            .clone()
    }

    fn is_open(&self, attempt: &Attempt) -> bool {
        self.0
            .lock()
            .unwrap()
            .get(&attempt.offer.pane_id)
            .is_some_and(|window| Arc::ptr_eq(window, &attempt.window))
    }
}

struct Attempt {
    offer: Delivery,
    window: Arc<DirectWindow>,
    retry_delay: Option<Duration>,
}

enum Event {
    Attempted(Attempt, Result<AttemptOutcome, ClientError>),
    RetryReady(Attempt),
}

#[derive(Default)]
pub(super) struct DirectDeliveries {
    windows: Arc<DirectWindows>,
    offers: HashMap<String, Arc<DirectWindow>>,
    waiting: HashMap<String, VecDeque<Attempt>>,
    events: JoinSet<Event>,
}

impl DirectDeliveries {
    pub(super) fn windows(&self) -> Arc<DirectWindows> {
        self.windows.clone()
    }

    pub(super) fn push<F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static>(
        &mut self,
        offer: Delivery,
        submit: &impl Fn(Delivery, bool) -> F,
    ) {
        let window = self.windows.window(&offer.pane_id);
        if window
            .uncertain
            .lock()
            .unwrap()
            .contains(&offer.delivery_id)
        {
            return;
        }
        if self
            .offers
            .get(&offer.delivery_id)
            .is_some_and(|current| Arc::ptr_eq(current, &window))
        {
            return;
        }
        self.offers
            .insert(offer.delivery_id.clone(), window.clone());
        self.enqueue(
            Attempt {
                offer,
                window,
                retry_delay: None,
            },
            submit,
        );
    }

    pub(super) async fn advance<
        F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static,
    >(
        &mut self,
        submit: &impl Fn(Delivery, bool) -> F,
    ) -> Result<(), ClientError> {
        let Some(event) = self.events.join_next().await else {
            return pending().await;
        };
        match event.map_err(|_| ClientError::Unavailable)? {
            Event::Attempted(mut attempt, result) => {
                let outcome = result?;
                let target = attempt.offer.pane_id.clone();
                self.take_next(&target, submit);
                if self.is_current(&attempt) {
                    match outcome {
                        AttemptOutcome::Retry => {
                            let delay = attempt.retry_delay.map_or(FIRST_RETRY, |delay| {
                                super::next_retry_delay(delay, MAX_RETRY)
                            });
                            attempt.retry_delay = Some(delay);
                            self.events.spawn(async move {
                                sleep(delay).await;
                                Event::RetryReady(attempt)
                            });
                        }
                        AttemptOutcome::Complete => {
                            self.offers.remove(&attempt.offer.delivery_id);
                        }
                        AttemptOutcome::Uncertain => {
                            attempt
                                .window
                                .uncertain
                                .lock()
                                .unwrap()
                                .insert(attempt.offer.delivery_id.clone());
                            self.offers.remove(&attempt.offer.delivery_id);
                        }
                    }
                }
            }
            Event::RetryReady(attempt) if self.is_current(&attempt) => {
                if self.windows.is_open(&attempt) {
                    self.enqueue(attempt, submit);
                } else {
                    self.offers.remove(&attempt.offer.delivery_id);
                }
            }
            Event::RetryReady(_) => {}
        }
        Ok(())
    }

    fn is_current(&self, attempt: &Attempt) -> bool {
        self.offers
            .get(&attempt.offer.delivery_id)
            .is_some_and(|window| Arc::ptr_eq(window, &attempt.window))
    }

    fn enqueue<F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static>(
        &mut self,
        attempt: Attempt,
        submit: &impl Fn(Delivery, bool) -> F,
    ) {
        match self.waiting.entry(attempt.offer.pane_id.clone()) {
            Entry::Occupied(mut entry) => entry.get_mut().push_back(attempt),
            Entry::Vacant(entry) => {
                entry.insert(VecDeque::new());
                self.start(attempt, submit);
            }
        }
    }

    fn take_next<F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static>(
        &mut self,
        target: &str,
        submit: &impl Fn(Delivery, bool) -> F,
    ) {
        while let Some(attempt) = self.waiting.get_mut(target).and_then(VecDeque::pop_front) {
            if self.is_current(&attempt) {
                if attempt.retry_delay.is_none() || self.windows.is_open(&attempt) {
                    self.start(attempt, submit);
                    return;
                }
                self.offers.remove(&attempt.offer.delivery_id);
            }
        }
        self.waiting.remove(target);
    }

    fn start<F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static>(
        &mut self,
        attempt: Attempt,
        submit: &impl Fn(Delivery, bool) -> F,
    ) {
        let delivery = submit(attempt.offer.clone(), attempt.retry_delay.is_some());
        self.events
            .spawn(async move { Event::Attempted(attempt, delivery.await) });
    }
}

#[cfg(test)]
mod tests {
    use std::{future::poll_fn, sync::Arc, task::Poll};

    use tokio::sync::{Notify, mpsc};

    use super::*;

    #[tokio::test]
    async fn direct_delivery_passes_the_full_text_and_reports_once() {
        use azami_plugin::{HandoffEvidence, HostFuture, HostUnavailable, ObservationSubscription};

        struct Terminal;

        impl WorkerHost for Terminal {
            fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
                panic!("fallback must not look up a session")
            }

            fn submit<'a>(
                &'a self,
                submission: Submission<'a>,
            ) -> HostFuture<'a, SubmissionOutcome> {
                Box::pin(async move {
                    assert_eq!(submission.target.0, "target");
                    assert_eq!(
                        submission.text,
                        "first line\nsecond line\n\n[azami-delivery:v3 1234abcd]"
                    );
                    SubmissionOutcome::ConfirmedHandoff(HandoffEvidence {
                        receipt_id: None,
                        observed_at: None,
                    })
                })
            }
        }

        let capabilities: Vec<_> = crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain(["worker.direct-delivery", "worker.observations"])
            .collect();
        let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_capabilities(
            vec![(
                "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
                "200 OK",
                "application/proto",
                Vec::new(),
            )],
            &capabilities,
        )
        .await;
        assert!(worker.supports_direct_delivery());
        let mut offer = Delivery {
            delivery_id: "delivery".into(),
            action: azami_client::DeliveryAction::DirectHandOff.into(),
            pane_id: "target".into(),
            expected_session_id: "previous".into(),
            short_reference: "1234abcd".into(),
            ..Default::default()
        };
        offer.message.get_or_insert_default().body = "first line\nsecond line".into();
        submit(
            &worker,
            Some((&Terminal, &AgentCatalog::bundled().unwrap())),
            offer,
            false,
        )
        .await
        .unwrap();
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 1);
        let mut expected = Vec::new();
        crate::delivery::tests::append_fixture_field(&mut expected, 0x0a, b"delivery");
        crate::delivery::tests::append_fixture_field(
            &mut expected,
            0x12,
            worker.generation().as_bytes(),
        );
        expected.extend([0x18, DirectDeliveryOutcome::HandedOff as u8]);
        assert_eq!(requests[0], expected);
    }

    #[tokio::test]
    async fn native_acceptance_skips_the_terminal_fallback() {
        let accepted = SubmissionOutcome::ConfirmedHandoff(azami_plugin::HandoffEvidence {
            receipt_id: None,
            observed_at: None,
        });
        submit_current(std::future::ready(accepted), async {
            panic!("native acceptance must not submit the body twice")
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn a_blocked_agent_can_retry_after_one_fallback() {
        let attempts = std::cell::Cell::new(0);
        let result = submit_current(std::future::ready(SubmissionOutcome::Unavailable), async {
            attempts.set(attempts.get() + 1);
            SubmissionOutcome::DefinitiveNonSubmission(
                azami_plugin::NonSubmissionReason::AgentBlocked,
            )
        })
        .await;
        assert!(matches!(result, Err(DirectFailure::WindowUnavailable)));
        assert_eq!(attempts.get(), 1);
    }

    #[tokio::test]
    async fn a_possible_submission_is_not_a_retryable_failure() {
        for (native, terminal) in [
            (SubmissionOutcome::Uncertain, SubmissionOutcome::Unavailable),
            (SubmissionOutcome::Unavailable, SubmissionOutcome::Uncertain),
        ] {
            let result =
                submit_current(std::future::ready(native), std::future::ready(terminal)).await;
            assert!(matches!(result, Err(DirectFailure::Uncertain)));
        }
    }

    #[tokio::test]
    async fn a_waiting_target_does_not_hold_up_another_target() {
        let mut deliveries = DirectDeliveries::default();
        let first_released = Arc::new(Notify::new());
        let (started, mut received) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, _retrying| {
            let first_released = first_released.clone();
            let started = started.clone();
            async move {
                let first = offer.delivery_id == "first";
                started.send(offer.delivery_id).unwrap();
                if first {
                    first_released.notified().await;
                }
                Ok(AttemptOutcome::Complete)
            }
        };
        for (delivery_id, target) in [("first", "a"), ("second", "a"), ("other", "b")] {
            deliveries.push(
                Delivery {
                    delivery_id: delivery_id.into(),
                    pane_id: target.into(),
                    ..Default::default()
                },
                &submit,
            );
        }

        deliveries.advance(&submit).await.unwrap();
        let mut initial = [
            received.recv().await.unwrap(),
            received.recv().await.unwrap(),
        ];
        initial.sort();
        assert_eq!(initial, ["first", "other"]);
        let advance = deliveries.advance(&submit);
        tokio::pin!(advance);
        assert!(
            poll_fn(|cx| Poll::Ready(advance.as_mut().poll(cx)))
                .await
                .is_pending()
        );
        first_released.notify_one();
        advance.await.unwrap();
        assert_eq!(received.recv().await.as_deref(), Some("second"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_delivery_retries_after_later_input_to_the_same_target() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::time::Instant;

        let mut deliveries = DirectDeliveries::default();
        let attempts = Arc::new(AtomicUsize::new(0));
        let (sent, mut received) = mpsc::unbounded_channel();
        let start = Instant::now();
        let submit = |offer: Delivery, retrying| {
            let attempts = attempts.clone();
            let sent = sent.clone();
            async move {
                let failed =
                    offer.delivery_id == "first" && attempts.fetch_add(1, Ordering::Relaxed) < 2;
                sent.send((
                    offer.delivery_id,
                    offer.short_reference,
                    retrying,
                    start.elapsed(),
                ))
                .unwrap();
                Ok(if failed {
                    AttemptOutcome::Retry
                } else {
                    AttemptOutcome::Complete
                })
            }
        };
        for id in ["first", "later"] {
            deliveries.push(
                Delivery {
                    delivery_id: id.into(),
                    pane_id: "same".into(),
                    short_reference: "same-ref".into(),
                    ..Default::default()
                },
                &submit,
            );
        }
        for _ in 0..6 {
            deliveries.advance(&submit).await.unwrap();
        }
        let started: Vec<_> = std::iter::from_fn(|| received.try_recv().ok()).collect();
        assert_eq!(
            started,
            [
                (
                    "first".to_owned(),
                    "same-ref".to_owned(),
                    false,
                    Duration::ZERO
                ),
                (
                    "later".to_owned(),
                    "same-ref".to_owned(),
                    false,
                    Duration::ZERO
                ),
                ("first".to_owned(), "same-ref".to_owned(), true, FIRST_RETRY),
                (
                    "first".to_owned(),
                    "same-ref".to_owned(),
                    true,
                    FIRST_RETRY * 3
                ),
            ]
        );
        assert!(deliveries.offers.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn removing_a_target_cancels_its_pending_retry() {
        let mut deliveries = DirectDeliveries::default();
        let submit = |_: Delivery, retrying: bool| async move {
            assert!(!retrying, "the removed target must not retry");
            Ok(AttemptOutcome::Retry)
        };
        deliveries.push(
            Delivery {
                delivery_id: "first".into(),
                pane_id: "closed".into(),
                ..Default::default()
            },
            &submit,
        );
        deliveries.advance(&submit).await.unwrap();
        deliveries
            .windows()
            .observe(&ObservationPayload::PaneRemoved("closed".into()));
        deliveries.advance(&submit).await.unwrap();
        assert!(deliveries.events.is_empty());
        assert!(deliveries.offers.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_uncertain_delivery_ignores_reoffers_in_the_same_window() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let mut deliveries = DirectDeliveries::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let submit = |_: Delivery, retrying: bool| {
            let calls = calls.clone();
            async move {
                assert!(!retrying);
                calls.fetch_add(1, Ordering::Relaxed);
                Ok(AttemptOutcome::Uncertain)
            }
        };
        let offer = Delivery {
            delivery_id: "uncertain".into(),
            pane_id: "pane".into(),
            ..Default::default()
        };
        deliveries.push(offer.clone(), &submit);
        deliveries.advance(&submit).await.unwrap();
        deliveries.push(offer, &submit);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(deliveries.events.is_empty());
    }
}
