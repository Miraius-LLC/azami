use std::{
    future::ready,
    num::NonZeroU64,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use azami_client::{
    ReadPickerViewRequest, ReadPickerViewResponse, SeatAdd, SeatTarget, StartRunRequest,
};
use azami_formation::RunId;
use azami_plugin::{
    ContinuityLost, HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot,
    ObservationSubscription, ObservationUpdates, PaneObservation, SessionId, SessionObservation,
    Submission, SubmissionOutcome, TargetId, WorkerHost,
    worker::{OwnedLaunch, OwnedLaunchProvider},
};
use tokio::sync::{mpsc, oneshot, watch};

use super::*;

struct OwnedHost {
    launches: watch::Sender<Option<OwnedLaunch>>,
    snapshots: AtomicUsize,
}

struct LaunchUpdates {
    launches: watch::Receiver<Option<OwnedLaunch>>,
    pane: PaneObservation,
}

impl WorkerHost for OwnedHost {
    fn supports_owned_observations(&self) -> bool {
        true
    }

    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        let number = self.snapshots.fetch_add(1, Ordering::Relaxed) + 1;
        let pane = PaneObservation {
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::Adapter,
            window_id: None,
            workspace_id: None,
            target: TargetId("owned-pane".into()),
            label: Some(format!("snapshot-{number}")),
            session: None,
        };
        Box::pin(ready(Ok(ObservationSubscription {
            initial: ObservationSnapshot {
                panes: vec![
                    PaneObservation {
                        alternate_target_id: None,
                        kind: azami_plugin::worker::TargetKind::Adapter,
                        window_id: None,
                        workspace_id: None,
                        target: TargetId("lead-pane".into()),
                        label: None,
                        session: Some(SessionObservation {
                            ended_predecessor: None,
                            window_rebind_verified: false,
                            id: SessionId("lead-session".into()),
                            agent_label: Some("claude-code".into()),
                            activity: None,
                        }),
                    },
                    pane.clone(),
                ],
            },
            updates: Box::new(LaunchUpdates {
                launches: self.launches.subscribe(),
                pane,
            }),
        })))
    }

    fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        panic!("owned seating must never submit input")
    }
}

impl ObservationUpdates for LaunchUpdates {
    fn qualified_foreground_process(&self, target: &TargetId) -> Option<(u32, NonZeroU64)> {
        (target.0 == "lead-pane").then_some((std::process::id(), NonZeroU64::MIN))
    }

    fn owned_launch(&self, target: &TargetId) -> Option<OwnedLaunch> {
        (target == &self.pane.target)
            .then(|| self.launches.borrow().clone())
            .flatten()
    }

    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        Box::pin(async {
            self.launches
                .changed()
                .await
                .map_err(|_| ContinuityLost::Disconnected)?;
            Ok(ObservationChange::PaneUpdated(self.pane.clone()))
        })
    }
}

