use super::*;
use std::sync::Mutex;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};

#[cfg(unix)]
#[tokio::test]
async fn stopping_saves_and_acknowledges_an_already_accepted_socket() {
    use crate::hook_receipts::{HOOK_RECEIPT_BUDGET, Listener, LocalHookReport, try_forward_until};
    use azami_message::DeliveryFrame;

    let root = tempfile::tempdir_in("/tmp").unwrap();
    let origin = "http://127.0.0.1:7420";
    let mut store = ReceiptStore::open(root.path(), origin).unwrap();
    store.select_node("fixture").unwrap();
    let path = root.path().join("hooks/receipt.sock");
    let listener = Listener::bind(&path).unwrap();
    let stalled_handshake = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Client::new(
        &format!("http://{}", stalled_handshake.local_addr().unwrap()),
        30_000,
        azami_client::Credential::Worker("fixture-worker".into()),
    )
    .unwrap();
    let stop = Notify::new();
    let stopping = Notify::new();
    let accepted = Notify::new();
    let finish_verification = Notify::new();
    let run = run_connection_with_persistent_receipts_and_connect(
        &client,
        store,
        immediate_timing(),
        None,
        (
            stop.notified(),
            |event| {
                if event == WorkerLifecycle::Stopping {
                    stopping.notify_one();
                }
            },
            |_| {},
        ),
        async |_, _, _| panic!("no Delivery is admitted"),
        async |stop: &Notify| {
            let Some((LocalHookReport::Receipt(receipt), peer, deadline)) = listener
                .receive_hook_until(HOOK_RECEIPT_BUDGET, stop)
                .await
                .unwrap()
            else {
                return Ok(None);
            };
            accepted.notify_one();
            finish_verification.notified().await;
            Ok(Some(ReceiptIntake::from_peer_until(
                *receipt, peer, deadline,
            )))
        },
    );
    let prompt = DeliveryFrame::new("delivery:fixture", &"a".repeat(64))
        .unwrap()
        .append_to("fixture");
    let hook = try_forward_until(
        &path,
        "fixture-session",
        &prompt,
        Instant::now() + HOOK_RECEIPT_BUDGET,
    );
    let shutdown = async {
        accepted.notified().await;
        stop.notify_one();
        stopping.notified().await;
        finish_verification.notify_one();
    };
    let (connection, ack, ()) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(run, hook, shutdown)
    })
    .await
    .unwrap();
    assert_eq!(connection, Ok(()));
    ack.unwrap();
    let store = ReceiptStore::open(root.path(), origin).unwrap();
    let saved = store.load().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(receipt_delivery_id(&saved[0]), Some("delivery:fixture"));
}

#[cfg(unix)]
#[tokio::test]
async fn spool_selection_failure_does_not_disconnect_delivery() {
    let (client, server) = fixture(vec![Reply::Delivery]).await;
    let root = tempfile::tempdir().unwrap();
    let origin = "http://127.0.0.1:7420";
    let store = ReceiptStore::open(root.path(), origin).unwrap();
    let blocked = store.directory_for_node("node");
    std::fs::write(&blocked, b"fixture").unwrap();
    let stop = Notify::new();
    let sent = std::cell::Cell::new(false);
    let run = run_connection_with_persistent_receipts_observed(
        &client,
        store,
        immediate_timing(),
        None,
        (stop.notified(), |_| {}),
        async |_, _, delivery| {
            assert_eq!(delivery.delivery_id, "fixture-delivery");
            assert!(blocked.is_file());
            sent.set(true);
            stop.notify_one();
            Ok(())
        },
        async || pending().await,
    );
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), run)
            .await
            .unwrap(),
        Ok(())
    );
    assert!(sent.get());
    server.await.unwrap();
}

