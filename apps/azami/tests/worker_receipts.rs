use std::{
    net::TcpListener,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use azami_application::{InitialSeating, RunCommand, RunLifecycle, RunPrincipal, SeatingCommand};
use azami_client::{Client, ClientError, ConnectedWorker, Credential, WorkerHandshake};
use azami_config::{CredentialScope, CredentialStore, CredentialTarget, OsKeyring};
use azami_core::Hooks;
use azami_formation::{
    Assignment, AssignmentId, DeliveryId, FormationDefinition, MemberId, RoleId, RunEvent, RunId,
    RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange,
};
use azami_message::{
    HandoffAdapter, HandoffEvidence, HandoffKey, HandoffOutcome, HandoffRequest, MessageFuture,
};
use azami_server::Config;
use azami_storage::{LedgerActor, NewLedgerEvent, Storage};
use azami_worker::DeliveryDisposition;
use tokio::{sync::oneshot, task::JoinHandle};

const DELIVERY: &str = "receipt-recovery-delivery";
const RECEIPT_COMMAND: &str = "receipt-recovery-command";
const SESSION: &str = "receipt-recovery-session";
const RPC_DEADLINE_MS: u64 = 10_000;

#[derive(Clone, Copy)]
enum Recovery {
    Disconnect,
    ServerRestart,
    WorkerRestart,
    CompatibleReplacement,
}

#[tokio::test]
async fn receipt_replay_survives_disconnect() {
    verify_receipt_recovery(Recovery::Disconnect).await;
}

#[tokio::test]
async fn receipt_replay_survives_server_restart() {
    verify_receipt_recovery(Recovery::ServerRestart).await;
}

#[tokio::test]
async fn receipt_replay_survives_worker_restart() {
    verify_receipt_recovery(Recovery::WorkerRestart).await;
}

#[tokio::test]
async fn receipt_replay_survives_compatible_replacement() {
    verify_receipt_recovery(Recovery::CompatibleReplacement).await;
}

#[cfg(unix)]
#[tokio::test]
async fn native_hook_receipt_matches_the_canonical_id_and_preserves_the_ledger_binding() {
    use azami_client::{
        BindDeliverySessionRequest, DeliveryHookEvidence, DeliveryReceipt, ReceiptSource,
        ReceiptStage, RecordDeliveryReceiptRequest,
    };
    use azami_plugin::{
        HostFuture, HostUnavailable, ObservationSubscription, SessionId, Submission,
        SubmissionOutcome, TargetId, WorkerHost, worker::NativeSessionIdentity,
    };

    const NATIVE_SESSION: &str = "native-runtime-session";
    struct Provider;

    impl WorkerHost for Provider {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            Box::pin(std::future::ready(Err(HostUnavailable)))
        }
        fn native_sessions(
            &self,
        ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
            Box::pin(std::future::ready(Ok(vec![NativeSessionIdentity {
                target: TargetId("pane".into()),
                binding: SessionId(SESSION.into()),
                agent_label: "codex".into(),
                id: NATIVE_SESSION.into(),
            }])))
        }
        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            panic!("receipts never submit input")
        }
    }

    let root = tempfile::tempdir().unwrap();
    let api = TcpListener::bind("127.0.0.1:0").unwrap();
    let listen = api.local_addr().unwrap();
    let origin = format!("http://{listen}");
    let database_url = format!(
        "sqlite://{}?mode=rwc",
        root.path().join("ledger.db").display()
    );
    let config = server_config(root.path().join("server.toml"), &database_url, listen);
    drop(api);
    let server = start_server(&config, listen).await;
    let operator = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Client("test-operator".into()),
    )
    .unwrap();
    let pairing = operator.grant_worker_pairing().await.unwrap();
    let enrollment = Client::enroll_worker(&origin, RPC_DEADLINE_MS, pairing.pairing_input)
        .await
        .unwrap();
    let run = RunId("native-hook-run".into());
    seed_delivery(&database_url, &run, &enrollment.node_id).await;
    let client = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Worker(enrollment.credential),
    )
    .unwrap();
    let worker = client.connect_worker(handshake()).await.unwrap();
    let subscription = worker.subscribe_deliveries().await.unwrap();
    worker
        .bind_delivery_session(BindDeliverySessionRequest {
            command_id: "test-bind".into(),
            delivery_id: DELIVERY.into(),
            session_id: SESSION.into(),
            native_session_id: Some(NATIVE_SESSION.into()),
            token_digest: vec![3; 32],
            ..Default::default()
        })
        .await
        .unwrap();

    let receipt = |id: &str, byte: u8| RecordDeliveryReceiptRequest {
        command_id: "hook-command".into(),
        receipt: DeliveryReceipt {
            delivery_id: DELIVERY.into(),
            stage: ReceiptStage::TurnStarted.into(),
            source: ReceiptSource::AgentHook.into(),
            ..Default::default()
        }
        .into(),
        hook_evidence: DeliveryHookEvidence {
            session_id: id.into(),
            token_digest: vec![byte; 32],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let normalize = |request| azami_worker::native_input::validate_hook_receipt(&Provider, request);
    assert!(normalize(receipt(SESSION, 3)).await.is_none());
    assert!(
        worker
            .record_delivery_receipt(receipt(SESSION, 3))
            .await
            .is_err()
    );
    assert!(normalize(receipt("replacement", 3)).await.is_none());
    let wrong_token = normalize(receipt(NATIVE_SESSION, 4)).await.unwrap();
    assert!(worker.record_delivery_receipt(wrong_token).await.is_err());
    let request = normalize(receipt(NATIVE_SESSION, 3)).await.unwrap();
    let event = worker
        .record_delivery_receipt(request.clone())
        .await
        .unwrap();
    assert_eq!(
        worker.record_delivery_receipt(request).await.unwrap(),
        event
    );
    assert_eq!(receipt_events(&database_url, &run).await, [event]);
    drop(subscription);
    stop_server(server).await;
}

async fn verify_receipt_recovery(recovery: Recovery) {
    let root = tempfile::tempdir().unwrap();
    let api = TcpListener::bind("127.0.0.1:0").unwrap();
    let listen = api.local_addr().unwrap();
    let origin = format!("http://{listen}");
    let database_url = format!(
        "sqlite://{}?mode=rwc",
        root.path().join("ledger.db").display()
    );
    let original = server_config(root.path().join("original.toml"), &database_url, listen);
    drop(api);
    let mut server = start_server(&original, listen).await;
    let operator = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Client("test-operator".into()),
    )
    .unwrap();
    let pairing = operator.grant_worker_pairing().await.unwrap();
    let enrollment = Client::enroll_worker(&origin, RPC_DEADLINE_MS, pairing.pairing_input)
        .await
        .unwrap();
    let node = enrollment.node_id;
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    let credential_directory = root.path().join("credentials");
    CredentialStore::new(Some(credential_directory.clone()), OsKeyring)
        .save_enrollment(&target, Ok(enrollment.credential))
        .unwrap();
    let mut client = load_worker(&target, &credential_directory);

    let run = RunId("receipt-recovery-run".into());
    seed_delivery(&database_url, &run, &node).await;

    let worker = client.connect_worker(handshake()).await.unwrap();
    let generation = worker.generation().to_owned();
    assert_eq!(worker.node_id(), node);
    let subscription = worker.subscribe_deliveries().await.unwrap();

    // The harness observes the committed reply, then loses it at the
    // caller boundary. Recovery receives neither the reply nor its Event ID.
    let (forward_reply, worker_reply) = oneshot::channel();
    let reply = reconcile(&worker).await;
    assert_eq!(
        receipt_events(&database_url, &run).await,
        std::slice::from_ref(&reply)
    );
    drop(worker_reply);
    let committed = forward_reply
        .send(reply)
        .expect_err("the caller should never receive the committed reply");

    drop(subscription);
    match recovery {
        Recovery::Disconnect | Recovery::WorkerRestart => {
            wait_for_disconnect(&worker).await;
        }
        Recovery::ServerRestart | Recovery::CompatibleReplacement => {
            let config = match recovery {
                Recovery::CompatibleReplacement => {
                    server_config(root.path().join("replacement.toml"), &database_url, listen)
                }
                _ => original,
            };
            stop_server(server).await;
            server = start_server(&config, listen).await;
        }
    }
    drop(worker);
    if matches!(recovery, Recovery::WorkerRestart) {
        drop(client);
        client = load_worker(&target, &credential_directory);
    }

    let worker = client.connect_worker(handshake()).await.unwrap();
    assert_eq!(worker.node_id(), node);
    assert_ne!(worker.generation(), generation);
    let subscription = worker.subscribe_deliveries().await.unwrap();
    let replayed = reconcile(&worker).await;
    assert_eq!(replayed, committed);
    assert_eq!(receipt_events(&database_url, &run).await, [committed]);
    drop(subscription);
    stop_server(server).await;
}

