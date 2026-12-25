use super::*;
use azami_protocol::{
    WORKER_GENERATION_ONLY_CAPABILITY, WORKER_OWNED_OBSERVATIONS_CAPABILITY,
    azami::v1::{HandshakeRequest, HandshakeResponse, ObservationSnapshot, WorkerHandshake},
};
use azami_storage::MigrationMode;

const OLD: &str = "old-worker";
const NEW: &str = "owned-worker";
const LIMITED: &str = "generation-worker";
const LEGACY: &str = r#"["herdr:codex","codex","native-id"]"#;

#[tokio::test]
async fn owned_observing_and_generation_only_workers_keep_separate_authority() {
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
    ];
    let old = generation(OLD, &observing).await;
    let _stream = worker.connections.subscribe(OLD, &old).unwrap();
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

    server.abort();
}
