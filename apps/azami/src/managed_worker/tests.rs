use super::*;
use azami_message::DeliveryFrame;
use azami_plugin::{
    HostFuture, HostUnavailable, ObservationSubscription, SessionId, Submission, SubmissionOutcome,
    TargetId, worker::NativeSessionIdentity,
};
use azami_worker::hook_receipts::try_forward_until;
use std::os::unix::process::CommandExt as _;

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
    let prompt = std::env::var("AZAMI_TEST_RECEIPT_PROMPT").unwrap();
    try_forward_until(
        Path::new(&path),
        &session,
        &prompt,
        Instant::now() + Duration::from_secs(1),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn session_start_hint_goes_to_the_current_delivery_child() {
    let fixture = Fixture::new();
    let (_installs, mut requests) = mpsc::channel(1);
    let (mut initial, mut peer) = fixture.child();
    initial.protocol_version = SESSION_START_CHILD_VERSION;
    timeout(
        Duration::from_secs(2),
        initial.link.writer.as_ref().unwrap().writable(),
    )
    .await
    .unwrap()
    .unwrap();
    let mut child = Some(initial);
    let (sender, mut hints) = mpsc::channel(2);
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
    let activation = fixture.activation();
    tokio::select! {
        result = serve_host(&mut requests, &mut seat, &mut hints, &mut child, &activation) => {
            panic!("host exited before forwarding its observation hint: {result:?}");
        }
        message = timeout(Duration::from_secs(2), recv::<ToChild>(&mut peer)) => {
            assert!(matches!(message.unwrap().unwrap(), ToChild::SessionStart { target, session }
                if target == "pane" && session == "session"));
        }
    }
}

#[tokio::test]
async fn ordinary_session_start_requires_a_child_that_supports_it() {
    for version in [
        SESSION_START_CHILD_VERSION,
        LOCAL_SESSION_START_CHILD_VERSION,
    ] {
        let fixture = Fixture::new();
        let (_installs, mut requests) = mpsc::channel(1);
        let (mut initial, mut peer) = fixture.child();
        initial.protocol_version = version;
        initial
            .link
            .writer
            .as_ref()
            .unwrap()
            .writable()
            .await
            .unwrap();
        let mut child = Some(initial);
        let (sender, mut hints) = mpsc::channel(2);
        let (_seat, mut seat) = mpsc::channel(1);
        sender
            .try_send(SessionStartHint {
                generation: "old-generation".into(),
                frame: ToChild::LocalSessionStart(
                    serde_json::from_value(serde_json::json!({
                        "pid": 12, "start": 34, "session": "session"
                    }))
                    .unwrap(),
                ),
            })
            .ok()
            .unwrap();
        sender
            .try_send(SessionStartHint {
                generation: "old-generation".into(),
                frame: ToChild::SessionStart {
                    target: "pane".into(),
                    session: "session".into(),
                },
            })
            .ok()
            .unwrap();
        let activation = fixture.activation();
        tokio::select! {
            result = serve_host(&mut requests, &mut seat, &mut hints, &mut child, &activation) => {
                panic!("host exited before forwarding its observation hint: {result:?}");
            }
            message = timeout(Duration::from_secs(2), recv::<ToChild>(&mut peer)) => {
                let message = message.unwrap().unwrap();
                if version == LOCAL_SESSION_START_CHILD_VERSION {
                    assert!(matches!(message, ToChild::LocalSessionStart(_)));
                } else {
                    assert!(matches!(message, ToChild::SessionStart { target, .. } if target == "pane"));
                }
            }
        }
    }
}

#[tokio::test]
async fn a_busy_control_link_drops_the_hint_and_keeps_seat_operations() {
    let fixture = Fixture::new();
    let (_installs, mut requests) = mpsc::channel(1);
    let (mut initial, mut peer) = fixture.child();
    initial.protocol_version = SESSION_START_CHILD_VERSION;
    let (send_hint, mut hints) = mpsc::channel(1);
    let (send_seat, mut seat) = mpsc::channel(1);
    let activation = fixture.activation();

    timeout(Duration::from_secs(3), async {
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
                "team": null, "lookup": true, "pane": "target-pane",
                "binding": "target-binding", "native_session": "test-session",
                "claude": [1, 1], "herdr": [1, 1, 1], "sources": [],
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
        let (host, ()) = tokio::join!(
            serve_host(
                &mut requests,
                &mut seat,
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
    let (mut initial, mut peer) = fixture.child();
    initial.protocol_version = SESSION_START_CHILD_VERSION;
    let fingerprint = initial.fingerprint.clone();

    timeout(Duration::from_secs(3), async {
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
        let host = serve_host(
            &mut requests,
            &mut seat,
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
    timeout(Duration::from_secs(3), async {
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
    let supervise = serve_host(
        &mut requests,
        &mut uses,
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
    timeout(Duration::from_secs(2), async {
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
    assert!(
        timeout(Duration::from_millis(20), peer.read_u32())
            .await
            .is_err()
    );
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
            generation: "old-generation".into(),
        };
        self.receipts.attach(identity.clone()).unwrap();
        let reconnects = Arc::default();
        let admission = AdmissionStatus::new();
        (
            DeliveryChild {
                adapter: None,
                reconnects: Arc::clone(&reconnects),
                process,
                protocol_version: CHILD_VERSION,
                _image: tempfile::tempdir_in(&self.plan.state).unwrap(),
                link: host_child_link(local, admission.clone(), reconnects),
                instance: identity.instance.clone(),
                identity: Some(identity),
                opened: true,
                admission,
                fingerprint: "previous-build".into(),
                committing: None,
            },
            peer,
        )
    }

    async fn save_receipt(&self) {
        self.save_receipt_for("test-delivery", "test-session").await;
    }

    async fn save_receipt_for(&self, delivery: &str, session: &str) {
        let path = self.plan.state.join("hooks/receipt.sock");
        let listener = Listener::bind(&path).unwrap();
        let budget = Duration::from_secs(1);
        let token = if session == "retired-session" {
            "b"
        } else {
            "a"
        };
        let prompt = DeliveryFrame::new(delivery, &token.repeat(64))
            .unwrap()
            .append_to("fixture input");
        // The fixture observes Codex. Give the socket peer that identity instead of
        // borrowing the test runner's agent ancestry.
        let mut sender = std::process::Command::new(std::env::current_exe().unwrap());
        sender
            .arg0("codex")
            .args(["--exact", "managed_worker::tests::send_fixture_receipt"])
            .env_clear()
            .env(RECEIPT_SENDER_PATH, &path)
            .env("AZAMI_TEST_RECEIPT_SESSION", session)
            .env("AZAMI_TEST_RECEIPT_PROMPT", prompt);
        let receive = self.receipts.receive(&listener, Some(&Provider), budget);
        let mut sender = Command::from(sender);
        let output = sender.kill_on_drop(true).output();
        tokio::pin!(output);
        timeout(budget, async {
            // Intake can discard a report and keep listening. This fixture has
            // only one sender, so its exit before intake is a terminal failure.
            tokio::select! {
                biased;
                saved = receive => saved.unwrap(),
                exited = &mut output => panic!("Receipt sender exited before intake: {:?}", exited.unwrap()),
            }
            let output = output.await.unwrap();
            assert!(output.status.success(), "{output:?}");
        })
        .await
        .expect("Receipt intake and sender did not finish within the fixture budget");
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
                let open: ToChild = timeout(Duration::from_secs(2), recv(&mut peer))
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

#[test]
fn new_child_defaults_to_v1_for_old_hosts() {
    assert_eq!(child_version(None).unwrap(), LEGACY_CHILD_VERSION);
    assert_eq!(
        child_version(Some("2".as_ref())).unwrap(),
        LATE_RECEIPT_CHILD_VERSION
    );
    assert_eq!(
        child_version(Some("3".as_ref())).unwrap(),
        CONTINUATION_CHILD_VERSION
    );
    assert_eq!(child_version(Some("5".as_ref())).unwrap(), CHILD_VERSION);
    assert_eq!(
        child_version(Some("6".as_ref())).unwrap(),
        OWNED_RECEIPT_CHILD_VERSION
    );
    assert_eq!(
        child_version(Some("7".as_ref())).unwrap(),
        ADAPTER_STATUS_CHILD_VERSION
    );
    assert!(matches!(
        child_version(Some("4".as_ref())),
        Err(Error::ChildProtocolMismatch)
    ));
}

#[tokio::test]
async fn host_negotiates_supported_protocols_and_falls_back_from_v4() {
    #[cfg(target_os = "linux")]
    if run_pin_test_in_own_process().await {
        return;
    }

    let fixture = Fixture::new();
    let candidate = &fixture.plan.executable;
    std::fs::set_permissions(candidate, std::fs::Permissions::from_mode(0o700)).unwrap();
    for (accepts, expected) in [
        ("3", 3),
        ("4|3", 3),
        ("5|3", 5),
        ("6|5|3", 6),
        ("7|6|5|3", 7),
        ("8|7|6|5|3", 8),
    ] {
        std::fs::write(
            candidate,
            format!(
                "#!/bin/sh\ncase \"${{{CHILD_PROTOCOL}}}\" in\n  {accepts}) printf 'azami-managed-worker:%s\\n' \"${{{CHILD_PROTOCOL}}}\" ;;\n  *) exit 1 ;;\nesac\n"
            ),
        )
        .unwrap();
        let target = fingerprint(candidate).unwrap();
        let image = pin_image(&fixture.plan, &target).await.unwrap();
        assert_eq!(image.protocol_version, expected);
    }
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
            forward_one(&mut child, &activation, false),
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
            forward_one(&mut child, &activation, false),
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
            forward_one(&mut child, &activation, false),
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
async fn full_late_queue_allows_ordinary_receipts_and_v2_activation() {
    #[cfg(target_os = "linux")]
    if run_pin_test_in_own_process().await {
        return;
    }

    const LATE_LIMIT: usize = 64;
    let fixture = Fixture::new();
    let (mut current, mut peer) = fixture.child();
    let identity = current.identity.clone().unwrap();
    for index in 0..LATE_LIMIT {
        fixture
            .save_receipt_for(&format!("late-{index}"), "retired-session")
            .await;
    }
    let candidate = &fixture.plan.executable;
    std::fs::set_permissions(candidate, std::fs::Permissions::from_mode(0o700)).unwrap();
    crate::executable_fixture::write_executable(
        candidate,
        "#!/bin/sh\nprintf 'azami-managed-worker:1\\n'\n",
        0o700,
    );
    let target = fingerprint(candidate).unwrap();
    let image = pin_image(&fixture.plan, &target).await.unwrap();
    assert_eq!(image.protocol_version, LEGACY_CHILD_VERSION);
    current.protocol_version = image.protocol_version;
    // The current session reports the same delivery with different evidence.
    // Receipt intake must save and acknowledge it while the late copy is parked.
    fixture.save_receipt_for("late-0", "test-session").await;

    let activation = fixture.activation();
    let (sent, ()) = tokio::join!(forward_one(&mut current, &activation, false), async {
        let frame: serde_json::Value = recv(&mut peer).await.unwrap();
        assert_eq!(frame["receipt"]["command_id"], "hook-turn-started:late-0");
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
                command: "hook-turn-started:late-0".into(),
                settlement: ReceiptSettlement::Accepted,
            },
        )
        .await
        .unwrap();
    });
    assert!(sent.unwrap());
    assert!(!forward_one(&mut current, &activation, false).await.unwrap());
    assert!(
        timeout(Duration::from_millis(25), recv::<ToChild>(&mut peer))
            .await
            .is_err()
    );
    crate::executable_fixture::write_executable(
        candidate,
        format!("#!/bin/sh\nprintf 'azami-managed-worker:{CHILD_VERSION}\\n'\n"),
        0o700,
    );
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
    for index in 0..LATE_LIMIT {
        let (sent, ()) = tokio::join!(forward_one(&mut replacement, &activation, false), async {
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
    assert!(
        !forward_one(&mut replacement, &activation, false)
            .await
            .unwrap()
    );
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
    assert!(!forward_one(current, &activation, false).await.unwrap());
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
    assert!(
        timeout(Duration::from_millis(20), recv::<ToChild>(&mut peer))
            .await
            .is_err()
    );
}
#[tokio::test]
async fn late_reconnect_write_reply_does_not_answer_the_same_command_lookup() {
    let fixture = Fixture::new();
    let (mut initial, mut peer) = fixture.child();
    initial.protocol_version = SESSION_START_CHILD_VERSION;
    let mut child = Some(initial);
    let (keep_installs_open, mut installs) = mpsc::channel(1);
    let (calls, mut incoming) = mpsc::channel(1);
    let activation = fixture.activation();
    let (hints_tx, mut hints) = mpsc::channel(1);
    let supervise = serve_host(
        &mut installs,
        &mut incoming,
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
                "team": null, "lookup": lookup, "pane": "test-pane",
                "binding": "test-binding", "native_session": "test-session",
                "claude": [1, 1], "herdr": [1, 1, 1], "sources": [],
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
