use std::{
    future::ready,
    num::NonZeroU64,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use azami_client::{
    ApplySeatingPlanRequest, ObservationFreshness, ReadPickerViewRequest, ReadPickerViewResponse,
    SeatAdd, SeatTarget, SeatingChange, StartRunRequest,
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

type PaneChanges = mpsc::UnboundedReceiver<Result<ObservationChange, ContinuityLost>>;
type AdapterSnapshots = mpsc::UnboundedReceiver<(Vec<PaneObservation>, PaneChanges)>;

struct ReconnectingAdapter {
    first: std::sync::atomic::AtomicBool,
    snapshots: tokio::sync::Mutex<AdapterSnapshots>,
}

struct AdapterUpdates(PaneChanges);

impl ObservationUpdates for AdapterUpdates {
    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        Box::pin(async {
            self.0
                .recv()
                .await
                .unwrap_or(Err(ContinuityLost::Disconnected))
        })
    }
}

impl WorkerHost for ReconnectingAdapter {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(async {
            if self.first.swap(false, Ordering::Relaxed) {
                return Err(HostUnavailable);
            }
            let (panes, updates) = self
                .snapshots
                .lock()
                .await
                .recv()
                .await
                .ok_or(HostUnavailable)?;
            Ok(ObservationSubscription {
                initial: ObservationSnapshot { panes },
                updates: Box::new(AdapterUpdates(updates)),
            })
        })
    }

    fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        panic!("observation must not submit input")
    }
}

