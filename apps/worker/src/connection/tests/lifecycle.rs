use super::*;
use crate::delivery::tests::append_fixture_field as field;
use std::sync::Mutex;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};

#[derive(Clone)]
enum Reply {
    Reject,
    Renewed {
        deliver: bool,
    },
    Stall,
    Session(&'static str),
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    Delivery,
    Receipt {
        stop: Arc<Notify>,
        stopping: Arc<Notify>,
        succeeds: bool,
    },
    #[cfg_attr(not(unix), allow(dead_code))]
    WorkerReceipt {
        replay: bool,
        recorded: Arc<Notify>,
    },
    Deny,
    OwnedCutoverRefusal(&'static str),
}

async fn fixture(script: Vec<Reply>) -> (Client, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Client::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        3000,
        azami_client::Credential::Worker("fixture-worker".into()),
    )
    .unwrap()
    .with_delivery_offers();
    let server = tokio::spawn(async move {
        for reply in script {
            let mut subscription = None;
            let hold = matches!(
                reply,
                Reply::Delivery
                    | Reply::Receipt { .. }
                    | Reply::Renewed { .. }
                    | Reply::WorkerReceipt { .. }
            );
            let mut replies = Vec::new();
            match reply {
                Reply::Stall => {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    // The ordinary attempt must follow cancellation of this stalled probe.
                    tokio::io::copy(&mut stream, &mut tokio::io::sink())
                        .await
                        .unwrap();
                }
                Reply::Reject => replies.push((
                    "HandshakeService/Handshake",
                    "503 Unavailable",
                    "application/json",
                    br#"{"code":"unavailable"}"#.to_vec(),
                )),
                Reply::OwnedCutoverRefusal(message) => replies.push((
                    "HandshakeService/Handshake",
                    "400 Bad Request",
                    "application/json",
                    format!(r#"{{"code":"failed_precondition","message":"{message}"}}"#)
                        .into_bytes(),
                )),
                Reply::Deny => replies.push((
                    "HandshakeService/Handshake",
                    "401 Unauthorized",
                    "application/json",
                    br#"{"code":"unauthenticated"}"#.to_vec(),
                )),
                Reply::Session(_)
                | Reply::Delivery
                | Reply::Receipt { .. }
                | Reply::Renewed { .. }
                | Reply::WorkerReceipt { .. } => {
                    let node = match reply {
                        Reply::Session(node) => node,
                        _ => "node",
                    };
                    let mut peer = vec![8, 1, 16, 1];
                    for capability in [
                        "worker.connection-generation",
                        "worker.delivery-receipts",
                        "worker.delivery-offers",
                        "worker.delivery-input",
                        "worker.delivery-reoffer",
                    ] {
                        field(&mut peer, 26, capability.as_bytes());
                    }
                    let mut handshake = vec![16, 1];
                    field(&mut handshake, 10, &peer);
                    let mut connection = Vec::new();
                    field(&mut connection, 10, node.as_bytes());
                    let generation = if matches!(reply, Reply::WorkerReceipt { replay: true, .. }) {
                        b"replacement"
                    } else {
                        b"fixture-generation".as_slice()
                    };
                    field(&mut connection, 18, generation);
                    field(&mut handshake, 34, &connection);
                    replies.push((
                        "HandshakeService/Handshake",
                        "200 OK",
                        "application/proto",
                        handshake,
                    ));
                    let deliver = matches!(
                        reply,
                        Reply::Delivery
                            | Reply::Renewed { deliver: true }
                            | Reply::WorkerReceipt { replay: false, .. }
                    );
                    let body = if deliver {
                        let mut malformed = vec![56, 4];
                        field(&mut malformed, 10, b"malformed-delivery");
                        let offer = |action: u8, id: &[u8]| {
                            let mut delivery = vec![56, action];
                            field(&mut delivery, 10, id);
                            field(&mut delivery, 18, b"run:fixture");
                            field(&mut delivery, 26, b"task:fixture");
                            field(&mut delivery, 34, b"member-1");
                            field(&mut delivery, 42, b"fixture-pane");
                            field(&mut delivery, 50, &[]);
                            field(&mut delivery, 66, b"fixture-session");
                            delivery
                        };

                        let mut frames = Vec::new();
                        for offer in [
                            malformed,
                            offer(1, b"unfenced-delivery"),
                            offer(4, b"fixture-delivery"),
                        ] {
                            frames.push(0);
                            frames.extend(u32::try_from(offer.len()).unwrap().to_be_bytes());
                            frames.extend(offer);
                        }
                        frames
                    } else if hold {
                        Vec::new()
                    } else {
                        vec![2, 0, 0, 0, 2, b'{', b'}']
                    };
                    replies.push((
                        "WorkerService/SubscribeDeliveries",
                        "200 OK",
                        "application/connect+proto",
                        body,
                    ));
                    if matches!(reply, Reply::Renewed { .. }) {
                        replies.push((
                            "WorkerService/WorkerHeartbeat",
                            "200 OK",
                            "application/proto",
                            Vec::new(),
                        ));
                    }
                    if let Reply::Receipt { succeeds, .. } = reply {
                        let (status, content_type, body) = if succeeds {
                            ("200 OK", "application/proto", b"\x0a\x08recorded".to_vec())
                        } else {
                            (
                                "401 Unauthorized",
                                "application/json",
                                br#"{"code":"unauthenticated"}"#.to_vec(),
                            )
                        };
                        replies.push((
                            "WorkerService/RecordDeliveryReceipt",
                            status,
                            content_type,
                            body,
                        ));
                    }
                    if let Reply::WorkerReceipt { replay, .. } = reply {
                        let (status, content_type, body) = if replay {
                            ("200 OK", "application/proto", b"\x0a\x08recorded".to_vec())
                        } else {
                            (
                                "400 Bad Request",
                                "application/json",
                                br#"{"code":"failed_precondition","message":"worker_delivery_connection_expired"}"#.to_vec(),
                            )
                        };
                        replies.push((
                            "WorkerService/RecordDeliveryReceipt",
                            status,
                            content_type,
                            body,
                        ));
                    }
                }
            }
            for (path, status, content_type, body) in replies {
                let (mut stream, request_body) = read_request(&listener, path).await;
                if let Reply::WorkerReceipt { replay, .. } = &reply
                    && path.ends_with("RecordDeliveryReceipt")
                {
                    use buffa::Message as _;
                    let receipt =
                        RecordDeliveryReceiptRequest::decode_from_slice(&request_body).unwrap();
                    assert_eq!(receipt.command_id, "worker-received:fixture-delivery");
                    assert_eq!(
                        receipt.receipt.as_option().unwrap().delivery_id,
                        "fixture-delivery"
                    );
                    assert_eq!(
                        receipt.connection_generation.as_deref(),
                        Some(if *replay {
                            "replacement"
                        } else {
                            "fixture-generation"
                        })
                    );
                }
                if hold && path.ends_with("SubscribeDeliveries") {
                    stream.write_all(format!("HTTP/1.1 {status}\r\ncontent-type: {content_type}\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n").as_bytes()).await.unwrap();
                    if !body.is_empty() {
                        stream
                            .write_all(format!("{:x}\r\n", body.len()).as_bytes())
                            .await
                            .unwrap();
                        stream.write_all(&body).await.unwrap();
                        stream.write_all(b"\r\n").await.unwrap();
                    }
                    subscription = Some(stream);
                } else {
                    if let Reply::Receipt { stop, stopping, .. } = &reply
                        && path.ends_with("RecordDeliveryReceipt")
                    {
                        // Keep this RPC in flight until the lifecycle observer sees Stopping.
                        stop.notify_one();
                        stopping.notified().await;
                    }
                    stream.write_all(format!("HTTP/1.1 {status}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()).as_bytes()).await.unwrap();
                    stream.write_all(&body).await.unwrap();
                    if let Reply::WorkerReceipt {
                        replay: true,
                        recorded,
                    } = &reply
                        && path.ends_with("RecordDeliveryReceipt")
                    {
                        recorded.notify_one();
                    }
                }
            }
            if let Some(mut stream) = subscription {
                if matches!(reply, Reply::Renewed { .. }) {
                    // The next heartbeat proves the Worker consumed the successful
                    // reply. Keep it in flight until the Worker sees the subscription
                    // close, so a heartbeat failure cannot cause the reconnect.
                    let (mut heartbeat, _) =
                        read_request(&listener, "WorkerService/WorkerHeartbeat").await;
                    drop(stream);
                    let _ = heartbeat.read(&mut [0u8; 1]).await;
                } else {
                    let _ = stream.read(&mut [0u8; 1]).await;
                }
            }
        }
    });
    (client, server)
}

async fn read_request(
    listener: &tokio::net::TcpListener,
    path: &str,
) -> (tokio::net::TcpStream, Vec<u8>) {
    let (stream, _) = listener.accept().await.unwrap();
    let mut request = BufReader::new(stream);
    let mut line = String::new();
    request.read_line(&mut line).await.unwrap();
    assert_eq!(line.trim_end(), format!("POST /azami.v1.{path} HTTP/1.1"));
    let mut length = 0;
    loop {
        line.clear();
        request.read_line(&mut line).await.unwrap();
        if line.trim_end().is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':')
            && key.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
    }
    let mut request_body = vec![0; length];
    request.read_exact(&mut request_body).await.unwrap();
    (request.into_inner(), request_body)
}

fn immediate_timing() -> WorkerTiming {
    // Transport ordering checks have no real retry delay. Timer policy is tested
    // separately using Tokio's paused clock, never by waiting two seconds.
    let mut timing = azami_config::WorkerDeployment::default().resolve().unwrap();
    timing.reconnect_initial_delay = Duration::ZERO;
    timing.reconnect_max_delay = Duration::ZERO;
    timing
}

#[tokio::test]
async fn owned_cutover_waits_for_old_workers_and_exits_on_upgrade_required() {
    let (client, server) = fixture(vec![
        Reply::OwnedCutoverRefusal("worker_owned_codex_activation_blocked"),
        Reply::OwnedCutoverRefusal("worker_owned_codex_upgrade_required"),
    ])
    .await;
    let events = Mutex::new(Vec::new());
    let (diagnostic, mut diagnostics) = tokio::sync::mpsc::unbounded_channel();
    let run = run_connection_with_worker_and_receipts_observed(
        &client,
        immediate_timing(),
        None,
        (pending(), |event| events.lock().unwrap().push(event)),
        async |_, _, _| panic!("activation refusals must not permit Delivery"),
        async || pending().await,
    );
    let outcome = tokio::time::timeout(
        Duration::from_secs(3),
        crate::diagnostics::with_sink(move |_, line| diagnostic.send(line).unwrap(), Box::pin(run)),
    )
    .await
    .unwrap();
    assert_eq!(outcome, Err(ClientError::ProtocolIncompatible));
    assert_eq!(
        *events.lock().unwrap(),
        [WorkerLifecycle::InitialWaiting, WorkerLifecycle::Failed]
    );
    let line = diagnostics.try_recv().unwrap();
    assert!(
        line.contains("worker_owned_codex_activation_blocked"),
        "{line}"
    );
    assert!(line.contains("Stop the older Workers"), "{line}");
    server.await.unwrap();
}

#[tokio::test]
async fn initialized_lifecycle_excludes_repeated_attempts_and_terminal_retry_promises() {
    use WorkerLifecycle::*;
    let (client, server) = fixture(vec![
        Reply::Reject,
        Reply::Reject,
        Reply::Session("node"),
        Reply::Reject,
        Reply::Session("node"),
        Reply::Deny,
    ])
    .await;
    let events = Mutex::new(Vec::new());
    let result = run_connection_with_worker_and_receipts_observed(
        &client,
        immediate_timing(),
        None,
        (pending(), |event| events.lock().unwrap().push(event)),
        async |_, _, _| panic!("no deliveries"),
        async || pending().await,
    )
    .await;
    assert_eq!(result, Err(ClientError::RemoteAuthenticationRejected));
    assert_eq!(
        *events.lock().unwrap(),
        [
            InitialWaiting,
            Subscribed,
            Connected,
            Interrupted,
            Subscribed,
            Restored,
            Interrupted,
            Failed
        ]
    );
    server.await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn receipt_initialization_failure_after_first_or_replacement_subscription_is_not_success() {
    use WorkerLifecycle::*;
    for replacement in [false, true] {
        let script = if replacement {
            vec![Reply::Session("node"), Reply::Session("replacement")]
        } else {
            vec![Reply::Session("node")]
        };
        let (client, server) = fixture(script).await;
        let directory = tempfile::tempdir().unwrap();
        let store = ReceiptStore::open(directory.path(), "http://127.0.0.1:7420").unwrap();
        if !replacement {
            std::fs::remove_dir_all(directory.path()).unwrap();
        }
        let events = Mutex::new(Vec::new());
        let result = run_connection_with_persistent_receipts_observed(
            &client,
            store,
            immediate_timing(),
            None,
            (pending(), |event| {
                events.lock().unwrap().push(event);
                if event == Connected {
                    std::fs::remove_dir_all(directory.path()).unwrap();
                }
            }),
            async |_, _, _| panic!("no deliveries"),
            async || pending().await,
        )
        .await;
        assert!(result.is_err());
        assert_eq!(
            *events.lock().unwrap(),
            if replacement {
                vec![Subscribed, Connected, Interrupted, Subscribed, Failed]
            } else {
                vec![Subscribed, Failed]
            }
        );
        server.await.unwrap();
    }
}

#[tokio::test]
async fn shutdown_during_initial_retry_has_one_stopping_event() {
    use WorkerLifecycle::*;
    let (client, server) = fixture(vec![Reply::Reject]).await;
    let stop = Notify::new();
    let events = Mutex::new(Vec::new());
    let result = run_connection_with_worker_and_receipts_observed(
        &client,
        immediate_timing(),
        None,
        (stop.notified(), |event| {
            events.lock().unwrap().push(event);
            if event == InitialWaiting {
                stop.notify_one();
            }
        }),
        async |_, _, _| panic!("no deliveries"),
        async || pending().await,
    )
    .await;
    assert_eq!(result, Ok(()));
    assert_eq!(*events.lock().unwrap(), [InitialWaiting, Stopping]);
    server.await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn reconnect_replays_the_worker_receipt_without_calling_the_delivery_handler() {
    use azami_client::{DeliveryReceipt, ReceiptSource, ReceiptStage};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let recorded = Arc::new(Notify::new());
    let (client, server) = fixture(
        [false, true]
            .map(|replay| Reply::WorkerReceipt {
                replay,
                recorded: Arc::clone(&recorded),
            })
            .to_vec(),
    )
    .await;
    let calls = AtomicUsize::default();
    let run = run_connection_with_worker_and_receipts_observed(
        &client,
        immediate_timing(),
        None,
        (recorded.notified(), |_| {}),
        async |worker, gate, offer| {
            assert_eq!(calls.fetch_add(1, Ordering::Relaxed), 0);
            let request = RecordDeliveryReceiptRequest {
                command_id: format!("worker-received:{}", offer.delivery_id),
                receipt: DeliveryReceipt {
                    delivery_id: offer.delivery_id,
                    source: ReceiptSource::Worker.into(),
                    stage: ReceiptStage::Received.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            };
            gate.worker_receipt.record(worker, request).await
        },
        async || pending().await,
    );
    let run = Box::pin(run);
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(run, async { server.await.unwrap() })
    })
    .await
    .unwrap();
    assert_eq!(result, Ok(()));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn stopping_precedes_successful_or_failed_receipt_drain() {
    use WorkerLifecycle::*;
    use azami_client::{DeliveryReceipt, ReceiptSource, ReceiptStage};

    for succeeds in [true, false] {
        let stop = Arc::new(Notify::new());
        let stopping = Arc::new(Notify::new());
        let (client, server) = fixture(vec![Reply::Receipt {
            stop: Arc::clone(&stop),
            stopping: Arc::clone(&stopping),
            succeeds,
        }])
        .await;
        let events = Mutex::new(Vec::new());
        let mut receipt = Some(RecordDeliveryReceiptRequest {
            command_id: "hook-turn-started:fixture-delivery".into(),
            receipt: DeliveryReceipt {
                delivery_id: "fixture-delivery".into(),
                stage: ReceiptStage::TurnStarted.into(),
                source: ReceiptSource::AgentHook.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
        let run = run_connection_with_worker_and_receipts_observed(
            &client,
            immediate_timing(),
            None,
            (stop.notified(), |event| {
                events.lock().unwrap().push(event);
                if event == Stopping {
                    stopping.notify_one();
                }
            }),
            async |_, _, _| panic!("no deliveries"),
            async || match receipt.take() {
                Some(receipt) => Ok(receipt),
                None => pending().await,
            },
        );
        let run = Box::pin(run);
        let (result, ()) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(run, async { server.await.unwrap() })
        })
        .await
        .unwrap();
        if succeeds {
            assert_eq!(result, Ok(()));
            assert_eq!(
                *events.lock().unwrap(),
                [Subscribed, Connected, Stopping, ReceiptRecorded]
            );
        } else {
            assert_eq!(result, Err(ClientError::RemoteAuthenticationRejected));
            assert_eq!(
                *events.lock().unwrap(),
                [Subscribed, Connected, Stopping, Failed]
            );
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn stopping_precedes_successful_or_failed_delivery_drain() {
    use WorkerLifecycle::*;
    for completion in [Ok(()), Err(ClientError::OutcomeUnknown)] {
        let (client, server) = fixture(vec![Reply::Delivery]).await;
        let stop = Notify::new();
        let draining = Notify::new();
        let events = Mutex::new(Vec::new());
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        let run = run_connection_with_worker_and_receipts_observed(
            &client,
            immediate_timing(),
            None,
            (stop.notified(), |event| {
                events.lock().unwrap().push(event);
                if event == Stopping {
                    draining.notify_one();
                }
            }),
            async |_, gate, delivery| {
                assert_eq!(delivery.delivery_id, "fixture-delivery");
                assert!(gate.is_open());
                stop.notify_one();
                tokio::time::timeout_at(deadline, draining.notified())
                    .await
                    .expect("timed out waiting for the Worker Stopping event");
                assert_eq!(*events.lock().unwrap(), [Subscribed, Connected, Stopping]);
                completion
            },
            async || pending().await,
        );
        assert_eq!(
            tokio::time::timeout_at(deadline, run)
                .await
                .expect("timed out waiting for delivery to drain after Worker stop"),
            completion
        );
        assert_eq!(
            *events.lock().unwrap(),
            if completion.is_ok() {
                vec![Subscribed, Connected, Stopping]
            } else {
                vec![Subscribed, Connected, Stopping, Failed]
            }
        );
        server.await.unwrap();
    }
}

#[tokio::test]
async fn shutdown_during_outage_backoff_prevents_a_replacement_notice() {
    use WorkerLifecycle::*;
    let (client, server) = fixture(vec![Reply::Session("node")]).await;
    let stop = Notify::new();
    let events = Mutex::new(Vec::new());
    let timing = azami_config::WorkerDeployment::default().resolve().unwrap();
    let result = run_connection_with_worker_and_receipts_observed(
        &client,
        timing,
        None,
        (stop.notified(), |event| {
            events.lock().unwrap().push(event);
            if event == Interrupted {
                stop.notify_one();
            }
        }),
        async |_, _, _| panic!("no deliveries"),
        async || pending().await,
    )
    .await;
    assert_eq!(result, Ok(()));
    assert_eq!(
        *events.lock().unwrap(),
        [Subscribed, Connected, Interrupted, Stopping]
    );
    server.await.unwrap();
}

#[tokio::test]
async fn a_stalled_early_probe_yields_to_the_regular_retry() {
    let deadline = Instant::now() + Duration::from_secs(2);
    let (client, server) = fixture(vec![
        Reply::Renewed { deliver: false },
        Reply::Stall,
        Reply::Session("restored"),
        Reply::Deny,
    ])
    .await;
    let mut timing = azami_config::WorkerDeployment::default().resolve().unwrap();
    timing.heartbeat_interval_ms = std::num::NonZeroU64::new(200).unwrap();
    timing.reconnect_initial_delay = Duration::from_millis(100);
    timing.reconnect_max_delay = timing.reconnect_initial_delay;
    let nodes = Mutex::new(Vec::new());
    let run = crate::run_connection_with_input_gate(
        &client,
        timing,
        None,
        pending(),
        |worker| nodes.lock().unwrap().push(worker.node_id().to_owned()),
        async |_, _| panic!("the reconnect fixture has no work"),
    );
    let run = Box::pin(run);
    let (result, ()) = tokio::time::timeout_at(deadline, async {
        tokio::join!(run, async { server.await.unwrap() })
    })
    .await
    .expect("the early attempt must give way before the unary deadline");
    assert_eq!(nodes.into_inner().unwrap(), ["node", "restored"]);
    assert_eq!(result, Err(ClientError::RemoteAuthenticationRejected));
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn a_denied_early_probe_recovers_the_same_task_on_the_regular_retry() {
    let deadline = Instant::now() + Duration::from_secs(2);
    let (client, server) = fixture(vec![
        Reply::Renewed { deliver: true },
        Reply::Deny,
        Reply::Delivery,
    ])
    .await;
    let mut timing = azami_config::WorkerDeployment::default().resolve().unwrap();
    timing.heartbeat_interval_ms = std::num::NonZeroU64::new(200).unwrap();
    timing.reconnect_initial_delay = Duration::from_millis(100);
    timing.reconnect_max_delay = timing.reconnect_initial_delay;
    let stop = Notify::new();
    let mut deliveries = Vec::new();
    let run = crate::run_connection_with_input_gate(
        &client,
        timing,
        None,
        stop.notified(),
        |_| {},
        async |_, offer| {
            deliveries.push((offer.delivery_id, offer.assignment_id));
            if deliveries.len() == 2 {
                stop.notify_one();
            }
            Ok(())
        },
    );
    let run = Box::pin(run);
    let (result, ()) = tokio::time::timeout_at(deadline, async {
        tokio::join!(run, async { server.await.unwrap() })
    })
    .await
    .unwrap();
    assert_eq!(result, Ok(()));
    assert_eq!(
        deliveries,
        vec![("fixture-delivery".to_owned(), "task:fixture".to_owned()); 2]
    );
}

#[tokio::test]
async fn the_regular_retry_still_reports_authentication_rejected() {
    let deadline = Instant::now() + Duration::from_secs(2);
    let (client, server) = fixture(vec![
        Reply::Renewed { deliver: false },
        Reply::Deny,
        Reply::Deny,
    ])
    .await;
    let mut timing = azami_config::WorkerDeployment::default().resolve().unwrap();
    timing.heartbeat_interval_ms = std::num::NonZeroU64::new(200).unwrap();
    timing.reconnect_initial_delay = Duration::from_millis(100);
    timing.reconnect_max_delay = timing.reconnect_initial_delay;
    let run = crate::run_connection_with_input_gate(
        &client,
        timing,
        None,
        pending(),
        |_| {},
        async |_, _| panic!("the reconnect fixture has no work"),
    );
    let run = Box::pin(run);
    let (result, ()) = tokio::time::timeout_at(deadline, async {
        tokio::join!(run, async { server.await.unwrap() })
    })
    .await
    .expect("the Worker must make the regular attempt after the early rejection");
    assert_eq!(result, Err(ClientError::RemoteAuthenticationRejected));
}