#[derive(Clone)]
enum Reply {
    Reject,
    Session(&'static str),
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    Delivery,
    Receipt {
        stop: Arc<Notify>,
        stopping: Arc<Notify>,
        succeeds: bool,
    },
    Deny,
}

fn field(message: &mut Vec<u8>, tag: u8, bytes: &[u8]) {
    message.extend([tag, u8::try_from(bytes.len()).unwrap()]);
    message.extend(bytes);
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
            let hold = matches!(reply, Reply::Delivery | Reply::Receipt { .. });
            let mut replies = Vec::new();
            match reply {
                Reply::Reject => replies.push((
                    "HandshakeService/Handshake",
                    "503 Unavailable",
                    "application/json",
                    br#"{"code":"unavailable"}"#.to_vec(),
                )),
                Reply::Deny => replies.push((
                    "HandshakeService/Handshake",
                    "401 Unauthorized",
                    "application/json",
                    br#"{"code":"unauthenticated"}"#.to_vec(),
                )),
                Reply::Session(_) | Reply::Delivery | Reply::Receipt { .. } => {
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
                    ] {
                        field(&mut peer, 26, capability.as_bytes());
                    }
                    let mut handshake = vec![16, 1];
                    field(&mut handshake, 10, &peer);
                    let mut connection = Vec::new();
                    field(&mut connection, 10, node.as_bytes());
                    field(&mut connection, 18, b"fixture-generation");
                    field(&mut handshake, 34, &connection);
                    replies.push((
                        "HandshakeService/Handshake",
                        "200 OK",
                        "application/proto",
                        handshake,
                    ));
                    let body = if matches!(reply, Reply::Delivery) {
                        let mut malformed = vec![56, 1];
                        field(&mut malformed, 10, b"malformed-delivery");
                        let mut delivery = vec![56, 1];
                        field(&mut delivery, 10, b"fixture-delivery");
                        field(&mut delivery, 18, b"run:fixture");
                        field(&mut delivery, 26, b"task:fixture");
                        field(&mut delivery, 34, b"member-1");
                        field(&mut delivery, 42, b"fixture-pane");
                        field(&mut delivery, 50, &[]);
                        field(&mut delivery, 66, b"fixture-session");

                        let mut frames = Vec::new();
                        for offer in [malformed, delivery] {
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
                }
            }
            for (path, status, content_type, body) in replies {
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
                request.read_exact(&mut vec![0; length]).await.unwrap();
                let mut stream = request.into_inner();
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
                }
            }
            if let Some(mut stream) = subscription {
                let _ = stream.read(&mut [0u8; 1]).await;
            }
        }
    });
    (client, server)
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
async fn receipt_store_failure_leaves_first_and_replacement_connections_live() {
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
        let stop = Notify::new();
        let run = run_connection_with_persistent_receipts_observed(
            &client,
            store,
            immediate_timing(),
            None,
            (stop.notified(), |event| {
                events.lock().unwrap().push(event);
                if event == Connected && replacement {
                    std::fs::remove_dir_all(directory.path()).unwrap();
                }
                if (event == Connected && !replacement) || event == Restored {
                    stop.notify_one();
                }
            }),
            async |_, _, _| panic!("no deliveries"),
            async || pending().await,
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(3), run)
                .await
                .unwrap(),
            Ok(())
        );
        assert_eq!(
            *events.lock().unwrap(),
            if replacement {
                vec![
                    Subscribed,
                    Connected,
                    Interrupted,
                    Subscribed,
                    Restored,
                    Stopping,
                ]
            } else {
                vec![Subscribed, Connected, Stopping]
            }
        );
        server.await.unwrap();
    }
}

#[tokio::test]
async fn stopping_a_connection_without_receipt_intake_returns() {
    let (client, server) = fixture(vec![Reply::Session("node")]).await;
    let stop = Notify::new();
    let run = run_connection(
        &client,
        immediate_timing(),
        stop.notified(),
        |_| stop.notify_one(),
        async |_| panic!("the fixture has no delivery"),
    );
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), run)
            .await
            .unwrap(),
        Ok(()),
    );
    server.await.unwrap();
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

#[cfg(unix)]
#[tokio::test]
async fn stopping_accepts_and_saves_a_receipt_from_the_draining_delivery() {
    use azami_client::{DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage};
    use tokio::{net::UnixStream, sync::oneshot, time::timeout};

    let (client, server) = fixture(vec![Reply::Delivery]).await;
    let directory = tempfile::tempdir().unwrap();
    let origin = "http://127.0.0.1:7420";
    let store = ReceiptStore::open(directory.path(), origin).unwrap();
    let receipt = RecordDeliveryReceiptRequest {
        command_id: "hook-turn-started:fixture-delivery".into(),
        receipt: DeliveryReceipt {
            delivery_id: "fixture-delivery".into(),
            stage: ReceiptStage::TurnStarted.into(),
            source: ReceiptSource::AgentHook.into(),
            ..Default::default()
        }
        .into(),
        hook_evidence: DeliveryHookEvidence {
            session_id: "fixture-session".into(),
            token_digest: vec![3; 32],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let (mut peer, socket) = UnixStream::pair().unwrap();
    let (send_receipt, receive_receipt) = oneshot::channel();
    let mut send_receipt = Some(send_receipt);
    let mut receive_receipt = Some(receive_receipt);
    let mut socket = Some(socket);
    let stop = Notify::new();
    let stopping = Notify::new();
    let run = run_connection_with_persistent_receipts_observed(
        &client,
        store,
        immediate_timing(),
        None,
        (stop.notified(), |event| {
            if event == WorkerLifecycle::Stopping {
                stopping.notify_one();
            }
        }),
        async |_, gate, delivery| {
            assert_eq!(delivery.delivery_id, "fixture-delivery");
            assert!(gate.is_open());
            stop.notify_one();
            stopping.notified().await;
            send_receipt.take().unwrap().send(()).unwrap();
            let mut ack = [0; 6];
            peer.read_exact(&mut ack).await.unwrap();
            assert_eq!(&ack, crate::hook_receipts::DURABLE_ACK);
            Ok(())
        },
        async || {
            let Some(ready) = receive_receipt.take() else {
                return pending().await;
            };
            ready.await.unwrap();
            Ok(ReceiptIntake::from_peer(
                receipt.clone(),
                socket.take().unwrap(),
            ))
        },
    );
    assert_eq!(timeout(Duration::from_secs(3), run).await.unwrap(), Ok(()));
    let reopened = ReceiptStore::open(directory.path(), origin).unwrap();
    assert_eq!(reopened.load().unwrap(), [receipt]);
    server.await.unwrap();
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
                draining.notified().await;
                assert_eq!(*events.lock().unwrap(), [Subscribed, Connected, Stopping]);
                completion
            },
            async || pending().await,
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(3), run)
                .await
                .unwrap(),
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
