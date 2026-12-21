use super::*;
use azami_application::{InitialSeating, RunCommand, SeatingCommand};
use azami_formation::{
    FormationDefinition, ReportId, ReportKind, RunStart, SeatingActor, SeatingChange, Task, TaskId,
};
use azami_protocol::{
    FORMATION_PREPARATION_HEADER,
    azami::v1::{
        CloseAssignmentRequest, ExecuteFormationEntryRequest, ObservationSnapshot,
        PrepareFormationEntryRequest,
    },
    formation_entry::Intent,
};

#[tokio::test]
async fn unreadable_team_does_not_interrupt_worker_delivery_or_close() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("ledger.db");
    isolate_unreadable_team(&format!("sqlite://{}?mode=rwc", file.display())).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_unreadable_team_does_not_interrupt_worker_delivery_or_close() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    isolate_unreadable_team(&url).await;
}

async fn isolate_unreadable_team(database_url: &str) {
    let storage = Arc::new(Storage::connect(database_url).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let hashes = crate::config::TokenHashes {
        client: None,
        worker: None,
    };
    let lifecycle = azami_application::RunLifecycle::new(Arc::clone(&storage));
    let node = "unreadable-team-worker";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = &format!("http://{}", listener.local_addr().unwrap());
    let credential = digest("unreadable-team-fixture");
    assert!(
        storage
            .create_worker_pairing(node, origin, &[37; 32], Duration::from_secs(30))
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .redeem_worker_pairing(origin, &[37; 32], &credential)
            .await
            .unwrap(),
        WorkerPairingOutcome::Enrolled(node.into())
    );
    let broken = RunId("run:unreadable-aaa".into());
    let healthy = RunId("run:unreadable-zzz".into());
    let role = RoleId("lead".into());
    let member = MemberId("lead".into());
    let binding = SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    for (run, id, pane) in [
        (&broken, "broken", "other-pane"),
        (&healthy, "healthy", "pane"),
    ] {
        let binding = SeatBinding {
            window_id: None,
            pane_id: pane.into(),
            ..binding.clone()
        };
        lifecycle.start_with_seating(
            &SeatingCommand { run, actor: &SeatingActor::Operator { operator_id: "operator".into() }, command_id: id, occurred_at: 1 },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml("version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n").unwrap(),
                    definition_digest: "fixture".into(), azami_version: "0.0.3".into(), policy_version: "1".into(), enrolled_create: None,
                },
                operator_id: "operator".into(), communication_tag: None, source_run: None,
                seats: vec![SeatingChange::Add { role: role.clone(), member: member.clone(), binding: binding.clone() }],
            },
            |_| true,
        ).await.unwrap();
        let principal = RunPrincipal::Member {
            placement_event: None,
            run: run.clone(),
            member: member.clone(),
            role: role.clone(),
            binding,
        };
        let task = TaskId(format!("task:{id}"));
        lifecycle
            .create_task_with_fenced_delivery(
                &RunCommand {
                    run,
                    command_id: &format!("deliver-{id}"),
                    occurred_at: 2,
                },
                &principal,
                Task {
                    id: task.clone(),
                    member: member.clone(),
                    summary: "Recover a pending delivery".into(),
                    touching: vec![],
                    acceptance: vec!["Recover the fixture once".into()],
                },
                |_, _| Ok(("previous".into(), true)),
            )
            .await
            .unwrap();
        if run == &healthy {
            lifecycle
                .report_with_body(
                    &RunCommand {
                        run,
                        command_id: "write-result",
                        occurred_at: 3,
                    },
                    &principal,
                    &task,
                    ReportId("report:result".into()),
                    ReportKind::Result,
                    "Fixture report",
                )
                .await
                .unwrap();
        }
    }
    // The first scan includes both pending Deliveries, with the unreadable Team first.
    let prior = azami_storage::test_fixtures::replace_first_event_schema(&storage, &broken, 999)
        .await
        .unwrap();
    assert!(matches!(
        lifecycle.load_run(&broken).await,
        Err(azami_application::LoadRunError::Ledger(
            LedgerError::UnsupportedSchemaVersion(999)
        ))
    ));
    // Serve from a cold history cache so Prepare also reads the damaged Event.
    let serving_storage = Arc::new(Storage::connect(database_url).await.unwrap());
    let _serving_reader = serving_storage.register_ledger_reader().await.unwrap();
    let transport = Arc::new(WorkerTransport::new(
        serving_storage,
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None, None).unwrap(),
        hashes,
    ));
    let generation = "current";
    transport.connections.connect(
        node,
        generation,
        WorkerResources::default(),
        [
            WORKER_OBSERVATIONS_CAPABILITY,
            WORKER_DELIVERY_OFFERS_CAPABILITY,
            WORKER_DELIVERY_INPUT_CAPABILITY,
            WORKER_DELIVERY_RECEIPTS_CAPABILITY,
            WORKER_DELIVERY_REOFFER_CAPABILITY,
            azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
        ]
        .map(str::to_owned)
        .to_vec(),
    );
    transport
        .connections
        .report_observations(
            node,
            ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: binding.pane_id.clone(),
                            session: ObservedSession {
                                session_id: binding.session_id.clone(),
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
    let mut stream = transport
        .subscribe_node_deliveries(
            node,
            generation,
            (origin, credential),
            Duration::from_secs(1),
        )
        .unwrap();
    let delivery = tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .unwrap()
        .unwrap()
        .expect("an unreadable Team must not interrupt another Team's delivery");
    assert_eq!(delivery.run_id, healthy.0);
    assert_eq!(delivery.delivery_id, "delivery:deliver-healthy");
    let router = Arc::clone(&transport).router(false);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let unary = |method| {
        client
            .post(format!("{origin}/azami.v1.WorkerService/{method}"))
            .bearer_auth("unreadable-team-fixture")
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    };
    let intent = Intent::MemberShow;
    let prepare_member = |team: &str| {
        unary("PrepareFormationEntry").body(
            connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                pane_id: binding.pane_id.clone(),
                session_id: binding.session_id.clone(),
                team_id: team.into(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .unwrap(),
        )
    };
    let unreadable = prepare_member(&broken.0).send().await.unwrap();
    assert!(
        !unreadable
            .headers()
            .contains_key(FORMATION_PREPARATION_HEADER)
    );
    let status = unreadable.status();
    let body = unreadable.text().await.unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    let error: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(error["message"], azami_protocol::LEDGER_READER_UNAVAILABLE);

    let missing = prepare_member("run:missing").send().await.unwrap();
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
    let error: serde_json::Value = serde_json::from_str(&missing.text().await.unwrap()).unwrap();
    assert_eq!(error["message"], "member_selection_no_match");

    let intent = Intent::TaskClose {
        task: "task:healthy",
    };
    let prepared = unary("PrepareFormationEntry")
        .body(
            connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                pane_id: binding.pane_id,
                session_id: binding.session_id,
                team_id: healthy.0.clone(),
                command_id: "close-healthy".into(),
                target_ids: vec!["task:healthy".into()],
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let response = unary("ExecuteFormationEntry")
        .header(
            FORMATION_PREPARATION_HEADER,
            prepared.headers()[FORMATION_PREPARATION_HEADER].clone(),
        )
        .body(
            connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                command: Some(
                    CloseAssignmentRequest {
                        run_id: healthy.0,
                        assignment_id: "task:healthy".into(),
                        command_id: "close-healthy".into(),
                        ..Default::default()
                    }
                    .into(),
                ),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    let status = response.status();
    assert_eq!(status, StatusCode::OK, "{}", response.text().await.unwrap());
    server.abort();
    azami_storage::test_fixtures::replace_first_event_schema(&storage, &broken, prior)
        .await
        .unwrap();
}
