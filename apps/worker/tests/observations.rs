use std::{
    collections::VecDeque,
    future::{Future, pending, ready},
    task::{Context, Poll, Waker},
};

use azami_plugin::{
    ContinuityLost, HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot,
    ObservationSubscription, ObservationUpdates, PaneObservation, SessionId, SessionObservation,
    Submission, SubmissionOutcome, TargetId, WorkerHost,
};
use azami_worker::WorkerObservations;

struct Host(ObservationSnapshot, Updates);

#[derive(Clone)]
enum Updates {
    Steps(VecDeque<Result<ObservationChange, ContinuityLost>>),
    Pending,
}

impl ObservationUpdates for Updates {
    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        match self {
            Self::Steps(steps) => {
                Box::pin(ready(steps.pop_front().expect("unexpected provider poll")))
            }
            Self::Pending => Box::pin(pending()),
        }
    }
}

impl WorkerHost for Host {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(ready(Ok(ObservationSubscription {
            initial: self.0.clone(),
            updates: Box::new(self.1.clone()),
        })))
    }

    fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        panic!("observations must not submit input")
    }
}

fn poll_ready<F: Future>(future: F) -> F::Output {
    match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the fixture must be ready"),
    }
}

fn pane(target: &str, session: &str) -> PaneObservation {
    PaneObservation {
        target: TargetId(target.to_owned()),
        label: None,
        session: Some(SessionObservation {
            id: SessionId(session.to_owned()),
            agent_label: Some("fixture-agent".to_owned()),
            activity: None,
        }),
    }
}

#[test]
fn projects_initial_panes_and_applies_updates_in_order() {
    let original = pane("first", "old-session");
    let replacement = pane("first", "new-session");
    let second = pane("second", "unrelated-session");
    let host = Host(
        ObservationSnapshot {
            panes: vec![original.clone(), second.clone()],
        },
        Updates::Steps(VecDeque::from([
            Ok(ObservationChange::PaneUpdated(replacement.clone())),
            Ok(ObservationChange::PaneRemoved(second.target.clone())),
        ])),
    );
    let mut observed = poll_ready(WorkerObservations::subscribe(&host)).unwrap();
    assert_eq!(observed.current_panes().unwrap().count(), 2);
    assert_eq!(observed.current_pane(&original.target), Some(&original));

    assert_eq!(
        poll_ready(observed.next_change()),
        Ok(ObservationChange::PaneUpdated(replacement.clone()))
    );
    assert_eq!(
        observed.current_pane(&replacement.target),
        Some(&replacement)
    );
    assert_eq!(observed.current_pane(&second.target), Some(&second));

    assert_eq!(
        poll_ready(observed.next_change()),
        Ok(ObservationChange::PaneRemoved(second.target.clone()))
    );
    assert!(observed.current_pane(&second.target).is_none());
}

#[test]
fn only_a_fresh_subscription_restores_observations_after_continuity_loss() {
    for reason in [ContinuityLost::Gap, ContinuityLost::Disconnected] {
        let old = pane("first", "old-session");
        let new = pane("first", "new-session");
        let host = Host(
            ObservationSnapshot {
                panes: vec![old.clone()],
            },
            Updates::Steps(VecDeque::from([Err(reason)])),
        );
        let mut observed = poll_ready(WorkerObservations::subscribe(&host)).unwrap();

        assert_eq!(poll_ready(observed.next_change()), Err(reason));
        assert!(observed.current_panes().is_none());
        assert!(observed.current_pane(&old.target).is_none());
        assert_eq!(poll_ready(observed.next_change()), Err(reason));

        let replacement = Host(
            ObservationSnapshot {
                panes: vec![new.clone()],
            },
            Updates::Steps(VecDeque::new()),
        );
        let resumed = poll_ready(WorkerObservations::subscribe(&replacement)).unwrap();
        assert_eq!(resumed.current_pane(&old.target), Some(&new));
    }
}

