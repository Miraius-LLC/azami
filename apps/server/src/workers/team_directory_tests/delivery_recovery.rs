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

// A pending stream can still be opening a SQLite connection. Let the scan
// park before a test drops the stream and removes its Ledger.
async fn assert_recovery_parked(
    connections: &WorkerConnections,
    stream: &mut ServiceStream<Delivery>,
) {
    let admission = &connections.recovery_waiting_for_admission;
    // The prior offer may have left a permit. Wait for a new boundary.
    let _ = admission.notified().now_or_never();
    let idle = connections.recovery_scan_idle.notified();
    tokio::pin!(idle);
    idle.as_mut().enable();
    timeout(NORMAL_WAIT, async {
        tokio::select! {
            biased;
            offer = stream.next() => panic!("unexpected recovery frame before the scan parked: {offer:?}"),
            () = &mut idle => {}
            () = admission.notified() => {}
        }
    })
    .await
    .expect("the recovery scan must park before teardown");
}

fn principal(run: &RunId) -> RunPrincipal {
    RunPrincipal {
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
async fn a_committed_cancellation_offer_precedes_the_next_task_for_the_same_window() {
    cancellation_offer_order(CancellationOffer::Unanswered).await;
}

#[tokio::test]
async fn a_reserved_cancellation_precedes_a_task_created_before_its_publication() {
    cancellation_offer_order(CancellationOffer::Reserved).await;
}

#[tokio::test]
async fn a_failed_cancellation_offer_releases_the_next_task() {
    cancellation_offer_order(CancellationOffer::Fails).await;
}

#[tokio::test]
async fn the_next_task_follows_its_cancellation_after_the_worker_reconnects() {
    cancellation_offer_order(CancellationOffer::Disconnects).await;
}

#[tokio::test]
async fn a_worker_without_cancellation_support_still_gets_its_next_task() {
    cancellation_offer_order(CancellationOffer::Unsupported).await;
}

#[tokio::test]
async fn cancellation_publication_does_not_wait_for_a_recovered_task_in_another_window() {
    use azami_protocol::azami::v1::DeliveryPurpose;

    Fixture::sqlite(async |fixture| {
        for name in ["a", "b"] {
            fixture.seed(name, "owner").await;
        }
        let transport = &fixture.transport;
        let connect_both = async |generation: &str| {
            connect(
                fixture,
                generation,
                &[
                    azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
                    azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY,
                ],
            )
            .await;
            transport
                .connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: generation.into(),
                        sequence: 2,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes: ["a", "b"]
                                    .into_iter()
                                    .map(|name| ObservedPane {
                                        pane_id: name.into(),
                                        window_id: Some(format!("window-{name}")),
                                        session: ObservedSession {
                                            session_id: name.into(),
                                            ..Default::default()
                                        }
                                        .into(),
                                        ..Default::default()
                                    })
                                    .collect(),
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    },
                )
                .unwrap();
            transport
                .subscribe_node_deliveries(
                    "node",
                    generation,
                    (&fixture.origin, digest("directory-worker")),
                    NORMAL_WAIT,
                )
                .unwrap()
        };
        let issue = async |name: &str, command: &str| {
            let run = RunId(name.into());
            let mut principal = principal(&run);
            principal.binding.pane_id = name.into();
            principal.binding.session_id = name.into();
            crate::run_commands::create_task_with_authority(
                &transport.lifecycle,
                &transport.connections,
                principal,
                CreateAssignmentRequest {
                    run_id: name.into(),
                    command_id: command.into(),
                    member_id: "leader".into(),
                    summary: command.into(),
                    acceptance_criteria: vec!["One result".into()],
                    ..Default::default()
                },
                None,
                Some(transport),
            )
            .await
            .unwrap();
        };
        let mut original = connect_both("before-reconnect").await;
        issue("b", "held-recovery").await;
        let offer = timeout(NORMAL_WAIT, original.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(offer.delivery_id, "delivery:held-recovery");
        drop(original);
        let mut replacement = connect_both("after-reconnect").await;
        let offered = timeout(NORMAL_WAIT, replacement.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(offered.delivery_id, "delivery:held-recovery");
        assert_eq!(offered.pane_id, "b");
        *transport.connections.recovery_clock.lock().unwrap() = Some(Instant::now());
        issue("a", "cancel-me").await;
        let offer = timeout(NORMAL_WAIT, replacement.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(offer.delivery_id, "delivery:cancel-me");

        let run = RunId("a".into());
        transport
            .lifecycle
            .cancel_task_with_entry(
                &RunCommand {
                    run: &run,
                    command_id: "cancel-in-other-window",
                    occurred_at: now_ms().unwrap(),
                },
                &principal(&run),
                TaskId("task:cancel-me".into()),
                "Use the replacement Task.".into(),
                None,
            )
            .await
            .unwrap();
        let receive = async {
            let notice = timeout(Duration::from_secs(2), replacement.next())
                .await
                .expect("another window's unanswered recovery must not hold the cancellation")
                .unwrap()
                .unwrap();
            assert_eq!(
                notice.purpose.as_known(),
                Some(DeliveryPurpose::TaskCancellation)
            );
            assert_eq!(notice.delivery_id, "delivery:cancel:cancel-in-other-window");
            let task = timeout(Duration::from_secs(2), replacement.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(task.purpose.as_known(), Some(DeliveryPurpose::Work));
            assert_eq!(task.delivery_id, "delivery:next-in-a");
        };
        tokio::join!(issue("a", "next-in-a"), receive);
    })
    .await;
}

#[derive(Clone, Copy)]
enum CapacityWake {
    Reconnect,
    Released,
    RefusedDuringCheck,
    UnansweredAfterReconnect,
}

#[tokio::test]
async fn observation_gap_does_not_consume_the_reconnected_workers_capacity() {
    Fixture::sqlite(async |fixture| {
        verify_capacity_after_observation_gap(fixture, CapacityWake::Reconnect).await
    })
    .await;
}

#[tokio::test]
async fn unanswered_observation_recovery_check_keeps_its_registration_position_after_capacity_reconnect()
 {
    Fixture::sqlite(async |fixture| {
        verify_capacity_after_observation_gap(fixture, CapacityWake::UnansweredAfterReconnect).await
    })
    .await;
}

#[tokio::test]
async fn observation_gap_preserves_a_same_connection_release() {
    Fixture::sqlite(async |fixture| {
        verify_capacity_after_observation_gap(fixture, CapacityWake::Released).await
    })
    .await;
}

#[tokio::test]
async fn a_newer_capacity_refusal_supersedes_a_recovery_check() {
    Fixture::sqlite(async |fixture| {
        verify_capacity_after_observation_gap(fixture, CapacityWake::RefusedDuringCheck).await
    })
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_observation_gap_preserves_capacity_notifications() {
    for wake in [
        CapacityWake::Reconnect,
        CapacityWake::Released,
        CapacityWake::RefusedDuringCheck,
    ] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        Fixture::with_database(database.url())
            .await
            .run(async |fixture| {
                verify_capacity_after_observation_gap(fixture, wake).await;
            })
            .await;
    }
}

async fn verify_capacity_after_observation_gap(fixture: &Fixture, wake: CapacityWake) {
    use azami_formation::DeliveryRecoveryOutcome as Outcome;

    let original = "before-capacity-reconnect";
    let replacement = "after-capacity-reconnect";
    let recovery = [azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY];
    connect(fixture, original, &recovery).await;
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let digest = digest("directory-worker");
    let credential = (fixture.origin.as_str(), &digest);
    let observe = |sequence, panes: &[&str]| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: replacement.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: panes
                                .iter()
                                .map(|name| ObservedPane {
                                    pane_id: (*name).into(),
                                    window_id: Some(format!("window-{name}")),
                                    session: ObservedSession {
                                        session_id: (*name).into(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                })
                                .collect(),
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    for name in ["a", "b"] {
        fixture.seed(name, "owner").await;
        let run = RunId(name.into());
        let mut source = principal(&run);
        source.binding.pane_id = name.into();
        source.binding.session_id = name.into();
        transport
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run: &run,
                    command_id: name,
                    occurred_at: now_ms().unwrap(),
                },
                &source,
                Task {
                    id: TaskId(format!("task:{name}")),
                    member: MemberId("leader".into()),
                    summary: format!("Work in window {name}"),
                    touching: vec![],
                    acceptance: vec!["Receive one Task".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                |_, _| Err(DeliveryDeferralReason::WorkerAtCapacity),
            )
            .await
            .unwrap();
    }
    // Start the replacement with persisted capacity refusals.
    let (_, candidates) = transport
        .storage
        .deferred_delivery_candidates("node", original, None, 0, &mut Default::default())
        .await
        .unwrap();
    assert_eq!(candidates.len(), 2);
    for candidate in &candidates {
        transport
            .storage
            .recover_deferred_delivery(
                candidate,
                Outcome::AtCapacity,
                original,
                credential,
                None,
                |_| Ok(()),
            )
            .await
            .unwrap();
    }
    let (_, refused) = transport
        .storage
        .deferred_delivery_candidates("node", original, None, 0, &mut Default::default())
        .await
        .unwrap();
    assert_eq!(refused.len(), 2);
    assert!(
        refused
            .iter()
            .all(|candidate| candidate.last_outcome == Some(Outcome::AtCapacity))
    );

    connections.request_disconnect("node", original);
    connect(fixture, replacement, &recovery).await;
    let mut stream = transport
        .subscribe_node_deliveries("node", replacement, (credential.0, digest), NORMAL_WAIT)
        .unwrap();
    observe(2, &["a", "b"]);
    let other = DeliveryId("delivery:b".into());
    if matches!(
        wake,
        CapacityWake::Released | CapacityWake::RefusedDuringCheck
    ) {
        connections.delivery_capacity_progress("node", replacement, &other, true);
        connections.delivery_capacity_progress("node", replacement, &other, false);
    }
    let clock = Instant::now();
    *connections.recovery_clock.lock().unwrap() = Some(clock);

    if matches!(wake, CapacityWake::UnansweredAfterReconnect) {
        let mut step = connections.step_deferred_recovery(
            Arc::clone(&transport.storage),
            Arc::clone(&transport.lifecycle),
            replacement,
        );
        let first = step()
            .await
            .unwrap()
            .expect("initial check after reconnect");
        assert_eq!(first.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert_eq!(first.pane_id, "a");
        *connections.recovery_clock.lock().unwrap() = Some(clock + Duration::from_secs(90));
        let retry = step().await.unwrap().expect(
            "losing the read-only response must not consume the reconnect's capacity check",
        );
        assert_eq!(retry.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert_eq!(retry.pane_id, "b");
        assert_ne!(retry.recovery_check_id, first.recovery_check_id);
        return;
    }
    let first = timeout(NORMAL_WAIT, stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(first.action.as_known(), Some(DeliveryAction::CheckRecovery));
    assert_eq!(first.pane_id, "a");
    observe(3, &["b"]);
    let refused_during_check = matches!(wake, CapacityWake::RefusedDuringCheck);
    if refused_during_check {
        connections.delivery_capacity_progress("node", replacement, &other, true);
    }
    connections
        .complete_recovery_check(
            &transport.storage,
            "node",
            (replacement, &first.recovery_check_id, &first.delivery_id),
            Outcome::ObservationUnavailable,
            credential,
        )
        .await
        .expect("the observation gap must leave the same Worker connected");

    if refused_during_check {
        let idle = connections.recovery_scan_idle.notified();
        tokio::pin!(idle);
        idle.as_mut().enable();
        tokio::select! {
            offer = stream.next() => panic!("the old release overrode a newer refusal: {offer:?}"),
            result = timeout(NORMAL_WAIT, &mut idle) => result.unwrap(),
        }
        connections.delivery_capacity_progress("node", replacement, &other, false);
    }

    let second = timeout(NORMAL_WAIT, stream.next())
        .await
        .expect("an unavailable observation must leave capacity for window b")
        .unwrap()
        .unwrap();
    assert_eq!(
        second.action.as_known(),
        Some(DeliveryAction::CheckRecovery)
    );
    assert_eq!(second.pane_id, "b");
    connections
        .complete_recovery_check(
            &transport.storage,
            "node",
            (replacement, &second.recovery_check_id, &second.delivery_id),
            Outcome::Ready,
            credential,
        )
        .await
        .unwrap();
    let handoff = timeout(NORMAL_WAIT, stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        handoff.action.as_known(),
        Some(DeliveryAction::FencedHandOff)
    );
    assert_eq!(handoff.pane_id, "b");
    assert_ne!(handoff.delivery_id, second.delivery_id);
    assert_eq!(*connections.recovery_clock.lock().unwrap(), Some(clock));
}

#[tokio::test]
async fn a_delayed_cancellation_recovers_the_next_task_on_the_same_stream() {
    cancellation_offer_order(CancellationOffer::Delayed).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CancellationOffer {
    Unanswered,
    Reserved,
    Delayed,
    Fails,
    Disconnects,
    Unsupported,
}

async fn cancellation_offer_order(offer: CancellationOffer) {
    let supports_notice = offer != CancellationOffer::Unsupported;
    let wait_for_timeout = offer == CancellationOffer::Delayed;
    let pause_publication = wait_for_timeout || offer == CancellationOffer::Reserved;
    Fixture::sqlite(async |fixture| {
        use azami_protocol::azami::v1::DeliveryPurpose;

        let run = RunId("a".into());
        fixture.seed(&run.0, "owner").await;
        let mut generation = "cancellation-before-next";
        let mut capabilities = vec![azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY];
        if supports_notice {
            capabilities.push(azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY);
        }
        connect(fixture, generation, &capabilities).await;
        let transport = &fixture.transport;
        let mut stream = transport
            .subscribe_node_deliveries(
                "node",
                generation,
                (&fixture.origin, digest("directory-worker")),
                NORMAL_WAIT,
            )
            .unwrap();
        let issue = async |command_id: &str| {
            crate::run_commands::create_task_with_authority(
                &transport.lifecycle,
                &transport.connections,
                principal(&run),
                CreateAssignmentRequest {
                    run_id: run.0.clone(),
                    command_id: command_id.into(),
                    member_id: "leader".into(),
                    summary: command_id.into(),
                    acceptance_criteria: vec!["One result".into()],
                    ..Default::default()
                },
                None,
                Some(transport),
            )
            .await
            .unwrap().body
        };
        issue("before-cancel").await;
        let original = timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(original.delivery_id, "delivery:before-cancel");

        transport
            .lifecycle
            .cancel_task_with_entry(&RunCommand {
                    run: &run,
                    command_id: "cancel-before-next",
                    occurred_at: now_ms().unwrap(),
                }, &principal(&run), TaskId("task:before-cancel".into()), "Use the newer Task instead.".into(), None)
            .await
            .unwrap();
        let first = if pause_publication {
            let reserved = Arc::new(tokio::sync::Notify::new());
            let publish = Arc::new(tokio::sync::Notify::new());
            *transport.connections.recovery_commit_pause.lock().unwrap() =
                Some((Arc::clone(&reserved), Arc::clone(&publish)));
            let mut frame = std::pin::pin!(stream.next());
            tokio::select! {
                unexpected = &mut frame => panic!("an offer arrived before the pause: {unexpected:?}"),
                reached = timeout(NORMAL_WAIT, reserved.notified()) => reached.unwrap(),
            }
            let mut create = std::pin::pin!(issue("after-cancel"));
            let committed = async {
                loop {
                    let run = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
                    if run.task(&TaskId("task:after-cancel".into())).is_some() {
                        return;
                    }
                    tokio::task::yield_now().await;
                }
            };
            tokio::select! {
                _ = &mut create => panic!("the next Task replied before the cancellation was published"),
                reached = timeout(NORMAL_WAIT, committed) => reached.unwrap(),
            }
            assert!(frame.as_mut().now_or_never().is_none());
            if wait_for_timeout {
                *transport.connections.recovery_clock.lock().unwrap() = Some(Instant::now());
                let created = timeout(NORMAL_WAIT, create)
                    .await
                    .expect("creation returns even while publication is paused");
                publish.notify_one();
                let first = timeout(NORMAL_WAIT, frame)
                    .await
                    .expect("the original stream must publish the cancellation")
                    .expect("the original stream closed while publishing the cancellation")
                    .expect("the original stream failed while publishing the cancellation");
                assert_eq!(created.delivery_status.as_known(), Some(TaskCreateDeliveryStatus::Unspecified));
                first
            } else {
                publish.notify_one();
                tokio::join!(create, timeout(NORMAL_WAIT, frame)).1.unwrap().unwrap().unwrap()
            }
        } else {
            tokio::join!(issue("after-cancel"), timeout(NORMAL_WAIT, stream.next()))
                .1.unwrap().unwrap().unwrap()
        };
        if !supports_notice {
            assert_eq!(first.purpose.as_known(), Some(DeliveryPurpose::Work));
            assert_eq!(first.delivery_id, "delivery:after-cancel");
            return;
        }
        assert_eq!(
            first.purpose.as_known(),
            Some(DeliveryPurpose::TaskCancellation),
            "next Task overtook the earlier cancellation: {}",
            first.delivery_id
        );
        assert_eq!(first.delivery_id, "delivery:cancel:cancel-before-next");
        assert_eq!(first.expected_session_id, original.expected_session_id);

        if offer == CancellationOffer::Disconnects {
            drop(stream);
            generation = "cancellation-before-next-reconnected";
            connect(fixture, generation, &capabilities).await;
            stream = transport
                .subscribe_node_deliveries(
                    "node",
                    generation,
                    (&fixture.origin, digest("directory-worker")),
                    NORMAL_WAIT,
                )
                .unwrap();
            let retried = timeout(NORMAL_WAIT, stream.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(retried.delivery_id, first.delivery_id);
            assert_eq!(retried.purpose, first.purpose);
        }
        if offer == CancellationOffer::Fails {
            use azami_protocol::azami::v1::{
                DeliveryDeferralReason, ReportDeliveryDeferralRequest,
            };
            let failed = fixture
                .rpc("WorkerService/ReportDeliveryDeferral", "directory-worker")
                .body(
                    encode_proto(&ReportDeliveryDeferralRequest {
                        connection_generation: generation.into(),
                        delivery_id: first.delivery_id.clone(),
                        command_id: "cancellation-native-route-unavailable".into(),
                        reason: DeliveryDeferralReason::NoEligibleNativeRoute.into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap();
            assert_eq!(failed.status(), reqwest::StatusCode::OK);
        }

        // Freeze the recovery clock before the notice's admission deadline.
        // Except for the failed offer, the Worker has not answered this notice.
        if !wait_for_timeout {
            *transport.connections.recovery_clock.lock().unwrap() = Some(Instant::now());
        }
        transport
            .connections
            .wake_delivery_recovery("node", Some(generation));
        if wait_for_timeout {
            let check = timeout(Duration::from_secs(1), stream.next())
                .await
                .expect("the current stream must check the deferred Task without advancing the recovery clock")
                .unwrap()
                .unwrap();
            assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
            assert_eq!(check.assignment_id, "task:after-cancel");
            transport
                .connections
                .complete_recovery_check(
                    &transport.storage,
                    "node",
                    (generation, &check.recovery_check_id, &check.delivery_id),
                    azami_formation::DeliveryRecoveryOutcome::Ready,
                    (&fixture.origin, &digest("directory-worker")),
                )
                .await
                .unwrap();
        }
        let next = timeout(Duration::from_secs(2), stream.next())
            .await
            .expect("the next Task must not wait for the cancellation's answer")
            .unwrap()
            .unwrap();
        assert_eq!(next.purpose.as_known(), Some(DeliveryPurpose::Work));
        assert_eq!(next.action.as_known(), Some(DeliveryAction::FencedHandOff));
        assert_eq!(next.assignment_id, "task:after-cancel");
        assert_eq!(next.expected_session_id, original.expected_session_id);
        assert_recovery_parked(&transport.connections, &mut stream).await;
    })
    .await;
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
                .create_task_with_fenced_delivery_ordered(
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
                    azami_storage::TaskOfferChecks::default(),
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
    Fixture::sqlite(cancelled_recovery_schedule()).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_first_deferred_check_rechecks_the_task_at_its_due_time() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(cancelled_recovery_schedule())
        .await;
}

fn cancelled_recovery_schedule() -> impl AsyncFnOnce(&mut Fixture) {
    async |fixture| {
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
        let create = async |command_id: &str| {
            let task = TaskId(format!("task:{command_id}"));
            transport
                .lifecycle
                .create_task_with_fenced_delivery_ordered(
                    &RunCommand {
                        run: &run,
                        command_id,
                        occurred_at: now_ms().unwrap(),
                    },
                    &principal(&run),
                    Task {
                        id: task.clone(),
                        member: MemberId("leader".into()),
                        summary: "Recover only while eligible".into(),
                        touching: vec![],
                        acceptance: vec!["One result".into()],
                    },
                    azami_storage::TaskOfferChecks::default(),
                    |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
                )
                .await
                .unwrap();
            task
        };
        let cancelled_delivery = "delivery:deferred-first-check";
        let task = create("deferred-first-check").await;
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
        transport
            .connections
            .wait_for_scheduled_recovery(&mut stream, cancelled_delivery, NORMAL_WAIT)
            .await;
        transport
            .lifecycle
            .cancel_task_with_entry(
                &RunCommand {
                    run: &run,
                    command_id: "cancel-before-first-check",
                    occurred_at: now_ms().unwrap(),
                },
                &principal(&run),
                task,
                "The Task is no longer needed".into(),
                None,
            )
            .await
            .unwrap();
        let cancelled = transport.storage.read_run_events(&run).await.unwrap();
        *transport.connections.recovery_clock.lock().unwrap() =
            Some(clock + Duration::from_secs(2));
        transport
            .connections
            .wake_delivery_recovery("node", Some(generation));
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
        // Backdate only the cancelled retry's wall-clock entry. The scan clock
        // and the two live candidates stay within their normal retry windows.
        create("recent-recovery").await;
        transport
            .connections
            .wake_delivery_recovery("node", Some(generation));
        transport
            .connections
            .wait_for_scheduled_recovery(&mut stream, "delivery:recent-recovery", NORMAL_WAIT)
            .await;
        transport
            .connections
            .backdate_scheduled_recovery(cancelled_delivery, now_ms().unwrap() - 121_000);
        create("new-recovery").await;
        transport
            .connections
            .wake_delivery_recovery("node", Some(generation));
        transport
            .connections
            .wait_for_scheduled_recovery(&mut stream, "delivery:new-recovery", NORMAL_WAIT)
            .await;
        assert!(
            transport
                .connections
                .recovery_next_retry("delivery:recent-recovery")
                .is_some()
        );
        assert_eq!(
            transport
                .connections
                .recovery_next_retry(cancelled_delivery),
            None,
            "cancelled recovery retry must not remain scheduled",
        );
    }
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
        .record_delivery_receipt_with_credential(
            ("node", None),
            &DeliveryCommand {
                delivery: &delivery,
                command_id: "h3-retry-received",
                occurred_at: now_ms().unwrap(),
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
            None,
            || Ok(()),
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
            .create_task_with_fenced_delivery_ordered(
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
                azami_storage::TaskOfferChecks::default(),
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
        let before_publication = transport.storage.read_run_events(run).await.unwrap();
        let credential = digest("directory-worker");
        assert!(
            connections
                .complete_recovery_check(
                    &transport.storage,
                    "node",
                    (command, &format!("{command}:1"), &delivery.0),
                    azami_formation::DeliveryRecoveryOutcome::Ready,
                    (&fixture.origin, &credential),
                )
                .await
                .unwrap()
                .is_none(),
            "an unpolled subscription must not authorize input",
        );
        assert_eq!(
            transport.storage.read_run_events(run).await.unwrap(),
            before_publication
        );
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
        let before_expiry = transport.storage.read_run_events(run).await.unwrap();
        *connections.recovery_clock.lock().unwrap() = Some(clock + NORMAL_WAIT * 2);
        let retry = timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(retry.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert_eq!(retry.delivery_id, check.delivery_id);
        assert_ne!(retry.recovery_check_id, check.recovery_check_id);
        let restarted = Arc::new(WorkerConnections::new(NORMAL_WAIT));
        for (registry, generation, check_id) in [
            (connections, command, &check.recovery_check_id),
            (connections, "retired-worker", &retry.recovery_check_id),
            (&restarted, command, &retry.recovery_check_id),
        ] {
            assert!(
                registry
                    .complete_recovery_check(
                        &transport.storage,
                        "node",
                        (generation, check_id, &check.delivery_id),
                        azami_formation::DeliveryRecoveryOutcome::Ready,
                        (&fixture.origin, &credential),
                    )
                    .await
                    .unwrap()
                    .is_none(),
                "an expired, retired, or unarmed check must not authorize input or generate a notice",
            );
        }
        assert_eq!(
            transport.storage.read_run_events(run).await.unwrap(),
            before_expiry
        );
        let mut check = retry;
        let report = |check: &Delivery, outcome: DeliveryRecoveryOutcome| {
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
        for (step, outcome) in [
            (4, DeliveryRecoveryOutcome::AtCapacity),
            (7, DeliveryRecoveryOutcome::ObservationUnavailable),
        ] {
            let processed = Arc::new(tokio::sync::Notify::new());
            let resume = Arc::new(tokio::sync::Notify::new());
            *connections.recovery_commit_pause.lock().unwrap() =
                Some((Arc::clone(&processed), Arc::clone(&resume)));
            let across_expiry = async {
                processed.notified().await;
                *connections.recovery_clock.lock().unwrap() = Some(clock + NORMAL_WAIT * step);
                tokio::select! {
                    biased;
                    () = connections.recovery_scan_idle.notified() => {},
                    offer = stream.next() => panic!("an in-progress response lost its slot: {offer:?}"),
                }
                assert!(
                    connections
                        .complete_recovery_check(
                            &transport.storage,
                            "node",
                            (command, &check.recovery_check_id, "delivery:unrelated"),
                            azami_formation::DeliveryRecoveryOutcome::Ready,
                            (&fixture.origin, &credential),
                        )
                        .await
                        .is_err(),
                    "the original check must still reject a mismatched Delivery after expiry",
                );
                resume.notify_one();
            };
            let (response, ()) = timeout(NORMAL_WAIT, async {
                tokio::join!(report(&check, outcome), across_expiry)
            })
            .await
            .unwrap();
            let response = response.unwrap().error_for_status().unwrap();
            let ack: ReportDeliveryRecoveryResponse =
                decode_proto(&response.bytes().await.unwrap()).unwrap();
            assert_eq!(ack.check_id, check.recovery_check_id);
            let projection = transport.lifecycle.load_run(run).await.unwrap().unwrap();
            assert_eq!(projection.delivery_successor(&delivery), None);
            let next = timeout(NORMAL_WAIT, stream.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(next.action.as_known(), Some(DeliveryAction::CheckRecovery));
            assert_eq!(next.delivery_id, check.delivery_id);
            assert_ne!(next.recovery_check_id, check.recovery_check_id);
            check = next;
        }
        let before = transport.storage.read_run_events(run).await.unwrap();
        let response = report(&check, DeliveryRecoveryOutcome::PayloadTooLarge)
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
            let ready = report(&check, DeliveryRecoveryOutcome::Ready)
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
                .record_delivery_receipt_with_credential(
                    ("node", None),
                    &DeliveryCommand {
                        delivery: &DeliveryId(offer.delivery_id),
                        command_id: "h3-ready-received",
                        occurred_at: now_ms().unwrap(),
                    },
                    None,
                    DeliveryReceiptEvidence::PaneHandoff,
                    None,
                    || Ok(()),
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

#[tokio::test]
async fn a_returned_codex_observation_reopens_a_deferred_task_without_waiting_for_the_timer() {
    task_recovery_after_returned_observation(Restoration::Early).await;
    task_recovery_after_returned_observation(Restoration::AtDeadline).await;
}

#[tokio::test]
async fn a_flapping_window_advances_recovery_only_once_before_the_deadline() {
    task_recovery_after_returned_observation(Restoration::Flapping).await;
}

#[tokio::test]
async fn an_early_check_cannot_adopt_a_window_that_changed_after_selection() {
    task_recovery_after_returned_observation(Restoration::Replaced).await;
}

#[tokio::test]
async fn a_delayed_observation_check_does_not_disconnect_the_worker() {
    task_recovery_after_returned_observation(Restoration::DelayedCheck).await;
}

#[tokio::test]
async fn retirement_pause_during_an_observation_scan_resumes_immediately_after_release() {
    use azami_protocol::{WORKER_RETIREMENT_CAPABILITY, azami::v1::worker_retirement::Action};

    for initial_deferral in [false, true] {
        Fixture::sqlite(async |fixture| {
            let run = RunId("a".into());
            let window = "recipient-window";
            fixture
                .seed_team(&run.0, "owner", "a", "node", Some(window), None)
                .await;
            let generation = "paused-observation-scan";
            let credential = digest("directory-worker");
            connect(
                fixture,
                generation,
                &[
                    azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
                    WORKER_RETIREMENT_CAPABILITY,
                ],
            )
            .await;
            let transport = &fixture.transport;
            let connections = &transport.connections;
            let observe = async |sequence, session: Option<&str>| {
                fixture
                    .rpc("WorkerService/ReportObservations", "directory-worker")
                    .body(
                        encode_proto(&ReportObservationsRequest {
                            connection_generation: generation.into(),
                            sequence,
                            report: Some(report_observations_request::Report::Snapshot(Box::new(
                                ObservationSnapshot {
                                    panes: vec![ObservedPane {
                                        pane_id: "a".into(),
                                        window_id: Some(window.into()),
                                        session: session
                                            .map(|session| ObservedSession {
                                                session_id: session.into(),
                                                agent_runtime_id: Some("codex".into()),
                                                ..Default::default()
                                            })
                                            .into(),
                                        ..Default::default()
                                    }],
                                    ..Default::default()
                                },
                            ))),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
            };

            let mut source = principal(&run);
            source.binding.window_id = Some(window.into());
            let initial_reason = if initial_deferral {
                observe(2, None).await;
                DeliveryDeferralReason::ObservationUnavailable
            } else {
                observe(2, Some("a")).await;
                DeliveryDeferralReason::WorkerUnavailable
            };
            transport
                .lifecycle
                .create_task_with_fenced_delivery_ordered(
                    &RunCommand {
                        run: &run,
                        command_id: "pause-race",
                        occurred_at: now_ms().unwrap(),
                    },
                    &source,
                    Task {
                        id: TaskId("task:pause-race".into()),
                        member: MemberId("leader".into()),
                        summary: "Task reoffered after RetirementPause releases".into(),
                        touching: vec![],
                        acceptance: vec!["One result".into()],
                    },
                    azami_storage::TaskOfferChecks::default(),
                    |_, _| Err(initial_reason),
                )
                .await
                .unwrap();

            let clock = Instant::now();
            let set_clock = |seconds| {
                *connections.recovery_clock.lock().unwrap() =
                    Some(clock + Duration::from_secs(seconds));
            };
            set_clock(0);
            let _subscription = connections.subscribe("node", generation).unwrap();
            let mut step = connections.step_deferred_recovery(
                Arc::clone(&transport.storage),
                Arc::clone(&transport.lifecycle),
                generation,
            );

            if !initial_deferral {
                assert!(step().await.unwrap().is_none());
                set_clock(1);
                let first = step().await.unwrap().expect("initial scheduled check");
                assert_eq!(first.action.as_known(), Some(DeliveryAction::CheckRecovery));
                let sequence = transport
                    .storage
                    .delivery_registration_sequence(&DeliveryId(first.delivery_id.clone()))
                    .await
                    .unwrap()
                    .unwrap();
                let destination = SeatBinding {
                    window_id: Some(window.into()),
                    node_id: "node".into(),
                    pane_id: "a".into(),
                    session_id: "a".into(),
                };
                connections
                    .complete_recovery_check(
                        &transport.storage,
                        "node",
                        (generation, &first.recovery_check_id, &first.delivery_id),
                        azami_formation::DeliveryRecoveryOutcome::ObservationUnavailable,
                        (&fixture.origin, &credential),
                    )
                    .await
                    .unwrap();
                // Simulate a fresh recovery stream discovering the startup observation hint.
                step = connections.step_deferred_recovery(
                    Arc::clone(&transport.storage),
                    Arc::clone(&transport.lifecycle),
                    generation,
                );
                connections.wake_observation_task_recovery(&destination, sequence);
            } else {
                // Record the initial observation wait and consume next_first_check
                // while the destination is still absent.
                assert!(step().await.unwrap().is_none());
                set_clock(1);
                assert!(step().await.unwrap().is_none());
                observe(3, Some("a")).await;
            }

            let scanned = Arc::new(tokio::sync::Notify::new());
            let resume = Arc::new(tokio::sync::Notify::new());
            *connections.deferred_page_pause.lock().unwrap() =
                Some((Arc::clone(&scanned), Arc::clone(&resume)));

            let (during_pause, ()) = timeout(Duration::from_secs(5), async {
                tokio::join!(step(), async {
                    scanned.notified().await;
                    connections
                        .update_retirement("node", generation, "switch", Action::Pause)
                        .unwrap();
                    resume.notify_one();
                })
            })
            .await
            .expect("paused observation scan timed out");
            assert!(
                during_pause.unwrap().is_none(),
                "RetirementPause must withhold recovery offers while active"
            );

            connections
                .update_retirement("node", generation, "switch", Action::Release)
                .unwrap();
            let reads_before_release = connections
                .deferred_page_reads
                .load(std::sync::atomic::Ordering::Relaxed);
            let reoffered = timeout(Duration::from_secs(5), step())
                .await
                .expect("post-release recovery step timed out")
                .unwrap()
                .unwrap_or_else(|| {
                    panic!(
                        "releasing RetirementPause stalled observation recovery (initial_deferral={initial_deferral})"
                    )
                });
            assert_eq!(
                reoffered.action.as_known(),
                Some(DeliveryAction::CheckRecovery)
            );
            assert_eq!(
                connections
                    .deferred_page_reads
                    .load(std::sync::atomic::Ordering::Relaxed)
                    - reads_before_release,
                1,
                "post-release recovery must resume directly from the saved observation position"
            );
        })
        .await;
    }
}

#[derive(Clone, Copy)]
enum Restoration {
    Early,
    AtDeadline,
    Flapping,
    Replaced,
    DelayedCheck,
}

#[tokio::test]
async fn correcting_the_recorded_window_continues_its_waiting_task() {
    Fixture::sqlite(async |fixture| corrected_window_continues_task(fixture, false).await).await;
}

#[tokio::test]
async fn a_coordinator_move_to_its_current_window_continues_its_waiting_task() {
    Fixture::sqlite(async |fixture| corrected_window_continues_task(fixture, true).await).await;
}

async fn corrected_window_continues_task(fixture: &Fixture, own_window: bool) {
    let seat = "run:corrected-window";
    let run = RunId(seat.into());
    let generation = "corrected-window";
    let credential = digest("directory-worker");
    fixture.seed(&run.0, "owner").await;
    connect(
        fixture,
        generation,
        &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
    )
    .await;
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let observe = |sequence, window: &str, session: Option<&str>| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: seat.into(),
                                window_id: Some(window.into()),
                                session: session
                                    .map(|session| ObservedSession {
                                        session_id: session.into(),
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
    // The coordinator names the pane and conversation that already hold the seat.
    let correct = async |command: &str, window: &str| {
        let placed = transport.storage.read_run_latest_sequence(&run).await;
        if own_window {
            fixture
                .rpc("WorkerService/MoveCoordinator", "directory-worker")
                .body(
                    encode_proto(&azami_protocol::azami::v1::MoveCoordinatorRequest {
                        team_id: run.0.clone(),
                        member_id: "leader".into(),
                        pane_id: seat.into(),
                        session_id: seat.into(),
                        command_id: command.into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        } else {
            transport
                .execute_rebind(
                    azami_protocol::azami::v1::RebindMember {
                        team_id: run.0.clone(),
                        member_id: "leader".into(),
                        target: seat.into(),
                        command_id: command.into(),
                        ..Default::default()
                    },
                    azami_storage::RebindAuthority::Owner("owner"),
                )
                .await
                .unwrap();
        }
        let seats = transport.storage.direct_seats_for_team(&run).await.unwrap();
        assert_eq!(seats["leader"].2.as_deref(), Some(window));
        let current = transport.storage.read_run_latest_sequence(&run).await;
        assert_eq!(current.unwrap(), placed.unwrap());
    };
    observe(2, "first-window", Some(seat));
    correct("record-first", "first-window").await;
    observe(3, "first-window", None);

    let mut stream = transport
        .subscribe_node_deliveries(
            "node",
            generation,
            (&fixture.origin, credential),
            NORMAL_WAIT,
        )
        .unwrap();
    transport
        .lifecycle
        .create_task_with_fenced_delivery_ordered(
            &RunCommand {
                run: &run,
                command_id: "waiting",
                occurred_at: now_ms().unwrap(),
            },
            &RunPrincipal {
                binding: SeatBinding {
                    node_id: "node".into(),
                    pane_id: seat.into(),
                    session_id: seat.into(),
                    window_id: None,
                },
                ..principal(&run)
            },
            Task {
                id: TaskId("task:waiting".into()),
                member: MemberId("leader".into()),
                summary: "Continue in the reopened window".into(),
                touching: vec![],
                acceptance: vec!["One result".into()],
            },
            azami_storage::TaskOfferChecks::default(),
            |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
        )
        .await
        .unwrap();
    observe(4, "reopened-window", Some(seat));
    correct("record-reopened", "reopened-window").await;

    let mut handoff = None;
    while handoff.is_none() {
        let offer = timeout(NORMAL_WAIT, stream.next())
            .await
            .expect("the Task must continue after its window is corrected")
            .unwrap()
            .unwrap();
        if offer.action.as_known() == Some(DeliveryAction::CheckRecovery) {
            connections
                .complete_recovery_check(
                    &transport.storage,
                    "node",
                    (generation, &offer.recovery_check_id, &offer.delivery_id),
                    azami_formation::DeliveryRecoveryOutcome::Ready,
                    (&fixture.origin, &credential),
                )
                .await
                .unwrap();
        } else {
            handoff = Some(offer);
        }
    }
    let handoff = handoff.unwrap();
    assert_eq!(
        handoff.action.as_known(),
        Some(DeliveryAction::FencedHandOff)
    );
    assert_eq!(handoff.pane_id, seat);
    assert_eq!(handoff.expected_session_id, seat);
    assert_eq!(handoff.message.body, "Continue in the reopened window");
    assert_recovery_parked(connections, &mut stream).await;
}

async fn task_recovery_after_returned_observation(restoration: Restoration) {
    Fixture::sqlite(async |fixture| {
        let restore_at_due = matches!(restoration, Restoration::AtDeadline);
        let run = RunId("a".into());
        let window = "recipient-window";
        fixture.seed_team(&run.0, "owner", "a", "node", Some(window), None).await;
        let generation = "returned-observation";
        let credential = digest("directory-worker");
        connect(fixture, generation, &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY]).await;
        let transport = &fixture.transport;
        let connections = &transport.connections;
        let observe = async |sequence, window: &str, session: Option<&str>, continuity_only| {
            fixture.rpc("WorkerService/ReportObservations", "directory-worker")
                .body(encode_proto(&ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: "a".into(),
                            window_id: Some(window.into()),
                            session: session.map(|session| ObservedSession {
                                session_id: session.into(),
                                agent_runtime_id: Some("codex".into()),
                                continuity_only,
                                ..Default::default()
                            }).into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }))),
                    ..Default::default()
                }).unwrap())
                .send().await.unwrap().error_for_status().unwrap();
        };
        observe(2, window, Some("a"), false).await;
        let summary = "A Task offered after the same conversation returns";
        let mut source = principal(&run);
        source.binding.window_id = Some(window.into());
        transport
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand { run: &run, command_id: "recovery", occurred_at: now_ms().unwrap() },
                &source,
                Task {
                    id: TaskId("task:recovery".into()),
                    member: MemberId("leader".into()),
                    summary: summary.into(),
                    touching: vec![],
                    acceptance: vec!["One result".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                // Begin on the scheduled path. The first check supplies the
                // observation refusal these tests are exercising.
                |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
            )
            .await
            .unwrap();
        let clock = Instant::now();
        let set_clock = |seconds| {
            *connections.recovery_clock.lock().unwrap() = Some(clock + Duration::from_secs(seconds));
        };
        let read = async |stream: &mut ServiceStream<Delivery>| {
            timeout(NORMAL_WAIT, stream.next()).await.unwrap().unwrap().unwrap()
        };
        set_clock(0);
        let mut stream = transport
            .subscribe_node_deliveries("node", generation, (&fixture.origin, credential), NORMAL_WAIT)
            .unwrap();
        connections.wait_for_scheduled_recovery(&mut stream, "delivery:recovery", NORMAL_WAIT).await;
        set_clock(1);
        connections.wake_delivery_recovery("node", Some(generation));
        let before = read(&mut stream).await;
        assert_eq!(before.action.as_known(), Some(DeliveryAction::CheckRecovery));
        let report = async |check: &azami_protocol::azami::v1::Delivery, outcome| {
            connections
                .complete_recovery_check(
                    &transport.storage,
                    "node",
                    (generation, &check.recovery_check_id, &check.delivery_id),
                    outcome,
                    (&fixture.origin, &credential),
                )
                .await
        };
        let delayed = matches!(restoration, Restoration::DelayedCheck);
        if delayed {
            // The Worker is still observing for the read-only check when the
            // stream loses sight of the destination. The timeout arrives last.
            set_clock(2);
            observe(3, window, None, false).await;
        }
        report(&before, azami_formation::DeliveryRecoveryOutcome::ObservationUnavailable)
            .await
            .expect("a timed-out observation check must leave the generation usable");
        assert!(connections.capabilities("node", generation).is_ok());

        // Poll the stream to its next idle boundary without advancing its clock.
        let scan = async |stream: &mut ServiceStream<Delivery>| {
            let idle = connections.recovery_scan_idle.notified();
            tokio::pin!(idle);
            idle.as_mut().enable();
            tokio::select! {
                offer = stream.next() => Some(offer.unwrap().unwrap()),
                result = timeout(NORMAL_WAIT, &mut idle) => {
                    result.expect("the scan triggered by the observation must settle");
                    None
                }
            }
        };
        if !delayed {
            observe(3, window, None, false).await;
        }
        assert!(scan(&mut stream).await.is_none());
        if restore_at_due {
            set_clock(4);
            connections.wake_delivery_recovery("node", Some(generation));
            assert!(scan(&mut stream).await.is_none(), "the timer fired without a verified destination");
        } else {
            observe(4, "another-window", Some("a"), false).await;
            assert!(scan(&mut stream).await.is_none(), "a different window accelerated recovery");
            observe(5, window, Some("different-session"), false).await;
            assert!(scan(&mut stream).await.is_none(), "a different conversation accelerated recovery");
        }
        let replacement = matches!(restoration, Restoration::Replaced).then(|| {
            let selected = Arc::new(tokio::sync::Notify::new());
            let resume = Arc::new(tokio::sync::Notify::new());
            *connections.recovery_selection_pause.lock().unwrap() = Some((Arc::clone(&selected), Arc::clone(&resume)));
            (selected, resume)
        });
        let returned = std::time::Instant::now();
        observe(if restore_at_due { 4 } else { 6 }, window, Some("a"), false).await;
        if let Some((selected, resume)) = replacement {
            timeout(NORMAL_WAIT, selected.notified()).await.unwrap();
            observe(7, "different-window-at-offer", Some("a"), false).await;
            resume.notify_one();
            let changed = read(&mut stream).await;
            assert_eq!(changed.action.as_known(), Some(DeliveryAction::CheckRecovery));
            report(&changed, azami_formation::DeliveryRecoveryOutcome::Ready)
                .await
                .expect("stale readiness must not close the current generation");
            assert!(scan(&mut stream).await.is_none(), "a read-only check adopted the replacement window");
            assert!(!transport.storage.read_run_events(&run).await.unwrap().iter().any(|event|
                matches!(&event.entry.event.transition, RunTransition::RegisterDeliverySuccessor { .. })));
            observe(8, window, Some("a"), false).await;
            let recheck = read(&mut stream).await;
            assert_eq!(recheck.action.as_known(), Some(DeliveryAction::CheckRecovery));
            assert_ne!(recheck.recovery_check_id, changed.recovery_check_id);
            report(&recheck, azami_formation::DeliveryRecoveryOutcome::Ready).await.unwrap();
            assert_eq!(read(&mut stream).await.action.as_known(), Some(DeliveryAction::FencedHandOff));
            return;
        }
        let immediate = timeout(NORMAL_WAIT, stream.next())
            .await
            .ok()
            .map(|offer| offer.unwrap().unwrap());
        let immediate_retry = immediate.is_some();
        if delayed {
            assert!(immediate_retry, "the returned observation must wake the original Task");
        }

        let mut after = match immediate {
            Some(check) => check,
            None => {
                assert!(connections.recovery_next_retry(&before.delivery_id).is_some());
                set_clock(3);
                connections.wake_delivery_recovery("node", Some(generation));
                read(&mut stream).await
            }
        };
        assert_ne!(after.recovery_check_id, before.recovery_check_id);
        if matches!(restoration, Restoration::Flapping) {
            assert!(immediate_retry);
            report(&after, azami_formation::DeliveryRecoveryOutcome::ObservationUnavailable).await.unwrap();
            observe(7, window, None, false).await;
            assert!(scan(&mut stream).await.is_none());
            observe(8, window, Some("a"), false).await;
            for _ in 0..2 {
                connections.wake_delivery_recovery("node", Some(generation));
                assert!(scan(&mut stream).await.is_none(), "the same Delivery advanced twice before its deadline");
            }
            assert!(timeout(Duration::from_millis(500), stream.next()).await.is_err(), "the same Delivery advanced twice before its deadline");
            set_clock(3);
            connections.wake_delivery_recovery("node", Some(generation));
            after = read(&mut stream).await;
        }
        report(&after, azami_formation::DeliveryRecoveryOutcome::Ready).await.unwrap();
        let handoff = read(&mut stream).await;
        assert_eq!(handoff.action.as_known(), Some(DeliveryAction::FencedHandOff));
        assert_eq!(handoff.expected_session_id, "a");
        assert_eq!(handoff.message.body, summary);
        assert_eq!(
            transport.storage.read_run_events(&run).await.unwrap().iter().filter(|event|
                matches!(&event.entry.event.transition, RunTransition::RegisterDeliverySuccessor { predecessor, .. }
                    if predecessor.0 == before.delivery_id)).count(),
            1,
        );
        assert_recovery_parked(connections, &mut stream).await;
        if matches!(restoration, Restoration::Early) {
            use azami_protocol::azami::v1::{
                BeginDeliveryInputRequest, BindDeliverySessionRequest, BindDeliverySessionResponse,
                DeliveryReceipt, ReceiptSource, ReceiptStage, RecordDeliveryReceiptRequest,
            };

            let bind = fixture.rpc("WorkerService/BindDeliverySession", "directory-worker")
                .body(encode_proto(&BindDeliverySessionRequest {
                    command_id: "rotation-bind".into(),
                    delivery_id: handoff.delivery_id.clone(),
                    session_id: "a".into(),
                    native_session_id: Some("a".into()),
                    token_digest: vec![7; 32],
                    connection_generation: generation.into(),
                    ..Default::default()
                }).unwrap())
                .send().await.unwrap().error_for_status().unwrap();
            let bound: BindDeliverySessionResponse = decode_proto(&bind.bytes().await.unwrap()).unwrap();
            fixture.rpc("WorkerService/BeginDeliveryInput", "directory-worker")
                .body(encode_proto(&BeginDeliveryInputRequest {
                    delivery_id: handoff.delivery_id.clone(),
                    expected_session_id: "a".into(),
                    connection_generation: generation.into(),
                    bind_event_id: bound.event_id,
                    ..Default::default()
                }).unwrap())
                .send().await.unwrap().error_for_status().unwrap();

            // Losing readiness for the same window does not revoke an admitted input.
            observe(9, window, Some("a"), true).await;
            for _ in 0..2 {
                fixture.rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
                    .body(encode_proto(&RecordDeliveryReceiptRequest {
                        command_id: "rotation-handoff".into(),
                        receipt: DeliveryReceipt {
                            delivery_id: handoff.delivery_id.clone(),
                            stage: ReceiptStage::Received.into(),
                            source: ReceiptSource::Worker.into(),
                            ..Default::default()
                        }.into(),
                        connection_generation: Some(generation.into()),
                        ..Default::default()
                    }).unwrap())
                    .send().await.unwrap().error_for_status().unwrap();
            }
            let delivery = DeliveryId(handoff.delivery_id.clone());
            let current = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
            assert_eq!(current.delivery_receipts(&delivery).len(), 1);

            observe(10, window, Some("a"), false).await;
            assert!(scan(&mut stream).await.is_none(), "a completed input was offered again");
        }
        eprintln!("job {:?}: {}ms wall after return, delayed by {}ms of recovery clock",
            handoff.delivery_id, returned.elapsed().as_millis(), if immediate_retry { 0 } else { 2000 });
        assert!(immediate_retry, "returning observation woke the stream, but the Task waited for the existing retry timer");
    }).await;
}

#[tokio::test]
async fn unrelated_observations_do_not_starve_the_next_recovery_page() {
    Fixture::sqlite(async |fixture| {
        let generation = "task-recovery-pages";
        let credential = digest("directory-worker");
        let transport = &fixture.transport;
        let connections = &transport.connections;
        let a = RunId("a".into());
        let b = RunId("b".into());
        fixture.seed(&a.0, "owner").await;
        fixture.seed(&b.0, "owner").await;
        connect(
            fixture,
            generation,
            &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
        )
        .await;
        let observe = async |sequence| {
            let pane = |id: &str, window: String| ObservedPane {
                pane_id: id.into(),
                window_id: Some(window),
                session: ObservedSession {
                    session_id: id.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            };
            fixture
                .rpc("WorkerService/ReportObservations", "directory-worker")
                .body(
                    encode_proto(&ReportObservationsRequest {
                        connection_generation: generation.into(),
                        sequence,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes: vec![
                                    pane("b", "b-window".into()),
                                    pane("unrelated", format!("unrelated-{sequence}")),
                                ],
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        };
        observe(2).await;
        for index in 1..=33 {
            let (run, deferral) = if index == 33 {
                (&b, DeliveryDeferralReason::WorkerQueueFull)
            } else {
                (&a, DeliveryDeferralReason::ObservationUnavailable)
            };
            let mut source = principal(run);
            source.binding.pane_id.clone_from(&run.0);
            source.binding.session_id.clone_from(&run.0);
            let command = format!("page-{index}");
            transport
                .lifecycle
                .create_task_with_fenced_delivery_ordered(
                    &RunCommand {
                        run,
                        command_id: &command,
                        occurred_at: now_ms().unwrap(),
                    },
                    &source,
                    Task {
                        id: TaskId(format!("task:{command}")),
                        member: MemberId("leader".into()),
                        summary: command.clone(),
                        touching: vec![],
                        acceptance: vec![],
                    },
                    azami_storage::TaskOfferChecks::default(),
                    |_, _| Err(deferral),
                )
                .await
                .unwrap();
        }
        let _subscription = connections.subscribe("node", generation).unwrap();
        *connections.recovery_clock.lock().unwrap() = Some(Instant::now());
        let mut step = connections.step_deferred_recovery(
            Arc::clone(&transport.storage),
            Arc::clone(&transport.lifecycle),
            generation,
        );
        assert!(
            step().await.unwrap().is_none(),
            "the first page only schedules its Tasks"
        );
        let mut next = None;
        for sequence in 3..=5 {
            observe(sequence).await;
            next = step().await.unwrap();
            if next.is_some() {
                break;
            }
        }
        let check = next.expect("unrelated observations starved the 33rd Task");
        assert_eq!(check.delivery_id, "delivery:page-33");
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        connections
            .complete_recovery_check(
                &transport.storage,
                "node",
                (generation, &check.recovery_check_id, &check.delivery_id),
                azami_formation::DeliveryRecoveryOutcome::Ready,
                (&fixture.origin, &credential),
            )
            .await
            .unwrap();
        let handoff = step().await.unwrap().unwrap();
        assert_eq!(
            handoff.action.as_known(),
            Some(DeliveryAction::FencedHandOff)
        );
        assert_eq!(handoff.message.body, "page-33");
    })
    .await;
}

#[tokio::test]
async fn deferred_observations_do_not_wrap_the_completed_registration_history() {
    Fixture::sqlite(async |fixture| {
        recovery_cursor_fixture(
            fixture,
            recovery_history_size(),
            split_recovery_pages(),
            None,
        )
        .await
    })
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_deferred_observations_do_not_wrap_the_completed_registration_history() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| {
            recovery_cursor_fixture(
                fixture,
                recovery_history_size(),
                split_recovery_pages(),
                None,
            )
            .await
        })
        .await;
}

fn recovery_history_size() -> usize {
    if std::env::var_os("AZAMI_FULL_RECOVERY_CURSOR_TRIAL").is_some() {
        4_762
    } else {
        90
    }
}

fn split_recovery_pages() -> bool {
    std::env::var_os("AZAMI_SPLIT_RECOVERY_CURSOR_PAGES").is_some()
}

#[tokio::test]
async fn a_cancelled_observation_wait_does_not_rewind_later_ready_tasks() {
    Fixture::sqlite(async |fixture| {
        recovery_cursor_fixture(fixture, 64, false, Some(ObservationInterruption::Cancelled)).await
    })
    .await;
}

#[tokio::test]
async fn unanswered_observation_recovery_check_keeps_its_registration_position() {
    verify_unanswered_observation(1, false).await;
}

#[tokio::test]
async fn repeated_unanswered_observation_checks_keep_their_registration_position() {
    verify_unanswered_observation(3, false).await;
}

#[tokio::test]
async fn unanswered_observation_check_keeps_waiting_when_the_window_disappears_again() {
    verify_unanswered_observation(1, true).await;
}

async fn verify_unanswered_observation(attempts: u32, disappears: bool) {
    Fixture::sqlite(async |fixture| {
        seed_completed_registrations(fixture, 0, 96).await;
        let run = RunId("a".into());
        fixture.seed("a", "owner").await;
        let transport = &fixture.transport;
        let connections = &transport.connections;
        let generation = "unanswered-observation";
        connect(
            fixture,
            generation,
            &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
        )
        .await;
        let _subscription = connections.subscribe("node", generation).unwrap();
        fixture.observe_generation(generation, 2, "a", true).await;
        let created = crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            connections,
            principal(&run),
            CreateAssignmentRequest {
                run_id: run.0,
                command_id: "unanswered-observation".into(),
                member_id: "leader".into(),
                summary: "Find the original Task without reading historical pages".into(),
                acceptance_criteria: vec!["Receive the original Task once".into()],
                ..Default::default()
            },
            None,
            Some(transport),
        )
        .await
        .unwrap();
        assert_eq!(
            created.body.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::Deferred)
        );
        let clock = Instant::now();
        *connections.recovery_clock.lock().unwrap() = Some(clock);
        let mut step = connections.step_deferred_recovery(
            Arc::clone(&transport.storage),
            Arc::clone(&transport.lifecycle),
            generation,
        );
        assert!(step().await.unwrap().is_none());
        fixture.observe_generation(generation, 3, "a", false).await;
        let mut check = step()
            .await
            .unwrap()
            .expect("the observation wake must find the Task");
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert_eq!(check.delivery_id, "delivery:unanswered-observation");
        let before_expiry = transport
            .storage
            .read_run_events(&RunId("a".into()))
            .await
            .unwrap();
        for attempt in 1..=attempts {
            if disappears {
                fixture.observe_generation(generation, 4, "a", true).await;
            }
            *connections.recovery_clock.lock().unwrap() =
                Some(clock + (NORMAL_WAIT + Duration::from_secs(1)) * attempt);
            assert!(
                step().await.unwrap().is_none(),
                "the expiry pass must let other work go first"
            );
            if disappears {
                fixture.observe_generation(generation, 5, "a", false).await;
            }
            let retry = step()
                .await
                .unwrap()
                .expect("expiry must retry the original check without scanning unrelated history");
            assert_eq!(retry.action.as_known(), Some(DeliveryAction::CheckRecovery));
            assert_eq!(retry.delivery_id, check.delivery_id);
            assert_ne!(retry.recovery_check_id, check.recovery_check_id);
            check = retry;
        }
        assert_eq!(
            transport
                .storage
                .read_run_events(&RunId("a".into()))
                .await
                .unwrap(),
            before_expiry,
            "expiring a read-only check must not write a successor"
        );
    })
    .await;
}

#[tokio::test]
async fn unanswered_observation_checks_do_not_starve_another_window() {
    Fixture::sqlite(async |fixture| verify_recovery_after_unanswered_check(fixture, true).await)
        .await;
}

#[tokio::test]
async fn unanswered_observation_checks_do_not_starve_the_regular_scan() {
    Fixture::sqlite(async |fixture| verify_recovery_after_unanswered_check(fixture, false).await)
        .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_unanswered_observation_checks_do_not_starve_ready_work() {
    for restored_peer in [true, false] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        Fixture::with_database(database.url())
            .await
            .run(async |fixture| {
                verify_recovery_after_unanswered_check(fixture, restored_peer).await
            })
            .await;
    }
}

async fn verify_recovery_after_unanswered_check(fixture: &Fixture, restored_peer: bool) {
    use azami_formation::DeliveryDeferralReason as Reason;

    if restored_peer {
        seed_completed_registrations(fixture, 0, 96).await;
    }
    for run in ["a", "b"] {
        fixture.seed(run, "owner").await;
    }
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let generation = "recovery-fairness";
    connect(
        fixture,
        generation,
        &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
    )
    .await;
    let _subscription = connections.subscribe("node", generation).unwrap();
    fixture.observe_generation(generation, 2, "a", true).await;
    let issue = async |run: &str, command: &str, reason| {
        let run = RunId(run.into());
        let mut source = principal(&run);
        source.binding.pane_id.clone_from(&run.0);
        source.binding.session_id.clone_from(&run.0);
        let binding = source.binding.clone();
        transport
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run: &run,
                    command_id: command,
                    occurred_at: now_ms().unwrap(),
                },
                &source,
                Task {
                    id: TaskId(format!("task:{command}")),
                    member: MemberId("leader".into()),
                    summary: command.into(),
                    touching: vec![],
                    acceptance: vec![],
                },
                azami_storage::TaskOfferChecks::default(),
                |_, _| Err(reason),
            )
            .await
            .unwrap();
        if reason == Reason::ObservationUnavailable {
            let position = transport
                .storage
                .delivery_registration_sequence(&DeliveryId(format!("delivery:{command}")))
                .await
                .unwrap()
                .unwrap();
            connections.wake_observation_task_recovery(&binding, position);
        }
    };
    issue("a", "unanswered", Reason::ObservationUnavailable).await;
    issue("a", "same-window", Reason::ObservationUnavailable).await;
    let clock = Instant::now();
    *connections.recovery_clock.lock().unwrap() = Some(clock);
    let mut step = connections.step_deferred_recovery(
        Arc::clone(&transport.storage),
        Arc::clone(&transport.lifecycle),
        generation,
    );
    if restored_peer {
        issue("b", "peer", Reason::ObservationUnavailable).await;
    }
    connections
        .report_observations(
            "node",
            ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence: 3,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: ["a", "b"]
                            .map(|pane| ObservedPane {
                                pane_id: pane.into(),
                                session: ObservedSession {
                                    session_id: pane.into(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            })
                            .into(),
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();
    let unanswered = step().await.unwrap().unwrap();
    assert_eq!(unanswered.delivery_id, "delivery:unanswered");
    assert_eq!(
        unanswered.action.as_known(),
        Some(DeliveryAction::CheckRecovery)
    );
    if !restored_peer {
        issue("b", "peer", Reason::WorkerQueueFull).await;
    }
    let before_expiry = transport
        .storage
        .read_run_events(&RunId("a".into()))
        .await
        .unwrap();

    *connections.recovery_clock.lock().unwrap() = Some(clock + NORMAL_WAIT);
    let peer = step()
        .await
        .unwrap()
        .expect("another window must progress at expiry");
    assert_eq!(peer.delivery_id, "delivery:peer");
    assert_eq!(peer.action.as_known(), Some(DeliveryAction::CheckRecovery));
    let ready = async |check: &azami_protocol::azami::v1::Delivery| {
        connections
            .complete_recovery_check(
                &transport.storage,
                "node",
                (generation, &check.recovery_check_id, &check.delivery_id),
                azami_formation::DeliveryRecoveryOutcome::Ready,
                (&fixture.origin, &digest("directory-worker")),
            )
            .await
            .unwrap()
    };
    assert!(ready(&unanswered).await.is_none());
    assert_eq!(
        transport
            .storage
            .read_run_events(&RunId("a".into()))
            .await
            .unwrap(),
        before_expiry,
        "a late read-only reply cannot authorize input"
    );
    ready(&peer).await;
    let handoff = step().await.unwrap().unwrap();
    assert_eq!(handoff.assignment_id, "task:peer");
    assert_eq!(
        handoff.action.as_known(),
        Some(DeliveryAction::FencedHandOff)
    );
    let settled = transport
        .storage
        .read_run_events(&RunId("b".into()))
        .await
        .unwrap();
    assert!(ready(&peer).await.is_none());
    assert_eq!(
        transport
            .storage
            .read_run_events(&RunId("b".into()))
            .await
            .unwrap(),
        settled,
        "a duplicate read-only reply cannot authorize another handoff"
    );
    let retry = step()
        .await
        .unwrap()
        .expect("the unanswered Task must keep its position");
    assert_eq!(retry.delivery_id, unanswered.delivery_id);
    assert_eq!(retry.action.as_known(), Some(DeliveryAction::CheckRecovery));
    assert_ne!(retry.recovery_check_id, unanswered.recovery_check_id);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ObservationInterruption {
    Cancelled,
    Flapping,
}

#[tokio::test]
async fn a_flapping_observation_wait_does_not_starve_later_ready_tasks() {
    Fixture::sqlite(async |fixture| {
        recovery_cursor_fixture(fixture, 64, false, Some(ObservationInterruption::Flapping)).await;
    })
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_stale_observation_positions_do_not_delay_ready_tasks() {
    for interruption in [
        ObservationInterruption::Cancelled,
        ObservationInterruption::Flapping,
    ] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        Fixture::with_database(database.url())
            .await
            .run(async |fixture| {
                recovery_cursor_fixture(fixture, 64, false, Some(interruption)).await;
            })
            .await;
    }
}

async fn recovery_cursor_fixture(
    fixture: &Fixture,
    count: usize,
    split_pages: bool,
    interruption: Option<ObservationInterruption>,
) {
    use std::sync::atomic::Ordering;

    let storage = &fixture.transport.storage;
    let connections = &fixture.transport.connections;
    let generation = "cursor-generation";
    let earlier = if interruption.is_some() {
        0
    } else if split_pages {
        count - 31
    } else {
        count
    };
    seed_completed_registrations(fixture, 0, earlier).await;

    let names = ["page-a", "page-b", "page-c", "page-d"];
    for name in names {
        fixture.seed(name, "owner").await;
    }
    connect(
        fixture,
        generation,
        &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
    )
    .await;
    let _subscription = connections.subscribe("node", generation).unwrap();
    let mut idle_scan = connections.step_deferred_recovery(
        Arc::clone(storage),
        Arc::clone(&fixture.transport.lifecycle),
        generation,
    );
    connections.deferred_page_reads.store(0, Ordering::Relaxed);
    for _ in 0..3 {
        assert!(idle_scan().await.unwrap().is_none());
    }
    let idle_pages = connections.deferred_page_reads.load(Ordering::Relaxed);
    assert_eq!(idle_pages, 3);
    println!("idle_scans=3 pages={idle_pages}");

    let observe = |sequence, names: &[&str]| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: names
                                .iter()
                                .map(|&name| ObservedPane {
                                    pane_id: name.into(),
                                    session: ObservedSession {
                                        session_id: name.into(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                })
                                .collect(),
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    observe(2, &[]);
    let clock = Instant::now();
    *connections.recovery_clock.lock().unwrap() = Some(clock);

    for (position, name) in names.into_iter().enumerate() {
        if split_pages && position == 2 {
            // Put the remaining Tasks beyond the first registration page
            // without introducing an empty page between ready candidates.
            seed_completed_registrations(fixture, earlier, count).await;
        }
        let run = RunId(name.into());
        let mut actor = principal(&run);
        actor.binding.pane_id = name.into();
        actor.binding.session_id = name.into();
        let created = crate::run_commands::create_task_with_authority(
            &fixture.transport.lifecycle,
            connections,
            actor,
            CreateAssignmentRequest {
                run_id: run.0,
                command_id: name.into(),
                member_id: "leader".into(),
                summary: "Resume the deferred Task".into(),
                acceptance_criteria: vec!["Receive the original Task".into()],
                ..Default::default()
            },
            None,
            Some(&fixture.transport),
        )
        .await
        .unwrap()
        .body;
        assert_eq!(
            created.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::Deferred)
        );
        let history = storage.read_run_events(&RunId(name.into())).await.unwrap();
        assert!(history.iter().any(|row| matches!(
            &row.entry.event.transition,
            RunTransition::DeferDelivery {
                generation: None,
                reason: azami_formation::DeliveryDeferralReason::ObservationUnavailable,
                ..
            }
        )));
        if interruption == Some(ObservationInterruption::Cancelled) && position == 0 {
            let run = RunId(name.into());
            let mut actor = principal(&run);
            actor.binding.pane_id = name.into();
            actor.binding.session_id = name.into();
            fixture
                .transport
                .lifecycle
                .cancel_task_with_entry(
                    &RunCommand {
                        run: &run,
                        command_id: "cancel-before-observation-returns",
                        occurred_at: now_ms().unwrap(),
                    },
                    &actor,
                    TaskId(format!("task:{name}")),
                    "No longer needed".into(),
                    None,
                )
                .await
                .unwrap();
            let projection = fixture
                .transport
                .lifecycle
                .load_run(&run)
                .await
                .unwrap()
                .unwrap();
            assert!(
                projection
                    .delivery_recovery_target(&DeliveryId(format!("delivery:{name}")))
                    .is_none()
            );
        }
        if interruption.is_some() && position == 0 {
            seed_completed_registrations(fixture, 0, count).await;
        }
    }

    let mut step = connections.step_deferred_recovery(
        Arc::clone(storage),
        Arc::clone(&fixture.transport.lifecycle),
        generation,
    );
    // Force the post-commit wake to be consumed before the matching Snapshot.
    assert!(step().await.unwrap().is_none());
    let started = std::time::Instant::now();
    observe(3, &names);
    connections.deferred_page_reads.store(0, Ordering::Relaxed);
    let tick = if std::env::var_os("AZAMI_RECOVERY_CURSOR_EXTRA_WAKE").is_some() {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(1)
    };
    let mut ticks = 0_u32;
    let expected = if interruption.is_some() {
        &names[1..]
    } else {
        &names[..]
    };
    let mut offers = Vec::new();
    for scan in 0..((count / 32 + 8) * 8) {
        if interruption == Some(ObservationInterruption::Flapping) {
            // A wakes repeatedly, but is gone when recovery checks the report.
            // The three later Tasks remain ready throughout.
            let sequence = 4 + 2 * scan as u64;
            observe(sequence, &names);
            observe(sequence + 1, expected);
        }
        let Some(offer) = step().await.unwrap() else {
            ticks += 1;
            *connections.recovery_clock.lock().unwrap() = Some(clock + tick * ticks);
            continue;
        };
        if offer.action.as_known() == Some(DeliveryAction::CheckRecovery) {
            connections
                .complete_recovery_check(
                    storage,
                    "node",
                    (generation, &offer.recovery_check_id, &offer.delivery_id),
                    azami_formation::DeliveryRecoveryOutcome::Ready,
                    (&fixture.origin, &digest("directory-worker")),
                )
                .await
                .unwrap();
        } else {
            offers.push(offer.assignment_id.clone());
            println!(
                "offer={} assignment={} pages={} ticks={} logical_ms={} elapsed_us={}",
                offers.len(),
                offer.assignment_id,
                connections.deferred_page_reads.load(Ordering::Relaxed),
                ticks,
                (tick * ticks).as_millis(),
                started.elapsed().as_micros(),
            );
            if offers.len() == expected.len() {
                break;
            }
        }
    }
    assert_eq!(
        ticks, 0,
        "all restored Tasks must be offered with the clock fixed"
    );
    assert_eq!(
        offers,
        expected
            .iter()
            .map(|name| format!("task:{name}"))
            .collect::<Vec<_>>()
    );
    let pages = connections.deferred_page_reads.load(Ordering::Relaxed);
    if interruption.is_some() {
        assert!(pages <= expected.len() + 1);
    } else {
        assert_eq!(pages, expected.len());
    }
    if interruption == Some(ObservationInterruption::Flapping) {
        let run = fixture
            .transport
            .lifecycle
            .load_run(&RunId(names[0].into()))
            .await
            .unwrap()
            .unwrap();
        assert!(
            run.delivery_recovery_target(&DeliveryId(format!("delivery:{}", names[0])))
                .is_some()
        );
    }
}

async fn seed_completed_registrations(fixture: &Fixture, start: usize, end: usize) {
    use azami_storage::{LedgerActor, NewLedgerEvent};

    let storage = &fixture.transport.storage;
    for start in (start..end).step_by(32) {
        let indices = start..end.min(start + 32);
        let history = RunId(format!("completed-{start}"));
        fixture.seed(&history.0, "owner").await;
        let member = MemberId("leader".into());
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: history.0.clone(),
            session_id: history.0.clone(),
            window_id: None,
        };
        let mut entries = Vec::with_capacity(indices.len() * 3);
        for index in indices {
            let task = TaskId(format!("task:history-{index}"));
            let delivery = DeliveryId(format!("delivery:history-{index}"));
            for (event_id, transition) in [
                (
                    format!("issue-history-{index}"),
                    RunTransition::IssueTask {
                        by: member.clone(),
                        task: Task {
                            id: task.clone(),
                            member: member.clone(),
                            summary: "Complete the historical Task".into(),
                            touching: vec![],
                            acceptance: vec!["Close the historical Task".into()],
                        },
                    },
                ),
                (
                    delivery.0.clone(),
                    RunTransition::RegisterDelivery {
                        delivery,
                        task: task.clone(),
                        destination: binding.clone(),
                    },
                ),
                (
                    format!("cancel-history-{index}"),
                    RunTransition::CancelTask {
                        task,
                        reason: "Historical work is complete".into(),
                    },
                ),
            ] {
                entries.push(NewLedgerEvent {
                    event_id,
                    occurred_at: 2,
                    source_at: None,
                    actor: LedgerActor::default(),
                    node_id: Some("node".into()),
                    command_id: None,
                    causation_id: None,
                    event: azami_formation::RunEvent {
                        run: history.clone(),
                        transition,
                    },
                });
            }
        }
        azami_storage::test_fixtures::seed_unkeyed_operator_history(storage, "owner", &entries)
            .await
            .unwrap();
        assert!(
            fixture
                .transport
                .lifecycle
                .load_run(&history)
                .await
                .unwrap()
                .is_some()
        );
    }
}

#[path = "delivery_soak.rs"]
mod soak;

#[tokio::test]
async fn an_observation_wake_survives_waiting_for_an_earlier_cancellation() {
    Fixture::sqlite(async |fixture| verify_observation_order_wait(fixture, false).await).await;
}

#[tokio::test]
async fn a_restored_task_finds_its_earlier_cancellation_past_terminal_pages() {
    Fixture::sqlite(async |fixture| verify_observation_order_wait(fixture, true).await).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_an_observation_wake_survives_waiting_for_an_earlier_cancellation() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| verify_observation_order_wait(fixture, false).await)
        .await;
}

async fn verify_observation_order_wait(fixture: &Fixture, terminal_notices: bool) {
    use azami_protocol::azami::v1::DeliveryPurpose;
    use std::sync::atomic::Ordering;

    seed_completed_registrations(fixture, 0, 512).await;
    if terminal_notices {
        seed_terminal_cancellations(fixture).await;
    }
    let run = RunId("a".into());
    let other = RunId("b".into());
    fixture.seed(&run.0, "owner").await;
    fixture.seed(&other.0, "owner").await;
    let generation = "ordered-observation";
    connect(
        fixture,
        generation,
        &[
            azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
            azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY,
        ],
    )
    .await;
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let _subscription = connections.subscribe("node", generation).unwrap();
    let clock = Instant::now();
    *connections.recovery_clock.lock().unwrap() = Some(clock);
    let observe = |sequence, panes: &[&str]| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: panes
                                .iter()
                                .map(|pane| ObservedPane {
                                    pane_id: (*pane).into(),
                                    session: ObservedSession {
                                        session_id: (*pane).into(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                })
                                .collect(),
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    observe(2, &[]);
    let issue = async |run: &RunId, command: &str| {
        let mut actor = principal(run);
        actor.binding.pane_id.clone_from(&run.0);
        actor.binding.session_id.clone_from(&run.0);
        let response = crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            connections,
            actor,
            CreateAssignmentRequest {
                run_id: run.0.clone(),
                command_id: command.into(),
                member_id: "leader".into(),
                summary: command.into(),
                acceptance_criteria: vec!["Receive the Task once".into()],
                ..Default::default()
            },
            None,
            Some(transport),
        )
        .await
        .unwrap()
        .body;
        assert_eq!(
            response.delivery_deferral_reason.as_known(),
            Some(azami_protocol::azami::v1::DeliveryDeferralReason::ObservationUnavailable)
        );
    };
    issue(&run, "earlier").await;
    transport
        .lifecycle
        .cancel_task_with_entry(
            &RunCommand {
                run: &run,
                command_id: "close-earlier",
                occurred_at: now_ms().unwrap(),
            },
            &principal(&run),
            TaskId("task:earlier".into()),
            "Use the next Task.".into(),
            None,
        )
        .await
        .unwrap();
    issue(&run, "later").await;
    if terminal_notices {
        observe(3, &["a"]);
        let mut recovery = connections.recover_deliveries(
            Arc::clone(&transport.storage),
            Arc::clone(&transport.lifecycle),
            "node".into(),
            generation.into(),
            (fixture.origin.clone(), digest("directory-worker")),
            NORMAL_WAIT,
        );
        let scan_idle = connections.recovery_scan_idle.notified();
        let first = tokio::select! {
            result = recovery.next() => result.unwrap().unwrap(),
            () = scan_idle => panic!("the earlier cancellation must not wait for the history scan"),
        };
        assert_eq!(
            first.purpose.as_known(),
            Some(DeliveryPurpose::TaskCancellation)
        );
        assert_eq!(first.assignment_id, "task:earlier");
        connections.finish_task_publication("node", generation, &DeliveryId(first.delivery_id));
        let next = timeout(NORMAL_WAIT, recovery.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(next.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert_eq!(next.assignment_id, "task:later");
        assert_eq!(*connections.recovery_clock.lock().unwrap(), Some(clock));
        return;
    }
    issue(&other, "other-window").await;

    let mut step = connections.step_deferred_recovery(
        Arc::clone(&transport.storage),
        Arc::clone(&transport.lifecycle),
        generation,
    );
    assert!(step().await.unwrap().is_none());
    observe(3, &["a", "b"]);
    let digest = digest("directory-worker");
    let mut recovery = connections.recover_deliveries(
        Arc::clone(&transport.storage),
        Arc::clone(&transport.lifecycle),
        "node".into(),
        generation.into(),
        (fixture.origin.clone(), digest),
        NORMAL_WAIT,
    );
    let notice = timeout(NORMAL_WAIT, recovery.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        notice.purpose.as_known(),
        Some(DeliveryPurpose::TaskCancellation)
    );
    assert_eq!(notice.assignment_id, "task:earlier");
    let other_check = step().await.unwrap().expect("another window can proceed");
    assert_eq!(other_check.assignment_id, "task:other-window");
    connections
        .complete_recovery_check(
            &transport.storage,
            "node",
            (
                generation,
                &other_check.recovery_check_id,
                &other_check.delivery_id,
            ),
            azami_formation::DeliveryRecoveryOutcome::Ready,
            (&fixture.origin, &digest),
        )
        .await
        .unwrap();
    assert_eq!(
        step().await.unwrap().unwrap().assignment_id,
        "task:other-window"
    );
    assert!(
        step().await.unwrap().is_none(),
        "the earlier notice still owns the order"
    );
    let reads = connections.deferred_page_reads.load(Ordering::Relaxed);
    for _ in 0..3 {
        assert!(step().await.unwrap().is_none());
    }
    assert_eq!(
        connections.deferred_page_reads.load(Ordering::Relaxed) - reads,
        3,
        "an unchanged ordering wait adds no page reads to the normal scan"
    );

    connections.finish_task_publication("node", generation, &DeliveryId(notice.delivery_id));
    let check = step()
        .await
        .unwrap()
        .expect("the restored Task keeps its registration position");
    assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
    assert_eq!(check.assignment_id, "task:later");
    connections
        .complete_recovery_check(
            &transport.storage,
            "node",
            (generation, &check.recovery_check_id, &check.delivery_id),
            azami_formation::DeliveryRecoveryOutcome::Ready,
            (&fixture.origin, &digest),
        )
        .await
        .unwrap();
    let offer = step().await.unwrap().unwrap();
    assert_eq!(offer.action.as_known(), Some(DeliveryAction::FencedHandOff));
    assert_eq!(offer.assignment_id, "task:later");
    assert!(step().await.unwrap().is_none());
    assert_eq!(*connections.recovery_clock.lock().unwrap(), Some(clock));
}

async fn seed_terminal_cancellations(fixture: &Fixture) {
    use azami_storage::{LedgerActor, NewLedgerEvent};

    for start in [0, 32] {
        let run = RunId(format!("completed-{start}"));
        let member = MemberId("leader".into());
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: run.0.clone(),
            session_id: run.0.clone(),
            window_id: None,
        };
        let entry = |event_id: String, transition| NewLedgerEvent {
            event_id,
            occurred_at: 3,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some("node".into()),
            command_id: None,
            causation_id: None,
            event: azami_formation::RunEvent {
                run: run.clone(),
                transition,
            },
        };
        let mut entries = (start..start + 32)
            .map(|index| {
                let delivery = DeliveryId(format!("delivery:cancel:history-{index}"));
                entry(
                    delivery.0.clone(),
                    RunTransition::RegisterCancellationNotice {
                        delivery,
                        task: TaskId(format!("task:history-{index}")),
                        member: member.clone(),
                        destination: Some(binding.clone()),
                    },
                )
            })
            .collect::<Vec<_>>();
        entries.push(entry(format!("end-{}", run.0), RunTransition::End));
        azami_storage::test_fixtures::seed_unkeyed_operator_history(
            &fixture.transport.storage,
            "owner",
            &entries,
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn pending_cancellations_pass_settled_history() {
    Fixture::sqlite(verify_pending_cancellations_pass_settled_history).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_pending_cancellations_pass_settled_history() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(verify_pending_cancellations_pass_settled_history)
        .await;
}

async fn verify_pending_cancellations_pass_settled_history(fixture: &mut Fixture) {
    use azami_storage::{LedgerActor, NewLedgerEvent};

    const SETTLED: usize = 480;
    seed_completed_registrations(fixture, 0, SETTLED).await;
    let transport = &fixture.transport;
    let storage = &transport.storage;
    let connections = &transport.connections;
    for start in (0..SETTLED).step_by(32) {
        let run = RunId(format!("completed-{start}"));
        let mut entries = Vec::new();
        for index in start..start + 32 {
            let delivery = DeliveryId(format!("delivery:cancel:history-{index}"));
            let member = MemberId("leader".into());
            for (event_id, transition) in [
                (
                    delivery.0.clone(),
                    RunTransition::RegisterCancellationNotice {
                        delivery: delivery.clone(),
                        task: TaskId(format!("task:history-{index}")),
                        member,
                        destination: Some(SeatBinding {
                            node_id: "node".into(),
                            pane_id: run.0.clone(),
                            session_id: run.0.clone(),
                            window_id: None,
                        }),
                    },
                ),
                (
                    format!("notice-unsupported-{index}"),
                    RunTransition::DeferDelivery {
                        delivery,
                        generation: None,
                        reason:
                            azami_formation::DeliveryDeferralReason::WorkerCancellationUnsupported,
                    },
                ),
            ] {
                entries.push(NewLedgerEvent {
                    event_id,
                    occurred_at: 3,
                    source_at: None,
                    actor: LedgerActor::default(),
                    node_id: Some("node".into()),
                    command_id: None,
                    causation_id: None,
                    event: azami_formation::RunEvent {
                        run: run.clone(),
                        transition,
                    },
                });
            }
        }
        azami_storage::test_fixtures::seed_unkeyed_operator_history(storage, "owner", &entries)
            .await
            .unwrap();
        let history = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert_eq!(history.cancellation_notice_summaries().len(), 32);
        assert!(
            history
                .cancellation_notice_summaries()
                .iter()
                .all(|notice| { notice.state == "worker_cancellation_unsupported" })
        );
    }

    let run = RunId("a".into());
    fixture.seed(&run.0, "owner").await;
    let generation = "cancellation-history";
    connect(
        fixture,
        generation,
        &[azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY],
    )
    .await;
    let _subscription = connections.subscribe("node", generation).unwrap();
    for command in ["first-cancellation", "second-cancellation"] {
        crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            connections,
            principal(&run),
            CreateAssignmentRequest {
                run_id: run.0.clone(),
                command_id: command.into(),
                member_id: "leader".into(),
                summary: command.into(),
                acceptance_criteria: vec!["Receive the notice once".into()],
                ..Default::default()
            },
            None,
            Some(transport),
        )
        .await
        .unwrap();
        transport
            .lifecycle
            .cancel_task_with_entry(
                &RunCommand {
                    run: &run,
                    command_id: &format!("cancel-{command}"),
                    occurred_at: now_ms().unwrap(),
                },
                &principal(&run),
                TaskId(format!("task:{command}")),
                "The Task was canceled.".into(),
                None,
            )
            .await
            .unwrap();
    }
    fixture.observe_generation(generation, 2, "a", false).await;
    let mut recovery = connections.recover_deliveries(
        Arc::clone(storage),
        Arc::clone(&transport.lifecycle),
        "node".into(),
        generation.into(),
        (fixture.origin.clone(), digest("directory-worker")),
        NORMAL_WAIT,
    );
    let started = std::time::Instant::now();
    timeout(NORMAL_WAIT, async {
        for command in ["first-cancellation", "second-cancellation"] {
            let reads_before = azami_storage::test_fixtures::ledger_read_count(storage);
            let offer = if command == "second-cancellation" {
                let idle = connections.recovery_scan_idle.notified();
                tokio::pin!(idle);
                idle.as_mut().enable();
                tokio::select! {
                    offer = recovery.next() => offer.unwrap().unwrap(),
                    () = &mut idle => panic!("a queued cancellation must not wait for the next scan"),
                }
            } else {
                recovery.next().await.unwrap().unwrap()
            };
            let reads = azami_storage::test_fixtures::ledger_read_count(storage) - reads_before;
            if command == "second-cancellation" {
                assert!(
                    reads < 16,
                    "publication must not restart the fifteen settled pages: {reads} reads"
                );
            }
            assert_eq!(offer.assignment_id, format!("task:{command}"));
            assert_eq!(
                offer.purpose.as_known(),
                Some(azami_protocol::azami::v1::DeliveryPurpose::TaskCancellation)
            );
            let delivery = DeliveryId(offer.delivery_id);
            connections.finish_task_publication("node", generation, &delivery);
            transport
                .lifecycle
                .record_delivery_receipt_with_credential(("node", None), &DeliveryCommand {
                        delivery: &delivery,
                        command_id: &format!("receipt:{command}"),
                        occurred_at: now_ms().unwrap(),
                    }, None, DeliveryReceiptEvidence::PaneHandoff, None, || Ok(()))
                .await
                .unwrap();
            eprintln!(
                "{command}: {:.3}s ({reads} Ledger reads)",
                started.elapsed().as_secs_f64()
            );
        }
    })
    .await
    .expect("both cancellations must arrive within five seconds");
    assert!(
        timeout(Duration::from_secs(2), recovery.next())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn observation_order_wakes_when_the_normal_offer_leaves_the_queue() {
    Fixture::sqlite(async |fixture| {
        seed_completed_registrations(fixture, 0, 160).await;
        fixture.seed("a", "owner").await;
        let run = RunId("a".into());
        let transport = &fixture.transport;
        let connections = &transport.connections;
        let generation = "queued-observation-order";
        connect(
            fixture,
            generation,
            &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
        )
        .await;
        let mut subscription = connections.subscribe("node", generation).unwrap();
        let issue = async |command: &str| {
            crate::run_commands::create_task_with_authority(
                &transport.lifecycle,
                connections,
                principal(&run),
                CreateAssignmentRequest {
                    run_id: run.0.clone(),
                    command_id: command.into(),
                    member_id: "leader".into(),
                    summary: command.into(),
                    acceptance_criteria: vec!["Receive the Task once".into()],
                    ..Default::default()
                },
                None,
                Some(transport),
            )
            .await
            .unwrap()
            .body
        };
        issue("queued-earlier").await;
        fixture.observe_generation(generation, 2, "a", true).await;
        assert_eq!(
            issue("observed-later")
                .await
                .delivery_deferral_reason
                .as_known(),
            Some(azami_protocol::azami::v1::DeliveryDeferralReason::ObservationUnavailable)
        );
        *connections.recovery_clock.lock().unwrap() = Some(Instant::now());
        let mut step = connections.step_deferred_recovery(
            Arc::clone(&transport.storage),
            Arc::clone(&transport.lifecycle),
            generation,
        );
        assert!(step().await.unwrap().is_none());
        fixture.observe_generation(generation, 3, "a", false).await;
        assert!(
            step().await.unwrap().is_none(),
            "the earlier Task is still buffered"
        );
        let delivery = DeliveryId("delivery:observed-later".into());
        let sequence = transport
            .storage
            .delivery_registration_sequence(&delivery)
            .await
            .unwrap()
            .unwrap();
        let waits_for_earlier = async || {
            transport
                .storage
                .deferred_delivery_candidates(
                    "node",
                    generation,
                    Some(&connections.task_order_probe()),
                    sequence - 1,
                    &mut std::collections::HashSet::new(),
                )
                .await
                .unwrap()
                .1
                .into_iter()
                .find(|candidate| candidate.delivery == delivery)
                .unwrap()
                .waiting_for_earlier_work
        };
        assert!(
            waits_for_earlier().await,
            "the committed Task owns the order"
        );
        let earlier = timeout(Duration::from_secs(2), subscription.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(earlier.assignment_id, "task:queued-earlier");
        assert_eq!(
            earlier.action.as_known(),
            Some(DeliveryAction::FencedHandOff)
        );
        assert!(
            !waits_for_earlier().await,
            "the normal stream has cleared the order blocker"
        );
        let later = step()
            .await
            .unwrap()
            .expect("leaving the ordinary queue must restore the later Task's position");
        assert_eq!(later.assignment_id, "task:observed-later");
        assert_eq!(later.action.as_known(), Some(DeliveryAction::CheckRecovery));
    })
    .await;
}

#[tokio::test]
async fn sqlite_cancellation_binding_race_keeps_the_subscription() {
    Fixture::sqlite(async |fixture| {
        verify_cancellation_binding_race(fixture, CancellationRace::ObservationBeforeCommit).await
    })
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_cancellation_binding_race_keeps_the_subscription() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| {
            verify_cancellation_binding_race(fixture, CancellationRace::ObservationBeforeCommit)
                .await
        })
        .await;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CancellationRace {
    ObservationBeforeCommit,
    ObservationAfterCommit,
    Reconnect,
    Revocation,
}

#[tokio::test]
async fn sqlite_cancellation_binding_race_still_ends_when_the_generation_or_credential_changes() {
    for race in [CancellationRace::Reconnect, CancellationRace::Revocation] {
        Fixture::sqlite(async |fixture| verify_cancellation_binding_race(fixture, race).await)
            .await;
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_cancellation_binding_race_after_commit_reconnects() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| {
            verify_cancellation_binding_race(fixture, CancellationRace::ObservationAfterCommit)
                .await
        })
        .await;
}

async fn verify_cancellation_binding_race(fixture: &mut Fixture, race: CancellationRace) {
    use azami_protocol::azami::v1::DeliveryPurpose;

    if race == CancellationRace::ObservationBeforeCommit {
        seed_completed_registrations(fixture, 0, 96).await;
    }
    seed_terminal_cancellations(fixture).await;
    let run = RunId("a".into());
    fixture.seed(&run.0, "owner").await;
    let generation = "cancel-binding-race";
    let capabilities = [
        azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
        azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY,
    ];
    connect(fixture, generation, &capabilities).await;
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let storage = &transport.storage;
    let credential = digest("directory-worker");
    let _subscription = connections.subscribe("node", generation).unwrap();
    let recover = |generation: &str| {
        connections.recover_deliveries(
            Arc::clone(storage),
            Arc::clone(&transport.lifecycle),
            "node".into(),
            generation.into(),
            (fixture.origin.clone(), credential),
            NORMAL_WAIT,
        )
    };
    let mut recovery = recover(generation);
    fixture.observe_generation(generation, 2, "a", true).await;
    let issue = async |command_id: &str| {
        let created = crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            connections,
            principal(&run),
            CreateAssignmentRequest {
                run_id: run.0.clone(),
                command_id: command_id.into(),
                member_id: "leader".into(),
                summary: command_id.into(),
                acceptance_criteria: vec!["Receive the Task once".into()],
                ..Default::default()
            },
            None,
            Some(transport),
        )
        .await
        .unwrap()
        .body;
        assert_eq!(
            created.delivery_deferral_reason.as_known(),
            Some(azami_protocol::azami::v1::DeliveryDeferralReason::ObservationUnavailable)
        );
    };
    issue("before-revision").await;
    transport
        .lifecycle
        .cancel_task_with_entry(
            &RunCommand {
                run: &run,
                command_id: "cancel-before-revision",
                occurred_at: now_ms().unwrap(),
            },
            &principal(&run),
            TaskId("task:before-revision".into()),
            "Use the later Task.".into(),
            None,
        )
        .await
        .unwrap();
    issue("after-revision").await;
    let before = storage.read_run_events(&run).await.unwrap();
    let selected = Arc::new(tokio::sync::Notify::new());
    let resume = Arc::new(tokio::sync::Notify::new());
    let pause = if race == CancellationRace::ObservationAfterCommit {
        &connections.recovery_commit_pause
    } else {
        &connections.cancellation_reservation_pause
    };
    *pause.lock().unwrap() = Some((Arc::clone(&selected), Arc::clone(&resume)));
    fixture.observe_generation(generation, 3, "a", false).await;
    let mut reconnect_started = None;
    {
        let mut frame = std::pin::pin!(recovery.next());
        tokio::select! {
            item = &mut frame => panic!("frame before cancellation reservation barrier: {item:?}"),
            reached = timeout(NORMAL_WAIT, selected.notified()) => reached.unwrap(),
        }
        match race {
            CancellationRace::Reconnect => connect(fixture, "replacement", &capabilities).await,
            CancellationRace::Revocation => {
                assert!(storage.revoke_worker_registration("node").await.unwrap())
            }
            CancellationRace::ObservationBeforeCommit
            | CancellationRace::ObservationAfterCommit => {
                fixture.observe_generation(generation, 4, "a", true).await;
            }
        }
        if race == CancellationRace::ObservationBeforeCommit {
            let idle = connections.recovery_scan_idle.notified();
            tokio::pin!(idle);
            idle.as_mut().enable();
            resume.notify_one();
            tokio::select! {
                biased;
                item = &mut frame => panic!("a same-generation observation must not end the stream: {item:?}"),
                reached = timeout(NORMAL_WAIT, idle) => reached.unwrap(),
            }
        } else {
            resume.notify_one();
            let error = timeout(NORMAL_WAIT, &mut frame)
                .await
                .unwrap()
                .unwrap()
                .unwrap_err();
            let expected = if race == CancellationRace::Revocation {
                LedgerError::WorkerCredentialRejected
            } else {
                LedgerError::WorkerDeliveryConnectionExpired
            };
            assert_eq!(
                registry::recovery_failure_details(&error),
                (
                    if race == CancellationRace::ObservationAfterCommit {
                        "cancellation_after_commit"
                    } else {
                        "cancellation_reservation"
                    },
                    expected.code()
                )
            );
            reconnect_started = Some(std::time::Instant::now());
        }
    }
    let next = async |stream: &mut connectrpc::ServiceStream<Delivery>| {
        timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
    };
    let replacement_stream;
    let (generation, cancellation) = if race == CancellationRace::ObservationAfterCommit {
        let after = storage.read_run_events(&run).await.unwrap();
        let [reservation] = after.strip_prefix(before.as_slice()).unwrap() else {
            panic!("only the unpublished cancellation reservation can commit");
        };
        assert!(matches!(
            &reservation.entry.event.transition,
            RunTransition::ReserveFencedDeliveryOffer { generation: reserved, .. } if reserved == generation
        ));
        drop(recovery);
        let replacement = "replacement-after-commit";
        connect(fixture, replacement, &capabilities).await;
        replacement_stream = connections.subscribe("node", replacement).unwrap();
        recovery = recover(replacement);
        let cancellation = next(&mut recovery).await;
        let _ = &replacement_stream;
        (replacement, cancellation)
    } else {
        assert_eq!(storage.read_run_events(&run).await.unwrap(), before);
        if race != CancellationRace::ObservationBeforeCommit {
            return;
        }
        let position = storage
            .delivery_registration_sequence(&DeliveryId("delivery:after-revision".into()))
            .await
            .unwrap()
            .unwrap();
        assert!(
            connections.observation_recovery_waits_at("node", generation, position),
            "the follow-up Task must keep its registration position while observation is uncertain"
        );
        fixture.observe_generation(generation, 5, "a", false).await;
        let cancellation = next(&mut recovery).await;
        (generation, cancellation)
    };
    assert_eq!(
        cancellation.purpose.as_known(),
        Some(DeliveryPurpose::TaskCancellation),
        "first offer: {cancellation:?}"
    );
    assert_eq!(cancellation.assignment_id, "task:before-revision");
    connections.finish_task_publication(
        "node",
        generation,
        &DeliveryId(cancellation.delivery_id.clone()),
    );
    let check = next(&mut recovery).await;
    assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
    assert_eq!(check.assignment_id, "task:after-revision");
    connections
        .complete_recovery_check(
            storage,
            "node",
            (generation, &check.recovery_check_id, &check.delivery_id),
            azami_formation::DeliveryRecoveryOutcome::Ready,
            (&fixture.origin, &credential),
        )
        .await
        .unwrap();
    let record = async |delivery: &DeliveryId| {
        transport
            .lifecycle
            .record_delivery_receipt_with_credential(
                ("node", None),
                &DeliveryCommand {
                    delivery,
                    command_id: &format!("receipt:{}", delivery.0),
                    occurred_at: now_ms().unwrap(),
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert_eq!(projection.delivery_receipts(delivery).len(), 1);
    };
    record(&DeliveryId(cancellation.delivery_id)).await;
    if let Some(started) = reconnect_started {
        eprintln!(
            "post-commit cancellation error to Receipt: {:.3}s",
            started.elapsed().as_secs_f64()
        );
    }
    let final_stream;
    let mut expected_successor = None;
    let mut task_reconnect_started = None;
    if race == CancellationRace::ObservationAfterCommit {
        let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        expected_successor = projection
            .delivery_successor(&DeliveryId(check.delivery_id))
            .cloned();
        assert!(expected_successor.is_some());
        fixture.observe_generation(generation, 2, "a", true).await;
        let error = timeout(NORMAL_WAIT, recovery.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        assert_eq!(
            registry::recovery_failure_details(&error),
            (
                "successor_after_commit",
                LedgerError::WorkerDeliveryConnectionExpired.code()
            )
        );
        task_reconnect_started = Some(std::time::Instant::now());
        drop(recovery);
        let replacement = "replacement-after-task-commit";
        connect(fixture, replacement, &capabilities).await;
        final_stream = connections.subscribe("node", replacement).unwrap();
        recovery = recover(replacement);
        let _ = &final_stream;
    }
    let work = next(&mut recovery).await;
    assert_eq!(work.action.as_known(), Some(DeliveryAction::FencedHandOff));
    assert_eq!(work.assignment_id, "task:after-revision");
    let delivered = DeliveryId(work.delivery_id);
    if let Some(expected) = expected_successor {
        assert_eq!(
            delivered, expected,
            "reconnect must offer the committed successor, not create another"
        );
    }
    record(&delivered).await;
    if let Some(started) = task_reconnect_started {
        eprintln!(
            "post-commit Task error to Receipt: {:.3}s",
            started.elapsed().as_secs_f64()
        );
    }
    assert!(
        timeout(Duration::from_millis(1100), recovery.next())
            .await
            .is_err()
    );
    assert_recovery_parked(connections, &mut recovery).await;
}

#[tokio::test]
async fn sqlite_task_recovery_binding_race_during_reoffer() {
    Fixture::sqlite(async |fixture| verify_task_recovery_binding_race(fixture, true).await).await;
}

#[tokio::test]
async fn sqlite_task_recovery_binding_race_during_reply() {
    Fixture::sqlite(async |fixture| verify_task_recovery_binding_race(fixture, false).await).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_task_recovery_binding_race_during_reoffer() {
    postgres_task_recovery_binding_race(true).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_task_recovery_binding_race_during_reply() {
    postgres_task_recovery_binding_race(false).await;
}

async fn postgres_task_recovery_binding_race(reoffer: bool) {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| verify_task_recovery_binding_race(fixture, reoffer).await)
        .await;
}

#[tokio::test]
async fn sqlite_cancellation_binding_race_after_commit_reconnects() {
    Fixture::sqlite(async |fixture| {
        verify_cancellation_binding_race(fixture, CancellationRace::ObservationAfterCommit).await
    })
    .await;
}

async fn verify_task_recovery_binding_race(fixture: &mut Fixture, reoffer: bool) {
    if !reoffer {
        seed_completed_registrations(fixture, 0, 96).await;
    }
    fixture.seed("a", "owner").await;
    let run = RunId("a".into());
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let storage = &transport.storage;
    let credential = digest("directory-worker");
    let capabilities = [azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY];
    let generation = "recovery-race";
    let mut initial = if reoffer {
        connect(fixture, "original", &capabilities).await;
        Some(connections.subscribe("node", "original").unwrap())
    } else {
        connect(fixture, generation, &capabilities).await;
        fixture.observe_generation(generation, 2, "a", true).await;
        None
    };
    let created = crate::run_commands::create_task_with_authority(
        &transport.lifecycle,
        connections,
        principal(&run),
        CreateAssignmentRequest {
            run_id: run.0.clone(),
            command_id: "task-recovery-race".into(),
            member_id: "leader".into(),
            summary: "Deliver only after confirming the observation".into(),
            acceptance_criteria: vec!["One receipt".into()],
            ..Default::default()
        },
        None,
        Some(transport),
    )
    .await
    .unwrap()
    .body;
    if let Some(initial) = &mut initial {
        assert_eq!(
            created.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::Queued)
        );
        let frame = timeout(NORMAL_WAIT, initial.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(frame.delivery_id, "delivery:task-recovery-race");
        connect(fixture, generation, &capabilities).await;
    } else {
        assert_eq!(
            created.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::Deferred)
        );
    }
    let _subscription = connections.subscribe("node", generation).unwrap();
    let mut recovery = connections.recover_deliveries(
        Arc::clone(storage),
        Arc::clone(&transport.lifecycle),
        "node".into(),
        generation.into(),
        (fixture.origin.clone(), credential),
        NORMAL_WAIT,
    );
    let before = storage.read_run_events(&run).await.unwrap();
    let next = async |stream: &mut connectrpc::ServiceStream<Delivery>| {
        timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
    };
    let complete = |check: &Delivery| {
        fixture
            .rpc("WorkerService/ReportDeliveryRecovery", "directory-worker")
            .body(
                encode_proto(&ReportDeliveryRecoveryRequest {
                    connection_generation: generation.into(),
                    delivery_id: check.delivery_id.clone(),
                    check_id: check.recovery_check_id.clone(),
                    outcome: DeliveryRecoveryOutcome::Ready.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
    };
    let acknowledge = async |check: &Delivery| {
        let response = complete(check).await.unwrap();
        assert!(
            response.status().is_success(),
            "same-generation recovery reply must leave the subscription open: {} {}",
            response.status(),
            response.text().await.unwrap_or_default(),
        );
    };
    if reoffer {
        let selected = Arc::new(tokio::sync::Notify::new());
        let resume = Arc::new(tokio::sync::Notify::new());
        *connections.task_recovery_reservation_pause.lock().unwrap() =
            Some((Arc::clone(&selected), Arc::clone(&resume)));
        let mut frame = std::pin::pin!(recovery.next());
        tokio::select! {
            item = &mut frame => panic!("frame before the reoffer reservation: {item:?}"),
            reached = timeout(NORMAL_WAIT, selected.notified()) => reached.unwrap(),
        }
        fixture.observe_generation(generation, 4, "a", true).await;
        let idle = connections.recovery_scan_idle.notified();
        tokio::pin!(idle);
        idle.as_mut().enable();
        resume.notify_one();
        tokio::select! {
            biased;
            item = &mut frame => panic!("same-generation reoffer ended the subscription: {item:?}"),
            reached = timeout(NORMAL_WAIT, idle) => reached.unwrap(),
        }
    } else {
        fixture.observe_generation(generation, 3, "a", false).await;
        let check = next(&mut recovery).await;
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        // The snapshot and recovery response both take the RPC admission
        // mutex. Change the observation after selection, before replying Ready.
        fixture.observe_generation(generation, 4, "a", true).await;
        acknowledge(&check).await;
        acknowledge(&check).await;
        assert!(connections.renew("node", generation).is_ok());
        let idle = connections.recovery_scan_idle.notified();
        tokio::pin!(idle);
        idle.as_mut().enable();
        tokio::select! {
            biased;
            item = recovery.next() => panic!("recovery offered work while unobservable: {item:?}"),
            reached = timeout(NORMAL_WAIT, idle) => reached.unwrap(),
        }
        let sequence = storage
            .delivery_registration_sequence(&DeliveryId(check.delivery_id))
            .await
            .unwrap()
            .unwrap();
        assert!(connections.observation_recovery_waits_at("node", generation, sequence));
    }
    assert_eq!(storage.read_run_events(&run).await.unwrap(), before);
    fixture.observe_generation(generation, 5, "a", false).await;
    if !reoffer {
        let check = next(&mut recovery).await;
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert_eq!(check.delivery_id, "delivery:task-recovery-race");
        acknowledge(&check).await;
    }
    let work = next(&mut recovery).await;
    assert_eq!(work.action.as_known(), Some(DeliveryAction::FencedHandOff));
    assert_eq!(work.assignment_id, "task:task-recovery-race");
    if reoffer {
        assert_eq!(work.delivery_id, "delivery:task-recovery-race");
    }
    let delivery = DeliveryId(work.delivery_id);
    transport
        .lifecycle
        .record_delivery_receipt_with_credential(
            ("node", None),
            &DeliveryCommand {
                delivery: &delivery,
                command_id: "recovery-race-receipt",
                occurred_at: now_ms().unwrap(),
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
            None,
            || Ok(()),
        )
        .await
        .unwrap();
    let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
    assert_eq!(projection.delivery_receipts(&delivery).len(), 1);
    assert!(
        timeout(Duration::from_millis(1100), recovery.next())
            .await
            .is_err()
    );
    assert_recovery_parked(connections, &mut recovery).await;
}

#[tokio::test]
async fn sqlite_replacement_rediscovers_initial_observation_waits() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    verify_replacement_rediscovers_initial_observation_waits(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_replacement_rediscovers_initial_observation_waits() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    verify_replacement_rediscovers_initial_observation_waits(database.url()).await;
}

async fn verify_replacement_rediscovers_initial_observation_waits(url: &str) {
    Fixture::with_database(url).await.run(async |fixture| {
        seed_completed_registrations(fixture, 0, 4_762).await;
        let run = RunId("a".into());
        fixture.seed(&run.0, "owner").await;
        let before = &fixture.transport;
        let capability = azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY;
        let credential = digest("directory-worker");
        for (original, replacement, restart_server) in [
            ("first", "worker-replacement", false),
            ("second", "server-replacement", true),
        ] {
            connect(fixture, original, &[capability]).await;
            let prior = before.connections.subscribe("node", original).unwrap();
            fixture.observe_generation(original, 2, "a", true).await;
            for index in 0..if restart_server { 3 } else { 5 } {
                let command = format!("{original}-{index}");
                let created = crate::run_commands::create_task_with_authority(
                    &before.lifecycle,
                    &before.connections,
                    principal(&run),
                    CreateAssignmentRequest {
                        run_id: run.0.clone(),
                        command_id: command,
                        member_id: "leader".into(),
                        summary: "Recover the pending first offer".into(),
                        acceptance_criteria: vec!["One offer".into()],
                        ..Default::default()
                    },
                    None,
                    Some(before),
                ).await.unwrap().body;
                assert_eq!(created.delivery_status.as_known(), Some(TaskCreateDeliveryStatus::Deferred));
            }
            drop(prior);
            let fresh;
            let after = if restart_server {
                fresh = WorkerTransport::new(
                    Arc::new(Storage::connect(url).await.unwrap()),
                    Duration::from_secs(30),
                    ServerCredentialLifetimes::resolve(None).unwrap(),
                );
                &fresh
            } else {
                before
            };
            after.connections.connect(
                "node", replacement, WorkerResources::default(), vec![
                    capability.to_owned(),
                    WORKER_OBSERVATIONS_CAPABILITY.to_owned(),
                    WORKER_DELIVERY_OFFERS_CAPABILITY.to_owned(),
                    WORKER_DELIVERY_INPUT_CAPABILITY.to_owned(),
                    WORKER_DELIVERY_RECEIPTS_CAPABILITY.to_owned(),
                    WORKER_DELIVERY_REOFFER_CAPABILITY.to_owned(),
                ],
            );
            let mut stream = after.subscribe_node_deliveries(
                "node", replacement, (&fixture.origin, credential), NORMAL_WAIT,
            ).unwrap();
            let started = Instant::now();
            after.connections.report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: replacement.into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "a".into(),
                                session: ObservedSession {
                                    session_id: "a".into(),
                                    ..Default::default()
                                }.into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            ).unwrap();

            let mut expected = vec![0, 1, 2];
            if !restart_server {
                let scanned = Arc::new(tokio::sync::Notify::new());
                let resume = Arc::new(tokio::sync::Notify::new());
                *after.connections.recovery_initial_scan_pause.lock().unwrap() =
                    Some((Arc::clone(&scanned), Arc::clone(&resume)));
                let mut first = std::pin::pin!(stream.next());
                tokio::select! {
                    frame = &mut first => panic!("offer before the initial-scan barrier: {frame:?}"),
                    reached = timeout(NORMAL_WAIT, scanned.notified()) => reached.unwrap(),
                }
                let command = |command_id| RunCommand { run: &run, command_id, occurred_at: now_ms().unwrap() };
                after.lifecycle.cancel_task_with_entry(&command("cancel-after-scan"), &principal(&run), TaskId("task:first-3".into()), "No longer needed".into(), None).await.unwrap();
                let finished = TaskId("task:first-4".into());
                after.lifecycle.report_with_notification(&command("report-after-scan"), &principal(&run), &finished, azami_formation::ReportId("report:after-scan".into()), azami_formation::ReportKind::Result, "Already complete").await.map(|(result, _)| result).unwrap();
                after.lifecycle.close_task_with_entry(&command("close-after-scan"), &principal(&run), &finished, |_, _, _, _| Ok(()), None).await.unwrap();
                fixture.observe_generation(replacement, 2, "a", true).await;
                let newcomer = crate::run_commands::create_task_with_authority(
                    &after.lifecycle,
                    &after.connections,
                    principal(&run),
                    CreateAssignmentRequest {
                        run_id: run.0.clone(),
                        command_id: "first-5".into(),
                        member_id: "leader".into(),
                        summary: "Create the next Task before applying the scan".into(),
                        acceptance_criteria: vec!["One offer".into()],
                        ..Default::default()
                    },
                    None,
                    Some(after),
                ).await.unwrap().body;
                assert_eq!(newcomer.delivery_status.as_known(), Some(TaskCreateDeliveryStatus::Deferred));
                fixture.observe_generation(replacement, 3, "a", false).await;
                resume.notify_one();
                expected.push(5);
            }
            // The stages share one deadline, so a late one names where the time went.
            let late = |assignment: &str, stage: &str, since: Duration| -> ! {
                panic!(
                    "{replacement} did not {stage} {assignment}: waited from {since:?} to {:?}, {} deferred pages",
                    started.elapsed(),
                    after.connections.deferred_page_reads.load(std::sync::atomic::Ordering::Relaxed),
                )
            };
            for index in expected {
                let assignment = format!("task:{original}-{index}");
                let since = started.elapsed();
                let check = tokio::time::timeout_at(started + NORMAL_WAIT, stream.next())
                    .await.unwrap_or_else(|_| late(&assignment, "check", since)).unwrap().unwrap();
                assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
                assert_eq!(check.assignment_id, assignment);
                after.connections.complete_recovery_check(
                    &after.storage,
                    "node",
                    (replacement, &check.recovery_check_id, &check.delivery_id),
                    azami_formation::DeliveryRecoveryOutcome::Ready,
                    (&fixture.origin, &credential),
                ).await.unwrap();
                let since = started.elapsed();
                let work = tokio::time::timeout_at(started + NORMAL_WAIT, stream.next())
                    .await.unwrap_or_else(|_| late(&assignment, "offer", since)).unwrap().unwrap();
                assert_eq!(work.action.as_known(), Some(DeliveryAction::FencedHandOff));
                assert_eq!(work.assignment_id, assignment);
                let delivery = DeliveryId(work.delivery_id);
                after.lifecycle.record_delivery_receipt_with_credential(("node", None), &DeliveryCommand {
                        command_id: &format!("test-receipt:{}", delivery.0),
                        delivery: &delivery,
                        occurred_at: now_ms().unwrap(),
                    }, None, DeliveryReceiptEvidence::PaneHandoff, None, || Ok(())).await.unwrap();
                assert_eq!(after.lifecycle.load_run(&run).await.unwrap().unwrap()
                    .delivery_receipts(&delivery).len(), 1);
            }
            eprintln!("{replacement}: offers in {:.3}s, {} deferred pages",
                started.elapsed().as_secs_f64(),
                after.connections.deferred_page_reads.load(std::sync::atomic::Ordering::Relaxed));
            assert!(timeout(Duration::from_millis(1100), stream.next()).await.is_err());
            assert_recovery_parked(&after.connections, &mut stream).await;
            drop(stream);
            if restart_server {
                azami_storage::test_fixtures::close_pool(&after.storage).await;
            }
        }
    }).await;
}

#[tokio::test]
async fn sqlite_resubscribe_preserves_order_while_another_window_does_not_reply() {
    Fixture::sqlite(async |fixture| verify_resubscribe_preserves_order(fixture).await).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_resubscribe_preserves_order_while_another_window_does_not_reply() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(verify_resubscribe_preserves_order)
        .await;
}

async fn verify_resubscribe_preserves_order(fixture: &mut Fixture) {
    use azami_formation::DeliveryDeferralReason;

    let transport = &fixture.transport;
    let connections = &transport.connections;
    let capability = azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY;
    let generation = "burst-replacement";
    let credential = digest("directory-worker");
    let panes: Vec<_> = (0..10).map(|i| format!("burst-{i}")).collect();
    for (window, pane) in panes.iter().enumerate() {
        let run = RunId(pane.clone());
        fixture.seed(pane, "owner").await;
        let mut principal = principal(&run);
        principal.binding.pane_id.clone_from(pane);
        principal.binding.session_id.clone_from(pane);
        for index in 0..if window == 0 { 24 } else { 1 } {
            let command = format!("{pane}-{index}");
            transport
                .lifecycle
                .create_task_with_fenced_delivery_ordered(
                    &RunCommand {
                        run: &run,
                        command_id: &command,
                        occurred_at: now_ms().unwrap(),
                    },
                    &principal,
                    Task {
                        id: TaskId(format!("task:{command}")),
                        member: MemberId("leader".into()),
                        summary: command.clone(),
                        touching: vec![],
                        acceptance: vec!["One ordered offer".into()],
                    },
                    azami_storage::TaskOfferChecks::default(),
                    |_, _| Err(DeliveryDeferralReason::ObservationUnavailable),
                )
                .await
                .unwrap();
        }
    }
    connect(fixture, generation, &[capability]).await;
    let clock = Instant::now();
    *connections.recovery_clock.lock().unwrap() = Some(clock);
    connections
        .report_observations(
            "node",
            ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence: 2,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: panes
                            .iter()
                            .map(|pane| ObservedPane {
                                pane_id: pane.clone(),
                                session: ObservedSession {
                                    session_id: pane.clone(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            })
                            .collect(),
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();
    let mut stream = transport
        .subscribe_node_deliveries(
            "node",
            generation,
            (&fixture.origin, credential),
            NORMAL_WAIT,
        )
        .unwrap();
    let read = async |stream: &mut connectrpc::ServiceStream<Delivery>| {
        timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
    };
    let unanswered = read(&mut stream).await;
    assert_eq!(unanswered.assignment_id, "task:burst-0-0");
    assert_eq!(
        unanswered.action.as_known(),
        Some(DeliveryAction::CheckRecovery)
    );
    *connections.recovery_clock.lock().unwrap() = Some(clock + NORMAL_WAIT);
    connections.wake_delivery_recovery("node", Some(generation));
    let mut check = read(&mut stream).await;
    assert_ne!(
        check.pane_id, panes[0],
        "the expired check must let another window proceed"
    );
    let complete = async |check: &Delivery| {
        connections
            .complete_recovery_check(
                &transport.storage,
                "node",
                (generation, &check.recovery_check_id, &check.delivery_id),
                azami_formation::DeliveryRecoveryOutcome::Ready,
                (&fixture.origin, &credential),
            )
            .await
            .unwrap()
    };
    assert!(complete(&unanswered).await.is_none());
    let mut offered = HashSet::new();
    let mut first_window = Vec::new();
    for counter in 0..33 {
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        complete(&check).await;
        let work = read(&mut stream).await;
        assert_eq!(work.action.as_known(), Some(DeliveryAction::FencedHandOff));
        assert_eq!(work.assignment_id, check.assignment_id);
        assert!(
            offered.insert(work.assignment_id.clone()),
            "duplicate Task offer"
        );
        if work.pane_id == panes[0] {
            first_window.push(work.assignment_id.clone());
        }
        let delivery = DeliveryId(work.delivery_id);
        transport
            .lifecycle
            .record_delivery_receipt_with_credential(
                ("node", None),
                &DeliveryCommand {
                    delivery: &delivery,
                    command_id: &format!("receipt:{}", delivery.0),
                    occurred_at: now_ms().unwrap(),
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        connections.delivery_capacity_progress("node", generation, &delivery, false);
        connections.wake_observation_order(Some(&SeatBinding {
            node_id: "node".into(),
            pane_id: work.pane_id,
            session_id: work.expected_session_id,
            window_id: None,
        }));
        if counter + 1 < 33 {
            check = read(&mut stream).await;
        }
    }
    assert_eq!(
        first_window,
        (0..24)
            .map(|i| format!("task:burst-0-{i}"))
            .collect::<Vec<_>>()
    );
    assert!(
        timeout(Duration::from_millis(1100), stream.next())
            .await
            .is_err()
    );
    assert_recovery_parked(connections, &mut stream).await;
}

#[tokio::test]
async fn sqlite_resubscribe_keeps_a_previous_observation_refusals_due_time() {
    Fixture::sqlite(async |fixture| verify_resubscribe_keeps_previous_due(fixture, false).await)
        .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_resubscribe_keeps_a_previous_observation_refusals_due_time() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| verify_resubscribe_keeps_previous_due(fixture, false).await)
        .await;
}

#[tokio::test]
async fn sqlite_resubscribe_checks_a_visible_conversation_after_a_previous_refusal() {
    Fixture::sqlite(async |fixture| verify_resubscribe_keeps_previous_due(fixture, true).await)
        .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_resubscribe_checks_a_visible_conversation_after_a_previous_refusal() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| verify_resubscribe_keeps_previous_due(fixture, true).await)
        .await;
}

async fn verify_resubscribe_keeps_previous_due(fixture: &Fixture, visible: bool) {
    seed_completed_registrations(fixture, 0, 4_762).await;
    let window = "original-window";
    fixture
        .seed_team("a", "owner", "a", "node", Some(window), None)
        .await;
    let run = RunId("a".into());
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let caps = [azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY];
    let credential = digest("directory-worker");
    let delivery = "delivery:prior-observation-refusal";
    let snapshot = |generation: &str, sequence, seen_window: &str, continuity_only| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "a".into(),
                                window_id: Some(seen_window.into()),
                                session: ObservedSession {
                                    session_id: "a".into(),
                                    continuity_only,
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
    connect(fixture, "prior-refusal", &caps).await;
    let subscribe = |generation: &str| {
        transport
            .subscribe_node_deliveries(
                "node",
                generation,
                (&fixture.origin, credential),
                NORMAL_WAIT,
            )
            .unwrap()
    };
    let mut original = subscribe("prior-refusal");
    snapshot("prior-refusal", 2, window, true);
    let mut caller = principal(&run);
    caller.binding.window_id = Some(window.into());
    crate::run_commands::create_task_with_authority(
        &transport.lifecycle,
        connections,
        caller,
        CreateAssignmentRequest {
            run_id: run.0.clone(),
            command_id: "prior-observation-refusal".into(),
            member_id: "leader".into(),
            summary: "Retry after observing the original conversation".into(),
            acceptance_criteria: vec!["One offer".into()],
            ..Default::default()
        },
        None,
        Some(transport),
    )
    .await
    .unwrap();
    snapshot("prior-refusal", 3, window, false);
    let check = timeout(NORMAL_WAIT, original.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
    assert_eq!(check.delivery_id, delivery);
    connections
        .complete_recovery_check(
            &transport.storage,
            "node",
            ("prior-refusal", &check.recovery_check_id, delivery),
            azami_formation::DeliveryRecoveryOutcome::ObservationUnavailable,
            (&fixture.origin, &credential),
        )
        .await
        .unwrap();
    drop(original);
    assert_eq!(
        transport
            .lifecycle
            .load_run(&run)
            .await
            .unwrap()
            .unwrap()
            .delivery_recovery_outcome(&DeliveryId(delivery.into())),
        Some(azami_formation::DeliveryRecoveryOutcome::ObservationUnavailable)
    );
    let clock = Instant::now();
    *connections.recovery_clock.lock().unwrap() = Some(clock);
    let generation = "replacement-with-refusal";
    connect(fixture, generation, &caps).await;
    snapshot(
        generation,
        2,
        if visible {
            window
        } else {
            "replacement-window"
        },
        false,
    );
    let mut replacement = subscribe(generation);
    let started = Instant::now();
    if !visible {
        let reads = connections
            .deferred_page_reads
            .load(std::sync::atomic::Ordering::Relaxed);
        let due_for_new_subscription = now_ms().unwrap() + 55_000;
        let scheduled = timeout(NORMAL_WAIT, async {
        loop {
            tokio::select! {
                biased;
                () = connections.recovery_scan_idle.notified() => {
                    if connections.recovery_next_retry(delivery)
                        .is_some_and(|retry| retry >= due_for_new_subscription)
                    {
                        return;
                    }
                }
                offer = replacement.next() => panic!("offer before the retry was due: {offer:?}"),
            }
        }
    })
    .await;
        eprintln!(
            "prior outcome located: {}, {:.3}s, {} deferred pages",
            scheduled.is_ok(),
            started.elapsed().as_secs_f64(),
            connections
                .deferred_page_reads
                .load(std::sync::atomic::Ordering::Relaxed)
                - reads
        );
        scheduled.expect("the replacement subscription must locate the prior observation refusal");
        let idle = connections.recovery_scan_idle.notified();
        tokio::pin!(idle);
        idle.as_mut().enable();
        *connections.recovery_clock.lock().unwrap() = Some(clock + Duration::from_secs(59));
        connections.wake_delivery_recovery("node", Some(generation));
        tokio::select! {
            frame = replacement.next() => panic!("check before the scheduled retry: {frame:?}"),
            reached = timeout(NORMAL_WAIT, idle) => reached.unwrap(),
        }
        *connections.recovery_clock.lock().unwrap() = Some(clock + Duration::from_secs(60));
        connections.wake_delivery_recovery("node", Some(generation));
        snapshot(generation, 3, window, false);
    }
    let deadline = if visible {
        started + NORMAL_WAIT
    } else {
        Instant::now() + NORMAL_WAIT
    };
    let retry = tokio::time::timeout_at(deadline, replacement.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(retry.action.as_known(), Some(DeliveryAction::CheckRecovery));
    assert_eq!(retry.delivery_id, delivery);
    assert_ne!(retry.recovery_check_id, check.recovery_check_id);
    connections
        .complete_recovery_check(
            &transport.storage,
            "node",
            (generation, &retry.recovery_check_id, delivery),
            azami_formation::DeliveryRecoveryOutcome::Ready,
            (&fixture.origin, &credential),
        )
        .await
        .unwrap();
    let offer = tokio::time::timeout_at(deadline, replacement.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(offer.action.as_known(), Some(DeliveryAction::FencedHandOff));
    assert_eq!(offer.assignment_id, "task:prior-observation-refusal");
    if visible {
        eprintln!(
            "verified conversation offered in {:.3}s",
            started.elapsed().as_secs_f64()
        );
    }
    let offered = DeliveryId(offer.delivery_id);
    transport
        .lifecycle
        .record_delivery_receipt_with_credential(
            ("node", None),
            &DeliveryCommand {
                delivery: &offered,
                command_id: "receipt:prior-observation-refusal",
                occurred_at: now_ms().unwrap(),
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
            None,
            || Ok(()),
        )
        .await
        .unwrap();
    assert!(
        timeout(Duration::from_millis(1100), replacement.next())
            .await
            .is_err()
    );
    assert_recovery_parked(connections, &mut replacement).await;
}

#[tokio::test]
async fn not_sent_agy_task_wakes_immediately_on_idle_across_historical_pages() {
    for ready in ["idle", "quota_exhausted"] {
        Fixture::sqlite(async |fixture| {
            verify_not_sent_agy_task_wakes_immediately_on_idle(fixture, ready).await;
        })
        .await;
    }
}

async fn verify_not_sent_agy_task_wakes_immediately_on_idle(fixture: &Fixture, ready: &str) {
    use azami_protocol::azami::v1::{
        BeginDeliveryInputRequest, BeginDeliveryInputResponse, BindDeliverySessionRequest,
        BindDeliverySessionResponse, DeliveryDeferralReason, DeliveryNativeRoute,
        DeliveryNonSubmission, DeliveryNonSubmissionReason, ReportDeliveryDeferralRequest,
    };

    // Seed 128 completed registrations (4 pages of 32 rows) before the target
    // Team so a crawl from sequence 0 cannot reach the tail in one tick.
    seed_completed_registrations(fixture, 0, 128).await;
    let window = "agy-shared-window";
    fixture
        .seed_team("a", "owner", "a", "node", Some(window), None)
        .await;
    let run = RunId("a".into());
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let caps = [azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY];
    let credential = digest("directory-worker");
    let generation = "agy-not-sent-wake";
    connect(fixture, generation, &caps).await;

    let observe_agy = |sequence: u64, activity: &str| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "a".into(),
                                window_id: Some(window.into()),
                                session: ObservedSession {
                                    session_id: "a".into(),
                                    agent_runtime_id: Some("agy".into()),
                                    activity: Some(activity.into()),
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
    observe_agy(2, "working");
    let mut stream = transport
        .subscribe_node_deliveries(
            "node",
            generation,
            (&fixture.origin, credential),
            NORMAL_WAIT,
        )
        .unwrap();

    let mut caller = principal(&run);
    caller.binding.window_id = Some(window.into());

    // Follow the exact production sequence: busy -> deferred(observation_unavailable)
    // -> idle -> CheckRecovery(Ready) -> FencedHandOff -> admitted -> not_sent(unavailable)
    // while busy -> idle must immediately wake CheckRecovery without advancing the clock.
    let created = crate::run_commands::create_task_with_authority(
        &transport.lifecycle,
        connections,
        caller,
        CreateAssignmentRequest {
            run_id: run.0.clone(),
            command_id: "agy-not-sent-target".into(),
            member_id: "leader".into(),
            summary: "Wake immediately on idle after not_sent".into(),
            ..Default::default()
        },
        None,
        Some(transport),
    )
    .await
    .unwrap()
    .body;
    assert_eq!(
        created.delivery_status.as_known(),
        Some(TaskCreateDeliveryStatus::Deferred)
    );
    observe_agy(3, ready);
    let first_check = timeout(NORMAL_WAIT, stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        first_check.action.as_known(),
        Some(DeliveryAction::CheckRecovery)
    );
    connections
        .complete_recovery_check(
            &transport.storage,
            "node",
            (
                generation,
                &first_check.recovery_check_id,
                &first_check.delivery_id,
            ),
            azami_formation::DeliveryRecoveryOutcome::Ready,
            (&fixture.origin, &credential),
        )
        .await
        .unwrap();
    let successor = timeout(NORMAL_WAIT, stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        successor.action.as_known(),
        Some(DeliveryAction::FencedHandOff)
    );

    let bound_bytes = fixture
        .rpc("WorkerService/BindDeliverySession", "directory-worker")
        .body(
            encode_proto(&BindDeliverySessionRequest {
                connection_generation: generation.into(),
                command_id: format!("worker-bind:{}:{generation}", successor.delivery_id),
                delivery_id: successor.delivery_id.clone(),
                session_id: "a".into(),
                native_session_id: Some("a".into()),
                token_digest: vec![7; 32],
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let bound: BindDeliverySessionResponse = decode_proto(&bound_bytes).unwrap();
    let admitted_bytes = fixture
        .rpc("WorkerService/BeginDeliveryInput", "directory-worker")
        .body(
            encode_proto(&BeginDeliveryInputRequest {
                connection_generation: generation.into(),
                delivery_id: successor.delivery_id.clone(),
                expected_session_id: "a".into(),
                bind_event_id: bound.event_id,
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let admitted: BeginDeliveryInputResponse = decode_proto(&admitted_bytes).unwrap();

    let clock = Instant::now();
    *connections.recovery_clock.lock().unwrap() = Some(clock);
    observe_agy(4, "working");
    fixture
        .rpc("WorkerService/ReportDeliveryDeferral", "directory-worker")
        .body(
            encode_proto(&ReportDeliveryDeferralRequest {
                connection_generation: generation.into(),
                command_id: format!("worker-deferred:{}", successor.delivery_id),
                delivery_id: successor.delivery_id.clone(),
                reason: DeliveryDeferralReason::NoEligibleNativeRoute.into(),
                admission_event_id: admitted.admission_event_id,
                non_submission: DeliveryNonSubmission {
                    route: DeliveryNativeRoute::SessionSocket.into(),
                    reason: DeliveryNonSubmissionReason::Unavailable.into(),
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

    timeout(Duration::from_millis(800), async {
        while connections
            .recovery_next_retry(&successor.delivery_id)
            .is_none()
        {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect(
        "waiting not_sent successor must expose next_retry_at_unix_ms without crawling all pages",
    );

    let reads_before_idle = connections
        .deferred_page_reads
        .load(std::sync::atomic::Ordering::Relaxed);
    observe_agy(5, ready);
    let woke_check = timeout(Duration::from_millis(600), stream.next())
        .await
        .expect("idle observation must wake a not_sent Antigravity Task without waiting for the retry timer")
        .unwrap()
        .unwrap();
    assert_eq!(
        woke_check.action.as_known(),
        Some(DeliveryAction::CheckRecovery)
    );
    assert_eq!(woke_check.delivery_id, successor.delivery_id);
    assert!(
        connections
            .deferred_page_reads
            .load(std::sync::atomic::Ordering::Relaxed)
            - reads_before_idle
            <= 2,
        "idle wake after not_sent must jump directly to the candidate page"
    );
    connections
        .complete_recovery_check(
            &transport.storage,
            "node",
            (
                generation,
                &woke_check.recovery_check_id,
                &woke_check.delivery_id,
            ),
            azami_formation::DeliveryRecoveryOutcome::Ready,
            (&fixture.origin, &credential),
        )
        .await
        .unwrap();
    let final_offer = timeout(NORMAL_WAIT, stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        final_offer.action.as_known(),
        Some(DeliveryAction::FencedHandOff)
    );
    assert_eq!(final_offer.assignment_id, "task:agy-not-sent-target");
    let final_id = DeliveryId(final_offer.delivery_id);
    transport
        .lifecycle
        .record_delivery_receipt_with_credential(
            ("node", None),
            &DeliveryCommand {
                delivery: &final_id,
                command_id: "receipt:agy-not-sent-target",
                occurred_at: now_ms().unwrap(),
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
            None,
            || Ok(()),
        )
        .await
        .unwrap();
    assert!(
        timeout(Duration::from_millis(500), stream.next())
            .await
            .is_err()
    );
    *connections.recovery_clock.lock().unwrap() = None;
    assert_recovery_parked(connections, &mut stream).await;
}

#[tokio::test]
async fn entry_refused_agy_task_retries_when_idle_observation_is_missed() {
    Fixture::sqlite(async |fixture| {
        seed_completed_registrations(fixture, 0, 128).await;
        let window = "agy-missed-idle-window";
        fixture
            .seed_team("a", "owner", "a", "node", Some(window), None)
            .await;
        let run = RunId("a".into());
        let transport = &fixture.transport;
        let connections = &transport.connections;
        let caps = [azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY];
        let credential = digest("directory-worker");
        let generation = "agy-missed-idle";
        connect(fixture, generation, &caps).await;

        let observe_agy = |sequence: u64, activity: &str| {
            connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: generation.into(),
                        sequence,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes: vec![ObservedPane {
                                    pane_id: "a".into(),
                                    window_id: Some(window.into()),
                                    session: ObservedSession {
                                        session_id: "a".into(),
                                        agent_runtime_id: Some("agy".into()),
                                        activity: Some(activity.into()),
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
        let clock = Instant::now();
        *connections.recovery_clock.lock().unwrap() = Some(clock);
        observe_agy(2, "working");
        let mut stream = transport
            .subscribe_node_deliveries(
                "node",
                generation,
                (&fixture.origin, credential),
                NORMAL_WAIT,
            )
            .unwrap();

        let mut caller = principal(&run);
        caller.binding.window_id = Some(window.into());
        let created = crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            connections,
            caller,
            CreateAssignmentRequest {
                run_id: run.0.clone(),
                command_id: "agy-entry-refused-missed-idle".into(),
                member_id: "leader".into(),
                summary: "Retry directly when an idle observation diff is missed".into(),
                ..Default::default()
            },
            None,
            Some(transport),
        )
        .await
        .unwrap()
        .body;
        assert_eq!(
            created.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::Deferred)
        );

        // Published view becomes idle while the Worker's local check still sees an
        // outstanding turn and refuses with ObservationUnavailable. No further
        // working -> idle observation diff will arrive when the turn finishes.
        observe_agy(3, "idle");
        let first_check = timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            first_check.action.as_known(),
            Some(DeliveryAction::CheckRecovery)
        );
        connections
            .complete_recovery_check(
                &transport.storage,
                "node",
                (
                    generation,
                    &first_check.recovery_check_id,
                    &first_check.delivery_id,
                ),
                azami_formation::DeliveryRecoveryOutcome::ObservationUnavailable,
                (&fixture.origin, &credential),
            )
            .await
            .unwrap();

        timeout(Duration::from_millis(800), async {
            while connections
                .recovery_next_retry(&first_check.delivery_id)
                .is_none()
            {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("scheduled retry timestamp must remain visible after ObservationUnavailable");

        let reads_before_timer = connections
            .deferred_page_reads
            .load(std::sync::atomic::Ordering::Relaxed);
        *connections.recovery_clock.lock().unwrap() = Some(clock + Duration::from_secs(2));
        connections.wake_delivery_recovery("node", Some(generation));
        let retry_check = timeout(Duration::from_millis(800), stream.next())
            .await
            .expect("scheduled retry must jump directly to the deferred Task without an idle diff")
            .unwrap()
            .unwrap();
        assert_eq!(
            retry_check.action.as_known(),
            Some(DeliveryAction::CheckRecovery)
        );
        assert_eq!(retry_check.delivery_id, first_check.delivery_id);
        assert!(
            connections
                .deferred_page_reads
                .load(std::sync::atomic::Ordering::Relaxed)
                - reads_before_timer
                <= 2,
            "scheduled retry after missed idle must jump directly to the candidate page"
        );
        connections
            .complete_recovery_check(
                &transport.storage,
                "node",
                (
                    generation,
                    &retry_check.recovery_check_id,
                    &retry_check.delivery_id,
                ),
                azami_formation::DeliveryRecoveryOutcome::Ready,
                (&fixture.origin, &credential),
            )
            .await
            .unwrap();
        let final_offer = timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            final_offer.action.as_known(),
            Some(DeliveryAction::FencedHandOff)
        );
        assert_eq!(
            final_offer.assignment_id,
            "task:agy-entry-refused-missed-idle"
        );
        let final_id = DeliveryId(final_offer.delivery_id);
        transport
            .lifecycle
            .record_delivery_receipt_with_credential(
                ("node", None),
                &DeliveryCommand {
                    delivery: &final_id,
                    command_id: "receipt:agy-entry-refused-missed-idle",
                    occurred_at: now_ms().unwrap(),
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        *connections.recovery_clock.lock().unwrap() = None;
        assert_recovery_parked(connections, &mut stream).await;
    })
    .await;
}

#[tokio::test]
async fn refused_agy_tasks_slow_down_while_the_window_still_reads_idle() {
    use azami_protocol::azami::v1::{DeliveryNativeRoute, DeliveryNonSubmissionReason};
    Fixture::sqlite(async |fixture| {
        verify_refused_tasks_slow_down(
            fixture,
            "agy",
            DeliveryNativeRoute::SessionSocket,
            DeliveryNonSubmissionReason::Unavailable,
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn refused_codex_tasks_slow_down_while_the_window_still_reads_idle() {
    use azami_protocol::azami::v1::{DeliveryNativeRoute, DeliveryNonSubmissionReason};
    Fixture::sqlite(async |fixture| {
        verify_refused_tasks_slow_down(
            fixture,
            "codex",
            DeliveryNativeRoute::SessionQueue,
            DeliveryNonSubmissionReason::RejectedBeforeInput,
        )
        .await;
    })
    .await;
}

async fn verify_refused_tasks_slow_down(
    fixture: &Fixture,
    agent: &str,
    route: azami_protocol::azami::v1::DeliveryNativeRoute,
    reason: azami_protocol::azami::v1::DeliveryNonSubmissionReason,
) {
    let window = "refusing-window";
    fixture
        .seed_team("a", "owner", "a", "node", Some(window), None)
        .await;
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let credential = digest("directory-worker");
    let generation = "repeated-refusal";
    connect(
        fixture,
        generation,
        &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
    )
    .await;
    let observe = |sequence: u64, activity: &str| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "a".into(),
                                window_id: Some(window.into()),
                                session: ObservedSession {
                                    session_id: "a".into(),
                                    agent_runtime_id: Some(agent.into()),
                                    activity: Some(activity.into()),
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
    let mut now = Instant::now();
    let set_clock = |now| *connections.recovery_clock.lock().unwrap() = Some(now);
    set_clock(now);
    observe(2, "idle");
    let mut stream = transport
        .subscribe_node_deliveries(
            "node",
            generation,
            (&fixture.origin, credential),
            NORMAL_WAIT,
        )
        .unwrap();
    let mut caller = principal(&RunId("a".into()));
    caller.binding.window_id = Some(window.into());
    let created = crate::run_commands::create_task_with_authority(
        &transport.lifecycle,
        connections,
        caller,
        CreateAssignmentRequest {
            run_id: "a".into(),
            command_id: "repeatedly-refused".into(),
            member_id: "leader".into(),
            summary: "Do not retry this every second".into(),
            ..Default::default()
        },
        None,
        Some(transport),
    )
    .await
    .unwrap()
    .body;
    assert_eq!(
        created.delivery_status.as_known(),
        Some(TaskCreateDeliveryStatus::Queued)
    );

    let mut next = timeout(NORMAL_WAIT, stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    for (refusals, seconds) in [1, 2, 4, 8, 16, 32, 60, 60].into_iter().enumerate() {
        let refused = refuse_task(fixture, generation, &mut stream, next, (route, reason)).await;
        await_scheduled(connections, &mut stream, &refused).await;
        set_clock(now + Duration::from_secs(seconds) - Duration::from_millis(1));
        connections.wake_delivery_recovery("node", Some(generation));
        assert!(
            timeout(Duration::from_millis(100), stream.next())
                .await
                .is_err(),
            "refusal {} was retried before {seconds} seconds",
            refusals + 1
        );
        now += Duration::from_secs(seconds);
        set_clock(now);
        connections.wake_delivery_recovery("node", Some(generation));
        next = timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap_or_else(|_| panic!("refusal {} was not retried", refusals + 1))
            .unwrap()
            .unwrap();
        assert_eq!(next.action.as_known(), Some(DeliveryAction::CheckRecovery));
    }

    if agent != "agy" {
        // A working Codex still takes Tasks, so the end of a turn adds no chance.
        return;
    }
    // Finished work wakes the Task once without waiting for the minute.
    let refused = refuse_task(fixture, generation, &mut stream, next, (route, reason)).await;
    await_scheduled(connections, &mut stream, &refused).await;
    observe(3, "working");
    observe(4, "idle");
    let woken = timeout(NORMAL_WAIT, stream.next())
        .await
        .expect("an idle transition wakes the waiting Task")
        .unwrap()
        .unwrap();
    let refused = refuse_task(fixture, generation, &mut stream, woken, (route, reason)).await;
    await_scheduled(connections, &mut stream, &refused).await;
    set_clock(now + Duration::from_secs(59));
    connections.wake_delivery_recovery("node", Some(generation));
    assert!(
        timeout(Duration::from_millis(300), stream.next())
            .await
            .is_err(),
        "an idle transition shortened the next delay"
    );
    now += Duration::from_secs(60);
    set_clock(now);
    connections.wake_delivery_recovery("node", Some(generation));
    let scheduled = timeout(NORMAL_WAIT, stream.next())
        .await
        .expect("the scheduled attempt follows the idle transition")
        .unwrap()
        .unwrap();
    assert_eq!(
        scheduled.action.as_known(),
        Some(DeliveryAction::CheckRecovery)
    );

    // A window that is still busy at the scheduled time has no next time to show.
    let refused = refuse_task(fixture, generation, &mut stream, scheduled, (route, reason)).await;
    await_scheduled(connections, &mut stream, &refused).await;
    observe(5, "working");
    set_clock(now + Duration::from_secs(60));
    connections.wake_delivery_recovery("node", Some(generation));
    assert!(
        timeout(Duration::from_millis(300), stream.next())
            .await
            .is_err(),
        "a busy window was offered the Task"
    );
    assert_eq!(connections.recovery_next_retry(&refused.delivery_id), None);
    observe(6, "idle");
    timeout(NORMAL_WAIT, stream.next())
        .await
        .expect("the overdue attempt follows the next idle observation")
        .unwrap()
        .unwrap();
}

/// A seat that followed its conversation, or a window seated before its first
/// turn, names no window. A turn that ends must still wake its refused Task.
#[tokio::test]
async fn a_finished_turn_wakes_a_refused_task_whose_seat_names_no_window() {
    use azami_formation::DeliveryRecoveryOutcome::{ObservationUnavailable, Ready, Unavailable};
    for (busy_at_refusal, outcome) in [
        (false, Ready),
        (true, Ready),
        (false, Unavailable),
        (true, ObservationUnavailable),
    ] {
        Fixture::sqlite(async |fixture| {
            verify_wake_without_a_saved_window(fixture, busy_at_refusal, outcome).await;
        })
        .await;
    }
}

/// Report the only agy window of the node.
fn observe_agy(
    connections: &WorkerConnections,
    generation: &str,
    sequence: u64,
    (pane, session): (&str, &str),
    activity: &str,
) {
    connections
        .report_observations(
            "node",
            ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: pane.into(),
                            window_id: Some("observed-window".into()),
                            session: ObservedSession {
                                session_id: session.into(),
                                agent_runtime_id: Some("agy".into()),
                                activity: Some(activity.into()),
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
}

async fn verify_wake_without_a_saved_window(
    fixture: &Fixture,
    busy_at_refusal: bool,
    outcome: azami_formation::DeliveryRecoveryOutcome,
) {
    use azami_protocol::azami::v1::{DeliveryNativeRoute, DeliveryNonSubmissionReason};

    fixture
        .seed_team("a", "owner", "a", "node", None, None)
        .await;
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let credential = digest("directory-worker");
    let generation = "no-saved-window";
    connect(
        fixture,
        generation,
        &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
    )
    .await;
    let seat = ("a", "a");
    let observe = |sequence, window, activity| {
        observe_agy(connections, generation, sequence, window, activity);
    };
    // With the clock stopped, only the end of a turn can bring the Task back.
    let now = Instant::now();
    *connections.recovery_clock.lock().unwrap() = Some(now);
    observe(2, seat, "idle");
    let mut stream = transport
        .subscribe_node_deliveries(
            "node",
            generation,
            (&fixture.origin, credential),
            NORMAL_WAIT,
        )
        .unwrap();
    crate::run_commands::create_task_with_authority(
        &transport.lifecycle,
        connections,
        principal(&RunId("a".into())),
        CreateAssignmentRequest {
            run_id: "a".into(),
            command_id: "no-saved-window".into(),
            member_id: "leader".into(),
            summary: "Continue when the turn ends".into(),
            ..Default::default()
        },
        None,
        Some(transport),
    )
    .await
    .unwrap();
    let offer = timeout(NORMAL_WAIT, stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let refusal = (
        DeliveryNativeRoute::SessionSocket,
        DeliveryNonSubmissionReason::Unavailable,
    );
    let refused = refuse_task_after(
        fixture,
        generation,
        &mut stream,
        offer,
        refusal,
        async || {
            if busy_at_refusal {
                observe(3, seat, "working");
            }
        },
    )
    .await;
    await_scheduled(connections, &mut stream, &refused).await;
    if !busy_at_refusal {
        observe(3, seat, "working");
    }

    // Another conversation in the pane, or the conversation in another pane,
    // is not the seat.
    for (sequence, window) in [(4, ("a", "other")), (5, ("other", "a"))] {
        observe(sequence, window, "idle");
        assert!(
            timeout(Duration::from_millis(300), stream.next())
                .await
                .is_err(),
            "checked the Task for {window:?}"
        );
    }
    observe(6, seat, "working");

    let reads = &connections.deferred_page_reads;
    let before = reads.load(std::sync::atomic::Ordering::Relaxed);
    observe(7, seat, "idle");
    let woken = timeout(Duration::from_millis(300), stream.next()).await;
    let idle_reads = reads.load(std::sync::atomic::Ordering::Relaxed) - before;
    let woken = woken
        .unwrap_or_else(|_| {
            panic!(
                "busy at refusal {busy_at_refusal}: no check after the turn, {idle_reads} page reads"
            )
        })
        .unwrap()
        .unwrap();
    assert_eq!(woken.action.as_known(), Some(DeliveryAction::CheckRecovery));
    assert_eq!(woken.delivery_id, refused.delivery_id);
    assert!(idle_reads <= 2, "read {idle_reads} pages for one check");

    // One turn gives one early check. The next attempt waits for its time.
    if outcome == azami_formation::DeliveryRecoveryOutcome::Ready {
        let refused = refuse_task(fixture, generation, &mut stream, woken, refusal).await;
        await_scheduled(connections, &mut stream, &refused).await;
    } else {
        connections
            .complete_recovery_check(
                &transport.storage,
                "node",
                (generation, &woken.recovery_check_id, &woken.delivery_id),
                outcome,
                (&fixture.origin, &credential),
            )
            .await
            .unwrap();
        await_scheduled(connections, &mut stream, &refused).await;
        observe(8, seat, "working");
        observe(9, seat, "idle");
        assert!(
            timeout(Duration::from_millis(300), stream.next())
                .await
                .is_err(),
            "{outcome:?}: a second turn advanced the check again"
        );
        *connections.recovery_clock.lock().unwrap() = Some(now + Duration::from_secs(1));
        connections.wake_delivery_recovery("node", Some(generation));
        let scheduled = timeout(NORMAL_WAIT, stream.next())
            .await
            .expect("the scheduled check is kept")
            .unwrap()
            .unwrap();
        assert_eq!(
            scheduled.action.as_known(),
            Some(DeliveryAction::CheckRecovery)
        );
        assert_eq!(scheduled.delivery_id, refused.delivery_id);
    }
    assert_recovery_parked(connections, &mut stream).await;
}

/// Wait for the scan that records when a refused Task is next tried.
/// It runs in its own task and measures the delay from the clock it finds, so
/// advancing the clock first would postpone that attempt.
async fn await_scheduled(
    connections: &WorkerConnections,
    stream: &mut ServiceStream<Delivery>,
    refused: &Delivery,
) {
    timeout(NORMAL_WAIT, async {
        while connections
            .recovery_next_retry(&refused.delivery_id)
            .is_none()
        {
            assert!(
                timeout(Duration::from_millis(5), stream.next())
                    .await
                    .is_err(),
                "a refused Task was retried at once"
            );
        }
    })
    .await
    .expect("a refused Task publishes its next attempt");
    // The wait itself must not keep reading the Ledger.
    let reads = &connections.deferred_page_reads;
    let before = reads.load(std::sync::atomic::Ordering::Relaxed);
    assert!(
        timeout(Duration::from_millis(300), stream.next())
            .await
            .is_err()
    );
    let waiting_reads = reads.load(std::sync::atomic::Ordering::Relaxed) - before;
    // Only the timed scans, which run about once a second, may still read.
    assert!(
        waiting_reads < 10,
        "read {waiting_reads} pages while waiting"
    );
}

#[tokio::test]
async fn sqlite_an_unsent_report_after_a_seat_move_wakes_the_current_seat() {
    for agent in ["claude", "codex", "agy"] {
        for returned in [false, true] {
            Fixture::sqlite(async |fixture| {
                verify_unsent_report_wakes_the_moved_seat(fixture, agent, returned).await;
            })
            .await;
        }
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_an_unsent_report_after_a_seat_move_wakes_the_current_seat() {
    for returned in [false, true] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        Fixture::with_database(database.url())
            .await
            .run(async |fixture| {
                verify_unsent_report_wakes_the_moved_seat(fixture, "claude", returned).await;
            })
            .await;
    }
}

/// The seat changes conversations between admission and the unsent report. The
/// report alone must bring the Task to the current conversation.
async fn verify_unsent_report_wakes_the_moved_seat(fixture: &Fixture, agent: &str, returned: bool) {
    use azami_protocol::azami::v1::{DeliveryNativeRoute, DeliveryNonSubmissionReason};

    // Keep the new attempt several pages behind the timed scan.
    seed_completed_registrations(fixture, 0, 128).await;
    let window = "moving-window";
    fixture
        .seed_team("a", "owner", "a", "node", Some(window), None)
        .await;
    let run = RunId("a".into());
    let member = MemberId("leader".into());
    let transport = &fixture.transport;
    let connections = &transport.connections;
    let credential = digest("directory-worker");
    let generation = "unsent-after-move";
    connect(
        fixture,
        generation,
        &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
    )
    .await;
    let observe = |sequence: u64, session: &str, activity: &str| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "a".into(),
                                window_id: Some(window.into()),
                                session: ObservedSession {
                                    session_id: session.into(),
                                    agent_runtime_id: Some(agent.into()),
                                    activity: Some(activity.into()),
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
    observe(2, "a", "idle");
    let mut stream = transport
        .subscribe_node_deliveries(
            "node",
            generation,
            (&fixture.origin, credential),
            NORMAL_WAIT,
        )
        .unwrap();
    let mut caller = principal(&run);
    caller.binding.window_id = Some(window.into());
    crate::run_commands::create_task_with_authority(
        &transport.lifecycle,
        connections,
        caller,
        CreateAssignmentRequest {
            run_id: run.0.clone(),
            command_id: "unsent-after-move".into(),
            member_id: member.0.clone(),
            summary: "Follow the seat after an unsent input".into(),
            ..Default::default()
        },
        None,
        Some(transport),
    )
    .await
    .unwrap();
    let offer = timeout(NORMAL_WAIT, stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    // With the clock stopped, only the report can schedule the Task again.
    let now = Instant::now();
    let set_clock = |now| *connections.recovery_clock.lock().unwrap() = Some(now);
    set_clock(now);
    let current = if returned { "a" } else { "b" };
    let move_seats = async || {
        let sessions: &[&str] = if returned { &["b", "a"] } else { &["b"] };
        for (sequence, session) in (3..).zip(sessions.iter().copied()) {
            observe(sequence, session, "idle");
            let authority = azami_storage::RebindAuthority::Owner("owner");
            let (_, previous) = transport
                .storage
                .read_rebind_placement(&run, &authority, &member)
                .await
                .unwrap();
            let command = format!("move-{sequence}");
            transport
                .storage
                .rebind_member_with_delivery(
                    azami_storage::MemberRebind {
                        run: &run,
                        member: &member,
                        previous_placement: &previous,
                        destination: &SeatBinding {
                            node_id: "node".into(),
                            pane_id: "a".into(),
                            session_id: session.into(),
                            // A move that follows an observation names no window.
                            window_id: returned.then(|| window.into()),
                        },
                        binding_revision: &command,
                        command_id: &command,
                        occurred_at: now_ms().unwrap(),
                    },
                    authority,
                    azami_storage::RebindDelivery::Native,
                    async |_, _| Ok(((), Ok(Some(window.into())))),
                )
                .await
                .unwrap();
        }
    };
    let refused = refuse_task_after(
        fixture,
        generation,
        &mut stream,
        offer,
        (
            DeliveryNativeRoute::SessionSocket,
            DeliveryNonSubmissionReason::DeadlineExpired,
        ),
        move_seats,
    )
    .await;

    let recorded = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
    let continued = recorded
        .delivery_successor(&DeliveryId(refused.delivery_id.clone()))
        .unwrap_or_else(|| {
            panic!("{agent}, returned {returned}: the unsent report left the Task undelivered")
        })
        .clone();
    timeout(Duration::from_millis(800), async {
        while connections.recovery_next_retry(&continued.0).is_none() {
            assert!(
                timeout(Duration::from_millis(5), stream.next())
                    .await
                    .is_err()
            );
        }
    })
    .await
    .expect("the report must wake the current seat without waiting for the next scan");
    // The attempt keeps the delay earned by the refused one.
    set_clock(now + Duration::from_secs(2));
    connections.wake_delivery_recovery("node", Some(generation));
    let check = timeout(NORMAL_WAIT, stream.next())
        .await
        .expect("the current seat is checked when its delay ends")
        .unwrap()
        .unwrap();
    assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
    assert_eq!(check.delivery_id, continued.0);
    assert_eq!(check.expected_session_id, current);
    connections
        .complete_recovery_check(
            &transport.storage,
            "node",
            (generation, &check.recovery_check_id, &check.delivery_id),
            azami_formation::DeliveryRecoveryOutcome::Ready,
            (&fixture.origin, &credential),
        )
        .await
        .unwrap();
    let next = timeout(NORMAL_WAIT, stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(next.action.as_known(), Some(DeliveryAction::FencedHandOff));
    assert_eq!(next.assignment_id, refused.assignment_id);
    assert_eq!(next.delivery_id, check.delivery_id);
    assert_eq!(next.expected_session_id, current);

    // A notice that expires in the new seat is refused like any other offer.
    // The check that allowed this offer must not make it wait a minute.
    let reason = match agent {
        "agy" => DeliveryNonSubmissionReason::NoticeExpired,
        _ => DeliveryNonSubmissionReason::DeadlineExpired,
    };
    let mut now = now + Duration::from_secs(2);
    let mut next = next;
    let delays = if returned { [2, 4] } else { [1, 2] };
    for seconds in delays {
        let refused = refuse_task(
            fixture,
            generation,
            &mut stream,
            next,
            (DeliveryNativeRoute::SessionSocket, reason),
        )
        .await;
        await_scheduled(connections, &mut stream, &refused).await;
        set_clock(now + Duration::from_secs(seconds) - Duration::from_millis(1));
        connections.wake_delivery_recovery("node", Some(generation));
        assert!(
            timeout(Duration::from_millis(100), stream.next())
                .await
                .is_err(),
            "{agent}, returned {returned}: retried before {seconds} seconds"
        );
        now += Duration::from_secs(seconds);
        set_clock(now);
        connections.wake_delivery_recovery("node", Some(generation));
        next = timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap_or_else(|_| {
                panic!("{agent}, returned {returned}: not retried after {seconds} seconds")
            })
            .unwrap()
            .unwrap();
        assert_eq!(next.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert_eq!(next.expected_session_id, current);
    }

    if agent == "agy" {
        // A window that is busy at the scheduled time gets the Task once it is idle.
        let refused = refuse_task(
            fixture,
            generation,
            &mut stream,
            next,
            (
                DeliveryNativeRoute::SessionSocket,
                DeliveryNonSubmissionReason::Unavailable,
            ),
        )
        .await;
        await_scheduled(connections, &mut stream, &refused).await;
        observe(5, current, "working");
        now += Duration::from_secs(60);
        set_clock(now);
        connections.wake_delivery_recovery("node", Some(generation));
        assert!(
            timeout(Duration::from_millis(300), stream.next())
                .await
                .is_err(),
            "a busy window was offered the Task"
        );
        observe(6, current, "idle");
        next = timeout(NORMAL_WAIT, stream.next())
            .await
            .expect("the overdue attempt follows the next idle observation")
            .unwrap()
            .unwrap();
        assert_eq!(next.action.as_known(), Some(DeliveryAction::CheckRecovery));
    }

    // Input that may have arrived is never offered again, however long it waits.
    admit_task(fixture, generation, &mut stream, next).await;
    for seconds in [1, 2, 4, 60] {
        now += Duration::from_secs(seconds);
        set_clock(now);
        connections.wake_delivery_recovery("node", Some(generation));
        assert!(
            timeout(Duration::from_millis(100), stream.next())
                .await
                .is_err(),
            "{agent}, returned {returned}: offered an admitted Task again"
        );
    }
    assert_recovery_parked(connections, &mut stream).await;
}

/// Refuse a Task before input, after answering its recovery check if it has one.
/// Return the refused offer, which the next check names.
async fn refuse_task(
    fixture: &Fixture,
    generation: &str,
    stream: &mut ServiceStream<Delivery>,
    next: Delivery,
    (route, reason): (
        azami_protocol::azami::v1::DeliveryNativeRoute,
        azami_protocol::azami::v1::DeliveryNonSubmissionReason,
    ),
) -> Delivery {
    refuse_task_after(
        fixture,
        generation,
        stream,
        next,
        (route, reason),
        async || {},
    )
    .await
}

/// Refuse a Task like `refuse_task`, acting between its admission and the report.
async fn refuse_task_after(
    fixture: &Fixture,
    generation: &str,
    stream: &mut ServiceStream<Delivery>,
    next: Delivery,
    (route, reason): (
        azami_protocol::azami::v1::DeliveryNativeRoute,
        azami_protocol::azami::v1::DeliveryNonSubmissionReason,
    ),
    before_report: impl AsyncFnOnce(),
) -> Delivery {
    use azami_protocol::azami::v1::{
        DeliveryDeferralReason, DeliveryNonSubmission, ReportDeliveryDeferralRequest,
    };
    let (offer, admission_event_id) = admit_task(fixture, generation, stream, next).await;
    before_report().await;
    worker_call(
        fixture,
        "ReportDeliveryDeferral",
        encode_proto(&ReportDeliveryDeferralRequest {
            connection_generation: generation.into(),
            command_id: format!("worker-deferred:{}", offer.delivery_id),
            delivery_id: offer.delivery_id.clone(),
            reason: DeliveryDeferralReason::NoEligibleNativeRoute.into(),
            admission_event_id,
            non_submission: DeliveryNonSubmission {
                route: route.into(),
                reason: reason.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
        .unwrap(),
    )
    .await;
    offer
}

async fn worker_call(
    fixture: &Fixture,
    method: &str,
    body: axum::body::Bytes,
) -> axum::body::Bytes {
    fixture
        .rpc(&format!("WorkerService/{method}"), "directory-worker")
        .body(body)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap()
}

/// Admit a Task's input, after answering its recovery check if it has one.
/// Return the offer and its admission.
async fn admit_task(
    fixture: &Fixture,
    generation: &str,
    stream: &mut ServiceStream<Delivery>,
    next: Delivery,
) -> (Delivery, String) {
    use azami_protocol::azami::v1::{
        BeginDeliveryInputRequest, BeginDeliveryInputResponse, BindDeliverySessionRequest,
        BindDeliverySessionResponse,
    };
    let offer = if next.action.as_known() == Some(DeliveryAction::CheckRecovery) {
        fixture
            .transport
            .connections
            .complete_recovery_check(
                &fixture.transport.storage,
                "node",
                (generation, &next.recovery_check_id, &next.delivery_id),
                azami_formation::DeliveryRecoveryOutcome::Ready,
                (&fixture.origin, &digest("directory-worker")),
            )
            .await
            .unwrap();
        let offer = timeout(NORMAL_WAIT, stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(offer.action.as_known(), Some(DeliveryAction::FencedHandOff));
        offer
    } else {
        assert_eq!(next.action.as_known(), Some(DeliveryAction::FencedHandOff));
        next
    };
    let bound: BindDeliverySessionResponse = decode_proto(
        &worker_call(
            fixture,
            "BindDeliverySession",
            encode_proto(&BindDeliverySessionRequest {
                connection_generation: generation.into(),
                command_id: format!("worker-bind:{}:{generation}", offer.delivery_id),
                delivery_id: offer.delivery_id.clone(),
                session_id: offer.expected_session_id.clone(),
                native_session_id: Some(offer.expected_session_id.clone()),
                token_digest: vec![7; 32],
                ..Default::default()
            })
            .unwrap(),
        )
        .await,
    )
    .unwrap();
    let admitted: BeginDeliveryInputResponse = decode_proto(
        &worker_call(
            fixture,
            "BeginDeliveryInput",
            encode_proto(&BeginDeliveryInputRequest {
                connection_generation: generation.into(),
                delivery_id: offer.delivery_id.clone(),
                expected_session_id: offer.expected_session_id.clone(),
                bind_event_id: bound.event_id,
                ..Default::default()
            })
            .unwrap(),
        )
        .await,
    )
    .unwrap();
    (offer, admitted.admission_event_id)
}

#[tokio::test]
async fn a_waiting_task_names_a_working_shared_agent_instead_of_a_missing_observation() {
    use azami_protocol::azami::v1::{ReadInboxRequest, ReadRunStatusRequest};

    Fixture::sqlite(async |fixture| {
        let window = "agy-shared-window";
        fixture
            .seed_team("a", "owner", "a", "node", Some(window), None)
            .await;
        let run = RunId("a".into());
        let transport = &fixture.transport;
        let connections = &transport.connections;
        let generation = "agy-waiting-reason";
        connect(
            fixture,
            generation,
            &[azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY],
        )
        .await;
        let observe = |sequence: u64, session: Option<(&str, &str, &str)>| {
            let panes = session
                .map(|(session, agent, activity)| ObservedPane {
                    pane_id: "a".into(),
                    window_id: Some(window.into()),
                    session: ObservedSession {
                        session_id: session.into(),
                        agent_runtime_id: Some(agent.into()),
                        activity: Some(activity.into()),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                })
                .into_iter()
                .collect();
            connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: generation.into(),
                        sequence,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes,
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    },
                )
                .unwrap();
        };
        let mut caller = principal(&run);
        caller.binding.window_id = Some(window.into());
        observe(2, Some(("a", "agy", "working")));
        crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            connections,
            caller.clone(),
            CreateAssignmentRequest {
                run_id: run.0.clone(),
                command_id: "waits-for-agy".into(),
                member_id: "leader".into(),
                summary: "Wait for the current turn".into(),
                ..Default::default()
            },
            None,
            Some(transport),
        )
        .await
        .unwrap();

        for (sequence, session, expected) in [
            (3, Some(("a", "agy", "working")), "agent_working"),
            (4, None, "observation_unavailable"),
            (
                5,
                Some(("other", "agy", "working")),
                "observation_unavailable",
            ),
            (
                6,
                Some(("a", "claude", "working")),
                "observation_unavailable",
            ),
            (7, Some(("a", "agy", "working")), "agent_working"),
        ] {
            observe(sequence, session);
            let status = crate::formation_reads::read_status_with_entry(
                &transport.lifecycle,
                connections,
                &caller,
                ReadRunStatusRequest {
                    run_id: run.0.clone(),
                    ..Default::default()
                },
                None,
            )
            .await
            .unwrap()
            .body;
            let inbox = crate::formation_reads::read_inbox_with_entry(
                &transport.lifecycle,
                connections,
                &caller,
                ReadInboxRequest {
                    run_id: run.0.clone(),
                    member_id: "leader".into(),
                    open_only: true,
                    ..Default::default()
                },
                None,
            )
            .await
            .unwrap()
            .body;
            for recovery in [
                &status.delivery_recovery[0],
                &inbox.entries[0].delivery_recovery[0],
            ] {
                assert_eq!(
                    (recovery.state.as_str(), recovery.reason_code.as_str()),
                    ("waiting", expected),
                    "{session:?}"
                );
            }
        }
    })
    .await;
}
