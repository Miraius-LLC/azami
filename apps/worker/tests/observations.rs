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
