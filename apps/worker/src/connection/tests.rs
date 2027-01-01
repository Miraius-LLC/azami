use super::*;

#[tokio::test(start_paused = true)]
async fn a_short_delivery_stall_recovers_but_a_long_stall_stops_renewals() {
    let started = Instant::now();
    let (polled, delivery_poll) = tokio::sync::watch::channel(started);
    let (sent, mut ticks) = tokio::sync::mpsc::unbounded_channel();
    let heartbeat = Duration::from_secs(5);
    let mut renewal = tokio::spawn(renew_worker(heartbeat, delivery_poll, move || {
        sent.send(Instant::now()).unwrap();
        std::future::ready(Ok(()))
    }));

    for seconds in [5, 10, 15, 20] {
        assert_eq!(
            ticks.recv().await.unwrap() - started,
            Duration::from_secs(seconds)
        );
    }
    // After a shorter stall, an idle but pollable loop can renew again.
    let resumed = Instant::now();
    polled.send_replace(resumed);
    for seconds in [5, 10, 15, 20] {
        assert_eq!(
            ticks.recv().await.unwrap() - resumed,
            Duration::from_secs(seconds)
        );
    }
    tokio::select! {
        Some(at) = ticks.recv() => panic!("renewed {} seconds after the last delivery poll", (at - resumed).as_secs()),
        result = &mut renewal => assert_eq!(result.unwrap(), ClientError::Unavailable),
    }
    assert_eq!(resumed.elapsed(), Duration::from_secs(25));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn heartbeat_continues_while_observation_storage_is_blocked() {
    use azami_plugin::{
        HostFuture, HostUnavailable, ObservationSubscription, Submission, SubmissionOutcome,
    };
    use std::{num::NonZeroU64, sync::mpsc};

    struct BlockedObservation {
        entered: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
    }
    impl WorkerHost for BlockedObservation {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            Box::pin(async {
                self.entered.send(()).unwrap();
                // Stand in for a synchronous window-pin write while the observation
                // future is polled by the connected delivery loop.
                self.release.lock().unwrap().recv().unwrap();
                Err(HostUnavailable)
            })
        }

        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            panic!("the heartbeat fixture never submits input")
        }
    }

    const HEARTBEAT: &str = "/azami.v1.WorkerService/WorkerHeartbeat";
    let (heartbeat, heartbeats) = mpsc::channel();
    let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_reply_gate(
        vec![
            (HEARTBEAT, "200 OK", "application/proto", Vec::new()),
            (HEARTBEAT, "", "", Vec::new()),
        ],
        crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES,
        |_| Duration::ZERO,
        "fixture-generation",
        move |index| {
            let heartbeat = heartbeat.clone();
            async move {
                if index > 0 {
                    heartbeat.send(()).unwrap();
                }
            }
        },
        3_000,
    )
    .await;
    let (entered, wait_for_write) = mpsc::channel();
    let (release, wait_for_release) = mpsc::channel();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let controller = tokio::task::spawn_blocking(move || {
        let budget = Duration::from_secs(2);
        wait_for_write.recv_timeout(budget).unwrap();
        let deadline = std::time::Instant::now() + budget;
        let count = (0..2)
            .take_while(|_| {
                heartbeats
                    .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                    .is_ok()
            })
            .count();
        stop.send(()).unwrap();
        release.send(()).unwrap();
        count
    });
    let mut reports = ObservationReports::for_host(
        Box::new(BlockedObservation {
            entered,
            release: Mutex::new(wait_for_release),
        }),
        worker.generation().into(),
        Arc::new(AgentCatalog::bundled().unwrap()),
    );
    let timing = azami_config::WorkerDeployment {
        heartbeat_interval_ms: NonZeroU64::new(25),
        ..Default::default()
    }
    .resolve()
    .unwrap();
    let mut shutdown = std::pin::pin!(async { stopped.await.unwrap() });
    let result = serve_connection(
        &worker,
        None,
        timing,
        shutdown.as_mut(),
        &mut false,
        ConnectionDelivery {
            deliver: &mut async |_, _, _| panic!("no offers in the fixture"),
            receipt_slot: &HookReceiptQueue::default(),
            #[cfg(unix)]
            worker_receipt: &Arc::default(),
            control: None,
        },
        (Some(&mut reports), &|_| {}, Arc::default(), None),
    )
    .await;
    let count = controller.await.unwrap();
    if count == 2 {
        assert_eq!(server.await.unwrap().len(), 2);
    } else {
        server.abort();
    }
    assert!(matches!(result, ConnectionEnd::Stopped(Ok(()))));
    assert_eq!(count, 2, "heartbeats received during the blocked write");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn a_stop_before_the_receipt_replay_ends_reports_an_untaken_task() {
    let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_reply_gate(
        vec![(
            "/azami.v1.WorkerService/ReportDeliveryDeferral",
            "200 OK",
            "application/proto",
            b"\x0a\x08deferred".to_vec(),
        )],
        crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES,
        |_| Duration::ZERO,
        "fixture-generation",
        |_| std::future::ready(()),
        3_000,
    )
    .await;
    crate::antigravity::hold_untaken_task("fixture-generation", "delivery:task");
    let mut shutdown = std::pin::pin!(std::future::ready(()));
    let result = serve_connection(
        &worker,
        None,
        azami_config::WorkerDeployment::default().resolve().unwrap(),
        shutdown.as_mut(),
        &mut false,
        ConnectionDelivery {
            deliver: &mut async |_, _, _| panic!("no offers in the fixture"),
            receipt_slot: &HookReceiptQueue::default(),
            worker_receipt: &Arc::default(),
            control: None,
        },
        (None, &|_| {}, Arc::default(), None),
    )
    .await;
    assert!(matches!(result, ConnectionEnd::Stopped(Ok(()))));
    let bodies = tokio::time::timeout(Duration::from_secs(1), server)
        .await
        .expect("the stop must report the untaken Task")
        .unwrap();
    assert!(bodies[0].windows(13).any(|part| part == b"delivery:task"));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn a_stop_while_observations_are_prepared_reports_an_untaken_task() {
    use azami_plugin::{
        HostFuture, HostUnavailable, ObservationSubscription, Submission, SubmissionOutcome,
    };

    struct WaitingObservation(Arc<Notify>);
    impl WorkerHost for WaitingObservation {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            self.0.notify_one();
            Box::pin(pending())
        }

        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            panic!("the fixture never submits input")
        }
    }

    let capabilities = [
        crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES,
        &["worker.observations", "worker.observation-continuity"],
    ]
    .concat();
    let (client, server) = crate::delivery::tests::fixture_server(
        vec![
            (
                "/azami.v1.WorkerService/SubscribeDeliveries",
                "200 OK",
                "application/connect+proto",
                b"\x02\0\0\0\x02{}".to_vec(),
            ),
            (
                "/azami.v1.WorkerService/ReportDeliveryDeferral",
                "200 OK",
                "application/proto",
                b"\x0a\x08deferred".to_vec(),
            ),
        ],
        &capabilities,
        |_| Duration::ZERO,
        "fixture-generation",
        |_| std::future::ready(()),
        3_000,
    )
    .await;
    crate::antigravity::hold_untaken_task("earlier-generation", "delivery:task");
    let preparing = Arc::new(Notify::new());
    let data = tempfile::tempdir().unwrap();
    let result = run_managed_connection(
        &client,
        azami_config::WorkerDeployment::default().resolve().unwrap(),
        Box::new(WaitingObservation(preparing.clone())),
        (preparing.notified(), |_| {}),
        async |_, _, _| panic!("no offers in the fixture"),
        ManagedConnection {
            ready: tokio::sync::mpsc::channel(1).0,
            retirements: tokio::sync::mpsc::channel(1).1,
            admission: None,
            receipt_data_directory: data.path().into(),
        },
    )
    .await;
    assert_eq!(result, Ok(()));
    let bodies = tokio::time::timeout(Duration::from_secs(1), server)
        .await
        .expect("the stop must report the untaken Task")
        .unwrap();
    assert!(bodies[1].windows(13).any(|part| part == b"delivery:task"));
}

