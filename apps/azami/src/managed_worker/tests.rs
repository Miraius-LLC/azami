use super::*;
use azami_message::DeliveryFrame;
use azami_plugin::{
    HostFuture, HostUnavailable, ObservationSubscription, SessionId, Submission, SubmissionOutcome,
    TargetId, worker::NativeSessionIdentity,
};
use azami_worker::hook_receipts::try_forward_until;
use std::os::unix::process::CommandExt as _;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecoveryCheckpoint {
    ImageVerified,
    SecondExitReaped,
}

pub(crate) type CheckpointSignal = oneshot::Sender<oneshot::Sender<()>>;
tokio::task_local! {
    pub(crate) static RECOVERY_CHECKPOINT: (
        RecoveryCheckpoint,
        std::cell::Cell<Option<CheckpointSignal>>,
    );
}

pub(super) async fn pause_recovery_at(point: RecoveryCheckpoint) {
    let Ok(Some(reached)) = RECOVERY_CHECKPOINT
        .try_with(|(target, signal)| (*target == point).then(|| signal.take()).flatten())
    else {
        return;
    };
    let (resume, paused) = oneshot::channel();
    if reached.send(resume).is_ok() {
        let _ = paused.await;
    }
}

const ORIGIN: &str = "http://127.0.0.1:1234";
const RECEIPT_SENDER_PATH: &str = "AZAMI_TEST_RECEIPT_SENDER_PATH";

#[test]
fn interrupted_fingerprint_read_keeps_hashing_the_same_image() {
    struct InterruptedOnce(bool);

    impl io::Read for InterruptedOnce {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            if std::mem::replace(&mut self.0, false) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(0)
        }
    }

    let tail = io::Read::chain(InterruptedOnce(true), &b"image"[..]);
    let image = io::Read::chain(&b"worker "[..], tail);
    assert_eq!(
        fingerprint_reader(image).unwrap(),
        fingerprint_reader(&b"worker image"[..]).unwrap()
    );
}

#[test]
fn interrupted_installer_probe_uses_the_next_socket_state() {
    use rustix::io::Errno;

    for (result, waiting) in [
        (Err(Errno::AGAIN), true),
        (Ok((0, 0)), false),
        (Ok((1, 1)), false),
    ] {
        let mut peeks = [Err(Errno::INTR), result].into_iter();
        assert_eq!(installer_waiting(|| peeks.next().unwrap()), waiting);
    }
}