fn server_config(path: PathBuf, database_url: &str, listen: std::net::SocketAddr) -> PathBuf {
    let health = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = health.local_addr().unwrap().port();
    // SHA-256 of the test operator credential.
    std::fs::write(
        &path,
        format!(
            "listen = '{listen}'\nhealth_port = {port}\ndatabase_url = '{database_url}'\nclient_token_sha256 = '1a3bde4175d7cfb457a7710efe93909a67389f0b4b64e25ce75d182308f2f738'\n" // gitleaks:allow
        ),
    )
    .unwrap();
    path
}

async fn start_server(
    path: &Path,
    listen: std::net::SocketAddr,
) -> JoinHandle<std::io::Result<()>> {
    let config = Config::load(Some(path), Some(listen.to_string()), None).unwrap();
    let (started, mut ready) = tokio::sync::mpsc::unbounded_channel();
    let mut hooks = Hooks::default();
    hooks.server_started.add(
        0,
        Box::new(move |event| {
            let _ = started.send(event.listen.clone());
        }),
    );
    let mut server = tokio::spawn(async move { azami_server::serve(config, &hooks).await });
    tokio::select! {
        biased;
        result = &mut server => panic!("server exited before readiness: {result:?}"),
        address = ready.recv() => assert_eq!(address, Some(listen.to_string())),
    }
    server
}

