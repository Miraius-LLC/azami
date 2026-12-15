use super::*;
use azami_message::DeliveryFrame;
use azami_plugin::{
    HostFuture, HostUnavailable, ObservationSubscription, SessionId, Submission, SubmissionOutcome,
    TargetId, worker::NativeSessionIdentity,
};
use azami_worker::hook_receipts::try_forward_until;

const ORIGIN: &str = "http://127.0.0.1:1234";

struct Fixture {
    _directory: tempfile::TempDir,
    origin: String,
    plan: HostPlan,
    socket: Socket,
    receipts: ReceiptHost,
    intake_fault: AtomicBool,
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
        std::fs::write(
            &executable,
            format!("#!/bin/sh\nprintf 'azami-managed-worker:{VERSION}\\n'\n"),
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o500)).unwrap();
        let store = ReceiptStore::open(&root, origin).unwrap();
        Self {
            _directory: directory,
            origin: origin.to_owned(),
            socket: Socket::bind(root.join("child.sock")).unwrap(),
            receipts: ReceiptHost::new(store).unwrap(),
            intake_fault: AtomicBool::new(false),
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
        (
            DeliveryChild {
                process,
                _image: tempfile::tempdir_in(&self.plan.state).unwrap(),
                link: Link::new(local),
                instance: identity.instance.clone(),
                identity: Some(identity),
                opened: true,
                fingerprint: "previous-build".into(),
                committing: None,
            },
            peer,
        )
    }

    async fn save_receipt(&self) {
        let path = self.plan.state.join("hooks/receipt.sock");
        let listener = Listener::bind(&path).unwrap();
        let budget = Duration::from_secs(1);
        let prompt = DeliveryFrame::new("test-delivery", &"a".repeat(64))
            .unwrap()
            .append_to("fixture input");
        let (saved, acknowledged) = tokio::join!(
            self.receipts.receive(&listener, Some(&Provider), budget),
            try_forward_until(&path, "test-session", &prompt, Instant::now() + budget),
        );
        saved.unwrap();
        acknowledged.unwrap();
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

#[tokio::test]
async fn installer_disconnect_before_commit_leaves_the_old_child() {
    let fixture = Fixture::new();
    let activation = fixture.activation();
    let (child, mut peer) = fixture.child();
    fixture.save_receipt().await;
    let child_pid = child.process.id();
    let mut child = Some(child);
    let mut recovery = None;
    let (installer, client) = UnixStream::pair().unwrap();
    let request = Install {
        version: VERSION,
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
            RetirementOutcome::Unknown,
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