#[test]
fn transient_connection_loss_reconnects_but_retirement_refusal_does_not() {
    use azami_client::MemberBindingFailure as Binding;
    use azami_client::WorkerRetirementRefusal as Refusal;
    for transient in [
        ClientError::Unavailable,
        ClientError::DeadlineExceeded,
        ClientError::LedgerReaderUnavailable,
        ClientError::LedgerReaderDeadlineExceeded,
        ClientError::MemberBinding(Binding::ObservationUnavailable(None)),
        ClientError::MemberBinding(Binding::PreparationTimedOut),
        ClientError::MemberBinding(Binding::ExchangeTimedOut),
        ClientError::MemberBinding(Binding::VerificationTimedOut(None)),
    ] {
        assert!(should_reconnect(transient), "{transient:?}");
    }
    assert!(should_reconnect(ClientError::OutcomeUnknown));
    for terminal in [
        ClientError::AuthenticationFailed,
        ClientError::RemoteAuthenticationRejected,
        ClientError::ProtocolIncompatible,
        ClientError::MemberBinding(Binding::BindingChanged),
        ClientError::MemberCredentialRejected,
        ClientError::ServerErrorUnknown,
    ] {
        assert!(!should_reconnect(terminal), "{terminal:?}");
    }
    for refusal in [
        Refusal::Unsupported,
        Refusal::Stale,
        Refusal::PendingEvidence,
    ] {
        assert!(!should_reconnect(ClientError::WorkerRetirement(refusal)));
    }
}

#[test]
fn a_reader_gate_defers_one_receipt_with_a_bounded_backoff() {
    let deferred = &mut PendingHookReceipt::new(RecordDeliveryReceiptRequest::default());
    let ready = PendingHookReceipt::new(RecordDeliveryReceiptRequest::default());
    let mut now = Instant::now();
    for delay in [250, 500, 1000, 2000, 4000, 5000, 5000] {
        deferred.defer(now);
        assert_eq!(deferred.retry_at, now + Duration::from_millis(delay));
        assert!(ready.retry_at <= now);
        now = deferred.retry_at;
    }
}

#[tokio::test]
async fn a_full_hook_receipt_queue_pauses_intake_until_a_receipt_settles() {
    let slot = HookReceiptQueue::default();
    for id in 0..MAX_PENDING_RECEIPTS {
        slot.push(RecordDeliveryReceiptRequest {
            command_id: id.to_string(),
            ..Default::default()
        });
    }
    let (received, mut observed) = tokio::sync::oneshot::channel();
    let mut received = Some(received);
    let (diagnostic, mut diagnostics) = tokio::sync::mpsc::unbounded_channel();
    let intake = crate::diagnostics::with_sink(
        move |priority, line| diagnostic.send((priority, line)).unwrap(),
        slot.collect(
            async || {
                if let Some(received) = received.take() {
                    received.send(()).unwrap();
                    return Ok(RecordDeliveryReceiptRequest {
                        command_id: "next".into(),
                        ..Default::default()
                    }
                    .into());
                }
                pending().await
            },
            Duration::from_millis(1),
        ),
    );
    tokio::pin!(intake);
    for _ in 0..2 {
        tokio::select! {
            biased;
            result = &mut intake => panic!("intake stopped: {result:?}"),
            () = std::future::ready(()) => {}
        }
        slot.settled.notify_one();
    }
    let (priority, line) = diagnostics.try_recv().unwrap();
    assert_eq!(priority, Priority::Routine);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&line).unwrap(),
        serde_json::json!({"event": "hook_receipt_intake_waiting", "reason": "queue_full"})
    );
    assert!(diagnostics.try_recv().is_err());
    assert_eq!(
        observed.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    );

    slot.pending.lock().unwrap().pop_front().unwrap();
    slot.settled.notify_one();
    tokio::select! {
        biased;
        result = &mut intake => panic!("intake stopped: {result:?}"),
        result = &mut observed => result.unwrap(),
        () = std::future::ready(()) => panic!("intake did not resume"),
    }
    let pending = slot.pending.lock().unwrap();
    assert_eq!(pending.len(), MAX_PENDING_RECEIPTS);
    assert_eq!(pending.back().unwrap().request.command_id, "next");
}

fn handoff_gate() -> DeliveryInputGate {
    DeliveryInputGate::for_offer(
        &Delivery {
            delivery_id: "first".into(),
            action: azami_client::DeliveryAction::FencedHandOff.into(),
            ..Delivery::default()
        },
        "generation",
    )
}

#[test]
fn retry_delay_doubles_until_the_cap_and_saturates() {
    let maximum = Duration::from_millis(250);
    let mut delay = Duration::from_millis(100);
    for expected in [200, 250, 250] {
        delay = next_retry_delay(delay, maximum);
        assert_eq!(delay, Duration::from_millis(expected));
    }
    assert_eq!(
        next_retry_delay(Duration::MAX / 2 + Duration::from_nanos(1), Duration::MAX),
        Duration::MAX,
    );
}

#[test]
fn reconnect_jitter_stays_within_the_current_delay_and_cap() {
    let maximum = Duration::from_millis(250);
    for millis in [100, 200, 250] {
        let delay = Duration::from_millis(millis);
        let upper = delay.saturating_mul(2).min(maximum);
        assert!((delay..=upper).contains(&reconnect_wait(delay, maximum)));
    }
    assert_eq!(reconnect_wait(maximum, maximum), maximum);
}