#[tokio::test]
async fn independent_launch_keeps_its_revision_when_the_terminal_source_changes() {
    use azami_client::{
        ObservedPane, ObservedSession, WorkerObservationOutcome, WorkerObservationReport,
        formation_entry::{Intent, PrepareFormationEntryRequest},
    };
    use azami_worker::{IndependentLaunchChange, ObservationSources};

    const LAUNCH: [u8; 16] = [3; 16];
    let native_id = format!("native-launch:{}", "03".repeat(16));
    let native_session = format!("owned:codex:{}", "03".repeat(16));
    let legacy_id = "w1:p4";
    let legacy_session = "adapter-session";
    let fixture = ServerFixture::new("mixed-observations");
    let _server = fixture.start_without_saved_operator().await;
    let enrolled = fixture.enroll_worker().await;
    let client = Client::new(
        &fixture.origin,
        2_000,
        Credential::Worker(enrolled.credential),
    )
    .unwrap();
    let (snapshots, receive_snapshots) = mpsc::unbounded_channel();
    let adapter = ReconnectingAdapter {
        first: std::sync::atomic::AtomicBool::new(true),
        snapshots: tokio::sync::Mutex::new(receive_snapshots),
    };
    let (native, independent) = mpsc::channel(8);
    let (ready, mut generations) = mpsc::unbounded_channel();
    let (stop, done) = oneshot::channel();
    let timing = azami_config::WorkerTiming {
        heartbeat_interval_ms: NonZeroU64::new(500).unwrap(),
        reconnect_initial_delay: Duration::from_millis(25),
        reconnect_max_delay: Duration::from_millis(100),
        ..azami_config::WorkerDeployment::default().resolve().unwrap()
    };
    let worker = azami_worker::run_connection_with_observation_sources(
        &client,
        timing,
        ObservationSources {
            terminal: Some(Box::new(adapter)),
            independent: Some(independent),
        },
        async {
            let _ = done.await;
        },
        |worker| ready.send(Arc::<str>::from(worker.generation())).unwrap(),
        async |_| panic!("observation must not submit input"),
    );
    let pane = |id: &str, session: &str| PaneObservation {
        alternate_target_id: None,
        kind: azami_plugin::worker::TargetKind::Adapter,
        window_id: None,
        workspace_id: None,
        target: TargetId(id.into()),
        label: None,
        session: Some(SessionObservation {
            ended_predecessor: None,
            window_rebind_verified: false,
            id: SessionId(session.into()),
            agent_label: None,
            activity: None,
        }),
    };
    let launch = |id, generation| {
        IndependentLaunchChange::Upsert(OwnedLaunch {
            id,
            provider: OwnedLaunchProvider::Codex,
            connection_generation: generation,
            task_delivery_supported: false,
            message_delivery_supported: false,
            ended_launch_id: None,
        })
    };
    let start = |name: &str, initial_seats| StartRunRequest {
        team_name: name.into(),
        command_id: name.into(),
        formation_toml: concat!(
            "version = 1\nid = 'fixture'\ncoordinator = 'lead'\n",
            "[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n",
        )
        .into(),
        initial_seats,
        ..Default::default()
    };
    let check = async {
        let generation = generations.recv().await.unwrap();
        native
            .send(launch(LAUNCH, generation.clone()))
            .await
            .unwrap();
        let first = picker_when(
            || enrolled_observations(&client, &native_id, &native_session),
            |view| {
                view.panes
                    .iter()
                    .any(|row| row.pane.pane_id == native_id && row.binding_revision.is_some())
            },
        )
        .await;
        let original = seat(&first, &native_id, "review").target;
        assert_eq!(original.session_id, native_session);
        assert_eq!(first.panes.len(), 1);

        let (changes, updates) = mpsc::unbounded_channel();
        snapshots
            .send((
                vec![
                    pane(&native_id, "conflict"),
                    pane(legacy_id, legacy_session),
                ],
                updates,
            ))
            .unwrap();
        let initial = picker_when(
            || enrolled_observations(&client, &native_id, &native_session),
            |view| view.panes.iter().any(|row| row.pane.pane_id == legacy_id),
        )
        .await;
        assert_eq!(initial.panes.len(), 2);
        assert_eq!(seat(&initial, &native_id, "review").target, original);
        assert_eq!(
            seat(&initial, legacy_id, "lead").target.session_id,
            legacy_session
        );

        changes
            .send(Ok(ObservationChange::PaneUpdated(pane(
                &native_id,
                "other-conflict",
            ))))
            .unwrap();
        changes
            .send(Ok(ObservationChange::PaneUpdated(pane(
                legacy_id,
                "adapter-updated",
            ))))
            .unwrap();
        let updated = picker_when(
            || enrolled_observations(&client, &native_id, &native_session),
            |view| {
                view.panes.iter().any(|row| {
                    row.pane.pane_id == legacy_id
                        && row.pane.session.session_id == "adapter-updated"
                })
            },
        )
        .await;
        assert_eq!(seat(&updated, &native_id, "review").target, original);
        assert_eq!(updated.panes.len(), 2);

        // Keep the coordinator on its own Node so the adapter's continuity
        // loss only tests the destination and does not invalidate the caller.
        let coordinator =
            super::super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
        let coordinator = Client::new(
            &fixture.origin,
            2_000,
            Credential::Worker(coordinator.credential),
        )
        .unwrap();
        let coordinator_connection = coordinator
            .connect_observing_worker(report())
            .await
            .unwrap();
        assert_eq!(
            coordinator_connection
                .report_observations(
                    1,
                    WorkerObservationReport::Snapshot(Box::new(
                        azami_client::ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "coordinator-pane".into(),
                                session: ObservedSession {
                                    session_id: "coordinator-session".into(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        }
                    )),
                )
                .await
                .unwrap(),
            WorkerObservationOutcome::Accepted
        );
        let ready_coordinator = picker_when(
            || enrolled_observations(&coordinator, "coordinator-pane", "coordinator-session"),
            |view| {
                view.panes.iter().any(|row| {
                    row.pane.pane_id == "coordinator-pane" && row.binding_revision.is_some()
                })
            },
        )
        .await;
        let mut request = start(
            "adapter-gap",
            vec![seat(&ready_coordinator, "coordinator-pane", "lead")],
        );
        request.worker_create = Some(
            azami_cli::enrolled_create_source(
                ("coordinator-pane", "coordinator-session"),
                &request.command_id,
            )
            .unwrap(),
        )
        .into();
        let team = coordinator.start_run(request).await.unwrap();
        let seating_view = async || {
            let intent = Intent::MemberSeating(br#"[2,[],[],[]]"#);
            coordinator
                .clone()
                .prepare_formation_entry(PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: team.run_id.clone(),
                    pane_id: "coordinator-pane".into(),
                    session_id: "coordinator-session".into(),
                    command_id: "observe-adapter-gap-fixture".into(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .await
                .unwrap()
                .unwrap()
                .scope
                .seating_view
                .into_option()
        };

        changes.send(Err(ContinuityLost::Gap)).unwrap();
        changes
            .send(Ok(ObservationChange::PaneUpdated(pane(
                &native_id,
                "delayed-conflict",
            ))))
            .unwrap();
        changes
            .send(Ok(ObservationChange::PaneUpdated(pane(
                legacy_id, "delayed",
            ))))
            .unwrap();
        changes
            .send(Ok(ObservationChange::PaneRemoved(TargetId(
                native_id.clone(),
            ))))
            .unwrap();
        changes
            .send(Ok(ObservationChange::PaneRemoved(TargetId(
                legacy_id.into(),
            ))))
            .unwrap();
        let independent_only = picker_when(seating_view, |view| {
            view.panes.len() == 2 && view.panes.iter().any(|row| row.pane.pane_id == native_id)
        })
        .await;
        assert_eq!(
            seat(&independent_only, &native_id, "review").target,
            original
        );
        changes.closed().await;
        let original_review = SeatAdd {
            target: original.clone(),
            ..seat(&independent_only, &native_id, "review")
        };
        let seating = seating_view().await.unwrap();
        let selection = serde_json::json!([
            2,
            [["review", original_review.member_id, native_id]],
            [],
            []
        ])
        .to_string()
        .into_bytes();
        let intent = Intent::MemberSeating(&selection);
        let command = "seat-during-adapter-gap";
        let prepared = coordinator
            .clone()
            .prepare_formation_entry(PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: team.run_id.clone(),
                pane_id: "coordinator-pane".into(),
                session_id: "coordinator-session".into(),
                command_id: command.into(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .await
            .unwrap()
            .unwrap();
        prepared
            .execute_task_completion(
                ApplySeatingPlanRequest {
                    command_id: command.into(),
                    run_id: team.run_id.clone(),
                    seating_plan_revision: seating.seating.seating_plan_revision.clone(),
                    changes: vec![SeatingChange {
                        action: original_review.into(),
                        ..Default::default()
                    }],
                    seating_intent: Some(selection),
                    ..Default::default()
                }
                .into(),
            )
            .await
            .unwrap();
        let seated_during_gap = seating_view().await.unwrap();
        assert!(seated_during_gap.seating.seats.iter().any(|seat| {
            seat.role_id == "review"
                && seat.pane_id == native_id
                && seat.session_id == native_session
        }));

        let (changes, updates) = mpsc::unbounded_channel();
        snapshots
            .send((vec![pane(legacy_id, legacy_session)], updates))
            .unwrap();
        let recovered = picker_when(seating_view, |view| {
            view.panes.iter().any(|row| row.pane.pane_id == legacy_id)
        })
        .await;
        assert_eq!(seat(&recovered, &native_id, "review").target, original);
        let old_adapter = seat(&recovered, legacy_id, "lead").target;

        let _replacement = client.connect_observing_worker(report()).await.unwrap();
        let replacement_generation = generations.recv().await.unwrap();
        assert_ne!(generation, replacement_generation);
        changes.closed().await;
        native.send(launch(LAUNCH, generation)).await.unwrap();
        let (changes, updates) = mpsc::unbounded_channel();
        snapshots
            .send((vec![pane(legacy_id, legacy_session)], updates))
            .unwrap();
        // Until the new snapshot arrives, the Picker keeps the stale adapter
        // row but hides the old owned launch. The row count alone can match it.
        let new_adapter_only = picker_when(seating_view, |view| {
            view.panes.len() == 2
                && view.panes.iter().any(|row| {
                    row.pane.pane_id == legacy_id
                        && row.freshness.as_known() == Some(ObservationFreshness::Current)
                })
        })
        .await;
        let refreshed_adapter = seat(&new_adapter_only, legacy_id, "lead").target;
        assert_eq!(refreshed_adapter.session_id, legacy_session);
        assert_ne!(
            refreshed_adapter.binding_revision,
            old_adapter.binding_revision
        );
        native
            .send(launch(LAUNCH, replacement_generation))
            .await
            .unwrap();
        let both = picker_when(seating_view, |view| view.panes.len() == 3).await;
        let refreshed = seat(&both, &native_id, "review").target;
        assert_eq!(refreshed.session_id, native_session);
        assert_ne!(refreshed.binding_revision, original.binding_revision);
        assert_eq!(seat(&both, legacy_id, "lead").target, refreshed_adapter);
        let start_after_reconnect = |review| {
            let mut request = start(
                "mixed-observations",
                vec![seat(&both, legacy_id, "lead"), review],
            );
            request.worker_create = Some(
                azami_cli::enrolled_create_source((legacy_id, legacy_session), &request.command_id)
                    .unwrap(),
            )
            .into();
            request
        };
        let storage = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        let lifecycle = azami_application::RunLifecycle::new(Arc::new(storage));
        let team_id = RunId(team.run_id.clone());
        let run = lifecycle.load_run(&team_id).await.unwrap().unwrap();
        let member = azami_formation::MemberId("fixture-lead".into());
        let vacate = [azami_formation::SeatingChange::Vacate {
            role: azami_formation::RoleId("review".into()),
            member: azami_formation::MemberId("fixture-review".into()),
        }];
        lifecycle
            .apply_seating_plan(
                &azami_application::SeatingCommand {
                    run: &team_id,
                    command_id: "clear-gap-fixture",
                    occurred_at: 1,
                    actor: &azami_formation::SeatingActor::Member {
                        member: member.clone(),
                        role: azami_formation::RoleId("lead".into()),
                        session_id: run.seat_binding(&member).unwrap().session_id.clone(),
                    },
                },
                &run.seating_revision(&vacate),
                &vacate,
                |_| true,
            )
            .await
            .unwrap();

        let mut conflicting = seat(&both, &native_id, "review");
        let mut target = conflicting.target.into_option().unwrap();
        target.session_id = "other-conflict".into();
        conflicting.target = target.into();
        assert!(
            client
                .start_run(start_after_reconnect(conflicting))
                .await
                .is_err()
        );
        client
            .start_run(start_after_reconnect(seat(&both, &native_id, "review")))
            .await
            .unwrap();
        drop(changes);
        stop.send(()).unwrap();
    };
    let worker = Box::pin(worker);
    timeout(Duration::from_secs(30), async {
        let (result, ()) = tokio::join!(worker, check);
        result.unwrap();
    })
    .await
    .unwrap();
}
