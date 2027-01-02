use super::*;
use azami_formation::SeatBinding;
use azami_protocol::azami::v1::{
    ObservationContinuityReason, ObservedPane, ObservedSession, SeatingIssue, SeatingIssueReason,
    SeatingRecoveryAction, WorkerResources, report_observations_request,
    report_observations_response,
};
use futures_util::StreamExt as _;

mod cancellation_notice_replay;
mod capacity;
mod owned_observation_handshake;
mod owned_seating;
mod unreadable_team;

/// Keep log statements enabled while a test reads its own log.
///
/// With a single subscriber, the first thread that reaches a statement decides
/// whether it is enabled. A thread of another test has no subscriber and would
/// disable it. A second subscriber makes tracing ask both of them instead.
pub(in crate::workers) fn keep_log_statements_enabled() -> tracing::Dispatch {
    tracing::Dispatch::new(
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(std::io::sink)
            .finish(),
    )
}

pub(in crate::workers) struct ReceiptRejectionLog {
    file: tempfile::NamedTempFile,
    seen: usize,
    _every_thread: tracing::Dispatch,
    _subscriber: tracing::subscriber::DefaultGuard,
}

impl ReceiptRejectionLog {
    pub(in crate::workers) fn capture() -> Self {
        let file = tempfile::NamedTempFile::new().unwrap();
        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_writer(std::sync::Mutex::new(file.reopen().unwrap()))
            .finish();
        Self {
            file,
            seen: 0,
            _every_thread: keep_log_statements_enabled(),
            _subscriber: tracing::subscriber::set_default(subscriber),
        }
    }

    pub(in crate::workers) fn expect(
        &mut self,
        stage: &str,
        reason: &str,
        delivery_id: Option<&str>,
    ) {
        let mut expected = serde_json::json!({
            "event": "delivery_receipt_rejected",
            "stage": stage,
            "reason": reason,
        });
        if let Some(delivery_id) = delivery_id {
            expected["delivery_id"] = serde_json::json!(delivery_id);
        }
        assert_eq!(self.new_events(), vec![expected]);
    }

    pub(in crate::workers) fn expect_no_rejection(&mut self) {
        assert!(self.new_events().is_empty());
    }

    fn new_events(&mut self) -> Vec<serde_json::Value> {
        let output = std::fs::read_to_string(self.file.path()).unwrap();
        let events: Vec<_> = output
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .filter_map(|line| {
                let fields = &line["fields"];
                (fields["event"] == "delivery_receipt_rejected").then(|| fields.clone())
            })
            .skip(self.seen)
            .collect();
        self.seen += events.len();
        events
    }
}

#[test]
fn worker_clock_error_is_unavailable() {
    let epoch = std::time::UNIX_EPOCH;
    let error = worker_epoch_ms(epoch - Duration::from_millis(1)).unwrap_err();
    assert_eq!(error.code, connectrpc::ErrorCode::Unavailable);
    assert_eq!(
        error.message.as_deref(),
        Some("Worker registration is unavailable")
    );
}

#[tokio::test]
async fn direct_offer_expiry_uses_db_remaining_time_and_a_full_attempt() {
    let connections = Arc::new(WorkerConnections::new(azami_config::worker_lease_timeout(
        None,
    )));
    connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        vec![
            WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
            azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let _subscription = connections.subscribe("node", "generation").unwrap();
    let sampled_at = Instant::now();
    let delivery_id = "delivery:message:expires";
    connections.send_direct(
        "node",
        "generation",
        "placement".into(),
        Delivery {
            delivery_id: delivery_id.into(),
            window_id: Some("window".into()),
            ..Default::default()
        },
        // The database epoch can differ from the Server's wall clock.
        Some(registry::DirectOfferExpiry::new(1_010, 1_000, sampled_at)),
    );
    let placement = || {
        connections.direct_offer_placement(
            "node",
            "generation",
            delivery_id,
            "window",
            (None, false),
        )
    };
    let budget = Duration::from_millis(DEFAULT_DELIVERY_DEADLINE_MS.get());
    let cutoff = sampled_at + Duration::from_millis(10) + connections.lease_timeout + budget;
    connections.codex_waits("node", "generation", cutoff);
    assert!(placement().unwrap().is_some());
    connections.codex_waits("node", "generation", cutoff + Duration::from_millis(1));
    assert!(placement().is_err());
}

#[tokio::test]
async fn legacy_direct_outcomes_require_an_unambiguous_window() {
    let connections = Arc::new(WorkerConnections::new(Duration::from_secs(30)));
    connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        vec![
            WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
            azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let mut subscription = connections.subscribe("node", "generation").unwrap();
    let delivery = "delivery:notice";
    let mut window_a_reference = None;
    let mut previous: Option<Delivery> = None;
    for (placement, window, legacy_matches) in [
        ("first", "window-a", true),
        ("moved", "window-b", true),
        ("returned", "window-a", false),
        ("rebound", "window-a", false),
    ] {
        connections.send_direct(
            "node",
            "generation",
            placement.into(),
            Delivery {
                delivery_id: delivery.into(),
                pane_id: "pane".into(),
                window_id: Some(window.into()),
                action: azami_protocol::azami::v1::DeliveryAction::DirectHandOff.into(),
                ..Default::default()
            },
            None,
        );
        if let Some(previous) = previous {
            let withdrawn = subscription.next().await.unwrap().unwrap();
            assert_eq!(
                withdrawn.action.as_known(),
                Some(azami_protocol::azami::v1::DeliveryAction::WithdrawDirect)
            );
            assert_eq!(withdrawn.window_id, previous.window_id);
            assert_eq!(
                withdrawn.direct_offer_reference,
                previous.direct_offer_reference
            );
        }
        let offer = subscription.next().await.unwrap().unwrap();
        previous = Some(offer.clone());
        assert_eq!(
            connections
                .direct_offer_placement("node", "generation", delivery, window, (None, false))
                .unwrap()
                .as_ref()
                .map(|(placement, ..)| placement.as_str()),
            legacy_matches.then_some(placement),
            "{placement}",
        );
        assert_eq!(
            connections
                .direct_offer_placement(
                    "node",
                    "generation",
                    delivery,
                    window,
                    (offer.direct_offer_reference.as_deref(), false),
                )
                .unwrap()
                .as_ref()
                .map(|(placement, ..)| placement.as_str()),
            Some(placement),
        );
        if placement == "first" {
            window_a_reference = offer.direct_offer_reference;
            continue;
        }
        for reference in [None, window_a_reference.as_deref()] {
            assert_eq!(
                connections
                    .direct_offer_placement(
                        "node",
                        "generation",
                        delivery,
                        "window-a",
                        (reference, false)
                    )
                    .unwrap(),
                None,
            );
        }
    }
}

#[tokio::test]
async fn offer_deferrals_distinguish_observation_loss_from_a_binding_change() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    task_offer_deferrals(sqlite_fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_offer_deferrals_distinguish_observation_loss_from_a_binding_change() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    task_offer_deferrals(url).await;
}

async fn task_offer_deferrals(url: &str) {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    use azami_application::{InitialSeating, RunCommand, SeatingCommand};
    use azami_formation::{
        FormationDefinition, RoleId, RunStart, RunTransition, SeatingActor, SeatingChange, Task,
        TaskId,
    };

    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let connections = Arc::new(WorkerConnections::new(Duration::from_secs(30)));
    connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
            WORKER_DELIVERY_INPUT_CAPABILITY.into(),
            WORKER_DELIVERY_REOFFER_CAPABILITY.into(),
            WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
        ],
    );
    let mut subscription = connections.subscribe("node", "generation").unwrap();
    let run = RunId("run".into());
    let leader = MemberId("leader".into());
    let assignee = MemberId("assignee".into());
    let lead_role = RoleId("lead".into());
    let worker_role = RoleId("worker".into());
    let lead_binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "lead-pane".into(),
        session_id: "lead-session".into(),
    };
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session-a".into(),
    };
    let coordinator = RunPrincipal {
        placement_event: None,
        run: run.clone(),
        member: leader.clone(),
        role: lead_role.clone(),
        binding: lead_binding.clone(),
    };
    lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                actor: &SeatingActor::Operator {
                    operator_id: "operator".into(),
                },
                command_id: "start",
                occurred_at: 1,
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1
id = 'team'
coordinator = 'lead'
[[roles]]
id = 'lead'
[[roles]]
id = 'worker'
",
                    )
                    .unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![
                    SeatingChange::Add {
                        role: lead_role,
                        member: leader.clone(),
                        binding: lead_binding.clone(),
                    },
                    SeatingChange::Add {
                        role: worker_role,
                        member: assignee.clone(),
                        binding: binding.clone(),
                    },
                ],
            },
            |_| true,
        )
        .await
        .unwrap();
    let observe = |sequence, session: &str| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        azami_protocol::azami::v1::ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "pane".into(),
                                session: ObservedSession {
                                    session_id: session.into(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    let create_task = async |command_id: &str| {
        let assignment_id = TaskId(format!("assignment:{command_id}"));
        let mut reservation = None;
        lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run: &run,
                    command_id,
                    occurred_at: 2,
                },
                &coordinator,
                Task {
                    id: assignment_id.clone(),
                    member: assignee.clone(),
                    summary: "Check the fixture".into(),
                    touching: Vec::new(),
                    acceptance: vec!["Finish the fixture".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                |destination, previous| {
                    if previous.is_some() {
                        return Err(azami_formation::DeliveryDeferralReason::WorkerUnavailable);
                    }
                    let reserved = connections.reserve_task_offer(destination, None)?;
                    let generation = reserved.generation.clone();
                    reservation = Some(reserved);
                    Ok((generation, false))
                },
            )
            .await
            .unwrap();
        (assignment_id, reservation)
    };
    let lose_observations = |sequence| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence,
                    report: Some(report_observations_request::Report::ContinuityLost(
                        Box::new(azami_protocol::azami::v1::ObservationContinuityLost {
                            reason: ObservationContinuityReason::Gap.into(),
                            ..Default::default()
                        }),
                    )),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    for (command_id, initial_sequence, updates, reason) in [
        (
            "changed",
            1,
            &[(2, "session-b")][..],
            DeliveryDeferralReason::BindingChanged,
        ),
        (
            "changed-back",
            3,
            &[(4, "session-b"), (5, "session-a")][..],
            DeliveryDeferralReason::ObservationUnavailable,
        ),
        (
            "loss-after-reservation",
            6,
            &[][..],
            DeliveryDeferralReason::ObservationUnavailable,
        ),
    ] {
        observe(initial_sequence, "session-a");
        let (assignment_id, reservation) = create_task(command_id).await;
        for &(sequence, session) in updates {
            observe(sequence, session);
        }
        if command_id == "loss-after-reservation" {
            lose_observations(7);
        }
        if command_id == "changed-back" {
            // Confirm the original pane/session pair alone would accept this offer.
            assert!(
                connections
                    .picker_observations()
                    .iter()
                    .any(|pane| pane.pane.session.session_id == "session-a")
            );
        }
        let delivery_id = format!("delivery:{command_id}");
        let dispatch = connections
            .dispatch_task_offer(
                &lifecycle,
                reservation.unwrap(),
                Delivery {
                    delivery_id: delivery_id.clone(),
                    assignment_id: assignment_id.0,
                    run_id: run.0.clone(),
                    member_id: assignee.0.clone(),
                    pane_id: binding.pane_id.clone(),
                    expected_session_id: binding.session_id.clone(),
                    ..Default::default()
                },
                |_| {},
            )
            .await;
        assert_eq!(dispatch, TaskOfferDispatch::Deferred(reason));
        tokio::select! {
            biased;
            unexpected = subscription.next() => panic!("offer escaped its binding check: {unexpected:?}"),
            () = std::future::ready(()) => {}
        }
        let events = storage.read_run_events(&run).await.unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|row| matches!(
                    &row.entry.event.transition,
                    RunTransition::DeferDelivery { delivery, reason: actual, .. }
                        if delivery.0 == delivery_id && *actual == reason
                ))
                .count(),
            1
        );
        let status = lifecycle
            .read_status_with_entry(&coordinator, &run, None)
            .await
            .unwrap();
        assert_eq!(status.pending_deliveries, 0);
        let latest = status.latest_delivery_deferral.unwrap();
        assert_eq!(latest.delivery.0, delivery_id);
        assert_eq!(latest.reason, reason);
        let inbox = lifecycle
            .read_inbox_with_entry(
                &coordinator,
                &run,
                &MemberId("leader".into()),
                None,
                false,
                None,
            )
            .await
            .unwrap();
        let notice = inbox
            .entries
            .last()
            .unwrap()
            .delivery_deferral
            .as_ref()
            .unwrap();
        assert_eq!(notice.delivery.0, delivery_id);
        assert_eq!(notice.reason, reason);
        let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
        assert!(projection.delivery_receipts(&notice.delivery).is_empty());
    }
    for (command_id, reason) in [
        (
            "observation-unavailable",
            DeliveryDeferralReason::ObservationUnavailable,
        ),
        ("current-mismatch", DeliveryDeferralReason::BindingChanged),
    ] {
        if command_id == "current-mismatch" {
            observe(8, "session-b");
        }
        let (_, reservation) = create_task(command_id).await;
        assert!(reservation.is_none());
        tokio::select! {
            biased;
            unexpected = subscription.next() => panic!("offer escaped its readiness check: {unexpected:?}"),
            () = std::future::ready(()) => {}
        }
        let delivery_id = format!("delivery:{command_id}");
        let events = storage.read_run_events(&run).await.unwrap();
        let rows: Vec<_> = events
            .iter()
            .filter(|row| {
                matches!(
                    &row.entry.event.transition,
                    RunTransition::DeferDelivery { delivery, generation: None, .. }
                        if delivery.0 == delivery_id
                )
            })
            .collect();
        assert_eq!(rows.len(), 1);
        assert!(matches!(
            &rows[0].entry.event.transition,
            RunTransition::DeferDelivery { reason: actual, .. } if *actual == reason
        ));
        assert_eq!(rows[0].entry.command_id.as_deref(), Some(command_id));
    }

    observe(9, "session-a");
    let (task, reservation) = create_task("unconfirmed-deferral").await;
    observe(10, "session-b");
    let unavailable_storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    let dispatch = connections
        .dispatch_task_offer(
            &RunLifecycle::new(Arc::new(unavailable_storage)),
            reservation.unwrap(),
            crate::run_commands::task_offer(
                &run,
                "unconfirmed-deferral",
                &task.0,
                &assignee.0,
                &binding,
                "Check the fixture".into(),
            ),
            |_| {},
        )
        .await;
    assert_eq!(
        dispatch,
        TaskOfferDispatch::DeferralUnconfirmed(DeliveryDeferralReason::BindingChanged)
    );
    let recorded = lifecycle.load_run(&run).await.unwrap().unwrap();
    assert!(recorded.task(&task).is_some());
    assert!(recorded.delivery_is_pending(&DeliveryId("delivery:unconfirmed-deferral".into())));
    tokio::select! {
        biased;
        unexpected = subscription.next() => panic!("offer escaped its binding check: {unexpected:?}"),
        () = std::future::ready(()) => {}
    }

    observe(11, "session-a");
    let (task, reservation) = create_task("coordinator-changed").await;
    let changes = [
        SeatingChange::Vacate {
            role: RoleId("lead".into()),
            member: leader,
        },
        SeatingChange::Add {
            role: RoleId("lead".into()),
            member: MemberId("successor".into()),
            binding: SeatBinding {
                pane_id: "successor-pane".into(),
                session_id: "successor-session".into(),
                ..lead_binding
            },
        },
    ];
    let revision = lifecycle
        .load_run(&run)
        .await
        .unwrap()
        .unwrap()
        .seating_revision(&changes);
    lifecycle
        .apply_seating_plan(
            &SeatingCommand {
                run: &run,
                actor: &SeatingActor::Operator {
                    operator_id: "operator".into(),
                },
                command_id: "change-coordinator",
                occurred_at: 3,
            },
            &revision,
            &changes,
            |_| true,
        )
        .await
        .unwrap();
    observe(12, "session-b");
    let mut woken = None;
    let dispatch = connections
        .dispatch_task_offer(
            &lifecycle,
            reservation.unwrap(),
            crate::run_commands::task_offer(
                &run,
                "coordinator-changed",
                &task.0,
                &assignee.0,
                &binding,
                "Check the fixture".into(),
            ),
            |recipient| woken = Some(recipient),
        )
        .await;
    assert_eq!(
        dispatch,
        TaskOfferDispatch::Deferred(DeliveryDeferralReason::BindingChanged)
    );
    assert_eq!(
        woken.map(|recipient| recipient.member),
        Some(MemberId("successor".into()))
    );
}

