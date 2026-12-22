use super::*;
use azami_application::RunCommand;
use azami_formation::{RunTransition, Task, TaskId};
use azami_protocol::azami::v1::{
    CreateAssignmentRequest, DeliveryAction, DeliveryRecoveryOutcome,
    ReportDeliveryRecoveryRequest, ReportDeliveryRecoveryResponse, TaskCreateDeliveryStatus,
};
use futures_util::{FutureExt as _, StreamExt as _};
use tokio::time::{sleep, timeout};

const NORMAL_WAIT: Duration = Duration::from_secs(5);

fn principal(run: &RunId) -> RunPrincipal {
    RunPrincipal::Member {
        placement_event: None,
        run: run.clone(),
        member: MemberId("leader".into()),
        role: RoleId("lead".into()),
        binding: SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "a".into(),
            session_id: "a".into(),
        },
    }
}

async fn connect(fixture: &Fixture, generation: &str, extra: &[&str]) {
    let capabilities = [
        WORKER_OBSERVATIONS_CAPABILITY,
        WORKER_DELIVERY_OFFERS_CAPABILITY,
        WORKER_DELIVERY_INPUT_CAPABILITY,
        WORKER_DELIVERY_RECEIPTS_CAPABILITY,
        WORKER_DELIVERY_REOFFER_CAPABILITY,
    ]
    .into_iter()
    .chain(extra.iter().copied())
    .map(str::to_owned)
    .collect();
    fixture.transport.connections.connect(
        "node",
        generation,
        WorkerResources::default(),
        capabilities,
    );
    fixture.observe_generation(generation, 1, "a", false).await;
}

#[tokio::test]
async fn delivery_recovery_capabilities_on_sqlite() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    delivery_recovery_capabilities(sqlite_fixture.url()).await;
    sqlite_fixture
        .close()
        .expect("remove the closed SQLite fixture");
}