#[track_caller]
fn seat(view: &ReadPickerViewResponse, pane: &str, role: &str) -> SeatAdd {
    let row = view
        .panes
        .iter()
        .find(|entry| entry.pane.pane_id == pane)
        .unwrap();
    SeatAdd {
        role_id: role.into(),
        member_id: format!("fixture-{role}"),
        target: SeatTarget {
            node_id: row.node_id.clone(),
            pane_id: pane.into(),
            session_id: row.pane.session.session_id.clone(),
            binding_revision: row.binding_revision.clone().unwrap_or_else(|| {
                panic!("picker row for {pane} has no binding revision: {row:?}")
            }),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

async fn picker_when(
    mut observe: impl AsyncFnMut() -> Option<ReadPickerViewResponse>,
    ready: impl Fn(&ReadPickerViewResponse) -> bool,
) -> ReadPickerViewResponse {
    timeout(Duration::from_secs(10), async {
        loop {
            if let Some(view) = observe().await
                && ready(&view)
            {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap()
}

async fn enrolled_observations(
    client: &Client,
    pane: &str,
    session: &str,
) -> Option<ReadPickerViewResponse> {
    let source = azami_cli::enrolled_create_source((pane, session), &()).unwrap();
    match client
        .read_picker_view(ReadPickerViewRequest {
            worker_create: Some(source).into(),
            enrolled_current_panes: true,
            ..Default::default()
        })
        .await
    {
        Ok(view) => Some(view),
        Err(azami_client::ClientError::MemberBinding(
            azami_client::MemberBindingFailure::ObservationUnavailable(_),
        )) => None,
        Err(error) => panic!("reading scoped Worker observations: {error:?}"),
    }
}

#[tokio::test]
async fn reconnect_first_snapshot_cannot_seat_a_launch_still_registered_under_the_old_generation() {
    let fixture = ServerFixture::new("owned-reconnect");
    let server = fixture.start_without_saved_operator().await;
    let enrolled = fixture.enroll_worker().await;
    let client = Client::new(
        &fixture.origin,
        2_000,
        Credential::Worker(enrolled.credential),
    )
    .unwrap()
    .with_owned_observations(true);
    let (registered, _) = watch::channel(None);
    let (connected, mut generations) = mpsc::unbounded_channel();
    let (stop, done) = oneshot::channel();
    let worker = {
        let client = client.clone();
        let registered = registered.clone();
        async move {
            let host = OwnedHost {
                launches: registered.clone(),
                snapshots: AtomicUsize::new(0),
            };
            azami_worker::run_connection_with_host(
                &client,
                azami_config::WorkerTiming {
                    heartbeat_interval_ms: NonZeroU64::new(500).unwrap(),
                    reconnect_initial_delay: Duration::from_millis(25),
                    reconnect_max_delay: Duration::from_millis(100),
                    ..azami_config::WorkerDeployment::default().resolve().unwrap()
                },
                Some(Box::new(host)),
                async {
                    let _ = done.await;
                },
                move |worker| {
                    let generation: Arc<str> = worker.generation().into();
                    // Keep the old relay's ownership entry until the new snapshot is inspected.
                    registered.send_if_modified(|launch| {
                        if launch.is_some() {
                            return false;
                        }
                        *launch = Some(OwnedLaunch {
                            id: [1; 16],
                            provider: OwnedLaunchProvider::Codex,
                            connection_generation: Arc::clone(&generation),
                            task_delivery_supported: false,
                            message_delivery_supported: false,
                            ended_launch_id: None,
                        });
                        true
                    });
                    connected.send(generation).unwrap();
                },
                async |_| panic!("owned observations must never submit input"),
            )
            .await
        }
    };
    let check = async {
        let first_generation = timeout(Duration::from_secs(10), generations.recv())
            .await
            .unwrap()
            .unwrap();
        let initial = picker_when(
            || enrolled_observations(&client, "lead-pane", "lead-session"),
            |view| {
                view.panes
                    .iter()
                    .any(|row| row.pane.pane_id == "owned-pane" && row.binding_revision.is_some())
            },
        )
        .await;
        let stale = seat(&initial, "owned-pane", "review");
        let old_label = initial
            .panes
            .iter()
            .find(|row| row.pane.pane_id == "owned-pane")
            .unwrap()
            .pane
            .label
            .clone();

        // Replace the generation from a separate connection; the original Worker reconnects
        // with the same observation producer and the held registration.
        let _intervening = client.connect_observing_worker(report()).await.unwrap();
        let generation = timeout(Duration::from_secs(10), generations.recv())
            .await
            .unwrap()
            .unwrap();
        assert_ne!(generation, first_generation);
        let restarted = picker_when(
            || enrolled_observations(&client, "lead-pane", "lead-session"),
            |view| {
                view.panes
                    .iter()
                    .any(|row| row.pane.pane_id == "owned-pane" && row.pane.label != old_label)
            },
        )
        .await;
        let unready = restarted
            .panes
            .iter()
            .find(|row| row.pane.pane_id == "owned-pane")
            .unwrap();
        assert_eq!(
            registered.borrow().as_ref().unwrap().connection_generation,
            first_generation
        );
        assert!(unready.pane.session.as_option().is_none());
        assert!(unready.binding_revision.is_none());

        let start = |lead, review| {
            StartRunRequest {
        team_name: "owned-reconnect".into(),
        command_id: "owned-reconnect".into(),
        formation_toml: "version = 1\nid = 'fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
        initial_seats: vec![lead, review],
        worker_create: Some(azami_cli::enrolled_create_source(("lead-pane", "lead-session"), &"owned-reconnect").unwrap()).into(),
        ..Default::default()
    }
        };
        assert!(
            client
                .start_run(start(seat(&restarted, "lead-pane", "lead"), stale))
                .await
                .is_err()
        );
        let run = RunId("run:owned-reconnect".into());
        let storage = azami_storage::Storage::open_ledger(
            &fixture.database_url,
            azami_storage::MigrationMode::Explicit,
        )
        .await
        .unwrap();
        assert!(storage.read_run_events(&run).await.unwrap().is_empty());

        registered.send_replace(Some(OwnedLaunch {
            id: [2; 16],
            provider: OwnedLaunchProvider::Codex,
            connection_generation: generation,
            task_delivery_supported: false,
            message_delivery_supported: false,
            ended_launch_id: None,
        }));
        let refreshed = picker_when(
            || enrolled_observations(&client, "lead-pane", "lead-session"),
            |view| {
                view.panes
                    .iter()
                    .any(|row| row.pane.pane_id == "owned-pane" && row.binding_revision.is_some())
            },
        )
        .await;
        let target = seat(&refreshed, "owned-pane", "review");
        assert_eq!(
            target.target.session_id,
            format!("owned:codex:{}", "02".repeat(16))
        );
        let committed = client
            .start_run(start(seat(&refreshed, "lead-pane", "lead"), target))
            .await
            .unwrap();
        assert_eq!(committed.run_id, run.0);
        assert_eq!(storage.read_run_events(&run).await.unwrap().len(), 3);
        stop.send(()).unwrap();
    };
    let worker = Box::pin(worker);
    timeout(Duration::from_secs(30), async {
        let (result, ()) = tokio::join!(worker, check);
        result.unwrap();
    })
    .await
    .unwrap();
    server.abort();
}