#[tokio::test]
async fn enrolled_create_rejects_replaced_local_seats_and_remote_seats() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    use azami_application::{InitialSeating, SeatingCommand};
    use azami_formation::{
        EnrolledCreate, FormationDefinition, RoleId, RunStart, SeatingActor, SeatingChange,
        TeamName,
    };
    use azami_protocol::azami::v1::ObservationSnapshot;
    use report_observations_request::Report;

    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let workers = WorkerConnections::new(Duration::from_secs(30));
    let origin = "https://fixture.example";
    let source_digest = [12; 32];
    for (node, _pairing, credential) in [
        ("source", [11; 32], source_digest),
        ("remote", [21; 32], [22; 32]),
    ] {
        azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, origin, &credential)
            .await
            .unwrap();
    }
    let connect = |node: &str, generation: &str| {
        workers.connect(
            node,
            generation,
            WorkerResources::default(),
            vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
    };
    let snapshot = |node: &str, generation: &str, sequence, session: &str| {
        workers
            .report_observations(
                node,
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(Report::Snapshot(Box::new(ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: "pane".into(),
                            session: ObservedSession {
                                session_id: session.into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }))),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    connect("source", "old-generation");
    snapshot("source", "old-generation", 1, "source-session");
    connect("remote", "remote-generation");
    snapshot("remote", "remote-generation", 1, "remote-session");
    let actor = SeatingActor::EnrolledWorker {
        node_id: "source".into(),
    };
    for (id, generation) in [
        ("generation-race", "replacement-generation"),
        ("session-race", "replacement-generation"),
        ("revoked-target", "replacement-generation"),
    ] {
        if id == "revoked-target" {
            assert!(storage.revoke_worker_registration("remote").await.unwrap());
            assert_eq!(
                lifecycle
                    .enrolled_vacancies(
                        "source",
                        (origin, &source_digest),
                        &[("remote".into(), "pane".into())],
                        None,
                    )
                    .await
                    .unwrap()
                    .len(),
                0,
            );
        }
        let targets = workers
            .picker_observations()
            .into_iter()
            .filter(|pane| id == "revoked-target" || pane.node_id == "source")
            .map(|pane| {
                (
                    SeatBinding {
                        window_id: None,
                        node_id: pane.node_id,
                        pane_id: pane.pane.pane_id.clone(),
                        session_id: pane.pane.session.session_id.clone(),
                    },
                    pane.binding_revision.unwrap(),
                )
            })
            .collect::<Vec<_>>();
        let seats = targets
            .iter()
            .map(|(binding, _)| SeatingChange::Add {
                role: RoleId(binding.node_id.clone()),
                member: MemberId(format!("{}-member", binding.node_id)),
                binding: binding.clone(),
            })
            .collect();
        let run = RunId(format!("run:{id}"));
        let initial = InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(if id == "revoked-target" {
                    "version = 1\nid = 'team'\ncoordinator = 'source'\n[[roles]]\nid = 'source'\n[[roles]]\nid = 'remote'\n"
                } else {
                    "version = 1\nid = 'team'\ncoordinator = 'source'\n[[roles]]\nid = 'source'\n"
                }).unwrap(),
                definition_digest: "fixture".into(), azami_version: "test".into(), policy_version: "1".into(),
                enrolled_create: Some(EnrolledCreate { node_id: "source".into(), pane_id: "pane".into(), intent_digest: [1; 32] }),
            },
            operator_id: "operator".into(), communication_tag: None, source_run: None, seats,
        };
        let outcome = lifecycle
            .start_enrolled(
                &SeatingCommand {
                    run: &run,
                    command_id: id,
                    occurred_at: 1,
                    actor: &actor,
                },
                initial,
                TeamName::parse(id).unwrap(),
                (origin, &source_digest),
                async {
                    assert_ne!(
                        id, "revoked-target",
                        "revocation must fail before observation checks"
                    );
                    // This callback runs after writing the draft in the open transaction.
                    if id == "generation-race" {
                        connect("source", generation);
                        snapshot("source", generation, 1, "source-session");
                    } else {
                        snapshot("source", generation, 2, "replacement-session");
                    }
                    let guard = Arc::clone(&workers.create_observations).read_owned().await;
                    workers
                        .check_seating_bindings(&targets)
                        .map_err(|_| LedgerError::TargetSessionIneligible)?;
                    Ok((guard, false, None))
                },
                None,
            )
            .await;
        if id == "revoked-target" {
            assert!(
                matches!(outcome, Err(LedgerError::RunActorRequired)),
                "{outcome:?}"
            );
        } else {
            assert!(
                matches!(outcome, Err(LedgerError::TargetSessionIneligible)),
                "{outcome:?}"
            );
        }
        assert!(storage.read_run_events(&run).await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn picker_observations_confirm_an_atomic_start_and_seating() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    use azami_protocol::azami::v1::{
        ApplySeatingPlanRequest, ExecuteFormationEntryRequest,
        FORMATION_SERVICE_READ_PICKER_VIEW_SPEC, FORMATION_SERVICE_START_RUN_SPEC,
        ObservationSnapshot, OwnedLaunchObservation, OwnedLaunchProvider,
        PrepareFormationEntryRequest, ReadPickerViewRequest, ReadPickerViewResponse, SeatAdd,
        SeatTarget, SeatVacate, SeatingChange, StartRunRequest, StartRunResponse,
    };
    use azami_storage::MigrationMode;

    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    azami_storage::test_fixtures::seed_enrolled_worker(
        &storage,
        "node",
        &origin,
        &digest("fixture-worker"),
    )
    .await
    .unwrap();
    let transport = Arc::new(WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    let lifecycle = &transport.lifecycle;
    let connections = &transport.connections;
    let (_phase, view) = tokio::sync::watch::channel(crate::ServerPhase::Ready);
    connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY.into(),
        ],
    );
    let pane = |role: &str, session: &str| ObservedPane {
        pane_id: role.into(),
        session: ObservedSession {
            session_id: session.into(),
            agent_runtime_id: Some(
                if session == "codex-session" {
                    "codex"
                } else {
                    "claude-code"
                }
                .into(),
            ),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let report = |sequence, kind| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence,
                    report: Some(kind),
                    ..Default::default()
                },
            )
            .unwrap()
    };
    use report_observations_request::Report;
    let launch_id = "c7ae21c8151f46fd8d32b24ee253bd29";
    let owned = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "owned".into(),
        session_id: format!("owned:codex:{launch_id}"),
    };
    let owned_observation = || ObservedPane {
        pane_id: owned.pane_id.clone(),
        session: ObservedSession {
            session_id: owned.session_id.clone(),
            agent_runtime_id: Some("codex".into()),
            owned_launch: OwnedLaunchObservation {
                launch_id: launch_id.into(),
                provider: OwnedLaunchProvider::Codex.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    report(
        1,
        Report::Snapshot(Box::new(ObservationSnapshot {
            panes: vec![
                pane("reviewer", "old-session"),
                ObservedPane {
                    pane_id: owned.pane_id.clone(),
                    ..Default::default()
                },
                pane("coordinator", "coordinator-session"),
                ObservedPane {
                    pane_id: "unbound".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        })),
    );

    let router = crate::api_router(
        Arc::clone(&transport),
        false,
        crate::ApiAdmission {
            reader,
            phase: view,
            active: Arc::new(tokio::sync::RwLock::new(())),
        },
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let unary = |path: &str, token: &str| {
        http.post(format!("{origin}{path}"))
            .bearer_auth(token)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    };
    let create_source = || azami_protocol::azami::v1::WorkerCreateSource {
        pane_id: "coordinator".into(),
        session_id: "coordinator-session".into(),
        intent_digest: vec![0; 32],
        ..Default::default()
    };
    let read = |run_id: Option<String>, token: &str| {
        let request = if run_id.is_none() && token == "fixture-worker" {
            ReadPickerViewRequest {
                worker_create: Some(create_source()).into(),
                ..Default::default()
            }
        } else {
            ReadPickerViewRequest {
                run_id,
                ..Default::default()
            }
        };
        let req = unary(FORMATION_SERVICE_READ_PICKER_VIEW_SPEC.procedure, token)
            .body(connectrpc::codec::encode_proto(&request).unwrap());
        async move { req.send().await.unwrap() }
    };
    assert_eq!(
        unary(
            FORMATION_SERVICE_READ_PICKER_VIEW_SPEC.procedure,
            "fixture-worker"
        )
        .body(connectrpc::codec::encode_proto(&ReadPickerViewRequest::default()).unwrap())
        .send()
        .await
        .unwrap()
        .status(),
        StatusCode::UNAUTHORIZED
    );
    let response = read(None, "fixture-worker")
        .await
        .error_for_status()
        .unwrap();
    let initial: ReadPickerViewResponse =
        connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
    assert!(initial.seating.as_option().is_none());
    let unverified = initial
        .panes
        .iter()
        .find(|entry| entry.pane.pane_id == owned.pane_id)
        .unwrap();
    assert!(unverified.pane.session.as_option().is_none());
    assert!(unverified.binding_revision.is_none());
    let pending = initial
        .panes
        .iter()
        .find(|entry| entry.pane.pane_id == "unbound")
        .unwrap();
    assert!(pending.binding_revision.is_none());
    assert_eq!(
        pending.seating_issue.reason.as_known(),
        Some(SeatingIssueReason::IdentityPending)
    );
    assert_eq!(
        pending.seating_issue.recovery_action.as_known(),
        Some(SeatingRecoveryAction::InteractWithAgent)
    );
    let pending_seat = SeatAdd {
        role_id: "reviewer".into(),
        member_id: "pending-member".into(),
        target: SeatTarget {
            node_id: pending.node_id.clone(),
            pane_id: pending.pane.pane_id.clone(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let confirm_seats = |view: &ReadPickerViewResponse| -> Vec<_> {
        view.panes
            .iter()
            .filter(|entry| entry.binding_revision.is_some())
            .map(|entry| SeatAdd {
                role_id: entry.pane.pane_id.clone(),
                member_id: format!("{}-member", entry.pane.pane_id),
                target: SeatTarget {
                    node_id: entry.node_id.clone(),
                    pane_id: entry.pane.pane_id.clone(),
                    session_id: entry.pane.session.session_id.clone(),
                    binding_revision: entry.binding_revision.clone().unwrap(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .collect()
    };
    let seats = confirm_seats(&initial);
    assert_eq!(seats[0].role_id, "coordinator");

    let start_from = |worker_create: Option<azami_protocol::azami::v1::WorkerCreateSource>,
                      initial_seats| {
        unary(FORMATION_SERVICE_START_RUN_SPEC.procedure, "fixture-worker")
                .body(connectrpc::codec::encode_proto(&StartRunRequest {
                    team_name: "fixture-start".into(),
                    command_id: "start-picker-fixture".into(),
                    formation_toml: "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'reviewer'\n[[roles]]\nid = 'coordinator'\n".into(),
                    worker_create: worker_create.into(),
                    initial_seats,
                    ..Default::default()
                }).unwrap())
    };
    let start = |initial_seats| start_from(Some(create_source()), initial_seats);
    // A Worker credential without a creation source reaches the Member check and stops there.
    assert_eq!(
        start_from(None, seats.clone())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let pending_error_json = ConnectError::failed_precondition("target_session_ineligible")
        .with_detail(ErrorDetail::from_message(
            "azami.v1.SeatingIssue",
            &SeatingIssue {
                reason: SeatingIssueReason::IdentityPending.into(),
                recovery_action: SeatingRecoveryAction::InteractWithAgent.into(),
                ..Default::default()
            },
        ))
        .to_json();
    let pending_start = start(vec![seats[0].clone(), pending_seat.clone()])
        .send()
        .await
        .unwrap();
    assert_eq!(pending_start.status(), StatusCode::BAD_REQUEST);
    // Worker creation reports only the code. Member seating below adds the recovery detail.
    assert_eq!(
        pending_start.bytes().await.unwrap(),
        ConnectError::failed_precondition("target_session_ineligible").to_json()
    );
    report(
        2,
        Report::PaneUpdated(Box::new(pane("reviewer", "new-session"))),
    );
    let rejected = start(seats.clone()).send().await.unwrap();
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert!(
        rejected
            .text()
            .await
            .unwrap()
            .contains("target_session_ineligible")
    );
    let run = RunId("run:start-picker-fixture".into());
    assert!(storage.read_run_events(&run).await.unwrap().is_empty());

    let response = read(None, "fixture-worker")
        .await
        .error_for_status()
        .unwrap();
    let refreshed: ReadPickerViewResponse =
        connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
    assert_eq!(
        initial.panes[0].binding_revision,
        refreshed.panes[0].binding_revision
    );
    assert_ne!(
        initial
            .panes
            .iter()
            .find(|entry| entry.pane.pane_id == "reviewer")
            .unwrap()
            .binding_revision,
        refreshed
            .panes
            .iter()
            .find(|entry| entry.pane.pane_id == "reviewer")
            .unwrap()
            .binding_revision
    );
    let seats = confirm_seats(&refreshed);
    let accepted = start(seats.clone())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let accepted: StartRunResponse =
        connectrpc::codec::decode_proto(&accepted.bytes().await.unwrap()).unwrap();
    assert_eq!(accepted.run_id, run.0);
    let first_run = storage.read_run_events(&run).await.unwrap();
    assert_eq!(first_run.len(), 3);
    assert!(matches!(
        first_run[0].entry.event.transition,
        azami_formation::RunTransition::StartWithSeating {
            source_run: None,
            ..
        }
    ));
    assert!(matches!(
        first_run[0].seating_actor,
        Some(azami_formation::SeatingActor::EnrolledWorker { .. })
    ));

    report(3, Report::PaneRemovedId("reviewer".into()));
    let replayed = start(seats)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let replayed: StartRunResponse =
        connectrpc::codec::decode_proto(&replayed.bytes().await.unwrap()).unwrap();
    assert_eq!(accepted, replayed);
    assert_eq!(storage.read_run_events(&run).await.unwrap().len(), 3);

    let coordinator_binding = MemberCredentialBinding {
        run_id: run.0.clone(),
        member_id: "coordinator-member".into(),
        pane_id: "coordinator".into(),
        session_id: "coordinator-session".into(),
        ..Default::default()
    };
    let prepared_member = unary(
        "/azami.v1.WorkerService/PrepareMemberCredential",
        "fixture-worker",
    )
    .body(connectrpc::codec::encode_proto(&coordinator_binding).unwrap())
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
    let member_proof = prepared_member.headers()[MEMBER_PREPARATION_HEADER].clone();
    let member_revision: MemberCredentialRevision =
        connectrpc::codec::decode_proto(&prepared_member.bytes().await.unwrap()).unwrap();
    let exchanged_member = unary(
        "/azami.v1.WorkerService/ExchangeMemberCredential",
        "fixture-worker",
    )
    .header(MEMBER_PREPARATION_HEADER, member_proof)
    .body(
        connectrpc::codec::encode_proto(&ExchangeMemberCredentialRequest {
            binding: coordinator_binding.into(),
            revision: member_revision.into(),
            ..Default::default()
        })
        .unwrap(),
    )
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
    let member_token = exchanged_member.headers()[MEMBER_CREDENTIAL_HEADER]
        .to_str()
        .unwrap()
        .to_owned();

    let response = read(Some(run.0.clone()), &member_token)
        .await
        .error_for_status()
        .unwrap();
    let view: ReadPickerViewResponse =
        connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
    assert_eq!(view.seating.role_ids, ["reviewer", "coordinator"]);
    assert_eq!(view.seating.seats[0].session_id, "new-session");
    let mut stale_seat = confirm_seats(&initial)[0].clone();
    stale_seat.target.as_option_mut().unwrap().binding_revision = "former-revision".into();
    let changed = unary(FORMATION_SERVICE_START_RUN_SPEC.procedure, &member_token)
        .body(
            connectrpc::codec::encode_proto(&StartRunRequest {
                team_name: "stale-selection".into(),
                command_id: "start-stale-selection".into(),
                formation_toml: "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n".into(),
                source_run_id: Some(run.0.clone()),
                initial_seats: vec![stale_seat],
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::BAD_REQUEST);
    assert!(
        changed
            .text()
            .await
            .unwrap()
            .contains("target_selection_changed")
    );
    assert!(
        storage
            .read_run_events(&RunId("run:start-stale-selection".into()))
            .await
            .unwrap()
            .is_empty()
    );
    let execute_seating = async |mut request: ApplySeatingPlanRequest, selection: &[u8]| {
        use azami_protocol::{FORMATION_PREPARATION_HEADER, formation_entry::Intent};
        let intent = Intent::MemberSeating(selection);
        let prepared = unary(
            "/azami.v1.WorkerService/PrepareFormationEntry",
            "fixture-worker",
        )
        .body(
            connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: request.run_id.clone(),
                pane_id: "coordinator".into(),
                session_id: "coordinator-session".into(),
                command_id: request.command_id.clone(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
        request.seating_intent = Some(selection.to_vec());
        unary(
            "/azami.v1.WorkerService/ExecuteFormationEntry",
            "fixture-worker",
        )
        .header(
            FORMATION_PREPARATION_HEADER,
            prepared.headers()[FORMATION_PREPARATION_HEADER].clone(),
        )
        .body(
            connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                command: Some(request.into()),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
    };
    let vacate = async |command_id: &str| {
        execute_seating(
            ApplySeatingPlanRequest {
                command_id: command_id.into(),
                run_id: run.0.clone(),
                seating_plan_revision: view.seating.seating_plan_revision.clone(),
                changes: vec![SeatingChange {
                    action: SeatVacate {
                        role_id: "reviewer".into(),
                        member_id: "reviewer-member".into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            br#"[2,[],["reviewer-member"],[]]"#,
        )
        .await
    };
    let response = vacate("vacate-picker-fixture").await;
    assert_eq!(response.status(), StatusCode::OK);
    let event_count = storage.read_run_events(&run).await.unwrap().len();
    let stale = vacate("stale-picker-fixture").await;
    assert_eq!(stale.status(), StatusCode::BAD_REQUEST);
    assert!(stale.text().await.unwrap().contains("seating_plan_stale"));
    assert_eq!(
        storage.read_run_events(&run).await.unwrap().len(),
        event_count
    );
    let projected = lifecycle.load_run(&run).await.unwrap().unwrap();
    assert!(
        projected
            .occupant(&azami_formation::RoleId("reviewer".into()))
            .is_none()
    );
    let response = read(Some(run.0.clone()), &member_token)
        .await
        .error_for_status()
        .unwrap();
    let vacated: ReadPickerViewResponse =
        connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
    let apply = async |command_id: &str, seat: SeatAdd| {
        let selection = serde_json::to_vec(&serde_json::json!([
            2,
            [[seat.role_id, seat.member_id, seat.target.pane_id]],
            [],
            []
        ]))
        .unwrap();
        execute_seating(
            ApplySeatingPlanRequest {
                command_id: command_id.into(),
                run_id: run.0.clone(),
                seating_plan_revision: vacated.seating.seating_plan_revision.clone(),
                changes: vec![SeatingChange {
                    action: seat.into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            &selection,
        )
        .await
    };
    let rejected = apply("seat-pending", pending_seat).await;
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert_eq!(rejected.bytes().await.unwrap(), pending_error_json);

    report(4, Report::PaneUpdated(Box::new(owned_observation())));
    let response = read(Some(run.0.clone()), &member_token)
        .await
        .error_for_status()
        .unwrap();
    let observed: ReadPickerViewResponse =
        connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
    let selected = observed
        .panes
        .iter()
        .find(|entry| entry.pane.pane_id == owned.pane_id)
        .unwrap();
    assert_eq!(selected.pane.session.session_id, owned.session_id);
    assert_eq!(
        selected.pane.session.agent_runtime_id.as_deref(),
        Some("codex")
    );
    let revision = selected.binding_revision.clone().unwrap();
    assert_eq!(connections.owned_revision(&owned).unwrap().1, revision);
    let seat = |pane: String, role: &str| SeatAdd {
        role_id: role.into(),
        member_id: "owned-member".into(),
        target: SeatTarget {
            node_id: owned.node_id.clone(),
            pane_id: pane,
            session_id: owned.session_id.clone(),
            binding_revision: revision.clone(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    assert_eq!(
        apply("seat-adjacent-as-owned", seat("unbound".into(), "reviewer"))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let lead = apply(
        "seat-owned-as-coordinator",
        seat(owned.pane_id.clone(), "coordinator"),
    )
    .await;
    assert_eq!(lead.status(), StatusCode::BAD_REQUEST);
    assert!(
        lead.text()
            .await
            .unwrap()
            .contains("target_session_ineligible")
    );
    assert_eq!(
        storage.read_run_events(&run).await.unwrap().len(),
        event_count
    );
    apply("seat-owned", seat(owned.pane_id.clone(), "reviewer"))
        .await
        .error_for_status()
        .unwrap();
    let projected = lifecycle.load_run(&run).await.unwrap().unwrap();
    assert_eq!(
        projected.seat_binding(&azami_formation::MemberId("owned-member".into())),
        Some(&owned)
    );

    report(
        5,
        Report::PaneUpdated(Box::new(pane("unbound", "codex-session"))),
    );
    let response = read(Some(run.0.clone()), &member_token)
        .await
        .error_for_status()
        .unwrap();
    let ready: ReadPickerViewResponse =
        connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
    let stock = ready
        .panes
        .iter()
        .find(|entry| entry.pane.pane_id == "unbound")
        .unwrap();
    assert!(stock.binding_revision.is_some());
    assert_eq!(stock.pane.session.session_id, "codex-session");
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[test]
fn worker_peer_omits_member_exchange_for_an_unsupported_ledger() {
    let peer = worker_peer(false, false);
    assert_eq!(
        peer.capabilities,
        [
            WORKER_CONNECTION_CAPABILITY,
            WORKER_OBSERVATIONS_CAPABILITY,
            azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY,
            azami_protocol::WORKER_GENERATION_ONLY_CAPABILITY,
            azami_protocol::WORKER_OBSERVATION_CONTINUITY_CAPABILITY,
            PICKER_VIEW_CAPABILITY,
            // Team creation uses Worker enrollment independently of Member credential exchange.
            azami_protocol::ENROLLED_TEAM_CREATE_CAPABILITY,
            azami_protocol::WORKER_ENROLLMENT_INSPECTION_CAPABILITY,
            // Status summaries introduce no storage format or credential exchange.
            azami_protocol::RUN_MEMBER_STATUS_CAPABILITY,
        ]
    );
}

#[tokio::test]
async fn verified_worker_binding_exchanges_a_member_credential_for_handlers() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    use azami_application::{InitialSeating, SeatingCommand};
    use azami_formation::{
        FormationDefinition, RoleId, RunStart, SeatBinding, SeatingActor, SeatingChange,
    };
    use azami_protocol::azami::v1::{
        ApplySeatingPlanRequest, EndRunRequest, ExchangeMemberCredentialRequestOwnedView,
        HandshakeRequestOwnedView, HandshakeResponseOwnedView, ListAssignmentReportsRequest,
        ListAssignmentReportsResponse, MemberCredentialBindingOwnedView,
        MemberCredentialRevisionOwnedView, ObservationContinuityLost, ObservationSnapshot,
        ObservedSession, ReadInboxRequest, ReadInboxResponse, ReadRunStatusRequest,
        ReadRunStatusResponse, SeatAdd, SeatTarget, SeatVacate, SeatingChange as WireSeatingChange,
        StartRunRequest, StartRunResponse,
    };

    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let worker = "worker-credential-fixture";
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, "node", &origin, &digest(worker))
        .await
        .unwrap();
    let operator_credential = "fixture-client-credential";
    azami_storage::test_fixtures::seed_enrolled_client(
        &storage,
        "fixture-client",
        &origin,
        &digest(operator_credential),
    )
    .await
    .unwrap();
    let transport = Arc::new(WorkerTransport::new(
        storage,
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    let run = RunId("run:member-fixture".into());
    let member = MemberId("member".into());
    let role = RoleId("coordinator".into());
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let operator = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let operator_run = RunId("run:operator-run".into());
    let initial = InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'reviewer'\n",
                    ).unwrap(),
                    definition_digest: "fixture-digest".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add {
                    role: role.clone(),
                    member: member.clone(),
                    binding: binding.clone(),
                }, SeatingChange::Add {
                    role: RoleId("reviewer".into()),
                    member: MemberId("other-member".into()),
                    binding: SeatBinding {
                        window_id: None,
                        node_id: "node".into(),
                        pane_id: "other-pane".into(),
                        session_id: "other-session".into(),
                    },
                }],
        };
    for (run, command_id) in [(&run, "start"), (&operator_run, "start-operator-run")] {
        transport
            .lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run,
                    command_id,
                    occurred_at: 1,
                    actor: &operator,
                },
                initial.clone(),
                |_| true,
            )
            .await
            .unwrap();
    }
    let observation_capabilities = || {
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
            WORKER_DELIVERY_INPUT_CAPABILITY.into(),
            WORKER_DELIVERY_REOFFER_CAPABILITY.into(),
            WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
        ]
    };
    transport.connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        observation_capabilities(),
    );

    let created = transport.storage.read_run_events(&run).await.unwrap();
    let expected = RunPrincipal {
        placement_event: azami_storage::placement_event_id(&created, &member).map(str::to_owned),
        run: run.clone(),
        member: member.clone(),
        role: role.clone(),
        binding: binding.clone(),
    };
    let probe = crate::authenticated_api(Router::new().route(
        "/principal",
        axum::routing::get(
            move |axum::Extension(principal): axum::Extension<RunPrincipal>| {
                let expected = expected.clone();
                async move {
                    assert_eq!(principal, expected);
                    StatusCode::NO_CONTENT
                }
            },
        ),
    ))
    .layer(axum::Extension(Arc::clone(&transport)));
    let (_phase, phase) = tokio::sync::watch::channel(crate::ServerPhase::Ready);
    let router = crate::api_router(
        Arc::clone(&transport),
        false,
        crate::ApiAdmission {
            reader,
            phase,
            active: Arc::new(tokio::sync::RwLock::new(())),
        },
    )
    .merge(probe);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let unary = |rpc: &str, bearer: &str| {
        http.post(format!("{origin}/azami.v1.{rpc}"))
            .bearer_auth(bearer)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    };
    let report_observations = async |generation: &str, sequence, report| {
        let body = connectrpc::codec::encode_proto(&ReportObservationsRequest {
            connection_generation: generation.into(),
            sequence,
            report: Some(report),
            ..Default::default()
        })
        .unwrap();
        let response = unary("WorkerService/ReportObservations", worker)
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response: ReportObservationsResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        response.outcome.unwrap()
    };
    let observe = async |generation: &str, sequence, session: &str, continuity_only| {
        let mut panes: Vec<_> = [
            ("pane", session),
            ("other-pane", "other-session"),
            ("unseated-pane", "unseated-session"),
        ]
        .into_iter()
        .map(|(pane, session)| ObservedPane {
            pane_id: pane.into(),
            session: ObservedSession {
                session_id: session.into(),
                continuity_only: continuity_only && pane == "pane",
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
        .collect();
        panes.push(ObservedPane {
            pane_id: "pending-pane".into(),
            label: Some("New window".into()),
            ..Default::default()
        });
        let report = report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
            panes,
            ..Default::default()
        }));
        assert!(matches!(
            report_observations(generation, sequence, report).await,
            report_observations_response::Outcome::AcceptedSequence(accepted)
                if accepted == sequence
        ));
    };
    observe("generation", 1, "session", false).await;
    let discover = async |pane: &str, session: &str, bearer: &str| {
        unary("WorkerService/DiscoverMemberSeats", bearer)
            .body(
                connectrpc::codec::encode_proto(&DiscoverMemberSeatsRequest {
                    pane_id: pane.into(),
                    session_id: session.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };
    let discovered = discover("pane", "session", worker).await;
    assert_eq!(discovered.status(), StatusCode::OK);
    assert!(!discovered.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
    let discovered: DiscoverMemberSeatsResponse =
        connectrpc::codec::decode_proto(&discovered.bytes().await.unwrap()).unwrap();
    assert_eq!(
        discovered
            .seats
            .iter()
            .map(|seat| seat.run_id.as_str())
            .collect::<Vec<_>>(),
        ["run:member-fixture", "run:operator-run"]
    );
    assert_eq!(discovered.connection_generation, "generation");
    assert!(!discovered.binding_revision.is_empty());
    // The enrolled OS user may select another real pane on the same Node.
    // Discovery verifies that binding, not the calling process's origin.
    let other = discover("other-pane", "other-session", worker).await;
    assert_eq!(other.status(), StatusCode::OK);
    let other: DiscoverMemberSeatsResponse =
        connectrpc::codec::decode_proto(&other.bytes().await.unwrap()).unwrap();
    assert_eq!(
        other
            .seats
            .iter()
            .map(|seat| (
                seat.run_id.as_str(),
                seat.member_id.as_str(),
                seat.role.as_str()
            ))
            .collect::<Vec<_>>(),
        [
            ("run:member-fixture", "other-member", "reviewer"),
            ("run:operator-run", "other-member", "reviewer"),
        ]
    );

    assert_eq!(
        discover("pane", "forged-session", worker).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        discover("missing-pane", "session", worker).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        discover("pane", "session", "revoked-worker").await.status(),
        StatusCode::UNAUTHORIZED
    );

    let end_request = |run: &RunId, command_id: &str| {
        connectrpc::codec::encode_proto(&EndRunRequest {
            run_id: run.0.clone(),
            command_id: command_id.into(),
            ..Default::default()
        })
        .unwrap()
    };
    let operator_end = unary("FormationService/EndRun", operator_credential)
        .body(end_request(&operator_run, "end-operator-run"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        operator_end.status(),
        StatusCode::UNAUTHORIZED,
        "{operator_end:?}"
    );

    // Supply a historical closure to exercise subsequent verified discovery.
    let operator_coordinator = RunPrincipal {
        placement_event: None,
        run: operator_run.clone(),
        member: member.clone(),
        role: role.clone(),
        binding: binding.clone(),
    };
    crate::run_commands::end_run_with_authority(
        &transport.lifecycle,
        &operator_coordinator,
        EndRunRequest {
            run_id: operator_run.0.clone(),
            command_id: "end-operator-run".into(),
            ..Default::default()
        },
        None,
        Some(&transport),
    )
    .await
    .unwrap();
    let records = transport
        .storage
        .read_run_events(&operator_run)
        .await
        .unwrap();
    let ended = records.last().unwrap();
    assert_eq!(
        ended.entry.event.transition,
        azami_formation::RunTransition::End
    );
    assert_eq!(
        ended.seating_actor.as_ref(),
        Some(&SeatingActor::Member {
            member: member.clone(),
            role: role.clone(),
            session_id: binding.session_id.clone(),
        })
    );
    let discovered = discover("pane", "session", worker).await;
    let discovered: DiscoverMemberSeatsResponse =
        connectrpc::codec::decode_proto(&discovered.bytes().await.unwrap()).unwrap();
    assert_eq!(discovered.seats.len(), 1);
    assert_eq!(discovered.seats[0].run_id, "run:member-fixture");

    let exchange_handshake = HandshakeRequestOwnedView::from_owned(&HandshakeRequest {
        peer: PeerCompatibility {
            version: 1,
            minimum_supported_version: 1,
            capabilities: vec![MEMBER_CREDENTIAL_CAPABILITY.into()],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    })
    .unwrap()
    .into_bytes();
    let unauthenticated = unary("HandshakeService/Handshake", "unknown")
        .body(exchange_handshake.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
    let response = unary("HandshakeService/Handshake", worker)
        .body(exchange_handshake)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response = HandshakeResponseOwnedView::decode(response.bytes().await.unwrap())
        .unwrap()
        .to_owned_message();
    assert!(matches!(
        response.outcome,
        Some(handshake_response::Outcome::NegotiatedVersion(1))
    ));
    assert!(response.worker.as_option().is_none());
    for capability in [MEMBER_CREDENTIAL_CAPABILITY, WORKER_OBSERVATIONS_CAPABILITY] {
        assert!(response.peer.capabilities.iter().any(|id| id == capability));
    }
    assert_eq!(
        transport
            .connections
            .with_active_projection("node", |generation, _| generation.to_owned())
            .as_deref(),
        Some("generation")
    );
    let verified_binding = |session: &str| MemberCredentialBinding {
        run_id: "run:member-fixture".into(),
        member_id: "member".into(),
        pane_id: "pane".into(),
        session_id: session.into(),
        ..Default::default()
    };
    // A seat lookup must run independently of the shared admission lock.
    {
        let _admission = transport.admission.lock().await;
        let invalid =
            MemberCredentialBindingOwnedView::from_owned(&verified_binding("wrong-session"))
                .unwrap();
        let response = unary("WorkerService/PrepareMemberCredential", worker)
            .body(invalid.into_bytes())
            .send()
            .await
            .expect("seat rejection must not wait for Worker admission");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    let prepare = async |binding: MemberCredentialBinding| {
        let binding = MemberCredentialBindingOwnedView::from_owned(&binding).unwrap();
        let response = unary("WorkerService/PrepareMemberCredential", worker)
            .body(binding.into_bytes())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let proof = response.headers()[MEMBER_PREPARATION_HEADER].clone();
        let revision = MemberCredentialRevisionOwnedView::decode(response.bytes().await.unwrap())
            .unwrap()
            .to_owned_message();
        (revision, proof)
    };
    let exchange = |bearer: &str,
                    preparation: &(MemberCredentialRevision, HeaderValue),
                    binding: MemberCredentialBinding| {
        let request = ExchangeMemberCredentialRequestOwnedView::from_owned(
            &ExchangeMemberCredentialRequest {
                binding: binding.into(),
                revision: preparation.0.clone().into(),
                ..Default::default()
            },
        )
        .unwrap();
        unary("WorkerService/ExchangeMemberCredential", bearer)
            .header(MEMBER_PREPARATION_HEADER, preparation.1.clone())
            .body(request.into_bytes())
    };
    let other_binding = MemberCredentialBinding {
        member_id: "other-member".into(),
        pane_id: "other-pane".into(),
        ..verified_binding("other-session")
    };
    let generation = prepare(verified_binding("session")).await;
    let concurrent = prepare(verified_binding("session")).await;
    let other_preparation = prepare(other_binding.clone()).await;
    let seat = transport
        .current_member_seat("node", verified_binding("session"))
        .await
        .unwrap()
        .binding;
    let expired = transport
        .connections
        .with_active_projection("node", |_, projection| {
            let pending = PendingMemberCredential::prepare("node", &seat, projection).unwrap();
            transport
                .members
                .lock()
                .unwrap()
                .prepare_exchange(pending, std::time::Instant::now(), Duration::ZERO)
                .unwrap()
                .unwrap()
        })
        .unwrap();
    let expired = (
        generation.0.clone(),
        HeaderValue::from_str(expired.expose_secret()).unwrap(),
    );
    for binding in [
        MemberCredentialBinding {
            run_id: "private-unknown-team".into(),
            ..verified_binding("session")
        },
        other_binding.clone(),
    ] {
        let refused = exchange(worker, &expired, binding).send().await.unwrap();
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        assert!(!refused.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
        let refused = refused.text().await.unwrap();
        assert!(refused.contains("Member binding is no longer current"));
        assert!(!refused.contains(MEMBER_PREPARATION_EXPIRED));
        assert!(!refused.contains("private-unknown-team"));
        assert!(!refused.contains(expired.1.to_str().unwrap()));
    }
    let refused = exchange(worker, &expired, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert!(!refused.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
    let refused = refused.text().await.unwrap();
    assert!(refused.contains(MEMBER_PREPARATION_EXPIRED));
    assert!(!refused.contains(expired.1.to_str().unwrap()));
    assert_eq!(generation.0.connection_generation, "generation");
    assert_eq!(
        generation.0.binding_token,
        other_preparation.0.binding_token
    );
    let borrowed_proof = exchange(worker, &generation, other_binding.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(borrowed_proof.status(), StatusCode::FORBIDDEN);
    assert!(
        !borrowed_proof
            .headers()
            .contains_key(MEMBER_CREDENTIAL_HEADER)
    );
    assert_eq!(
        exchange("unknown", &generation, verified_binding("session"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    {
        let _admission = transport.admission.lock().await;
        let response = exchange(worker, &generation, verified_binding("wrong-session"))
            .send()
            .await
            .expect("seat rejection must not wait for Worker admission");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    let issued = exchange(worker, &generation, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(issued.status(), StatusCode::OK);
    let concurrent_issued = exchange(worker, &concurrent, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(concurrent_issued.status(), StatusCode::OK);
    let replayed = exchange(worker, &generation, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(replayed.status(), StatusCode::FORBIDDEN);
    let other_issued = exchange(worker, &other_preparation, other_binding.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(other_issued.status(), StatusCode::OK);
    let token = issued.headers()[MEMBER_CREDENTIAL_HEADER].to_str().unwrap();
    let assignee_token = other_issued.headers()[MEMBER_CREDENTIAL_HEADER]
        .to_str()
        .unwrap();
    let mut offers = transport
        .connections
        .subscribe("node", "generation")
        .unwrap();
    let reviewer_vacate = SeatingChange::Vacate {
        role: RoleId("reviewer".into()),
        member: MemberId("other-member".into()),
    };
    let before_task = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
    let stale_revision = before_task.seating_revision(&[reviewer_vacate]);
    crate::run_commands::tests::assert_assignment_and_report_rpcs(
        &transport.storage,
        &http,
        (&origin, worker),
        token,
        assignee_token,
    )
    .await;
    let offer = tokio::time::timeout(Duration::from_secs(1), offers.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(offer.delivery_id, "delivery:assign-fixture");
    assert_eq!(offer.member_id, "other-member");
    assert_eq!(offer.pane_id, "other-pane");
    assert_eq!(offer.expected_session_id, "other-session");
    assert_eq!(offer.message.body, "Review the fixture");
    tokio::select! {
        biased;
        duplicate = offers.next() => panic!("duplicate offer: {duplicate:?}"),
        () = std::future::ready(()) => {}
    }
    let pending_status_request = connectrpc::codec::encode_proto(&ReadRunStatusRequest {
        run_id: "run:member-fixture".into(),
        ..Default::default()
    })
    .unwrap();
    for (bearer, pending_count) in [(token, 1), (assignee_token, 0)] {
        let response = unary("FormationService/ReadRunStatus", bearer)
            .body(pending_status_request.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let status: ReadRunStatusResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        assert_eq!(status.pending_deliveries, pending_count);
        if pending_count == 1 {
            assert_eq!(
                status.latest_pending_delivery.delivery_id,
                offer.delivery_id
            );
        }
    }
    let pending_inbox_request = connectrpc::codec::encode_proto(&ReadInboxRequest {
        run_id: "run:member-fixture".into(),
        member_id: "member".into(),
        ..Default::default()
    })
    .unwrap();
    let response = unary("FormationService/ReadInbox", token)
        .body(pending_inbox_request)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let pending_inbox: ReadInboxResponse =
        connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
    assert_eq!(pending_inbox.entries.len(), 2);
    assert_eq!(
        pending_inbox.entries[0].kind.as_known(),
        Some(azami_protocol::azami::v1::InboxEntryKind::AssignmentIssued)
    );
    assert_eq!(
        pending_inbox.entries[1].pending_delivery.delivery_id,
        offer.delivery_id
    );
    assert!(pending_inbox.entries[1].delivery_receipts.is_empty());
    let defer = async |generation: &str, bearer: &str| {
        let body = connectrpc::codec::encode_proto(&ReportDeliveryDeferralRequest {
            command_id: "defer-fixture".into(),
            delivery_id: offer.delivery_id.clone(),
            connection_generation: generation.into(),
            reason: azami_protocol::azami::v1::DeliveryDeferralReason::NoEligibleNativeRoute.into(),
            ..Default::default()
        })
        .unwrap();
        unary("WorkerService/ReportDeliveryDeferral", bearer)
            .body(body)
            .send()
            .await
            .unwrap()
    };
    assert_eq!(
        defer("generation", assignee_token).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_ne!(defer("obsolete", worker).await.status(), StatusCode::OK);
    let deferral = defer("generation", worker).await;
    assert_eq!(deferral.status(), StatusCode::OK);
    assert_eq!(defer("generation", worker).await.status(), StatusCode::OK);
    let rows = transport.storage.read_run_events(&run).await.unwrap();
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                azami_formation::RunTransition::DeferDelivery { .. }
            ))
            .count(),
        1
    );

    // Assignment creation and closure have changed the confirmed seating revision.
    let settled = transport.storage.read_run_events(&run).await.unwrap();
    let intent =
        azami_protocol::formation_entry::Intent::MemberSeating(br#"[2,[],["other-member"],[]]"#);
    let prepared = unary("WorkerService/PrepareFormationEntry", worker)
        .body(
            connectrpc::codec::encode_proto(
                &azami_protocol::azami::v1::PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: run.0.clone(),
                    pane_id: binding.pane_id.clone(),
                    session_id: binding.session_id.clone(),
                    command_id: "seat-before-assignment".into(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                },
            )
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let stale_plan = unary("WorkerService/ExecuteFormationEntry", worker)
        .header(
            azami_protocol::FORMATION_PREPARATION_HEADER,
            prepared.headers()[azami_protocol::FORMATION_PREPARATION_HEADER].clone(),
        )
        .body(
            connectrpc::codec::encode_proto(
                &azami_protocol::azami::v1::ExecuteFormationEntryRequest {
                    command: Some(
                        ApplySeatingPlanRequest {
                            command_id: "seat-before-assignment".into(),
                            run_id: run.0.clone(),
                            seating_plan_revision: crate::run_commands::seating_revision_token(
                                &stale_revision,
                            ),
                            changes: vec![WireSeatingChange {
                                action: SeatVacate {
                                    role_id: "reviewer".into(),
                                    member_id: "other-member".into(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }],
                            seating_intent: Some(br#"[2,[],["other-member"],[]]"#.to_vec()),
                            ..Default::default()
                        }
                        .into(),
                    ),
                    ..Default::default()
                },
            )
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(stale_plan.status(), StatusCode::BAD_REQUEST);
    assert!(
        stale_plan
            .text()
            .await
            .unwrap()
            .contains("seating_plan_stale")
    );
    assert_eq!(
        transport.storage.read_run_events(&run).await.unwrap(),
        settled
    );
    let handshake = HandshakeRequestOwnedView::from_owned(&HandshakeRequest {
        peer: PeerCompatibility {
            version: 1,
            minimum_supported_version: 1,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    })
    .unwrap();
    let negotiated = unary("HandshakeService/Handshake", token)
        .body(handshake.into_bytes())
        .send()
        .await
        .unwrap();
    assert_eq!(negotiated.status(), StatusCode::OK,);
    let negotiated = HandshakeResponseOwnedView::decode(negotiated.bytes().await.unwrap())
        .unwrap()
        .to_owned_message();
    assert!(matches!(
        negotiated.outcome,
        Some(handshake_response::Outcome::NegotiatedVersion(1))
    ));
    let member_route = || http.get(format!("{origin}/principal")).bearer_auth(token);
    assert_eq!(
        member_route().send().await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    let status_request = connectrpc::codec::encode_proto(&ReadRunStatusRequest {
        run_id: "run:member-fixture".into(),
        ..ReadRunStatusRequest::default()
    })
    .unwrap();
    let status = unary("FormationService/ReadRunStatus", token)
        .body(status_request.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    let status: ReadRunStatusResponse =
        connectrpc::codec::decode_proto(&status.bytes().await.unwrap()).unwrap();
    assert_eq!(status.open_assignments, 0);
    assert_eq!(status.deferred_deliveries, 1);
    assert_eq!(
        status.latest_delivery_deferral.delivery_id,
        offer.delivery_id
    );
    let operator_status = unary("FormationService/ReadRunStatus", operator_credential)
        .body(status_request.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(operator_status.status(), StatusCode::UNAUTHORIZED);
    let inbox_request = |run_id: &str, member_id: &str| {
        connectrpc::codec::encode_proto(&ReadInboxRequest {
            run_id: run_id.into(),
            member_id: member_id.into(),
            ..ReadInboxRequest::default()
        })
        .unwrap()
    };
    let inbox = unary("FormationService/ReadInbox", assignee_token)
        .body(inbox_request("run:member-fixture", "other-member"))
        .send()
        .await
        .unwrap();
    assert_eq!(inbox.status(), StatusCode::OK);
    let inbox: ReadInboxResponse =
        connectrpc::codec::decode_proto(&inbox.bytes().await.unwrap()).unwrap();
    assert_eq!(
        inbox.entries[0].command_id.as_deref(),
        Some("assign-fixture")
    );
    assert!(inbox.entries[0].delivery_receipts.is_empty());
    assert_eq!(inbox.entries.len(), 1);
    let coordinator_inbox = unary("FormationService/ReadInbox", token)
        .body(inbox_request("run:member-fixture", "member"))
        .send()
        .await
        .unwrap();
    assert_eq!(coordinator_inbox.status(), StatusCode::OK);
    let coordinator_inbox: ReadInboxResponse =
        connectrpc::codec::decode_proto(&coordinator_inbox.bytes().await.unwrap()).unwrap();
    assert_eq!(coordinator_inbox.entries.len(), 2);
    assert_eq!(
        coordinator_inbox.entries[0].kind.as_known(),
        Some(azami_protocol::azami::v1::InboxEntryKind::AssignmentIssued)
    );
    assert_eq!(
        coordinator_inbox.entries[1].delivery_deferral,
        status.latest_delivery_deferral
    );
    assert!(coordinator_inbox.entries[1].delivery_receipts.is_empty());
    for (run_id, member_id) in [
        ("run:member-fixture", "other-member"),
        ("run:another-run", "member"),
    ] {
        let denied = unary("FormationService/ReadInbox", token)
            .body(inbox_request(run_id, member_id))
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    }
    let reports = unary("FormationService/ListAssignmentReports", assignee_token)
        .body(
            connectrpc::codec::encode_proto(&ListAssignmentReportsRequest {
                run_id: "run:member-fixture".into(),
                assignment_id: inbox.entries[0].assignment_id.clone(),
                ..ListAssignmentReportsRequest::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(reports.status(), StatusCode::OK);
    let reports: ListAssignmentReportsResponse =
        connectrpc::codec::decode_proto(&reports.bytes().await.unwrap()).unwrap();
    assert_eq!(
        reports.reports[0].body.as_deref(),
        Some("The fixture is verified.")
    );

    // Keep the seat identical across replacement so the generation is
    // the only reason for rejecting the delayed exchange.
    let before_reconnect = prepare(verified_binding("session")).await;
    let history = transport.storage.read_run_events(&run).await.unwrap();
    transport.connections.connect(
        "node",
        "next-generation",
        WorkerResources::default(),
        observation_capabilities(),
    );
    observe("next-generation", 1, "session", true).await;
    let delayed = exchange(worker, &before_reconnect, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(delayed.status(), StatusCode::FORBIDDEN);
    assert!(!delayed.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
    assert_eq!(
        member_route().send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let stale_read = unary("FormationService/ReadRunStatus", token)
        .body(status_request)
        .send()
        .await
        .unwrap();
    assert_eq!(stale_read.status(), StatusCode::UNAUTHORIZED);
    let stale_end = unary("FormationService/EndRun", token)
        .body(end_request(&run, "end-with-stale-credential"))
        .send()
        .await
        .unwrap();
    assert_eq!(stale_end.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        transport.storage.read_run_events(&run).await.unwrap(),
        history
    );
    let current = prepare(verified_binding("session")).await;
    assert_eq!(current.0.connection_generation, "next-generation");
    let continuity = exchange(worker, &current, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(continuity.status(), StatusCode::OK);
    let token = continuity.headers()[MEMBER_CREDENTIAL_HEADER]
        .to_str()
        .unwrap();
    let read = unary("FormationService/ReadInbox", token)
        .body(inbox_request("run:member-fixture", "member"))
        .send()
        .await
        .unwrap();
    assert_eq!(read.status(), StatusCode::OK);
    assert!(
        transport
            .connections
            .picker_observations()
            .into_iter()
            .any(|pane| pane.pane.pane_id == "pane" && pane.binding_revision.is_none())
    );
    assert_eq!(
        transport
            .connections
            .check_seating_bindings(&[(binding.clone(), current.0.binding_token.clone())]),
        Err(super::registry::SeatingBindingRejection::IdentityPending)
    );

    let stale = exchange(worker, &generation, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::FORBIDDEN);
    assert!(!stale.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
    // Recover the same pane and session without replacing the generation.
    // The original revision must still be rejected.
    let discontinuity =
        report_observations_request::Report::ContinuityLost(Box::new(ObservationContinuityLost {
            reason: ObservationContinuityReason::Gap.into(),
            ..Default::default()
        }));
    assert!(matches!(
        report_observations("next-generation", 2, discontinuity).await,
        report_observations_response::Outcome::SnapshotRequired(_)
    ));
    observe("next-generation", 3, "session", false).await;
    let delayed = exchange(worker, &current, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(delayed.status(), StatusCode::FORBIDDEN);
    assert!(!delayed.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
    let refreshed = prepare(verified_binding("session")).await;
    assert_eq!(
        refreshed.0.connection_generation,
        current.0.connection_generation
    );
    assert_ne!(refreshed.0.binding_token, current.0.binding_token);
    let renewed = exchange(worker, &refreshed, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(renewed.status(), StatusCode::OK);
    let renewed_token = renewed.headers()[MEMBER_CREDENTIAL_HEADER]
        .to_str()
        .unwrap();
    let mut caller_headers = HeaderMap::new();
    caller_headers.insert(
        header::AUTHORIZATION,
        format!("Bearer {renewed_token}").parse().unwrap(),
    );
    let caller = transport
        .authenticate_member(&caller_headers, false)
        .await
        .unwrap();
    let caller_binding = caller.binding;
    let placement_event = caller.placement_event;
    let caller_seat = MemberBinding {
        node_id: caller_binding.node_id,
        run_id: run.0.clone(),
        member_id: member.0.clone(),
        pane_id: caller_binding.pane_id,
        session_id: caller_binding.session_id,
        placement_event: placement_event.unwrap(),
    };
    assert!(transport.recheck_member_credential(&caller_headers, &caller_seat));
    let worker_proof = prepare(verified_binding("session")).await;
    let operator_proof = prepare(verified_binding("session")).await;
    let member_proof = prepare(verified_binding("session")).await;
    observe(&refreshed.0.connection_generation, 4, "replacement", false).await;
    assert!(!transport.recheck_member_credential(&caller_headers, &caller_seat));
    assert_eq!(
        http.get(format!("{origin}/principal"))
            .bearer_auth(renewed_token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let before_rejected_end = transport.storage.read_run_events(&run).await.unwrap();
    let rejected_end = unary("FormationService/EndRun", renewed_token)
        .body(end_request(&run, "end-stale-member"))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected_end.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        transport.storage.read_run_events(&run).await.unwrap(),
        before_rejected_end
    );
    for (credential, proof, expected_status) in [
        (worker, &worker_proof, StatusCode::FORBIDDEN),
        (
            operator_credential,
            &operator_proof,
            StatusCode::UNAUTHORIZED,
        ),
        (renewed_token, &member_proof, StatusCode::UNAUTHORIZED),
    ] {
        let response = exchange(credential, proof, verified_binding("session"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), expected_status);
        assert!(!response.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
        if credential == worker {
            let refused = response.text().await.unwrap();
            assert!(refused.contains(MEMBER_OBSERVATION_CHANGED));
            assert!(!refused.contains(proof.1.to_str().unwrap()));
            assert!(!refused.contains("replacement"));
        }
    }
    // Keep the Worker and its observations current while closing the Run
    // between the exchange's seat read and the issuance boundary.
    observe(&refreshed.0.connection_generation, 5, "session", false).await;
    let preparation = prepare(verified_binding("session")).await;
    let snapshot = transport
        .current_member_seat("node", verified_binding("session"))
        .await
        .unwrap();
    let coordinator = exchange(worker, &preparation, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(coordinator.status(), StatusCode::OK);
    let coordinator = coordinator.headers()[MEMBER_CREDENTIAL_HEADER]
        .to_str()
        .unwrap();

    let reviewer_preparation = prepare(other_binding.clone()).await;
    let reviewer_snapshot = transport
        .current_member_seat("node", other_binding.clone())
        .await
        .unwrap();
    let reviewer = exchange(worker, &reviewer_preparation, other_binding)
        .send()
        .await
        .unwrap();
    assert_eq!(reviewer.status(), StatusCode::OK);
    let reviewer = reviewer.headers()[MEMBER_CREDENTIAL_HEADER]
        .to_str()
        .unwrap();

    let start_request = |command_id: &str, formation: &str, source_run_id, initial_seats| {
        connectrpc::codec::encode_proto(&StartRunRequest {
                team_name: "seated-follow-on".into(),
                command_id: command_id.into(),
                formation_toml: format!(
                    "version = 1\nid = '{formation}'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'reviewer'\n"
                ),
                source_run_id,
                initial_seats,
                ..Default::default()
            })
            .unwrap()
    };
    let start_procedure = "FormationService/StartRun";
    for (command, credential, formation, source) in [
        ("member-first", coordinator, "team", None),
        ("assignee-follow-on", reviewer, "team", Some(run.0.clone())),
        (
            "operator-follow-on",
            operator_credential,
            "team",
            Some(run.0.clone()),
        ),
        ("other-formation", coordinator, "other", Some(run.0.clone())),
    ] {
        let denied = unary(start_procedure, credential)
            .body(start_request(command, formation, source, vec![]))
            .send()
            .await
            .unwrap();
        if command == "other-formation" {
            assert_eq!(denied.status(), StatusCode::BAD_REQUEST);
            let diagnostic = denied.text().await.unwrap();
            assert!(
                diagnostic.contains("source_formation_mismatch"),
                "{diagnostic}"
            );
        } else if command == "operator-follow-on" {
            assert_eq!(denied.status(), StatusCode::UNAUTHORIZED, "{command}");
        } else {
            assert_eq!(denied.status(), StatusCode::FORBIDDEN, "{command}");
        }
        assert!(
            transport
                .storage
                .read_run_events(&RunId(format!("run:{command}")))
                .await
                .unwrap()
                .is_empty(),
            "{command}"
        );
    }

    // Ordinary Members get only the closed inventory through shared entry.
    use azami_protocol::{
        FORMATION_PREPARATION_HEADER,
        azami::v1::{
            ExecuteFormationEntryRequest, ExecuteFormationEntryResponse, ListActiveTeamsRequest,
            ListMemberPanesRequest, PrepareFormationEntryRequest, ReadPickerViewRequest,
            ReadPickerViewResponse, execute_formation_entry_response::Result as EntryResult,
        },
        formation_entry::Intent,
    };
    let prepare_list = |bearer: &str, pane: &str, session: &str, intent: Intent<'_>| {
        unary("WorkerService/PrepareFormationEntry", bearer).body(
            connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                pane_id: pane.into(),
                session_id: session.into(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .unwrap(),
        )
    };
    let prepare_inventory = |bearer: &str, pane: &str, session: &str| {
        prepare_list(bearer, pane, session, Intent::PaneList)
    };
    let execute_entry = |proof: &reqwest::Response, command| {
        unary("WorkerService/ExecuteFormationEntry", worker)
            .header(
                FORMATION_PREPARATION_HEADER,
                proof.headers()[FORMATION_PREPARATION_HEADER].clone(),
            )
            .body(
                connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                    command: Some(command),
                    ..Default::default()
                })
                .unwrap(),
            )
    };
    let prepared_inventory = prepare_inventory(worker, "other-pane", "other-session")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let inventory = execute_entry(
        &prepared_inventory,
        ListMemberPanesRequest::default().into(),
    )
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
    let bytes = inventory.bytes().await.unwrap();
    let response: ExecuteFormationEntryResponse = connectrpc::codec::decode_proto(&bytes).unwrap();
    let Some(EntryResult::Panes(inventory)) = response.result else {
        panic!("expected pane inventory");
    };
    let previous_cli_peer = HandshakeRequest {
        peer: PeerCompatibility {
            version: 1,
            minimum_supported_version: 1,
            capabilities: vec!["formation.member-pane-list".into()],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let negotiated = unary("HandshakeService/Handshake", reviewer)
        .body(connectrpc::codec::encode_proto(&previous_cli_peer).unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let negotiated = HandshakeResponseOwnedView::decode(negotiated.bytes().await.unwrap())
        .unwrap()
        .to_owned_message();
    assert!(
        !negotiated
            .peer
            .capabilities
            .iter()
            .any(|id| id == "formation.member-pane-list")
    );
    let retired = unary("FormationService/ListMemberPanes", reviewer)
        .body(Vec::new())
        .send()
        .await
        .unwrap();
    assert_eq!(retired.status(), StatusCode::NOT_IMPLEMENTED);
    let error: serde_json::Value = serde_json::from_slice(&retired.bytes().await.unwrap()).unwrap();
    assert_eq!(error["code"], "unimplemented");

    let replay = execute_entry(
        &prepared_inventory,
        ListMemberPanesRequest::default().into(),
    )
    .send()
    .await
    .unwrap();
    assert_eq!(replay.status(), StatusCode::FORBIDDEN);
    let error: serde_json::Value = serde_json::from_str(&replay.text().await.unwrap()).unwrap();
    assert_eq!(error["message"], "formation_preparation_rejected");

    let invalid_page = ListActiveTeamsRequest {
        page_size: 101,
        ..Default::default()
    };
    let proof = prepare_list(worker, "pane", "session", Intent::TeamList(&invalid_page))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    for (status, message) in [
        (StatusCode::BAD_REQUEST, "invalid_arguments"),
        (StatusCode::FORBIDDEN, "formation_preparation_rejected"),
    ] {
        let response = execute_entry(&proof, invalid_page.clone().into())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        let error: serde_json::Value =
            serde_json::from_str(&response.text().await.unwrap()).unwrap();
        assert_eq!(error["message"], message);
    }
    assert_eq!(inventory.panes.len(), 4);
    assert_eq!(
        inventory.panes.iter().filter(|pane| pane.eligible).count(),
        3
    );
    let pending = inventory
        .panes
        .iter()
        .find(|pane| pane.pane_id == "pending-pane")
        .unwrap();
    assert!(!pending.eligible);
    assert_eq!(pending.label.as_deref(), Some("New window"));
    assert_eq!(
        pending.seating_issue.reason,
        azami_protocol::azami::v1::SeatingIssueReason::IdentityPending
    );
    assert!(
        inventory
            .panes
            .iter()
            .any(|pane| pane.pane_id == "unseated-pane" && pane.eligible)
    );
    // Session IDs and unrelated Run names exist in the fixture but not on this wire.
    for hidden in ["session", "other-session", "run:operator-run"] {
        assert!(
            !bytes
                .windows(hidden.len())
                .any(|window| window == hidden.as_bytes())
        );
    }
    for (credential, session, status) in [
        (worker, "unrelated-session", StatusCode::FORBIDDEN),
        (
            operator_credential,
            "other-session",
            StatusCode::UNAUTHORIZED,
        ),
        (reviewer, "other-session", StatusCode::UNAUTHORIZED),
    ] {
        let denied = prepare_inventory(credential, "other-pane", session)
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), status, "{denied:?}");
    }
    let picker_request = connectrpc::codec::encode_proto(&ReadPickerViewRequest {
        run_id: Some(run.0.clone()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        unary("FormationService/ReadPickerView", reviewer)
            .body(picker_request.clone())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let preparation = unary("FormationService/ReadPickerView", coordinator)
        .body(picker_request)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let preparation: ReadPickerViewResponse =
        connectrpc::codec::decode_proto(&preparation.bytes().await.unwrap()).unwrap();
    assert_eq!(preparation.seating.run_id, run.0);
    assert!(!preparation.panes.is_empty());

    let source_events = transport.storage.read_run_events(&run).await.unwrap();
    let seat_target = transport
        .connections
        .picker_observations()
        .into_iter()
        .find(|observation| observation.pane.pane_id == binding.pane_id)
        .unwrap();
    let follow_on = RunId("run:follow-on".into());
    let body = start_request(
        "follow-on",
        "team",
        Some(run.0.clone()),
        vec![SeatAdd {
            role_id: role.0.clone(),
            member_id: member.0.clone(),
            target: SeatTarget {
                node_id: seat_target.node_id,
                pane_id: seat_target.pane.pane_id.clone(),
                session_id: seat_target.pane.session.session_id.clone(),
                binding_revision: seat_target.binding_revision.unwrap(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }],
    );
    let rejected = unary(start_procedure, renewed_token)
        .body(body.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);
    assert!(
        transport
            .storage
            .read_run_events(&follow_on)
            .await
            .unwrap()
            .is_empty()
    );

    let accepted = unary(start_procedure, coordinator)
        .body(body.clone())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let accepted: StartRunResponse =
        connectrpc::codec::decode_proto(&accepted.bytes().await.unwrap()).unwrap();
    assert_eq!(accepted.run_id, follow_on.0);
    let retried = unary(start_procedure, coordinator)
        .body(body)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let retried: StartRunResponse =
        connectrpc::codec::decode_proto(&retried.bytes().await.unwrap()).unwrap();
    assert_eq!(retried, accepted);

    let events = transport.storage.read_run_events(&follow_on).await.unwrap();
    assert_eq!(events.len(), 2);
    assert!(matches!(
        &events[0].entry.event.transition,
        azami_formation::RunTransition::StartWithSeating {
            start, operator_id, source_run: Some(source), seats: 1, ..
        } if source == &run && operator_id == "operator" && start.definition.id.0 == "team"
    ));
    assert_eq!(
        events[0].seating_actor.as_ref(),
        Some(&SeatingActor::Member {
            member: member.clone(),
            role: role.clone(),
            session_id: binding.session_id.clone(),
        })
    );
    assert_eq!(
        transport.storage.read_run_events(&run).await.unwrap(),
        source_events
    );

    let preparation = prepare(verified_binding("session")).await;
    let run_id = RunId(snapshot.binding.run_id.clone());
    let vacate = SeatingChange::Vacate {
        role: RoleId("reviewer".into()),
        member: MemberId("other-member".into()),
    };
    let current = transport
        .lifecycle
        .load_run(&run_id)
        .await
        .unwrap()
        .unwrap();
    let seating_intent = br#"[2,[],["other-member"],[]]"#;
    let seat = ApplySeatingPlanRequest {
        run_id: run_id.0.clone(),
        command_id: "seat".into(),
        seating_plan_revision: crate::run_commands::seating_revision_token(
            &current.seating_revision(&[vacate]),
        ),
        changes: vec![WireSeatingChange {
            action: SeatVacate {
                role_id: "reviewer".into(),
                member_id: "other-member".into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }],
        seating_intent: Some(seating_intent.to_vec()),
        ..Default::default()
    };
    let end = end_request(&run_id, "end");

    let rejected = unary("FormationService/EndRun", reviewer)
        .body(end.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::SERVICE_UNAVAILABLE);
    let apply = async |pane: &str, session: &str| {
        let intent = Intent::MemberSeating(seating_intent);
        let prepared = unary("WorkerService/PrepareFormationEntry", worker)
            .body(
                connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: run_id.0.clone(),
                    pane_id: pane.into(),
                    session_id: session.into(),
                    command_id: seat.command_id.clone(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        if !prepared.status().is_success() {
            return prepared;
        }
        execute_entry(&prepared, seat.clone().into())
            .send()
            .await
            .unwrap()
    };
    let before_seating = transport.storage.read_run_events(&run_id).await.unwrap();
    let rejected = apply("other-pane", "other-session").await;
    let status = rejected.status();
    let diagnostic = rejected.text().await.unwrap();
    assert_eq!(status, StatusCode::BAD_REQUEST, "{diagnostic}");
    assert!(
        diagnostic.contains("Invalid Formation command scope"),
        "{diagnostic}"
    );
    assert_eq!(
        transport.storage.read_run_events(&run_id).await.unwrap(),
        before_seating
    );
    let accepted = apply("pane", "session").await;
    assert_eq!(accepted.status(), StatusCode::OK, "{accepted:?}");
    transport
        .with_current_member_seat(
            (&origin, digest(worker)),
            snapshot.clone(),
            |_, _, _| Ok(()),
        )
        .await
        .unwrap();
    let vacated: Result<(), _> = transport
        .with_current_member_seat((&origin, digest(worker)), reviewer_snapshot, |_, _, _| {
            panic!("the vacated Member must never reach credential issuance")
        })
        .await;
    assert_eq!(vacated.unwrap_err().code, member_binding_rejected().code);

    let before_end_inventory = prepare_inventory(worker, "pane", "session")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let prepared_end = unary("WorkerService/PrepareFormationEntry", worker)
        .body(
            connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(Intent::TeamClose.route() as u8).into(),
                team_id: run_id.0.clone(),
                pane_id: "pane".into(),
                session_id: "session".into(),
                command_id: "end".into(),
                payload_digest: Intent::TeamClose.payload_digest().to_vec(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let end: azami_protocol::azami::v1::EndRunRequest =
        connectrpc::codec::decode_proto(&end).unwrap();
    let accepted = execute_entry(&prepared_end, end.into())
        .send()
        .await
        .unwrap();
    assert_eq!(accepted.status(), StatusCode::OK, "{accepted:?}");
    let records = transport.storage.read_run_events(&run_id).await.unwrap();
    let ended = records.last().unwrap();
    assert_eq!(
        ended.entry.event.transition,
        azami_formation::RunTransition::End
    );
    assert_eq!(
        ended.seating_actor.as_ref(),
        Some(&SeatingActor::Member {
            member,
            role,
            session_id: binding.session_id,
        })
    );
    let ended_inventory = unary("WorkerService/ExecuteFormationEntry", worker)
        .header(
            FORMATION_PREPARATION_HEADER,
            before_end_inventory.headers()[FORMATION_PREPARATION_HEADER].clone(),
        )
        .body(
            connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                command: Some(ListMemberPanesRequest::default().into()),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(ended_inventory.status(), StatusCode::FORBIDDEN);
    prepare_inventory(worker, "pane", "session")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let ended_start = unary(start_procedure, coordinator)
        .body(start_request(
            "ended-follow-on",
            "team",
            Some(run_id.0.clone()),
            vec![],
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(ended_start.status(), StatusCode::UNAUTHORIZED);
    assert!(
        transport
            .storage
            .read_run_events(&RunId("run:ended-follow-on".into()))
            .await
            .unwrap()
            .is_empty()
    );

    let stale_seat: Result<(), _> = transport
        .with_current_member_seat((&origin, digest(worker)), snapshot.clone(), |_, _, _| {
            panic!("an expired seat must never reach credential issuance")
        })
        .await;
    assert_eq!(stale_seat.unwrap_err().code, member_binding_rejected().code);
    let ended = exchange(worker, &preparation, verified_binding("session"))
        .send()
        .await
        .unwrap();
    assert_eq!(ended.status(), StatusCode::FORBIDDEN);
    assert!(!ended.headers().contains_key(MEMBER_CREDENTIAL_HEADER));

    let read_reports = unary("FormationService/ListAssignmentReports", coordinator)
        .body(
            connectrpc::codec::encode_proto(&ListAssignmentReportsRequest {
                run_id: run_id.0.clone(),
                assignment_id: "ended-assignment".into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(read_reports.status(), StatusCode::UNAUTHORIZED);
    let error = read_reports.text().await.unwrap();
    assert!(error.contains("run_ended"), "{error}");
    assert!(error.contains("azami.v1.MemberRunEnded"), "{error}");
    assert_eq!(
        transport.storage.read_run_events(&run_id).await.unwrap(),
        records
    );

    // Revocation in storage must still win if the in-memory Node has
    // not yet observed it.
    assert!(
        transport
            .storage
            .revoke_worker_registration("node")
            .await
            .unwrap()
    );
    let revoked: Result<(), _> = transport
        .with_current_member_seat((&origin, digest(worker)), snapshot, |_, _, _| {
            panic!("a revoked Worker must never reach credential issuance")
        })
        .await;
    assert_eq!(
        revoked.unwrap_err().code,
        ConnectError::unauthenticated("Worker credential rejected").code
    );
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn replacement_server_reoffers_committed_delivery_without_assignment_retry() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    replacement_server_reoffers_delivery(sqlite_fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_replacement_server_reoffers_committed_delivery_without_assignment_retry() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    replacement_server_reoffers_delivery(&url).await;
}

async fn replacement_server_reoffers_delivery(database_url: &str) {
    use azami_application::{InitialSeating, RunCommand, SeatingCommand};
    use azami_formation::{
        FormationDefinition, RoleId, RunStart, SeatBinding, SeatingActor, SeatingChange, Task,
        TaskId,
    };
    use azami_storage::DeliveryReofferReservation;
    use futures_util::StreamExt as _;

    let storage = Arc::new(Storage::connect(database_url).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    let make_transport = || {
        WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
        )
    };
    let node = "upgrade-redelivery-node";
    let origin = "https://upgrade-redelivery.example";

    let credential = digest("upgrade-redelivery-fixture");
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, origin, &credential)
        .await
        .unwrap();

    let before = make_transport();
    let run = RunId("upgrade-redelivery-run".into());
    let member = MemberId("coordinator-member".into());
    let role = RoleId("lead".into());
    let binding = SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let operator = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    before
        .lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: "upgrade-redelivery-start",
                occurred_at: 1,
                actor: &operator,
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1
id = 'team'
coordinator = 'lead'
[[roles]]
id = 'lead'
",
                    )
                    .unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add {
                    role: role.clone(),
                    member: member.clone(),
                    binding: binding.clone(),
                }],
            },
            |_| true,
        )
        .await
        .unwrap();
    let command_id = "upgrade-redelivery-assign";
    let assignment_id = format!("assignment:{command_id}");
    let delivery_id = DeliveryId(format!("delivery:{command_id}"));
    let old = "old-generation";
    let already_admitted = DeliveryId("delivery:upgrade-redelivery-admitted".into());
    let following = DeliveryId("delivery:upgrade-redelivery-following".into());
    let last = DeliveryId("delivery:upgrade-redelivery-last".into());
    let rereserved = DeliveryId("delivery:upgrade-redelivery-rereserved".into());
    let create_task = async |lifecycle: &RunLifecycle, command: &str, delivery: &DeliveryId| {
        let prior = lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run: &run,
                    command_id: command,
                    occurred_at: 2,
                },
                &RunPrincipal {
                    placement_event: None,
                    run: run.clone(),
                    member: member.clone(),
                    role: role.clone(),
                    binding: binding.clone(),
                },
                Task {
                    id: TaskId(format!("assignment:{command}")),
                    member: member.clone(),
                    summary: "Recover the committed Assignment".into(),
                    touching: vec![],
                    acceptance: vec!["Recover it once".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                |_, previous| {
                    assert!(previous.is_none());
                    Ok((old.into(), true))
                },
            )
            .await
            .unwrap();
        assert_eq!(
            prior.projection.fenced_delivery_generation(delivery),
            Some(old)
        );
    };
    for (command, delivery) in [
        (command_id, &delivery_id),
        ("upgrade-redelivery-admitted", &already_admitted),
        ("upgrade-redelivery-following", &following),
        ("upgrade-redelivery-last", &last),
        ("upgrade-redelivery-rereserved", &rereserved),
    ] {
        create_task(&before.lifecycle, command, delivery).await;

        let bind = before
            .lifecycle
            .bind_delivery_session_with_credential(
                (node, Some((origin, &credential))),
                &DeliveryCommand {
                    delivery,
                    command_id: &format!("{command}-bind"),
                    occurred_at: 3,
                },
                DeliveryBindEvidence::native(
                    DeliveryHookEvidence {
                        session_id: "session".into(),
                        token_digest: [7; 32],
                    },
                    Some("native-session".into()),
                ),
                false,
                Some(old),
                || Ok(()),
            )
            .await
            .unwrap();
        if delivery == &already_admitted {
            assert!(
                storage
                    .append_delivery_input_with_credential(
                        delivery,
                        node,
                        DeliveryInputBinding {
                            generation: old,
                            expected_session_id: "session",
                            bind_event_id: &bind
                        },
                        (5_000, 20_000),
                        Some((origin, &credential)),
                        |_| Ok(()),
                    )
                    .await
                    .unwrap()
                    .is_some()
            );
        }
    }
    drop(before);
    reader.retire().await.unwrap();

    let _reader = storage.register_ledger_reader().await.unwrap();
    let after = make_transport();
    after.connections.connect(
        node,
        "new-generation",
        WorkerResources::default(),
        [
            WORKER_OBSERVATIONS_CAPABILITY,
            WORKER_DELIVERY_REOFFER_CAPABILITY,
            WORKER_DELIVERY_OFFERS_CAPABILITY,
            WORKER_DELIVERY_INPUT_CAPABILITY,
            WORKER_DELIVERY_RECEIPTS_CAPABILITY,
            azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
    );
    // Keep the normal subscription open while observing the recovery
    // stream separately, so EOF proves that recovery is exhausted.
    let _subscription = after.connections.subscribe(node, "new-generation").unwrap();
    let clock = Instant::now();
    let admission_wait = Duration::from_millis(500);
    *after.connections.recovery_clock.lock().unwrap() = Some(clock);
    let mut recovery = after.connections.recover_deliveries(
        Arc::clone(&storage),
        Arc::clone(&after.lifecycle),
        node.to_owned(),
        "new-generation".to_owned(),
        (origin.to_owned(), credential),
        admission_wait,
    );
    after
        .connections
        .report_observations(
            node,
            ReportObservationsRequest {
                connection_generation: "new-generation".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    azami_protocol::azami::v1::ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: "pane".into(),
                            session: ObservedSession {
                                session_id: "session".into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();

    let measure_wait = std::env::var_os("AZAMI_REOFFER_WAIT_TRIAL").is_some();
    if measure_wait {
        azami_storage::test_fixtures::seed_reoffer_trial_history(&storage, &run)
            .await
            .unwrap();
    }

    let offer_budget = if measure_wait {
        Duration::from_secs(30)
    } else {
        Duration::from_secs(2)
    };
    let offer = tokio::time::timeout(offer_budget, recovery.next())
        .await
        .expect("the new subscription must recover the committed offer")
        .expect("the subscription must stay open")
        .unwrap();
    assert_eq!(offer.delivery_id, delivery_id.0);
    assert_eq!(offer.assignment_id, assignment_id);
    assert_eq!(
        offer.message.as_option().unwrap().body,
        "Recover the committed Assignment"
    );
    let projection = after.lifecycle.load_run(&run).await.unwrap().unwrap();
    assert_eq!(
        projection.fenced_delivery_generation(&delivery_id),
        Some("new-generation")
    );

    assert_eq!(
        projection.fenced_delivery_generation(&already_admitted),
        Some(old)
    );
    let ((), counts) = azami_storage::test_fixtures::count_run_event_reads(
        wait_for_recovery_admission(&after.connections, &mut recovery),
    )
    .await;
    assert_eq!(
        counts,
        (0, 0),
        "an unchanged reoffer must not reload its Team"
    );
    if measure_wait {
        super::registry::measure_reoffer_wait(
            &storage,
            &after.lifecycle,
            &run,
            &delivery_id,
            "new-generation",
        )
        .await;
        return;
    }
    let waiting = after.lifecycle.load_run(&run).await.unwrap().unwrap();
    assert_eq!(waiting.fenced_delivery_generation(&following), Some(old));
    let record_handoff = async |delivery: &DeliveryId| {
        after
            .lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &DeliveryCommand {
                    delivery,
                    command_id: &format!("received-{}", delivery.0),
                    occurred_at: 4,
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
    };
    let command = DeliveryCommand {
        delivery: &delivery_id,

        command_id: "upgrade-redelivery-replacement-bind",
        occurred_at: 4,
    };
    let evidence = DeliveryHookEvidence {
        session_id: "session".into(),
        token_digest: [8; 32],
    };
    assert!(matches!(
        after
            .lifecycle
            .bind_delivery_session_with_credential(
                (node, Some((origin, &credential))),
                &command,
                DeliveryBindEvidence::native(evidence.clone(), Some("native-session".into())),
                false,
                Some(old),
                || Ok(()),
            )
            .await,
        Err(DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(
                azami_formation::TransitionError::DeliveryOfferGenerationMismatch
            )
        ))
    ));
    let bind = after
        .lifecycle
        .bind_delivery_session_with_credential(
            (node, Some((origin, &credential))),
            &command,
            DeliveryBindEvidence::native(evidence, Some("native-session".into())),
            false,
            Some("new-generation"),
            || Ok(()),
        )
        .await
        .unwrap();
    assert!(
        storage
            .append_delivery_input_with_credential(
                &delivery_id,
                node,
                DeliveryInputBinding {
                    generation: "new-generation",
                    expected_session_id: "session",
                    bind_event_id: &bind,
                },
                (5_000, 20_000),
                Some((origin, &credential)),
                |_| Ok(()),
            )
            .await
            .unwrap()
            .is_some()
    );
    let next = tokio::time::timeout(Duration::from_secs(2), recovery.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(next.delivery_id, following.0);
    assert_eq!(
        next.action.as_known(),
        Some(azami_protocol::azami::v1::DeliveryAction::FencedHandOff)
    );
    wait_for_recovery_admission(&after.connections, &mut recovery).await;
    *after.connections.recovery_clock.lock().unwrap() = Some(clock + admission_wait);
    let last_offer = tokio::time::timeout(Duration::from_secs(2), recovery.next())
        .await
        .expect("a preceding offer without a recorded outcome must not block recovery")
        .expect("the subscription must stay open")
        .unwrap();
    assert_eq!(last_offer.delivery_id, last.0);

    // The open subscription already scanned this Delivery. A different
    // connection can replace its fence before the subscription uses it.
    let candidates = storage
        .scan_delivery_recovery(
            node,
            "competing-generation",
            0,
            &mut std::collections::HashSet::new(),
        )
        .await
        .unwrap()
        .reoffers;
    let candidate = candidates
        .iter()
        .find(|item| item.delivery == rereserved)
        .unwrap();
    assert_eq!(
        storage
            .reserve_delivery_reoffer(
                candidate,
                "competing-generation",
                (origin, &credential),
                None,
                || { panic!("a later Task cannot reserve before older Tasks") }
            )
            .await
            .unwrap(),
        DeliveryReofferReservation::WaitingForEarlierTask,
    );
    record_handoff(&following).await;
    record_handoff(&last).await;
    assert!(matches!(
        storage
            .reserve_delivery_reoffer(
                candidate,
                "competing-generation",
                (origin, &credential),
                None,
                || Ok(())
            )
            .await
            .unwrap(),
        DeliveryReofferReservation::Reserved(_)
    ));
    *after.connections.recovery_clock.lock().unwrap() = Some(clock + admission_wait * 2);
    let offer = tokio::time::timeout(Duration::from_secs(3), recovery.next())
        .await
        .expect("the open subscription must recover a newer reservation")
        .expect("the subscription must stay open")
        .unwrap();
    assert_eq!(offer.delivery_id, rereserved.0);
    record_handoff(&rereserved).await;

    // The first scan has finished. Simulate a fresh registration that
    // commits afterward on an old server.
    let late_command = "upgrade-redelivery-late";
    let late = DeliveryId(format!("delivery:{late_command}"));
    create_task(&after.lifecycle, late_command, &late).await;
    *after.connections.recovery_clock.lock().unwrap() = Some(clock + admission_wait * 3);
    let recovered = tokio::time::timeout(Duration::from_secs(3), recovery.next())
        .await
        .expect("an open subscription must rescan for late commits")
        .expect("recovery must stay open after exhausting its first scan")
        .unwrap();
    assert_eq!(recovered.delivery_id, late.0);
    assert_eq!(
        after
            .lifecycle
            .load_run(&run)
            .await
            .unwrap()
            .unwrap()
            .fenced_delivery_generation(&late),
        Some("new-generation")
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(1_250), recovery.next())
            .await
            .is_err(),
        "recovery must stay open without repeating an offer"
    );

    let candidates = storage
        .scan_delivery_recovery(
            node,
            "next-generation",
            0,
            &mut std::collections::HashSet::new(),
        )
        .await
        .unwrap()
        .reoffers;
    let candidate = candidates
        .iter()
        .find(|item| item.delivery == late)
        .unwrap();
    assert!(matches!(
        storage
            .reserve_delivery_reoffer(
                candidate,
                "next-generation",
                (origin, &credential),
                None,
                || Ok(())
            )
            .await
            .unwrap(),
        DeliveryReofferReservation::Reserved(_)
    ));
    assert_eq!(
        storage
            .reserve_delivery_reoffer(
                candidate,
                "other-generation",
                (origin, &credential),
                None,
                || Ok(())
            )
            .await
            .unwrap(),
        DeliveryReofferReservation::Obsolete,
        "a stale scan must not overwrite a newer reservation"
    );
    let candidates = storage
        .scan_delivery_recovery(
            node,
            "new-generation",
            0,
            &mut std::collections::HashSet::new(),
        )
        .await
        .unwrap()
        .reoffers;
    assert!(
        candidates.iter().all(|item| item.delivery != late),
        "a generation that already reserved a Delivery is ineligible"
    );
}

async fn wait_for_recovery_admission(
    connections: &WorkerConnections,
    recovery: &mut ServiceStream<Delivery>,
) {
    use futures_util::StreamExt as _;

    tokio::select! {
        biased;
        offer = recovery.next() => panic!("recovery advanced before admission: {offer:?}"),
        observed = tokio::time::timeout(
            Duration::from_secs(2),
            connections.recovery_waiting_for_admission.notified(),
        ) => observed.expect("recovery must reach the in-flight admission wait"),
    }
}

#[tokio::test]
async fn receipt_rpc_replays_an_existing_receipt_after_reconnect() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    delivery_worker_rpc(
        DeliveryWorkerRpcCase::Receipt {
            recorded_before_disconnect: true,
        },
        sqlite_fixture.url(),
    )
    .await;
}

#[tokio::test]
async fn receipt_rpc_records_the_first_handoff_receipt_after_reconnect() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    delivery_worker_rpc(
        DeliveryWorkerRpcCase::Receipt {
            recorded_before_disconnect: false,
        },
        sqlite_fixture.url(),
    )
    .await;
}

#[tokio::test]
async fn deferral_rpc_requires_the_original_admission_and_replays_it_once() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    delivery_worker_rpc(DeliveryWorkerRpcCase::NoInput, sqlite_fixture.url()).await;
}

#[tokio::test]
async fn input_rpc_distinguishes_assignment_closure_from_run_end() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    delivery_worker_rpc(DeliveryWorkerRpcCase::Closure, sqlite_fixture.url()).await;
}

#[tokio::test]
async fn compact_receipts_require_the_registered_bind_admission_for_either_id() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    delivery_worker_rpc(DeliveryWorkerRpcCase::CompactReceipt, sqlite_fixture.url()).await;
}

#[tokio::test]
async fn one_abandon_attempt_leaves_old_input_unresolved_after_server_uptime() {
    old_unresolved_input_after_server_uptime(false).await;
}

#[tokio::test]
async fn retry_after_reported_deadline_abandons_old_input_on_the_same_server() {
    old_unresolved_input_after_server_uptime(true).await;
}

async fn old_unresolved_input_after_server_uptime(retry: bool) {
    let file = tempfile::NamedTempFile::new().unwrap();
    let url = format!("sqlite://{}", file.path().display());
    delivery_worker_rpc(DeliveryWorkerRpcCase::ExpiredInput { retry }, &url).await;
}

#[tokio::test]
async fn sqlite_input_expiry_before_deadline_uses_no_writer() {
    sqlite_expiry(ExpiryProbe::BeforeDeadline).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_input_expiry_before_deadline_uses_no_writer() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    delivery_worker_rpc(
        DeliveryWorkerRpcCase::AutomaticExpiry(ExpiryProbe::BeforeDeadline),
        database.url(),
    )
    .await;
}

#[tokio::test]
async fn sqlite_automatic_input_expiry_replays_both_event_versions_once() {
    sqlite_expiry(ExpiryProbe::Replay).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_automatic_input_expiry_replays_both_event_versions_once() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    delivery_worker_rpc(
        DeliveryWorkerRpcCase::AutomaticExpiry(ExpiryProbe::Replay),
        database.url(),
    )
    .await;
}

#[tokio::test]
async fn sqlite_unreadable_input_admission_leaves_other_teams_eligible() {
    sqlite_expiry(ExpiryProbe::UnreadableAdmission).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_unreadable_input_admission_leaves_other_teams_eligible() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    delivery_worker_rpc(
        DeliveryWorkerRpcCase::AutomaticExpiry(ExpiryProbe::UnreadableAdmission),
        database.url(),
    )
    .await;
}

#[tokio::test]
async fn sqlite_slow_input_expiry_does_not_starve_the_next_candidate() {
    sqlite_expiry(ExpiryProbe::SlowCandidate).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_slow_input_expiry_does_not_starve_the_next_candidate() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    delivery_worker_rpc(
        DeliveryWorkerRpcCase::AutomaticExpiry(ExpiryProbe::SlowCandidate),
        database.url(),
    )
    .await;
}

#[tokio::test]
async fn sqlite_input_expiry_walks_past_old_pages_with_pending_candidates() {
    sqlite_expiry(ExpiryProbe::EarlierPending).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_input_expiry_walks_past_old_pages_with_pending_candidates() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    delivery_worker_rpc(
        DeliveryWorkerRpcCase::AutomaticExpiry(ExpiryProbe::EarlierPending),
        database.url(),
    )
    .await;
}

#[tokio::test]
async fn a_current_result_ends_the_assignee_task_waiting_display() {
    sqlite_expiry(ExpiryProbe::Result).await;
}

#[tokio::test]
async fn a_closed_task_window_still_records_unknown_input_without_a_notice() {
    sqlite_expiry(ExpiryProbe::ClosedWindow).await;
}

#[tokio::test]
async fn task_handoff_survives_expiry_without_becoming_a_start_receipt() {
    sqlite_expiry(ExpiryProbe::Handoff).await;
}

#[tokio::test]
async fn sqlite_socket_handoff_start_unconfirmed() {
    for case in [SocketNotice::Late, SocketNotice::Early] {
        sqlite_expiry(ExpiryProbe::SocketHandoff(case)).await;
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_socket_handoff_start_unconfirmed() {
    for case in [SocketNotice::Late, SocketNotice::Early] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        delivery_worker_rpc(
            DeliveryWorkerRpcCase::AutomaticExpiry(ExpiryProbe::SocketHandoff(case)),
            database.url(),
        )
        .await;
    }
}

#[tokio::test]
async fn socket_notice_claim_does_not_follow_the_coordinator() {
    sqlite_expiry(ExpiryProbe::SocketHandoff(SocketNotice::Claimed)).await;
}

#[tokio::test]
async fn cancelled_task_suppresses_a_ready_socket_notice_at_claim() {
    sqlite_expiry(ExpiryProbe::SocketHandoff(SocketNotice::Cancelled)).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SocketNotice {
    Late,
    Early,
    Claimed,
    Cancelled,
}

async fn sqlite_expiry(probe: ExpiryProbe) {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    delivery_worker_rpc(
        DeliveryWorkerRpcCase::AutomaticExpiry(probe),
        database.url(),
    )
    .await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExpiryProbe {
    BeforeDeadline,
    Replay,
    UnreadableAdmission,
    SlowCandidate,
    EarlierPending,
    Result,
    ClosedWindow,
    Handoff,
    SocketHandoff(SocketNotice),
}

enum DeliveryWorkerRpcCase {
    Receipt { recorded_before_disconnect: bool },
    CompactReceipt,
    ExpiredInput { retry: bool },
    AutomaticExpiry(ExpiryProbe),
    NoInput,
    Closure,
}

async fn delivery_worker_rpc(case: DeliveryWorkerRpcCase, url: &str) {
    use azami_application::{InitialSeating, RunCommand, SeatingCommand};
    use azami_formation::{
        FormationDefinition, ReportId, ReportKind, RoleId, RunEvent, RunStart, RunTransition,
        SeatBinding, SeatingActor, SeatingChange, Task, TaskId,
    };
    use azami_protocol::azami::v1::{
        DeliveryReceipt, ObservationSnapshot, RecordDeliveryReceiptResponseOwnedView,
    };
    use azami_storage::{LedgerActor, MigrationMode, NewLedgerEvent};

    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let credential = "fixture-receipt-worker";
    let authority = digest("fixture-handshake-bootstrap");
    let key = [42; 32];
    storage
        .configure_enrollment_registry(Some(&authority), Some(&key), false)
        .await
        .unwrap();
    let node =
        enroll_handshake_fixture_worker(&storage, &origin, &key, authority, credential).await;
    let transport = Arc::new(WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    let run = RunId("run".into());
    let member = MemberId("member".into());
    let role = RoleId("coordinator".into());
    let binding = SeatBinding {
        window_id: None,
        node_id: node.clone(),
        pane_id: "pane".into(),
        session_id: if matches!(
            case,
            DeliveryWorkerRpcCase::AutomaticExpiry(ExpiryProbe::SocketHandoff(_))
        ) {
            "claude:tty:42:1:fixture-conversation".into()
        } else {
            "session".into()
        },
    };
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let automatic_expiry = matches!(case, DeliveryWorkerRpcCase::AutomaticExpiry(_));
    let mut definition =
        "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n"
            .to_owned();
    let sender = MemberId("original-sender".into());
    let successor = MemberId("new-coordinator".into());
    let successor_role = RoleId("replacement".into());
    let seat = |pane: &str| SeatBinding {
        pane_id: pane.into(),
        session_id: format!("{pane}-session"),
        ..binding.clone()
    };
    let sender_seat = seat("sender-pane");
    let successor_seat = seat("successor-pane");
    let mut seats = vec![SeatingChange::Add {
        role: role.clone(),
        member: member.clone(),
        binding: binding.clone(),
    }];
    if automatic_expiry {
        definition.push_str("[[roles]]\nid = 'assignee'\n[[roles]]\nid = 'replacement'\n");
        seats = vec![
            SeatingChange::Add {
                role: role.clone(),
                member: sender.clone(),
                binding: sender_seat.clone(),
            },
            SeatingChange::Add {
                role: RoleId("assignee".into()),
                member: member.clone(),
                binding: binding.clone(),
            },
            SeatingChange::Add {
                role: successor_role.clone(),
                member: successor.clone(),
                binding: successor_seat.clone(),
            },
        ];
    }
    transport
        .lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: "start",
                occurred_at: 1,
                actor: &actor,
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(&definition).unwrap(),
                    definition_digest: "fixture-digest".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats,
            },
            |_| true,
        )
        .await
        .unwrap();
    let task = TaskId("assignment".into());
    let task_time = if automatic_expiry {
        crate::unix_epoch_milliseconds(std::time::SystemTime::now()).unwrap()
    } else {
        2
    };
    let coordinator = RunPrincipal {
        placement_event: None,
        run: run.clone(),
        member: if automatic_expiry {
            sender.clone()
        } else {
            member.clone()
        },
        role: role.clone(),
        binding: if automatic_expiry {
            sender_seat.clone()
        } else {
            binding.clone()
        },
    };
    transport
        .lifecycle
        .create_task(
            &RunCommand {
                run: &run,
                command_id: "assign",
                occurred_at: task_time,
            },
            &coordinator,
            Task {
                id: task.clone(),
                member: member.clone(),
                summary: "Check the example".into(),
                touching: vec![],
                acceptance: vec!["The example runs".into()],
            },
        )
        .await
        .unwrap();
    let prepare_delivery = async |delivery: &DeliveryId, token_digest, compact| {
        storage
            .append_run_command(&[NewLedgerEvent {
                event_id: delivery.0.clone(),
                occurred_at: 3,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(binding.node_id.clone()),
                command_id: Some(format!("register:{}", delivery.0)),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::RegisterDelivery {
                        delivery: delivery.clone(),
                        task: task.clone(),
                        destination: binding.clone(),
                    },
                },
            }])
            .await
            .unwrap();
        storage
            .append_run_command(&[NewLedgerEvent {
                event_id: format!("offer:{}", delivery.0),
                occurred_at: 3,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(node.clone()),
                command_id: Some(format!("reserve:{}", delivery.0)),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::ReserveFencedDeliveryOffer {
                        delivery: delivery.clone(),
                        generation: "before".into(),
                        previous_generation: None,
                    },
                },
            }])
            .await
            .unwrap();
        transport
            .lifecycle
            .bind_delivery_session_with_credential(
                (&node, Some((&origin, &digest(credential)))),
                &DeliveryCommand {
                    command_id: &format!("bind:{}", delivery.0),
                    delivery,
                    occurred_at: 3,
                },
                DeliveryBindEvidence::native(
                    DeliveryHookEvidence {
                        session_id: binding.session_id.clone(),
                        token_digest,
                    },
                    Some("native-session".into()),
                ),
                compact,
                Some("before"),
                || Ok(()),
            )
            .await
            .unwrap()
    };
    let delivery = DeliveryId("delivery".into());
    let compact = matches!(case, DeliveryWorkerRpcCase::CompactReceipt);
    let reference = "0123abcd";
    let token_digest = if compact { digest(reference) } else { [7; 32] };
    let bind_event_id = prepare_delivery(&delivery, token_digest, compact).await;
    if let DeliveryWorkerRpcCase::AutomaticExpiry(probe) = case {
        if probe == ExpiryProbe::BeforeDeadline {
            storage
                .append_delivery_input_with_credential(
                    &delivery,
                    &node,
                    DeliveryInputBinding {
                        generation: "before",
                        expected_session_id: &binding.session_id,
                        bind_event_id: &bind_event_id,
                    },
                    (60_000, 1_000),
                    None,
                    {
                        let confirm = || Ok(());
                        move |_| confirm()
                    },
                )
                .await
                .map(|admission| admission.map(|admission| admission.event_id))
                .unwrap()
                .unwrap();
            let (_, candidates) = storage.scan_delivery_input_expiries(0).await.unwrap();
            let [candidate] = candidates.as_slice() else {
                panic!("expected one pending admission");
            };
            assert_eq!(candidate.delivery(), &delivery);
            let (outcome, writes) = azami_storage::test_fixtures::count_writer_acquisitions(
                storage.expire_delivery_input(candidate, |_, _, _| {
                    panic!("the lease was checked before the persisted deadline")
                }),
            )
            .await;
            assert!(matches!(
                outcome.unwrap(),
                azami_storage::InputExpiryOutcome::Pending
            ));
            assert_eq!(writes, 0, "a future admission must not enter the writer");
            return;
        }
        let admit = async |delivery: &DeliveryId, bound: &str| {
            let admission = storage
                .append_delivery_input_with_credential(
                    delivery,
                    &node,
                    DeliveryInputBinding {
                        generation: "before",
                        expected_session_id: &binding.session_id,
                        bind_event_id: bound,
                    },
                    transport.delivery_input_timing.millis(),
                    None,
                    {
                        let confirm = || Ok(());
                        move |_| confirm()
                    },
                )
                .await
                .map(|admission| admission.map(|admission| admission.event_id))
                .unwrap()
                .unwrap();
            azami_storage::test_fixtures::backdate_fixture_input_admission(
                &storage, &admission, 60_000,
            )
            .await
            .unwrap();
            admission
        };
        if probe == ExpiryProbe::UnreadableAdmission {
            azami_storage::test_fixtures::seed_unreadable_input_admission(&storage).await;
        }
        admit(&delivery, &bind_event_id).await;
        // Seed a stored v1 record to exercise replay alongside automatic v2 settlement.
        let actor = SeatingActor::Member {
            member: sender.clone(),
            role: role.clone(),
            session_id: sender_seat.session_id.clone(),
        };
        let historic = NewLedgerEvent {
            event_id: "run-command:historic-abandon".into(),
            occurred_at: 0,
            source_at: None,
            actor: LedgerActor {
                expected_placement_event: None,
                member: Some(sender.clone()),
                role: Some(role.clone()),
                session_id: Some(sender_seat.session_id.clone()),
            },
            node_id: Some(sender_seat.node_id.clone()),
            command_id: Some("historic-abandon".into()),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::AbandonDeliveryInput {
                    delivery: delivery.clone(),
                    reason: "Previous coordinator confirmed expiry".into(),
                    checked_at_ms: 0,
                },
            },
        };
        azami_storage::test_fixtures::seed_coordinator_input_abandonment(
            &storage, &actor, &historic,
        )
        .await
        .unwrap();

        let early = DeliveryId("not-yet-due".into());
        if probe == ExpiryProbe::EarlierPending {
            let bound = prepare_delivery(&early, [15; 32], false).await;
            storage
                .append_delivery_input_with_credential(
                    &early,
                    &node,
                    DeliveryInputBinding {
                        generation: "before",
                        expected_session_id: &binding.session_id,
                        bind_event_id: &bound,
                    },
                    (60_000, 1_000),
                    None,
                    {
                        let confirm = || Ok(());
                        move |_| confirm()
                    },
                )
                .await
                .map(|admission| admission.map(|admission| admission.event_id))
                .unwrap()
                .unwrap();
            azami_storage::test_fixtures::seed_input_admission_with_unreadable_history(&storage)
                .await;
        }

        const HISTORICAL_SETTLEMENTS: usize = 64;
        let extra_history = if probe == ExpiryProbe::Replay
            && std::env::var_os("AZAMI_TEST_LARGE_INPUT_EXPIRY_HISTORY").is_some()
        {
            16_384
        } else {
            0
        };
        if matches!(probe, ExpiryProbe::Replay | ExpiryProbe::EarlierPending) {
            for index in 0..HISTORICAL_SETTLEMENTS {
                let past = DeliveryId(format!("past-expiry-{index}"));
                let bound = prepare_delivery(&past, [13; 32], false).await;
                admit(&past, &bound).await;
                let mut decided = historic.clone();
                decided.event_id = format!("historic:{}", past.0);
                decided.command_id = Some(decided.event_id.clone());
                let RunTransition::AbandonDeliveryInput { delivery, .. } =
                    &mut decided.event.transition
                else {
                    unreachable!("historic fixture is an abandonment");
                };
                *delivery = past;
                azami_storage::test_fixtures::seed_coordinator_input_abandonment(
                    &storage, &actor, &decided,
                )
                .await
                .unwrap();
            }
        }

        if extra_history > 0 {
            azami_storage::test_fixtures::repeat_fixture_input_settlement(&storage, extra_history)
                .await;
        }

        let slow = DeliveryId("slow-expiry".into());
        if probe == ExpiryProbe::SlowCandidate {
            let bound = prepare_delivery(&slow, [14; 32], false).await;
            admit(&slow, &bound).await;
        }

        let automatic = DeliveryId("automatic-expiry".into());
        let automatic_bind = prepare_delivery(&automatic, [9; 32], false).await;
        admit(&automatic, &automatic_bind).await;
        let admitted = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert!(
            admitted
                .delivery_recovery_summaries()
                .iter()
                .any(|summary| summary.current_delivery_id == automatic.0
                    && summary.state == "confirming_input"
                    && summary.reason_code == "awaiting_input_confirmation")
        );
        let socket_process = format!("42:1:{}", "a".repeat(64));
        if matches!(probe, ExpiryProbe::Handoff | ExpiryProbe::SocketHandoff(_)) {
            transport
                .lifecycle
                .record_delivery_receipt_with_credential(
                    (&node, None),
                    &DeliveryCommand {
                        command_id: "queue-handoff",
                        delivery: &automatic,
                        occurred_at: task_time,
                    },
                    None,
                    if matches!(probe, ExpiryProbe::SocketHandoff(_)) {
                        DeliveryReceiptEvidence::SocketHandoff(&socket_process)
                    } else {
                        DeliveryReceiptEvidence::PaneHandoff
                    },
                    None,
                    || Ok(()),
                )
                .await
                .unwrap();
        }
        let receipt_wins = DeliveryId("receipt-wins-expiry".into());
        let receipt_bind = prepare_delivery(&receipt_wins, [11; 32], false).await;
        admit(&receipt_wins, &receipt_bind).await;
        let receipt = async |delivery: &DeliveryId, command_id: &str, token_digest| {
            transport
                .lifecycle
                .record_delivery_receipt_with_credential(
                    (&node, None),
                    &DeliveryCommand {
                        command_id,
                        delivery,
                        occurred_at: task_time,
                    },
                    None,
                    DeliveryReceiptEvidence::AgentHook(DeliveryHookEvidence {
                        session_id: "native-session".into(),
                        token_digest,
                    }),
                    None,
                    || Ok(()),
                )
                .await
                .unwrap();
        };
        receipt(&receipt_wins, "receipt-first", [11; 32]).await;
        let no_input = DeliveryId("no-input-wins-expiry".into());
        let no_input_bind = prepare_delivery(&no_input, [12; 32], false).await;
        let no_input_admission = admit(&no_input, &no_input_bind).await;
        storage
            .append_worker_deferral_with_credential(
                &no_input,
                (&node, "before"),
                azami_formation::DeliveryDeferralReason::NoEligibleNativeRoute,
                task_time,
                (
                    Some(azami_formation::DeliveryNonSubmissionReport {
                        admission_event_id: Some(&no_input_admission),
                        admission_generation: None,
                        details: azami_formation::DeliveryNonSubmission {
                            route: azami_formation::DeliveryNativeRoute::SessionQueue,
                            reason:
                                azami_formation::DeliveryNonSubmissionReason::RejectedBeforeInput,
                        },
                    }),
                    None,
                    None,
                    None,
                ),
                || Ok(()),
            )
            .await
            .map(|recorded| recorded.map(|(event, _)| event))
            .unwrap()
            .unwrap();
        let notice_id = format!("start-unconfirmed:{}", automatic.0);
        if probe == ExpiryProbe::SocketHandoff(SocketNotice::Claimed) {
            storage
                .confirm_socket_exit(
                    &automatic.0,
                    &node,
                    &socket_process,
                    (&origin, &digest(credential)),
                    |_| {},
                )
                .await
                .unwrap();
            storage
                .remember_direct_window(
                    &node,
                    &sender_seat.pane_id,
                    &sender_seat.session_id,
                    "sender-window",
                )
                .await
                .unwrap();
            assert!(
                storage
                    .claim_direct_offer(
                        &notice_id,
                        &node,
                        "sender-window",
                        &sender_seat.session_id,
                        &sender,
                        "abcdef12"
                    )
                    .await
                    .unwrap()
                    .is_some()
            );
        }
        // Leave the assignment with its assignee and swap the coordinator Role
        // after the original sender issued it and input was admitted.
        let swap = [
            SeatingChange::Reseat {
                source: role.clone(),
                destination: successor_role.clone(),
                member: sender.clone(),
                binding: sender_seat.clone(),
            },
            SeatingChange::Reseat {
                source: successor_role.clone(),
                destination: role.clone(),
                member: successor.clone(),
                binding: successor_seat.clone(),
            },
        ];
        let before = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        let changed = transport
            .lifecycle
            .seat_with_admission(
                &RunCommand {
                    run: &run,
                    command_id: "coordinator-swap",
                    occurred_at: task_time,
                },
                &coordinator,
                &before.seating_revision(&swap),
                &swap,
                None,
                azami_storage::SeatingAdmission::new(|_| true),
            )
            .await
            .unwrap();
        assert_eq!(changed.projection.occupant(&role), Some(&successor));

        let reopened = Arc::new(Storage::connect(url).await.unwrap());
        if probe == ExpiryProbe::UnreadableAdmission {
            let (through, candidates) = reopened.scan_delivery_input_expiries(0).await.unwrap();
            let deliveries: Vec<_> = candidates
                .iter()
                .map(|candidate| candidate.delivery())
                .collect();
            assert!(deliveries.contains(&&automatic));
            assert!(deliveries.iter().all(|delivery| delivery.0 != "unreadable"));
            assert!(
                reopened
                    .scan_delivery_input_expiries(through)
                    .await
                    .unwrap()
                    .1
                    .is_empty()
            );
        }
        let restarted = WorkerTransport::new(
            Arc::clone(&reopened),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
        );
        if probe == ExpiryProbe::ClosedWindow {
            use azami_protocol::azami::v1::{
                ObservedPane, ObservedSession, ObservedTargetKind,
                report_observations_request::Report,
            };
            restarted.connections.connect(
                &node,
                "after",
                WorkerResources::default(),
                [
                    WORKER_OBSERVATIONS_CAPABILITY,
                    azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY,
                ]
                .map(str::to_owned)
                .to_vec(),
            );
            let observe = |sequence, report, native_window_closed| {
                restarted
                    .connections
                    .report_observations(
                        &node,
                        ReportObservationsRequest {
                            connection_generation: "after".into(),
                            sequence,
                            report: Some(report),
                            native_window_closed,
                            ..Default::default()
                        },
                    )
                    .unwrap()
            };
            observe(
                1,
                Report::Snapshot(Box::new(ObservationSnapshot {
                    panes: vec![ObservedPane {
                        pane_id: binding.pane_id.clone(),
                        window_id: Some(binding.pane_id.clone()),
                        target_kind: ObservedTargetKind::NativeTerminal.into(),
                        session: ObservedSession {
                            session_id: binding.session_id.clone(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })),
                false,
            );
            assert_eq!(
                restarted
                    .connections
                    .direct_window_session(&node, &binding.pane_id)
                    .as_deref(),
                Some(binding.session_id.as_str()),
            );
            observe(2, Report::PaneRemovedId(binding.pane_id.clone()), true);
            assert!(
                restarted
                    .connections
                    .direct_window_session(&node, &binding.pane_id)
                    .is_none()
            );
        }
        let first = Instant::now();
        let mut sweep = super::InputExpirySweep::default();
        if probe == ExpiryProbe::SlowCandidate {
            let deadline = first + Duration::from_secs(5);
            for _ in 0..2 {
                use tokio::{sync::oneshot, time::timeout_at};

                let (entered, waiting) = oneshot::channel();
                let (_resume, paused) = oneshot::channel();
                sweep.pause_candidate = Some((slow.clone(), entered, paused));
                let tick = sweep.sweep(&restarted, first);
                tokio::pin!(tick);
                tokio::select! {
                    () = &mut tick => panic!("expiry did not reach the stalled candidate"),
                    signal = timeout_at(deadline, waiting) => signal.unwrap().unwrap(),
                }
            }
            assert_eq!(
                restarted
                    .connections
                    .input_admission_observed_at(&automatic),
                Some(first)
            );
            return;
        }
        if extra_history > 0 {
            let started = Instant::now();
            let result =
                tokio::time::timeout(crate::REPORT_PURGE_BUDGET, sweep.sweep(&restarted, first))
                    .await;
            eprintln!("first input settlement: {:?}", started.elapsed());
            result.expect("the first settlement sweep must finish within the maintenance budget");
        } else {
            sweep.sweep(&restarted, first).await;
        }
        if probe == ExpiryProbe::Replay {
            let (_, pending) = reopened.scan_delivery_input_expiries(0).await.unwrap();
            assert_eq!(
                pending.len(),
                1,
                "only the unresolved admission should be discovered after restart"
            );
            assert_eq!(pending[0].delivery(), &automatic);
        }
        if probe == ExpiryProbe::EarlierPending {
            assert_eq!(
                restarted
                    .connections
                    .input_admission_observed_at(&automatic),
                Some(first),
                "an earlier pending candidate must not defer discovery to the next tick"
            );
            sweep
                .sweep(&restarted, first + Duration::from_millis(6_002))
                .await;
            let current = restarted.lifecycle.load_run(&run).await.unwrap().unwrap();
            assert!(current.has_unresolved_delivery_input(&early));
            assert!(!current.has_unresolved_delivery_input(&automatic));
            return;
        }
        if probe == ExpiryProbe::Replay {
            assert_eq!(
                restarted
                    .connections
                    .input_admission_observed_at(&automatic),
                Some(first),
                "a settled first page must not defer the first lease check to the next tick"
            );
        }
        sweep
            .sweep(&restarted, first + Duration::from_millis(6_000))
            .await;
        let still_waiting = restarted.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert_eq!(
            still_waiting.has_unresolved_delivery_input(&automatic),
            !matches!(probe, ExpiryProbe::Handoff | ExpiryProbe::SocketHandoff(_))
        );

        let mut competing = super::InputExpirySweep::default();
        competing
            .sweep(&restarted, first + Duration::from_millis(6_000))
            .await;
        let due = first + Duration::from_millis(6_002);
        tokio::join!(
            sweep.sweep(&restarted, due),
            competing.sweep(&restarted, due)
        );
        let settled = restarted.lifecycle.load_run(&run).await.unwrap().unwrap();
        if matches!(probe, ExpiryProbe::Handoff | ExpiryProbe::SocketHandoff(_)) {
            let receipts = settled.delivery_receipts(&automatic);
            assert_eq!(
                receipts.len(),
                1,
                "expiry must preserve the original handoff"
            );
            assert_eq!(
                receipts[0].stage,
                azami_formation::DeliveryReceiptStage::Received
            );
            assert!(!settled.delivery_is_pending(&automatic));
            if let ExpiryProbe::SocketHandoff(case) = probe {
                let start_first = case == SocketNotice::Early;
                let count = async || {
                    reopened
                        .waiting_direct_messages(&node, Some(&successor_seat.pane_id))
                        .await
                        .unwrap()
                        .iter()
                        .filter(|row| row.delivery_id == notice_id)
                        .count()
                };
                reopened
                    .remember_direct_window(
                        &node,
                        &successor_seat.pane_id,
                        &successor_seat.session_id,
                        "successor-window",
                    )
                    .await
                    .unwrap();
                assert_eq!(count().await, 0);
                if start_first {
                    receipt(&automatic, "socket-start-first", [9; 32]).await;
                }
                for _ in 0..2 {
                    reopened
                        .confirm_socket_exit(
                            &automatic.0,
                            &node,
                            &socket_process,
                            (&origin, &digest(credential)),
                            |_| {},
                        )
                        .await
                        .unwrap();
                }
                if case == SocketNotice::Claimed {
                    assert_eq!(count().await, 0);
                    return;
                }
                assert_eq!(count().await, usize::from(!start_first));
                if case == SocketNotice::Cancelled {
                    restarted
                        .lifecycle
                        .cancel_task_with_entry(
                            &RunCommand {
                                run: &run,
                                command_id: "cancel-notice",
                                occurred_at: task_time,
                            },
                            &RunPrincipal {
                                placement_event: None,
                                run: run.clone(),
                                member: successor.clone(),
                                role: role.clone(),
                                binding: successor_seat.clone(),
                            },
                            task.clone(),
                            "Cancelled before the notice".into(),
                            None,
                        )
                        .await
                        .unwrap();
                    assert!(
                        reopened
                            .claim_direct_offer(
                                &notice_id,
                                &node,
                                "successor-window",
                                &successor_seat.session_id,
                                &successor,
                                "abcdef12"
                            )
                            .await
                            .unwrap()
                            .is_none()
                    );
                    return;
                }
                if !start_first {
                    receipt(&automatic, "socket-start-late", [9; 32]).await;
                    assert_eq!(count().await, 0);
                }
            } else {
                // A receipt from a Worker that does not send the new field keeps its existing behavior.
                assert!(
                    reopened
                        .socket_start_page(&Default::default())
                        .await
                        .unwrap()
                        .is_empty()
                );
            }
            return;
        }
        assert!(settled.delivery_recovery_summaries().iter().any(|summary| {
            summary.current_delivery_id == automatic.0
                && summary.state == "uncertain"
                && summary.reason_code == "input_outcome_unknown"
        }));
        assert!(!settled.has_unresolved_delivery_input(&automatic));
        assert!(settled.delivery_receipts(&automatic).is_empty());
        assert!(!settled.delivery_is_pending(&automatic));
        assert!(!settled.task(&task).unwrap().is_closed());
        assert!(!settled.is_ended());
        assert_eq!(
            azami_storage::test_fixtures::fixture_direct_message_notice_count(
                &reopened,
                &automatic.0,
            )
            .await
            .unwrap(),
            0,
            "automatic Task input expiry must not register a notice row"
        );
        let messages = reopened
            .waiting_direct_messages_for_window(&node, None, None)
            .await
            .unwrap();
        assert!(messages.malformed.is_empty());
        assert!(
            messages.ready.is_empty(),
            "automatic Task input expiry must not queue a delivery"
        );
        if probe == ExpiryProbe::Result {
            let assignee = RunPrincipal {
                placement_event: None,
                run: run.clone(),
                member: member.clone(),
                role: RoleId("assignee".into()),
                binding: binding.clone(),
            };
            restarted
                .lifecycle
                .report_with_notification(
                    &RunCommand {
                        run: &run,
                        command_id: "current-assignee-report",
                        occurred_at: task_time,
                    },
                    &assignee,
                    &task,
                    azami_formation::ReportId("current-report".into()),
                    azami_formation::ReportKind::Result,
                    "Completed",
                )
                .await
                .map(|(result, _)| result)
                .unwrap();
            let inbox = restarted
                .lifecycle
                .read_inbox_with_entry(&assignee, &run, &member, None, false, None)
                .await
                .unwrap();
            assert!(
                restarted
                    .lifecycle
                    .load_run(&run)
                    .await
                    .unwrap()
                    .unwrap()
                    .delivery_receipts(&automatic)
                    .is_empty(),
                "the Result cannot confirm input of the original Task body"
            );
            let entry = inbox
                .entries
                .iter()
                .find(|entry| entry.task == task)
                .unwrap();
            assert_eq!(entry.task_details.as_ref().unwrap().0, "result_submitted");
            assert!(
                entry.delivery_recovery.iter().all(|summary| {
                    summary.current_delivery_id != automatic.0
                        || !matches!(
                            summary.reason_code.as_str(),
                            "codex_queued"
                                | "awaiting_input_confirmation"
                                | "input_outcome_unknown"
                        )
                }),
                "the current Result must end the waiting display: {:?}",
                entry.delivery_recovery,
            );
            return;
        }
        if probe == ExpiryProbe::Replay {
            assert!(
                reopened
                    .scan_delivery_input_expiries(0)
                    .await
                    .unwrap()
                    .1
                    .is_empty()
            );
            // Looking up present work does not prove that its original body entered the conversation.
            let assignee = RunPrincipal {
                placement_event: None,
                run: run.clone(),
                member: member.clone(),
                role: RoleId("assignee".into()),
                binding: binding.clone(),
            };
            restarted
                .lifecycle
                .read_task_reports_with_entry(&assignee, &run, &task, 0, 0, None)
                .await
                .unwrap();
            let reread = restarted.lifecycle.load_run(&run).await.unwrap().unwrap();
            assert!(reread.delivery_receipts(&automatic).is_empty());
            assert!(reread.delivery_recovery_summaries().iter().any(|summary| {
                summary.current_delivery_id == automatic.0
                    && summary.attempt_count == 1
                    && summary.reason_code == "input_outcome_unknown"
            }));
        }
        receipt(&automatic, "receipt-late", [9; 32]).await;
        sweep.sweep(&restarted, due).await;
        let events = reopened.read_run_events(&run).await.unwrap();
        let settlements: Vec<_> = events
            .iter()
            .filter(|row| {
                matches!(
                    row.entry.event.transition,
                    RunTransition::AbandonDeliveryInput { .. }
                )
            })
            .collect();
        assert_eq!(
            settlements.len(),
            2 + if probe == ExpiryProbe::Replay {
                HISTORICAL_SETTLEMENTS + usize::try_from(extra_history).unwrap()
            } else {
                0
            }
        );
        assert_eq!(settlements[0].schema_version, 1);
        assert!(matches!(
            settlements[0].seating_actor,
            Some(SeatingActor::Member { .. })
        ));
        let last = settlements.last().unwrap();
        assert_eq!(last.schema_version, 2);
        assert_eq!(last.seating_actor, None);
        assert!(last.entry.command_id.is_none());
        assert_eq!(
            last.entry.event_id,
            "expired-input-unknown:automatic-expiry"
        );
        assert_eq!(
            last.entry.causation_id.as_deref(),
            Some("delivery-input:automatic-expiry")
        );
        let replay = restarted.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert_eq!(replay.delivery_receipts(&automatic).len(), 1);
        assert_eq!(replay.delivery_receipts(&receipt_wins).len(), 1);
        assert!(!replay.delivery_is_pending(&automatic));
        return;
    }
    if let DeliveryWorkerRpcCase::ExpiredInput { retry } = case {
        use azami_application::RunCommandError;
        use azami_formation::TransitionError;

        let admission = storage
            .append_delivery_input_with_credential(
                &delivery,
                &node,
                DeliveryInputBinding {
                    generation: "before",
                    expected_session_id: &binding.session_id,
                    bind_event_id: &bind_event_id,
                },
                transport.delivery_input_timing.millis(),
                None,
                {
                    let confirm = || Ok(());
                    move |_| confirm()
                },
            )
            .await
            .map(|admission| admission.map(|admission| admission.event_id))
            .unwrap()
            .unwrap();
        const TWO_DAYS_MS: i64 = 2 * 24 * 60 * 60 * 1_000;
        azami_storage::test_fixtures::backdate_fixture_input_admission(
            &storage,
            &admission,
            TWO_DAYS_MS,
        )
        .await
        .unwrap();

        let restarted = WorkerTransport::new(
            Arc::new(Storage::connect(url).await.unwrap()),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
        );
        let cancel = async || {
            restarted
                .lifecycle
                .cancel_task_with_entry(
                    &RunCommand {
                        run: &run,
                        command_id: "cancel",
                        occurred_at: 4,
                    },
                    &coordinator,
                    task.clone(),
                    "The Task is no longer needed".into(),
                    None,
                )
                .await
        };
        assert!(matches!(
            cancel().await,
            Err(RunCommandError::Ledger(LedgerError::DeliveryTransition(
                TransitionError::DeliveryInputUnresolved { delivery: blocked }
            ))) if blocked == delivery
        ));
        // The restarted registry is already about 19 hours old when the
        // previous admission is checked for the first time.
        let first_check = Instant::now() + Duration::from_hours(19);
        let (_, expiries) = restarted
            .storage
            .scan_delivery_input_expiries(0)
            .await
            .unwrap();
        let [candidate] = expiries.as_slice() else {
            panic!("expected the original input admission");
        };
        assert_eq!(candidate.delivery(), &delivery);
        let settle = async |elapsed_ms| {
            let at = first_check + Duration::from_millis(elapsed_ms);
            restarted
                .storage
                .expire_delivery_input(candidate, |admitted, deadline, now| {
                    assert_eq!(deadline - admitted, 6_001);
                    assert!(now - admitted >= TWO_DAYS_MS);
                    let result = restarted.connections.confirm_input_lease(
                        candidate.delivery(),
                        admitted,
                        deadline,
                        now,
                        at,
                    );
                    if let Err(LedgerError::DeliveryTransition(
                        TransitionError::DeliveryInputLeaseActive { abandon_after_ms },
                    )) = &result
                    {
                        assert_eq!(*abandon_after_ms - now, 6_002 - elapsed_ms as i64);
                    }
                    result
                })
                .await
                .unwrap()
        };
        assert!(matches!(
            settle(0).await,
            azami_storage::InputExpiryOutcome::Pending
        ));
        if !retry {
            let projection = restarted.lifecycle.load_run(&run).await.unwrap().unwrap();
            assert!(projection.has_unresolved_delivery_input(&delivery));
            assert!(projection.delivery_receipts(&delivery).is_empty());
            assert!(matches!(
                cancel().await,
                Err(RunCommandError::Ledger(LedgerError::DeliveryTransition(
                    TransitionError::DeliveryInputUnresolved { .. }
                )))
            ));
            return;
        }
        restarted
            .connections
            .connect(&node, "replacement", WorkerResources::default(), vec![]);
        assert!(matches!(
            settle(6_000).await,
            azami_storage::InputExpiryOutcome::Pending
        ));
        assert!(matches!(
            settle(6_002).await,
            azami_storage::InputExpiryOutcome::Finished(_)
        ));
        cancel().await.unwrap();
        return;
    }
    let router = Arc::clone(&transport).router(false);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let send = |delivery_id: &str, generation: &str, stage, source| {
        http.post(format!(
            "{origin}/azami.v1.WorkerService/RecordDeliveryReceipt"
        ))
        .bearer_auth(credential)
        .header("content-type", "application/proto")
        .header("connect-protocol-version", "1")
        .body(
            connectrpc::codec::encode_proto(&RecordDeliveryReceiptRequest {
                command_id: "receipt-command".into(),
                receipt: DeliveryReceipt {
                    delivery_id: delivery_id.into(),
                    stage,
                    source,
                    ..Default::default()
                }
                .into(),
                connection_generation: Some(generation.into()),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
    };
    let hook_receipt = |bearer: &str, id: &str, session: &str, digest: [u8; 32]| {
        http.post(format!(
            "{origin}/azami.v1.WorkerService/RecordDeliveryReceipt"
        ))
        .bearer_auth(bearer)
        .header("content-type", "application/proto")
        .header("connect-protocol-version", "1")
        .body(
            connectrpc::codec::encode_proto(&RecordDeliveryReceiptRequest {
                command_id: "fixture-hook-receipt".into(),
                receipt: DeliveryReceipt {
                    delivery_id: id.into(),
                    stage: ReceiptStage::TurnStarted.into(),
                    source: ReceiptSource::AgentHook.into(),
                    ..Default::default()
                }
                .into(),
                hook_evidence: azami_protocol::azami::v1::DeliveryHookEvidence {
                    session_id: session.into(),
                    token_digest: digest.to_vec(),
                    ..Default::default()
                }
                .into(),
                connection_generation: Some("before".into()),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
    };
    let received = |generation| {
        send(
            &delivery.0,
            generation,
            ReceiptStage::Received.into(),
            ReceiptSource::Worker.into(),
        )
    };
    transport.connections.connect(
        &node,
        "before",
        WorkerResources::default(),
        vec![
            WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
            WORKER_DELIVERY_INPUT_CAPABILITY.into(),
            WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DELIVERY_REOFFER_CAPABILITY.into(),
            azami_protocol::WORKER_RETIREMENT_CAPABILITY.into(),
        ],
    );
    let begin = |session_id: &str| {
        http.post(format!(
            "{origin}/azami.v1.WorkerService/BeginDeliveryInput"
        ))
        .bearer_auth(credential)
        .header("content-type", "application/proto")
        .header("connect-protocol-version", "1")
        .body(
            connectrpc::codec::encode_proto(&BeginDeliveryInputRequest {
                delivery_id: delivery.0.clone(),
                expected_session_id: session_id.into(),
                connection_generation: "before".into(),
                bind_event_id: bind_event_id.clone(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
    };
    assert_eq!(
        begin("session").await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    let _subscription = transport.connections.subscribe(&node, "before").unwrap();
    assert_eq!(
        begin("different-session").await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    let publish = |sequence, session: Option<&str>, continuity_only| {
        transport
            .connections
            .report_observations(
                &node,
                ReportObservationsRequest {
                    connection_generation: "before".into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "pane".into(),
                                session: session
                                    .map(|id: &str| ObservedSession {
                                        session_id: id.into(),
                                        continuity_only,
                                        ..Default::default()
                                    })
                                    .into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    if matches!(case, DeliveryWorkerRpcCase::Closure) {
        let handoff = DeliveryId("late-pane-handoff".into());
        prepare_delivery(&handoff, [8; 32], false).await;
        publish(1, Some("session"), false);
        assert_eq!(begin("session").await.unwrap().status(), StatusCode::OK);
        transport
            .lifecycle
            .record_delivery_receipt_with_credential(
                (&node, None),
                &DeliveryCommand {
                    command_id: "received-before-close",
                    delivery: &delivery,
                    occurred_at: 4,
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        let command = |id| RunCommand {
            run: &run,
            command_id: id,
            occurred_at: 4,
        };
        transport
            .lifecycle
            .report_with_notification(
                &command("result"),
                &coordinator,
                &task,
                ReportId("result".into()),
                ReportKind::Result,
                "Fixture report",
            )
            .await
            .map(|(result, _)| result)
            .unwrap();
        transport
            .lifecycle
            .close_task_with_entry(
                &command("close"),
                &coordinator,
                &task,
                |_, _, _, _| Ok(()),
                None,
            )
            .await
            .unwrap();
        let closed = begin("session").await.unwrap();
        assert_eq!(closed.status(), StatusCode::BAD_REQUEST);
        assert!(
            closed
                .text()
                .await
                .unwrap()
                .contains("assignment_already_closed")
        );
        transport
            .lifecycle
            .end_with_entry(&command("end"), &coordinator, None, None)
            .await
            .unwrap();
        let ended = begin("session").await.unwrap();
        assert_eq!(ended.status(), StatusCode::BAD_REQUEST);
        assert!(ended.text().await.unwrap().contains("run_ended"));

        publish(2, Some("session"), false);
        let late_receipt = |command_id| DeliveryCommand {
            command_id,
            delivery: &delivery,
            occurred_at: 5,
        };
        transport
            .lifecycle
            .record_delivery_receipt_with_credential(
                (&node, None),
                &DeliveryCommand {
                    delivery: &handoff,
                    ..late_receipt("received-after-end")
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        let snapshot = transport
            .current_member_seat(
                &node,
                MemberCredentialBinding {
                    run_id: run.0.clone(),
                    member_id: member.0,
                    pane_id: "pane".into(),
                    session_id: "session".into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert!(snapshot.ended);
        transport
            .lifecycle
            .record_delivery_receipt_with_credential(
                (&node, None),
                &late_receipt("turn-started-after-end"),
                None,
                DeliveryReceiptEvidence::AgentHook(DeliveryHookEvidence {
                    session_id: "native-session".into(),
                    token_digest: [7; 32],
                }),
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        transport
            .with_current_member_seat((&origin, digest(credential)), snapshot, |_, _, _| Ok(()))
            .await
            .unwrap();
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    let unobserved = begin("session").await.unwrap();
    assert_eq!(unobserved.status(), StatusCode::BAD_REQUEST);
    assert!(
        unobserved
            .text()
            .await
            .unwrap()
            .contains("delivery_observation_unavailable")
    );
    for (sequence, session, continuity_only, reason) in [
        (1, None, false, "delivery_observation_unavailable"),
        (
            2,
            Some("different-session"),
            false,
            "delivery_destination_changed",
        ),
        (3, Some("session"), true, "delivery_observation_unavailable"),
    ] {
        publish(sequence, session, continuity_only);
        let error = begin("session").await.unwrap();
        assert_eq!(error.status(), StatusCode::BAD_REQUEST);
        assert!(error.text().await.unwrap().contains(reason));
    }
    publish(4, Some("session"), false);
    let mut rejections = compact.then(ReceiptRejectionLog::capture);
    if let Some(log) = rejections.as_mut() {
        let missing_hook = send(
            reference,
            "before",
            ReceiptStage::Received.into(),
            ReceiptSource::Worker.into(),
        )
        .await
        .unwrap();
        assert_eq!(missing_hook.status(), StatusCode::BAD_REQUEST);
        assert!(
            missing_hook
                .text()
                .await
                .unwrap()
                .contains("delivery_receipt_evidence_invalid")
        );
        log.expect("short_reference", "hook_evidence_required", None);

        let unknown = "decafbad";
        let missing = hook_receipt(credential, unknown, "native-session", digest(unknown))
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
        assert!(
            missing
                .text()
                .await
                .unwrap()
                .contains("delivery_receipt_evidence_invalid")
        );
        log.expect("short_reference", "reference_not_registered", None);

        for id in [&delivery.0[..], reference] {
            let refused = hook_receipt(credential, id, "native-session", token_digest)
                .await
                .unwrap();
            assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
            assert!(
                refused
                    .text()
                    .await
                    .unwrap()
                    .contains("delivery_receipt_evidence_invalid")
            );
            log.expect(
                "input_admission",
                "admission_evidence_mismatch",
                Some(&delivery.0),
            );
        }
        let refused = received("before").await.unwrap();
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
        assert!(
            refused
                .text()
                .await
                .unwrap()
                .contains("delivery_receipt_evidence_invalid")
        );
        log.expect(
            "input_admission",
            "admission_evidence_mismatch",
            Some(&delivery.0),
        );
    }
    use azami_protocol::azami::v1::worker_retirement::Action;
    let retirement = |action| {
        transport
            .connections
            .update_retirement(&node, "before", "switch", action)
            .unwrap();
    };
    retirement(Action::Pause);
    assert!(matches!(
        transport.connections.reserve_task_offer(
            &SeatBinding {
                window_id: None,
                node_id: node.clone(),
                pane_id: "pane".into(),
                session_id: "session".into(),
            },
            None,
        ),
        Err(DeliveryDeferralReason::WorkerMaintenance),
    ));
    let paused = begin("session").await.unwrap();
    assert_eq!(paused.status(), StatusCode::BAD_REQUEST);
    assert!(
        paused
            .text()
            .await
            .unwrap()
            .contains("delivery_worker_maintenance")
    );
    publish(5, Some("different-session"), false);
    let changed_during_pause = begin("session").await.unwrap();
    assert_eq!(changed_during_pause.status(), StatusCode::BAD_REQUEST);
    assert!(
        changed_during_pause
            .text()
            .await
            .unwrap()
            .contains("delivery_destination_changed")
    );
    publish(6, Some("session"), false);
    retirement(Action::Release);

    let admitted = begin("session").await.unwrap();
    assert_eq!(admitted.status(), StatusCode::OK);
    let admitted = azami_protocol::azami::v1::BeginDeliveryInputResponseOwnedView::decode(
        admitted.bytes().await.unwrap(),
    )
    .unwrap();
    assert!(!admitted.view().admission_event_id.is_empty());
    assert_eq!(
        admitted.view().validity_ms,
        u64::try_from(transport.delivery_input_timing.millis().0).unwrap(),
    );
    assert_eq!(
        begin("session").await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    if matches!(case, DeliveryWorkerRpcCase::NoInput) {
        use azami_protocol::azami::v1::{
            DeliveryDeferralReason as WireReason, ReportDeliveryDeferralResponseOwnedView,
        };

        let defer = |event_id: &str, reason: WireReason| {
            http.post(format!(
                    "{origin}/azami.v1.WorkerService/ReportDeliveryDeferral"
                ))
                .bearer_auth(credential)
                .header("content-type", "application/proto")
                .header("connect-protocol-version", "1")
                .body(
                    connectrpc::codec::encode_proto(&ReportDeliveryDeferralRequest {
                        command_id: "deferral".into(),
                        delivery_id: delivery.0.clone(),
                        connection_generation: "before".into(),
                        reason: reason.into(),
                        admission_event_id: event_id.to_owned(),
                        non_submission: azami_protocol::azami::v1::DeliveryNonSubmission {
                            route: azami_protocol::azami::v1::DeliveryNativeRoute::SessionQueue.into(),
                            reason: azami_protocol::azami::v1::DeliveryNonSubmissionReason::RejectedBeforeInput.into(),
                            ..Default::default()
                        }.into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
        };
        let reason = WireReason::NoEligibleNativeRoute;
        let admission_id = admitted.view().admission_event_id;
        let wrong = defer(&bind_event_id, reason).await.unwrap();
        assert_eq!(wrong.status(), StatusCode::BAD_REQUEST);
        assert!(
            wrong
                .text()
                .await
                .unwrap()
                .contains("delivery_invalid_transition")
        );
        {
            use azami_protocol::azami::v1::{
                DeliveryNativeRoute as Route, DeliveryNonSubmissionReason as Reason,
            };
            // Only an expired, admitted socket notice can name its admitting generation.
            for (event_id, route, reason) in [
                (admission_id, Route::SessionQueue, Reason::DeadlineExpired),
                (
                    admission_id,
                    Route::SessionSocket,
                    Reason::RejectedBeforeInput,
                ),
                ("", Route::SessionSocket, Reason::DeadlineExpired),
                (admission_id, Route::SessionQueue, Reason::NoticeExpired),
                ("", Route::SessionSocket, Reason::NoticeExpired),
            ] {
                let refused = http
                    .post(format!(
                        "{origin}/azami.v1.WorkerService/ReportDeliveryDeferral"
                    ))
                    .bearer_auth(credential)
                    .header("content-type", "application/proto")
                    .header("connect-protocol-version", "1")
                    .body(
                        connectrpc::codec::encode_proto(&ReportDeliveryDeferralRequest {
                            command_id: "deferral".into(),
                            delivery_id: delivery.0.clone(),
                            connection_generation: "before".into(),
                            reason: WireReason::NoEligibleNativeRoute.into(),
                            admission_event_id: event_id.to_owned(),
                            admission_generation: "before".into(),
                            non_submission: azami_protocol::azami::v1::DeliveryNonSubmission {
                                route: route.into(),
                                reason: reason.into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap();
                assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
                assert!(
                    refused
                        .text()
                        .await
                        .unwrap()
                        .contains("Invalid Delivery command")
                );
            }
        }
        let wrong_reason = defer(admission_id, WireReason::BindingChanged)
            .await
            .unwrap();
        assert_eq!(wrong_reason.status(), StatusCode::BAD_REQUEST);
        assert!(
            wrong_reason
                .text()
                .await
                .unwrap()
                .contains("Invalid Delivery command")
        );

        let first = defer(admission_id, reason)
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let first =
            ReportDeliveryDeferralResponseOwnedView::decode(first.bytes().await.unwrap()).unwrap();
        let retry = defer(admission_id, reason)
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let retry =
            ReportDeliveryDeferralResponseOwnedView::decode(retry.bytes().await.unwrap()).unwrap();
        assert_eq!(first.view().event_id, retry.view().event_id);
        let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert!(!projection.delivery_is_pending(&delivery));
        assert!(projection.delivery_receipts(&delivery).is_empty());
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    if let Some(log) = rejections.as_mut() {
        let outsider = "fixture-unrelated-worker";
        azami_storage::test_fixtures::seed_enrolled_worker(
            &storage,
            "outsider",
            &origin,
            &digest(outsider),
        )
        .await
        .unwrap();
        transport
            .connections
            .connect("outsider", "before", WorkerResources::default(), Vec::new());
        for id in [&delivery.0[..], reference] {
            for (bearer, session, digest) in [
                (outsider, "native-session", token_digest),
                (credential, "different-native-session", token_digest),
                (credential, "native-session", [5; 32]),
            ] {
                let refused = hook_receipt(bearer, id, session, digest).await.unwrap();
                assert!(!refused.status().is_success());
                if bearer == credential {
                    assert!(
                        refused
                            .text()
                            .await
                            .unwrap()
                            .contains("delivery_receipt_evidence_invalid")
                    );
                    if id == reference && digest != token_digest {
                        log.expect("short_reference", "reference_digest_mismatch", None);
                    } else {
                        log.expect(
                            "ledger_binding",
                            "invalid_receipt_evidence",
                            Some(&delivery.0),
                        );
                    }
                }
            }
        }
        let recorded = hook_receipt(credential, reference, "native-session", token_digest)
            .await
            .unwrap();
        assert_eq!(recorded.status(), StatusCode::OK, "{recorded:?}");
        log.expect_no_rejection();
        let receipt_history = storage.read_run_events(&run).await.unwrap();
        let mut expiry = super::InputExpirySweep::default();
        let now = Instant::now();
        expiry.sweep(&transport, now).await;
        expiry
            .sweep(&transport, now + Duration::from_secs(60))
            .await;
        let replay = hook_receipt(credential, &delivery.0, "native-session", token_digest)
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK, "{replay:?}");
        assert_eq!(
            recorded.bytes().await.unwrap(),
            replay.bytes().await.unwrap()
        );
        assert_eq!(
            transport
                .lifecycle
                .load_run(&run)
                .await
                .unwrap()
                .unwrap()
                .delivery_receipts(&delivery)
                .len(),
            1
        );
        assert_eq!(
            storage.read_run_events(&run).await.unwrap(),
            receipt_history
        );
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    let first = if matches!(
        case,
        DeliveryWorkerRpcCase::Receipt {
            recorded_before_disconnect: true
        }
    ) {
        let response = received("before")
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let receipt =
            RecordDeliveryReceiptResponseOwnedView::decode(response.bytes().await.unwrap())
                .unwrap();
        Some(receipt.view().event_id.to_owned())
    } else {
        None
    };

    transport
        .connections
        .connect(&node, "after", WorkerResources::default(), Vec::new());
    let expired_receipt = received("before").await.unwrap();
    let expired_bind = http
        .post(format!(
            "{origin}/azami.v1.WorkerService/BindDeliverySession"
        ))
        .bearer_auth(credential)
        .header("content-type", "application/proto")
        .header("connect-protocol-version", "1")
        .body(
            connectrpc::codec::encode_proto(&BindDeliverySessionRequest {
                delivery_id: delivery.0.clone(),
                connection_generation: "before".into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    for rejected in [expired_receipt, expired_bind] {
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
        assert!(
            rejected
                .text()
                .await
                .unwrap()
                .contains("worker_delivery_connection_expired")
        );
    }
    assert_eq!(
        send(
            &delivery.0,
            "after",
            ReceiptStage::TurnStarted.into(),
            ReceiptSource::AgentHook.into()
        )
        .await
        .unwrap()
        .status(),
        StatusCode::BAD_REQUEST,
    );
    let expired = begin("session").await.unwrap();
    assert_eq!(expired.status(), StatusCode::BAD_REQUEST);
    assert!(
        expired
            .text()
            .await
            .unwrap()
            .contains("worker_delivery_connection_expired")
    );
    if first.is_none() {
        let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert!(projection.delivery_receipts(&delivery).is_empty());
    }
    let received_on_replacement = async || {
        let response = received("after").await.unwrap().error_for_status().unwrap();
        let receipt =
            RecordDeliveryReceiptResponseOwnedView::decode(response.bytes().await.unwrap())
                .unwrap();
        receipt.view().event_id.to_owned()
    };
    let recorded = received_on_replacement().await;
    if let Some(first) = first {
        assert_eq!(first, recorded);
    }
    assert_eq!(received_on_replacement().await, recorded);
    let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
    let [stored] = projection.delivery_receipts(&delivery) else {
        panic!("only one receipt should remain in the ledger");
    };
    assert_eq!(stored.event_id, recorded);
    assert_eq!(
        stored.stage,
        azami_formation::DeliveryReceiptStage::Received
    );
    assert_eq!(
        stored.source,
        azami_formation::DeliveryReceiptSource::Worker
    );
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn legacy_pairing_routes_are_unavailable() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let storage = Arc::new(
        Storage::open_ledger(sqlite_fixture.url(), azami_storage::MigrationMode::Explicit)
            .await
            .unwrap(),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let credential = "fixture-registered-worker";
    azami_storage::test_fixtures::seed_enrolled_worker(
        &storage,
        "node",
        &origin,
        &digest(credential),
    )
    .await
    .unwrap();
    let token = "retired-static-client";
    let transport = Arc::new(WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(10),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    let server = tokio::spawn(async move {
        axum::serve(listener, transport.router(false))
            .await
            .unwrap();
    });
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    for path in ["/worker/pairing", "/azami.v1.EnrollmentService/Enroll"] {
        let response = http
            .post(format!("{origin}{path}"))
            .bearer_auth(token)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(vec![0x08, 0x02])
            .send()
            .await
            .unwrap();
        assert!(
            !response
                .headers()
                .contains_key("azami-enrollment-credential")
        );
        assert!(matches!(
            response.status(),
            StatusCode::NOT_FOUND | StatusCode::UNAUTHORIZED
        ));
    }
    assert_eq!(
        storage
            .authenticate_worker(&origin, &digest(credential))
            .await
            .unwrap()
            .as_deref(),
        Some("node"),
    );
    server.abort();
}

#[tokio::test]
async fn handshake_held_before_drain_cannot_replace_an_admitted_reads_observation() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    use azami_protocol::azami::v1::{ObservationSnapshot, WorkerHandshake};
    use tokio::sync::{Notify, RwLock};

    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let credential = "fixture-reconnect-worker";
    azami_storage::test_fixtures::seed_enrolled_worker(
        &storage,
        "node",
        &origin,
        &digest(credential),
    )
    .await
    .unwrap();
    let (phase, view) = watch::channel(ServerPhase::Ready);
    let active = Arc::new(RwLock::new(()));
    let transport = Arc::new(
        WorkerTransport::new(
            storage,
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
        )
        .with_server_phase(view.clone()),
    );
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    transport.connections.connect(
        "node",
        "old",
        WorkerResources::default(),
        vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
    );
    transport
        .connections
        .report_observations(
            "node",
            ReportObservationsRequest {
                connection_generation: "old".into(),
                sequence: 1,
                report: Some(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: binding.pane_id.clone(),
                            session: ObservedSession {
                                session_id: binding.session_id.clone(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }
                    .into(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
    let read_entered = Arc::new(Notify::new());
    let release_read = Arc::new(Notify::new());
    let router = Arc::clone(&transport)
        .router(false)
        .route(
            "/held-read",
            axum::routing::get({
                let transport = Arc::clone(&transport);
                let read_entered = Arc::clone(&read_entered);
                let release_read = Arc::clone(&release_read);
                let binding = binding.clone();
                move || async move {
                    let original = discovery_revision(&transport.connections, &binding).unwrap();
                    read_entered.notify_one();
                    release_read.notified().await;
                    assert_eq!(
                        discovery_revision(&transport.connections, &binding),
                        Some(original)
                    );
                    StatusCode::OK
                }
            }),
        )
        .layer(middleware::from_fn_with_state(
            crate::ApiAdmission {
                reader,
                phase: view,
                active: Arc::clone(&active),
            },
            crate::admit_api,
        ));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let read = tokio::spawn(http.get(format!("{origin}/held-read")).send());
    tokio::time::timeout(Duration::from_secs(1), read_entered.notified())
        .await
        .unwrap();
    let observation_lock = transport.connections.create_observations.read().await;
    let handshake = tokio::spawn(
        http.post(format!("{origin}/azami.v1.HandshakeService/Handshake"))
            .bearer_auth(credential)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(
                connectrpc::codec::encode_proto(&HandshakeRequest {
                    peer: PeerCompatibility {
                        version: 1,
                        minimum_supported_version: 1,
                        capabilities: vec![WORKER_CONNECTION_CAPABILITY.into()],
                        ..Default::default()
                    }
                    .into(),
                    worker: WorkerHandshake {
                        heartbeat_interval_ms: 500,
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send(),
    );
    tokio::time::timeout(Duration::from_secs(1), async {
        while transport.admission.try_lock().is_ok() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the reconnect entered before the gate closed");
    let quiesced = crate::quiesce_api(
        &phase,
        &active,
        Instant::now() + crate::REQUEST_DRAIN,
        std::future::pending(),
        std::future::pending(),
    );
    drop(observation_lock);
    let rejected = handshake.await.unwrap().unwrap();
    assert_eq!(rejected.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        rejected
            .text()
            .await
            .unwrap()
            .contains(azami_protocol::LEDGER_READER_UNAVAILABLE)
    );
    let Err(subscribe) = transport.subscribe_node_deliveries(
        "node",
        "old",
        (&origin, digest(credential)),
        Duration::ZERO,
    ) else {
        panic!("subscription installed after admission closed");
    };
    assert_eq!(subscribe.code, connectrpc::ErrorCode::Unavailable);
    assert_eq!(
        subscribe.message.as_deref(),
        Some(azami_protocol::LEDGER_READER_UNAVAILABLE)
    );
    release_read.notify_one();
    assert_eq!(read.await.unwrap().unwrap().status(), StatusCode::OK);
    assert!(quiesced.await.is_none());
    server.abort();
}

#[tokio::test]
async fn member_discovery_during_replacement_waits_only_for_a_verified_seat() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    use azami_application::{InitialSeating, SeatingCommand};
    use azami_formation::{FormationDefinition, RunStart, SeatingActor, SeatingChange};
    use azami_protocol::azami::v1::ObservationSnapshot;

    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let worker_token = "member-discovery-replacement-fixture";
    azami_storage::test_fixtures::seed_enrolled_worker(
        &storage,
        "node",
        &origin,
        &digest(worker_token),
    )
    .await
    .unwrap();
    let transport = Arc::new(WorkerTransport::new(
        storage,
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let run = RunId("run:fixture".into());
    transport
        .lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: "fixture-start",
                occurred_at: 1,
                actor: &SeatingActor::Operator { operator_id: "operator".into() },
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
                    )
                    .unwrap(),
                    definition_digest: "fixture-digest".into(),
                    azami_version: "0.0.3-dev".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add {
                    role: RoleId("lead".into()),
                    member: MemberId("leader".into()),
                    binding: binding.clone(),
                }],
            },
            |_| true,
        )
        .await
        .unwrap();
    let router = Arc::clone(&transport).router(false);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let discover = async |session: &str, credential: &str| {
        http.post(format!(
            "{origin}/azami.v1.WorkerService/DiscoverMemberSeats"
        ))
        .bearer_auth(credential)
        .header("content-type", "application/proto")
        .header("connect-protocol-version", "1")
        .body(
            connectrpc::codec::encode_proto(&DiscoverMemberSeatsRequest {
                pane_id: binding.pane_id.clone(),
                session_id: session.into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
    };
    let assert_preparing = async || {
        let response = discover("session", worker_token).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            response
                .text()
                .await
                .unwrap()
                .contains(MEMBER_OBSERVATION_UNAVAILABLE)
        );
    };
    assert_preparing().await;
    assert_eq!(
        discover("wrong-session", worker_token).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        discover("session", "wrong-credential").await.status(),
        StatusCode::UNAUTHORIZED
    );

    transport.connections.connect(
        "node",
        "replacement",
        WorkerResources::default(),
        vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
    );
    assert_preparing().await;
    let observe = |sequence, session: &str| {
        transport
            .connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "replacement".into(),
                    sequence,
                    report: Some(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: binding.pane_id.clone(),
                                session: ObservedSession {
                                    session_id: session.into(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        }
                        .into(),
                    ),
                    ..Default::default()
                },
            )
            .unwrap()
    };
    observe(1, "changed-session");
    assert_eq!(
        discover("session", worker_token).await.status(),
        StatusCode::FORBIDDEN
    );
    observe(2, "session");
    let response = discover("session", worker_token).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response: DiscoverMemberSeatsResponse =
        connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
    assert_eq!(response.connection_generation, "replacement");
    assert_eq!(response.seats.len(), 1);
    assert_eq!(response.seats[0].run_id, run.0);
    server.abort();
}

#[tokio::test]
async fn member_discovery_rejects_observation_changes_during_storage_read() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let origin = "https://discovery.example.test";
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, "node", origin, &[52; 32])
        .await
        .unwrap();
    let lifecycle = RunLifecycle::new(storage);
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    for change in ["generation", "session", "stale", "wrong-node"] {
        let connections = WorkerConnections::new(Duration::from_secs(30));
        let connect = |generation: &str| {
            connections.connect(
                "node",
                generation,
                WorkerResources::default(),
                vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
            )
        };
        connect("generation");
        let observe = |generation: &str, sequence, session: &str| {
            connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: generation.into(),
                        sequence,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            azami_protocol::azami::v1::ObservationSnapshot {
                                panes: vec![ObservedPane {
                                    pane_id: "pane".into(),
                                    session: ObservedSession {
                                        session_id: session.into(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                }],
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    },
                )
                .unwrap()
        };
        observe("generation", 1, "session");
        let expected = discovery_revision(&connections, &binding).unwrap();
        let result = lifecycle
            .discover_member_seats(&binding, origin, &[52; 32], || {
                let mut current = binding.clone();
                match change {
                    "generation" => {
                        connect("replacement");
                        observe("replacement", 1, "session");
                    }
                    "session" => {
                        observe("generation", 2, "replacement");
                    }
                    "stale" => {
                        connections
                            .report_observations(
                                "node",
                                ReportObservationsRequest {
                                    connection_generation: "generation".into(),
                                    sequence: 2,
                                    report: Some(
                                        report_observations_request::Report::ContinuityLost(
                                            Box::new(azami_protocol::azami::v1::ObservationContinuityLost {
                                                reason: ObservationContinuityReason::Gap.into(),
                                                ..Default::default()
                                            }),
                                        ),
                                    ),
                                    ..Default::default()
                                },
                            )
                            .unwrap();
                    }
                    _ => current.node_id = "other".into(),
                }
                if discovery_revision(&connections, &current).as_ref() == Some(&expected) {
                    Ok(())
                } else {
                    Err(LedgerError::SeatBindingChanged)
                }
            })
            .await;
        assert!(
            matches!(result, Err(LedgerError::SeatBindingChanged)),
            "{change}"
        );
    }
}

#[tokio::test]
async fn deferred_capacity_burst_recovers_once_on_the_same_connection() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    deferred_capacity_burst(sqlite_fixture.url(), false, 7, RecoveryCompletion::Normal).await;
}

#[tokio::test]
async fn deferred_successor_without_outcome_does_not_block_the_same_connection() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    deferred_capacity_burst(sqlite_fixture.url(), true, 7, RecoveryCompletion::Normal).await;
}

#[tokio::test]
async fn deferred_candidates_after_a_completed_page_are_not_stranded() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    deferred_capacity_burst(sqlite_fixture.url(), false, 39, RecoveryCompletion::Normal).await;
}

#[tokio::test]
async fn deferred_ready_commit_survives_check_expiry_on_the_same_connection() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    deferred_capacity_burst(
        sqlite_fixture.url(),
        false,
        7,
        RecoveryCompletion::ExpireCheck,
    )
    .await;
}

#[tokio::test]
async fn sqlite_recovery_cancellation_waits_for_the_node_gate() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    deferred_capacity_burst(
        sqlite_fixture.url(),
        false,
        7,
        RecoveryCompletion::Disconnect,
    )
    .await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_recovery_cancellation_waits_for_the_node_gate() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    deferred_capacity_burst(&url, false, 7, RecoveryCompletion::Disconnect).await;
}

#[tokio::test]
async fn reconnect_reoffers_the_capacity_head_before_checking_the_next_task() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    deferred_capacity_burst(fixture.url(), false, 2, RecoveryCompletion::Reconnect).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecoveryCompletion {
    Normal,
    ExpireCheck,
    Disconnect,
    Reconnect,
}

async fn deferred_capacity_burst(
    database_url: &str,
    leave_first_unresolved: bool,
    task_count: usize,
    completion: RecoveryCompletion,
) {
    use azami_application::{InitialSeating, RunCommand, SeatingCommand};
    use azami_formation::{
        DeliveryRecoveryOutcome, FormationDefinition, RoleId, RunStart, RunTransition, SeatBinding,
        SeatingActor, SeatingChange, Task, TaskId,
    };
    use azami_protocol::azami::v1::DeliveryAction;
    let storage = Arc::new(Storage::connect(database_url).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    let make_transport = || {
        WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
        )
    };
    let suffix = if completion == RecoveryCompletion::Disconnect {
        "-disconnect"
    } else {
        ""
    };
    let node = &format!("deferred-capacity-node{suffix}");
    let origin = "https://deferred-capacity.example";

    let credential = digest("deferred-capacity-fixture");
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, origin, &credential)
        .await
        .unwrap();

    let before = make_transport();
    let run = RunId(format!("deferred-capacity-run{suffix}"));
    let member = MemberId("coordinator-member".into());
    let role = RoleId("lead".into());
    let binding = SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let other_member = MemberId("other-member".into());
    let other_binding = SeatBinding {
        pane_id: "other-pane".into(),
        session_id: "other-session".into(),
        ..binding.clone()
    };
    let operator = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    before
        .lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: &format!("deferred-capacity-start{suffix}"),
                occurred_at: 1,
                actor: &operator,
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1
id = 'team'
coordinator = 'lead'
[[roles]]
id = 'lead'
[[roles]]
id = 'other'
",
                    )
                    .unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![
                    SeatingChange::Add {
                        role: role.clone(),
                        member: member.clone(),
                        binding: binding.clone(),
                    },
                    SeatingChange::Add {
                        role: RoleId("other".into()),
                        member: other_member.clone(),
                        binding: other_binding.clone(),
                    },
                ],
            },
            |_| true,
        )
        .await
        .unwrap();

    let generation = "same-generation";
    let connect = |generation: &str, capable: bool| {
        before.connections.connect(
            node,
            generation,
            WorkerResources::default(),
            [
                WORKER_OBSERVATIONS_CAPABILITY,
                WORKER_DELIVERY_REOFFER_CAPABILITY,
                WORKER_DELIVERY_OFFERS_CAPABILITY,
                WORKER_DELIVERY_INPUT_CAPABILITY,
                WORKER_DELIVERY_RECEIPTS_CAPABILITY,
                azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
            ]
            .into_iter()
            .filter(|cap| capable || *cap != azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY)
            .map(str::to_owned)
            .collect(),
        );
        before
            .connections
            .report_observations(
                node,
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        azami_protocol::azami::v1::ObservationSnapshot {
                            panes: vec![
                                ObservedPane {
                                    pane_id: "pane".into(),
                                    session: ObservedSession {
                                        session_id: "session".into(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                },
                                ObservedPane {
                                    pane_id: other_binding.pane_id.clone(),
                                    session: ObservedSession {
                                        session_id: other_binding.session_id.clone(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                },
                            ],
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    connect(generation, true);
    let subscription = before.connections.subscribe(node, generation).unwrap();
    for i in 0..task_count {
        let command = format!("burst{suffix}-{i}");
        before
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run: &run,
                    command_id: &command,
                    occurred_at: 2,
                },
                &RunPrincipal {
                    placement_event: None,
                    run: run.clone(),
                    member: member.clone(),
                    role: role.clone(),
                    binding: binding.clone(),
                },
                Task {
                    id: TaskId(format!("task:{i}{suffix}")),
                    member: member.clone(),
                    summary: format!("Task {i}"),
                    touching: vec![],
                    acceptance: vec!["Delivered once".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                |_, _| Ok((generation.into(), true)),
            )
            .await
            .unwrap();
    }
    // These offers were all already reserved when the Worker reported the
    // capacity deferrals. Later Tasks now wait behind a capacity deferral.
    for i in 0..task_count {
        let delivery = DeliveryId(format!("delivery:burst{suffix}-{i}"));
        if i >= task_count - 2 {
            before
                .lifecycle
                .defer_delivery_with_credential(
                    (node, None),
                    &DeliveryCommand {
                        delivery: &delivery,
                        command_id: &format!("defer{suffix}-{i}"),
                        occurred_at: 3,
                    },
                    generation,
                    if completion == RecoveryCompletion::Reconnect && i == 1 {
                        DeliveryDeferralReason::WorkerQueueFull
                    } else {
                        DeliveryDeferralReason::WorkerAtCapacity
                    },
                    (None, None, None),
                    || Ok(()),
                )
                .await
                .map(|(event, _)| event)
                .unwrap();
        } else {
            before
                .lifecycle
                .record_delivery_receipt_with_credential(
                    (node, None),
                    &DeliveryCommand {
                        delivery: &delivery,
                        command_id: &format!("received{suffix}-{i}"),
                        occurred_at: 3,
                    },
                    None,
                    DeliveryReceiptEvidence::PaneHandoff,
                    None,
                    || Ok(()),
                )
                .await
                .unwrap();
        }
    }
    let recovery_coordinator = RunPrincipal {
        placement_event: None,
        run: run.clone(),
        member: member.clone(),
        role: role.clone(),
        binding: binding.clone(),
    };
    let initial_status = before
        .lifecycle
        .read_status_with_entry(&recovery_coordinator, &run, None)
        .await
        .unwrap();
    assert_eq!(initial_status.deferred_deliveries, 2);
    assert_eq!(
        initial_status
            .delivery_recovery
            .iter()
            .filter(|item| item.state == "waiting")
            .count(),
        2
    );
    let mut cursor = 0;
    let mut candidates = Vec::new();
    loop {
        let (next, page) = storage
            .deferred_delivery_candidates(
                node,
                generation,
                None,
                cursor,
                &mut std::collections::HashSet::new(),
            )
            .await
            .unwrap();
        candidates.extend(page);
        if next == 0 {
            break;
        }
        cursor = next;
    }
    assert_eq!(candidates.len(), 2);
    let candidate = &candidates[0];
    if completion == RecoveryCompletion::Reconnect {
        let (successor, _) = storage
            .recover_deferred_delivery(
                candidate,
                DeliveryRecoveryOutcome::Ready,
                generation,
                (origin, &credential),
                None,
                |_| Ok(()),
            )
            .await
            .unwrap();
        let successor = successor.expect("the first fenced offer has committed");
        drop(subscription);
        let replacement = "replacement-capacity-generation";
        // Register the new generation and its observation before opening its stream.
        connect(replacement, true);
        let mut stream = before
            .subscribe_node_deliveries(
                node,
                replacement,
                (origin, credential),
                Duration::from_millis(100),
            )
            .unwrap();
        let first = tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(first.action.as_known(), Some(DeliveryAction::FencedHandOff));
        assert_eq!(first.assignment_id, "task:0");
        assert_eq!(first.delivery_id, successor.0);
        before
            .lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &DeliveryCommand {
                    delivery: &successor,
                    command_id: "reconnected-first-receipt",
                    occurred_at: 5,
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        before
            .connections
            .delivery_capacity_progress(node, replacement, &successor, false);
        let check = tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert_eq!(check.assignment_id, "task:1");
        before
            .connections
            .complete_recovery_check(
                &storage,
                node,
                (replacement, &check.recovery_check_id, &check.delivery_id),
                DeliveryRecoveryOutcome::Ready,
                (origin, &credential),
            )
            .await
            .unwrap();
        let second = tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            second.action.as_known(),
            Some(DeliveryAction::FencedHandOff)
        );
        assert_eq!(second.assignment_id, "task:1");
        assert_ne!(second.delivery_id, first.delivery_id);
        before
            .lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &DeliveryCommand {
                    delivery: &DeliveryId(second.delivery_id),
                    command_id: "reconnected-second-receipt",
                    occurred_at: 6,
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(150), stream.next())
                .await
                .is_err()
        );
        reader.retire().await.unwrap();
        return;
    }

    storage
        .recover_deferred_delivery(
            candidate,
            DeliveryRecoveryOutcome::Unavailable,
            generation,
            (origin, &credential),
            None,
            |_| Ok(()),
        )
        .await
        .unwrap();
    let count = storage.read_run_events(&run).await.unwrap().len();
    storage
        .recover_deferred_delivery(
            candidate,
            DeliveryRecoveryOutcome::Unavailable,
            generation,
            (origin, &credential),
            None,
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert_eq!(
        storage.read_run_events(&run).await.unwrap().len(),
        count,
        "identical checks must not append events"
    );
    let clock = Instant::now();
    *before.connections.recovery_clock.lock().unwrap() = Some(clock);
    let mut stream = before.connections.recover_deliveries(
        Arc::clone(&storage),
        Arc::clone(&before.lifecycle),
        node.into(),
        generation.into(),
        (origin.into(), credential),
        Duration::from_millis(100),
    );
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            assert!(
                tokio::time::timeout(Duration::from_millis(20), stream.next())
                    .await
                    .is_err()
            );
            if candidates.iter().all(|candidate| {
                before
                    .connections
                    .recovery_next_retry(&candidate.delivery.0)
                    .is_some()
            }) {
                break;
            }
        }
    })
    .await
    .unwrap();
    *before.connections.recovery_clock.lock().unwrap() = Some(clock + Duration::from_secs(61));
    let mut handed_off = std::collections::HashSet::new();
    for i in 0..2 {
        let check = tokio::time::timeout(Duration::from_secs(15), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            check.action.as_known(),
            Some(azami_protocol::azami::v1::DeliveryAction::CheckRecovery)
        );
        let complete = async || {
            // Match the RPC boundary: concurrent replies share the admission fence.
            let _admission = before.admission.lock().await;
            before
                .connections
                .complete_recovery_check(
                    &storage,
                    node,
                    (generation, &check.recovery_check_id, &check.delivery_id),
                    DeliveryRecoveryOutcome::Ready,
                    (origin, &credential),
                )
                .await
        };
        if completion == RecoveryCompletion::Disconnect {
            let gate = before.connections.authorization_gate(node);
            let guard = gate.lock().await;
            let mut observations = before
                .connections
                .recovery_observations(node, generation)
                .unwrap();
            let committed = Arc::new(tokio::sync::Notify::new());
            let resume = Arc::new(tokio::sync::Notify::new());
            *before.connections.recovery_commit_pause.lock().unwrap() =
                Some((Arc::clone(&committed), resume));
            let mut recovery = Box::pin(complete());
            tokio::time::timeout(Duration::from_secs(5), async {
                tokio::select! {
                    result = &mut recovery => panic!("recovery completed before cancellation: {result:?}"),
                    () = committed.notified() => {}
                }
            }).await.unwrap();
            drop(recovery);
            assert!(before.connections.renew(node, generation).is_err());
            assert!(
                observations.has_changed().is_ok(),
                "the gate retains the generation"
            );
            let events = storage.read_run_events(&run).await.unwrap();
            assert_eq!(
                events
                    .iter()
                    .filter(|event| matches!(
                        event.entry.event.transition,
                        RunTransition::RegisterDeliverySuccessor { .. }
                    ))
                    .count(),
                1
            );
            drop(guard);
            assert!(
                tokio::time::timeout(Duration::from_secs(5), observations.changed())
                    .await
                    .unwrap()
                    .is_err()
            );
            assert_eq!(storage.read_run_events(&run).await.unwrap(), events);
            reader.retire().await.unwrap();
            return;
        }
        if completion == RecoveryCompletion::ExpireCheck && i == 0 {
            let committed = Arc::new(tokio::sync::Notify::new());
            let resume = Arc::new(tokio::sync::Notify::new());
            *before.connections.recovery_commit_pause.lock().unwrap() =
                Some((Arc::clone(&committed), Arc::clone(&resume)));
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            let expire = async {
                tokio::time::timeout_at(deadline, committed.notified())
                    .await
                    .expect("timed out waiting for the durable recovery reservation");
                // Durable reservation, before the RPC publishes its result.
                assert!(
                    before
                        .lifecycle
                        .load_run(&run)
                        .await
                        .unwrap()
                        .unwrap()
                        .delivery_successor(&DeliveryId(check.delivery_id.clone()))
                        .is_some()
                );
                *before.connections.recovery_clock.lock().unwrap() =
                    Some(clock + Duration::from_secs(62));
                assert!(
                    tokio::time::timeout(Duration::from_millis(50), stream.next())
                        .await
                        .is_err()
                );
                resume.notify_one();
            };
            let (first, ()) = tokio::join!(complete(), expire);
            first.unwrap();
            complete().await.unwrap();
        } else {
            let (first, competing) = tokio::join!(complete(), complete());
            first.unwrap();
            competing.unwrap();
        }
        let offer = tokio::time::timeout(Duration::from_secs(15), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            offer.action.as_known(),
            Some(azami_protocol::azami::v1::DeliveryAction::FencedHandOff)
        );
        assert_eq!(offer.assignment_id, check.assignment_id);
        assert_eq!(offer.message, check.message);
        assert_ne!(offer.delivery_id, check.delivery_id);
        assert!(handed_off.insert(offer.delivery_id.clone()));
        if leave_first_unresolved && i == 0 {
            *before.connections.recovery_clock.lock().unwrap() =
                Some(clock + Duration::from_secs(63));
            continue;
        }
        let delivery = DeliveryId(offer.delivery_id.clone());
        let bind = before
            .lifecycle
            .bind_delivery_session_with_credential(
                (node, Some((origin, &credential))),
                &DeliveryCommand {
                    delivery: &delivery,
                    command_id: &format!("bind-{i}"),
                    occurred_at: 4,
                },
                DeliveryBindEvidence::native(
                    DeliveryHookEvidence {
                        session_id: "session".into(),
                        token_digest: [8; 32],
                    },
                    Some("native".into()),
                ),
                false,
                Some(generation),
                || Ok(()),
            )
            .await
            .unwrap();
        let binding = DeliveryInputBinding {
            generation,
            expected_session_id: "session",
            bind_event_id: &bind,
        };
        assert!(
            storage
                .append_delivery_input_with_credential(
                    &delivery,
                    node,
                    binding,
                    (5000, 20000),
                    Some((origin, &credential)),
                    |_| Ok(())
                )
                .await
                .unwrap()
                .is_some()
        );
        assert!(matches!(
            storage
                .append_delivery_input_with_credential(
                    &delivery,
                    node,
                    DeliveryInputBinding {
                        generation,
                        expected_session_id: "session",
                        bind_event_id: &bind
                    },
                    (5000, 20000),
                    Some((origin, &credential)),
                    |_| Ok(())
                )
                .await,
            Err(LedgerError::DeliveryTransition(
                azami_formation::TransitionError::DeliveryInputAlreadyAdmitted
            ))
        ));
        before
            .lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &DeliveryCommand {
                    delivery: &delivery,
                    command_id: &format!("recovered-receipt-{i}"),
                    occurred_at: 5,
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
    }
    let events = storage.read_run_events(&run).await.unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(
                e.entry.event.transition,
                RunTransition::RegisterDeliverySuccessor { .. }
            ))
            .count(),
        2
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e.entry.event.transition, RunTransition::IssueTask { .. }))
            .count(),
        task_count
    );
    let summaries = before
        .lifecycle
        .load_run(&run)
        .await
        .unwrap()
        .unwrap()
        .delivery_recovery_summaries();
    assert_eq!(summaries.len(), 2);
    let status = before
        .lifecycle
        .read_status_with_entry(&recovery_coordinator, &run, None)
        .await
        .unwrap();
    assert_eq!(
        status.deferred_deliveries, 2,
        "historical count remains unchanged"
    );
    assert_eq!(status.delivery_recovery, summaries);
    let mut after = None;
    let mut visible_roots = std::collections::HashSet::new();
    loop {
        let page = before
            .lifecycle
            .read_inbox_with_entry(
                &RunPrincipal {
                    placement_event: None,
                    run: run.clone(),
                    member: member.clone(),
                    role: role.clone(),
                    binding: binding.clone(),
                },
                &run,
                &member,
                after.as_deref(),
                false,
                None,
            )
            .await
            .unwrap();
        let next = page.next_cursor();
        for entry in page.entries {
            for summary in entry.delivery_recovery {
                visible_roots.insert(summary.root_delivery_id);
            }
        }
        let Some(next) = next else {
            break;
        };
        after = Some(next);
    }
    assert_eq!(
        visible_roots.len(),
        2,
        "paginated inbox retains both original intents"
    );
    assert_eq!(
        summaries.iter().filter(|s| s.state == "recovered").count(),
        if leave_first_unresolved { 1 } else { 2 }
    );
    *before.connections.recovery_clock.lock().unwrap() = Some(clock + Duration::from_secs(180));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), stream.next())
            .await
            .is_err()
    );
    assert_eq!(
        storage.read_run_events(&run).await.unwrap().len(),
        events.len(),
        "elapsed time creates neither proof nor another attempt"
    );
    if leave_first_unresolved {
        let candidates = storage
            .scan_delivery_recovery(
                node,
                "replacement-generation",
                0,
                &mut std::collections::HashSet::new(),
            )
            .await
            .unwrap()
            .reoffers;
        assert_eq!(candidates.len(), 1);
        let candidate = &candidates[0];
        assert!(handed_off.contains(&candidate.delivery.0));
        before
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run: &run,
                    command_id: "original-reoffer",
                    occurred_at: 6,
                },
                &RunPrincipal {
                    placement_event: None,
                    run: run.clone(),
                    member: member.clone(),
                    role: role.clone(),
                    binding: binding.clone(),
                },
                Task {
                    id: TaskId("task:original-reoffer".into()),
                    member: other_member,
                    summary: "Original offer".into(),
                    touching: vec![],
                    acceptance: vec!["delivered".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                |_, _| Ok((generation.into(), true)),
            )
            .await
            .unwrap();
        connect("old-worker", false);
        let _old_subscription = before.connections.subscribe(node, "old-worker").unwrap();
        let mut old_stream = before.connections.recover_deliveries(
            Arc::clone(&storage),
            Arc::clone(&before.lifecycle),
            node.into(),
            "old-worker".into(),
            (origin.into(), credential),
            Duration::from_millis(100),
        );
        let before_refusal = storage.read_run_events(&run).await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), old_stream.next())
                .await
                .is_err(),
            "no original or successor offer can reach a Worker without recovery capability"
        );
        assert_eq!(storage.read_run_events(&run).await.unwrap(), before_refusal);
        assert_eq!(
            before
                .lifecycle
                .load_run(&run)
                .await
                .unwrap()
                .unwrap()
                .fenced_delivery_generation(&candidate.delivery),
            Some(generation)
        );
        connect("replacement-generation", true);
        let _new_subscription = before
            .connections
            .subscribe(node, "replacement-generation")
            .unwrap();
        let mut new_stream = before.connections.recover_deliveries(
            Arc::clone(&storage),
            Arc::clone(&before.lifecycle),
            node.into(),
            "replacement-generation".into(),
            (origin.into(), credential),
            Duration::from_millis(100),
        );
        let successor = tokio::time::timeout(Duration::from_secs(15), new_stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(successor.delivery_id, candidate.delivery.0);
        assert_eq!(successor.assignment_id, format!("task:{}", task_count - 2));
        let projection = before.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert_eq!(
            projection.fenced_delivery_generation(&candidate.delivery),
            Some("replacement-generation")
        );
        assert_ne!(
            projection.delivery_root(&candidate.delivery),
            Some(&candidate.delivery)
        );
        *before.connections.recovery_clock.lock().unwrap() = Some(clock + Duration::from_secs(181));
        let original = tokio::time::timeout(Duration::from_secs(15), new_stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(original.delivery_id, "delivery:original-reoffer");
        assert_eq!(
            original.action.as_known(),
            Some(DeliveryAction::FencedHandOff)
        );
        assert_eq!(original.expected_session_id, other_binding.session_id);
        before
            .lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &DeliveryCommand {
                    delivery: &DeliveryId(original.delivery_id),
                    command_id: "original-reoffer-receipt",
                    occurred_at: 7,
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        let events = storage.read_run_events(&run).await.unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(
                    event.entry.event.transition,
                    RunTransition::RegisterDeliverySuccessor { .. }
                ))
                .count(),
            2
        );
    }
    reader.retire().await.unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_deferred_capacity_burst_recovers_once() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    deferred_capacity_burst(&url, false, 7, RecoveryCompletion::Normal).await;
    capacity::verify_postgres_capacity_order(&url).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_task_reoffers_require_recovery_capability() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    deferred_capacity_burst(&url, true, 7, RecoveryCompletion::Normal).await;
}

#[tokio::test]
async fn replacement_server_discovers_unreserved_cancellation_notice() {
    use azami_protocol::azami::v1::DeliveryAction;

    for action in [DeliveryAction::FencedHandOff, DeliveryAction::HandOff] {
        for details in [false, true] {
            let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
                .await
                .unwrap();
            cancellation_notice_worker(sqlite_fixture.url(), Some(action), details).await;
        }
    }
}

#[tokio::test]
async fn cancellation_notice_is_deferred_for_an_older_worker() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    cancellation_notice_worker(sqlite_fixture.url(), None, true).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_cancellation_notice_is_deferred_for_an_older_worker() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    cancellation_notice_worker(&url, None, true).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_cancellation_notice_preserves_optional_task_details() {
    use azami_protocol::azami::v1::DeliveryAction;

    for details in [false, true] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        cancellation_notice_worker(database.url(), Some(DeliveryAction::FencedHandOff), details)
            .await;
    }
}

async fn cancellation_notice_worker(
    database_url: &str,
    expected_action: Option<azami_protocol::azami::v1::DeliveryAction>,
    details: bool,
) {
    use azami_application::{InitialSeating, RunCommand, SeatingCommand};
    use azami_formation::{
        FormationDefinition, RoleId, RunStart, SeatBinding, SeatingActor, SeatingChange, Task,
        TaskId,
    };
    use futures_util::StreamExt as _;

    let storage = Arc::new(Storage::connect(database_url).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    let make_transport = || {
        WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
        )
    };
    let node = "h3-cancellation-node";
    let origin = "https://cancellation-fixture.example";
    let credential = digest("h3-cancellation-fixture");
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, origin, &credential)
        .await
        .unwrap();

    let before = make_transport();
    let run = RunId("h3-cancellation-run".into());
    let member = MemberId("coordinator-member".into());
    let role = RoleId("lead".into());
    let binding = SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let operator = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    before
        .lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: "h3-cancellation-start",
                occurred_at: 1,
                actor: &operator,
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1
id = 'team'
coordinator = 'lead'
[[roles]]
id = 'lead'
",
                    )
                    .unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add {
                    role: role.clone(),
                    member: member.clone(),
                    binding: binding.clone(),
                }],
            },
            |_| true,
        )
        .await
        .unwrap();

    let principal = RunPrincipal {
        placement_event: None,
        run: run.clone(),
        member: member.clone(),
        role: role.clone(),
        binding: binding.clone(),
    };
    let acceptance: Vec<String> = if details {
        vec!["Delivered once".into()]
    } else {
        vec![]
    };
    let reason = if details {
        "replacement authorized"
    } else {
        ""
    };
    before
        .lifecycle
        .create_task_with_fenced_delivery_ordered(
            &RunCommand {
                run: &run,
                command_id: "work",
                occurred_at: 2,
            },
            &principal,
            Task {
                id: TaskId("task:work".into()),
                member: member.clone(),
                summary: "work".into(),
                touching: vec![],
                acceptance: acceptance.clone(),
            },
            azami_storage::TaskOfferChecks::default(),
            |_, _| Ok(("old".into(), true)),
        )
        .await
        .unwrap();
    let cancel = RunCommand {
        run: &run,
        command_id: "cancel",
        occurred_at: 3,
    };
    let task = TaskId("task:work".into());
    before
        .lifecycle
        .cancel_task_with_entry(&cancel, &principal, task.clone(), reason.into(), None)
        .await
        .unwrap();
    let recorded = storage.read_run_events(&run).await.unwrap();
    before
        .lifecycle
        .cancel_task_with_entry(&cancel, &principal, task.clone(), reason.into(), None)
        .await
        .unwrap();
    assert_eq!(storage.read_run_events(&run).await.unwrap(), recorded);

    let projection = before.lifecycle.load_run(&run).await.unwrap().unwrap();
    let work = projection.task(&task).unwrap();
    assert!(work.is_canceled());
    assert_eq!(work.task().acceptance, acceptance);
    assert_eq!(work.cancellation_reason(), details.then_some(reason));
    let inbox = before
        .lifecycle
        .read_inbox_with_entry(&principal, &run, &member, None, false, None)
        .await
        .unwrap();
    assert!(inbox.entries.iter().any(|entry| {
        entry.task == task
            && entry
                .task_details
                .as_ref()
                .is_some_and(|(status, _)| *status == "canceled")
            && entry
                .task_cancellation
                .as_ref()
                .is_some_and(|cancellation| cancellation.reason == reason)
    }));
    drop(before);
    reader.retire().await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let after = make_transport();
    use azami_protocol::{
        WORKER_CANCELLATION_NOTICE_CAPABILITY, WORKER_DIRECT_DELIVERY_CAPABILITY,
        azami::v1::DeliveryAction,
    };
    let mut capabilities = vec![
        WORKER_OBSERVATIONS_CAPABILITY,
        WORKER_DELIVERY_REOFFER_CAPABILITY,
        WORKER_DELIVERY_OFFERS_CAPABILITY,
        WORKER_DELIVERY_INPUT_CAPABILITY,
        WORKER_DELIVERY_RECEIPTS_CAPABILITY,
    ];
    if expected_action.is_some() {
        capabilities.push(WORKER_CANCELLATION_NOTICE_CAPABILITY);
    }
    if expected_action == Some(DeliveryAction::HandOff) {
        capabilities.push(WORKER_DIRECT_DELIVERY_CAPABILITY);
    }
    after.connections.connect(
        node,
        "new-generation",
        WorkerResources::default(),
        capabilities.into_iter().map(str::to_owned).collect(),
    );
    // Keep the normal subscription open while observing the recovery
    // stream separately, so EOF proves that recovery is exhausted.
    let _subscription = after.connections.subscribe(node, "new-generation").unwrap();
    let clock = Instant::now();
    let admission_wait = Duration::from_millis(500);
    *after.connections.recovery_clock.lock().unwrap() = Some(clock);
    let mut recovery = after.connections.recover_deliveries(
        Arc::clone(&storage),
        Arc::clone(&after.lifecycle),
        node.to_owned(),
        "new-generation".to_owned(),
        (origin.to_owned(), credential),
        admission_wait,
    );
    after
        .connections
        .report_observations(
            node,
            ReportObservationsRequest {
                connection_generation: "new-generation".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    azami_protocol::azami::v1::ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: "pane".into(),
                            session: ObservedSession {
                                session_id: "session".into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();

    let Some(expected_action) = expected_action else {
        let before_refusal = storage.read_run_events(&run).await.unwrap();
        let committed = Arc::new(tokio::sync::Notify::new());
        let resume = Arc::new(tokio::sync::Notify::new());
        *after.connections.recovery_commit_pause.lock().unwrap() =
            Some((Arc::clone(&committed), Arc::clone(&resume)));
        let mut attempt = std::pin::pin!(recovery.next());
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        tokio::time::timeout_at(deadline, async {
            azami_storage::test_fixtures::with_fixture_writer_lock(&storage, async {
                assert!(futures_util::poll!(&mut attempt).is_pending());
                let early = after.lifecycle.load_run(&run).await.unwrap().unwrap();
                assert_eq!(early.cancellation_notice_summaries()[0].state, "pending");
            }).await.unwrap();
            tokio::select! {
                value = &mut attempt => panic!("unsupported cancellation emitted an offer: {value:?}"),
                () = committed.notified() => {}
            }
        }).await.expect("recovery must commit the cancellation deferral without emitting an offer");
        resume.notify_one();
        let (state, generation, events) = storage
            .with_run_history(&run, |projection, rows| {
                (
                    projection.cancellation_notice_summaries()[0].state.clone(),
                    projection
                        .fenced_delivery_generation(&DeliveryId("delivery:cancel:cancel".into()))
                        .map(str::to_owned),
                    rows.iter().cloned().collect::<Vec<_>>(),
                )
            })
            .await
            .unwrap()
            .unwrap();
        let added = events.strip_prefix(before_refusal.as_slice()).unwrap();
        let [deferred] = added else {
            panic!("only the reasoned cancellation deferral may be recorded");
        };
        assert!(matches!(
            deferred.entry.event.transition,
            azami_formation::RunTransition::DeferDelivery {
                reason: azami_formation::DeliveryDeferralReason::WorkerCancellationUnsupported,
                ..
            }
        ));
        assert_eq!(state, "worker_cancellation_unsupported");
        assert_eq!(generation, None);
        let inbox = after
            .lifecycle
            .read_inbox_with_entry(&principal, &run, &member, None, false, None)
            .await
            .unwrap();
        let entry = inbox.entries.last().unwrap();
        assert_eq!(entry.kind, azami_application::InboxKind::CancellationNotice);
        assert_eq!(
            entry.delivery_deferral.as_ref().unwrap().reason,
            azami_formation::DeliveryDeferralReason::WorkerCancellationUnsupported
        );
        let next = after
            .lifecycle
            .read_inbox_with_entry(
                &principal,
                &run,
                &member,
                Some(&inbox.cursor_after(entry.sequence)),
                false,
                None,
            )
            .await
            .unwrap();
        assert!(next.entries.is_empty());
        // Updating the Worker does not revive this definitively deferred notice.
        assert!(
            storage
                .cancellation_offer_candidates(
                    node,
                    "updated-worker",
                    0,
                    &mut std::collections::HashSet::new()
                )
                .await
                .unwrap()
                .1
                .is_empty()
        );
        return;
    };
    let offer = tokio::time::timeout(Duration::from_secs(2), recovery.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(offer.delivery_id, "delivery:cancel:cancel");
    assert_eq!(offer.pane_id, binding.pane_id);
    assert_eq!(offer.expected_session_id, binding.session_id);
    assert_eq!(offer.action.as_known(), Some(expected_action));
    assert_eq!(
        offer.purpose.as_known(),
        Some(azami_protocol::azami::v1::DeliveryPurpose::TaskCancellation)
    );
    assert_eq!(offer.message.as_option().unwrap().body, reason);
    let projection = after.lifecycle.load_run(&run).await.unwrap().unwrap();
    assert_eq!(
        projection.fenced_delivery_generation(&DeliveryId(offer.delivery_id)),
        Some("new-generation")
    );
    assert!(
        projection
            .cancellation_offer_target(
                &DeliveryId("delivery:cancel:cancel".into()),
                "new-generation"
            )
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn prepared_write_completes_before_waiting_revocation_on_sqlite() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("entry-locks.sqlite");
    let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", file.display()))
        .await
        .unwrap();
    prepared_write_and_revocation(storage).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_prepared_write_completes_before_waiting_revocation() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    prepared_write_and_revocation(Storage::connect(&url).await.unwrap()).await;
}

async fn prepared_write_and_revocation(storage: Storage) {
    use azami_application::{InitialSeating, RunCommand, SeatingCommand};
    use azami_formation::{
        FormationDefinition, Report, ReportId, ReportKind, RunStart, SeatBinding, SeatingActor,
        SeatingChange, Task, TaskId,
    };
    use azami_storage::{MemberEntryQuery, MemberWriteAdmission, MemberWriteOutcome};

    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin_address = format!("http://{}", listener.local_addr().unwrap());
    let origin = origin_address.as_str();
    let worker_token = "shared-entry-commit-fixture";
    let credential = digest(worker_token);
    azami_storage::test_fixtures::seed_enrolled_worker(
        &storage,
        "fixture-node",
        origin,
        &credential,
    )
    .await
    .unwrap();
    let transport = Arc::new(WorkerTransport::new(
        Arc::new(storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    let binding = SeatBinding {
        window_id: None,
        node_id: "fixture-node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let mut deliveries = connect_commit_recovery_fixture(&transport, &binding, "generation");
    let run = RunId("run:fixture".into());
    let role = RoleId("lead".into());
    let member = MemberId("fixture-member".into());
    transport.lifecycle.start_with_seating(
        &SeatingCommand {
            run: &run,
            command_id: "fixture-start",
            occurred_at: 1,
            actor: &SeatingActor::Operator { operator_id: "operator".into() },
        },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml("version = 1\nid = 'fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n").unwrap(),
                definition_digest: "fixture-digest".into(),
                azami_version: "0.0.3-dev".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            },
            operator_id: "operator".into(),
            communication_tag: None,
            source_run: None,
            seats: vec![SeatingChange::Add { role: role.clone(), member: member.clone(), binding: binding.clone() }],
        },
        |_| true,
    ).await.unwrap();
    let principal = RunPrincipal {
        placement_event: None,
        run: run.clone(),
        member: member.clone(),
        role,
        binding: binding.clone(),
    };
    let task = TaskId("task:fixture".into());
    transport
        .lifecycle
        .create_task(
            &RunCommand {
                run: &run,
                command_id: "fixture-task",
                occurred_at: 2,
            },
            &principal,
            Task {
                id: task.clone(),
                member: member.clone(),
                summary: "Fixture Task".into(),
                touching: vec![],
                acceptance: vec!["Report the marker".into()],
            },
        )
        .await
        .unwrap();

    let router = Arc::clone(&transport).router(false);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    verify_shared_commit_recovery(
        &transport,
        origin,
        worker_token,
        &binding,
        &run,
        &task,
        &mut deliveries,
    )
    .await;
    server.abort();
    let _subscription = connect_commit_recovery_fixture(&transport, &binding, "generation");
    let expected = discovery_revision(&transport.connections, &binding).unwrap();

    let authority = [119; 32];
    transport
        .storage
        .configure_enrollment_registry(Some(&authority), None, false)
        .await
        .unwrap();

    let (writer_entered, entered) = tokio::sync::oneshot::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    let writer = tokio::spawn({
        let transport = Arc::clone(&transport);
        let binding = binding.clone();
        let run = run.clone();
        let origin = origin_address.clone();
        async move {
            let writer_entered = Mutex::new(Some(writer_entered));
            let release_rx = Mutex::new(release_rx);
            let live = || {
                (discovery_revision(&transport.connections, &binding).as_ref() == Some(&expected))
                    .then_some(())
                    .ok_or(LedgerError::SeatBindingChanged)
            };
            let consume = |placements: &[azami_storage::MemberPlacement]| {
                assert_eq!(placements.len(), 1);
                writer_entered
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap()
                    .send(())
                    .unwrap();
                release_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(3))
                    .unwrap();
                live()
            };
            transport
                .lifecycle
                .report_with_entry(
                    &RunCommand {
                        run: &run,
                        command_id: "fixture-report",
                        occurred_at: 3,
                    },
                    &principal,
                    &task,
                    Report {
                        id: ReportId("report:fixture".into()),
                        kind: ReportKind::Result,
                        by: member,
                    },
                    "Fixture report",
                    MemberWriteAdmission {
                        query: MemberEntryQuery {
                            binding: &binding,
                            team_name: None,
                            authorize: None,
                            team: Some(&run),
                            allow_ended_coordinator: false,
                            infer_task: false,
                        },
                        credential: (origin.as_str(), &credential),
                        consume: &consume,
                        confirm_live: &live,
                        commit_gate: None,
                        record_outcome: &|outcome| {
                            assert_eq!(outcome, MemberWriteOutcome::Committed)
                        },
                    },
                )
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(3), entered)
        .await
        .unwrap()
        .unwrap();
    let revoker = tokio::spawn({
        let transport = Arc::clone(&transport);
        let origin = origin.to_owned();
        async move {
            transport
                .revoke_worker_locally(&origin, "fixture-node", &authority)
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(2), async {
        while transport.admission.try_lock().is_ok() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(
        !revoker.is_finished(),
        "revocation must wait for the writer fence"
    );
    release.send(()).unwrap();

    let (write_result, revoke_result) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(writer, revoker)
    })
    .await
    .unwrap();
    write_result.unwrap().unwrap();
    assert!(revoke_result.unwrap().unwrap().is_some());
    assert!(
        transport
            .storage
            .authenticate_worker(origin, &credential)
            .await
            .unwrap()
            .is_none()
    );
    assert!(transport.storage.read_run_events(&run).await.unwrap().iter().any(|event| {
        matches!(&event.entry.event.transition, azami_formation::RunTransition::RecordReport { report, .. }
            if report.id.0 == "report:fixture")
    }));
}

fn connect_commit_recovery_fixture(
    transport: &WorkerTransport,
    binding: &SeatBinding,
    generation: &str,
) -> ServiceStream<Delivery> {
    use azami_protocol::azami::v1::{ObservationSnapshot, ObservedSession};
    transport.connections.connect(
        &binding.node_id,
        generation,
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
            WORKER_DELIVERY_INPUT_CAPABILITY.into(),
            azami_protocol::WORKER_DELIVERY_REOFFER_CAPABILITY.into(),
            WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
            azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY.into(),
        ],
    );
    let deliveries = transport
        .connections
        .subscribe(&binding.node_id, generation)
        .unwrap();
    transport
        .connections
        .report_observations(
            &binding.node_id,
            ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence: 1,
                report: Some(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: binding.pane_id.clone(),
                            window_id: Some("commit-recovery-window".into()),
                            session: ObservedSession {
                                session_id: binding.session_id.clone(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }
                    .into(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
    deliveries
}

async fn verify_shared_commit_recovery(
    transport: &WorkerTransport,
    origin: &str,
    worker_token: &str,
    binding: &SeatBinding,
    run: &RunId,
    task: &azami_formation::TaskId,
    deliveries: &mut ServiceStream<Delivery>,
) {
    use azami_protocol::{
        FORMATION_PREPARATION_HEADER,
        azami::v1::{
            CreateAssignmentRequest, ExecuteFormationEntryRequest, PrepareFormationEntryRequest,
            ReportKind, SubmitReportRequest, execute_formation_entry_request::Command,
        },
        formation_entry::Intent,
    };

    let storage = &transport.storage;
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let post = |method: &str| {
        http.post(format!("{origin}/azami.v1.WorkerService/{method}"))
            .bearer_auth(worker_token)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    };
    let kind = ReportKind::Progress;
    let command_id = "fixture-commit-was-not-acknowledged";
    let report_body = "Retained even when the database acknowledgement is lost";
    let prepare = async |body: &str, explicit_task: bool| {
        let intent = Intent::TaskWrite {
            task: explicit_task.then_some(task.0.as_str()),
            kind,
            body: body.as_bytes(),
        };
        post("PrepareFormationEntry")
            .body(
                connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: run.0.clone(),
                    pane_id: binding.pane_id.clone(),
                    session_id: binding.session_id.clone(),
                    command_id: command_id.into(),
                    target_ids: explicit_task.then(|| task.0.clone()).into_iter().collect(),
                    payload_digest: intent.payload_digest().to_vec(),
                    reconcile_only: !explicit_task,
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };
    let execute = async |prepare: reqwest::Response| {
        assert_eq!(prepare.status(), StatusCode::OK);
        post("ExecuteFormationEntry")
            .header(
                FORMATION_PREPARATION_HEADER,
                prepare.headers()[FORMATION_PREPARATION_HEADER].clone(),
            )
            .body(
                connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                    command: Some(Command::from(SubmitReportRequest {
                        command_id: command_id.into(),
                        assignment_id: task.0.clone(),
                        body: report_body.into(),
                        kind: kind.into(),
                        ..Default::default()
                    })),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };

    let proof = prepare(report_body, true).await;
    let state = &transport.direct_dispatch;
    let (reached, reading) = tokio::sync::oneshot::channel();
    *state.before_waiting_direct_read.lock().unwrap() = Some(reached);
    // Drop the result at the database completion boundary after the real
    // SQLite or PostgreSQL commit. The HTTP handler still sends its reply.
    storage.lose_next_prepared_commit_acknowledgement();
    let lost = execute(proof).await;
    let diagnostic: serde_json::Value =
        serde_json::from_slice(&lost.bytes().await.unwrap()).unwrap();
    assert_eq!(diagnostic["code"], "failed_precondition", "{diagnostic}");
    assert_eq!(
        diagnostic["message"],
        LedgerError::CommitUnknown.code(),
        "{diagnostic}"
    );
    let (_, dispatch) = transport.connections.direct_gate(&binding.node_id).unwrap();
    let receive = async {
        reading.await.ok()?.send(()).ok()?;
        let _guard = dispatch.lock().await;
        futures_util::FutureExt::now_or_never(deliveries.next()).flatten()
    };
    let offered = tokio::time::timeout(Duration::from_secs(3), receive)
        .await.ok().flatten().and_then(Result::ok).unwrap_or_else(|| {
            let starts = state.node_dispatches.load(std::sync::atomic::Ordering::Relaxed);
            let read = state.direct_read_done.load(std::sync::atomic::Ordering::Relaxed);
            let offer = transport.connections.live_direct_stage(&binding.node_id, &format!("delivery:report:{command_id}"));
            panic!("Report not received: dispatches={starts}, DB read completed={read}, offer={offer:?}");
        });
    assert_eq!(offered.delivery_id, format!("delivery:report:{command_id}"));
    assert!(offered.message.body.ends_with(report_body));
    let committed = storage.read_run_events(run).await.unwrap();
    let report = committed
        .iter()
        .find(|row| row.entry.command_id.as_deref() == Some(command_id))
        .unwrap();
    assert_eq!(
        storage
            .read_report_bodies(run, &[report.sequence])
            .await
            .unwrap()
            .get(&report.sequence)
            .map(String::as_str),
        Some(report_body)
    );

    let mismatch = prepare("A different Report", false).await;
    let diagnostic: serde_json::Value =
        serde_json::from_slice(&mismatch.bytes().await.unwrap()).unwrap();
    assert_eq!(diagnostic["code"], "failed_precondition", "{diagnostic}");
    assert_eq!(
        diagnostic["message"],
        LedgerError::CommandConflict.code(),
        "{diagnostic}"
    );

    for explicit in [false, true] {
        assert_eq!(
            execute(prepare(report_body, explicit).await).await.status(),
            StatusCode::OK
        );
        assert_eq!(storage.read_run_events(run).await.unwrap(), committed);
    }

    let command_id = "fixture-task-commit-was-not-acknowledged";
    let recipient = "fixture-member";
    let summary = "A Task committed before the acknowledgement was lost";
    let acceptance = vec!["Offer the committed Task".into()];
    let intent = Intent::TaskCreate {
        recipient,
        summary,
        editable_paths: &[],
        acceptance: &acceptance,
    };
    let prepare_task = async || {
        post("PrepareFormationEntry")
            .body(
                connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: run.0.clone(),
                    pane_id: binding.pane_id.clone(),
                    session_id: binding.session_id.clone(),
                    command_id: command_id.into(),
                    target_ids: vec![recipient.into()],
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
    };
    let execute_task = async |proof: reqwest::Response| {
        post("ExecuteFormationEntry")
            .header(
                FORMATION_PREPARATION_HEADER,
                proof.headers()[FORMATION_PREPARATION_HEADER].clone(),
            )
            .body(
                connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                    command: Some(Command::from(CreateAssignmentRequest {
                        run_id: run.0.clone(),
                        command_id: command_id.into(),
                        member_id: recipient.into(),
                        summary: summary.into(),
                        acceptance_criteria: acceptance.clone(),
                        ..Default::default()
                    })),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };
    let proof = prepare_task().await;
    storage.lose_next_prepared_commit_acknowledgement();
    let lost = execute_task(proof).await;
    let diagnostic: serde_json::Value =
        serde_json::from_slice(&lost.bytes().await.unwrap()).unwrap();
    assert_eq!(diagnostic["message"], LedgerError::CommitUnknown.code());
    let offer = tokio::time::timeout(Duration::from_secs(2), deliveries.next())
        .await
        .expect("the committed Task must release its reserved offer")
        .unwrap()
        .unwrap();
    assert_eq!(offer.delivery_id, format!("delivery:{command_id}"));
    assert_eq!(offer.message.body, summary);

    let generation = "replacement-generation";
    let mut replacement = connect_commit_recovery_fixture(transport, binding, generation);
    let proof = prepare_task().await;
    storage.lose_next_prepared_commit_acknowledgement();
    let response = execute_task(proof).await.error_for_status().unwrap();
    use azami_protocol::azami::v1::{ExecuteFormationEntryResponse, TaskCreateDeliveryStatus};
    let reply: ExecuteFormationEntryResponse =
        connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
    assert!(matches!(reply.result, Some(
        azami_protocol::azami::v1::execute_formation_entry_response::Result::CreatedTask(task)
    ) if task.delivery_status.as_known() == Some(TaskCreateDeliveryStatus::ReofferUnconfirmed)));
    let reoffer = tokio::time::timeout(Duration::from_secs(2), replacement.next())
        .await
        .expect("the ambiguous reoffer must reach this exact subscription")
        .unwrap()
        .unwrap();
    assert_eq!(reoffer.delivery_id, offer.delivery_id);
    assert_eq!(reoffer.message.body, summary);
    assert!(
        tokio::time::timeout(Duration::from_millis(50), replacement.next())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn rejected_worker_display_name_write_leaves_heartbeat_and_delivery_available() {
    use azami_protocol::azami::v1::{WorkerHandshake, WorkerHeartbeatRequest};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("worker.sqlite");
    azami_storage::test_fixtures::create_concurrent_sqlite_fixture(&path)
        .await
        .unwrap();
    let storage = Arc::new(
        Storage::open_ledger(
            &format!("sqlite://{}", path.display()),
            azami_storage::MigrationMode::Explicit,
        )
        .await
        .unwrap(),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    for (node, _pairing, credential) in [
        ("first-node", [71; 32], "fixture-first-worker"),
        ("second-node", [72; 32], "fixture-second-worker"),
    ] {
        azami_storage::test_fixtures::seed_enrolled_worker(
            &storage,
            node,
            &origin,
            &digest(credential),
        )
        .await
        .unwrap();
    }
    let transport = Arc::new(WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    transport.connections.connect_generation(
        "second-node",
        "second-generation",
        Some((origin.clone(), digest("fixture-second-worker"))),
        WorkerResources::default(),
        Vec::new(),
    );
    let router = Arc::clone(&transport).router(false);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let post = |method: &str, credential: &str| {
        http.post(format!("{origin}/azami.v1.{method}"))
            .bearer_auth(credential)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    };
    let request = HandshakeRequest {
        peer: PeerCompatibility {
            version: 1,
            minimum_supported_version: 1,
            capabilities: vec![WORKER_CONNECTION_CAPABILITY.into()],
            ..Default::default()
        }
        .into(),
        worker: WorkerHandshake {
            heartbeat_interval_ms: 500,
            display_name: Some("build-box".into()),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let (published, handshake) =
        azami_storage::test_fixtures::with_rejected_fixture_display_name_write(&path, async {
            let mut handshake = tokio::spawn(
                post("HandshakeService/Handshake", "fixture-first-worker")
                    .body(connectrpc::codec::encode_proto(&request).unwrap())
                    .send(),
            );
            let generation = tokio::time::timeout(Duration::from_secs(2), async {
                loop {
                    if let Some(generation) = transport.connections.with_active_projection(
                        "first-node", |generation, _| generation.to_owned(),
                    ) {
                        break generation;
                    }
                    assert!(!handshake.is_finished(), "generation publication must precede optional storage");
                    tokio::task::yield_now().await;
                }
            }).await.unwrap();
            assert!(
                transport.admission.try_lock().is_ok(),
                "the published connection must not hold admission while writing its display name",
            );
            assert!(transport.connections.create_observations.try_read().is_ok());
            let heartbeat = post("WorkerService/WorkerHeartbeat", "fixture-second-worker")
                .body(connectrpc::codec::encode_proto(&WorkerHeartbeatRequest {
                    connection_generation: "second-generation".into(),
                    ..Default::default()
                }).unwrap()).send();
            tokio::select! {
                biased;
                response = &mut handshake => panic!("handshake returned while its write was blocked: {response:?}"),
                response = heartbeat => {
                    let response = response.unwrap();
                    let status = response.status();
                    assert!(status.is_success(), "{status}: {}", response.text().await.unwrap());
                },
            }
            (generation, handshake)
        }).await.unwrap();
    let response = handshake.await.unwrap().unwrap();
    assert!(response.status().is_success());
    assert!(
        storage
            .worker_display_names(&["first-node".into()])
            .await
            .unwrap()
            .is_empty()
    );
    let mut subscription = transport
        .subscribe_node_deliveries(
            "first-node",
            &published,
            (&origin, digest("fixture-first-worker")),
            Duration::ZERO,
        )
        .unwrap();
    let delivery = Delivery {
        delivery_id: "delivery:fixture".into(),
        ..Default::default()
    };
    assert!(
        transport
            .connections
            .send_test_delivery("first-node", &published, delivery.clone())
    );
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), subscription.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
        delivery,
    );
    server.abort();
}

async fn enroll_handshake_fixture_worker(
    storage: &Storage,
    origin: &str,
    key: &[u8; 32],
    authority: [u8; 32],
    bearer: &str,
) -> String {
    use azami_storage::code_enrollment::{
        Decision, Lookup, Proof, Registry, Reply, Request, Scope, Start, State,
    };

    let requester = digest(&format!("fixture-requester-{bearer}"));
    let candidates = || vec![(Scope::Worker, digest(bearer))];
    let request = |operation| {
        storage.code_enrollment(
            Registry {
                origin,
                source: "local",
                code_key: key,
            },
            operation,
        )
    };
    let Reply::Started(started) = request(Request::Start(Start {
        id: bearer,
        requester,
        candidates: candidates(),
        label: None,
        replacement: None,
        current_worker: None,
    }))
    .await
    .unwrap()
    .unwrap() else {
        panic!("expected a code enrollment attempt");
    };
    let Reply::Preview(preview) = request(Request::Preview {
        authority,
        code: started.code.as_deref().unwrap(),
    })
    .await
    .unwrap()
    .unwrap() else {
        panic!("expected a Worker approval preview");
    };
    assert!(matches!(request(Request::Decide {
        authority,
        handle: &preview.handle,
        decision: Decision::Approve,
    }).await.unwrap().unwrap(), Reply::Attempt(attempt) if attempt.state == State::Approved));
    let Reply::Completed { attempt, .. } = request(Request::Complete(
        Proof {
            lookup: Lookup::Attempt(&started.attempt.id),
            requester: Some(requester),
        },
        candidates(),
    ))
    .await
    .unwrap()
    .unwrap() else {
        panic!("expected a completed Worker enrollment");
    };
    assert_eq!(attempt.state, State::Active);
    attempt.effects.into_iter().next().unwrap().node_id.unwrap()
}

async fn subscribe_on_test_router(
    http: &reqwest::Client,
    origin: &str,
    bearer: &str,
    generation: Option<&str>,
) -> reqwest::Response {
    let request = SubscribeDeliveriesRequest {
        connection_generation: generation.map(str::to_owned),
        ..Default::default()
    };
    let bytes = connectrpc::codec::encode_proto(&request).unwrap();
    http.post(format!(
        "{origin}/azami.v1.WorkerService/SubscribeDeliveries"
    ))
    .bearer_auth(bearer)
    .header("content-type", "application/connect+proto")
    .header("connect-protocol-version", "1")
    .body(connectrpc::envelope::Envelope::data(bytes).encode())
    .send()
    .await
    .unwrap()
}

#[tokio::test]
async fn native_router_requires_all_capabilities_and_preserves_late_receipts() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    native_router_capability_contract(sqlite_fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_native_router_requires_all_capabilities_and_preserves_late_receipts() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    native_router_capability_contract(&url).await;
}

async fn native_router_capability_contract(url: &str) {
    use azami_application::{InitialSeating, RunCommand, SeatingCommand};
    use azami_formation::{
        FormationDefinition, RoleId, RunStart, RunTransition, SeatingActor, SeatingChange, Task,
        TaskId,
    };
    use azami_protocol::{
        WORKER_NATIVE_INPUT_CAPABILITIES,
        azami::v1::{
            BeginDeliveryInputResponse, DeliveryAction, DeliveryReceipt, HandshakeResponse,
            ObservationSnapshot, RecordDeliveryReceiptResponse, WorkerHandshake,
        },
    };
    use connectrpc::{
        codec::{decode_proto, encode_proto},
        envelope::Envelope,
    };

    let storage = Arc::new(
        Storage::open_ledger(url, azami_storage::MigrationMode::Explicit)
            .await
            .unwrap(),
    );
    let _reader = storage.register_ledger_reader().await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let bearer = "fixture-native-router-enrolled-worker";
    let authority = digest("fixture-handshake-bootstrap");
    let key = [42; 32];
    storage
        .configure_enrollment_registry(Some(&authority), Some(&key), false)
        .await
        .unwrap();
    let node = enroll_handshake_fixture_worker(&storage, &origin, &key, authority, bearer).await;
    let transport = Arc::new(WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    let router = Arc::clone(&transport).router(false);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(4))
        .build()
        .unwrap();
    let post = |rpc: &str| {
        http.post(format!("{origin}/azami.v1.{rpc}"))
            .bearer_auth(bearer)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    };

    let binding = SeatBinding {
        window_id: None,
        node_id: node.clone(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let run = RunId("run:native-router-fixture".into());
    let role = RoleId("coordinator".into());
    let member = MemberId("member".into());
    transport.lifecycle.start_with_seating(
        &SeatingCommand {
            run: &run, command_id: "start-native-router", occurred_at: 1,
            actor: &SeatingActor::Operator { operator_id: "fixture-operator".into() },
        },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'native-router'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n"
                ).unwrap(),
                definition_digest: "fixture-digest".into(), azami_version: "0.0.3".into(),
                policy_version: "1".into(), enrolled_create: None,
            },
            operator_id: "fixture-operator".into(), communication_tag: None, source_run: None,
            seats: vec![SeatingChange::Add {
                role: role.clone(), member: member.clone(), binding: binding.clone(),
            }],
        },
        |_| true,
    ).await.unwrap();
    let coordinator = RunPrincipal {
        placement_event: None,
        run: run.clone(),
        member: member.clone(),
        role,
        binding: binding.clone(),
    };
    let connect = async |capabilities: Vec<&str>| {
        let reply = post("HandshakeService/Handshake")
            .body(
                encode_proto(&HandshakeRequest {
                    peer: PeerCompatibility {
                        version: 1,
                        minimum_supported_version: 1,
                        capabilities: capabilities
                            .into_iter()
                            .chain([WORKER_CONNECTION_CAPABILITY, WORKER_OBSERVATIONS_CAPABILITY])
                            .map(str::to_owned)
                            .collect(),
                        ..Default::default()
                    }
                    .into(),
                    worker: WorkerHandshake {
                        heartbeat_interval_ms: 500,
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let reply: HandshakeResponse = decode_proto(&reply.bytes().await.unwrap()).unwrap();
        let worker = reply
            .worker
            .into_option()
            .expect("authenticated generation");
        assert_eq!(worker.node_id, node);
        let generation = worker.generation;
        let stream = subscribe_on_test_router(&http, &origin, bearer, Some(&generation)).await;
        assert_eq!(stream.status(), StatusCode::OK);
        for (method, request) in [
            (
                "WorkerHeartbeat",
                encode_proto(&WorkerHeartbeatRequest {
                    connection_generation: generation.clone(),
                    ..Default::default()
                })
                .unwrap(),
            ),
            (
                "ReportObservations",
                encode_proto(&ReportObservationsRequest {
                    connection_generation: generation.clone(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: binding.pane_id.clone(),
                                session: ObservedSession {
                                    session_id: binding.session_id.clone(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                })
                .unwrap(),
            ),
        ] {
            post(&format!("WorkerService/{method}"))
                .body(request)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        }
        (generation, stream)
    };
    let issue = async |command_id: &str, legacy_generation: Option<&str>| {
        let task = TaskId(format!("task:{command_id}"));
        let mut reservation = None;
        transport
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run: &run,
                    command_id,
                    occurred_at: 2,
                },
                &coordinator,
                Task {
                    id: task.clone(),
                    member: member.clone(),
                    summary: "Check the fixture".into(),
                    touching: Vec::new(),
                    acceptance: vec!["Return the Result".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                |destination, previous| {
                    if let Some(generation) = legacy_generation {
                        return Ok((generation.to_owned(), false));
                    }
                    let next = transport
                        .connections
                        .reserve_task_offer(destination, previous)?;
                    let result = (next.generation.clone(), true);
                    reservation = Some(next);
                    Ok(result)
                },
            )
            .await
            .unwrap();
        if let Some(reservation) = reservation {
            let offer = crate::run_commands::task_offer(
                &run,
                command_id,
                &task.0,
                &member.0,
                &binding,
                "Check the fixture".into(),
            );
            assert!(matches!(
                transport
                    .connections
                    .dispatch_task_offer(&transport.lifecycle, reservation, offer, |_| {})
                    .await,
                super::registry::TaskOfferDispatch::Queued
            ));
        }
        DeliveryId(format!("delivery:{command_id}"))
    };

    let (original_generation, mut native_stream) =
        connect(WORKER_NATIVE_INPUT_CAPABILITIES.to_vec()).await;
    let mut frames = Vec::new();
    for command in ["router-admitted", "router-pending"] {
        let delivery = issue(command, None).await;
        let offer = loop {
            let mut bytes = axum::body::Bytes::copy_from_slice(&frames);
            if let Some(frame) = Envelope::decode_bytes_with_limit(&mut bytes, 1024 * 1024).unwrap()
            {
                assert!(!frame.is_end_stream());
                frames = bytes.to_vec();
                break decode_proto::<Delivery>(&frame.data).unwrap();
            }
            frames.extend(
                native_stream
                    .chunk()
                    .await
                    .unwrap()
                    .expect("an input-capable offer"),
            );
        };
        assert_eq!(offer.delivery_id, delivery.0);
        assert_eq!(offer.action.as_known(), Some(DeliveryAction::FencedHandOff));
        let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert_eq!(
            projection.fenced_delivery_generation(&delivery),
            Some(original_generation.as_str())
        );
    }
    let admitted = DeliveryId("delivery:router-admitted".into());
    let pending = DeliveryId("delivery:router-pending".into());
    let token_digest = [7; 32];
    let bind_request = |delivery: &DeliveryId, generation: &str| BindDeliverySessionRequest {
        command_id: format!("bind:{}", delivery.0),
        delivery_id: delivery.0.clone(),
        session_id: binding.session_id.clone(),
        native_session_id: Some("native-session".into()),
        token_digest: token_digest.to_vec(),
        connection_generation: generation.into(),
        ..Default::default()
    };
    let bind = post("WorkerService/BindDeliverySession")
        .body(encode_proto(&bind_request(&admitted, &original_generation)).unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let bind: BindDeliverySessionResponse = decode_proto(&bind.bytes().await.unwrap()).unwrap();
    assert!(!bind.event_id.is_empty());
    let begin = |delivery: &DeliveryId, generation: &str, event: &str| {
        post("WorkerService/BeginDeliveryInput")
            .body(
                encode_proto(&BeginDeliveryInputRequest {
                    delivery_id: delivery.0.clone(),
                    expected_session_id: binding.session_id.clone(),
                    connection_generation: generation.into(),
                    bind_event_id: event.to_owned(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
    };
    let reply = begin(&admitted, &original_generation, &bind.event_id)
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let reply: BeginDeliveryInputResponse = decode_proto(&reply.bytes().await.unwrap()).unwrap();
    assert!(!reply.admission_event_id.is_empty());

    let legacy = issue("router-unfenced", Some(&original_generation)).await;
    let legacy_bind = post("WorkerService/BindDeliverySession")
        .body(encode_proto(&bind_request(&legacy, &original_generation)).unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let legacy_bind: BindDeliverySessionResponse =
        decode_proto(&legacy_bind.bytes().await.unwrap()).unwrap();
    let history = storage.read_run_events(&run).await.unwrap();
    let refusal = begin(&legacy, &original_generation, &legacy_bind.event_id)
        .await
        .unwrap();
    assert_eq!(refusal.status(), StatusCode::BAD_REQUEST);
    let error: serde_json::Value = serde_json::from_slice(&refusal.bytes().await.unwrap()).unwrap();
    assert_eq!(error["code"], "failed_precondition");
    assert_eq!(
        error["message"],
        LedgerError::DeliveryTransition(
            azami_formation::TransitionError::DeliveryOfferGenerationMismatch
        )
        .code()
    );
    assert_eq!(storage.read_run_events(&run).await.unwrap(), history);

    // The unadmitted offer would be eligible for a fenced reoffer to a
    // capable replacement. Capture the Ledger before any new handshake.
    let before_reconnect = history;
    let assert_pending = async |replacement: &str| {
        let current = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert_eq!(
            current.fenced_delivery_generation(&pending),
            Some(original_generation.as_str())
        );
        assert_eq!(
            current.delivery_reoffer_target_for(&pending, replacement),
            Some((&binding, original_generation.as_str())),
        );
    };
    let expect_refusal = async |reply: reqwest::Response, message: &str| {
        assert_eq!(reply.status(), StatusCode::BAD_REQUEST);
        let error: serde_json::Value =
            serde_json::from_slice(&reply.bytes().await.unwrap()).unwrap();
        assert_eq!(
            error["code"],
            connectrpc::ErrorCode::FailedPrecondition.as_str()
        );
        assert_eq!(error["message"], message);
    };
    drop(native_stream);

    for missing in WORKER_NATIVE_INPUT_CAPABILITIES {
        let capabilities = WORKER_NATIVE_INPUT_CAPABILITIES
            .into_iter()
            .filter(|given| *given != missing)
            .collect();
        let (generation, mut stream) = connect(capabilities).await;
        assert_ne!(generation, original_generation);
        assert_pending(&generation).await;
        assert!(
            matches!(
                transport.connections.reserve_task_offer(&binding, None),
                Err(DeliveryDeferralReason::WorkerIncompatible)
            ),
            "{missing}"
        );
        expect_refusal(
            begin(&pending, &generation, &bind.event_id).await.unwrap(),
            "Worker Delivery input capability required",
        )
        .await;
        if missing == WORKER_DELIVERY_RECEIPTS_CAPABILITY {
            let reply = post("WorkerService/BindDeliverySession")
                .body(encode_proto(&bind_request(&pending, &generation)).unwrap())
                .send()
                .await
                .unwrap();
            expect_refusal(reply, "worker_delivery_receipts_unsupported").await;
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(50), stream.chunk())
                .await
                .is_err(),
            "common Subscribe should remain open without an offer when missing {missing}"
        );
        assert_eq!(
            storage.read_run_events(&run).await.unwrap(),
            before_reconnect,
            "{missing}"
        );
    }

    let (receipt_generation, mut receipt_stream) =
        connect(vec![WORKER_DELIVERY_RECEIPTS_CAPABILITY]).await;
    assert_pending(&receipt_generation).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), receipt_stream.chunk())
            .await
            .is_err()
    );
    assert_eq!(
        storage.read_run_events(&run).await.unwrap(),
        before_reconnect
    );
    let late = || {
        post("WorkerService/RecordDeliveryReceipt")
            .body(
                encode_proto(&RecordDeliveryReceiptRequest {
                    command_id: "fixture-late-receipt".into(),
                    connection_generation: Some(receipt_generation.clone()),
                    require_input_admission: true,
                    receipt: DeliveryReceipt {
                        delivery_id: admitted.0.clone(),
                        stage: ReceiptStage::TurnStarted.into(),
                        source: ReceiptSource::AgentHook.into(),
                        ..Default::default()
                    }
                    .into(),
                    hook_evidence: azami_protocol::azami::v1::DeliveryHookEvidence {
                        session_id: "native-session".into(),
                        token_digest: token_digest.to_vec(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
    };
    let first: RecordDeliveryReceiptResponse = decode_proto(
        &late()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap(),
    )
    .unwrap();
    let replay: RecordDeliveryReceiptResponse = decode_proto(
        &late()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(first.event_id, replay.event_id);
    let after_late = storage.read_run_events(&run).await.unwrap();
    assert_eq!(
        &after_late[..before_reconnect.len()],
        before_reconnect.as_slice()
    );
    let [event] = &after_late[before_reconnect.len()..] else {
        panic!("expected exactly one late Receipt Event");
    };
    assert_eq!(
        event.entry.command_id.as_deref(),
        Some("fixture-late-receipt")
    );
    assert_eq!(event.entry.event_id, first.event_id);
    assert!(matches!(&event.entry.event.transition,
        RunTransition::RecordDeliveryReceipt { delivery, .. } if delivery == &admitted));
    assert_pending(&receipt_generation).await;

    issue("router-manual", None).await;
    let current = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
    assert!(current.task(&TaskId("task:router-manual".into())).is_some());
    let manual = storage.read_run_events(&run).await.unwrap();
    assert!(manual[after_late.len()..].iter().all(|event| !matches!(
        event.entry.event.transition,
        RunTransition::ReserveFencedDeliveryOffer { .. }
            | RunTransition::ReserveDeliveryOffer { .. }
    )));
    drop(receipt_stream);
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn sqlite_baseline_accepts_worker_modes_without_observations() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    baseline_accepts_worker_modes_without_observations(sqlite_fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_baseline_accepts_worker_modes_without_observations() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    baseline_accepts_worker_modes_without_observations(&url).await;
    delivery_worker_rpc(
        DeliveryWorkerRpcCase::Receipt {
            recorded_before_disconnect: false,
        },
        &url,
    )
    .await;
}

async fn baseline_accepts_worker_modes_without_observations(url: &str) {
    use azami_protocol::azami::v1::{HandshakeResponse, WorkerHandshake};
    use connectrpc::{
        codec::{decode_proto, encode_proto},
        envelope::Envelope,
    };

    let storage = Arc::new(
        Storage::open_ledger(url, azami_storage::MigrationMode::Explicit)
            .await
            .unwrap(),
    );
    let _reader = storage.register_ledger_reader().await.unwrap();
    let authority = digest("fixture-handshake-bootstrap");
    let key = [42; 32];
    storage
        .configure_enrollment_registry(Some(&authority), Some(&key), false)
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let transport = Arc::new(WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    let router = Arc::clone(&transport).router(false);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(4))
        .build()
        .unwrap();

    for (suffix, operating_system, optional) in [
        ("generation", "windows", None),
        (
            "no-observation",
            "linux",
            Some(WORKER_DELIVERY_RECEIPTS_CAPABILITY),
        ),
    ] {
        let uuid = uuid::Uuid::new_v4().simple().to_string();
        let bearer = format!("baseline-{suffix}-{uuid}");
        let node =
            enroll_handshake_fixture_worker(&storage, &origin, &key, authority, &bearer).await;
        let post = |method: &str| {
            http.post(format!("{origin}/azami.v1.{method}"))
                .bearer_auth(&bearer)
                .header("content-type", "application/proto")
                .header("connect-protocol-version", "1")
        };

        let mut request = HandshakeRequest {
            peer: PeerCompatibility {
                version: 1,
                minimum_supported_version: 1,
                capabilities: optional.into_iter().map(str::to_owned).collect(),
                ..Default::default()
            }
            .into(),
            worker: WorkerHandshake {
                heartbeat_interval_ms: 500,
                resources: WorkerResources {
                    operating_system: Some(operating_system.into()),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let handshake = |request: &HandshakeRequest| {
            post("HandshakeService/Handshake")
                .body(encode_proto(request).unwrap())
                .send()
        };

        let reply = handshake(&request).await.unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        let reply: HandshakeResponse = decode_proto(&reply.bytes().await.unwrap()).unwrap();
        let Some(handshake_response::Outcome::Rejection(rejection)) = reply.outcome else {
            panic!("a Worker missing the connection capability must be rejected");
        };
        assert_eq!(
            rejection.code.as_known(),
            Some(handshake_rejection::Code::IncompatibleVersion)
        );
        assert_eq!(rejection.next_command, "azami update");
        assert!(reply.worker.is_unset());
        assert!(
            transport
                .connections
                .with_active_projection(&node, |_, _| ())
                .is_none()
        );

        request
            .peer
            .as_option_mut()
            .expect("peer")
            .capabilities
            .insert(0, WORKER_CONNECTION_CAPABILITY.to_owned());
        let reply = handshake(&request)
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let reply: HandshakeResponse = decode_proto(&reply.bytes().await.unwrap()).unwrap();
        let worker = reply.worker.into_option().unwrap();
        assert_eq!(worker.node_id, node);
        assert!(!worker.generation.is_empty());

        post("WorkerService/WorkerHeartbeat")
            .body(
                encode_proto(&WorkerHeartbeatRequest {
                    connection_generation: worker.generation.clone(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let reply = subscribe_on_test_router(&http, &origin, &bearer, None).await;
        assert_eq!(reply.status(), StatusCode::OK);
        let mut body = reply.bytes().await.unwrap();
        let size = body.len();
        let terminal = Envelope::decode_bytes_with_limit(&mut body, size)
            .unwrap()
            .expect("one terminal envelope");
        assert!(terminal.is_end_stream());
        assert!(body.is_empty(), "no Delivery frames should be returned");
        let error: serde_json::Value = serde_json::from_slice(&terminal.data).unwrap();
        assert_eq!(
            error["error"]["code"],
            connectrpc::ErrorCode::FailedPrecondition.as_str()
        );

        let observation = post("WorkerService/ReportObservations")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: worker.generation.clone(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::default())),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        assert!(!observation.status().is_success());
        assert!(
            observation
                .text()
                .await
                .unwrap()
                .contains("worker_observations_unsupported")
        );
        if operating_system == "linux" {
            let stream =
                subscribe_on_test_router(&http, &origin, &bearer, Some(&worker.generation)).await;
            assert_eq!(stream.status(), StatusCode::OK);
            post("WorkerService/WorkerHeartbeat")
                .body(
                    encode_proto(&WorkerHeartbeatRequest {
                        connection_generation: worker.generation.clone(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            drop(stream);
        }
    }
    server.abort();
}