#[tokio::test]
async fn first_check_and_retry_share_registration_order() {
    Fixture::sqlite(async |fixture| {
        let run = RunId("a".into());
        fixture.seed(&run.0, "owner").await;
        let generation = "shared-recovery-order";
        let credential = digest("directory-worker");
        connect(
            fixture,
            generation,
            &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
        )
        .await;
        let transport = &fixture.transport;
        let create = async |name| {
            transport
                .lifecycle
                .create_task_with_fenced_delivery(
                    &RunCommand {
                        run: &run,
                        command_id: name,
                        occurred_at: now_ms().unwrap(),
                    },
                    &principal(&run),
                    Task {
                        id: TaskId(format!("task:{name}")),
                        member: MemberId("leader".into()),
                        summary: "Check in registration order".into(),
                        touching: vec![],
                        acceptance: vec!["One result".into()],
                    },
                    |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
                )
                .await
                .unwrap();
        };
        let clock = Instant::now();
        let set_clock = |seconds| {
            *transport.connections.recovery_clock.lock().unwrap() =
                Some(clock + Duration::from_secs(seconds));
        };
        set_clock(0);
        create("older").await;
        let mut stream = transport
            .subscribe_node_deliveries(
                "node",
                generation,
                (&fixture.origin, credential),
                NORMAL_WAIT,
            )
            .unwrap();
        let scheduled = async |delivery| {
            timeout(NORMAL_WAIT, async {
                while transport
                    .connections
                    .recovery_next_retry(delivery)
                    .is_none()
                {
                    sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
        };
        tokio::select! {
            () = scheduled("delivery:older") => {},
            offer = stream.next() => panic!("unexpected offer: {offer:?}"),
        }
        set_clock(1);
        let check = timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(check.delivery_id, "delivery:older");
        transport
            .connections
            .complete_recovery_check(
                &transport.storage,
                "node",
                (generation, &check.recovery_check_id, &check.delivery_id),
                azami_formation::DeliveryRecoveryOutcome::Unavailable,
                (&fixture.origin, &credential),
            )
            .await
            .unwrap();
        set_clock(2);
        create("newer").await;
        tokio::select! {
            () = scheduled("delivery:newer") => {},
            offer = stream.next() => panic!("unexpected offer: {offer:?}"),
        }
        set_clock(3);
        let retry = timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(retry.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert_eq!(retry.delivery_id, "delivery:older");
        assert_ne!(retry.recovery_check_id, check.recovery_check_id);
    })
    .await;
}

#[tokio::test]
async fn first_deferred_check_rechecks_the_task_at_its_due_time() {
    Fixture::sqlite(async |fixture| {
    let run = RunId("a".into());
    fixture.seed(&run.0, "owner").await;
    let generation = "deferred-first-check";
    connect(
        fixture,
        generation,
        &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
    )
    .await;
    let transport = &fixture.transport;
    let command = RunCommand {
        run: &run,
        command_id: "deferred-first-check",
        occurred_at: now_ms().unwrap(),
    };
    let task = TaskId("task:deferred-first-check".into());
    transport
        .lifecycle
        .create_task_with_fenced_delivery(
            &command,
            &principal(&run),
            Task {
                id: task.clone(),
                member: MemberId("leader".into()),
                summary: "Recover only while eligible".into(),
                touching: vec![],
                acceptance: vec!["One result".into()],
            },
            |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
        )
        .await
        .unwrap();
    let mut stream = transport
        .subscribe_node_deliveries(
            "node",
            generation,
            (&fixture.origin, digest("directory-worker")),
            NORMAL_WAIT,
        )
        .unwrap();
    let clock = Instant::now();
    *transport.connections.recovery_clock.lock().unwrap() = Some(clock);
    tokio::select! {
        offer = stream.next() => panic!("offered before its due time: {offer:?}"),
        scheduled = timeout(NORMAL_WAIT, async {
            while transport.connections.recovery_next_retry("delivery:deferred-first-check").is_none() {
                sleep(Duration::from_millis(10)).await;
            }
        }) => scheduled.unwrap(),
    }
    transport
        .lifecycle
        .cancel_task(
            &RunCommand {
                command_id: "cancel-before-first-check",
                ..command
            },
            &principal(&run),
            task,
            "The Task is no longer needed".into(),
        )
        .await
        .unwrap();
    let cancelled = transport.storage.read_run_events(&run).await.unwrap();
    *transport.connections.recovery_clock.lock().unwrap() = Some(clock + Duration::from_secs(2));
    transport.connections.wake_delivery_recovery("node", Some(generation));
    tokio::select! {
        biased;
        offer = stream.next() => panic!("offered after the Task was cancelled: {offer:?}"),
        checked = timeout(Duration::from_millis(1300), transport.connections.recovery_due_scan_finished.notified()) => {
            checked.expect("the first due scan must recheck the cancelled Task");
        }
    }
    let after = transport.storage.read_run_events(&run).await.unwrap();
    let new_events = after.strip_prefix(cancelled.as_slice()).unwrap();
    assert!(new_events.iter().all(|event| matches!(
        &event.entry.event.transition,
        RunTransition::DeferDelivery {
            delivery,
            reason: DeliveryDeferralReason::WorkerCancellationUnsupported,
            ..
        } if delivery.0 == "delivery:cancel:cancel-before-first-check"
    )));
    }).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_delivery_recovery_capabilities() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    delivery_recovery_capabilities(&url).await;
}

async fn delivery_recovery_capabilities(url: &str) {
    Fixture::with_database(url)
        .await
        .run(async |fixture| {
            let run = RunId("a".into());
            fixture.seed(&run.0, "owner").await;
            // The fixture's pane and session are named after its Team.
            task_retry_reoffers_only_with_recovery(fixture, &run).await;
            oversized_recovery_uses_the_live_check(fixture, &run).await;
        })
        .await;
}

async fn task_retry_reoffers_only_with_recovery(fixture: &Fixture, run: &RunId) {
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let request = CreateAssignmentRequest {
        run_id: run.0.clone(),
        command_id: "h3-retry-task".into(),
        member_id: "leader".into(),
        summary: "Retain the original Task".into(),
        acceptance_criteria: vec!["One Task".into()],
        ..Default::default()
    };
    let create = async || {
        crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            connections,
            principal(run),
            request.clone(),
            None,
            None,
        )
        .await
        .unwrap()
        .body
    };
    connect(fixture, "first", &[]).await;
    let mut first_stream = connections.subscribe("node", "first").unwrap();
    let first = create().await;
    assert_eq!(
        first.delivery_status.as_known(),
        Some(TaskCreateDeliveryStatus::Queued)
    );
    let initial = timeout(NORMAL_WAIT, first_stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let delivery = DeliveryId(initial.delivery_id.clone());
    let history = transport.storage.read_run_events(run).await.unwrap();

    connect(fixture, "no-recovery", &[]).await;
    let mut unsupported = connections.subscribe("node", "no-recovery").unwrap();
    let replay = create().await;
    assert_eq!(replay.assignment_id, first.assignment_id);
    assert_ne!(
        replay.delivery_status.as_known(),
        Some(TaskCreateDeliveryStatus::Queued)
    );
    assert!(unsupported.next().now_or_never().is_none());
    assert_eq!(
        transport.storage.read_run_events(run).await.unwrap(),
        history
    );

    connect(
        fixture,
        "with-recovery",
        &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
    )
    .await;
    let mut supported = connections.subscribe("node", "with-recovery").unwrap();
    let replay = create().await;
    assert_eq!(replay.assignment_id, first.assignment_id);
    assert_eq!(
        replay.delivery_status.as_known(),
        Some(TaskCreateDeliveryStatus::Queued)
    );
    let offer = timeout(NORMAL_WAIT, supported.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(offer.delivery_id, initial.delivery_id);
    assert_eq!(offer.assignment_id, initial.assignment_id);
    assert_eq!(offer.member_id, initial.member_id);
    assert_eq!(offer.pane_id, initial.pane_id);
    assert_eq!(offer.expected_session_id, initial.expected_session_id);
    let replayed = transport.storage.read_run_events(run).await.unwrap();
    let [event] = replayed.strip_prefix(history.as_slice()).unwrap() else {
        panic!("only the replacement reservation may be written");
    };
    match &event.entry.event.transition {
        RunTransition::ReserveFencedDeliveryOffer {
            delivery: offered,
            generation,
            previous_generation,
        } => {
            assert_eq!(offered, &delivery);
            assert_eq!(generation, "with-recovery");
            assert_eq!(previous_generation.as_deref(), Some("first"));
        }
        other => panic!("expected a replacement reservation, got {other:?}"),
    }
    transport
        .lifecycle
        .record_delivery_receipt(
            "node",
            &DeliveryCommand {
                delivery: &delivery,
                command_id: "h3-retry-received",
                occurred_at: now_ms().unwrap(),
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
        )
        .await
        .unwrap();
}

async fn oversized_recovery_uses_the_live_check(fixture: &Fixture, run: &RunId) {
    use azami_protocol::{
        WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY, WORKER_DELIVERY_RECOVERY_CAPABILITY,
    };

    let transport = &fixture.transport;
    let connections = &transport.connections;
    for size_supported in [false, true] {
        let command = if size_supported {
            "h3-size-recovery"
        } else {
            "h3-no-size-recovery"
        };
        let capabilities = [
            WORKER_DELIVERY_RECOVERY_CAPABILITY,
            WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY,
        ];
        let capabilities = if size_supported {
            &capabilities[..]
        } else {
            &capabilities[..1]
        };
        connect(fixture, command, capabilities).await;
        let destination = principal(run);
        transport
            .lifecycle
            .create_task_with_fenced_delivery(
                &RunCommand {
                    run,
                    command_id: command,
                    occurred_at: now_ms().unwrap(),
                },
                &destination,
                Task {
                    id: TaskId(format!("task:{command}")),
                    member: MemberId("leader".into()),
                    summary: "Check the pending Delivery".into(),
                    touching: vec![],
                    acceptance: vec!["One report".into()],
                },
                |_, previous| {
                    assert!(previous.is_none());
                    Err(DeliveryDeferralReason::WorkerUnavailable)
                },
            )
            .await
            .unwrap();
        let delivery = DeliveryId(format!("delivery:{command}"));
        let clock = Instant::now();
        *connections.recovery_clock.lock().unwrap() = Some(clock);
        let mut stream = transport
            .subscribe_node_deliveries(
                "node",
                command,
                (&fixture.origin, digest("directory-worker")),
                NORMAL_WAIT,
            )
            .unwrap();
        let due = async {
            while connections.recovery_next_retry(&delivery.0).is_none() {
                sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::select! {
            biased;
            unexpected = stream.next() => panic!("offer before recovery is due: {unexpected:?}"),
            result = timeout(NORMAL_WAIT, due) => result.unwrap(),
        }
        *connections.recovery_clock.lock().unwrap() = Some(clock + Duration::from_secs(2));
        let check = timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert_eq!(check.delivery_id, delivery.0);
        assert!(!check.recovery_check_id.is_empty());
        let report = |outcome: DeliveryRecoveryOutcome| {
            fixture
                .rpc("WorkerService/ReportDeliveryRecovery", "directory-worker")
                .body(
                    encode_proto(&ReportDeliveryRecoveryRequest {
                        connection_generation: command.into(),
                        delivery_id: check.delivery_id.clone(),
                        check_id: check.recovery_check_id.clone(),
                        outcome: outcome.into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
        };
        let before = transport.storage.read_run_events(run).await.unwrap();
        let response = report(DeliveryRecoveryOutcome::PayloadTooLarge)
            .await
            .unwrap();
        if !size_supported {
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert!(
                response
                    .text()
                    .await
                    .unwrap()
                    .contains("Invalid Delivery command")
            );
            assert_eq!(
                transport.storage.read_run_events(run).await.unwrap(),
                before
            );
            let ready = report(DeliveryRecoveryOutcome::Ready)
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let ready: ReportDeliveryRecoveryResponse =
                decode_proto(&ready.bytes().await.unwrap()).unwrap();
            assert_eq!(ready.check_id, check.recovery_check_id);
            let offer = timeout(NORMAL_WAIT, stream.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(offer.action.as_known(), Some(DeliveryAction::FencedHandOff));
            assert_eq!(offer.assignment_id, check.assignment_id);
            assert_eq!(offer.expected_session_id, check.expected_session_id);
            let projection = transport.lifecycle.load_run(run).await.unwrap().unwrap();
            assert_eq!(
                projection.delivery_successor(&delivery),
                Some(&DeliveryId(offer.delivery_id.clone()))
            );
            transport
                .lifecycle
                .record_delivery_receipt(
                    "node",
                    &DeliveryCommand {
                        delivery: &DeliveryId(offer.delivery_id),
                        command_id: "h3-ready-received",
                        occurred_at: now_ms().unwrap(),
                    },
                    None,
                    DeliveryReceiptEvidence::PaneHandoff,
                )
                .await
                .unwrap();
        } else {
            let accepted: ReportDeliveryRecoveryResponse =
                decode_proto(&response.error_for_status().unwrap().bytes().await.unwrap()).unwrap();
            assert_eq!(accepted.check_id, check.recovery_check_id);
            let after = transport.storage.read_run_events(run).await.unwrap();
            let [event] = after.strip_prefix(before.as_slice()).unwrap() else {
                panic!("only the oversized recovery outcome may be recorded");
            };
            assert_eq!(
                event.entry.event.transition,
                RunTransition::RecordDeliveryRecovery {
                    delivery: delivery.clone(),
                    outcome: azami_formation::DeliveryRecoveryOutcome::PayloadTooLarge,
                }
            );
            let projection = transport.lifecycle.load_run(run).await.unwrap().unwrap();
            assert_eq!(projection.delivery_successor(&delivery), None);
            assert_eq!(projection.fenced_delivery_generation(&delivery), None);
            assert!(
                timeout(Duration::from_millis(100), stream.next())
                    .await
                    .is_err()
            );
            assert_eq!(transport.storage.read_run_events(run).await.unwrap(), after);
        }
    }
}