#[test]
fn cancelling_an_in_flight_read_requires_a_fresh_snapshot() {
    let original = pane("first", "old-session");
    let host = Host(
        ObservationSnapshot {
            panes: vec![original],
        },
        Updates::Pending,
    );
    let mut observed = poll_ready(WorkerObservations::subscribe(&host)).unwrap();

    let mut in_flight = Box::pin(observed.next_change());
    assert!(
        in_flight
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    drop(in_flight);

    assert!(observed.current_panes().is_none());
    assert_eq!(poll_ready(observed.next_change()), Err(ContinuityLost::Gap));
}

#[test]
#[ignore = "opt-in latency measurement"]
fn measure_worker_snapshot_to_current() {
    use std::{hint::black_box, time::Instant};

    const WARMUP: usize = 20;
    const SAMPLE_COUNT: usize = 200;

    let expected = pane("w1:p1", "bound");
    let host = Host(
        ObservationSnapshot {
            panes: vec![expected.clone()],
        },
        Updates::Pending,
    );

    let mut samples = Vec::with_capacity(SAMPLE_COUNT);
    for iteration in 0..WARMUP + SAMPLE_COUNT {
        let started = Instant::now();
        let observed = poll_ready(WorkerObservations::subscribe(black_box(&host))).unwrap();
        let current = black_box(observed.current_pane(&expected.target));
        let elapsed = started.elapsed();
        assert_eq!(current, Some(&expected));
        if iteration >= WARMUP {
            samples.push(elapsed.as_nanos());
        }
    }

    samples.sort_unstable();
    let quantile =
        |percent: usize| samples[(SAMPLE_COUNT * percent).div_ceil(100) - 1] as f64 / 1_000.0;
    println!(
        "worker snapshot to current: n={SAMPLE_COUNT} p50={:.3} us p95={:.3} us p99={:.3} us",
        quantile(50),
        quantile(95),
        quantile(99)
    );
}

#[test]
fn verifies_only_the_expected_live_session() {
    use azami_worker::verify_local_binding;

    let pane_id = TargetId("first".to_owned());
    let session_id = SessionId("expected".to_owned());
    let host = Host(
        ObservationSnapshot {
            panes: vec![pane("first", "expected"), pane("other", "unrelated")],
        },
        Updates::Pending,
    );
    assert!(poll_ready(verify_local_binding(&host, &pane_id, &session_id)).unwrap());

    let replacement = Host(
        ObservationSnapshot {
            panes: vec![pane("first", "replacement"), pane("other", "expected")],
        },
        Updates::Pending,
    );
    assert!(!poll_ready(verify_local_binding(&replacement, &pane_id, &session_id)).unwrap());
}

#[test]
fn refuses_ambiguous_or_missing_live_bindings() {
    use azami_worker::verify_local_binding;

    let pane_id = TargetId("first".to_owned());
    let session_id = SessionId("expected".to_owned());
    for panes in [
        Vec::new(),
        vec![PaneObservation {
            session: None,
            ..pane("first", "expected")
        }],
        vec![pane("first", "replacement"), pane("first", "expected")],
    ] {
        let host = Host(ObservationSnapshot { panes }, Updates::Pending);
        assert!(!poll_ready(verify_local_binding(&host, &pane_id, &session_id)).unwrap());
    }
}

#[test]
fn credential_recovery_requests_only_the_same_verified_binding() {
    use std::cell::Cell;

    use azami_worker::request_member_credential;

    let target = TargetId("first".to_owned());
    let session = SessionId("expected".to_owned());
    let requests = Cell::new(0);
    let host = |session_id: &str| {
        Host(
            ObservationSnapshot {
                panes: vec![pane("first", session_id)],
            },
            Updates::Pending,
        )
    };

    let issue = async |target: &TargetId, session: &SessionId| {
        assert_eq!(target.0, "first");
        assert_eq!(session.0, "expected");
        requests.set(requests.get() + 1);
        Err(azami_worker::ServerFailure::MemberCredentialRejected)
    };
    assert!(matches!(
        poll_ready(request_member_credential(
            &host("expected"),
            &target,
            &session,
            issue,
        )),
        Err(azami_worker::ServerFailure::MemberCredentialRejected)
    ));
    assert!(matches!(
        poll_ready(request_member_credential(
            &host("replacement"),
            &target,
            &session,
            issue,
        )),
        Ok(None)
    ));
    assert_eq!(requests.get(), 1);
}

#[test]
fn exchange_stops_before_using_client_when_the_local_session_has_changed() {
    use azami_client::{Client, Credential};
    use azami_worker::{ServerFailure, exchange_member_credential};

    // A Client credential is rejected by the exchange before any network I/O.
    let client = Client::new(
        "http://127.0.0.1:9",
        500,
        Credential::Client("fixture".into()),
    )
    .unwrap();
    let pane_id = TargetId("first".into());
    let session = SessionId("expected".into());
    let host = |actual| {
        Host(
            ObservationSnapshot {
                panes: vec![pane("first", actual)],
            },
            Updates::Pending,
        )
    };
    assert!(matches!(
        poll_ready(exchange_member_credential(
            &host("replacement"),
            &client,
            "run",
            "member",
            &pane_id,
            &session
        )),
        Ok(None)
    ));
    assert!(matches!(
        poll_ready(exchange_member_credential(
            &host("expected"),
            &client,
            "run",
            "member",
            &pane_id,
            &session
        )),
        Err(ServerFailure::AuthenticationFailed)
    ));
}
