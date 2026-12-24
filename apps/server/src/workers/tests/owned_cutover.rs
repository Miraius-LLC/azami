use super::*;
use azami_protocol::{
    WORKER_GENERATION_ONLY_CAPABILITY, WORKER_OWNED_CODEX_CAPABILITY,
    WORKER_OWNED_OBSERVATIONS_CAPABILITY,
    azami::v1::{HandshakeRequest, HandshakeResponse, ObservationSnapshot, WorkerHandshake},
};
use azami_storage::MigrationMode;

const OLD: &str = "old-worker";
const NEW: &str = "owned-worker";
const LIMITED: &str = "generation-worker";
const LEGACY: &str = r#"["herdr:codex","codex","native-id"]"#;

#[tokio::test]
async fn owned_cutover_waits_for_the_legacy_generation_to_be_fenced() {
    let directory = std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR")
        .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
        .unwrap();
    let storage = Arc::new(
        Storage::connect(&format!(
            "sqlite://{}?mode=rwc",
            directory.path().join("cutover.sqlite").display()
        ))
        .await
        .unwrap(),
    );
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    for token in [OLD, NEW, LIMITED] {
        azami_storage::test_fixtures::seed_enrolled_worker(
            &storage,
            token,
            &origin,
            &digest(token),
        )
        .await
        .unwrap();
    }
    let worker = Arc::new(WorkerTransport::new(
        storage,
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
        crate::config::TokenHashes::default(),
    ));
    let (_phase, phase) = tokio::sync::watch::channel(crate::ServerPhase::Ready);
    let router = crate::api_router(
        Arc::clone(&worker),
        crate::config::TokenHashes::default(),
        false,
        crate::ApiAdmission {
            reader,
            phase,
            active: Arc::new(tokio::sync::RwLock::new(())),
        },
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let handshake = async |token: &str, capabilities: &[&str]| {
        let payload = HandshakeRequest {
            peer: PeerCompatibility {
                version: 1,
                minimum_supported_version: 1,
                capabilities: std::iter::once(WORKER_CONNECTION_CAPABILITY)
                    .chain(capabilities.iter().copied())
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
        };
        http.post(format!("{origin}/azami.v1.HandshakeService/Handshake"))
            .bearer_auth(token)
            .header("Content-Type", "application/proto")
            .header("Connect-Protocol-Version", "1")
            .body(connectrpc::codec::encode_proto(&payload).unwrap())
            .send()
            .await
            .unwrap()
    };
    let generation = async |token, capabilities: &[&str]| {
        let bytes = handshake(token, capabilities)
            .await
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let reply: HandshakeResponse = connectrpc::codec::decode_proto(&bytes).unwrap();
        assert!(!reply.worker.generation.is_empty());
        reply.worker.generation.clone()
    };
    let observing = [
        WORKER_OBSERVATIONS_CAPABILITY,
        WORKER_DELIVERY_RECEIPTS_CAPABILITY,
    ];
    let qualified = [
        WORKER_OBSERVATIONS_CAPABILITY,
        WORKER_OWNED_OBSERVATIONS_CAPABILITY,
        WORKER_OWNED_CODEX_CAPABILITY,
    ];
    let old = generation(OLD, &observing).await;
    let stream = worker.connections.subscribe(OLD, &old).unwrap();
    let report = ReportObservationsRequest {
        connection_generation: old.clone(),
        sequence: 1,
        report: Some(report_observations_request::Report::Snapshot(Box::new(
            ObservationSnapshot {
                panes: vec![ObservedPane {
                    pane_id: "legacy".into(),
                    session: ObservedSession {
                        session_id: LEGACY.into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ))),
        ..Default::default()
    };
    worker
        .connections
        .report_observations(OLD, report.clone())
        .unwrap();
    let rows = worker.connections.picker_observations();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].binding_revision.is_some());
    assert_eq!(rows[0].pane.session.session_id, LEGACY);
    generation(NEW, &qualified).await;
    assert!(worker.connections.renew(OLD, &old).is_ok());
    assert!(!worker.connections.stock_codex_retired());

    worker.connections.test_stock_cutover(false);
    let blocked = handshake(NEW, &qualified).await;
    assert!(
        blocked
            .text()
            .await
            .unwrap()
            .contains("worker_owned_codex_activation_blocked")
    );
    assert!(worker.connections.renew(OLD, &old).is_ok());

    let limited = generation(LIMITED, &[WORKER_GENERATION_ONLY_CAPABILITY]).await;
    assert!(worker.connections.renew(LIMITED, &limited).is_ok());
    assert!(worker.connections.subscribe(LIMITED, &limited).is_err());
    assert!(
        worker
            .connections
            .require_receipt_connection(LIMITED, &limited, false)
            .is_err()
    );
    assert!(
        handshake(
            LIMITED,
            &[
                WORKER_GENERATION_ONLY_CAPABILITY,
                WORKER_OBSERVATIONS_CAPABILITY
            ]
        )
        .await
        .text()
        .await
        .unwrap()
        .contains("worker_generation_only_conflict")
    );

    let gate = worker.connections.authorization_gate(OLD);
    let guard = gate.lock().await;
    drop(stream);
    let offered = qualified
        .iter()
        .map(|capability| (*capability).to_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        worker
            .connections
            .negotiate_owned_codex(&offered)
            .unwrap_err()
            .message
            .as_deref(),
        Some("worker_owned_codex_activation_blocked")
    );
    drop(guard);
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let response = handshake(NEW, &qualified).await;
            if response.status().is_success() {
                break;
            }
            assert!(
                response
                    .text()
                    .await
                    .unwrap()
                    .contains("worker_owned_codex_activation_blocked")
            );
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(
        worker
            .connections
            .report_observations(OLD, report.clone())
            .is_err()
    );
    for capabilities in [&observing[..], &[]] {
        assert!(
            handshake(OLD, capabilities)
                .await
                .text()
                .await
                .unwrap()
                .contains("worker_owned_codex_upgrade_required")
        );
    }
    let reconnected = generation(NEW, &qualified).await;
    let mut current_stock = report;
    current_stock.connection_generation.clone_from(&reconnected);
    worker
        .connections
        .report_observations(NEW, current_stock)
        .unwrap();
    let rows = worker.connections.picker_observations();
    let new_row = rows.iter().find(|row| row.node_id == NEW).unwrap();
    assert!(new_row.binding_revision.is_none());
    assert!(new_row.pane.session.as_option().is_none());
    assert!(worker.connections.renew(NEW, &reconnected).is_ok());
    assert!(worker.connections.renew(LIMITED, &limited).is_ok());
    server.abort();
}

#[tokio::test]
async fn retired_stock_observation_invalidates_an_issued_member_credential() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    let lifetimes = ServerCredentialLifetimes::resolve(None).unwrap();
    let worker = WorkerTransport::new(
        storage,
        Duration::from_secs(60),
        lifetimes,
        crate::config::TokenHashes::default(),
    );
    worker.connections.test_stock_cutover(true);
    let binding = MemberBinding {
        node_id: OLD.into(),
        run_id: "run:existing".into(),
        member_id: "member".into(),
        pane_id: "pane".into(),
        session_id: "native-id".into(),
        placement_event: "original-seat".into(),
    };
    worker.connections.connect(
        OLD,
        "worker-generation",
        WorkerResources::default(),
        vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
    );
    let observe = |sequence, runtime: Option<&str>| {
        worker
            .connections
            .report_observations(
                OLD,
                ReportObservationsRequest {
                    connection_generation: "worker-generation".into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: binding.pane_id.clone(),
                                session: ObservedSession {
                                    session_id: binding.session_id.clone(),
                                    agent_runtime_id: runtime.map(str::to_owned),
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
    observe(1, None);
    let bearer = worker
        .connections
        .with_active_projection(OLD, |_, projection| {
            let now = std::time::Instant::now();
            let authorized = PendingMemberCredential::prepare(OLD, &binding, projection)
                .unwrap()
                .confirm(OLD, &binding, &binding, projection, now, lifetimes)
                .unwrap();
            worker
                .members
                .lock()
                .unwrap()
                .issue(
                    authorized,
                    ("http://127.0.0.1:1", [0; 32]),
                    &binding,
                    projection,
                    now,
                )
                .unwrap()
                .unwrap()
        })
        .unwrap();
    assert!(worker.member_credential_is_current(&bearer, &binding));
    observe(2, Some("codex"));
    assert!(!worker.member_credential_is_current(&bearer, &binding));
    assert!(
        worker
            .connections
            .with_active_projection(OLD, |_, projection| PendingMemberCredential::prepare(
                OLD, &binding, projection
            )
            .is_none())
            .unwrap()
    );
}