#[tokio::test]
async fn shutdown_reports_a_retained_receipt_without_waiting_for_connection() {
    use tokio::{net::TcpListener, sync::oneshot, time::timeout};

    // Leave the local endpoint open without answering the Worker handshake.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Client::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        30_000,
        azami_client::Credential::Worker("fixture-worker".into()),
    )
    .unwrap();
    let timing = azami_config::WorkerDeployment::default().resolve().unwrap();

    for delivery_id in [Some("retained-delivery"), None] {
        let (request_stop, stop) = oneshot::channel();
        let mut request_stop = Some(request_stop);
        let mut diagnostics = Vec::new();
        let lifecycle = std::cell::RefCell::new(Vec::new());
        let run = run_connection_inner(
            &client,
            timing,
            None,
            async { stop.await.unwrap() },
            (
                |_| panic!("the handshake must not complete"),
                |event| lifecycle.borrow_mut().push(event),
            ),
            async |_, _, _| panic!("shutdown must not send input"),
            (
                true,
                async || {
                    let Some(request_stop) = request_stop.take() else {
                        return pending().await;
                    };
                    request_stop.send(()).unwrap();
                    match delivery_id {
                        Some(delivery_id) => Ok(RecordDeliveryReceiptRequest {
                            receipt: azami_client::DeliveryReceipt {
                                delivery_id: delivery_id.into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }
                        .into()),
                        None => pending().await,
                    }
                },
                |diagnostic| diagnostics.push(diagnostic),
                HookReceiptQueue::default(),
            ),
        );
        assert_eq!(timeout(Duration::from_secs(2), run).await, Ok(Ok(())));
        assert_eq!(*lifecycle.borrow(), [WorkerLifecycle::Stopping]);
        assert_eq!(
            diagnostics,
            delivery_id
                .map(|id| UnconfirmedHookReceipt {
                    delivery_id: id.into(),
                    saved_locally: false,
                })
                .into_iter()
                .collect::<Vec<_>>()
        );
    }
}

#[tokio::test]
async fn a_transient_hook_accept_error_does_not_stop_receipt_intake() {
    let slot = HookReceiptQueue::default();
    let expected = RecordDeliveryReceiptRequest {
        command_id: "hook-turn-started:after-accept-error".into(),
        ..Default::default()
    };
    let mut inputs = [Err(ClientError::Unavailable), Ok(expected.clone())].into_iter();
    let intake = slot.collect(
        async || match inputs.next() {
            Some(input) => input.map(ReceiptIntake::from),
            None => pending().await,
        },
        Duration::ZERO,
    );
    let result = tokio::select! {
        result = intake => result.map(|()| None),
        () = slot.ready.notified() => Ok(slot.pending.lock().unwrap().front().map(|item| item.request.clone())),
    };
    assert_eq!(result, Ok(Some(expected)));

    let stopped = slot.collect(
        async || Err(ClientError::InvalidConfiguration),
        Duration::ZERO,
    );
    assert_eq!(stopped.await, Err(ClientError::InvalidConfiguration));
}

#[tokio::test]
async fn an_unacknowledged_hook_receipt_is_retried_without_another_socket_read() {
    let stop = tokio::sync::Notify::new();
    let request = RecordDeliveryReceiptRequest {
        command_id: "hook-turn-started:delivery".into(),
        ..Default::default()
    };
    let slot = HookReceiptQueue::default();
    let mut local_report = Some(request.clone());
    let intake = slot.collect(
        async || match local_report.take() {
            Some(request) => Ok(request.into()),
            None => pending().await,
        },
        Duration::ZERO,
    );
    let reconnect = async {
        let failed = forward_receipts(&stop, &slot, async |submitted| {
            assert_eq!(submitted, request);
            Err(ClientError::Unavailable)
        })
        .await;
        assert_eq!(failed, Err(ClientError::Unavailable));

        // A later subscription can also disappear while the RPC is
        // outstanding, leaving the same request for the next connection.
        {
            let (submitted, started) = tokio::sync::oneshot::channel();
            let mut submitted = Some(submitted);
            let losing_ack = forward_receipts(&stop, &slot, async |candidate| {
                assert_eq!(candidate, request);
                submitted.take().unwrap().send(()).unwrap();
                pending().await
            });
            tokio::select! {
                result = losing_ack => panic!("Receipt completed before EOF: {result:?}"),
                result = started => result.unwrap(),
            }
        }

        let recovered = forward_receipts(&stop, &slot, async |submitted| {
            assert_eq!(submitted, request);
            stop.notify_one();
            Ok(())
        })
        .await;
        assert_eq!(recovered, Ok(()));
    };
    tokio::select! {
        biased;
        () = reconnect => {}
        result = intake => panic!("socket intake stopped: {result:?}"),
    }
}