#[tokio::test]
async fn send_fixture_receipt() {
    let Some(path) = std::env::var_os(RECEIPT_SENDER_PATH) else {
        return;
    };
    let session = std::env::var("AZAMI_TEST_RECEIPT_SESSION").unwrap();
    let prompts: Vec<String> =
        serde_json::from_str(&std::env::var("AZAMI_TEST_RECEIPT_PROMPTS").unwrap()).unwrap();
    for prompt in prompts {
        try_forward_until(
            Path::new(&path),
            &session,
            &prompt,
            Instant::now() + crate::HANG_GUARD,
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn session_start_hint_goes_to_the_current_delivery_child() {
    let fixture = Fixture::new();
    let (_installs, mut requests) = mpsc::channel(1);
    let (initial, mut peer) = fixture.child();
    timeout(
        crate::HANG_GUARD,
        initial.link.writer.as_ref().unwrap().writable(),
    )
    .await
    .unwrap()
    .unwrap();
    let mut child = Some(initial);
    let (sender, mut hints) = mpsc::channel(3);
    let (_seat, mut seat) = mpsc::channel(1);
    for (generation, target) in [("stale-generation", "stale"), ("old-generation", "pane")] {
        sender
            .try_send(SessionStartHint {
                generation: generation.into(),
                frame: ToChild::SessionStart {
                    target: target.into(),
                    session: "session".into(),
                },
            })
            .unwrap();
    }
    sender
        .try_send(SessionStartHint {
            generation: "old-generation".into(),
            frame: ToChild::LocalSessionStart(
                serde_json::from_value(serde_json::json!({
                    "pid": 12, "start": 34, "session": "local-session"
                }))
                .unwrap(),
            ),
        })
        .ok()
        .unwrap();
    let activation = fixture.activation();
    let mut targets = TargetLookups::new().1;
    tokio::select! {
        result = serve_host(&mut requests, &mut seat, &mut targets, &mut hints, &mut child, &activation) => {
            panic!("host exited before forwarding its observation hint: {result:?}");
        }
        () = async {
            timeout(crate::HANG_GUARD, async {
                assert!(matches!(recv::<ToChild>(&mut peer).await.unwrap(), ToChild::SessionStart { target, session }
                    if target == "pane" && session == "session"));
                let ToChild::LocalSessionStart(observation) = recv::<ToChild>(&mut peer).await.unwrap()
                else {
                    panic!("expected the ordinary terminal observation");
                };
                assert_eq!(serde_json::to_value(observation).unwrap(), serde_json::json!({
                    "pid": 12, "start": 34, "session": "local-session"
                }));
            }).await.unwrap();
        } => {}
    }
}

#[tokio::test]
async fn target_lookup_keeps_the_ninth_caller_when_eight_replies_are_pending() {
    let fixture = Fixture::new();
    let path =
        azami_worker::hook_receipts::socket_path_for_runtime(Some(&fixture.plan.state)).unwrap();
    let listener = Listener::bind(&path).unwrap();
    let (_installs, mut installs) = mpsc::channel(1);
    let (_hints, mut hints) = mpsc::channel(1);
    let (calls, mut incoming) = mpsc::channel(2);
    let (lookups, mut targets) = TargetLookups::new();
    let (accepted, mut intake_events) = mpsc::unbounded_channel();
    let (initial, mut peer) = fixture.child();
    let mut child = Some(initial);
    let activation = fixture.activation();
    let intake = fixture.receipts.receive_with_use(
        &listener,
        None,
        Duration::from_secs(2),
        |report, peer, current| {
            let LocalHookReport::ResolveTargets(request) = report else {
                panic!("expected a target lookup");
            };
            lookups.enqueue(current.generation, request, peer);
            accepted.send(()).unwrap();
        },
    );
    let lookup = || {
        let path = path.clone();
        tokio::spawn(async move {
            target_resolution::call(
                &path,
                &target_resolution::Request {
                    sources: vec!["fixture-pane".into()],
                },
            )
            .await
        })
    };
    let target = target_resolution::Target {
        source: "fixture-pane".into(),
        source_session: Some("fixture-session".into()),
        source_window: Some("fixture-window".into()),
        target: "fixture-target".into(),
        session: Some("fixture-session".into()),
        window: Some("fixture-window".into()),
        shared_terminal: false,
    };
    let reply = |frame| {
        let ToChild::ResolveTargets {
            attempt,
            generation,
            request,
        } = frame
        else {
            panic!("expected the current child to receive the target lookup");
        };
        assert_eq!(request.sources, ["fixture-pane"]);
        assert_eq!(generation, "old-generation");
        FromChild::ResolvedTargets {
            attempt,
            generation,
            targets: Some(vec![target.clone()]),
        }
    };
    let caller = async {
        let mut pending = Vec::new();
        for _ in 0..8 {
            let result = lookup();
            intake_events.recv().await.unwrap();
            pending.push((result, reply(recv(&mut peer).await.unwrap())));
        }
        // Eight requests reached the live child, and no reply has been released.
        let mut ninth = lookup();
        intake_events.recv().await.unwrap();
        assert_eq!(lookups.slots.available_permits(), 0);
        let evidence = serde_json::from_value(serde_json::json!({
            "generation": "old-generation", "order": 1, "prompt": "test-prompt",
            "expires": { "secs": 1, "nanos": 0 }, "prompt_expires_at_ms": 1000,
            "source_process": [1, 1], "source_transcript": [1, 2, 3, 4],
            "target_transcript": [5, 6, 7, 8], "source_pane": "source-pane",
            "source_binding": "source-binding", "target_pane": "fixture-pane",
            "target_binding": "target-binding", "target_session": "fixture-session",
            "target_pid": 1, "target_process": 1,
        }))
        .unwrap();
        assert!(
            calls
                .try_send(LocalSeatRequest::Continuation(evidence))
                .is_ok()
        );
        let (send_result, result) = oneshot::channel();
        let proof = serde_json::from_value(serde_json::json!({
            "command": "test-reconnect", "generation": "old-generation",
            "team": null, "member": "lead", "lookup": true, "pane": "fixture-pane",
            "binding": "target-binding", "native_session": "fixture-session",
            "claude": [1, 1], "terminal": [1, 1, 1], "sources": [],
        }))
        .unwrap();
        assert!(
            calls
                .try_send(LocalSeatRequest::Reconnect(proof, send_result))
                .is_ok()
        );
        assert!(matches!(
            recv::<ToChild>(&mut peer).await.unwrap(),
            ToChild::Continuation(_)
        ));
        let ToChild::Reconnect { attempt, evidence } = recv(&mut peer).await.unwrap() else {
            panic!("reconnect must reach the child before any lookup reply is released");
        };
        send(
            &mut peer,
            &FromChild::Reconnected {
                generation: evidence.generation,
                attempt,
                reply: ReconnectReply::NoPlacement,
            },
        )
        .await
        .unwrap();
        assert!(matches!(result.await.unwrap(), ReconnectReply::NoPlacement));
        for (_, response) in &pending {
            send(&mut peer, response).await.unwrap();
        }
        for (result, _) in pending {
            assert_eq!(
                result.await.unwrap().unwrap().as_slice(),
                std::slice::from_ref(&target)
            );
        }
        let overflow = tokio::select! {
            biased;
            result = &mut ninth => result.unwrap(),
            frame = recv(&mut peer) => {
                send(&mut peer, &reply(frame.unwrap())).await.unwrap();
                ninth.await.unwrap()
            }
        };
        let control = lookup();
        intake_events.recv().await.unwrap();
        let response = reply(recv(&mut peer).await.unwrap());
        send(&mut peer, &response).await.unwrap();
        assert_eq!(
            control.await.unwrap().unwrap().as_slice(),
            std::slice::from_ref(&target)
        );
        fixture.stop.send_replace(true);
        assert_eq!(
            overflow
                .expect("the ninth lookup must receive the child's reply")
                .as_slice(),
            std::slice::from_ref(&target),
        );
    };
    timeout(Duration::from_secs(4), async {
        tokio::select! {
            result = intake => panic!("lookup intake exited: {result:?}"),
            (result, ()) = async {
                tokio::join!(
                    serve_host(&mut installs, &mut incoming, &mut targets, &mut hints, &mut child, &activation),
                    caller,
                )
            } => result.unwrap(),
        }
    })
    .await
    .expect("the held lookups must settle after their replies are released");
}

#[tokio::test(start_paused = true)]
async fn target_lookup_reports_a_deadline_expiry_instead_of_an_empty_observation() {
    let (lookups, mut targets) = TargetLookups::new();
    let all_slots = lookups.slots.clone().try_acquire_many_owned(8).unwrap();
    let (request, mut caller) = UnixStream::pair().unwrap();
    lookups.enqueue(
        "old-generation".into(),
        target_resolution::Request {
            sources: vec!["fixture-pane".into()],
        },
        request,
    );
    let mut result = Vec::new();
    caller.read_to_end(&mut result).await.unwrap();
    assert_eq!(result, b"null");
    assert!(
        targets.try_recv().is_err(),
        "expired lookup cannot reach the child"
    );
    drop(all_slots);

    let (request, mut caller) = UnixStream::pair().unwrap();
    lookups.enqueue(
        "old-generation".into(),
        target_resolution::Request {
            sources: vec!["fixture-pane".into()],
        },
        request,
    );
    let TargetLookup {
        reply, queued_slot, ..
    } = targets.recv().await.unwrap();
    drop(queued_slot);
    result.clear();
    caller.read_to_end(&mut result).await.unwrap();
    assert_eq!(result, b"null");
    assert!(
        reply.is_closed(),
        "the expired caller no longer accepts a child reply"
    );
    assert_eq!(
        lookups.slots.available_permits(),
        8,
        "the next lookup can use the released slot"
    );
}

#[tokio::test]
async fn target_lookup_survives_a_full_seat_request_channel() {
    let fixture = Fixture::new();
    let (initial, mut peer) = fixture.child();
    let mut child = Some(initial);
    let (_installs, mut installs) = mpsc::channel(1);
    let (_hints, mut hints) = mpsc::channel(1);
    let (uses, mut incoming) = mpsc::channel(8);
    for _ in 0..8 {
        let evidence = serde_json::from_value(serde_json::json!({
            "command": "stale-command", "generation": "stale-generation",
            "team": null, "member": "lead", "lookup": true, "pane": "fixture-pane",
            "binding": "test-binding", "native_session": "fixture-session",
            "claude": [1, 1], "terminal": [1, 1, 1], "sources": [],
        }))
        .unwrap();
        let (send, _receive) = oneshot::channel();
        assert!(
            uses.try_send(LocalSeatRequest::Reconnect(evidence, send))
                .is_ok()
        );
    }
    assert_eq!(uses.capacity(), 0);
    let (mut caller, request) = UnixStream::pair().unwrap();
    let (lookups, mut targets) = TargetLookups::new();
    lookups.enqueue(
        "old-generation".into(),
        target_resolution::Request {
            sources: vec!["fixture-pane".into()],
        },
        request,
    );

    let activation = fixture.activation();
    let caller = async {
        let mut bytes = Vec::new();
        caller.read_to_end(&mut bytes).await.unwrap();
        fixture.stop.send_replace(true);
        assert_eq!(
            bytes, b"[]",
            "the accepted lookup must get the child's reply"
        );
    };
    let responder = async {
        let ToChild::ResolveTargets {
            attempt,
            generation,
            ..
        } = recv(&mut peer).await.unwrap()
        else {
            panic!("expected the target lookup");
        };
        send(
            &mut peer,
            &FromChild::ResolvedTargets {
                attempt,
                generation,
                targets: Some(vec![]),
            },
        )
        .await
        .unwrap();
    };
    timeout(Duration::from_secs(4), async {
        let (result, ()) = tokio::join!(
            serve_host(
                &mut installs,
                &mut incoming,
                &mut targets,
                &mut hints,
                &mut child,
                &activation
            ),
            async {
                tokio::join!(caller, responder);
            },
        );
        result.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_blocked_lookup_does_not_hold_up_reconnect_or_stop() {
    let fixture = Fixture::new();
    let (_installs, mut installs) = mpsc::channel(1);
    let (_hints, mut hints) = mpsc::channel(1);
    let (seats, mut seats_in) = mpsc::channel(1);
    let (lookups, mut targets) = TargetLookups::new();
    let (initial, _unread_child) = fixture.child();
    let writer = initial.link.writer.as_ref().unwrap();
    rustix::net::sockopt::set_socket_send_buffer_size(writer.as_ref(), 4096).unwrap();
    writer.writable().await.unwrap();
    loop {
        match writer.try_write(&[0]) {
            Ok(1) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
            other => panic!("could not fill the child link: {other:?}"),
        }
    }
    let mut child = Some(initial);
    let activation = fixture.activation();
    let (peer, _caller) = UnixStream::pair().unwrap();
    lookups.enqueue(
        "old-generation".into(),
        target_resolution::Request {
            sources: vec!["pane".into()],
        },
        peer,
    );
    // Make the lookup the only queued request on the first host poll.
    let lookup = targets.recv().await.unwrap();
    lookups.requests.send(lookup).unwrap();
    let host = serve_host(
        &mut installs,
        &mut seats_in,
        &mut targets,
        &mut hints,
        &mut child,
        &activation,
    );
    tokio::pin!(host);
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(host.as_mut().poll(cx)))
            .await
            .is_pending()
    );

    let proof = serde_json::from_value(serde_json::json!({
        "command": "test-reconnect", "generation": "stale-generation",
        "team": null, "member": "lead", "lookup": true, "pane": "pane",
        "binding": "binding", "native_session": "test-session",
        "claude": [1, 1], "terminal": [1, 1, 1], "sources": [],
    }))
    .unwrap();
    let (reply, mut result) = oneshot::channel();
    assert!(
        seats
            .try_send(LocalSeatRequest::Reconnect(proof, reply))
            .is_ok()
    );
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(host.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    let reconnect_ready = matches!(result.try_recv(), Ok(ReconnectReply::WorkerUnavailable));
    fixture.stop.send_replace(true);
    let stop_ready = matches!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(host.as_mut().poll(cx))).await,
        std::task::Poll::Ready(Ok(()))
    );
    assert_eq!(
        (reconnect_ready, stop_ready),
        (true, true),
        "the host must reject a stale reconnect and accept stop while the child is still blocked"
    );
}

#[tokio::test]
async fn reconnect_open_retires_an_unwritten_lookup_and_finishes_a_partial_frame() {
    use azami_protocol::{
        WORKER_CONNECTION_CAPABILITY, WORKER_DELIVERY_RECEIPTS_CAPABILITY,
        azami::v1::WorkerHeartbeatResponse,
    };
    use tokio::sync::Notify;

    let (heartbeat_arrived, mut arrival) = mpsc::channel(1);
    let release = Arc::new(Notify::new());
    let app = axum::Router::new()
        .route(
            "/azami.v1.HandshakeService/Handshake",
            axum::routing::post(|| async {
                admission_race::handshake(
                    0,
                    &[
                        WORKER_CONNECTION_CAPABILITY,
                        WORKER_DELIVERY_RECEIPTS_CAPABILITY,
                    ],
                )
            }),
        )
        .route(
            "/azami.v1.WorkerService/WorkerHeartbeat",
            axum::routing::post({
                let release = Arc::clone(&release);
                move || {
                    let release = Arc::clone(&release);
                    let heartbeat_arrived = heartbeat_arrived.clone();
                    async move {
                        heartbeat_arrived.send(()).await.unwrap();
                        release.notified().await;
                        let reply =
                            connectrpc::codec::encode_proto(&WorkerHeartbeatResponse::default())
                                .unwrap();
                        admission_race::response("application/proto", axum::body::Body::from(reply))
                    }
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = Client::new(
        &origin,
        2_000,
        azami_client::Credential::Worker("fixture-token".into()),
    )
    .unwrap();
    for written in [0, 2] {
        let fixture = Fixture::for_origin(&origin);
        let worker = client.connect_worker(Default::default()).await.unwrap();
        let activation = fixture.activation();
        let (mut child, mut peer) = fixture.child();
        let (size, bytes) = encode_frame(&ToChild::ResolveTargets {
            attempt: 1,
            generation: "old-generation".into(),
            request: target_resolution::Request {
                sources: vec!["pane".into()],
            },
        })
        .unwrap();
        let writer = child.link.writer.as_mut().unwrap();
        writer.write_all(&size[..written]).await.unwrap();
        writer.writable().await.unwrap();
        let mut frame = io::Cursor::new([size.as_slice(), bytes.as_slice()].concat());
        frame.set_position(written as u64);
        child.link.lookup = Some((Instant::now() + target_resolution::BUDGET, frame));

        send(
            &mut peer,
            &FromChild::Ready {
                origin: fixture.origin.clone(),
                node: worker.node_id().into(),
                generation: worker.generation().into(),
                retirement_ready: false,
                adapter: None,
            },
        )
        .await
        .unwrap();
        // Put Ready at the head of the supervisor's receive path before it
        // can poll the pending writer. The peer holds heartbeat confirmation.
        child.deferred_ready = Some(child.link.next(START_BUDGET).await.unwrap());
        let mut child = Some(child);
        let (_install, mut requests) = mpsc::channel(1);
        let (_seat, mut seats) = mpsc::channel(1);
        let (_hint, mut hints) = mpsc::channel(1);
        let mut targets = TargetLookups::new().1;
        let mut supervise = std::pin::pin!(serve_host(
            &mut requests,
            &mut seats,
            &mut targets,
            &mut hints,
            &mut child,
            &activation,
        ));
        assert!(futures_util::poll!(&mut supervise).is_pending());

        if written > 0 {
            assert!(matches!(
                recv::<ToChild>(&mut peer).await.unwrap(),
                ToChild::ResolveTargets { generation, .. } if generation == "old-generation"
            ));
        }
        assert!(matches!(
            recv::<ToChild>(&mut peer).await.unwrap(),
            ToChild::Open { generation } if generation == worker.generation()
        ));
        let mut heartbeat = std::pin::pin!(worker.heartbeat());
        tokio::select! {
            signal = arrival.recv() => assert_eq!(signal, Some(())),
            result = &mut heartbeat => panic!("opening heartbeat finished before its release: {result:?}"),
        }
        use rustix::net::{RecvFlags, recv as peek};
        assert_eq!(
            peek(&peer, &mut [0_u8; 1], RecvFlags::PEEK | RecvFlags::DONTWAIT),
            Err(rustix::io::Errno::AGAIN),
            "an obsolete lookup reached the child while its opening heartbeat was pending"
        );
        release.notify_one();
        heartbeat.await.unwrap();
        let confirm = async {
            send(
                &mut peer,
                &FromChild::Opened {
                    generation: worker.generation().into(),
                },
            )
            .await
            .unwrap();
            while fixture.status.lock().unwrap().admission.snapshot().state != AdmissionState::Open
            {
                tokio::task::yield_now().await;
            }
            fixture.stop.send_replace(true);
        };
        let (result, ()) = timeout(Duration::from_secs(2), async {
            tokio::join!(supervise, confirm)
        })
        .await
        .expect("the next generation did not open");
        result.unwrap();
    }
    server.abort();
}

#[tokio::test]
async fn control_finishes_a_partially_written_lookup_before_sending_its_frame() {
    let (stream, mut peer) = UnixStream::pair().unwrap();
    let mut link = Link::<FromChild>::new(stream);
    let (size, bytes) = encode_frame(&ToChild::ResolveTargets {
        attempt: 1,
        generation: "old-generation".into(),
        request: target_resolution::Request {
            sources: vec!["pane".into()],
        },
    })
    .unwrap();
    link.writer
        .as_mut()
        .unwrap()
        .write_all(&size[..2])
        .await
        .unwrap();
    let mut frame = io::Cursor::new([size.as_slice(), bytes.as_slice()].concat());
    frame.set_position(2);
    link.lookup = Some((Instant::now() + target_resolution::BUDGET, frame));

    link.send(&ToChild::Stop).await.unwrap();

    assert!(matches!(
        recv::<ToChild>(&mut peer).await.unwrap(),
        ToChild::ResolveTargets { attempt: 1, request, .. } if request.sources == ["pane"]
    ));
    assert!(matches!(
        recv::<ToChild>(&mut peer).await.unwrap(),
        ToChild::Stop
    ));
}

#[tokio::test]
async fn a_busy_control_link_drops_the_hint_and_keeps_seat_operations() {
    let fixture = Fixture::new();
    let (_installs, mut requests) = mpsc::channel(1);
    let (initial, mut peer) = fixture.child();
    let (send_hint, mut hints) = mpsc::channel(1);
    let (send_seat, mut seat) = mpsc::channel(1);
    let activation = fixture.activation();

    timeout(crate::HANG_GUARD, async {
        let writer = initial.link.writer.as_ref().unwrap();
        writer.writable().await.unwrap();
        let mut filled = 0;
        loop {
            match writer.try_write(&[0; 4096]) {
                Ok(size) if size > 0 => filled += size,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                other => panic!("could not fill the control link: {other:?}"),
            }
        }
        assert!(filled > 0);
        let mut child = Some(initial);
        send_hint
            .try_send(SessionStartHint {
                generation: "old-generation".into(),
                frame: ToChild::SessionStart {
                    target: "busy-pane".into(),
                    session: "session".into(),
                },
            })
            .ok()
            .unwrap();

        let caller = async {
            // Keep the child from reading until the host has picked up the hint.
            drop(send_hint.reserve().await.unwrap());
            let evidence = serde_json::from_value(serde_json::json!({
                "generation": "old-generation", "order": 1, "prompt": "test-prompt",
                "expires": {"secs": 1, "nanos": 0}, "prompt_expires_at_ms": 1000,
                "source_process": [1, 1], "source_transcript": [1, 2, 3, 4],
                "target_transcript": [5, 6, 7, 8], "source_pane": "source-pane",
                "source_binding": "source-binding", "target_pane": "target-pane",
                "target_binding": "target-binding", "target_session": "test-session",
                "target_pid": 1, "target_process": 1,
            }))
            .unwrap();
            send_seat
                .send(LocalSeatRequest::Continuation(evidence))
                .await
                .ok()
                .unwrap();
            let mut padding = vec![1; filled];
            peer.read_exact(&mut padding).await.unwrap();
            assert!(padding.iter().all(|byte| *byte == 0));
            assert!(matches!(
                recv::<ToChild>(&mut peer).await.unwrap(),
                ToChild::Continuation(evidence) if evidence.generation == "old-generation"
            ));

            let proof = serde_json::from_value(serde_json::json!({
                "command": "test-reconnect", "generation": "old-generation",
                "team": null, "member": "lead", "lookup": true, "pane": "target-pane",
                "binding": "target-binding", "native_session": "test-session",
                "claude": [1, 1], "terminal": [1, 1, 1], "sources": [],
            }))
            .unwrap();
            let (reply, result) = oneshot::channel();
            send_seat
                .send(LocalSeatRequest::Reconnect(proof, reply))
                .await
                .ok()
                .unwrap();
            let ToChild::Reconnect { attempt, .. } = recv(&mut peer).await.unwrap() else {
                panic!("expected reconnect after continuation");
            };
            send(
                &mut peer,
                &FromChild::Reconnected {
                    generation: "old-generation".into(),
                    attempt,
                    reply: ReconnectReply::NoPlacement,
                },
            )
            .await
            .unwrap();
            assert!(matches!(result.await.unwrap(), ReconnectReply::NoPlacement));

            fixture.stop.send_replace(true);
        };
        let mut targets = TargetLookups::new().1;
        let (host, ()) = tokio::join!(
            serve_host(
                &mut requests,
                &mut seat,
                &mut targets,
                &mut hints,
                &mut child,
                &activation
            ),
            caller
        );
        host.unwrap();
    })
    .await
    .expect("seat operations must survive a full hint write buffer");
}

#[tokio::test]
async fn an_incomplete_hint_closes_only_the_child_link() {
    let fixture = Fixture::new();
    let receipt = fixture.plan.state.join("receipt.sock");
    let installer = Socket::bind(installer_socket(&receipt)).unwrap();
    let (installs, mut requests) = mpsc::channel(1);
    let (_seat, mut seat) = mpsc::channel(1);
    let (send_hint, mut hints) = mpsc::channel(1);
    let (initial, mut peer) = fixture.child();
    let fingerprint = initial.fingerprint.clone();

    timeout(crate::HANG_GUARD, async {
        let writer = initial.link.writer.as_ref().unwrap();
        rustix::net::sockopt::set_socket_send_buffer_size(writer.as_ref(), 4096).unwrap();
        writer.writable().await.unwrap();
        let target = "x".repeat(FRAME_LIMIT / 2);
        let session = "test-session".to_owned();
        let (header, body) = encode_frame(&ToChild::SessionStart {
            target: target.clone(),
            session: session.clone(),
        })
        .unwrap();
        send_hint
            .try_send(SessionStartHint {
                generation: "old-generation".into(),
                frame: ToChild::SessionStart { target, session },
            })
            .ok()
            .unwrap();

        let mut child = Some(initial);
        let activation = fixture.activation();
        let caller = async {
            let mut received = Vec::new();
            peer.read_to_end(&mut received).await.unwrap();
            assert!(received.len() > header.len());
            assert!(received.len() < header.len() + body.len());
            assert_eq!(&received[..header.len()], &header);
            assert_eq!(
                &received[header.len()..],
                &body[..received.len() - header.len()]
            );

            let report = status(&receipt, std::process::id())
                .await
                .expect("the installer must still answer after the child link closes");
            assert_eq!(
                report.admission.unwrap().state,
                AdmissionState::ChildDisconnected
            );
            assert!(!report.delivery_ready);
            assert!(!report.recovery_pending);

            let mut connection = UnixStream::connect(installer_socket(&receipt))
                .await
                .unwrap();
            send(
                &mut connection,
                &Install {
                    version: HOST_VERSION,
                    host_pid: std::process::id(),
                    target: fingerprint,
                    inspect: false,
                },
            )
            .await
            .unwrap();
            assert!(matches!(
                recv::<InstallResult>(&mut connection).await.unwrap(),
                InstallResult::ChildUnavailable
            ));
            fixture.stop.send_replace(true);
        };

        let control = serve_control(
            &installer,
            &installs,
            &fixture.status,
            &fixture.intake_fault,
        );
        let mut targets = TargetLookups::new().1;
        let host = serve_host(
            &mut requests,
            &mut seat,
            &mut targets,
            &mut hints,
            &mut child,
            &activation,
        );
        let outcome = tokio::select! {
            (outcome, ()) = async { tokio::join!(host, caller) } => outcome,
            () = control => panic!("installer listener stopped"),
        };
        outcome.unwrap();
        assert!(
            *fixture.stop.borrow(),
            "the host exited before the installer reply"
        );
        let mut child = child.unwrap();
        assert!(child.identity.is_none());
        assert!(child.link.send(&ToChild::Stop).await.is_err());
    })
    .await
    .expect("a torn hint must leave the parent available");
}

#[tokio::test]
async fn an_invalid_frame_leaves_the_link_available() {
    let (local, mut peer) = UnixStream::pair().unwrap();
    let mut link = Link::<FromChild>::new(local);
    timeout(crate::HANG_GUARD, async {
        assert!(matches!(
            link.send(&"x".repeat(FRAME_LIMIT)).await,
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::InvalidData
        ));
        link.send(&ToChild::Stop).await.unwrap();
        assert!(matches!(
            recv::<ToChild>(&mut peer).await.unwrap(),
            ToChild::Stop
        ));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn status_reports_open_confirmation_while_the_child_has_not_acknowledged() {
    let fixture = Fixture::new();
    let receipt = fixture.plan.state.join("receipt.sock");
    let installer = Socket::bind(installer_socket(&receipt)).unwrap();
    let (installs, mut requests) = mpsc::channel(1);
    let (initial, mut peer) = fixture.child();
    let expected_pid = initial.process.id();
    let mut child = Some(initial);
    let activation = fixture.activation();
    let control = serve_control(
        &installer,
        &installs,
        &fixture.status,
        &fixture.intake_fault,
    );
    let (_use_sender, mut uses) = mpsc::channel(1);
    let (_hints, mut hints) = mpsc::channel(1);
    let mut targets = TargetLookups::new().1;
    let supervise = serve_host(
        &mut requests,
        &mut uses,
        &mut targets,
        &mut hints,
        &mut child,
        &activation,
    );
    let inspect = async {
        send(
            &mut peer,
            &FromChild::Ready {
                adapter: None,
                origin: ORIGIN.into(),
                node: "test-node".into(),
                generation: "next-generation".into(),
                retirement_ready: true,
            },
        )
        .await
        .unwrap();
        assert!(matches!(recv::<ToChild>(&mut peer).await.unwrap(),
            ToChild::Open { generation } if generation == "next-generation"));

        let report = status(&receipt, std::process::id())
            .await
            .expect("status must answer while Open is unacknowledged");
        assert_eq!(
            report.admission.unwrap().state,
            AdmissionState::AwaitingConfirmation
        );
        assert_eq!(report.delivery_pid, expected_pid);
        assert!(!report.delivery_ready);
        assert!(report.running_fingerprint.is_none());

        send(
            &mut peer,
            &FromChild::Opened {
                generation: "next-generation".into(),
            },
        )
        .await
        .unwrap();
        fixture.stop.send_replace(true);
    };
    timeout(crate::HANG_GUARD, async {
        tokio::select! {
            (result, ()) = async { tokio::join!(supervise, inspect) } => result.unwrap(),
            () = control => panic!("control listener exited before the inspection"),
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn admission_reports_origin_rejection_without_sending_open() {
    let fixture = Fixture::new();
    let (mut child, mut peer) = fixture.child();
    child.detach(&fixture.receipts);
    let ready = FromChild::Ready {
        adapter: None,
        origin: "https://elsewhere.example".into(),
        node: "test-node".into(),
        generation: "new".into(),
        retirement_ready: true,
    };
    assert!(matches!(
        child.ready(&fixture.activation(), ready, false).await,
        Err(Error::ChildOriginMismatch)
    ));
    assert_eq!(
        child.admission.snapshot().state,
        AdmissionState::OriginMismatch
    );
    assert!(matches!(
        recv::<ToChild>(&mut peer).await.unwrap(),
        ToChild::DeclineOpen { generation } if generation == "new"
    ));
}

#[test]
fn admission_is_optional_in_status_from_an_old_host() {
    let status: Status = serde_json::from_value(serde_json::json!({
        "delivery_pid": null,
        "running_fingerprint": null,
        "delivery_ready": false,
        "recovery_pending": false,
        "receipt_intake_fault": false
    }))
    .unwrap();
    assert!(status.admission.is_none());
}

struct Fixture {
    _directory: tempfile::TempDir,
    origin: String,
    plan: HostPlan,
    socket: Socket,
    receipts: ReceiptHost,
    intake_fault: AtomicBool,
    status: Mutex<HostStatus>,
    stop: watch::Sender<bool>,
}

impl Fixture {
    fn new() -> Self {
        Self::for_origin(ORIGIN)
    }

    fn for_origin(origin: &str) -> Self {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let root = std::fs::canonicalize(directory.path()).unwrap();
        let executable = root.join("candidate");
        crate::executable_fixture::write_executable(
            &executable,
            format!("#!/bin/sh\nprintf 'azami-managed-worker:{CHILD_VERSION}\\n'\n"),
            0o500,
        );
        let store = ReceiptStore::open(&root, origin).unwrap();
        Self {
            _directory: directory,
            origin: origin.to_owned(),
            socket: Socket::bind(root.join("child.sock")).unwrap(),
            receipts: ReceiptHost::new(store).unwrap(),
            intake_fault: AtomicBool::new(false),
            status: Mutex::new(HostStatus::new()),
            stop: watch::channel(false).0,
            plan: HostPlan {
                executable,
                config: None,
                state: root.clone(),
                environment: BTreeMap::new(),
                working_directory: root,
            },
        }
    }

    fn activation(&self) -> Activation<'_> {
        Activation {
            plan: &self.plan,
            child_socket: &self.socket,
            receipts: &self.receipts,
            origin: &self.origin,
            intake_fault: &self.intake_fault,
            status: &self.status,
            stop: self.stop.subscribe(),
        }
    }

    fn child(&self) -> (DeliveryChild, UnixStream) {
        self.child_for("old-generation")
    }

    fn child_for(&self, generation: &str) -> (DeliveryChild, UnixStream) {
        let (local, peer) = UnixStream::pair().unwrap();
        let process = Command::new("/bin/cat")
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let identity = ReceiptChild {
            origin: self.origin.clone(),
            node: "test-node".into(),
            instance: "test-child".into(),
            generation: generation.into(),
        };
        self.receipts.attach(identity.clone()).unwrap();
        let reconnects = Arc::default();
        let admission = AdmissionStatus::new();
        let adapter_observation = Arc::default();
        (
            DeliveryChild {
                receipt: None,
                adapter: None,
                adapter_observation: Arc::clone(&adapter_observation),
                build: "azami fixture".into(),
                selected_image: None,
                reconnects: Arc::clone(&reconnects),
                process,
                _image: tempfile::tempdir_in(&self.plan.state).unwrap(),
                link: host_child_link(local, admission.clone(), reconnects, adapter_observation),
                instance: identity.instance.clone(),
                identity: Some(identity),
                recovery_node: None,
                ready_at: None,
                opened: true,
                opening: false,
                deferred_ready: None,
                admission,
                fingerprint: "previous-build".into(),
                committing: None,
                retired: false,
            },
            peer,
        )
    }

    async fn save_receipt(&self) {
        self.save_receipt_for("test-delivery", "test-session").await;
    }

    async fn save_receipt_for(&self, delivery: &str, session: &str) {
        self.save_receipts_for([delivery.to_owned()], session).await;
    }

    async fn save_receipts_for(&self, deliveries: impl IntoIterator<Item = String>, session: &str) {
        let path = self.plan.state.join("hooks/receipt.sock");
        let listener = Listener::bind(&path).unwrap();
        let budget = Duration::from_secs(1);
        let token = if session == "retired-session" {
            "b"
        } else {
            "a"
        };
        let token = token.repeat(64);
        let prompts: Vec<_> = deliveries
            .into_iter()
            .map(|delivery| {
                DeliveryFrame::new(&delivery, &token)
                    .unwrap()
                    .append_to("fixture input")
            })
            .collect();
        // The fixture observes Codex. Give the socket peer that identity instead of
        // borrowing the test runner's agent ancestry.
        let mut sender = std::process::Command::new(std::env::current_exe().unwrap());
        sender
            .arg0("codex")
            .args(["--exact", "managed_worker::tests::send_fixture_receipt"])
            .env_clear()
            .env(RECEIPT_SENDER_PATH, &path)
            .env("AZAMI_TEST_RECEIPT_SESSION", session)
            .env(
                "AZAMI_TEST_RECEIPT_PROMPTS",
                serde_json::to_string(&prompts).unwrap(),
            );
        let mut sender = Command::from(sender);
        let output = sender.kill_on_drop(true).output();
        tokio::pin!(output);
        let mut deadline = Instant::now() + budget;
        for (index, _) in prompts.iter().enumerate() {
            deadline = Instant::now() + budget;
            let receive = self.receipts.receive(&listener, Some(&Provider), budget);
            tokio::time::timeout_at(deadline, async {
                tokio::select! {
                    biased;
                    saved = receive => saved.unwrap(),
                    exited = &mut output => panic!("Receipt sender exited before intake {index}: {:?}", exited.unwrap()),
                }
            })
            .await
            .unwrap_or_else(|_| panic!("Receipt intake {index} did not finish within its original budget"));
        }
        let output = tokio::time::timeout_at(deadline, output)
            .await
            .expect("Receipt sender did not exit within the last Receipt's budget")
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}

#[tokio::test]
async fn managed_host_admission_compares_canonical_origins() {
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum Expected {
        Opened,
        ChildOriginMismatch,
        InvalidHostOrigin,
    }
    use Expected::*;

    let cases = [
        ("https://example.test", "https://example.test", Opened),
        ("https://example.test/", "https://example.test", Opened),
        ("https://EXAMPLE.test/", "https://example.test", Opened),
        ("https://example.test:443/", "https://example.test", Opened),
        (
            "https://example.test:8443/",
            "https://example.test:8443",
            Opened,
        ),
        (
            "https://example.test/",
            "https://other.test",
            ChildOriginMismatch,
        ),
        (
            "https://example.test/",
            "https://example.test:8443",
            ChildOriginMismatch,
        ),
        (
            "https://127.0.0.1/",
            "http://127.0.0.1",
            ChildOriginMismatch,
        ),
        (
            "http://example.test/",
            "https://example.test",
            InvalidHostOrigin,
        ),
    ];

    for (host_origin, peer_origin, expected) in cases {
        let label = format!("{host_origin} against {peer_origin}");
        let canonical = parse_host_origin(host_origin);
        if expected == InvalidHostOrigin {
            assert!(matches!(canonical, Err(Error::Protocol)), "{label}");
            continue;
        }
        let fixture = Fixture::for_origin(&canonical.unwrap());
        let activation = fixture.activation();
        let (mut child, mut peer) = fixture.child();
        child.detach(&fixture.receipts);
        let generation = "test-generation";
        let message = FromChild::Ready {
            adapter: None,
            origin: peer_origin.into(),
            node: "test-node".into(),
            generation: generation.into(),
            retirement_ready: false,
        };
        if expected == Opened {
            let (result, ()) = tokio::join!(child.ready(&activation, message, false), async {
                let open: ToChild = timeout(crate::HANG_GUARD, recv(&mut peer))
                    .await
                    .unwrap_or_else(|_| panic!("{label}: missing Open"))
                    .unwrap();
                assert!(
                    matches!(open, ToChild::Open { generation: id } if id == generation),
                    "{label}"
                );
                send(
                    &mut peer,
                    &FromChild::Opened {
                        generation: generation.into(),
                    },
                )
                .await
                .unwrap();
            });
            assert!(result.is_ok() && child.opened, "{label}: {result:?}");
        } else {
            let result = child.ready(&activation, message, false).await;
            assert!(
                matches!(result, Err(Error::ChildOriginMismatch)),
                "{label}: {result:?}"
            );
            assert!(!child.opened && child.identity.is_none(), "{label}");
        }
    }
}

#[cfg(target_os = "linux")]
async fn run_pin_test_in_own_process() -> bool {
    const PIN_TEST_CHILD: &str = "AZAMI_PIN_TEST_CHILD";
    if std::env::var_os(PIN_TEST_CHILD).is_some() {
        return false;
    }
    // The real supervisor orders its process launches. Other tests sharing
    // this test runner can fork while an image's writer is still open.
    let thread = std::thread::current();
    let name = thread.name().expect("named pinned-image test");
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name])
        .env(PIN_TEST_CHILD, "1")
        .kill_on_drop(true)
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success()
            && String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"),
        "{output:?}"
    );
    true
}

#[tokio::test]
async fn installer_disconnect_before_commit_leaves_the_old_child() {
    #[cfg(target_os = "linux")]
    if run_pin_test_in_own_process().await {
        return;
    }

    let fixture = Fixture::new();
    let activation = fixture.activation();
    let (child, mut peer) = fixture.child();
    fixture.save_receipt().await;
    let child_pid = child.process.id();
    let mut child = Some(child);
    let mut recovery = None;
    let (installer, client) = UnixStream::pair().unwrap();
    let request = Install {
        version: HOST_VERSION,
        host_pid: std::process::id(),
        target: fingerprint(&fixture.plan.executable).unwrap(),
        inspect: false,
    };
    let (result, ()) = tokio::join!(
        activate(request, &installer, &mut child, &mut recovery, &activation),
        async {
            let ToChild::Prepare { transition, .. } = recv(&mut peer).await.unwrap() else {
                panic!("expected a preparation request");
            };
            send(
                &mut peer,
                &FromChild::Prepared {
                    transition,
                    ok: true,
                    refusal: None,
                },
            )
            .await
            .unwrap();
            let ToChild::Receipt {
                attempt,
                generation,
                receipt,
            } = recv(&mut peer).await.unwrap()
            else {
                panic!("expected to flush the pending receipt before commit");
            };
            drop(client);
            send(
                &mut peer,
                &FromChild::Receipt {
                    attempt,
                    generation,
                    command: receipt.into_request().command_id,
                    settlement: ReceiptSettlement::Accepted,
                },
            )
            .await
            .unwrap();
        }
    );
    assert!(matches!(result, Err(Error::InstallerDisconnected)));
    assert!(recovery.is_none());
    assert!(!fixture.plan.state.join("activation.json").exists());
    let child = child.as_ref().unwrap();
    assert_eq!(child.process.id(), child_pid);
    assert!(child.opened && child.committing.is_none());
    assert!(
        timeout(Duration::from_millis(25), recv::<ToChild>(&mut peer))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn incompatible_image_is_refused_before_preparing_the_current_child() {
    #[cfg(target_os = "linux")]
    if run_pin_test_in_own_process().await {
        return;
    }

    let fixture = Fixture::new();
    let activation = fixture.activation();
    let (current, mut peer) = fixture.child();
    let pid = current.process.id();
    let identity = current.identity.clone();
    let mut child = Some(current);
    let mut recovery = None;
    let (installer, _client) = UnixStream::pair().unwrap();
    let candidate = &fixture.plan.executable;
    std::fs::set_permissions(candidate, std::fs::Permissions::from_mode(0o700)).unwrap();
    crate::executable_fixture::write_executable(
        candidate,
        "#!/bin/sh\nprintf 'azami-managed-worker:9\\n'\n",
        0o700,
    );
    let request = Install {
        version: HOST_VERSION,
        host_pid: std::process::id(),
        target: fingerprint(candidate).unwrap(),
        inspect: false,
    };
    let result = tokio::select! {
        biased;
        _ = recv::<ToChild>(&mut peer) => panic!("incompatible image reached the current child"),
        result = activate(request, &installer, &mut child, &mut recovery, &activation) => result.unwrap(),
    };
    assert_eq!(result, InstallResult::ChildUnavailable);
    let current = child.as_ref().unwrap();
    assert_eq!(current.process.id(), pid);
    assert_eq!(current.identity, identity);
    assert!(current.opened && current.committing.is_none());
    assert!(recovery.is_none());
    assert!(!fixture.plan.state.join("activation.json").exists());
}

async fn external_io_with_paused_time<T>(
    budget: Duration,
    operation: impl Future<Output = T>,
) -> Option<T> {
    let deadline = std::time::Instant::now() + budget;
    let (done, waiting) = std::sync::mpsc::channel::<()>();
    // Tokio suppresses automatic clock advancement while a blocking task
    // runs. The blocking wait also bounds this real I/O in wall-clock time.
    let mut watchdog = tokio::task::spawn_blocking(move || {
        let _ = waiting.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()));
    });
    let result = tokio::select! {
        biased;
        _ = &mut watchdog => return None,
        result = operation => result,
    };
    drop(done);
    watchdog.await.unwrap();
    Some(result)
}

#[tokio::test(start_paused = true)]
async fn paused_receipt_intake_does_not_drop_a_peer_before_its_io_deadline() {
    use tokio::io::AsyncReadExt as _;

    let directory = tempfile::tempdir_in("/tmp").unwrap();
    let path = directory.path().join("hooks/receipt.sock");
    let listener = Listener::bind(&path).unwrap();
    let mut sender = UnixStream::connect(&path).await.unwrap();
    let start = Instant::now();
    // The only peer has connected but sends no frame. The listener would
    // discard it and await another peer if its virtual timer fired here.
    let result = external_io_with_paused_time(Duration::from_millis(20), async {
        let mut byte = [0];
        tokio::select! {
            _ = listener.receive_hook(Duration::from_secs(1)) => {
                panic!("intake unexpectedly returned");
            }
            read = sender.read(&mut byte) => read.unwrap(),
        }
    })
    .await;
    assert_eq!(
        result, None,
        "the real I/O deadline must fire before intake"
    );
    assert_eq!(Instant::now(), start);
}

#[tokio::test]
async fn a_spool_settlement_failure_keeps_forwarding_on_the_same_child() {
    let fixture = Fixture::new();
    let (mut child, mut peer) = fixture.child();
    fixture.save_receipt().await;
    fixture
        .save_receipt_for("later-delivery", "test-session")
        .await;
    tokio::time::pause();
    let identity = child.identity.clone().unwrap();
    let spool = fixture
        .plan
        .state
        .join("hook-receipts")
        .join(hex::encode(Sha256::digest(identity.origin.as_bytes())))
        .join(hex::encode(Sha256::digest(identity.node.as_bytes())));
    let held = spool.with_extension("held");
    let activation = fixture.activation();

    let accept = async |peer: &mut UnixStream, expected: &str| {
        let ToChild::Receipt {
            attempt,
            generation,
            receipt,
        } = recv(peer).await.unwrap()
        else {
            panic!("expected a Receipt");
        };
        let command = receipt.into_request().command_id;
        assert_eq!(command, expected);
        send(
            peer,
            &FromChild::Receipt {
                attempt,
                generation,
                command,
                settlement: ReceiptSettlement::Accepted,
            },
        )
        .await
        .unwrap();
        attempt
    };

    std::fs::rename(&spool, &held).unwrap();
    let (failed, first_attempt) = external_io_with_paused_time(Duration::from_secs(5), async {
        tokio::join!(
            forward_one(&mut child, &activation),
            accept(&mut peer, "hook-turn-started:test-delivery"),
        )
    })
    .await
    .expect("the first Receipt did not settle on the child");
    std::fs::rename(&held, &spool).unwrap();
    assert!(!failed.unwrap());
    assert_eq!(child.identity.as_ref(), Some(&identity));

    let (later, _) = external_io_with_paused_time(Duration::from_secs(5), async {
        tokio::join!(
            forward_one(&mut child, &activation),
            accept(&mut peer, "hook-turn-started:later-delivery"),
        )
    })
    .await
    .expect("the later Receipt did not settle on the same child");
    assert!(later.unwrap());

    assert!(fixture.receipts.claim(&identity).unwrap().is_none());
    // The settlement has already failed. Move the clock to the first
    // claim's backoff boundary while keeping the same child attached.
    tokio::time::advance(Duration::from_millis(250)).await;
    let (retried, retry_attempt) = external_io_with_paused_time(Duration::from_secs(5), async {
        tokio::join!(
            forward_one(&mut child, &activation),
            accept(&mut peer, "hook-turn-started:test-delivery"),
        )
    })
    .await
    .expect("the retained Receipt did not settle on the same child");
    assert!(retried.unwrap());
    assert_ne!(first_attempt, retry_attempt);
    assert!(fixture.receipts.claim(&identity).unwrap().is_none());
}

#[tokio::test]
async fn full_late_queue_allows_ordinary_receipts_and_activation() {
    #[cfg(target_os = "linux")]
    if run_pin_test_in_own_process().await {
        return;
    }

    const LATE_LIMIT: usize = 64;
    let fixture = Fixture::new();
    let (mut current, mut peer) = fixture.child();
    let identity = current.identity.clone().unwrap();
    fixture.save_receipt_for("ordinary", "test-session").await;
    fixture
        .save_receipts_for(
            (0..LATE_LIMIT).map(|index| format!("late-{index}")),
            "retired-session",
        )
        .await;
    let candidate = &fixture.plan.executable;
    let activation = fixture.activation();
    let (sent, ()) = tokio::join!(forward_one(&mut current, &activation), async {
        let frame: serde_json::Value = recv(&mut peer).await.unwrap();
        assert_eq!(frame["receipt"]["command_id"], "hook-turn-started:ordinary");
        assert_eq!(frame["receipt"]["native_session"], "test-session");
        assert_eq!(
            frame["receipt"]["token_digest"],
            serde_json::json!(Sha256::digest("a".repeat(64)).as_slice())
        );
        assert!(frame["receipt"].get("require_input_admission").is_none());
        send(
            &mut peer,
            &FromChild::Receipt {
                attempt: frame["attempt"].as_u64().unwrap(),
                generation: identity.generation.clone(),
                command: "hook-turn-started:ordinary".into(),
                settlement: ReceiptSettlement::Accepted,
            },
        )
        .await
        .unwrap();
    });
    assert!(sent.unwrap());
    let mut child = Some(current);
    let mut recovery = None;
    let (installer, _client) = UnixStream::pair().unwrap();
    let request = Install {
        version: HOST_VERSION,
        host_pid: std::process::id(),
        target: fingerprint(candidate).unwrap(),
        inspect: false,
    };
    let reason = WorkerRetirementReason::PendingEvidence;
    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(
            activate(request, &installer, &mut child, &mut recovery, &activation),
            async {
                let ToChild::Prepare { transition, .. } = recv(&mut peer).await.unwrap() else {
                    panic!("expected the candidate to reach preparation");
                };
                send(
                    &mut peer,
                    &FromChild::Prepared {
                        transition: transition.clone(),
                        ok: true,
                        refusal: None,
                    },
                )
                .await
                .unwrap();
                let ToChild::Receipt {
                    attempt,
                    generation,
                    receipt,
                } = recv(&mut peer).await.unwrap()
                else {
                    panic!("expected activation to flush the first late Receipt");
                };
                let receipt = receipt.into_request();
                assert!(receipt.require_input_admission);
                assert_eq!(receipt.command_id, "hook-turn-started:late-0");
                send(
                    &mut peer,
                    &FromChild::Receipt {
                        attempt,
                        generation,
                        command: receipt.command_id,
                        settlement: ReceiptSettlement::Accepted,
                    },
                )
                .await
                .unwrap();
                let ToChild::Commit {
                    transition: committed,
                } = recv(&mut peer).await.unwrap()
                else {
                    panic!("expected the candidate to reach commit");
                };
                assert_eq!(transition, committed);
                send(
                    &mut peer,
                    &FromChild::Retired {
                        transition,
                        outcome: RetirementOutcome::Released,
                        refusal: Some(reason),
                    },
                )
                .await
                .unwrap();
            }
        )
    })
    .await
    .unwrap();
    assert_eq!(
        result.unwrap(),
        InstallResult::RetirementRefused {
            reason,
            released: true
        }
    );
    child.unwrap().detach(&fixture.receipts);

    let (mut replacement, mut peer) = fixture.child();
    for index in 1..LATE_LIMIT {
        let (sent, ()) = tokio::join!(forward_one(&mut replacement, &activation), async {
            let ToChild::Receipt {
                attempt,
                generation,
                receipt,
            } = recv(&mut peer).await.unwrap()
            else {
                panic!("expected the parked receipt");
            };
            let request = receipt.into_request();
            assert!(request.require_input_admission);
            let evidence = request.hook_evidence.as_option().unwrap();
            assert_eq!(evidence.session_id, "retired-session");
            assert_eq!(
                evidence.token_digest,
                Sha256::digest("b".repeat(64)).as_slice()
            );
            assert_eq!(
                request.command_id,
                format!("hook-turn-started:late-{index}")
            );
            send(
                &mut peer,
                &FromChild::Receipt {
                    attempt,
                    generation,
                    command: request.command_id,
                    settlement: ReceiptSettlement::Accepted,
                },
            )
            .await
            .unwrap();
        });
        assert!(sent.unwrap());
    }
    assert!(!forward_one(&mut replacement, &activation).await.unwrap());
}

struct Provider;

impl WorkerHost for Provider {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(std::future::ready(Err(HostUnavailable)))
    }

    fn native_sessions(
        &self,
    ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(vec![NativeSessionIdentity {
            target: TargetId("test-pane".into()),
            binding: SessionId("test-binding".into()),
            agent_label: "codex".into(),
            id: "test-session".into(),
        }])))
    }

    fn submit<'a>(&'a self, _request: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        panic!("receipt validation must never submit input")
    }
}

#[tokio::test]
async fn unknown_commit_blocks_reconnecting_old_child_with_a_pending_receipt() {
    let fixture = Fixture::new();
    let activation = fixture.activation();
    let (child, mut peer) = fixture.child();
    let mut child = Some(child);
    let mut recovery = None;
    fixture.save_receipt().await;

    let current = child.as_mut().unwrap();
    let identity = current.identity.clone().unwrap();
    current.committing = Some(Recovery {
        transition: "test-transition".into(),
        target: "next-build".into(),
        old: identity.clone(),
    });
    current.opened = false;
    assert!(matches!(
        finish_retirement(
            "test-transition",
            (RetirementOutcome::Unknown, None),
            &mut child,
            &mut recovery,
            &activation,
            None
        )
        .await,
        Err(Error::Refused)
    ));
    // The control socket stays up while the same child reconnects to the
    // server with another generation after the uncertain commit.
    send(
        &mut peer,
        &FromChild::Ready {
            adapter: None,
            origin: ORIGIN.into(),
            node: identity.node.clone(),
            generation: "reconnected-generation".into(),
            retirement_ready: true,
        },
    )
    .await
    .unwrap();
    let current = child.as_mut().unwrap();
    assert!(!forward_one(current, &activation).await.unwrap());
    let ready = current.link.next(Duration::from_secs(1)).await.unwrap();
    assert!(matches!(
        current.ready(&activation, ready, false).await,
        Err(Error::Refused)
    ));
    assert!(
        timeout(Duration::from_millis(25), recv::<ToChild>(&mut peer))
            .await
            .is_err()
    );
    assert!(!current.opened && current.committing.is_some());
    assert!(fixture.receipts.claim(&identity).unwrap().is_some());
}

#[tokio::test]
async fn install_reports_the_acknowledged_outcome() {
    let fixture = Fixture::new();
    let receipt = fixture.plan.state.join("receipt.sock");
    let installer = Socket::bind(installer_socket(&receipt)).unwrap();
    let executable = Path::new("/bin/sh");
    for (reply, expected) in [
        (InstallResult::Unchanged, InstallOutcome::Unchanged),
        (InstallResult::Activated, InstallOutcome::Switched),
    ] {
        let peer = async {
            let mut stream = installer.accept().await.unwrap();
            let request = recv::<Install>(&mut stream).await.unwrap();
            assert_eq!(request.host_pid, std::process::id());
            assert!(!request.inspect);
            send(&mut stream, &reply).await.unwrap();
        };
        let (result, ()) = tokio::join!(install(&receipt, std::process::id(), executable), peer);
        assert_eq!(result.unwrap(), expected);
    }
}

#[tokio::test]
async fn pending_receipt_reports_a_confirmed_release_without_replacing_the_child() {
    let fixture = Fixture::new();
    let activation = fixture.activation();
    let (mut current, _peer) = fixture.child();
    let old = current.identity.clone().unwrap();
    current.committing = Some(Recovery {
        transition: "pending-receipt".into(),
        target: "next-build".into(),
        old: old.clone(),
    });
    current.opened = false;
    let mut child = Some(current);
    let mut recovery = None;
    let reason = WorkerRetirementReason::PendingEvidence;
    let result = finish_retirement(
        "pending-receipt",
        (RetirementOutcome::Released, Some(reason)),
        &mut child,
        &mut recovery,
        &activation,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        result,
        InstallResult::RetirementRefused {
            reason,
            released: true
        }
    );
    let child = child.unwrap();
    assert_eq!(child.identity.as_ref(), Some(&old));
    assert!(child.opened);
    assert!(child.committing.is_none());
    assert!(recovery.is_none());
}

#[tokio::test]
async fn late_open_keeps_forwarding_receipts_when_completion_cannot_be_saved() {
    let fixture = Fixture::new();
    let activation = fixture.activation();
    let (mut child, mut peer) = fixture.child();
    let pid = child.process.id();
    let mut recovery = Some(Recovery {
        transition: "transition".into(),
        target: child.fingerprint.clone(),
        old: child.identity.clone().unwrap(),
    });
    {
        let mut status = fixture.status.lock().unwrap();
        status.attach(&child);
        status.recovery_pending = true;
    }
    let record = fixture.plan.state.join("activation.json");
    std::fs::create_dir(&record).unwrap();

    child
        .begin_open(&activation, late_open_ready(&fixture), true)
        .await
        .unwrap();
    let ToChild::Open { generation } = recv(&mut peer).await.unwrap() else {
        panic!("replacement did not reach its admission handshake");
    };
    activation.observe_open(
        &mut child,
        FromChild::Opened {
            generation: generation.clone(),
        },
        &mut recovery,
    );
    assert!(child.owns_generation(&generation));
    assert!(child.process.try_wait().unwrap().is_none());
    assert!(recovery.is_some());
    {
        let status = fixture
            .status
            .lock()
            .unwrap()
            .snapshot(&fixture.intake_fault);
        assert!(status.delivery_ready && status.recovery_pending);
    }

    fixture.save_receipt().await;
    assert!(child.start_receipt(&activation).await.unwrap().is_some());
    assert!(matches!(
        recv::<ToChild>(&mut peer).await.unwrap(),
        ToChild::Receipt { generation: forwarded, .. } if forwarded == generation
    ));

    std::fs::remove_dir(&record).unwrap();
    let request = Install {
        version: HOST_VERSION,
        host_pid: std::process::id(),
        target: child.fingerprint.clone(),
        inspect: false,
    };
    let (installer, _client) = UnixStream::pair().unwrap();
    let mut child = Some(child);
    assert_eq!(
        activate(request, &installer, &mut child, &mut recovery, &activation)
            .await
            .unwrap(),
        InstallResult::Unchanged
    );
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(record).unwrap()).unwrap();
    assert_eq!(saved["phase"], "complete");
    assert!(recovery.is_none());
    let status = fixture
        .status
        .lock()
        .unwrap()
        .snapshot(&fixture.intake_fault);
    assert_eq!(status.delivery_pid, pid);
    assert!(status.delivery_ready && !status.recovery_pending);
}

#[tokio::test(start_paused = true)]
async fn replacement_admission_waits_without_opening_on_missing_confirmation() {
    let fixture = Fixture::new();
    let (mut child, mut peer) = fixture.child();
    child.opened = false;
    child
        .admission
        .observe(AdmissionProgress::RetirementCheckWaiting);
    let activation = fixture.activation();

    let result = await_replacement_ready(&mut child, &activation)
        .await
        .unwrap();
    assert_eq!(result, InstallResult::ReplacementWaiting);
    assert!(!child.opened);
    assert_eq!(
        child.admission.snapshot().state,
        AdmissionState::RetirementCheckWaiting
    );
    assert!(
        timeout(Duration::from_millis(50), recv::<ToChild>(&mut peer))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn replacement_admission_opens_after_a_short_wait_and_verified_check() {
    let fixture = Fixture::new();
    let (mut child, mut peer) = fixture.child();
    child.opened = false;
    child
        .admission
        .observe(AdmissionProgress::RetirementCheckWaiting);
    let activation = fixture.activation();

    let (result, ()) = tokio::join!(await_replacement_ready(&mut child, &activation), async {
        assert!(
            timeout(Duration::from_millis(20), recv::<ToChild>(&mut peer))
                .await
                .is_err()
        );
        send(
            &mut peer,
            &FromChild::Ready {
                adapter: None,
                origin: fixture.origin.clone(),
                node: "test-node".into(),
                generation: "new-generation".into(),
                retirement_ready: true,
            },
        )
        .await
        .unwrap();
        let ToChild::Open { generation } = recv(&mut peer).await.unwrap() else {
            panic!("expected Open after readiness");
        };
        assert_eq!(generation, "new-generation");
        send(&mut peer, &FromChild::Opened { generation })
            .await
            .unwrap();
    },);
    assert_eq!(result.unwrap(), InstallResult::Activated);
    assert!(child.opened);
}

#[tokio::test]
async fn replacement_admission_surfaces_a_definitive_refusal_without_opening() {
    let fixture = Fixture::new();
    let (mut child, mut peer) = fixture.child();
    child.opened = false;
    let activation = fixture.activation();
    send(
        &mut peer,
        &FromChild::Ready {
            adapter: None,
            origin: fixture.origin.clone(),
            node: "test-node".into(),
            generation: "new-generation".into(),
            retirement_ready: false,
        },
    )
    .await
    .unwrap();

    let result = await_replacement_ready(&mut child, &activation)
        .await
        .unwrap();
    assert_eq!(result, InstallResult::ReplacementUnsupported);
    assert!(!child.opened);
    assert_eq!(
        child.admission.snapshot().state,
        AdmissionState::RetirementUnsupported
    );
    assert!(matches!(
        recv::<ToChild>(&mut peer).await.unwrap(),
        ToChild::DeclineOpen { generation } if generation == "new-generation"
    ));
}

#[tokio::test]
async fn open_interruption_for_another_generation_is_a_protocol_error() {
    let fixture = Fixture::new();
    let (mut child, mut peer) = fixture.child();
    let activation = fixture.activation();
    let message = FromChild::Ready {
        adapter: None,
        origin: fixture.origin.clone(),
        node: "test-node".into(),
        generation: "current".into(),
        retirement_ready: false,
    };
    let (result, ()) = tokio::join!(child.ready(&activation, message, false), async {
        assert!(matches!(
            recv::<ToChild>(&mut peer).await.unwrap(),
            ToChild::Open { generation } if generation == "current"
        ));
        send(
            &mut peer,
            &FromChild::OpenInterrupted {
                generation: "other".into(),
            },
        )
        .await
        .unwrap();
    });
    assert!(matches!(result, Err(Error::Protocol)));
    assert!(!child.opened && child.identity.is_none());
    assert_eq!(
        child.admission.snapshot().state,
        AdmissionState::ConfirmationFailed
    );
}
#[tokio::test]
async fn late_reconnect_write_reply_does_not_answer_the_same_command_lookup() {
    let fixture = Fixture::new();
    let (initial, mut peer) = fixture.child();
    let mut child = Some(initial);
    let (keep_installs_open, mut installs) = mpsc::channel(1);
    let (calls, mut incoming) = mpsc::channel(1);
    let activation = fixture.activation();
    let (hints_tx, mut hints) = mpsc::channel(1);
    let mut targets = TargetLookups::new().1;
    let supervise = serve_host(
        &mut installs,
        &mut incoming,
        &mut targets,
        &mut hints,
        &mut child,
        &activation,
    );
    let caller = async {
        let _keep_installs_open = keep_installs_open;
        hints_tx
            .try_send(SessionStartHint {
                generation: "old-generation".into(),
                frame: ToChild::SessionStart {
                    target: "test-pane".into(),
                    session: "test-session".into(),
                },
            })
            .ok()
            .unwrap();
        assert!(matches!(
            recv::<ToChild>(&mut peer).await.unwrap(),
            ToChild::SessionStart { .. }
        ));
        // Leave the observation without a reply while the child handles reconnect.

        let proof = |lookup| {
            serde_json::from_value(serde_json::json!({
                "command": "same-command", "generation": "old-generation",
                "team": null, "member": "lead", "lookup": lookup, "pane": "test-pane",
                "binding": "test-binding", "native_session": "test-session",
                "claude": [1, 1], "terminal": [1, 1, 1], "sources": [],
            }))
            .unwrap()
        };
        let (tx, write_wait) = oneshot::channel();
        assert!(
            calls
                .send(LocalSeatRequest::Reconnect(proof(false), tx))
                .await
                .is_ok()
        );
        let write: serde_json::Value = recv(&mut peer).await.unwrap();
        // The first CLI stopped waiting after its budget expired.
        drop(write_wait);
        let (tx, lookup_wait) = oneshot::channel();
        assert!(
            calls
                .send(LocalSeatRequest::Reconnect(proof(true), tx))
                .await
                .is_ok()
        );
        let lookup: serde_json::Value = recv(&mut peer).await.unwrap();

        let response = |request: &serde_json::Value, result: ReconnectReply| {
            let evidence = request.get("evidence").unwrap_or(request);
            let mut frame = serde_json::json!({
                "kind": "reconnected", "generation": evidence["generation"], "reply": result,
            });
            assert_eq!(request["kind"], "reconnect");
            assert_eq!(evidence["command"], "same-command");
            if let Some(attempt) = request.get("attempt") {
                frame["attempt"] = attempt.clone();
            } else {
                frame["command"] = evidence["command"].clone();
            }
            frame
        };
        let late = ReconnectReply::Moved {
            team: "run:original".into(),
            member: "original".into(),
        };
        send(&mut peer, &response(&write, late)).await.unwrap();
        send(&mut peer, &response(&lookup, ReconnectReply::NoPlacement))
            .await
            .unwrap();
        assert!(
            matches!(lookup_wait.await.unwrap(), ReconnectReply::NoPlacement),
            "the lookup must receive its own reply"
        );
        fixture.stop.send_replace(true);
    };
    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(supervise, caller)
    })
    .await
    .unwrap();
    result.unwrap();
}

#[allow(
    dead_code,
    reason = "The worker_receipts integration binary supplies the real Ledger."
)]
pub(crate) async fn exercise_held_receipt(
    deliveries: [&str; 2],
    record: impl AsyncFn(azami_client::RecordDeliveryReceiptRequest) -> String,
) {
    let fixture = Fixture::new();
    let (initial, mut peer) = fixture.child();
    let mut old_closed = initial.link.closed.clone();
    fixture
        .save_receipts_for(deliveries.map(str::to_owned), "test-session")
        .await;
    let mut child = Some(initial);
    let activation = fixture.activation();
    let (install, mut installs) = mpsc::channel(1);
    let (_seat, mut seat) = mpsc::channel(1);
    let (_hint, mut hints) = mpsc::channel(1);
    let (lookups, mut targets) = TargetLookups::new();

    async fn next_receipt(
        peer: &mut UnixStream,
    ) -> (FromChild, azami_client::RecordDeliveryReceiptRequest) {
        let ToChild::Receipt {
            attempt,
            generation,
            receipt,
        } = recv(peer).await.unwrap()
        else {
            panic!("expected the next Receipt");
        };
        let request = receipt.into_request();
        let reply = FromChild::Receipt {
            attempt,
            generation,
            command: request.command_id.clone(),
            settlement: ReceiptSettlement::Accepted,
        };
        (reply, request)
    }

    let select_window = async |peer: &mut UnixStream, generation: &str| {
        let (local, caller) = UnixStream::pair().unwrap();
        lookups.enqueue(
            generation.into(),
            target_resolution::Request {
                sources: vec!["fixture-pane".into()],
            },
            local,
        );
        let ToChild::ResolveTargets {
            attempt,
            generation,
            ..
        } = recv(peer).await.unwrap()
        else {
            panic!("another Receipt was sent before the held attempt ended");
        };
        send(
            peer,
            &FromChild::ResolvedTargets {
                attempt,
                generation,
                targets: Some(Vec::new()),
            },
        )
        .await
        .unwrap();
        use tokio::io::AsyncReadExt as _;
        let mut response = Vec::new();
        let mut caller = caller;
        caller.read_to_end(&mut response).await.unwrap();
        assert_eq!(response, b"[]");
    };

    let request_install = async |target: String| {
        let (host, caller) = UnixStream::pair().unwrap();
        let request = Install {
            version: HOST_VERSION,
            host_pid: std::process::id(),
            target,
            inspect: false,
        };
        install.send((request, host)).await.unwrap();
        caller
    };
    let stage = std::cell::Cell::new("first Receipt");
    let exercised = external_io_with_paused_time(Duration::from_secs(12), async {
        let (a, a_event, old_attempt) = tokio::select! {
            biased;
            result = serve_host(&mut installs, &mut seat, &mut targets, &mut hints, &mut child, &activation) => {
                panic!("host exited during Receipt forwarding: {result:?}");
            }
            result = async {
                let (late_a, a) = next_receipt(&mut peer).await;
                assert_eq!(a.receipt.as_option().unwrap().delivery_id, deliveries[0]);
                stage.set("record A");
                let a_event = record(a.clone()).await;
                stage.set("lookup before expiry");
                select_window(&mut peer, "old-generation").await;
                tokio::time::pause();
                tokio::time::advance(RECEIPT_REPLY_BUDGET + Duration::from_millis(150)).await;
                stage.set("lookup after expiry");
                select_window(&mut peer, "old-generation").await;
                stage.set("install the same image while A is held");
                let mut unchanged = request_install("previous-build".into()).await;
                assert_eq!(recv::<InstallResult>(&mut unchanged).await.unwrap(), InstallResult::Unchanged);

                stage.set("prepare a different image while A is held");
                let mut replacement = request_install(fingerprint(&fixture.plan.executable).unwrap()).await;
                let ToChild::Prepare { transition, generation } = recv(&mut peer).await.unwrap() else {
                    panic!("the host must send Prepare before the held Receipt replies");
                };
                assert_eq!(generation, "old-generation");
                send(&mut peer, &late_a).await.unwrap();
                send(&mut peer, &FromChild::Prepared { transition, ok: false, refusal: None }).await.unwrap();
                assert_eq!(recv::<InstallResult>(&mut replacement).await.unwrap(), InstallResult::Busy);

                tokio::time::resume();
                stage.set("second Receipt");
                let (accept_b, b) = next_receipt(&mut peer).await;
                assert_eq!(b.receipt.as_option().unwrap().delivery_id, deliveries[1]);
                assert_ne!(record(b).await, a_event);
                send(&mut peer, &accept_b).await.unwrap();

                stage.set("retry A before disconnect");
                let (held, replay) = next_receipt(&mut peer).await;
                assert_eq!(replay, a);
                assert_eq!(record(replay).await, a_event);
                let FromChild::Receipt { attempt, .. } = held else { unreachable!() };
                stage.set("disconnect with A awaiting settlement");
                drop(peer);
                old_closed.wait_for(|closed| *closed).await.unwrap();
                (a, a_event, attempt)
            } => result
        };
        assert!(child.as_ref().is_none_or(|current| current.identity.is_none()));
        let (replacement, mut peer) = fixture.child_for("replacement-generation");
        child = Some(replacement);
        stage.set("replay A on the replacement child");
        tokio::select! {
            biased;
            result = serve_host(&mut installs, &mut seat, &mut targets, &mut hints, &mut child, &activation) => {
                panic!("replacement host loop exited: {result:?}");
            }
            () = async {
                let (accept_a, replay) = next_receipt(&mut peer).await;
                let FromChild::Receipt { attempt, ref generation, .. } = accept_a else { unreachable!() };
                assert_ne!(attempt, old_attempt);
                assert_eq!(generation, "replacement-generation");
                assert_eq!(replay, a);
                assert_eq!(record(replay).await, a_event);
                send(&mut peer, &accept_a).await.unwrap();
                select_window(&mut peer, "replacement-generation").await;
            } => {}
        }
    }).await;
    assert!(
        exercised.is_some(),
        "Receipt exercise stopped at {}",
        stage.get()
    );
}

mod held_receipt_control {
    use super::*;
    use axum::{
        Router,
        body::{Body, Bytes},
        http::{Response, header},
        routing::post,
    };
    use azami_protocol::{
        WORKER_CONNECTION_CAPABILITY, WORKER_DELIVERY_RECEIPTS_CAPABILITY,
        azami::v1::{
            HandshakeResponse, PeerCompatibility, RecordDeliveryReceiptResponse, WorkerConnection,
            handshake_response::Outcome,
        },
    };
    use std::sync::atomic::AtomicUsize;

    fn protobuf(body: Result<Bytes, connectrpc::ConnectError>) -> Response<Body> {
        Response::builder()
            .header(header::CONTENT_TYPE, "application/proto")
            .body(Body::from(body.unwrap()))
            .unwrap()
    }

    #[tokio::test]
    async fn selected_window_lookup_replies_while_receipt_response_is_held() {
        tokio::task::LocalSet::new()
            .run_until(timeout(Duration::from_secs(12), exercise()))
            .await
            .unwrap();
    }

    async fn exercise() {
        let (arrived, arrival) = oneshot::channel();
        let (release, released) = oneshot::channel();
        let gate = Arc::new(Mutex::new(Some((arrived, released))));
        let count = Arc::new(AtomicUsize::new(0));
        let server = Router::new()
            .route(
                "/azami.v1.HandshakeService/Handshake",
                post(|| async {
                    protobuf(connectrpc::codec::encode_proto(&HandshakeResponse {
                        peer: PeerCompatibility {
                            version: 1,
                            minimum_supported_version: 1,
                            capabilities: [
                                WORKER_CONNECTION_CAPABILITY,
                                WORKER_DELIVERY_RECEIPTS_CAPABILITY,
                            ]
                            .map(str::to_owned)
                            .to_vec(),
                            ..Default::default()
                        }
                        .into(),
                        worker: WorkerConnection {
                            node_id: "fixture-node".into(),
                            generation: "fixture-generation".into(),
                            ..Default::default()
                        }
                        .into(),
                        outcome: Some(Outcome::NegotiatedVersion(1)),
                        ..Default::default()
                    }))
                }),
            )
            .route(
                "/azami.v1.WorkerService/RecordDeliveryReceipt",
                post({
                    let count = Arc::clone(&count);
                    move |_: Bytes| {
                        let gate = gate.lock().unwrap().take();
                        count.fetch_add(1, Ordering::Relaxed);
                        async move {
                            let (arrived, released) = gate.expect("one Receipt submission");
                            arrived.send(()).unwrap();
                            released.await.unwrap();
                            protobuf(connectrpc::codec::encode_proto(
                                &RecordDeliveryReceiptResponse {
                                    event_id: "fixture-receipt".into(),
                                    ..Default::default()
                                },
                            ))
                        }
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
        let client = Client::new(
            &origin,
            8_000,
            azami_client::Credential::Worker("fixture-token".into()),
        )
        .unwrap();
        let worker = client
            .connect_worker(azami_client::WorkerHandshake::default())
            .await
            .unwrap();
        let generation = worker.generation().to_owned();
        let (host_stream, child_stream) = UnixStream::pair().unwrap();
        let mut host: Link<FromChild> = Link::new(host_stream);
        let (ready, readiness) = mpsc::channel(1);
        let (retirements, _retirement_receiver) = mpsc::channel(1);
        let child = tokio::task::spawn_local(async move {
            child_bridge(
                Link::new(child_stream),
                readiness,
                retirements,
                origin,
                None,
                (
                    false,
                    AdapterSource {
                        endpoint: None,
                        observations: None,
                    },
                ),
                Arc::new(azami_worker::claude::ClaudeHost::new(None)),
            )
            .await
            .unwrap();
        });
        let (open, opening) = oneshot::channel();
        let (opened, waiting) = oneshot::channel();
        ready
            .send(GenerationReady {
                worker,
                open,
                opened: waiting,
            })
            .await
            .ok()
            .unwrap();
        assert!(matches!(
            host.incoming.recv().await,
            Some(FromChild::Ready { .. })
        ));
        host.send(&ToChild::Open {
            generation: generation.clone(),
        })
        .await
        .unwrap();
        opening.await.unwrap();
        opened.send(()).unwrap();
        assert!(matches!(
            host.incoming.recv().await,
            Some(FromChild::Opened { .. })
        ));

        let lookup = |attempt| ToChild::ResolveTargets {
            attempt,
            generation: generation.clone(),
            request: target_resolution::Request {
                sources: vec!["fixture-pane".into()],
            },
        };
        host.send(&lookup(1)).await.unwrap();
        assert!(matches!(
            host.incoming.recv().await,
            Some(FromChild::ResolvedTargets {
                attempt: 1,
                targets: Some(_),
                ..
            })
        ));
        eprintln!("Control: original selected-window lookup replied");
        let receipt = ReceiptPayload::from_request(&azami_client::RecordDeliveryReceiptRequest {
            command_id: "hook-turn-started:fixture-delivery".into(),
            hook_evidence: azami_client::DeliveryHookEvidence {
                session_id: "fixture-conversation".into(),
                token_digest: vec![7; 32],
                ..Default::default()
            }
            .into(),
            receipt: azami_client::DeliveryReceipt {
                delivery_id: "fixture-delivery".into(),
                stage: azami_client::ReceiptStage::TurnStarted.into(),
                source: azami_client::ReceiptSource::AgentHook.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
        .unwrap();
        host.send(&ToChild::Receipt {
            attempt: 1,
            generation: generation.clone(),
            receipt: Box::new(receipt),
        })
        .await
        .unwrap();
        arrival.await.unwrap();
        host.send(&lookup(2)).await.unwrap();
        let early = timeout(Duration::from_secs(1), host.incoming.recv()).await;
        let replied_while_held = match early {
            Ok(Some(FromChild::ResolvedTargets {
                attempt: 2,
                targets: Some(_),
                ..
            })) => true,
            Err(_) => false,
            _ => panic!("unexpected child reply while the Receipt response is held"),
        };

        release.send(()).unwrap();
        assert!(
            matches!(host.incoming.recv().await, Some(FromChild::Receipt {
            attempt: 1, command, settlement: ReceiptSettlement::Accepted, ..
            }) if command == "hook-turn-started:fixture-delivery")
        );
        if !replied_while_held {
            assert!(matches!(
                host.incoming.recv().await,
                Some(FromChild::ResolvedTargets {
                    attempt: 2,
                    targets: Some(_),
                    ..
                })
            ));
            eprintln!("Control: lookup replied only after the original Receipt settled");
        }
        host.send(&ToChild::Stop).await.unwrap();
        child.await.unwrap();
        server.abort();
        assert_eq!(count.load(Ordering::Relaxed), 1);
        assert!(
            replied_while_held,
            "the child could not reply to the lookup while the Receipt response was held"
        );
    }
}

mod admission_race {
    use super::*;
    use axum::{
        Router,
        body::{Body, Bytes},
        http::{Response, StatusCode, header},
        routing::post,
    };
    use azami_protocol::{
        WORKER_CONNECTION_CAPABILITY, WORKER_DELIVERY_INPUT_CAPABILITY,
        WORKER_DELIVERY_OFFERS_CAPABILITY, WORKER_DELIVERY_RECEIPTS_CAPABILITY,
        WORKER_DELIVERY_REOFFER_CAPABILITY, WORKER_OBSERVATIONS_CAPABILITY,
        azami::v1::{
            Delivery, DeliveryAction, DeliveryPurpose, HandshakeResponse,
            Message as DeliveryMessage, PeerCompatibility, ReportObservationsRequest,
            ReportObservationsResponse, WorkerConnection, WorkerHeartbeatRequest,
            WorkerHeartbeatResponse, handshake_response::Outcome, report_observations_response,
        },
    };
    use futures_util::{StreamExt as _, stream};
    use std::sync::atomic::AtomicUsize;

    struct FixtureObservations;

    impl WorkerHost for FixtureObservations {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            Box::pin(std::future::ready(Ok(ObservationSubscription {
                initial: azami_plugin::ObservationSnapshot { panes: Vec::new() },
                updates: Box::new(Self),
            })))
        }

        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            unreachable!("the test records the managed delivery callback")
        }
    }

    impl azami_plugin::ObservationUpdates for FixtureObservations {
        fn next(
            &mut self,
        ) -> HostFuture<'_, Result<azami_plugin::ObservationChange, azami_plugin::ContinuityLost>>
        {
            Box::pin(std::future::pending())
        }
    }

    pub(super) fn response(content_type: &str, body: Body) -> Response<Body> {
        Response::builder()
            .header(header::CONTENT_TYPE, content_type)
            .body(body)
            .unwrap()
    }

    pub(super) fn handshake(generation: usize, capabilities: &[&str]) -> Response<Body> {
        let body = connectrpc::codec::encode_proto(&HandshakeResponse {
            peer: PeerCompatibility {
                version: 1,
                minimum_supported_version: 1,
                capabilities: capabilities.iter().map(|name| (*name).to_owned()).collect(),
                ..Default::default()
            }
            .into(),
            worker: WorkerConnection {
                node_id: "test-node".into(),
                generation: format!("fixture-{generation}"),
                ..Default::default()
            }
            .into(),
            outcome: Some(Outcome::NegotiatedVersion(1)),
            ..Default::default()
        })
        .unwrap();
        response("application/proto", Body::from(body))
    }

    #[tokio::test]
    async fn reconnects_when_admission_loses_the_open_receiver() {
        exercise(Fault::BeforeOpen).await;
    }

    #[tokio::test]
    async fn reconnects_when_admission_loses_the_open_confirmation() {
        exercise(Fault::BeforeConfirmation).await;
    }

    #[tokio::test]
    async fn child_rejects_open_for_another_generation() {
        exercise(Fault::WrongGeneration).await;
    }

    #[tokio::test]
    async fn managed_delivery_resumes_once_after_nine_interrupted_opens() {
        tokio::task::LocalSet::new()
            .run_until(timeout(Duration::from_secs(10), deliver_after_reconnects()))
            .await
            .expect("the final generation did not deliver");
    }

    async fn deliver_after_reconnects() {
        const LOSSES: usize = 9;
        const DELIVERY: &str = "fixture-delivery";
        let attempts = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/azami.v1.HandshakeService/Handshake",
                post({
                    let attempts = Arc::clone(&attempts);
                    move |body: Bytes| {
                        let attempt = attempts.fetch_add(1, Ordering::Relaxed);
                        async move {
                            let request: azami_protocol::azami::v1::HandshakeRequest =
                                connectrpc::codec::decode_proto(&body).unwrap();
                            assert!(
                                request
                                    .peer
                                    .as_option()
                                    .unwrap()
                                    .capabilities
                                    .iter()
                                    .any(|capability| capability
                                        == azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY),
                                "each managed Worker generation must advertise direct delivery"
                            );
                            assert!(attempt <= LOSSES, "unexpected extra reconnect");
                            handshake(
                                attempt,
                                &[
                                    WORKER_CONNECTION_CAPABILITY,
                                    WORKER_OBSERVATIONS_CAPABILITY,
                                    azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY,
                                    WORKER_DELIVERY_OFFERS_CAPABILITY,
                                    WORKER_DELIVERY_RECEIPTS_CAPABILITY,
                                    WORKER_DELIVERY_INPUT_CAPABILITY,
                                    WORKER_DELIVERY_REOFFER_CAPABILITY,
                                ],
                            )
                        }
                    }
                }),
            )
            .route(
                "/azami.v1.WorkerService/ReportObservations",
                post(|body: Bytes| async move {
                    let request: ReportObservationsRequest =
                        connectrpc::codec::decode_proto(&body).unwrap();
                    let body = connectrpc::codec::encode_proto(&ReportObservationsResponse {
                        outcome: Some(report_observations_response::Outcome::AcceptedSequence(
                            request.sequence,
                        )),
                        ..Default::default()
                    })
                    .unwrap();
                    response("application/proto", Body::from(body))
                }),
            )
            .route(
                "/azami.v1.WorkerService/WorkerHeartbeat",
                post(|body: Bytes| async move {
                    let request: WorkerHeartbeatRequest =
                        connectrpc::codec::decode_proto(&body).unwrap();
                    if request.connection_generation == format!("fixture-{LOSSES}") {
                        let body =
                            connectrpc::codec::encode_proto(&WorkerHeartbeatResponse::default())
                                .unwrap();
                        response("application/proto", Body::from(body))
                    } else {
                        // The initial heartbeat occurs after Open, before the
                        // connection confirms admission or reads any offer.
                        Response::builder()
                            .status(StatusCode::SERVICE_UNAVAILABLE)
                            .header(header::CONTENT_TYPE, "application/json")
                            .body(Body::from(r#"{"code":"unavailable"}"#))
                            .unwrap()
                    }
                }),
            )
            .route(
                "/azami.v1.WorkerService/SubscribeDeliveries",
                post(|| async {
                    let body = connectrpc::codec::encode_proto(&Delivery {
                        action: DeliveryAction::FencedHandOff.into(),
                        purpose: DeliveryPurpose::Work.into(),
                        delivery_id: DELIVERY.into(),
                        run_id: "run:fixture".into(),
                        assignment_id: "task:fixture".into(),
                        member_id: "fixture-member".into(),
                        pane_id: "fixture-pane".into(),
                        expected_session_id: "fixture-session".into(),
                        message: DeliveryMessage::default().into(),
                        ..Default::default()
                    })
                    .unwrap();
                    let mut frame = vec![0];
                    frame.extend(u32::try_from(body.len()).unwrap().to_be_bytes());
                    frame.extend(body);
                    let offers = stream::once(async { Ok::<_, io::Error>(Bytes::from(frame)) })
                        .chain(stream::pending());
                    response("application/connect+proto", Body::from_stream(offers))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = Client::new(
            &origin,
            2_000,
            azami_client::Credential::Worker("fixture-token".into()),
        )
        .unwrap()
        .with_delivery_offers();
        let fixture = Fixture::for_origin(&origin);
        let activation = fixture.activation();
        let (mut host, stream) = fixture.child();
        let (ready, readiness) = mpsc::channel(1);
        let (retirements, requests) = mpsc::channel(1);
        let (stop, stopping) = oneshot::channel::<()>();
        let (delivered, mut deliveries) = mpsc::unbounded_channel();
        let provider = Arc::new(azami_worker::claude::ClaudeHost::new(None));
        let timing = WorkerTiming {
            heartbeat_interval_ms: std::num::NonZeroU64::new(5_000).unwrap(),
            reconnect_initial_delay: Duration::ZERO,
            reconnect_max_delay: Duration::ZERO,
            ..azami_config::WorkerDeployment::default().resolve().unwrap()
        };
        let connection = azami_worker::run_managed_connection(
            &client,
            timing,
            Box::new(FixtureObservations),
            (
                async {
                    let _ = stopping.await;
                },
                |_| {},
            ),
            async |worker, _, offer| {
                delivered
                    .send((worker.generation().to_owned(), offer.delivery_id))
                    .unwrap();
                Ok(())
            },
            ManagedConnection {
                ready,
                retirements: requests,
                admission: None,
                receipt_data_directory: fixture.plan.state.clone(),
            },
        );
        let child = child_bridge(
            Link::new(stream),
            readiness,
            retirements,
            origin,
            None,
            (
                false,
                AdapterSource {
                    endpoint: None,
                    observations: None,
                },
            ),
            provider,
        );
        let drive_host = async {
            for attempt in 0..=LOSSES {
                let message = host.link.next(Duration::from_secs(2)).await.unwrap();
                assert!(
                    matches!(&message, FromChild::Ready { generation, .. } if generation == &format!("fixture-{attempt}"))
                );
                let outcome = host.ready(&activation, message, false).await.unwrap();
                if attempt < LOSSES {
                    assert_eq!(outcome, OpenOutcome::Interrupted);
                    assert!(deliveries.try_recv().is_err());
                } else {
                    assert_eq!(outcome, OpenOutcome::Opened);
                }
            }
            assert_eq!(
                deliveries.recv().await.unwrap(),
                (format!("fixture-{LOSSES}"), DELIVERY.into())
            );
            host.link.send(&ToChild::Stop).await.unwrap();
            stop.send(()).unwrap();
        };
        let (connection, child, ()) = tokio::join!(connection, child, drive_host);
        connection.unwrap();
        child.unwrap();
        assert!(deliveries.try_recv().is_err());
        assert_eq!(attempts.load(Ordering::Relaxed), LOSSES + 1);
        server.abort();
    }

    #[derive(Clone, Copy)]
    enum Fault {
        BeforeOpen,
        BeforeConfirmation,
        WrongGeneration,
    }

    async fn exercise(fault: Fault) {
        let local = tokio::task::LocalSet::new();
        local
            .run_until(timeout(Duration::from_secs(5), sequence(fault)))
            .await
            .expect("managed admission sequence did not finish");
    }

    async fn publish_ready(
        client: &Client,
        ready: &mpsc::Sender<GenerationReady>,
    ) -> (String, oneshot::Receiver<()>, oneshot::Sender<()>) {
        let worker = client.connect_worker(Default::default()).await.unwrap();
        let generation = worker.generation().to_owned();
        let (open, opening) = oneshot::channel();
        let (opened, confirmation) = oneshot::channel();
        ready
            .send(GenerationReady {
                worker,
                open,
                opened: confirmation,
            })
            .await
            .ok()
            .unwrap();
        (generation, opening, opened)
    }

    async fn sequence(fault: Fault) {
        let generation = Arc::new(AtomicUsize::new(0));
        let app = Router::new().route(
            "/azami.v1.HandshakeService/Handshake",
            post(move || {
                let next = generation.fetch_add(1, Ordering::Relaxed);
                async move {
                    handshake(
                        next,
                        &[
                            WORKER_CONNECTION_CAPABILITY,
                            WORKER_DELIVERY_RECEIPTS_CAPABILITY,
                        ],
                    )
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = Client::new(
            &origin,
            2_000,
            azami_client::Credential::Worker("fixture-token".into()),
        )
        .unwrap();
        let fixture = Fixture::for_origin(&origin);
        let activation = fixture.activation();
        let (mut host, stream) = fixture.child();
        let (ready, readiness) = mpsc::channel(1);
        let (retirements, _requests) = mpsc::channel(1);
        let mut bridge = tokio::task::spawn_local(async move {
            child_bridge(
                Link::new(stream),
                readiness,
                retirements,
                origin,
                None,
                (
                    false,
                    AdapterSource {
                        endpoint: None,
                        observations: None,
                    },
                ),
                Arc::new(azami_worker::claude::ClaudeHost::new(None)),
            )
            .await
        });

        let mut queued = publish_ready(&client, &ready).await;
        let after_open = match fault {
            Fault::BeforeOpen => false,
            Fault::BeforeConfirmation => true,
            Fault::WrongGeneration => {
                let (_, opening, _opened) = queued;
                assert!(matches!(
                    host.link.next(Duration::from_secs(2)).await.unwrap(),
                    FromChild::Ready { .. }
                ));
                host.link
                    .send(&ToChild::Open {
                        generation: "other-generation".into(),
                    })
                    .await
                    .unwrap();
                assert!(matches!(bridge.await.unwrap(), Err(Error::Protocol)));
                assert!(opening.await.is_err());
                server.abort();
                return;
            }
        };

        // Lose two consecutive generations before allowing any input.
        for fail_after_open in [after_open, !after_open] {
            let (generation, opening, opened) = queued;
            let message = host.link.next(Duration::from_secs(2)).await.unwrap();
            assert!(
                matches!(&message, FromChild::Ready { generation: value, .. } if value == &generation)
            );

            let result = if fail_after_open {
                let (result, ()) = tokio::join!(host.ready(&activation, message, false), async {
                    opening.await.unwrap();
                    drop(opened);
                });
                queued = publish_ready(&client, &ready).await;
                result
            } else {
                drop(opening);
                drop(opened);
                // The new Ready can already be queued when the old Open arrives.
                queued = publish_ready(&client, &ready).await;
                host.ready(&activation, message, false).await
            };
            if host.link.incoming.is_closed() {
                let child_result = (&mut bridge).await.unwrap();
                panic!(
                    "delivery child exited after connection loss: parent={result:?}, child={child_result:?}"
                );
            }
            assert_eq!(result.unwrap(), OpenOutcome::Interrupted);
            assert!(!host.owns_generation(&generation));
            assert!(host.identity.is_none());
        }

        let (generation, opening, opened) = queued;
        let message = host.link.next(Duration::from_secs(2)).await.unwrap();
        let (result, ()) = tokio::join!(host.ready(&activation, message, false), async {
            opening.await.unwrap();
            opened.send(()).unwrap();
        });
        assert_eq!(result.unwrap(), OpenOutcome::Opened);
        assert!(host.owns_generation(&generation));
        host.link.send(&ToChild::Stop).await.unwrap();
        bridge.await.unwrap().unwrap();
        server.abort();
    }
}

impl DeliveryChild {
    async fn ready(
        &mut self,
        context: &Activation<'_>,
        message: FromChild,
        replacing: bool,
    ) -> Result<OpenOutcome, Error> {
        self.begin_open(context, message, replacing).await?;
        let reply = self.link.next(START_BUDGET).await?;
        self.finish_open(context, reply)
    }
}

#[tokio::test]
async fn recovered_child_cannot_change_the_receipt_queue_node() {
    let fixture = Fixture::new();
    let (mut child, _peer) = fixture.child();
    child.recovery_node = Some("test-node".into());
    let ready = FromChild::Ready {
        origin: fixture.origin.clone(),
        node: "different-node".into(),
        generation: "different-generation".into(),
        retirement_ready: true,
        adapter: None,
    };
    assert!(matches!(
        child.begin_open(&fixture.activation(), ready, false).await,
        Err(Error::RecoveryNode(RecoveryNodeError::Mismatch))
    ));
    assert!(!child.opening);
    assert!(child.identity.is_none());
    assert_eq!(
        fixture.receipts.selected_node().as_deref(),
        Some("test-node")
    );
}

fn late_open_ready(fixture: &Fixture) -> FromChild {
    FromChild::Ready {
        adapter: None,
        origin: fixture.origin.clone(),
        node: "test-node".into(),
        generation: "late-generation".into(),
        retirement_ready: true,
    }
}

async fn assert_late_open_is_served(
    fixture: &Fixture,
    child: DeliveryChild,
    peer: &mut UnixStream,
    expect_open: bool,
) {
    let mut child = Some(child);
    let (_installs, mut requests) = mpsc::channel(1);
    let (_seat_sender, mut seat) = mpsc::channel(1);
    let (_hint_sender, mut hints) = mpsc::channel(1);
    let mut targets = TargetLookups::new().1;
    let activation = fixture.activation();
    let (host, ()) = external_io_with_paused_time(Duration::from_secs(3), async {
        tokio::join!(
            serve_host(
                &mut requests,
                &mut seat,
                &mut targets,
                &mut hints,
                &mut child,
                &activation
            ),
            async {
                if expect_open {
                    assert!(matches!(recv::<ToChild>(peer).await.unwrap(),
                    ToChild::Open { generation } if generation == "late-generation"));
                }
                send(
                    peer,
                    &FromChild::Opened {
                        generation: "late-generation".into(),
                    },
                )
                .await
                .unwrap();
                while fixture.status.lock().unwrap().admission.snapshot().state
                    != AdmissionState::Open
                {
                    tokio::task::yield_now().await;
                }
                fixture.stop.send_replace(true);
            },
        )
    })
    .await
    .expect("host did not process Opened");
    host.unwrap();
    assert!(child.unwrap().owns_generation("late-generation"));
}

#[tokio::test(start_paused = true)]
async fn late_open_survives_replacement_reply_deadline() {
    let fixture = Fixture::new();
    let (mut child, mut peer) = fixture.child();
    child.opened = false;
    let activation = fixture.activation();
    let (result, ()) = external_io_with_paused_time(Duration::from_secs(3), async {
        tokio::join!(await_replacement_ready(&mut child, &activation), async {
            send(&mut peer, &late_open_ready(&fixture)).await.unwrap();
            assert!(matches!(recv::<ToChild>(&mut peer).await.unwrap(),
            ToChild::Open { generation } if generation == "late-generation"));
            tokio::time::advance(START_BUDGET * 2).await;
        })
    })
    .await
    .expect("Open did not reach the installation deadline");
    assert_eq!(
        result.ok(),
        Some(InstallResult::ReplacementWaiting),
        "the installer deadline must leave the same Open awaiting its outcome"
    );
    assert_late_open_is_served(&fixture, child, &mut peer, false).await;
}

#[tokio::test]
async fn late_open_survives_receipt_flush_deadline() {
    let fixture = Fixture::new();
    let (mut child, mut peer) = fixture.child();
    fixture.save_receipt().await;
    tokio::time::pause();
    let activation = fixture.activation();
    external_io_with_paused_time(Duration::from_secs(3), async {
    let mut ready_sent = false;
    let mut flushed = std::pin::pin!(forward_one(&mut child, &activation));
    tokio::select! {
        result = &mut flushed => {
            assert!(ready_sent, "Receipt flush ended before the peer returned Ready");
            assert!(!result.unwrap());
        }
        frame = async {
            assert!(matches!(recv::<ToChild>(&mut peer).await.unwrap(), ToChild::Receipt { .. }));
            send(&mut peer, &late_open_ready(&fixture)).await.unwrap();
            ready_sent = true;
            recv::<ToChild>(&mut peer).await.unwrap()
        } => {
            assert!(matches!(frame, ToChild::Open { .. }));
            tokio::time::advance(Duration::from_secs(6)).await;
            assert!(!flushed.await.unwrap());
            panic!("Receipt flush sent Open, then abandoned it at the Receipt deadline");
        }
    }
    }).await.expect("Receipt flush did not reach the Ready boundary");
    assert_late_open_is_served(&fixture, child, &mut peer, true).await;
}

const STARTUP_CHILD_IMAGE: &str = "AZAMI_TEST_STARTUP_CHILD_IMAGE";
/// How a fixture child departs from a cooperative one. See `startup_fixture_child`.
const STARTUP_CHILD_MODE: &str = "AZAMI_TEST_STARTUP_CHILD_MODE";

#[derive(Clone, Copy)]
enum SlowStart {
    Probe,
    Greeting,
    KilledProbe,
    KilledChild,
}

/// Stand in for the delivery child started by `first_start_fixture`.
#[test]
fn startup_fixture_child() {
    use std::io::{Read as _, Write as _};

    let Some(image) = std::env::var_os(STARTUP_CHILD_IMAGE) else {
        return;
    };
    let mode = std::env::var(STARTUP_CHILD_MODE).unwrap_or_default();
    let socket = std::env::var_os(CHILD_SOCKET).unwrap();
    let mut stream = std::os::unix::net::UnixStream::connect(&socket).unwrap();
    if mode == "silent" {
        // The second connection is still queued when the host gives up.
        let _queued = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        std::thread::sleep(Duration::from_secs(60));
        return;
    }
    let (size, hello) = encode_frame(&Hello {
        version: CHILD_VERSION,
        token: std::env::var(CHILD_TOKEN).unwrap(),
        fingerprint: fingerprint(Path::new(&image)).unwrap(),
        build: "azami fixture".into(),
    })
    .unwrap();
    stream.write_all(&size).unwrap();
    stream.write_all(&hello).unwrap();
    if mode == "exits-before-ready" {
        return;
    }
    let mut reply = |message: &FromChild| {
        let (size, frame) = encode_frame(message).unwrap();
        stream.write_all(&size).unwrap();
        stream.write_all(&frame).unwrap();
        let mut size = [0; 4];
        stream.read_exact(&mut size).ok()?;
        let mut frame = vec![0; u32::from_be_bytes(size) as usize];
        stream.read_exact(&mut frame).ok()?;
        serde_json::from_slice::<ToChild>(&frame).ok()
    };
    let mut next = reply(&FromChild::Ready {
        adapter: None,
        origin: ORIGIN.into(),
        node: "test-node".into(),
        generation: format!("generation-{}", std::process::id()),
        retirement_ready: true,
    });
    // The host's Stop frame, or its exit, ends this child.
    loop {
        next = match next {
            Some(ToChild::Open { generation }) => reply(&FromChild::Opened { generation }),
            Some(ToChild::Prepare { transition, .. }) => reply(&FromChild::Prepared {
                transition,
                ok: true,
                refusal: None,
            }),
            Some(ToChild::Commit { transition }) => {
                if mode == "retires-late" {
                    std::thread::sleep(EXIT_BUDGET + Duration::from_secs(1));
                }
                let (size, frame) = encode_frame(&FromChild::Retired {
                    transition,
                    outcome: RetirementOutcome::Retired,
                    refusal: None,
                })
                .unwrap();
                stream.write_all(&size).unwrap();
                stream.write_all(&frame).unwrap();
                match mode.as_str() {
                    "exits-late" => std::thread::sleep(EXIT_BUDGET + Duration::from_secs(1)),
                    "fails-after-retiring" => std::process::exit(1),
                    _ => {}
                }
                return;
            }
            _ => return,
        };
    }
}

/// The executable counts its launches beside itself and runs `probe` or `child`
/// for the matching phase. Shell text sees the launch number in `$count`.
fn first_start_fixture(probe: &str, child: &str) -> Fixture {
    let fixture = Fixture::new();
    let root = fixture.plan.state.display();
    let test = std::env::current_exe().unwrap();
    std::fs::remove_file(&fixture.plan.executable).unwrap();
    crate::executable_fixture::write_executable(
        &fixture.plan.executable,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = {PROBE} ]; then phase=probe; else phase=child; fi\n\
             echo launch >> '{root}'/$phase\n\
             count=$(($(/usr/bin/wc -l < '{root}'/$phase)))\n\
             if [ $phase = probe ]; then\n\
             {probe}\n\
             printf 'azami-managed-worker:{CHILD_VERSION}\\n'\n\
             exit\n\
             fi\n\
             export {STARTUP_CHILD_IMAGE}=\"$0\"\n\
             {child}\n\
             exec '{}' --exact managed_worker::tests::startup_fixture_child\n",
            test.display()
        ),
        0o500,
    );
    fixture
}

impl Fixture {
    fn launches(&self, phase: &str) -> usize {
        std::fs::read_to_string(self.plan.state.join(phase))
            .map_or(0, |launches| launches.lines().count())
    }

    /// Supervise from the first launch. `act` drives the running host.
    async fn supervise(
        &self,
        act: impl AsyncFnOnce(&mpsc::Sender<(Install, UnixStream)>),
    ) -> Result<(), Error> {
        let (installs, mut requests) = mpsc::channel(1);
        let (_seat_sender, mut seat) = mpsc::channel(1);
        let (_hint_sender, mut hints) = mpsc::channel(1);
        let (_lookups, mut targets) = TargetLookups::new();
        let activation = self.activation();
        let mut host = std::pin::pin!(supervise_host(
            &mut requests,
            &mut seat,
            &mut targets,
            &mut hints,
            &activation,
        ));
        tokio::select! {
            result = &mut host => return result,
            () = act(&installs) => {}
        }
        self.stop.send_replace(true);
        host.await
    }

    /// Select another executable that behaves the same and return its fingerprint.
    fn select_next_build(&self) -> String {
        let mut next = std::fs::read(&self.plan.executable).unwrap();
        next.extend_from_slice(b"# the next build\n");
        std::fs::remove_file(&self.plan.executable).unwrap();
        crate::executable_fixture::write_executable(&self.plan.executable, next, 0o500);
        fingerprint(&self.plan.executable).unwrap()
    }

    /// Wait for delivery through a child other than `previous`.
    async fn until_open(&self, previous: u32) -> u32 {
        loop {
            let status = self.status.lock().unwrap().snapshot(&self.intake_fault);
            if let Some(pid) = status.delivery_pid
                && status.delivery_ready
                && pid != previous
            {
                return pid;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn until_message(&self, expected: &str) {
        while self
            .status
            .lock()
            .unwrap()
            .admission
            .snapshot()
            .state
            .message()
            != expected
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn until_child_attached(&self) {
        while self.status.lock().unwrap().delivery.is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

async fn request_install(
    installs: &mpsc::Sender<(Install, UnixStream)>,
    target: &str,
) -> InstallResult {
    let (host, mut installer) = UnixStream::pair().unwrap();
    let request = Install {
        version: HOST_VERSION,
        host_pid: std::process::id(),
        target: target.into(),
        inspect: false,
    };
    assert!(installs.send((request, host)).await.is_ok());
    recv(&mut installer).await.unwrap()
}

async fn verify_slow_first_start(slow: SlowStart) {
    let fixture = match slow {
        SlowStart::Probe => first_start_fixture("[ $count -gt 1 ] || exec /bin/sleep 60", ""),
        SlowStart::Greeting => first_start_fixture(
            "",
            &format!("[ $count -gt 1 ] || export {STARTUP_CHILD_MODE}=silent"),
        ),
        SlowStart::KilledProbe => first_start_fixture("[ $count -gt 1 ] || kill -9 $$", ""),
        SlowStart::KilledChild => first_start_fixture("", "[ $count -gt 1 ] || kill -9 $$"),
    };
    let phase = match slow {
        SlowStart::Probe | SlowStart::KilledProbe => "probe",
        SlowStart::Greeting | SlowStart::KilledChild => "child",
    };
    timeout(
        Duration::from_secs(60),
        fixture.supervise(async |_| fixture.until_child_attached().await),
    )
    .await
    .expect("the host neither started a child nor gave up")
    .expect("a slow first start must not end the host");
    // A busy test machine can also delay a later launch.
    assert!(fixture.launches(phase) >= 2);
}

#[tokio::test]
async fn slow_first_probe_is_retried_without_help() {
    verify_slow_first_start(SlowStart::Probe).await;
}

#[tokio::test]
async fn silent_first_child_is_retried_without_help() {
    verify_slow_first_start(SlowStart::Greeting).await;
}

#[tokio::test]
async fn first_child_that_exits_before_greeting_ends_the_host_at_once() {
    let fixture = first_start_fixture("", "exit 78");
    let error = timeout(
        START_BUDGET / 2,
        fixture.supervise(async |_| std::future::pending().await),
    )
    .await
    .expect("an exited child must not use up the start budget")
    .unwrap_err();
    assert!(error.to_string().contains("exit status: 78"), "{error}");
    assert_eq!(fixture.launches("child"), 1);
}

#[tokio::test]
async fn first_child_from_another_build_ends_the_host_at_once() {
    let fixture = first_start_fixture("echo azami-managed-worker:0; exit", "");
    assert!(matches!(
        fixture
            .supervise(async |_| std::future::pending().await)
            .await,
        Err(Error::ChildProtocolMismatch)
    ));
    assert_eq!(fixture.launches("probe"), 1);
}

#[tokio::test]
async fn start_retry_answers_an_installer_and_stops_when_asked() {
    let fixture = first_start_fixture("exec /bin/sleep 60", "");
    timeout(
        Duration::from_secs(20),
        fixture.supervise(async |installs| {
            assert_eq!(
                request_install(installs, "another build").await,
                InstallResult::ChildUnavailable
            );
        }),
    )
    .await
    .expect("the installer or the stop request waited for the start to succeed")
    .unwrap();
}

#[tokio::test]
async fn killed_first_probe_is_retried_without_help() {
    verify_slow_first_start(SlowStart::KilledProbe).await;
}

#[tokio::test]
async fn killed_first_child_is_retried_without_help() {
    verify_slow_first_start(SlowStart::KilledChild).await;
}

#[tokio::test]
async fn first_probe_may_use_the_whole_start_budget() {
    let fixture = first_start_fixture("/bin/sleep 5", "");
    timeout(
        Duration::from_secs(60),
        fixture.supervise(async |_| fixture.until_child_attached().await),
    )
    .await
    .expect("the host did not start its child")
    .unwrap();
    assert_eq!(
        fixture.launches("probe"),
        1,
        "every attempt copies the image again, so a probe limit shorter than a busy start never passes"
    );
}

#[tokio::test]
async fn failed_continuation_keeps_the_host_for_child_recovery() {
    // An earlier partial write leaves the host without a writer.
    verify_failed_continuation(true, "test-session").await;
}

#[tokio::test]
async fn oversized_continuation_closes_the_link_of_its_child() {
    verify_failed_continuation(false, &"s".repeat(2 * FRAME_LIMIT)).await;
}

async fn verify_failed_continuation(writer_lost: bool, session: &str) {
    let fixture = Fixture::new();
    let (mut initial, mut peer) = fixture.child();
    if writer_lost {
        initial.link.writer = None;
    }
    let mut child = Some(initial);
    let (_installs, mut requests) = mpsc::channel(1);
    let (seats, mut seat) = mpsc::channel(1);
    let (_hint_sender, mut hints) = mpsc::channel(1);
    let (_lookups, mut targets) = TargetLookups::new();
    let activation = fixture.activation();
    let evidence = serde_json::from_value(serde_json::json!({
        "generation": "old-generation", "order": 1, "prompt": "test-prompt",
        "expires": {"secs": 1, "nanos": 0}, "prompt_expires_at_ms": 1000,
        "source_process": [1, 1], "source_transcript": [1, 2, 3, 4],
        "target_transcript": [5, 6, 7, 8], "source_pane": "source-pane",
        "source_binding": "source-binding", "target_pane": "target-pane",
        "target_binding": "target-binding", "target_session": session,
        "target_pid": 1, "target_process": 1,
    }))
    .unwrap();
    assert!(
        seats
            .try_send(LocalSeatRequest::Continuation(evidence))
            .is_ok()
    );
    let mut host = std::pin::pin!(serve_host(
        &mut requests,
        &mut seat,
        &mut targets,
        &mut hints,
        &mut child,
        &activation,
    ));
    let disconnected = async {
        while fixture.status.lock().unwrap().admission.snapshot().state
            != AdmissionState::ChildDisconnected
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        result = &mut host => panic!("one failed relay ended the host: {result:?}"),
        reached = timeout(crate::HANG_GUARD, disconnected) => {
            reached.expect("the host kept a child it could no longer reach");
        }
    }
    assert_eq!(
        timeout(
            crate::HANG_GUARD,
            tokio::io::AsyncReadExt::read(&mut peer, &mut [0])
        )
        .await
        .expect("the child cannot learn that the host left it")
        .unwrap(),
        0
    );
    fixture.stop.send_replace(true);
    host.await.unwrap();
}

#[tokio::test]
async fn stop_during_a_start_attempt_ends_the_host_without_another_attempt() {
    let fixture = first_start_fixture("", &format!("export {STARTUP_CHILD_MODE}=silent"));
    timeout(
        START_BUDGET * 2,
        fixture.supervise(async |_| {
            while fixture.launches("child") == 0 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }),
    )
    .await
    .expect("stop waited longer than the running attempt")
    .expect("a stop request is not a start failure");
    assert_eq!(fixture.launches("child"), 1);
}

#[test]
fn only_failures_that_can_pass_repeat_the_first_start() {
    use rustix::io::Errno;
    use std::os::unix::process::ExitStatusExt as _;

    let exit = |raw| Error::ChildExited(std::process::ExitStatus::from_raw(raw));
    for error in [
        Error::Timeout,
        Error::Io(Errno::AGAIN.into()),
        Error::Io(Errno::NOMEM.into()),
        Error::TargetChanged,
        exit(9),
    ] {
        assert!(error.first_start_can_recover(), "{error:?}");
    }
    for error in [
        Error::ChildProtocolMismatch,
        Error::Protocol,
        Error::Io(Errno::NOENT.into()),
        exit(78 << 8),
    ] {
        assert!(!error.first_start_can_recover(), "{error:?}");
    }
}

#[test]
fn start_delays_grow_to_their_limit() {
    let delays: Vec<_> = std::iter::successors(Some(START_RETRY_MIN), |delay| {
        Some(next_start_delay(*delay))
    })
    .map(|delay| delay.as_secs())
    .take(7)
    .collect();
    assert_eq!(delays, [1, 2, 4, 8, 16, 30, 30]);
}

fn kill_child(pid: u32) {
    use rustix::process::{Pid, Signal, kill_process};
    kill_process(
        Pid::from_raw(pid.try_into().unwrap()).unwrap(),
        Signal::KILL,
    )
    .unwrap();
}

/// The first recovery start exceeds its budget. Recovery must still finish
/// without help, and a child that keeps exiting must still stop.
async fn verify_slow_recovery(probe: &str, child: &str) {
    let fixture = first_start_fixture(probe, child);
    timeout(
        Duration::from_secs(90),
        fixture.supervise(async |_| {
            let first = fixture.until_open(0).await;
            kill_child(first);
            fixture.until_message("admission-start-retrying").await;
            let second = fixture.until_open(first).await;
            kill_child(second);
            fixture
                .until_message(AdmissionState::ChildRecoveryExhausted.message())
                .await;
        }),
    )
    .await
    .expect("one slow start left delivery stopped")
    .unwrap();
}

#[tokio::test]
async fn slow_recovery_probe_is_retried_without_help() {
    verify_slow_recovery("[ $count -ne 2 ] || exec /bin/sleep 60", "").await;
}

#[tokio::test]
async fn silent_recovery_child_is_retried_without_help() {
    verify_slow_recovery(
        "",
        &format!("[ $count -ne 2 ] || export {STARTUP_CHILD_MODE}=silent"),
    )
    .await;
}

#[tokio::test]
async fn recovery_is_available_again_after_steady_delivery() {
    let fixture = first_start_fixture("", "");
    timeout(
        // The clock moves ten minutes ahead below.
        Duration::from_secs(11 * 60),
        fixture.supervise(async |_| {
            let first = fixture.until_open(0).await;
            kill_child(first);
            let second = fixture.until_open(first).await;
            tokio::time::pause();
            tokio::time::advance(Duration::from_secs(10 * 60)).await;
            tokio::time::resume();
            kill_child(second);
            let third = fixture.until_open(second).await;
            kill_child(third);
            fixture
                .until_message(AdmissionState::ChildRecoveryExhausted.message())
                .await;
        }),
    )
    .await
    .expect("an earlier recovery left a steady host without another one")
    .unwrap();
}

#[tokio::test]
async fn slow_replacement_child_is_retried_without_help() {
    let fixture = first_start_fixture(
        "",
        &format!("[ $count -ne 2 ] || export {STARTUP_CHILD_MODE}=silent"),
    );
    timeout(
        Duration::from_secs(60),
        fixture.supervise(async |installs| {
            let first = fixture.until_open(0).await;
            let target = fixture.select_next_build();
            assert_eq!(
                request_install(installs, &target).await,
                InstallResult::ChildUnavailable
            );
            fixture.until_message("admission-start-retrying").await;
            // One hook report that loses its child leaves this set until the next one.
            fixture.intake_fault.store(true, Ordering::Release);
            fixture.until_open(first).await;
            let status = fixture
                .status
                .lock()
                .unwrap()
                .snapshot(&fixture.intake_fault);
            assert_eq!(status.running_fingerprint, Some(target));
            assert!(!status.recovery_pending);
        }),
    )
    .await
    .expect("one slow replacement left delivery stopped")
    .unwrap();
}

#[tokio::test]
async fn status_says_that_the_start_is_being_retried() {
    let fixture = first_start_fixture("kill -9 $$", "");
    let state = || {
        let status = fixture
            .status
            .lock()
            .unwrap()
            .snapshot(&fixture.intake_fault);
        status.admission.unwrap().state.message()
    };
    assert_eq!(state(), "admission-awaiting-child");
    timeout(
        crate::HANG_GUARD,
        fixture.supervise(async |_| {
            while fixture.launches("probe") < 2 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert_eq!(state(), "admission-start-retrying");
        }),
    )
    .await
    .expect("the host did not try again")
    .unwrap();
    for (language, expected) in [
        (azami_cli::Language::English, "trying again by itself"),
        (azami_cli::Language::Japanese, "自動で試し直している"),
    ] {
        let message = azami_cli::service_message(language, "admission-start-retrying");
        assert!(message.contains(expected), "{message}");
    }
}

#[tokio::test]
async fn recovery_wait_answers_an_installer_and_stops_when_asked() {
    let fixture = first_start_fixture("[ $count -eq 1 ] || exec /bin/sleep 60", "");
    let mut asked = None;
    timeout(
        Duration::from_secs(60),
        fixture.supervise(async |installs| {
            kill_child(fixture.until_open(0).await);
            fixture.until_message("admission-start-retrying").await;
            asked = Some(Instant::now());
            assert_eq!(
                request_install(installs, "another build").await,
                InstallResult::ChildUnavailable
            );
        }),
    )
    .await
    .expect("the installer or the stop request waited for the recovery")
    .unwrap();
    assert!(asked.unwrap().elapsed() < START_BUDGET);
}

/// The retired child's replacement fails for a reason that waiting cannot fix.
async fn verify_refused_replacement(probe: &str, child: &str, installs_again: bool) {
    let fixture = first_start_fixture(probe, child);
    timeout(
        Duration::from_secs(60),
        fixture.supervise(async |installs| {
            fixture.until_open(0).await;
            let target = fixture.select_next_build();
            assert_eq!(
                request_install(installs, &target).await,
                InstallResult::ChildUnavailable
            );
            if installs_again {
                fixture.until_message("admission-start-retrying").await;
                assert_eq!(
                    request_install(installs, &target).await,
                    InstallResult::ChildUnavailable
                );
            }
            timeout(
                Duration::from_secs(15),
                fixture.until_message(AdmissionState::ChildRecoveryFailed.message()),
            )
            .await
            .unwrap_or_else(|_| {
                let status = fixture.status.lock().unwrap();
                panic!("status still says {:?}", status.admission.snapshot().state)
            });
        }),
    )
    .await
    .unwrap()
    .unwrap();
}

#[tokio::test]
async fn failed_install_during_a_retry_reports_that_delivery_stopped() {
    verify_refused_replacement(
        "[ $count -le 2 ] || exit 1",
        &format!("[ $count -ne 2 ] || export {STARTUP_CHILD_MODE}=silent"),
        true,
    )
    .await;
}

#[tokio::test]
async fn failed_replacement_after_a_late_retirement_reports_that_delivery_stopped() {
    verify_refused_replacement(
        "[ $count -le 2 ] || exit 1",
        &format!("export {STARTUP_CHILD_MODE}=retires-late"),
        false,
    )
    .await;
}

#[tokio::test]
async fn killed_recovery_child_is_retried_without_help() {
    verify_slow_recovery("", "[ $count -ne 2 ] || kill -9 $$").await;
}

/// A replacement that fails at first must still start without help.
async fn verify_replacement_recovers(child: &str) {
    let fixture = first_start_fixture("", child);
    timeout(
        Duration::from_secs(60),
        fixture.supervise(async |installs| {
            let first = fixture.until_open(0).await;
            let target = fixture.select_next_build();
            assert_eq!(
                request_install(installs, &target).await,
                InstallResult::ChildUnavailable
            );
            timeout(Duration::from_secs(15), fixture.until_open(first))
                .await
                .expect("the replacement never started");
            let status = fixture
                .status
                .lock()
                .unwrap()
                .snapshot(&fixture.intake_fault);
            assert_eq!(status.running_fingerprint, Some(target));
            assert!(!status.recovery_pending);
        }),
    )
    .await
    .unwrap()
    .unwrap();
}

#[tokio::test]
async fn replacement_starts_after_the_retired_child_exits_late() {
    verify_replacement_recovers(&format!(
        "[ $count -ne 1 ] || export {STARTUP_CHILD_MODE}=exits-late"
    ))
    .await;
}

#[tokio::test]
async fn child_that_exits_before_the_host_accepts_it_is_still_greeted() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("child.sock");
    let socket = Socket::bind(path.clone()).unwrap();
    let test = std::env::current_exe().unwrap();
    let exit = Command::new(&test)
        .args(["--exact", "managed_worker::tests::startup_fixture_child"])
        .env(CHILD_SOCKET, &path)
        .env(CHILD_TOKEN, "token")
        .env(STARTUP_CHILD_IMAGE, &test)
        .env(STARTUP_CHILD_MODE, "exits-before-ready")
        .stdout(Stdio::null())
        .status()
        .await
        .unwrap();
    assert!(exit.success());
    let mut stream = socket
        .accept()
        .await
        .expect("the greeting was dropped because its sender had exited");
    let hello: Hello = recv(&mut stream).await.unwrap();
    assert_eq!(hello.token, "token");
}

#[tokio::test]
async fn replacement_child_that_exits_before_ready_is_recovered() {
    verify_replacement_recovers(&format!(
        "[ $count -ne 2 ] || export {STARTUP_CHILD_MODE}=exits-before-ready"
    ))
    .await;
}

#[tokio::test]
async fn replacement_children_that_keep_exiting_stop_delivery() {
    let fixture = first_start_fixture(
        "",
        &format!("[ $count -eq 1 ] || export {STARTUP_CHILD_MODE}=exits-before-ready"),
    );
    timeout(
        crate::HANG_GUARD,
        fixture.supervise(async |installs| {
            fixture.until_open(0).await;
            let target = fixture.select_next_build();
            assert_eq!(
                request_install(installs, &target).await,
                InstallResult::ChildUnavailable
            );
            fixture
                .until_message(AdmissionState::ChildRecoveryExhausted.message())
                .await;
        }),
    )
    .await
    .expect("nothing says that delivery stopped")
    .unwrap();
    assert_eq!(fixture.launches("child"), 3);
}

#[tokio::test]
async fn retired_child_that_fails_to_exit_cleanly_reports_that_delivery_stopped() {
    verify_refused_replacement(
        "",
        &format!("export {STARTUP_CHILD_MODE}=fails-after-retiring"),
        false,
    )
    .await;
}

#[tokio::test]
async fn install_during_a_retry_starts_the_newer_executable() {
    let fixture = first_start_fixture(
        "",
        &format!("[ $count -ne 2 ] || export {STARTUP_CHILD_MODE}=silent"),
    );
    timeout(
        Duration::from_secs(60),
        fixture.supervise(async |installs| {
            fixture.until_open(0).await;
            let skipped = fixture.select_next_build();
            assert_eq!(
                request_install(installs, &skipped).await,
                InstallResult::ChildUnavailable
            );
            fixture.until_message("admission-start-retrying").await;
            let target = fixture.select_next_build();
            assert_eq!(
                request_install(installs, &target).await,
                InstallResult::Activated
            );
            let status = fixture
                .status
                .lock()
                .unwrap()
                .snapshot(&fixture.intake_fault);
            assert_eq!(status.running_fingerprint, Some(target));
        }),
    )
    .await
    .unwrap()
    .unwrap();
}

#[tokio::test]
async fn replacing_a_steady_child_makes_recovery_available_again() {
    let fixture = first_start_fixture("", "");
    timeout(
        // The clock moves ten minutes ahead below.
        Duration::from_secs(11 * 60),
        fixture.supervise(async |installs| {
            let first = fixture.until_open(0).await;
            kill_child(first);
            let second = fixture.until_open(first).await;
            tokio::time::pause();
            tokio::time::advance(STEADY_CHILD).await;
            tokio::time::resume();
            let target = fixture.select_next_build();
            assert_eq!(
                request_install(installs, &target).await,
                InstallResult::Activated
            );
            let third = fixture.until_open(second).await;
            kill_child(third);
            timeout(Duration::from_secs(15), fixture.until_open(third))
                .await
                .expect("the replaced child's steady run was forgotten");
        }),
    )
    .await
    .unwrap()
    .unwrap();
}

#[tokio::test]
async fn stop_during_a_replacement_is_not_a_failed_replacement() {
    let fixture = Fixture::new();
    let (child, _peer) = fixture.child();
    let recovery = Recovery {
        transition: "transition".into(),
        target: "next-build".into(),
        old: child.identity.clone().unwrap(),
    };
    let mut pending = None;
    fixture.activation().follow_up_replacement(
        None,
        Some(&recovery),
        &Err(Error::Stopping),
        &mut pending,
    );
    assert!(pending.is_none());
    assert_eq!(
        fixture.status.lock().unwrap().admission.snapshot().state,
        AdmissionState::AwaitingChild,
        "the log asks for a restart after an ordinary stop"
    );
}