async fn stop_server(server: JoinHandle<std::io::Result<()>>) {
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

fn load_worker(target: &CredentialTarget, directory: &Path) -> Client {
    let credential = CredentialStore::new(Some(directory.to_owned()), OsKeyring)
        .resolve(target, None, None, false)
        .unwrap()
        .unwrap();
    Client::new(
        target.origin().as_str(),
        RPC_DEADLINE_MS,
        Credential::Worker(credential.secret),
    )
    .unwrap()
}

fn handshake() -> WorkerHandshake {
    WorkerHandshake {
        heartbeat_interval_ms: 200,
        ..Default::default()
    }
}

async fn wait_for_disconnect(worker: &ConnectedWorker) {
    tokio::time::timeout(Duration::from_millis(RPC_DEADLINE_MS), async {
        loop {
            match worker.heartbeat().await {
                Ok(()) => tokio::task::yield_now().await,
                Err(ClientError::Unavailable) => return,
                Err(error) => panic!("unexpected disconnect outcome: {error}"),
            }
        }
    })
    .await
    .expect("closing the subscription should retire its generation");
}

struct CompletedHandoff;

impl HandoffAdapter for CompletedHandoff {
    fn submit<'a>(&'a self, _request: HandoffRequest<'a>) -> MessageFuture<'a, HandoffOutcome> {
        panic!("reconciling a completed handoff must send no agent input")
    }

    fn lookup_evidence<'a>(
        &'a self,
        key: HandoffKey<'a>,
        _deadline: Instant,
    ) -> MessageFuture<'a, HandoffOutcome> {
        assert_eq!(key.correlation_key, DELIVERY);
        assert_eq!(key.destination, SESSION);
        Box::pin(async {
            HandoffOutcome::Confirmed(HandoffEvidence {
                source: "fixture".into(),
                reference: Some(DELIVERY.into()),
                observed_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1)),
            })
        })
    }
}

async fn reconcile(worker: &ConnectedWorker) -> String {
    DeliveryDisposition::reconcile_receipt(
        &CompletedHandoff,
        worker,
        RECEIPT_COMMAND,
        HandoffKey {
            correlation_key: DELIVERY,
            destination: SESSION,
        },
        Instant::now() + Duration::from_millis(RPC_DEADLINE_MS),
    )
    .await
    .expect("reconciliation should persist the receipt")
    .expect("the adapter supplied evidence for the delivery")
}

async fn receipt_events(database_url: &str, run: &RunId) -> Vec<String> {
    let storage = Storage::connect(database_url).await.unwrap();
    storage
        .read_run_events(run)
        .await
        .unwrap()
        .into_iter()
        .filter_map(|record| match record.entry.event.transition {
            RunTransition::RecordDeliveryReceipt { delivery, .. } if delivery.0 == DELIVERY => {
                Some(record.entry.event_id)
            }
            _ => None,
        })
        .collect()
}

async fn seed_delivery(database_url: &str, run: &RunId, node: &str) {
    let storage = Arc::new(Storage::connect(database_url).await.unwrap());
    let _reader = storage.register_ledger_reader().await.unwrap().unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let member = MemberId("member".into());
    let role = RoleId("coordinator".into());
    let binding = SeatBinding {
        node_id: node.into(),
        pane_id: "pane".into(),
        session_id: SESSION.into(),
    };
    lifecycle
        .start_with_seating(
            &SeatingCommand {
                run,
                command_id: "start",
                occurred_at: 1,
                actor: &SeatingActor::Operator {
                    operator_id: "operator".into(),
                },
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n",
                    )
                    .unwrap(),
                    definition_digest: "fixture-digest".into(),
                    azami_version: env!("CARGO_PKG_VERSION").into(),
                    policy_version: "1".into(),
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
    let assignment = AssignmentId("assignment".into());
    lifecycle
        .assign(
            &RunCommand {
                run,
                command_id: "assign",
                occurred_at: 2,
            },
            &RunPrincipal::Member {
                run: run.clone(),
                member: member.clone(),
                role,
                binding: binding.clone(),
            },
            Assignment {
                id: assignment.clone(),
                member,
                summary: "Check the example".into(),
                touching: vec![],
                acceptance: vec!["The example runs".into()],
            },
        )
        .await
        .unwrap();
    storage
        .append_run_command(&[NewLedgerEvent {
            event_id: DELIVERY.into(),
            occurred_at: 3,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(node.into()),
            command_id: Some("register-delivery".into()),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::RegisterDelivery {
                    delivery: DeliveryId(DELIVERY.into()),
                    assignment,
                    destination: binding,
                },
            },
        }])
        .await
        .unwrap();
}