#[tokio::test]
async fn a_reader_gate_holds_the_receipt_for_retry() {
    let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![
        (
            "/azami.v1.WorkerService/RecordDeliveryReceipt",
            "400 Bad Request",
            "application/json",
            br#"{"code":"failed_precondition","message":"delivery_receipt_evidence_invalid"}"#
                .to_vec(),
        ),
        (
            "/azami.v1.WorkerService/RecordDeliveryReceipt",
            "409 Conflict",
            "application/json",
            br#"{"code":"already_exists","message":"ledger_command_conflict"}"#.to_vec(),
        ),
        (
            "/azami.v1.WorkerService/RecordDeliveryReceipt",
            "400 Bad Request",
            "application/json",
            br#"{"code":"failed_precondition","message":"ledger_event_kind_unavailable"}"#.to_vec(),
        ),
        (
            "/azami.v1.WorkerService/RecordDeliveryReceipt",
            "200 OK",
            "application/proto",
            b"\x0a\x08recorded".to_vec(),
        ),
        (
            "/azami.v1.WorkerService/RecordDeliveryReceipt",
            "200 OK",
            "application/proto",
            b"\x0a\x07retried".to_vec(),
        ),
    ])
    .await;
    use azami_client::{DeliveryReceipt, ReceiptSource, ReceiptStage};
    let stop = tokio::sync::Notify::new();
    let mut offers = [
        "wrong-session",
        "conflicting-replay",
        "old-reader",
        "right-session",
    ]
    .into_iter();
    let slot = HookReceiptQueue::default();
    let intake = slot.collect(
        async || {
            let Some(id) = offers.next() else {
                return pending().await;
            };
            Ok(RecordDeliveryReceiptRequest {
                command_id: id.into(),
                receipt: DeliveryReceipt {
                    delivery_id: id.into(),
                    stage: ReceiptStage::TurnStarted.into(),
                    source: ReceiptSource::AgentHook.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into())
        },
        Duration::ZERO,
    );
    let submit = forward_receipts(&stop, &slot, async |request| {
        let id = request.command_id.clone();
        let event = worker.record_delivery_receipt(request).await?;
        match event.as_str() {
            "recorded" => assert_eq!(id, "right-session"),
            "retried" => {
                assert_eq!(id, "old-reader");
                stop.notify_one();
            }
            _ => panic!("unexpected fixture event: {event}"),
        }
        Ok(())
    });
    tokio::select! {
        biased;
        result = submit => result.unwrap(),
        result = intake => panic!("socket intake stopped: {result:?}"),
    }
    server.await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn shutdown_leaves_saved_hook_receipts_for_the_replacement_worker() {
    use azami_client::{DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage};

    let root = tempfile::tempdir().unwrap();
    let mut store = ReceiptStore::open(root.path(), "http://127.0.0.1:7420").unwrap();
    store.select_node("worker").unwrap();
    let request = RecordDeliveryReceiptRequest {
        command_id: "hook-turn-started:pending".into(),
        receipt: DeliveryReceipt {
            delivery_id: "pending".into(),
            stage: ReceiptStage::TurnStarted.into(),
            source: ReceiptSource::AgentHook.into(),
            ..Default::default()
        }
        .into(),
        hook_evidence: DeliveryHookEvidence {
            session_id: "fixture".into(),
            token_digest: vec![3; 32],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    store.save(&request).unwrap();
    let receipts = HookReceiptQueue::from_store(store).unwrap();
    let stop = Notify::new();
    stop.notify_one();
    forward_receipts(&stop, &receipts, async |_| {
        panic!("shutdown must leave saved receipts for the replacement Worker")
    })
    .await
    .unwrap();
    assert!(
        receipts
            .shutdown_diagnostic()
            .unwrap()
            .to_string()
            .contains("saved locally for retry by the replacement Worker")
    );
    drop(receipts);
    let reopened = ReceiptStore::open(root.path(), "http://127.0.0.1:7420").unwrap();
    assert_eq!(reopened.load().unwrap(), [request]);
}

#[tokio::test]
async fn losing_heartbeat_during_shutdown_still_waits_for_started_reports() {
    let (failed, failed_rx) = tokio::sync::oneshot::channel();
    let deliver = async {
        failed_rx.await.unwrap();
        Err(ClientError::OutcomeUnknown)
    };
    let renew = async {
        failed.send(()).unwrap();
        ClientError::Unavailable
    };
    let result = drain_connection(deliver, std::future::ready(Ok(())), renew).await;
    assert_eq!(result, Err(ClientError::OutcomeUnknown));
}

#[cfg(unix)]
#[tokio::test]
async fn shutdown_keeps_heartbeat_and_drains_the_in_flight_hook_receipt() {
    use crate::hook_receipts::{Listener, forward};
    use azami_message::DeliveryFrame;
    use std::os::unix::fs::PermissionsExt as _;
    use tokio::sync::{Notify, oneshot};

    for result in [Ok(()), Err(ClientError::OutcomeUnknown)] {
        let root = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .unwrap();
        let path = root.path().join("hooks/receipt.sock");
        {
            let listener = Listener::bind(&path).unwrap();
            let prompt = DeliveryFrame::new("delivery", &"a".repeat(64))
                .unwrap()
                .append_to("prompt");
            forward(&path, "session", &prompt).await;

            let stopping = Notify::new();
            let (started, started_rx) = oneshot::channel();
            let (release, release_rx) = oneshot::channel();
            let (heartbeat, heartbeat_rx) = oneshot::channel();
            let mut started = Some(started);
            let mut release_rx = Some(release_rx);
            let slot = HookReceiptQueue::default();
            slot.push(listener.receive(Duration::from_secs(1)).await.unwrap());
            let drain = forward_receipts(
                &stopping,
                &slot,
                async |request: RecordDeliveryReceiptRequest| {
                    assert_eq!(request.receipt.as_option().unwrap().delivery_id, "delivery");
                    started.take().unwrap().send(()).unwrap();
                    release_rx.take().unwrap().await.unwrap()
                },
            );
            tokio::pin!(drain, started_rx);
            tokio::select! {
                result = &mut drain => panic!("hook receipt ended before shutdown: {result:?}"),
                result = &mut started_rx => result.unwrap(),
            }
            stopping.notify_one();
            let renew = async {
                heartbeat.send(()).unwrap();
                pending::<ClientError>().await
            };
            let drained = drain_connection(std::future::ready(Ok(())), drain, renew);
            let release_after_heartbeat = async {
                heartbeat_rx.await.unwrap();
                release.send(result).unwrap();
            };
            let (drained, ()) = tokio::join!(drained, release_after_heartbeat);
            assert_eq!(drained, result);
            assert_eq!(
                slot.shutdown_diagnostic(),
                result.err().map(|_| UnconfirmedHookReceipt {
                    delivery_id: "delivery".into(),
                    saved_locally: false,
                })
            );
        }
    }
}

#[tokio::test]
async fn graceful_shutdown_drains_the_delivery_report_with_its_subscription_live() {
    use std::cell::Cell;

    let live = Cell::new(true);
    let result = finish_delivery_interruption(
        Ok(()),
        None,
        async {
            assert!(live.get());
            Err(ClientError::OutcomeUnknown)
        },
        core::mem::DropGuard::new(&live, |live| live.set(false)),
    )
    .await;
    assert!(matches!(
        result,
        ConnectionEnd::Stopped(Err(ClientError::OutcomeUnknown))
    ));
    assert!(!live.get());
}

#[tokio::test]
async fn eof_wins_before_ready_input_and_keeps_the_next_offer_pending() {
    let gate = handoff_gate();
    let mut queued = QueuedOffers::default();
    let mut incoming = Some(Delivery {
        delivery_id: "next".into(),
        ..Delivery::default()
    });
    let attempt = async {
        panic!("an available EOF must close the gate before polling input");
    };
    tokio::pin!(attempt);
    let outcome = supervise_delivery(
        async || Ok(incoming.take()),
        async |_| panic!("no offer overflows"),
        pending(),
        attempt.as_mut(),
        &gate,
        &mut queued,
        &mut None,
    )
    .await;
    assert!(matches!(
        outcome,
        DeliveryStep::Interrupted {
            reason: Err(ClientError::Unavailable),
            completed: None,
            ..
        }
    ));
    assert!(!gate.is_open());
    assert_eq!(queued.take().unwrap().delivery_id, "next");
}
#[tokio::test]
async fn ready_eof_closes_input_and_preserves_a_ready_terminal_refusal() {
    let gate = handoff_gate();
    let mut queued = QueuedOffers::default();
    let attempt = async {
        assert!(!gate.is_open());
        Err(ClientError::ProtocolIncompatible)
    };
    tokio::pin!(attempt);
    let outcome = supervise_delivery(
        async || Ok(None),
        async |_| panic!("no offer overflows"),
        pending(),
        attempt.as_mut(),
        &gate,
        &mut queued,
        &mut None,
    )
    .await;
    let DeliveryStep::Interrupted {
        reason: interruption,
        completed: None,
        ..
    } = outcome
    else {
        panic!("EOF must be processed before the ready handler");
    };
    assert_eq!(interruption, Err(ClientError::Unavailable));
    let error = interrupted_delivery_result(interruption, attempt.await).unwrap_err();
    assert_eq!(error, ClientError::ProtocolIncompatible);
    assert!(!error.retry_safe());
}

#[tokio::test]
async fn shutdown_during_capacity_report_ends_the_connection_after_delivery_completion() {
    let stopping = std::cell::Cell::new(false);
    let gate = handoff_gate();
    let mut queued = full_work_queue("next");
    let delivery = poll_fn(|_| {
        if gate.is_open() {
            Poll::Pending
        } else {
            Poll::Ready(Ok(()))
        }
    });
    tokio::pin!(delivery);
    let stop = poll_fn(|_| {
        if stopping.get() {
            Poll::Ready(Ok(()))
        } else {
            Poll::Pending
        }
    });
    let mut capacity_report = None;
    let outcome = supervise_delivery(
        async || Ok(Some(Delivery::default())),
        async |_| {
            poll_fn(|cx| {
                if stopping.replace(true) {
                    return Poll::Ready(Err(ClientError::OutcomeUnknown));
                }
                cx.waker().wake_by_ref();
                Poll::Pending
            })
            .await
        },
        stop,
        delivery.as_mut(),
        &gate,
        &mut queued,
        &mut capacity_report,
    )
    .await;

    assert!(matches!(
        outcome,
        DeliveryStep::Interrupted {
            reason: Ok(()),
            completed: None,
        }
    ));
    assert!(!gate.is_open());
    let (delivery, report) = tokio::join!(delivery, settle_capacity_report(&mut capacity_report));
    assert_eq!(delivery, Ok(()));
    assert_eq!(report, Err(ClientError::OutcomeUnknown));
    assert!(capacity_report.is_none());
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn begin_delivery_input_returns_a_typed_destination_refusal() {
    let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![(
        "/azami.v1.WorkerService/BeginDeliveryInput",
        "400 Bad Request",
        "application/json",
        br#"{"code":"failed_precondition","message":"delivery_destination_changed"}"#.to_vec(),
    )])
    .await;
    let refusal = worker
        .begin_delivery_input("delivery", "session", "bind")
        .await
        .unwrap_err();
    assert!(delivery_refused(&refusal));
    assert_eq!(refusal.code(), "delivery_destination_changed");
    server.await.unwrap();
}

#[tokio::test]
async fn a_delivery_local_refusal_does_not_override_eof() {
    // Obtain the same typed rejection over the portable pre-admission RPC.
    let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![(
        "/azami.v1.WorkerService/ReportDeliveryDeferral",
        "400 Bad Request",
        "application/json",
        br#"{"code":"failed_precondition","message":"delivery_destination_changed"}"#.to_vec(),
    )])
    .await;
    let refusal = worker
        .report_delivery_deferral(azami_client::ReportDeliveryDeferralRequest {
            command_id: "worker-deferred:delivery".into(),
            delivery_id: "delivery".into(),
            reason: azami_client::DeliveryDeferralReason::WorkerAtCapacity.into(),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert!(delivery_refused(&refusal));
    assert_eq!(refusal.code(), "delivery_destination_changed");
    let result = interrupted_delivery_result(Err(ClientError::Unavailable), Err(refusal));
    assert_eq!(result, Err(ClientError::Unavailable));
    assert_eq!(
        interrupted_delivery_result(
            Err(ClientError::Unavailable),
            Err(ClientError::DeliveryPayloadSizeUnsupported),
        ),
        Err(ClientError::Unavailable)
    );
    server.await.unwrap();
}

#[tokio::test]
async fn a_lost_begin_response_allows_reconnect_without_retrying_admission() {
    let gate = handoff_gate();
    let mut queued = QueuedOffers::default();
    let attempt = async {
        assert!(!gate.is_open());
        Err(ClientError::OutcomeUnknown)
    };
    tokio::pin!(attempt);
    let outcome = supervise_delivery(
        async || Ok(None),
        async |_| panic!("no offer overflows"),
        pending(),
        attempt.as_mut(),
        &gate,
        &mut queued,
        &mut None,
    )
    .await;
    let DeliveryStep::Interrupted {
        reason,
        completed: None,
        ..
    } = outcome
    else {
        panic!("EOF must close the gate before draining the lost response");
    };
    assert!(!ClientError::OutcomeUnknown.retry_safe());
    assert!(should_reconnect(ClientError::OutcomeUnknown));
    let failure = interrupted_delivery_result(reason, attempt.await).unwrap_err();
    assert!(should_reconnect(failure));
    assert!(!gate.is_open());
}

#[tokio::test]
async fn rejected_bind_does_not_disconnect_other_seats() {
    use azami_client::BindDeliverySessionRequest;

    let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![(
        "/azami.v1.WorkerService/BindDeliverySession",
        "400 Bad Request",
        "application/json",
        br#"{"code":"failed_precondition","message":"delivery_invalid_transition"}"#.to_vec(),
    )])
    .await;
    let gate = handoff_gate();
    let mut queued = QueuedOffers::default();
    let attempt = async {
        worker
            .bind_delivery_session(BindDeliverySessionRequest {
                command_id: "bind:fixture".into(),
                delivery_id: "first".into(),
                session_id: "session".into(),
                ..Default::default()
            })
            .await
            .map(|_| ())
    };
    tokio::pin!(attempt);
    let result = supervise_delivery(
        async || pending().await,
        async |_| panic!("no offer overflows"),
        pending(),
        attempt.as_mut(),
        &gate,
        &mut queued,
        &mut None,
    )
    .await;
    let DeliveryStep::Completed(Err(failure)) = result else {
        panic!("the Bind response must arrive while the subscription is still live");
    };
    assert_eq!(server.await.unwrap().len(), 1, "Bind was the only RPC");
    assert_eq!(failure.code(), "delivery_invalid_transition");
    assert!(!failure.retry_safe());
    for connection_failure in [
        ClientError::RemoteAuthenticationRejected,
        ClientError::MemberCredentialRejected,
        ClientError::Unavailable,
        ClientError::DeadlineExceeded,
        ClientError::OutcomeUnknown,
        ClientError::ProtocolIncompatible,
    ] {
        assert!(!crate::delivery::admission_refused(connection_failure));
    }
    assert!(
        crate::delivery::admission_refused(failure),
        "the pre-input Bind refusal must stay local to its offer: {failure:?}"
    );
}

#[tokio::test]
async fn expired_bind_and_receipt_reconnect_without_repeating_either_rpc() {
    use azami_client::{BindDeliverySessionRequest, RecordDeliveryReceiptRequest};

    let response_for = |path| {
        (
            path,
            "400 Bad Request",
            "application/json",
            br#"{"code":"failed_precondition","message":"worker_delivery_connection_expired"}"#
                .to_vec(),
        )
    };
    let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![
        response_for("/azami.v1.WorkerService/BindDeliverySession"),
        response_for("/azami.v1.WorkerService/RecordDeliveryReceipt"),
    ])
    .await;
    for failure in [
        worker
            .bind_delivery_session(BindDeliverySessionRequest::default())
            .await
            .unwrap_err(),
        worker
            .record_delivery_receipt(RecordDeliveryReceiptRequest::default())
            .await
            .unwrap_err(),
    ] {
        assert_eq!(failure.code(), "worker_delivery_connection_expired");
        assert!(!failure.retry_safe());
        assert!(!crate::delivery::admission_refused(failure));
        assert!(should_reconnect(failure));
    }
    server.await.unwrap();
}

#[tokio::test]
async fn an_expired_capacity_report_reconnects_without_retrying_delivery() {
    let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![(
        "/azami.v1.WorkerService/ReportDeliveryDeferral",
        "400 Bad Request",
        "application/json",
        br#"{"code":"failed_precondition","message":"worker_delivery_connection_expired"}"#
            .to_vec(),
    )])
    .await;
    let gate = handoff_gate();
    let mut queued = full_work_queue("second");
    let attempt = poll_fn(|_| {
        if gate.is_open() {
            Poll::Pending
        } else {
            Poll::Ready(Ok(()))
        }
    });
    tokio::pin!(attempt);
    let outcome = supervise_delivery(
        async || {
            Ok(Some(Delivery {
                delivery_id: "third".into(),
                expected_session_id: "session".into(),
                action: azami_client::DeliveryAction::FencedHandOff.into(),
                ..Delivery::default()
            }))
        },
        async |offer| defer_capacity_offer(&worker, offer).await,
        pending(),
        attempt.as_mut(),
        &gate,
        &mut queued,
        &mut None,
    )
    .await;
    let DeliveryStep::Interrupted {
        reason: interruption,
        completed: None,
        ..
    } = outcome
    else {
        panic!("generation loss must close the input gate");
    };
    let error = interrupted_delivery_result(interruption, attempt.await).unwrap_err();
    assert!(!error.retry_safe());
    assert!(should_reconnect(error));
    server.await.unwrap();
}

#[tokio::test]
async fn eof_after_the_last_overflow_closes_the_gate_before_input_can_start() {
    let gate = handoff_gate();
    let mut queued = full_work_queue("next");
    let mut last = Some(Delivery {
        delivery_id: "last".into(),
        ..Delivery::default()
    });
    let attempt = async {
        panic!("the queued EOF must win over an already-ready input handler");
    };
    tokio::pin!(attempt);
    let outcome = supervise_delivery(
        async || Ok(last.take()),
        async |offer: Delivery| {
            assert_eq!(offer.delivery_id, "last");
            Ok(())
        },
        pending(),
        attempt.as_mut(),
        &gate,
        &mut queued,
        &mut None,
    )
    .await;
    assert!(matches!(
        outcome,
        DeliveryStep::Interrupted {
            reason: Err(ClientError::Unavailable),
            completed: None,
            ..
        }
    ));
    assert!(!gate.is_open());
}

#[tokio::test]
async fn eof_during_capacity_reporting_closes_before_polling_the_handler_again() {
    let gate = handoff_gate();
    let mut queued = full_work_queue("next");
    let eof = std::cell::Cell::new(false);
    let attempt = poll_fn(|_| {
        assert!(
            !eof.get(),
            "EOF must close the gate before another input poll"
        );
        Poll::Pending::<Result<(), ClientError>>
    });
    tokio::pin!(attempt);
    let outcome = supervise_delivery(
        async || Ok((!eof.get()).then(Delivery::default)),
        async |_| {
            eof.set(true);
            Ok(())
        },
        pending(),
        attempt.as_mut(),
        &gate,
        &mut queued,
        &mut None,
    )
    .await;
    assert!(matches!(
        outcome,
        DeliveryStep::Interrupted {
            reason: Err(ClientError::Unavailable),
            completed: None,
            ..
        }
    ));
    assert!(!gate.is_open());
}

#[tokio::test]
async fn sustained_offers_cannot_starve_the_current_delivery() {
    let gate = handoff_gate();
    let mut queued = full_work_queue("2");
    let mut next_id = 3;
    let deferrals = std::cell::RefCell::new(Vec::new());
    let mut polls = 0;
    let attempt = poll_fn(|_| {
        assert!(gate.is_open());
        polls += 1;
        match polls {
            1 => Poll::Pending,
            2 => Poll::Ready(Ok(())),
            _ => panic!("a completed delivery must not be polled again"),
        }
    });
    tokio::pin!(attempt);
    let outcome = supervise_delivery(
        async || {
            assert!(next_id <= 5, "offer traffic starved the current delivery");
            let id = next_id;
            next_id += 1;
            Ok(Some(Delivery {
                delivery_id: id.to_string(),
                ..Delivery::default()
            }))
        },
        async |offer: Delivery| {
            deferrals.borrow_mut().push(offer.delivery_id);
            Ok(())
        },
        pending(),
        attempt.as_mut(),
        &gate,
        &mut queued,
        &mut None,
    )
    .await;
    assert!(matches!(outcome, DeliveryStep::Completed(Ok(()))));
    assert_eq!(deferrals.into_inner(), ["3", "4", "5"]);
    assert_eq!(queued.take().unwrap().delivery_id, "2");
}

#[tokio::test]
async fn pending_capacity_report_does_not_hold_the_work_slot() {
    let gate = handoff_gate();
    let mut queued = full_work_queue("next");
    let mut offers = VecDeque::from(["overflow"]);
    let reporting = std::cell::Cell::new(false);
    let active = async {
        assert!(
            reporting.get(),
            "the overflow report must already be pending"
        );
        assert!(gate.is_open());
        Ok(())
    };
    tokio::pin!(active);
    let defer = |offer: Delivery| {
        let reporting = &reporting;
        async move {
            assert_eq!(offer.delivery_id, "overflow");
            assert!(!reporting.replace(true), "only one capacity report");
            pending().await
        }
    };
    let mut capacity_report = None;
    let outcome = {
        let step = supervise_delivery(
            async || {
                let id = offers.pop_front().expect("no read ahead during the report");
                Ok(Some(Delivery {
                    delivery_id: id.into(),
                    action: azami_client::DeliveryAction::FencedHandOff.into(),
                    ..Delivery::default()
                }))
            },
            defer,
            pending(),
            active.as_mut(),
            &gate,
            &mut queued,
            &mut capacity_report,
        );
        tokio::pin!(step);
        poll_fn(|cx| Poll::Ready(step.as_mut().poll(cx))).await
    };
    assert!(matches!(
        outcome,
        Poll::Ready(DeliveryStep::Completed(Ok(())))
    ));
    assert!(capacity_report.is_some());

    let next = queued.take().unwrap();
    assert_eq!(next.delivery_id, "next");
    assert_eq!(queued.work.len(), PENDING_WORK_OFFERS - 1);
    let next_gate = DeliveryInputGate::for_offer(&next, "generation");
    let disconnect = std::cell::Cell::new(false);
    let next = async {
        assert!(next_gate.is_open());
        disconnect.set(true);
        tokio::task::yield_now().await;
        assert!(!next_gate.is_open(), "disconnect must prevent native input");
        Ok(())
    };
    tokio::pin!(next);
    let outcome = supervise_delivery(
        async || panic!("no read ahead during the report"),
        defer,
        poll_fn(|_| {
            if disconnect.get() {
                Poll::Ready(Err(ClientError::Unavailable))
            } else {
                Poll::Pending
            }
        }),
        next.as_mut(),
        &next_gate,
        &mut queued,
        &mut capacity_report,
    )
    .await;
    assert!(matches!(
        outcome,
        DeliveryStep::Interrupted {
            reason: Err(ClientError::Unavailable),
            completed: None,
        }
    ));
    assert!(!next_gate.is_open());
    next.await.unwrap();
}

#[tokio::test]
async fn overflow_is_deferred_without_reconnecting_or_losing_queued_work() {
    for (status, content_type, body) in [
        (
            "200 OK",
            "application/proto",
            b"\x0a\x08deferral".as_slice(),
        ),
        (
            "400 Bad Request",
            "application/json",
            br#"{"code":"failed_precondition","message":"run_ended"}"#.as_slice(),
        ),
    ] {
        let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![(
            "/azami.v1.WorkerService/ReportDeliveryDeferral",
            status,
            content_type,
            body.to_vec(),
        )])
        .await;
        exercise_capacity_with_live_subscription(&worker).await;
        server.await.unwrap();
    }
}

async fn exercise_capacity_with_live_subscription(worker: &ConnectedWorker) {
    use std::collections::VecDeque;

    let gate = handoff_gate();
    let mut queued = full_work_queue("second");
    let mut incoming = VecDeque::from(["overflow"]);
    let attempt = async {
        assert!(gate.is_open());
        Ok(())
    };
    tokio::pin!(attempt);
    let defer = |offer: Delivery| async move {
        assert_eq!(offer.delivery_id, "overflow");
        defer_capacity_offer(worker, offer).await
    };
    let mut capacity_report = None;
    let outcome = supervise_delivery(
        async || match incoming.pop_front() {
            Some(id) => Ok(Some(Delivery {
                delivery_id: id.into(),
                action: azami_client::DeliveryAction::FencedHandOff.into(),
                expected_session_id: "session".into(),
                ..Delivery::default()
            })),
            None => pending().await,
        },
        defer,
        pending(),
        attempt.as_mut(),
        &gate,
        &mut queued,
        &mut capacity_report,
    )
    .await;
    assert!(matches!(outcome, DeliveryStep::Completed(Ok(()))));
    assert!(gate.is_open());
    let second = queued.take().unwrap();
    assert_eq!(second.delivery_id, "second");
    let next_gate = DeliveryInputGate::for_offer(&second, worker.generation());
    let next = async {
        assert!(next_gate.is_open());
        Ok(())
    };
    tokio::pin!(next);
    let next_outcome = supervise_delivery(
        async || pending().await,
        defer,
        pending(),
        next.as_mut(),
        &next_gate,
        &mut queued,
        &mut capacity_report,
    )
    .await;
    assert!(matches!(next_outcome, DeliveryStep::Completed(Ok(()))));
    for index in 1..PENDING_WORK_OFFERS {
        assert_eq!(
            queued.take().unwrap().delivery_id,
            format!("queued-{index}")
        );
    }
    assert!(queued.take().is_none());
    settle_capacity_report(&mut capacity_report).await.unwrap();
}

mod lifecycle;

fn full_work_queue(first: &str) -> QueuedOffers {
    let mut queued = QueuedOffers::default();
    for id in std::iter::once(first.to_owned())
        .chain((1..PENDING_WORK_OFFERS).map(|index| format!("queued-{index}")))
    {
        assert!(
            queued
                .push(Delivery {
                    delivery_id: id,
                    action: azami_client::DeliveryAction::FencedHandOff.into(),
                    ..Delivery::default()
                })
                .is_none()
        );
    }
    queued
}

#[tokio::test]
async fn an_eight_task_burst_waits_in_order_behind_the_active_handoff() {
    let gate = handoff_gate();
    let mut queued = QueuedOffers::default();
    let mut offers = (1..=8).map(|index| Delivery {
        delivery_id: format!("task-{index}"),
        pane_id: format!("pane-{index}"),
        purpose: DeliveryPurpose::Work.into(),
        ..Delivery::default()
    });
    let active = async { Ok(()) };
    tokio::pin!(active);
    let outcome = supervise_delivery(
        async || match offers.next() {
            Some(offer) => Ok(Some(offer)),
            None => pending().await,
        },
        async |_| panic!("the eight Tasks must fit without a capacity report"),
        pending(),
        active.as_mut(),
        &gate,
        &mut queued,
        &mut None,
    )
    .await;
    assert!(matches!(outcome, DeliveryStep::Completed(Ok(()))));
    for index in 1..=8 {
        let offer = queued.take().unwrap();
        assert_eq!(offer.delivery_id, format!("task-{index}"));
        assert_eq!(offer.pane_id, format!("pane-{index}"));
    }
    assert!(queued.take().is_none());
}

#[test]
fn pending_message_notices_leave_the_work_queue_available() {
    let delivery = |id: &str, purpose: DeliveryPurpose| Delivery {
        delivery_id: id.into(),
        purpose: purpose.into(),
        ..Default::default()
    };
    let mut queued = QueuedOffers::default();
    for id in ["notice", "notice-2", "notice-3"] {
        assert!(
            queued
                .push(delivery(id, DeliveryPurpose::TeamMessage))
                .is_none()
        );
    }
    assert!(
        queued
            .push(delivery("later-notice", DeliveryPurpose::TeamMessage))
            .is_some()
    );
    for index in 0..PENDING_WORK_OFFERS {
        assert!(
            queued
                .push(delivery(&format!("work-{index}"), DeliveryPurpose::Work))
                .is_none()
        );
    }
    assert_eq!(
        queued
            .push(delivery("overflow-work", DeliveryPurpose::Work))
            .unwrap()
            .delivery_id,
        "overflow-work",
    );
    for index in 0..PENDING_WORK_OFFERS {
        assert_eq!(queued.take().unwrap().delivery_id, format!("work-{index}"));
    }
    for id in ["notice", "notice-2", "notice-3"] {
        assert_eq!(queued.take().unwrap().delivery_id, id);
    }
    assert!(queued.take().is_none());
}

#[tokio::test]
async fn overflow_reports_only_notices_that_have_not_started_input() {
    use std::collections::VecDeque;

    let gate = handoff_gate();
    let mut queued = QueuedOffers::default();
    let mut incoming =
        VecDeque::from(
            ["second", "third", "fourth", "fifth", "sixth"].map(|id| Delivery {
                delivery_id: id.into(),
                purpose: DeliveryPurpose::TeamMessage.into(),
                notice_attempt: 1,
                ..Delivery::default()
            }),
        );
    let reports = std::cell::RefCell::new(Vec::new());
    // Keep the first handoff active while three more notices reach this Worker.
    let handoff = pending::<Result<(), ClientError>>();
    tokio::pin!(handoff);
    let outcome = supervise_delivery(
        async || match incoming.pop_front() {
            Some(offer) => Ok(Some(offer)),
            None => Ok(None),
        },
        async |offer: Delivery| {
            reports
                .borrow_mut()
                .push((offer.delivery_id, offer.notice_attempt));
            Ok(())
        },
        pending(),
        handoff.as_mut(),
        &gate,
        &mut queued,
        &mut None,
    )
    .await;
    assert_eq!(
        reports.borrow().as_slice(),
        [("fifth".into(), 1), ("sixth".into(), 1)]
    );
    assert!(matches!(
        outcome,
        DeliveryStep::Interrupted {
            completed: None,
            ..
        }
    ));
    assert_eq!(queued.take().unwrap().delivery_id, "second");
}

#[tokio::test]
async fn incompatible_offers_leave_the_same_stream_open_for_ordinary_delivery() {
    use crate::delivery::tests::{
        FIXTURE_DELIVERY_CAPABILITIES, append_fixture_field,
        connect_fixture_worker_with_capabilities,
    };

    let offer = |id: &str, team: &str, purpose, action, message: &[u8]| {
        let mut payload = Vec::new();
        append_fixture_field(&mut payload, 0x0a, id.as_bytes());
        append_fixture_field(&mut payload, 0x12, team.as_bytes());
        append_fixture_field(&mut payload, 0x22, b"member");
        append_fixture_field(&mut payload, 0x2a, b"pane");
        append_fixture_field(&mut payload, 0x32, message);
        append_fixture_field(&mut payload, 0x42, b"session");
        payload.extend([0x38, action, 0x50, purpose]);
        payload
    };
    let handoff = DeliveryAction::FencedHandOff as u8;
    // A receiver without the guide field sees a notice with an empty Message ID.
    let stripped_guide = offer("delivery:legacy", "run:fixture", 2, handoff, &[]);
    // Even a Worker that advertised guide support validates its payload.
    let guide = offer("delivery:bad-guide", "bad-team", 2, handoff, &[0xc2, 1, 0]);
    let future_purpose = offer("delivery:future", "run:fixture", 42, handoff, &[]);
    let future_action = offer("delivery:action", "run:fixture", 2, 42, &[]);
    let mut cancellation = offer("delivery:cancel", "run:fixture", 1, handoff, &[]);
    append_fixture_field(&mut cancellation, 0x1a, b"task:fixture");
    let mut recovery = offer("delivery:recovery", "run:fixture", 0, 3, &[]);
    append_fixture_field(&mut recovery, 0x1a, b"task:fixture");
    append_fixture_field(&mut recovery, 0x4a, b"check");
    let mut message = Vec::new();
    append_fixture_field(&mut message, 0x0a, b"message:ordinary");
    let unfenced = offer(
        "delivery:unfenced",
        "run:fixture",
        2,
        DeliveryAction::HandOff as u8,
        &message,
    );
    let ordinary = offer("delivery:ordinary", "run:fixture", 2, handoff, &message);

    let mut stream = Vec::new();
    for payload in [
        stripped_guide,
        guide,
        future_purpose,
        future_action,
        cancellation,
        recovery,
        unfenced,
        ordinary,
    ] {
        stream.push(0);
        stream.extend(u32::try_from(payload.len()).unwrap().to_be_bytes());
        stream.extend(payload);
    }
    stream.extend(b"\x02\x00\x00\x00\x02{}");
    let capabilities: Vec<_> = FIXTURE_DELIVERY_CAPABILITIES
        .iter()
        .copied()
        .filter(|capability| *capability != "worker.delivery_recovery")
        .collect();
    let (worker, server) = connect_fixture_worker_with_capabilities(
        vec![(
            "/azami.v1.WorkerService/SubscribeDeliveries",
            "200 OK",
            "application/connect+proto",
            stream,
        )],
        &capabilities,
    )
    .await;
    let mut subscription = worker.subscribe_deliveries().await.unwrap();
    let ordinary = receive_negotiated_offer(&worker, &mut subscription)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ordinary.delivery_id, "delivery:ordinary");
    assert!(
        receive_negotiated_offer(&worker, &mut subscription)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(server.await.unwrap().len(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn selecting_a_new_node_after_saving_does_not_queue_the_previous_nodes_receipt() {
    use azami_client::{DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage};

    let root = tempfile::tempdir().unwrap();
    let mut store = ReceiptStore::open(root.path(), "http://127.0.0.1:7420").unwrap();
    store.select_node("first-node").unwrap();
    let receipts = HookReceiptQueue::from_store(store).unwrap();
    let saved = Arc::new(Notify::new());
    let resume = Arc::new(Notify::new());
    *receipts.after_store_pause.lock().unwrap() = Some((Arc::clone(&saved), Arc::clone(&resume)));

    let request = RecordDeliveryReceiptRequest {
        command_id: "hook-turn-started:first-node".into(),
        receipt: DeliveryReceipt {
            delivery_id: "first-node".into(),
            stage: ReceiptStage::TurnStarted.into(),
            source: ReceiptSource::AgentHook.into(),
            ..Default::default()
        }
        .into(),
        hook_evidence: DeliveryHookEvidence {
            session_id: "fixture".into(),
            token_digest: vec![7; 32],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let mut intake = Some(ReceiptIntake {
        request: request.clone(),
        peer: None,
    });
    let collect = receipts.collect(
        async || intake.take().ok_or(ClientError::InvalidConfiguration),
        Duration::from_millis(10),
    );
    let switch = async {
        saved.notified().await;
        receipts.select_node("replacement-node").unwrap();
        resume.notify_one();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(collect, switch)
    })
    .await
    .expect("collect and select_node coordination timed out");
    assert_eq!(result, Err(ClientError::InvalidConfiguration));
    assert!(
        receipts.pending.lock().unwrap().is_empty(),
        "switching Nodes queued the previous Node's receipt in the replacement Node queue"
    );

    drop(receipts);
    let mut reopened = ReceiptStore::open(root.path(), "http://127.0.0.1:7420").unwrap();
    assert!(reopened.load().unwrap().is_empty());
    reopened.select_node("first-node").unwrap();
    assert_eq!(reopened.load().unwrap(), [request]);
}
